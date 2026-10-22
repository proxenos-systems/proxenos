// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! Linux daemon-lifecycle helper (v1.0/10.2–10.3): register `proxd` as a
//! per-user **systemd user service** so the daemon runs at login — the Linux
//! counterpart of macOS's `launchd.rs` LaunchAgent, exposing the same
//! `launch_agent_status` / `launch_agent_set` Tauri commands so the handler
//! list and the frontend's `ipc.ts` stay platform-agnostic.
//!
//! A *user* service (`~/.config/systemd/user/proxd.service`, driven by
//! `systemctl --user`) is deliberate: it needs no root and touches no system or
//! immutable-distro base — the AppImage + user-service shape installs and
//! manages the daemon entirely under `$HOME` (decision 2). Operators who prefer
//! to manage the unit by hand can `systemctl --user enable`/`disable` the same
//! file directly; this is the convenience path, not the only one.
//!
//! **`proxd` resolution is installed-then-bundled** (decision 2/3): an
//! externally-installed `proxd` (`PROXENOS_PROXD`, then `PATH`, then a known
//! location) wins over the AppImage-bundled copy, so a future standalone `proxd`
//! distribution is picked up with no app change. The app is a pure client of
//! `proxd`; bundling is a convenience, not a dependency.
//!
//! **The bundled `proxd` is COPIED to a stable location before the unit runs
//! it.** Unlike macOS's `Contents/MacOS/proxd` (a stable bundle path), the
//! AppImage-bundled `proxd` lives on the `$APPDIR` FUSE mount, which exists
//! ONLY while the GUI runs — a unit `ExecStart`-ing it would point at a dead
//! path the moment the app exits, so the "runs at login" service could never
//! start headless. `deploy_unit` therefore copies a *bundled* `proxd` to
//! `<state_dir>/bin/proxd` (`<XDG_DATA_HOME>/proxenos/bin/proxd`) and
//! `ExecStart`s that copy — which also makes the service robust to an AppImage
//! manager (e.g. Gear Lever) moving or replacing the `.AppImage`. An *external*
//! `proxd` is operator-managed and already stable, so it is run in place and
//! never copied/overwritten (`future/0028` defer-to-external).
//!
//! **The bundled Firecracker VMM rides with it.** A release AppImage carries
//! the pinned `firecracker` beside its `proxd` (`$APPDIR/usr/bin/firecracker`,
//! ADR 0023 decision 7 as built 2026-10-01), and the daemon looks for a
//! `firecracker` beside its own executable after env and config.toml. So the
//! copy step copies the VMM beside the stable `proxd` too, and removes a stale
//! one when the bundle carries none.
//!
//! Like launchd.rs, the unit runs a BARE `proxd`; its launch settings (above
//! all `--http-listen`, on for the loopback inference endpoint) come from
//! `<state_dir>/config.toml`, so enabling the service also writes a default
//! config (endpoint on) when none exists. An existing file is left untouched.
//!
//! **Daemon refresh (decision 4):** macOS updates `proxd` atomically inside the
//! app bundle; on Linux the GUI updates via the AppImage (carrying a fresh
//! bundled `proxd`) while the *running* user-service `proxd` is the separate
//! stable copy. So on connect the app compares the running version to the
//! resolved one and OFFERS to refresh (re-copy the bundled `proxd` + rewrite
//! the unit + restart) — `proxd_refresh_status` / `proxd_refresh`. An
//! externally-managed `proxd` is never force-refreshed.

use crate::types::{AppError, LaunchAgentStatus, ProxdRefreshState};
use std::path::{Path, PathBuf};
use std::process::Command;

/// The systemd user-unit name (the `systemctl --user` target).
const UNIT_NAME: &str = "proxd.service";

/// The default loopback inference-endpoint address written into a freshly
/// created `config.toml` (matches launchd.rs + the daemon README example).
const DEFAULT_HTTP_LISTEN: &str = "127.0.0.1:8645";

/// Known absolute install locations to probe after `PATH` (decision 2/3).
const KNOWN_PROXD_LOCATIONS: [&str; 2] = ["/usr/local/bin/proxd", "/usr/bin/proxd"];

/// Resolve `proxd` installed-then-bundled. Returns `(path, is_bundled)`:
/// `is_bundled` is false for an externally provided binary (`PROXENOS_PROXD`,
/// `PATH`, a known location) and true only for the AppImage-bundled copy. The
/// app defers to an external `proxd` (never force-refreshes it; decision 3).
fn resolve_proxd() -> Option<(PathBuf, bool)> {
    resolve_proxd_with(
        std::env::var_os("PROXENOS_PROXD").map(PathBuf::from),
        which_proxd(),
        &KNOWN_PROXD_LOCATIONS,
        bundled_proxd_path(),
    )
}

/// The pure precedence (env override → PATH → known location → bundled), split
/// out so it's testable without mutating process env (`set_var` is `unsafe` in
/// edition 2024 and banned in this crate). `is_bundled` is true only for the
/// final (bundled) arm; every external source is marked false so the refresh
/// path defers to it (decision 3).
fn resolve_proxd_with(
    env_override: Option<PathBuf>,
    on_path: Option<PathBuf>,
    known: &[&str],
    bundled: Option<PathBuf>,
) -> Option<(PathBuf, bool)> {
    if let Some(p) = env_override
        && p.exists()
    {
        return Some((p, false));
    }
    if let Some(p) = on_path {
        return Some((p, false));
    }
    for cand in known {
        let p = PathBuf::from(cand);
        if p.exists() {
            return Some((p, false));
        }
    }
    bundled.map(|p| (p, true))
}

/// First `proxd` found on `PATH`, if any.
fn which_proxd() -> Option<PathBuf> {
    let path = std::env::var_os("PATH")?;
    std::env::split_paths(&path)
        .map(|d| d.join("proxd"))
        .find(|p| p.exists())
}

/// Resolve the bundled `proxd`. Under an AppImage the runtime exports `$APPDIR`
/// and the Tauri externalBin sidecar lands at `$APPDIR/usr/bin/proxd`; fall
/// back to a sibling of the running exe, but ONLY when it sits under a `usr/bin`
/// layout (the packaged shape) so a `cargo run` dev build — whose sibling
/// `target/debug/proxd` also exists — returns `None` rather than being treated
/// as bundled (the Linux form of launchd.rs's "Contents/MacOS only" guard).
fn bundled_proxd_path() -> Option<PathBuf> {
    if let Some(appdir) = std::env::var_os("APPDIR") {
        let p = PathBuf::from(appdir).join("usr/bin/proxd");
        if p.exists() {
            return Some(p);
        }
    }
    let exe = std::env::current_exe().ok()?;
    let dir = exe.parent()?;
    if !dir.ends_with("usr/bin") {
        return None;
    }
    let proxd = dir.join("proxd");
    proxd.exists().then_some(proxd)
}

/// The stable on-disk `proxd` location the user service `ExecStart`s for a
/// BUNDLED proxd: `<state_dir>/bin/proxd` (`<XDG_DATA_HOME>/proxenos/bin/proxd`)
/// — NOT the `$APPDIR` FUSE mount, which is gone once the app exits.
fn stable_proxd_path() -> Result<PathBuf, AppError> {
    let state_dir = proxenos_store::default_state_dir()
        .map_err(|e| AppError::local("io", format!("resolve default state dir: {e}")))?;
    Ok(state_dir.join("bin/proxd"))
}

/// The path the unit `ExecStart`s: the stable copy for a *bundled* proxd, the
/// external binary in place otherwise. (The copy itself happens in
/// `deploy_unit`; this is the pure path choice, split out for testing like
/// `resolve_proxd_with`.)
fn exec_path_for(source: &Path, is_bundled: bool, stable: &Path) -> PathBuf {
    if is_bundled {
        stable.to_path_buf()
    } else {
        source.to_path_buf()
    }
}

/// The pure copy (testable without the real state dir): create `dest`'s parent,
/// copy via a temp file, mark it executable, then atomically rename into place.
/// The rename (not a copy onto `dest`) is what lets a refresh replace a `proxd`
/// (or the VMM beside it) that is currently running — the live process keeps
/// the old inode, the name points at the new one (a direct copy onto a busy
/// binary would `ETXTBSY`).
fn deploy_executable_copy_to(src: &Path, dest: &Path) -> Result<PathBuf, AppError> {
    let dir = dest
        .parent()
        .ok_or_else(|| AppError::local("io", "stable binary path has no parent"))?;
    std::fs::create_dir_all(dir)
        .map_err(|e| AppError::local("io", format!("create proxd bin dir: {e}")))?;
    let tmp = dest.with_extension("tmp");
    std::fs::copy(src, &tmp).map_err(|e| {
        AppError::local(
            "io",
            format!("copy {} to {}: {e}", src.display(), tmp.display()),
        )
    })?;
    let mut perms = std::fs::metadata(&tmp)
        .map_err(|e| AppError::local("io", format!("stat staged {}: {e}", tmp.display())))?
        .permissions();
    std::os::unix::fs::PermissionsExt::set_mode(&mut perms, 0o755);
    std::fs::set_permissions(&tmp, perms)
        .map_err(|e| AppError::local("io", format!("chmod staged {}: {e}", tmp.display())))?;
    std::fs::rename(&tmp, dest)
        .map_err(|e| AppError::local("io", format!("install {}: {e}", dest.display())))?;
    Ok(dest.to_path_buf())
}

/// The line in the bundled AppArmor profile (`assets/apparmor/proxd`) that
/// the deploy step replaces with the stable proxd's path.
const APPARMOR_STABLE_MARKER: &str = "# @@PROXENOS_STABLE_PROXD@@";

/// The AppArmor profile (future/0278) filled in for `stable`: the grant
/// attaches to the installing user's own proxd, not to every home (operator
/// ruling, 2026-10-21). `None` when the path holds a character outside the
/// plain set: AppArmor reads `,`, `{`, `*` and others as globbing even inside
/// quotes (measured on AppArmor 5.0.2, T7h), so such a path is left for the
/// user to add by hand rather than escaped here.
fn apparmor_profile_for(template: &str, stable: &Path) -> Option<String> {
    let path = stable.to_str()?;
    let plain = |c: char| c.is_ascii_alphanumeric() || "/._+- ".contains(c);
    if !path.starts_with('/')
        || !path.chars().all(plain)
        || template.matches(APPARMOR_STABLE_MARKER).count() != 1
    {
        return None;
    }
    Some(template.replacen(
        APPARMOR_STABLE_MARKER,
        &format!("@{{proxd_paths}}+=\"{path}\""),
        1,
    ))
}

/// Write the AppArmor profile template, filled in for `stable`, to
/// `<state_dir>/apparmor/proxd`, or remove a stale copy (see
/// `deploy_bundled_copies`).
fn deploy_apparmor_profile(proxd_source: &Path, stable: &Path) -> Result<(), AppError> {
    let Some(profile) = stable
        .parent()
        .and_then(Path::parent)
        .map(|state| state.join("apparmor/proxd"))
    else {
        return Ok(());
    };
    // AppArmor attaches by the exec'd file's RESOLVED path, so a state dir
    // reached through a symlink (`$HOME` or `$XDG_DATA_HOME` on another
    // disk) must be filled in canonical, or the loaded profile never attaches.
    let resolved = std::fs::canonicalize(stable).ok();
    // Only an absent template means "this bundle has none"; a template that
    // is there but unreadable is an error, not a reason to delete the copy.
    let template = match proxd_source
        .parent()
        .and_then(Path::parent)
        .map(|usr| usr.join("share/proxenos/apparmor/proxd"))
    {
        Some(t) => match std::fs::read_to_string(&t) {
            Ok(text) => Some(text),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
            Err(e) => {
                return Err(AppError::local("io", format!("read {}: {e}", t.display())));
            }
        },
        None => None,
    };
    // Fill only when the path as given (what proxd's hint quotes) AND its
    // resolved form (what AppArmor attaches to) are both plain. A refusal
    // still removes the stale copy, then says which path was refused.
    let plain_set = "[A-Za-z0-9/._+- ]";
    let (filled, refusal) = match (template, resolved) {
        (None, _) => (None, None),
        (Some(_), None) => (
            None,
            Some(format!("{} cannot be resolved", stable.display())),
        ),
        (Some(t), Some(real)) => {
            match (
                apparmor_profile_for(&t, stable),
                apparmor_profile_for(&t, &real),
            ) {
                (Some(_), Some(text)) => (Some(text), None),
                (None, _) => (
                    None,
                    Some(format!(
                        "{} holds a character outside {plain_set}",
                        stable.display()
                    )),
                ),
                (Some(_), None) => (
                    None,
                    Some(format!(
                        "{} resolves to {}, which holds a character outside {plain_set}",
                        stable.display(),
                        real.display()
                    )),
                ),
            }
        }
    };
    match filled {
        Some(text) => {
            let dir = profile
                .parent()
                .ok_or_else(|| AppError::local("io", "profile path has no parent"))?;
            std::fs::create_dir_all(dir)
                .map_err(|e| AppError::local("io", format!("create {}: {e}", dir.display())))?;
            // Never write through a link planted at the staging name: drop
            // whatever is there (a link itself, never its target), then
            // create it exclusively (O_CREAT|O_EXCL refuses any existing path)
            // and set the mode through the handle, not the path.
            let tmp = profile.with_extension("tmp");
            match std::fs::remove_file(&tmp) {
                Ok(()) => {}
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
                Err(e) => {
                    return Err(AppError::local(
                        "io",
                        format!("remove leftover {}: {e}", tmp.display()),
                    ));
                }
            }
            let mut file = std::fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&tmp)
                .map_err(|e| AppError::local("io", format!("create {}: {e}", tmp.display())))?;
            file.set_permissions(std::os::unix::fs::PermissionsExt::from_mode(0o644))
                .map_err(|e| AppError::local("io", format!("chmod {}: {e}", tmp.display())))?;
            std::io::Write::write_all(&mut file, text.as_bytes())
                .map_err(|e| AppError::local("io", format!("write {}: {e}", tmp.display())))?;
            drop(file);
            std::fs::rename(&tmp, &profile).map_err(|e| {
                AppError::local("io", format!("install {}: {e}", profile.display()))
            })?;
        }
        None => {
            match std::fs::remove_file(&profile) {
                Ok(()) => {}
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
                Err(e) => {
                    return Err(AppError::local(
                        "io",
                        format!("remove stale {}: {e}", profile.display()),
                    ));
                }
            }
            if let Some(why) = refusal {
                return Err(AppError::local("io", format!("{why}; no profile written")));
            }
        }
    }
    Ok(())
}

/// Copy a BUNDLED `proxd` to the stable path, and the Firecracker VMM the
/// bundle carries beside it (`<dir of proxd>/firecracker`) to the stable
/// path's sibling — where the daemon looks for it. A bundle with no VMM
/// removes a sibling an earlier bundle left, so the daemon falls back to
/// config.toml / `PATH` instead of running another build's VMM.
fn deploy_bundled_copies(proxd_source: &Path, stable: &Path) -> Result<(), AppError> {
    deploy_executable_copy_to(proxd_source, stable)?;
    let stable_vmm = stable.with_file_name("firecracker");
    match proxd_source
        .parent()
        .map(|d| d.join("firecracker"))
        .filter(|p| p.is_file())
    {
        Some(vmm) => {
            deploy_executable_copy_to(&vmm, &stable_vmm)?;
        }
        None => match std::fs::remove_file(&stable_vmm) {
            Ok(()) => {}
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => {
                return Err(AppError::local(
                    "io",
                    format!("remove stale {}: {e}", stable_vmm.display()),
                ));
            }
        },
    }
    // The AppArmor profile rides as a template in the bundle
    // (`usr/share/proxenos/apparmor/proxd`) and lands filled in at
    // `<state_dir>/apparmor/proxd`, for the user to load as root. A bundle
    // without one, or a path the fill refuses, removes a stale copy: a profile
    // naming another path would grant nothing to this proxd. proxd starts
    // without the file, so a failure here is a warning, never a failed deploy.
    if let Err(e) = deploy_apparmor_profile(proxd_source, stable) {
        tracing::warn!(error = %e.message, "AppArmor profile for proxd not written");
    }
    Ok(())
}

/// The version a `proxd` binary reports (`proxd --version` → `proxd X.Y.Z`),
/// the last whitespace token. `None` if the binary can't be run.
fn proxd_version(path: &Path) -> Option<String> {
    let out = Command::new(path).arg("--version").output().ok()?;
    if !out.status.success() {
        return None;
    }
    let text = String::from_utf8_lossy(&out.stdout);
    text.split_whitespace().last().map(|v| v.to_string())
}

fn unit_dir() -> Result<PathBuf, AppError> {
    let base = std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))
        .ok_or_else(|| AppError::local("io", "neither XDG_CONFIG_HOME nor HOME is set"))?;
    Ok(base.join("systemd/user"))
}

fn unit_path() -> Result<PathBuf, AppError> {
    Ok(unit_dir()?.join(UNIT_NAME))
}

fn unit_contents(proxd: &Path) -> String {
    // ExecStart tokenizes on whitespace; double-quote the path so a
    // space-bearing install dir still parses (systemd accepts quoted argv).
    format!(
        "[Unit]\n\
         Description=Proxenos daemon (proxd)\n\
         Documentation=https://github.com/proxenos-systems/proxenos\n\
         After=default.target\n\
         \n\
         [Service]\n\
         Type=simple\n\
         ExecStart=\"{path}\"\n\
         Restart=on-failure\n\
         RestartSec=2\n\
         LimitNOFILE=262144\n\
         \n\
         [Install]\n\
         WantedBy=default.target\n",
        path = proxd.display(),
    )
}

/// Run `systemctl --user` with args; `Ok(())` on exit 0, else trimmed stderr.
/// Callers ignore the error for best-effort stop/disable.
fn systemctl(args: &[&str]) -> Result<(), String> {
    let out = Command::new("systemctl")
        .arg("--user")
        .args(args)
        .output()
        .map_err(|e| e.to_string())?;
    if out.status.success() {
        Ok(())
    } else {
        Err(String::from_utf8_lossy(&out.stderr).trim().to_string())
    }
}

/// Whether systemd reports the unit active.
fn is_active() -> bool {
    systemctl(&["is-active", "--quiet", UNIT_NAME]).is_ok()
}

/// Whether systemd reports the unit ENABLED — wired into
/// `default.target.wants/`, i.e. it will actually start at login. That, not
/// the unit file's existence, is what the Settings toggle claims: a hand
/// `systemctl --user disable` (which the module doc above explicitly invites)
/// removes only the wants symlink and LEAVES the unit file behind.
///
/// Fails CLOSED like `is_active`: no user manager, no D-Bus, no systemd at all
/// ⇒ `false`. Under-reporting an installed unit is the safe direction — the
/// alternative is telling the operator the daemon starts at login when
/// nothing will start it.
fn is_enabled() -> bool {
    systemctl(&["is-enabled", "--quiet", UNIT_NAME]).is_ok()
}

/// Write a default `config.toml` (endpoint on) into the DEFAULT state dir if
/// absent — the unit runs a bare proxd, which reads the default state dir, so
/// that's where the launch defaults belong. An existing file is left untouched.
/// (Mirror of launchd.rs::ensure_default_config; duplicated rather than shared
/// — two callers in two cfg-exclusive files, ~12 identical lines.)
fn ensure_default_config() -> Result<(), AppError> {
    let state_dir = proxenos_store::default_state_dir()
        .map_err(|e| AppError::local("io", format!("resolve default state dir: {e}")))?;
    let path = state_dir.join("config.toml");
    let body = format!(
        "# Proxenos daemon launch defaults (written by the control-plane app, v1.0/10.3).\n\
         # A CLI flag or PROXENOS_* env still overrides these; edit freely.\n\
         http_listen = \"{DEFAULT_HTTP_LISTEN}\"\n",
    );
    // The guarded writer, like every app write to this file: the lock, an
    // atomic rename (never an empty config after a crash), and a dangling
    // link refused rather than written through. An existing file stays.
    crate::config_write::create_if_absent(&path, &body)
}

/// Write + (re-)enable the unit pointing at the given `proxd`. Shared by
/// `enable()` and `proxd_refresh()`; `restart` controls whether a running
/// service is bounced (refresh) vs. started if needed (enable --now). A
/// *bundled* `proxd` is copied to the stable path first (the `$APPDIR` FUSE
/// mount it resolves to is gone once the app exits); an *external* one is run
/// in place and never copied.
fn deploy_unit(proxd_source: &Path, is_bundled: bool, restart: bool) -> Result<(), AppError> {
    ensure_default_config()?;
    let stable = stable_proxd_path()?;
    let exec_path = exec_path_for(proxd_source, is_bundled, &stable);
    // Only a bundled proxd is copied; an external one is run in place (and never
    // overwritten — future/0028 defer-to-external).
    if is_bundled {
        deploy_bundled_copies(proxd_source, &exec_path)?;
    }
    let unit = unit_path()?;
    std::fs::create_dir_all(unit_dir()?)
        .map_err(|e| AppError::local("io", format!("create systemd user dir: {e}")))?;
    std::fs::write(&unit, unit_contents(&exec_path))
        .map_err(|e| AppError::local("io", format!("write unit: {e}")))?;
    systemctl(&["daemon-reload"])
        .map_err(|e| AppError::local("io", format!("systemctl --user daemon-reload: {e}")))?;
    if restart {
        systemctl(&["restart", UNIT_NAME])
            .map_err(|e| AppError::local("io", format!("systemctl --user restart: {e}")))
    } else {
        // `enable --now` is idempotent; it enables + starts, and a re-enable
        // after a unit rewrite (a fresh proxd path) takes effect on next start.
        systemctl(&["enable", "--now", UNIT_NAME])
            .map_err(|e| AppError::local("io", format!("systemctl --user enable --now: {e}")))
    }
}

fn enable() -> Result<(), AppError> {
    let (proxd, is_bundled) = resolve_proxd().ok_or_else(|| {
        AppError::local(
            "unavailable",
            "no proxd found to manage (install proxd, set PROXENOS_PROXD, or run the packaged app)",
        )
    })?;
    deploy_unit(&proxd, is_bundled, false)
}

fn disable() -> Result<(), AppError> {
    // Best-effort stop + disable (a not-loaded unit is not a failure), remove
    // the unit file, then reload so systemd forgets it.
    let _ = systemctl(&["disable", "--now", UNIT_NAME]);
    let unit = unit_path()?;
    if unit.exists() {
        std::fs::remove_file(&unit)
            .map_err(|e| AppError::local("io", format!("remove unit: {e}")))?;
    }
    let _ = systemctl(&["daemon-reload"]);
    Ok(())
}

/// The launch-at-login state for the Settings toggle (Linux). `available` = a
/// proxd resolved (installed or bundled); `registered` = systemd reports the
/// unit ENABLED (it will start at login); `running` = the unit is active.
///
/// `registered` deliberately takes no filesystem input. It used to be a bare
/// stat of the unit file, which `systemctl --user disable` leaves behind — so
/// after a hand disable the toggle rendered checked and the pane said
/// "registered (not currently running)" for a daemon that would never start.
/// Both answers now come from systemd, the only thing that knows.
#[tauri::command]
pub fn launch_agent_status() -> Result<LaunchAgentStatus, AppError> {
    let proxd = resolve_proxd();
    // Report the path the unit ExecStart's — the stable copy for a bundled
    // proxd (where it runs from), the external binary in place otherwise — not
    // the transient `$APPDIR` source.
    let proxd_path = proxd.as_ref().map(|(src, is_bundled)| {
        if *is_bundled {
            stable_proxd_path()
                .map(|p| p.display().to_string())
                .unwrap_or_else(|_| src.display().to_string())
        } else {
            src.display().to_string()
        }
    });
    Ok(LaunchAgentStatus {
        available: proxd.is_some(),
        registered: is_enabled(),
        running: is_active(),
        proxd_path,
    })
}

/// Turn launch-at-login on or off; resolves to the new status. Async, with
/// the work on a blocking thread: a sync command runs on the main thread,
/// and `systemctl` waits out the old daemon's shutdown drain (launchd.rs
/// twin).
#[tauri::command]
pub async fn launch_agent_set(enabled: bool) -> Result<LaunchAgentStatus, AppError> {
    tauri::async_runtime::spawn_blocking(move || {
        if enabled {
            enable()?;
        } else {
            disable()?;
        }
        launch_agent_status()
    })
    .await
    .map_err(|e| AppError::local("io", format!("launch-at-login task: {e}")))?
}

/// Parse a `MAJOR.MINOR.PATCH` version (the workspace's `proxd --version` form)
/// into a comparable tuple. `None` on anything that doesn't parse — the caller
/// treats an unparseable version as "don't offer a refresh" (conservative).
fn parse_version(v: &str) -> Option<(u64, u64, u64)> {
    let mut it = v.trim().split('.');
    let major = it.next()?.parse().ok()?;
    let minor = it.next()?.parse().ok()?;
    let patch = it.next()?.parse().ok()?;
    Some((major, minor, patch))
}

/// Is `candidate` strictly newer than `baseline`? Gates the refresh offer to
/// UPGRADES only. An unparseable version on either side → false (never offer).
fn version_is_newer(candidate: &str, baseline: &str) -> bool {
    match (parse_version(candidate), parse_version(baseline)) {
        (Some(c), Some(b)) => c > b,
        _ => false,
    }
}

/// Decision-4: compare the running daemon's version (passed from the connected
/// session) to the version the app would (re)deploy, and report whether a refresh
/// is offered. Offered ONLY when the app's bundled `proxd` is STRICTLY NEWER than
/// the running one — never for an externally-managed `proxd`, and never as a
/// DOWNGRADE (PR #41 review: the old plain `!=` would offer to revert a *newer*
/// running daemon — e.g. an external/dogfood proxd ahead of the app's bundle — to
/// the older bundled copy, dropping live sessions, and the banner's "older than"
/// copy was backwards in that case).
#[tauri::command]
pub fn proxd_refresh_status(
    running_version: Option<String>,
) -> Result<ProxdRefreshState, AppError> {
    let (resolved_version, external) = match resolve_proxd() {
        Some((path, is_bundled)) => (proxd_version(&path), !is_bundled),
        None => (None, false),
    };
    let refresh_available = !external
        && match (running_version.as_deref(), resolved_version.as_deref()) {
            (Some(running), Some(resolved)) => version_is_newer(resolved, running),
            _ => false,
        };
    Ok(ProxdRefreshState {
        running_version,
        resolved_version,
        external,
        refresh_available,
    })
}

/// Decision-4: refresh the service to the app's bundled `proxd` (rewrite the
/// unit at the resolved path + restart). Refuses for an externally-managed
/// `proxd` — the app never overrides an operator-provided binary (decision 3).
/// A restart drops live sessions, so this is operator-initiated (an offer), not
/// automatic. The restart waits out the old daemon's drain, so the work runs on
/// a blocking thread, never the main one.
#[tauri::command]
pub async fn proxd_refresh() -> Result<LaunchAgentStatus, AppError> {
    tauri::async_runtime::spawn_blocking(|| {
        let (proxd, is_bundled) = resolve_proxd()
            .ok_or_else(|| AppError::local("unavailable", "no proxd resolved to refresh"))?;
        if !is_bundled {
            return Err(AppError::local(
                "unavailable",
                "proxd is externally managed; refresh skipped (the app defers to it)",
            ));
        }
        deploy_unit(&proxd, is_bundled, true)?;
        launch_agent_status()
    })
    .await
    .map_err(|e| AppError::local("io", format!("refresh task: {e}")))?
}

/// byzantion/6.3: bounce the user-service daemon so a staged
/// `relay_selection` (or any config.toml launch default) applies — the
/// launchd.rs `kickstart -k` twin. No redeploy/version logic (that's
/// `proxd_refresh`); a plain `systemctl --user restart`. Refuses when
/// systemd doesn't manage the daemon here (no unit installed); the UI
/// degrades to a "restart manually" hint. `systemctl restart` waits out the
/// old daemon's drain, so the work runs on a blocking thread.
#[tauri::command]
pub async fn proxd_restart() -> Result<LaunchAgentStatus, AppError> {
    tauri::async_runtime::spawn_blocking(|| {
        if !unit_path()?.exists() {
            return Err(AppError::local(
                "unavailable",
                "the daemon isn't running as the user service — restart it manually",
            ));
        }
        systemctl(&["restart", UNIT_NAME])
            .map_err(|e| AppError::local("io", format!("systemctl --user restart: {e}")))?;
        launch_agent_status()
    })
    .await
    .map_err(|e| AppError::local("io", format!("restart task: {e}")))?
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unit_has_execstart_restart_and_install() {
        let p = Path::new("/opt/Proxenos.AppDir/usr/bin/proxd");
        let s = unit_contents(p);
        assert!(s.contains("ExecStart=\"/opt/Proxenos.AppDir/usr/bin/proxd\""));
        assert!(s.contains("Restart=on-failure"));
        assert!(s.contains("WantedBy=default.target"));
        assert!(s.starts_with("[Unit]"));
        assert!(s.contains("Type=simple"));
        // R3: the 9p share plane's fid ceiling is a bound on the daemon's own
        // descriptors (MAX_P9_SHARES x P9_MAX_FIDS_PER_CONNECTION per
        // sandbox). The daemon raises its own soft limit at startup; this
        // raises the hard ceiling that raise is bounded by.
        assert!(s.contains("LimitNOFILE=262144"));
    }

    #[test]
    fn resolve_precedence_env_path_known_bundled() {
        let dir = tempfile::tempdir().unwrap();
        let envp = dir.path().join("env-proxd");
        let pathp = dir.path().join("path-proxd");
        let bundledp = dir.path().join("bundled-proxd");
        for p in [&envp, &pathp, &bundledp] {
            std::fs::write(p, b"").unwrap();
        }
        // env override wins (it exists) and is external. `known` is empty so the
        // test never depends on a real /usr/bin/proxd on the host.
        let (got, bundled) = resolve_proxd_with(
            Some(envp.clone()),
            Some(pathp.clone()),
            &[],
            Some(bundledp.clone()),
        )
        .unwrap();
        assert_eq!(got, envp);
        assert!(!bundled);
        // a non-existent env override is skipped → PATH wins (external).
        let (got, bundled) = resolve_proxd_with(
            Some(dir.path().join("missing")),
            Some(pathp.clone()),
            &[],
            Some(bundledp.clone()),
        )
        .unwrap();
        assert_eq!(got, pathp);
        assert!(!bundled);
        // nothing external → the bundled copy, marked bundled.
        let (got, bundled) = resolve_proxd_with(None, None, &[], Some(bundledp.clone())).unwrap();
        assert_eq!(got, bundledp);
        assert!(bundled);
        // nothing at all → None.
        assert!(resolve_proxd_with(None, None, &[], None).is_none());
    }

    #[test]
    fn execstart_uses_stable_copy_for_bundled_inplace_for_external() {
        let bundled = Path::new("/some/AppDir/usr/bin/proxd");
        let external = Path::new("/usr/local/bin/proxd");
        let stable = Path::new("/home/u/.local/share/proxenos/bin/proxd");
        // A bundled proxd ($APPDIR FUSE mount) is ExecStart'd from the stable
        // copy, never the source; an external one runs in place.
        assert_eq!(exec_path_for(bundled, true, stable), stable);
        assert_eq!(exec_path_for(external, false, stable), external);
    }

    #[test]
    fn deploy_proxd_copy_copies_and_marks_executable() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let src = dir.path().join("src-proxd");
        std::fs::write(&src, b"#!/bin/sh\necho hi\n").unwrap();
        // Non-executable source + a not-yet-existing nested dest dir.
        let dest = dir.path().join("bin/proxd");
        let got = deploy_executable_copy_to(&src, &dest).unwrap();
        assert_eq!(got, dest);
        assert!(dest.exists());
        let mode = std::fs::metadata(&dest).unwrap().permissions().mode();
        assert_eq!(mode & 0o111, 0o111, "the copied proxd must be executable");
        // A re-copy (the refresh path) overwrites an existing dest in place.
        std::fs::write(&src, b"#!/bin/sh\necho hi2\n").unwrap();
        deploy_executable_copy_to(&src, &dest).unwrap();
        assert_eq!(std::fs::read(&dest).unwrap(), b"#!/bin/sh\necho hi2\n");
        // No leftover temp file beside the dest.
        assert!(!dest.with_extension("tmp").exists());
    }

    /// The bundled VMM rides with the bundled proxd to the stable dir (where
    /// the daemon looks beside its executable), executable; a later bundle
    /// without one removes the stale copy rather than leaving another
    /// build's VMM in place.
    #[test]
    fn deploy_bundled_copies_carries_the_vmm_and_drops_a_stale_one() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let appdir_bin = dir.path().join("AppDir/usr/bin");
        std::fs::create_dir_all(&appdir_bin).unwrap();
        let proxd = appdir_bin.join("proxd");
        std::fs::write(&proxd, b"proxd").unwrap();
        std::fs::write(appdir_bin.join("firecracker"), b"vmm").unwrap();
        let stable = dir.path().join("state/bin/proxd");

        deploy_bundled_copies(&proxd, &stable).unwrap();
        let vmm = dir.path().join("state/bin/firecracker");
        assert_eq!(std::fs::read(&vmm).unwrap(), b"vmm");
        let mode = std::fs::metadata(&vmm).unwrap().permissions().mode();
        assert_eq!(mode & 0o111, 0o111, "the copied VMM must be executable");

        // A bundle with no VMM: proxd still deploys, the stale VMM goes.
        std::fs::remove_file(appdir_bin.join("firecracker")).unwrap();
        deploy_bundled_copies(&proxd, &stable).unwrap();
        assert!(stable.exists());
        assert!(
            !vmm.exists(),
            "a stale VMM from an earlier bundle must not linger"
        );
        // And again, with nothing to remove: not an error.
        deploy_bundled_copies(&proxd, &stable).unwrap();
    }

    /// The shipped profile carries the marker once, and the fill writes only
    /// a plain absolute path: AppArmor globs `,`, `{`, `*` and others even
    /// inside quotes, so any other path gets no profile rather than an
    /// attachment that matches something else.
    #[test]
    fn the_apparmor_profile_fills_only_a_plain_absolute_path() {
        let template = include_str!("../../../assets/apparmor/proxd");
        let fill = |p: &str| apparmor_profile_for(template, Path::new(p));
        let text = fill("/home/a b/.local/share/proxenos/bin/proxd").expect("plain path");
        assert!(
            text.contains("\n@{proxd_paths}+=\"/home/a b/.local/share/proxenos/bin/proxd\"\n"),
            "{text}"
        );
        assert!(!text.contains(APPARMOR_STABLE_MARKER));
        assert!(text.contains("profile proxd @{proxd_paths} flags=(unconfined) {"));
        for refused in [
            "/home/p,q/.local/share/proxenos/bin/proxd",
            "/home/{x}/proxd",
            "/home/*/proxd",
            "/home/a\"b/proxd",
            "/home/@{HOME}/proxd",
            "/home/a\nb/proxd",
            "relative/proxd",
        ] {
            assert_eq!(fill(refused), None, "{refused:?}");
        }
        assert_eq!(
            apparmor_profile_for("no marker", Path::new("/usr/bin/proxd")),
            None
        );
    }

    /// The bundled profile template lands filled in at
    /// `<state_dir>/apparmor/proxd`, 0644; a bundle without one, or a stable
    /// path the fill refuses, removes a stale copy; a profile step that fails
    /// never fails the deploy.
    #[test]
    fn deploy_bundled_copies_writes_the_apparmor_profile_and_drops_a_stale_one() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let appdir_bin = dir.path().join("AppDir/usr/bin");
        let share = dir.path().join("AppDir/usr/share/proxenos/apparmor");
        std::fs::create_dir_all(&appdir_bin).unwrap();
        std::fs::create_dir_all(&share).unwrap();
        let proxd = appdir_bin.join("proxd");
        std::fs::write(&proxd, b"proxd").unwrap();
        std::fs::write(
            share.join("proxd"),
            include_str!("../../../assets/apparmor/proxd"),
        )
        .unwrap();
        let stable = dir.path().join("state/bin/proxd");
        let profile = dir.path().join("state/apparmor/proxd");
        assert!(
            apparmor_profile_for(
                include_str!("../../../assets/apparmor/proxd"),
                &std::fs::canonicalize(dir.path())
                    .unwrap()
                    .join("state/bin/proxd"),
            )
            .is_some(),
            "instrument: the tempdir's resolved path must be plain ([A-Za-z0-9/._+- ]) for the \
             written-profile cases; set TMPDIR to a plain directory"
        );

        deploy_bundled_copies(&proxd, &stable).unwrap();
        let text = std::fs::read_to_string(&profile).unwrap();
        assert!(
            text.contains(&format!(
                "@{{proxd_paths}}+=\"{}\"",
                std::fs::canonicalize(&stable).unwrap().display()
            )),
            "{text}"
        );
        let mode = std::fs::metadata(&profile).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o644);
        assert!(!profile.with_extension("tmp").exists());

        // A stable path the fill refuses: no profile, the stale one goes.
        let odd = dir.path().join("st,ate/bin/proxd");
        let odd_profile = dir.path().join("st,ate/apparmor/proxd");
        std::fs::create_dir_all(odd_profile.parent().unwrap()).unwrap();
        std::fs::write(&odd_profile, b"stale").unwrap();
        deploy_bundled_copies(&proxd, &odd).unwrap();
        assert!(odd.exists());
        let refused = deploy_apparmor_profile(&proxd, &odd)
            .expect_err("a refused path is reported, not silent")
            .message;
        assert!(
            refused.contains(&odd.display().to_string())
                && refused.contains("holds a character outside [A-Za-z0-9/._+- ]"),
            "{refused}"
        );
        assert!(
            !odd_profile.exists(),
            "a refused path must not keep a stale profile"
        );

        // Both spellings of the path must be plain: the hint quotes it as
        // given, AppArmor attaches it resolved. Odd as given, plain resolved:
        let real_plain = dir.path().join("real-plain");
        std::fs::create_dir_all(&real_plain).unwrap();
        std::os::unix::fs::symlink(&real_plain, dir.path().join("o'neil")).unwrap();
        let odd_given = dir.path().join("o'neil/bin/proxd");
        deploy_bundled_copies(&proxd, &odd_given).unwrap();
        assert!(
            !real_plain.join("apparmor/proxd").exists(),
            "an odd as-given path gets no profile"
        );
        let why = deploy_apparmor_profile(&proxd, &odd_given)
            .unwrap_err()
            .message;
        assert!(
            why.contains(&format!(
                "{} holds a character outside",
                odd_given.display()
            )),
            "{why}"
        );
        // Plain as given, odd resolved: the refusal names both spellings.
        let real_odd = dir.path().join("re,al");
        std::fs::create_dir_all(&real_odd).unwrap();
        std::os::unix::fs::symlink(&real_odd, dir.path().join("plain-link")).unwrap();
        let odd_resolved = dir.path().join("plain-link/bin/proxd");
        deploy_bundled_copies(&proxd, &odd_resolved).unwrap();
        let why = deploy_apparmor_profile(&proxd, &odd_resolved)
            .unwrap_err()
            .message;
        assert!(
            why.contains(&format!(
                "{} resolves to {}",
                odd_resolved.display(),
                std::fs::canonicalize(&odd_resolved).unwrap().display()
            )),
            "{why}"
        );

        // A template that is there but unreadable fails the profile step only:
        // the deploy goes on and the profile already written stays (skipped as
        // root, which reads mode 000).
        let tpl = share.join("proxd");
        std::fs::set_permissions(&tpl, std::fs::Permissions::from_mode(0o000)).unwrap();
        if std::fs::read(&tpl).is_err() {
            assert!(deploy_apparmor_profile(&proxd, &stable).is_err());
            deploy_bundled_copies(&proxd, &stable).unwrap();
            assert!(
                profile.exists(),
                "an unreadable template must not delete the profile"
            );
        }
        std::fs::set_permissions(&tpl, std::fs::Permissions::from_mode(0o644)).unwrap();

        // A profile that cannot be written (here `apparmor` is a file, so its
        // directory cannot be made) never fails the deploy of proxd itself.
        let blocked = dir.path().join("blocked/bin/proxd");
        std::fs::create_dir_all(dir.path().join("blocked")).unwrap();
        std::fs::write(dir.path().join("blocked/apparmor"), b"not a dir").unwrap();
        deploy_bundled_copies(&proxd, &blocked).unwrap();
        assert!(
            blocked.exists(),
            "proxd deploys even when its profile cannot"
        );
        assert!(deploy_apparmor_profile(&proxd, &blocked).is_err());

        // A state dir reached through a symlink: AppArmor attaches by the
        // resolved path, so the fill names the real directory, never the link.
        let real = dir.path().join("real-state");
        std::fs::create_dir_all(&real).unwrap();
        std::os::unix::fs::symlink(&real, dir.path().join("linked-state")).unwrap();
        let via_link = dir.path().join("linked-state/bin/proxd");
        deploy_bundled_copies(&proxd, &via_link).unwrap();
        let text = std::fs::read_to_string(real.join("apparmor/proxd")).unwrap();
        let resolved = std::fs::canonicalize(&via_link).unwrap();
        assert!(!resolved.starts_with(dir.path().join("linked-state")));
        assert!(
            text.contains(&format!("@{{proxd_paths}}+=\"{}\"", resolved.display())),
            "{text}"
        );
        assert!(!text.contains("linked-state"), "{text}");

        // A link planted at the staging name is never written through: the
        // file it points at keeps its bytes, and the profile still lands.
        let victim = dir.path().join("victim");
        std::fs::write(&victim, b"untouched").unwrap();
        std::fs::remove_file(&profile).unwrap(); // so "the profile still lands" is this deploy's
        std::os::unix::fs::symlink(&victim, profile.with_extension("tmp")).unwrap();
        deploy_bundled_copies(&proxd, &stable).unwrap();
        assert_eq!(std::fs::read(&victim).unwrap(), b"untouched");
        assert!(
            std::fs::read_to_string(&profile)
                .unwrap()
                .contains("profile proxd @{proxd_paths}")
        );
        assert!(!profile.with_extension("tmp").exists());

        // A bundle with no template: the stale profile goes.
        std::fs::remove_file(share.join("proxd")).unwrap();
        deploy_bundled_copies(&proxd, &stable).unwrap();
        assert!(!profile.exists(), "a stale profile must not linger");
        deploy_bundled_copies(&proxd, &stable).unwrap();
    }

    #[test]
    fn proxd_version_parses_last_token() {
        // proxd_version runs <path> --version; here we only assert the parser
        // shape against a stub that prints a clap-style version line.
        let dir = tempfile::tempdir().unwrap();
        let stub = dir.path().join("proxd");
        std::fs::write(&stub, "#!/bin/sh\necho 'proxd 1.2.3'\n").unwrap();
        let mut perms = std::fs::metadata(&stub).unwrap().permissions();
        std::os::unix::fs::PermissionsExt::set_mode(&mut perms, 0o755);
        std::fs::set_permissions(&stub, perms).unwrap();
        assert_eq!(proxd_version(&stub).as_deref(), Some("1.2.3"));
    }

    #[test]
    fn refresh_offer_is_upgrade_only() {
        // PR #41 review: the refresh offer must fire ONLY when the bundled proxd
        // is strictly newer than the running one — never a downgrade, never on a
        // mere string difference.
        assert!(
            version_is_newer("0.10.7", "0.10.6"),
            "a newer bundled proxd → offer"
        );
        assert!(
            !version_is_newer("0.10.5", "0.10.6"),
            "an OLDER bundled proxd must NOT offer (the downgrade bug)"
        );
        assert!(
            !version_is_newer("0.10.6", "0.10.6"),
            "an equal version must NOT offer"
        );
        assert!(version_is_newer("0.11.0", "0.10.9"), "minor bump → offer");
        assert!(version_is_newer("1.0.0", "0.99.99"), "major bump → offer");
        assert!(
            !version_is_newer("bogus", "0.10.6") && !version_is_newer("0.10.7", ""),
            "an unparseable version on either side must NOT offer"
        );
    }
}
