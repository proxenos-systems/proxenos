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
//! location) wins over the AppImage-bundled copy, which AppRun also puts on
//! `PATH` and which is never taken for an installed one there, so a future standalone `proxd`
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
//! one when the bundle carries none. The YubiKey approval helper
//! (`proxenos-factor`, gortyn/phase-7) rides the same way: the daemon resolves
//! it beside its own executable and never from `PATH` (`BUNDLED_SIBLINGS`).
//!
//! Like launchd.rs, the unit runs a BARE `proxd`; its launch settings (above
//! all `--http-listen`, on for the loopback inference endpoint) come from
//! `<state_dir>/config.toml`, so enabling the service also writes a default
//! config (endpoint on) when none exists. An existing file is left untouched.
//!
//! **Daemon refresh (decision 4):** the GUI updates via the AppImage (carrying
//! a fresh bundled `proxd`) while the user service runs the separate stable
//! copy, the old one also after a restart. So on connect the app compares the
//! running version to the resolved one and OFFERS to refresh (stop the
//! running unit, re-copy the bundled `proxd` + rewrite the unit, start it
//! again) — `proxd_refresh_status` / `proxd_refresh`. An
//! externally-managed `proxd` is never force-refreshed, and neither is a
//! connected daemon that the unit does not run (`refresh_reaches_it`). The
//! refresh is the ONLY
//! path that replaces an installed `proxd`: the launch-at-login toggle copies
//! the bundle only on a first install and never changes what a running unit
//! runs (`deploy_unit_at_guarded`).

use crate::daemon::{ConnectedAt, DaemonState};
use crate::proxd_refresh::{
    DAEMON_OPS, LoginItem, exec_path_for, exec_start_program, in_an_appimage, is_default_daemon,
    login_item, login_item_notice, one_at_a_time, proxd_version, refresh_at, refresh_state,
    resolve_proxd_from, start_refresh,
};
use crate::types::{AppError, LaunchAgentStatus, ProxdRefreshState};
use std::path::{Path, PathBuf};
use std::process::Command;
use tokio::sync::{Mutex, MutexGuard};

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
///
/// A `proxd` of a running AppImage is never taken for an external one,
/// whichever of the two variables leads to it ([`in_an_appimage`]).
fn resolve_proxd() -> Option<(PathBuf, bool)> {
    resolve_proxd_from(
        std::env::var_os("PROXENOS_PROXD").map(PathBuf::from),
        std::env::var_os("PATH").as_deref(),
        std::env::var_os("APPDIR").map(PathBuf::from).as_deref(),
        &KNOWN_PROXD_LOCATIONS,
        bundled_proxd_path(),
    )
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

/// Copy `src` to the temp name `tmp` beside its destination and mark it
/// executable: the STAGE half of an install. [`deploy_bundled_copies`] renames
/// it over the destination once every file is staged. The rename (not a copy
/// onto the destination) is what lets a refresh replace a `proxd` (or the VMM
/// or helper beside it) that is currently running — the live process keeps
/// the old inode, the name points at the new one (a direct copy onto a busy
/// binary would `ETXTBSY`).
fn stage_executable_copy(src: &Path, tmp: &Path) -> Result<(), AppError> {
    std::fs::copy(src, tmp).map_err(|e| {
        AppError::local(
            "io",
            format!("copy {} to {}: {e}", src.display(), tmp.display()),
        )
    })?;
    let mut perms = std::fs::metadata(tmp)
        .map_err(|e| AppError::local("io", format!("stat staged {}: {e}", tmp.display())))?
        .permissions();
    std::os::unix::fs::PermissionsExt::set_mode(&mut perms, 0o755);
    std::fs::set_permissions(tmp, perms)
        .map_err(|e| AppError::local("io", format!("chmod staged {}: {e}", tmp.display())))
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

/// The executables a bundle carries beside `proxd` that the daemon looks for
/// beside its OWN executable: the Firecracker VMM (after env and
/// config.toml), and the YubiKey approval helper (gortyn/phase-7, P7-15;
/// never from `PATH`, decision 3).
const BUNDLED_SIBLINGS: [&str; 2] = ["firecracker", "proxenos-factor"];

/// What installing the bundle at `proxd_source` into `stable`'s dir does:
/// `(source, destination)` pairs in install order, `proxd` LAST, and the
/// stable siblings the bundle no longer carries.
fn bundle_plan(proxd_source: &Path, stable: &Path) -> (Vec<(PathBuf, PathBuf)>, Vec<PathBuf>) {
    let mut installs: Vec<(PathBuf, PathBuf)> = Vec::new();
    let mut stale: Vec<PathBuf> = Vec::new();
    for name in BUNDLED_SIBLINGS {
        let stable_sibling = stable.with_file_name(name);
        match proxd_source
            .parent()
            .map(|d| d.join(name))
            .filter(|p| p.is_file())
        {
            Some(sibling) => installs.push((sibling, stable_sibling)),
            None => stale.push(stable_sibling),
        }
    }
    installs.push((proxd_source.to_path_buf(), stable.to_path_buf()));
    (installs, stale)
}

/// Copy a BUNDLED `proxd` to the stable path, and each of
/// [`BUNDLED_SIBLINGS`] the bundle carries beside it (`<dir of proxd>/<name>`)
/// to the stable path's sibling — where the daemon looks for it. A bundle
/// without one removes the sibling an earlier bundle left, so the daemon never
/// runs another build's VMM or helper (a missing VMM falls back to
/// config.toml / `PATH`; a missing helper means no YubiKey approval).
///
/// The install is ALL-OR-NOTHING across the set: a failed one leaves exactly
/// the old set — never a new `proxd` beside an old build's helper (which the
/// next start would run and the refresh offer, comparing `proxd` versions
/// only, would never flag), nor an old `proxd` beside a new build's helper or
/// VMM (which the stopped unit, started again on failure, would run). Every
/// file is STAGED beside its destination before any name moves; then each
/// stale sibling, and each install with `proxd` LAST, first moves the file it
/// replaces aside to a name nothing holds ([`free_aside_name`]: `<dest>.prev`,
/// else `<dest>.prev-N`; a rename, so it is never half there). On any failure
/// each file moved aside is renamed back from the exact name it went to, and a
/// file new to the set is removed, newest first; the aside files go only once
/// every name has moved. An earlier install's leftover `.prev` is never
/// renamed over, restored or removed. A directory at a destination fails the
/// install (a stale one too). The staged temps are removed on failure.
///
/// If putting the old set back fails too, the failure says so
/// ([`InstallFailed::set_whole`] false): the stable dir may then hold a MIXED
/// set, and the caller must not start the daemon on it. `rename` is
/// `std::fs::rename` outside tests.
fn deploy_bundled_copies(
    proxd_source: &Path,
    stable: &Path,
    rename: &mut dyn FnMut(&Path, &Path) -> std::io::Result<()>,
) -> Result<(), InstallFailed> {
    let whole = |error: AppError| InstallFailed {
        error,
        set_whole: true,
    };
    let dir = stable
        .parent()
        .ok_or_else(|| whole(AppError::local("io", "stable binary path has no parent")))?;
    std::fs::create_dir_all(dir)
        .map_err(|e| whole(AppError::local("io", format!("create proxd bin dir: {e}"))))?;
    let (installs, stale) = bundle_plan(proxd_source, stable);

    /// One destination the install has moved, recorded once its step is done.
    struct Moved {
        dest: PathBuf,
        /// The name its old file was moved aside to, if it had one.
        aside: Option<PathBuf>,
        /// A new file was renamed in.
        new_in: bool,
    }
    let mut staged: Vec<PathBuf> = Vec::new();
    let mut moved: Vec<Moved> = Vec::new();
    let outcome = (|| -> Result<(), AppError> {
        for (src, dest) in &installs {
            let tmp = dest.with_extension("tmp");
            staged.push(tmp.clone());
            stage_executable_copy(src, &tmp)?;
        }
        let steps = stale
            .iter()
            .map(|dest| (dest, false))
            .chain(installs.iter().map(|(_, dest)| (dest, true)));
        for (dest, install) in steps {
            let aside = match std::fs::symlink_metadata(dest) {
                Ok(m) if m.is_dir() => {
                    return Err(AppError::local(
                        "io",
                        format!("{} is a directory", dest.display()),
                    ));
                }
                Ok(_) => {
                    let aside = free_aside_name(dest)?;
                    rename(dest, &aside).map_err(|e| {
                        AppError::local("io", format!("move aside {}: {e}", dest.display()))
                    })?;
                    Some(aside)
                }
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
                Err(e) => {
                    return Err(AppError::local(
                        "io",
                        format!("stat {}: {e}", dest.display()),
                    ));
                }
            };
            let installed = install.then(|| rename(&dest.with_extension("tmp"), dest));
            moved.push(Moved {
                dest: dest.clone(),
                aside,
                new_in: matches!(installed, Some(Ok(()))),
            });
            if let Some(Err(e)) = installed {
                return Err(AppError::local(
                    "io",
                    format!("install {}: {e}", dest.display()),
                ));
            }
        }
        Ok(())
    })();
    let Err(error) = outcome else {
        // Best effort: an aside file left behind is a name nothing runs.
        for aside in moved.iter().filter_map(|m| m.aside.as_ref()) {
            let _ = std::fs::remove_file(aside);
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
        return Ok(());
    };
    let mut unrestored: Vec<String> = Vec::new();
    for m in moved.iter().rev() {
        let restored = if let Some(aside) = &m.aside {
            rename(aside, &m.dest)
        } else if m.new_in {
            std::fs::remove_file(&m.dest)
        } else {
            Ok(())
        };
        if let Err(e) = restored {
            unrestored.push(format!("{}: {e}", m.dest.display()));
        }
    }
    // A temp already renamed into place is simply gone; one left is a name
    // nothing runs.
    for tmp in &staged {
        let _ = std::fs::remove_file(tmp);
    }
    if unrestored.is_empty() {
        return Err(whole(error));
    }
    Err(InstallFailed {
        error: AppError::local(
            "io",
            format!(
                "{}; putting the old files back also failed ({}), so {} may hold a mixed set",
                error.message,
                unrestored.join("; "),
                dir.display()
            ),
        ),
        set_whole: false,
    })
}

/// The name [`deploy_bundled_copies`] moves `dest`'s old file aside to: the
/// first of `<dest>.prev`, `<dest>.prev-1`, `<dest>.prev-2`, … that nothing
/// holds. An existing `.prev` is an earlier unfinished install's copy of the
/// older build — the file a by-hand recovery puts back
/// (`docs/architecture/linux-packaging.md`) — so a later install must never
/// rename over it (#665 delta). A name that cannot be stat'ed fails the
/// install rather than being guessed free. (A name taken between the check
/// and the rename would still be replaced: `std::fs::rename` has no
/// no-replace form, and the dir is the user's own.)
fn free_aside_name(dest: &Path) -> Result<PathBuf, AppError> {
    let candidates = std::iter::once(dest.with_extension("prev"))
        .chain((1..=u32::MAX).map(|n| dest.with_extension(format!("prev-{n}"))));
    for candidate in candidates {
        match std::fs::symlink_metadata(&candidate) {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(candidate),
            Ok(_) => {}
            Err(e) => {
                return Err(AppError::local(
                    "io",
                    format!("stat {}: {e}", candidate.display()),
                ));
            }
        }
    }
    Err(AppError::local(
        "io",
        format!("no free name to move {} aside to", dest.display()),
    ))
}

/// A failed [`deploy_bundled_copies`] (or the unit write after it).
#[derive(Debug)]
struct InstallFailed {
    error: AppError,
    /// The stable dir holds ONE build's whole set — the old one put back, or
    /// the new one already in — so the daemon may be started on it.
    set_whole: bool,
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

/// Run `systemctl --user` with args; its stdout on exit 0, else trimmed
/// stderr. Callers ignore the error for best-effort stop/disable.
fn systemctl(args: &[&str]) -> Result<String, String> {
    let out = Command::new("systemctl")
        .arg("--user")
        .args(args)
        .output()
        .map_err(|e| e.to_string())?;
    if out.status.success() {
        Ok(String::from_utf8_lossy(&out.stdout).into_owned())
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

/// The program the unit starts, as systemd has it: `busctl` prints the
/// property as JSON. `None` when it cannot be asked or says nothing.
fn unit_program() -> Option<PathBuf> {
    let out = Command::new("busctl")
        .args(["--user", "--json=short", "get-property"])
        .args([
            "org.freedesktop.systemd1",
            "/org/freedesktop/systemd1/unit/proxd_2eservice",
            "org.freedesktop.systemd1.Service",
            "ExecStart",
        ])
        .output()
        .ok()?;
    exec_start_program(std::str::from_utf8(&out.stdout).ok()?)
}

/// The Settings notice for an enabled unit whose program is gone: a stable
/// copy that was removed, or a path in an AppImage's mount that an earlier
/// build wrote. Another program that is there is the operator's business
/// (decision 3), so it says nothing of it.
fn unit_notice(program: Option<PathBuf>) -> Option<String> {
    match login_item(program, None) {
        item @ LoginItem::Gone(_) => login_item_notice(&item, false),
        _ => None,
    }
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

/// Write + (re-)enable the unit pointing at the given `proxd`: `enable()`
/// when `refresh` is false, `proxd_refresh()` when true ([`deploy_unit_at_guarded`]
/// says what each may change). A *bundled* `proxd` runs from the stable copy
/// (the `$APPDIR` FUSE mount it resolves to is gone once the app exits); an
/// *external* one is run in place and never copied. The `Some` notice is
/// [`deploy_unit_at_guarded`]'s.
fn deploy_unit(
    proxd_source: &Path,
    is_bundled: bool,
    refresh: bool,
) -> Result<Option<String>, AppError> {
    let one = one_at_a_time(&DAEMON_OPS)?;
    deploy_unit_guarded(proxd_source, is_bundled, refresh, &one)
}

/// A refresh already holds the operation lock from before its version read.
fn deploy_unit_guarded(
    proxd_source: &Path,
    is_bundled: bool,
    refresh: bool,
    one: &MutexGuard<'_, ()>,
) -> Result<Option<String>, AppError> {
    ensure_default_config()?;
    deploy_unit_at_guarded(
        proxd_source,
        is_bundled,
        refresh,
        &stable_proxd_path()?,
        &unit_path()?,
        one,
        &mut systemctl,
        &mut |from: &Path, to: &Path| std::fs::rename(from, to),
    )
}

/// Whether the unit's daemon may be running, for the refresh's stop and
/// `enable()`'s hands-off rule: systemd's `ActiveState` is anything but
/// `inactive` or `failed`. `is-active` answers success only for `active` (and
/// `reloading`), so a unit in `activating` — above all `Restart=on-failure`'s
/// `auto-restart` wait, which runs the files in place again any moment — or
/// `deactivating` read as stopped. An unreadable state counts as running: the
/// safe direction is a stop the refresh did not need, or `enable()` leaving
/// the files alone.
fn unit_running(systemctl: &mut dyn FnMut(&[&str]) -> Result<String, String>) -> bool {
    match active_state(systemctl) {
        Ok(state) => !matches!(state.trim(), "inactive" | "failed"),
        Err(_) => true,
    }
}

/// systemd's `ActiveState` of the unit.
fn active_state(
    systemctl: &mut dyn FnMut(&[&str]) -> Result<String, String>,
) -> Result<String, String> {
    systemctl(&["show", "--property=ActiveState", "--value", UNIT_NAME])
}

/// Whether a refresh here replaces the daemon the app is connected to
/// (launchd.rs's twin): the unit runs, the connected daemon is the one of the
/// default state dir, which the unit's bare `proxd` uses, and the unit starts
/// no other program that is there. Another state dir's daemon would stay as it
/// is while the unit's sandboxes end. One started by hand on the DEFAULT state
/// dir is not told apart while the unit, which cannot run beside it, keeps
/// restarting (linux-packaging.md, "known limits").
///
/// A state that cannot be read counts as NOT running here, unlike in
/// [`unit_running`]: the safe direction is no offer. The same holds for a
/// program that systemd does not tell: it may be the operator's own. One that
/// is gone, or in the folder of an AppImage's run (an earlier build wrote such
/// units), does not count against the refresh, which repairs it. One in a
/// folder that a person unpacked is theirs, unless this app runs from it: then
/// it is `bundled`, this app's own.
fn refresh_reaches_it(
    state: Result<String, String>,
    program: Option<PathBuf>,
    stable: &Path,
    bundled: &Path,
    default_daemon: bool,
) -> bool {
    let runs = state.is_ok_and(|s| !matches!(s.trim(), "" | "inactive" | "failed"));
    let own = match login_item(program, Some(stable)) {
        LoginItem::Own | LoginItem::Gone(_) => true,
        LoginItem::Other(program) => in_an_appimage(&program, None, Some(bundled)),
        LoginItem::Unknown => false,
    };
    runs && default_daemon && own
}

/// The resolved `proxd`, and whether a refresh may replace the daemon
/// connected `at` with it: only the bundled one, and only where
/// [`refresh_reaches_it`].
fn resolve_refresh(at: Option<&ConnectedAt>) -> Option<(PathBuf, bool)> {
    let (proxd, is_bundled) = resolve_proxd()?;
    let reaches = is_bundled
        && refresh_reaches_it(
            active_state(&mut systemctl),
            unit_program(),
            &stable_proxd_path().ok()?,
            &proxd,
            is_default_daemon(at),
        );
    Some((proxd, reaches))
}

/// Write the unit file `ExecStart`-ing `exec_path` and reload systemd.
fn write_unit(
    unit: &Path,
    exec_path: &Path,
    systemctl: &mut dyn FnMut(&[&str]) -> Result<String, String>,
) -> Result<(), AppError> {
    let unit_dir = unit
        .parent()
        .ok_or_else(|| AppError::local("io", "unit path has no parent"))?;
    std::fs::create_dir_all(unit_dir)
        .map_err(|e| AppError::local("io", format!("create systemd user dir: {e}")))?;
    std::fs::write(unit, unit_contents(exec_path))
        .map_err(|e| AppError::local("io", format!("write unit: {e}")))?;
    systemctl(&["daemon-reload"])
        .map(drop)
        .map_err(|e| AppError::local("io", format!("systemctl --user daemon-reload: {e}")))
}

/// [`deploy_unit`] past its path resolution, with `systemctl` passed in so a
/// test can watch the order of the calls against the files.
///
/// **`enable()` (the launch-at-login toggle) never replaces an installed
/// binary** (operator ruling, 2026-10-15): it copies the bundle into the
/// stable dir only on a FIRST install — no `proxd` at the stable path — and
/// otherwise enables whatever is installed there, so a toggle can never
/// downgrade the daemon to an older AppImage's bundle. Replacing it is the
/// refresh's alone: the strictly-newer offer the Settings pane shows once the
/// daemon connects. Nor does `enable()` change what a RUNNING unit runs: an
/// active unit's files and unit file are left alone (a rewritten `ExecStart`
/// would take effect at the next `Restart=on-failure`), and it is only wired
/// to start at login (`enable --now` on an active unit starts nothing).
/// When it leaves an installed (or running) daemon in place of a bundled one
/// it says so: the `Some` notice, for the Settings pane (#665 round 1), since
/// the toggle alone reads the same either way.
///
/// **A refresh STOPS a running unit before anything moves, and starts it
/// after** (S8, gortyn/7 secreview): the daemon spawns its helper (and VMM)
/// from `<state_dir>/bin` by PATH per use, so a copy under a running daemon
/// lets an approval asked in the copy→restart window run the NEW build's
/// helper under the OLD daemon. Every running unit is stopped — a refresh
/// ends in a restart anyway — so a change to the files or to the unit file
/// alone (a moved `ExecStart`) never lands under a live daemon; "running" is
/// [`unit_running`]'s, `activating` and `deactivating` included.
///
/// On a refresh's failure: a failed stop installs nothing (the old daemon
/// keeps running); a failed install leaves the whole old set in place,
/// siblings included ([`deploy_bundled_copies`]), and the unit file
/// unrewritten, so the stopped unit is STARTED again on the old set, best
/// effort, and the install's error returned; a failed unit write or reload
/// after a good install starts the stopped unit too (the new files are whole
/// by then), and returns that error. If the old set could NOT be put back,
/// the unit is left STOPPED and the error names what was not restored: a
/// daemon down is the safe side of one started on a mixed set. (The unit
/// stays enabled, so a later login can still start that set: the double
/// fault the operator's recorded stopped-broken-install residual covers,
/// operator ruling 2026-10-15; the recovery is by hand.) `enable()`'s first
/// install, the one copy it makes, never starts a set it could not put back
/// either: it returns before `enable --now`.
///
/// Both run under `ops` ([`DAEMON_OPS`]), as do [`disable_at`] and
/// [`restart_at`]: while one holds it the others refuse before any step.
#[allow(clippy::too_many_arguments)]
fn deploy_unit_at_guarded(
    proxd_source: &Path,
    is_bundled: bool,
    refresh: bool,
    stable: &Path,
    unit: &Path,
    _one: &MutexGuard<'_, ()>,
    systemctl: &mut dyn FnMut(&[&str]) -> Result<String, String>,
    rename: &mut dyn FnMut(&Path, &Path) -> std::io::Result<()>,
) -> Result<Option<String>, AppError> {
    let exec_path = exec_path_for(proxd_source, is_bundled, stable);
    let running = unit_running(systemctl);
    if !refresh {
        let installed = !matches!(std::fs::symlink_metadata(&exec_path),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound);
        if !running {
            if is_bundled && !installed {
                deploy_bundled_copies(proxd_source, &exec_path, rename).map_err(|f| f.error)?;
            }
            write_unit(unit, &exec_path, systemctl)?;
        }
        systemctl(&["enable", "--now", UNIT_NAME])
            .map_err(|e| AppError::local("io", format!("systemctl --user enable --now: {e}")))?;
        // Neutral on purpose (#665 delta): the kept daemon may be newer than,
        // equal to, or older than the bundle, and only the refresh offer —
        // once the app is connected to it — compares versions.
        let kept = if !is_bundled {
            None
        } else if installed {
            Some(format!("the installed daemon at {}", exec_path.display()))
        } else if running {
            Some("the running daemon as it is".to_string())
        } else {
            None
        };
        return Ok(kept.map(|kept| {
            format!("Using {kept}; Refresh updates it when the app offers a newer one.")
        }));
    }
    let stopped = running;
    if stopped {
        systemctl(&["stop", UNIT_NAME])
            .map_err(|e| AppError::local("io", format!("systemctl --user stop: {e}")))?;
    }
    // Only a bundled proxd is copied; an external one is run in place (and never
    // overwritten — future/0028 defer-to-external).
    let installed = if is_bundled {
        deploy_bundled_copies(proxd_source, &exec_path, rename)
    } else {
        Ok(())
    }
    .and_then(|()| {
        write_unit(unit, &exec_path, systemctl).map_err(|error| InstallFailed {
            error,
            set_whole: true,
        })
    });
    if let Err(InstallFailed { error, set_whole }) = installed {
        if !set_whole {
            // Never START a set that may be mixed; the install's error names
            // each file that was not put back.
            return Err(AppError::local(
                "io",
                format!("{}; the daemon was left stopped", error.message),
            ));
        }
        if stopped {
            // Never leave the daemon down because an update failed; its
            // error, if any, rides the install's.
            if let Err(start) = systemctl(&["start", UNIT_NAME]) {
                return Err(AppError::local(
                    "io",
                    format!(
                        "{}; restarting the stopped unit also failed: {start}",
                        error.message
                    ),
                ));
            }
        }
        return Err(error);
    }
    systemctl(&["restart", UNIT_NAME])
        .map(|_| None)
        .map_err(|e| AppError::local("io", format!("systemctl --user restart: {e}")))
}

/// Turn launch-at-login on; the `Some` notice is [`deploy_unit_at_guarded`]'s.
fn enable() -> Result<Option<String>, AppError> {
    let (proxd, is_bundled) = resolve_proxd().ok_or_else(|| {
        AppError::local(
            "unavailable",
            "no proxd found to manage (install proxd, set PROXENOS_PROXD, or run the packaged app)",
        )
    })?;
    deploy_unit(&proxd, is_bundled, false)
}

fn disable() -> Result<(), AppError> {
    disable_at(&unit_path()?, &DAEMON_OPS, &mut systemctl)
}

/// [`disable`] past its path resolution, under `ops` ([`DAEMON_OPS`]).
fn disable_at(
    unit: &Path,
    ops: &Mutex<()>,
    systemctl: &mut dyn FnMut(&[&str]) -> Result<String, String>,
) -> Result<(), AppError> {
    let _one = one_at_a_time(ops)?;
    // Best-effort stop + disable (a not-loaded unit is not a failure), remove
    // the unit file, then reload so systemd forgets it.
    let _ = systemctl(&["disable", "--now", UNIT_NAME]);
    if unit.exists() {
        std::fs::remove_file(unit)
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
/// Both answers now come from systemd, the only thing that knows. `async`: it
/// starts programs, and a slow one must not stop the window.
#[tauri::command(async)]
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
    let registered = is_enabled();
    Ok(LaunchAgentStatus {
        available: proxd.is_some(),
        registered,
        running: is_active(),
        proxd_path,
        notice: unit_notice(registered.then(unit_program).flatten()),
    })
}

/// Turn launch-at-login on or off; resolves to the new status, with
/// `enable()`'s notice when it kept an installed daemon. Async, with the
/// work on a blocking thread: a sync command runs on the main thread, and
/// `systemctl` waits out the old daemon's shutdown drain (launchd.rs twin).
#[tauri::command]
pub async fn launch_agent_set(enabled: bool) -> Result<LaunchAgentStatus, AppError> {
    tauri::async_runtime::spawn_blocking(move || {
        let notice = if enabled {
            enable()?
        } else {
            disable()?;
            None
        };
        let status = launch_agent_status()?;
        Ok(LaunchAgentStatus {
            notice: notice.or(status.notice),
            ..status
        })
    })
    .await
    .map_err(|e| AppError::local("io", format!("launch-at-login task: {e}")))?
}

/// Decision-4: compare the running daemon's version (passed from the connected
/// session) to the version the app would (re)deploy, and report whether a refresh
/// is offered. Offered ONLY when the app's bundled `proxd` is STRICTLY NEWER than
/// the running one — never for an externally-managed `proxd`, never for a daemon
/// that the unit does not run ([`refresh_reaches_it`]), and never as a
/// DOWNGRADE (PR #41 review: the old plain `!=` would offer to revert a *newer*
/// running daemon — e.g. an external/dogfood proxd ahead of the app's bundle — to
/// the older bundled copy, dropping live sessions, and the banner's "older than"
/// copy was backwards in that case).
///
/// On a blocking thread: it starts programs, and a slow one must not stop the
/// window.
#[tauri::command]
pub async fn proxd_refresh_status(
    state: tauri::State<'_, DaemonState>,
    running_version: Option<String>,
) -> Result<ProxdRefreshState, AppError> {
    let at = crate::daemon::connected_at(&state).await;
    tauri::async_runtime::spawn_blocking(move || {
        refresh_state(resolve_refresh(at.as_ref()), running_version)
    })
    .await
    .map_err(|e| AppError::local("io", format!("refresh status task: {e}")))
}

/// Decision-4: refresh the service to the app's bundled `proxd` (rewrite the
/// unit at the resolved path + restart). Refuses for an externally-managed
/// `proxd` — the app never overrides an operator-provided binary (decision 3)
/// — for a connected daemon that the unit does not run, and unless the bundle is
/// strictly newer than the connected daemon ([`refresh_at`]). A restart drops
/// live sessions, so this is
/// operator-initiated (an offer), not automatic. The restart waits out the old
/// daemon's drain, so the work runs on a blocking thread, never the main one.
#[tauri::command]
pub async fn proxd_refresh(
    state: tauri::State<'_, DaemonState>,
) -> Result<LaunchAgentStatus, AppError> {
    // Claim the operation before taking the snapshot: another refresh may
    // replace the daemon while this one waits for its blocking thread or
    // bundled --version subprocess. Keeping the guard through deploy makes
    // overlapping calls refuse instead of checking against an obsolete read.
    let (one, running) = start_refresh(&DAEMON_OPS, &state).await?;
    tauri::async_runtime::spawn_blocking(move || {
        refresh_at(
            &one,
            resolve_refresh(running.at.as_ref()),
            &running.version,
            &proxd_version,
            &mut |proxd: &Path| deploy_unit_guarded(proxd, true, true, &one).map(drop),
        )?;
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
        restart_at(&unit_path()?, &DAEMON_OPS, &mut systemctl)?;
        launch_agent_status()
    })
    .await
    .map_err(|e| AppError::local("io", format!("restart task: {e}")))?
}

/// [`proxd_restart`] past its path resolution, under `ops` ([`DAEMON_OPS`]).
fn restart_at(
    unit: &Path,
    ops: &Mutex<()>,
    systemctl: &mut dyn FnMut(&[&str]) -> Result<String, String>,
) -> Result<(), AppError> {
    let _one = one_at_a_time(ops)?;
    if !unit.exists() {
        return Err(AppError::local(
            "unavailable",
            "the daemon isn't running as the user service — restart it manually",
        ));
    }
    systemctl(&["restart", UNIT_NAME])
        .map(drop)
        .map_err(|e| AppError::local("io", format!("systemctl --user restart: {e}")))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::proxd_refresh::refresh_offered;

    /// Acquire as `deploy_unit` does, with scratch paths and an isolated lock.
    #[allow(clippy::too_many_arguments)]
    fn deploy_unit_at(
        proxd_source: &Path,
        is_bundled: bool,
        refresh: bool,
        stable: &Path,
        unit: &Path,
        ops: &Mutex<()>,
        systemctl: &mut dyn FnMut(&[&str]) -> Result<String, String>,
        rename: &mut dyn FnMut(&Path, &Path) -> std::io::Result<()>,
    ) -> Result<Option<String>, AppError> {
        let one = one_at_a_time(ops)?;
        deploy_unit_at_guarded(
            proxd_source,
            is_bundled,
            refresh,
            stable,
            unit,
            &one,
            systemctl,
            rename,
        )
    }

    /// The refresh replaces the unit's daemon, so it is offered only where that
    /// is the connected one.
    #[test]
    fn a_newer_bundle_is_offered_where_the_unit_is_the_connected_daemon() {
        let dir = tempfile::tempdir().unwrap();
        let stable = dir.path().join("proxd");
        let another = dir.path().join("another-proxd");
        std::fs::write(&stable, b"").unwrap();
        std::fs::write(&another, b"").unwrap();
        let in_appimage = |root: &str| {
            let root = dir.path().join(root);
            let program = root.join("usr/bin/proxd");
            std::fs::create_dir_all(program.parent().unwrap()).unwrap();
            std::fs::write(&program, b"").unwrap();
            std::fs::write(root.join("AppRun"), b"").unwrap();
            Some(program)
        };
        let mounted = in_appimage(".mount_Proxenab12CD");
        // Unpacked by a person: the one this app runs from, and another one.
        let ours = in_appimage("ours/squashfs-root");
        let bundled_proxd = ours.clone().unwrap();
        let unpacked = in_appimage("squashfs-root");
        let own = Some(stable.clone());
        let gone = Some(dir.path().join("mount/usr/bin/proxd"));
        // (row, the unit's ActiveState, its program, the default state dir's
        // daemon, the bundle's version, offered) against a running 0.31.1
        let rows = [
            ("newer", Ok("active"), &own, true, "0.31.2", true),
            ("equal", Ok("active"), &own, true, "0.31.1", false),
            ("restarts", Ok("activating"), &own, true, "0.31.2", true),
            ("no unit", Ok("inactive"), &own, true, "0.31.2", false),
            ("failed", Ok("failed"), &own, true, "0.31.2", false),
            ("no state", Ok(""), &own, true, "0.31.2", false),
            ("unreadable", Err("no bus"), &own, true, "0.31.2", false),
            ("not its daemon", Ok("active"), &own, false, "0.31.2", false),
            (
                "another program",
                Ok("active"),
                &Some(another),
                true,
                "0.31.2",
                false,
            ),
            ("gone", Ok("active"), &gone, true, "0.31.2", true),
            ("in a mount", Ok("active"), &mounted, true, "0.31.2", true),
            (
                "its own, unpacked",
                Ok("active"),
                &ours,
                true,
                "0.31.2",
                true,
            ),
            ("unpacked", Ok("active"), &unpacked, true, "0.31.2", false),
            ("not told", Ok("active"), &None, true, "0.31.2", false),
        ];
        for (row, state, program, default_daemon, bundled, want) in rows {
            let state = state
                .map(|s: &str| format!("{s}\n"))
                .map_err(str::to_string);
            let reaches = refresh_reaches_it(
                state,
                program.clone(),
                &stable,
                &bundled_proxd,
                default_daemon,
            );
            assert_eq!(
                refresh_offered(!reaches, Some("0.31.1"), Some(bundled)),
                want,
                "{row}"
            );
        }
    }

    /// Only a unit whose program is gone gets the notice; one that starts
    /// another `proxd` than the app's may be the operator's own.
    #[test]
    fn a_unit_whose_program_is_gone_says_so() {
        let dir = tempfile::tempdir().unwrap();
        let there = dir.path().join("proxd");
        std::fs::write(&there, b"").unwrap();
        assert_eq!(unit_notice(Some(there)), None);
        assert_eq!(unit_notice(None), None);
        let said = unit_notice(Some(dir.path().join("mount/usr/bin/proxd"))).unwrap();
        assert!(said.contains("no longer there"), "{said}");
        assert!(said.contains("off and on again"), "{said}");
    }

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
    fn deploy_proxd_copy_copies_and_marks_executable() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let src = dir.path().join("src-proxd");
        std::fs::write(&src, b"#!/bin/sh\necho hi\n").unwrap();
        // Non-executable source + a not-yet-existing nested dest dir.
        let dest = dir.path().join("bin/proxd");
        deploy_bundled_copies(&src, &dest, &mut fs_rename).unwrap();
        assert!(dest.exists());
        let mode = std::fs::metadata(&dest).unwrap().permissions().mode();
        assert_eq!(mode & 0o111, 0o111, "the copied proxd must be executable");
        // A re-copy (the refresh path) overwrites an existing dest in place.
        std::fs::write(&src, b"#!/bin/sh\necho hi2\n").unwrap();
        deploy_bundled_copies(&src, &dest, &mut fs_rename).unwrap();
        assert_eq!(std::fs::read(&dest).unwrap(), b"#!/bin/sh\necho hi2\n");
        // No leftover temp file beside the dest.
        assert!(!dest.with_extension("tmp").exists());
    }

    /// The bundled VMM and YubiKey helper ride with the bundled proxd to the
    /// stable dir (where the daemon looks beside its executable), executable;
    /// a later bundle without one removes the stale copy rather than leaving
    /// another build's in place, and leaves the other sibling alone.
    #[test]
    fn deploy_bundled_copies_carries_the_vmm_and_the_helper_and_drops_a_stale_one() {
        use std::os::unix::fs::PermissionsExt;
        for name in ["firecracker", "proxenos-factor"] {
            let dir = tempfile::tempdir().unwrap();
            let appdir_bin = dir.path().join("AppDir/usr/bin");
            std::fs::create_dir_all(&appdir_bin).unwrap();
            let proxd = appdir_bin.join("proxd");
            std::fs::write(&proxd, b"proxd").unwrap();
            for sibling in BUNDLED_SIBLINGS {
                std::fs::write(appdir_bin.join(sibling), sibling).unwrap();
            }
            let stable = dir.path().join("state/bin/proxd");

            deploy_bundled_copies(&proxd, &stable, &mut fs_rename).unwrap();
            let copy = dir.path().join("state/bin").join(name);
            assert_eq!(std::fs::read(&copy).unwrap(), name.as_bytes());
            let mode = std::fs::metadata(&copy).unwrap().permissions().mode();
            assert_eq!(mode & 0o111, 0o111, "the copied {name} must be executable");

            // A bundle without it: proxd still deploys, the stale copy goes,
            // and the other sibling stays.
            std::fs::remove_file(appdir_bin.join(name)).unwrap();
            deploy_bundled_copies(&proxd, &stable, &mut fs_rename).unwrap();
            assert!(stable.exists());
            assert!(
                !copy.exists(),
                "a stale {name} from an earlier bundle must not linger"
            );
            for other in BUNDLED_SIBLINGS.iter().filter(|s| **s != name) {
                assert!(
                    dir.path().join("state/bin").join(other).exists(),
                    "{other} kept"
                );
            }
            // And again, with nothing to remove: not an error.
            deploy_bundled_copies(&proxd, &stable, &mut fs_rename).unwrap();
        }
    }

    /// S8 (gortyn/7 secreview): an update is all-or-nothing for `proxd`. A
    /// failure staging a sibling, installing one, or removing a stale one
    /// leaves the OLD `proxd` in place (proxd is renamed last), with no staged
    /// temp left behind — never a new `proxd` beside an old build's helper.
    /// Each fault is a directory where a file goes, so it fails even as root.
    #[test]
    fn a_failed_sibling_leaves_the_old_proxd_in_place() {
        let rows: [(&str, &str, bool); 3] = [
            // (row, the directory planted in state/bin, bundle carries the helper)
            ("staging the helper fails", "proxenos-factor.tmp", true),
            ("installing the helper fails", "proxenos-factor", true),
            ("removing a stale helper fails", "proxenos-factor", false),
        ];
        for (row, planted, carries_helper) in rows {
            let dir = tempfile::tempdir().unwrap();
            let appdir_bin = dir.path().join("AppDir/usr/bin");
            std::fs::create_dir_all(&appdir_bin).unwrap();
            let proxd = appdir_bin.join("proxd");
            let state_bin = dir.path().join("state/bin");
            let stable = state_bin.join("proxd");

            // Build A, installed whole.
            std::fs::write(&proxd, b"proxd-a").unwrap();
            for sibling in BUNDLED_SIBLINGS {
                std::fs::write(appdir_bin.join(sibling), format!("{sibling}-a")).unwrap();
            }
            deploy_bundled_copies(&proxd, &stable, &mut fs_rename).unwrap();

            // Build B, with the fault planted.
            std::fs::write(&proxd, b"proxd-b").unwrap();
            std::fs::write(appdir_bin.join("firecracker"), b"firecracker-b").unwrap();
            if carries_helper {
                std::fs::write(appdir_bin.join("proxenos-factor"), b"proxenos-factor-b").unwrap();
            } else {
                std::fs::remove_file(appdir_bin.join("proxenos-factor")).unwrap();
            }
            let fault = state_bin.join(planted);
            let _ = std::fs::remove_file(&fault);
            std::fs::create_dir_all(fault.join("occupied")).unwrap();

            assert!(
                deploy_bundled_copies(&proxd, &stable, &mut fs_rename).is_err(),
                "{row}: the update must fail"
            );
            assert_eq!(
                std::fs::read(&stable).unwrap(),
                b"proxd-a",
                "{row}: build A's proxd must stay in place"
            );
            assert!(
                !stable.with_extension("tmp").exists(),
                "{row}: no staged proxd left behind"
            );
            if planted.ends_with(".tmp") {
                // Nothing moved: build A's whole set is intact, and the one
                // staged sibling is gone again.
                for sibling in BUNDLED_SIBLINGS {
                    assert_eq!(
                        std::fs::read(state_bin.join(sibling)).unwrap(),
                        format!("{sibling}-a").as_bytes(),
                        "{row}: build A's {sibling} untouched"
                    );
                }
                assert!(
                    !state_bin.join("firecracker.tmp").exists(),
                    "{row}: no staged firecracker left behind"
                );
            }
        }
    }

    /// S8, the rollback (gortyn/7 secreview): a failure AFTER siblings have
    /// moved puts the whole old set back — each replaced sibling's old bytes,
    /// a stale one removed for the update, and no sibling new to the set —
    /// with no `.tmp` or aside file left (the planted fault aside). A planted
    /// fault is a non-empty directory, so it fails even as root; `proxd`'s
    /// step fails at the rename moving build A's `proxd` aside, once both
    /// siblings are in (`None` below; #665 delta: a planted `proxd.prev` no
    /// longer fails it, since the move-aside takes the next free name).
    #[test]
    fn a_failed_install_puts_the_whole_old_set_back() {
        let both: &[&str] = &BUNDLED_SIBLINGS;
        // (row, the directory planted in state/bin, A's siblings, B's)
        type Row<'a> = (&'a str, Option<&'a str>, &'a [&'a str], &'a [&'a str]);
        let rows: [Row; 4] = [
            ("proxd's step fails", None, both, both),
            (
                "the helper's step fails",
                Some("proxenos-factor"),
                both,
                both,
            ),
            (
                "proxd's step fails, B adds the VMM",
                None,
                &["proxenos-factor"],
                both,
            ),
            (
                "proxd's step fails, B drops the helper",
                None,
                both,
                &["firecracker"],
            ),
        ];
        for (row, planted, a_set, b_set) in rows {
            let dir = tempfile::tempdir().unwrap();
            let appdir_bin = dir.path().join("AppDir/usr/bin");
            std::fs::create_dir_all(&appdir_bin).unwrap();
            let proxd = appdir_bin.join("proxd");
            let state_bin = dir.path().join("state/bin");
            let stable = state_bin.join("proxd");
            let carry = |tag: &str, set: &[&str]| {
                std::fs::write(&proxd, format!("proxd-{tag}")).unwrap();
                for sibling in BUNDLED_SIBLINGS {
                    let path = appdir_bin.join(sibling);
                    if set.contains(&sibling) {
                        std::fs::write(&path, format!("{sibling}-{tag}")).unwrap();
                    } else {
                        let _ = std::fs::remove_file(&path);
                    }
                }
            };

            carry("a", a_set);
            deploy_bundled_copies(&proxd, &stable, &mut fs_rename).unwrap();
            carry("b", b_set);
            let fault = planted.map(|name| state_bin.join(name));
            if let Some(fault) = &fault {
                let _ = std::fs::remove_file(fault);
                std::fs::create_dir_all(fault.join("occupied")).unwrap();
            }
            let mut rename = |from: &Path, to: &Path| {
                if fault.is_none() && from == stable {
                    return Err(std::io::Error::other("planted move-aside fault"));
                }
                std::fs::rename(from, to)
            };

            assert!(
                deploy_bundled_copies(&proxd, &stable, &mut rename).is_err(),
                "{row}: the update must fail"
            );
            assert_eq!(
                std::fs::read(&stable).unwrap(),
                b"proxd-a",
                "{row}: build A's proxd"
            );
            for sibling in BUNDLED_SIBLINGS.into_iter().filter(|s| Some(*s) != planted) {
                let path = state_bin.join(sibling);
                if a_set.contains(&sibling) {
                    assert_eq!(
                        std::fs::read(&path).unwrap(),
                        format!("{sibling}-a").as_bytes(),
                        "{row}: build A's {sibling} back in place"
                    );
                } else {
                    assert!(!path.exists(), "{row}: B's new {sibling} removed again");
                }
            }
            let mut left: Vec<String> = std::fs::read_dir(&state_bin)
                .unwrap()
                .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
                .filter(|name| Some(name.as_str()) != planted)
                .collect();
            left.sort();
            let mut want: Vec<String> = a_set
                .iter()
                .copied()
                .chain(["proxd"])
                .filter(|name| Some(*name) != planted)
                .map(str::to_string)
                .collect();
            want.sort();
            assert_eq!(left, want, "{row}: nothing but build A's set left");
        }
    }

    /// #665 delta: an earlier unfinished install's `<name>.prev` — the older
    /// build's copy the user is told to restore — is never renamed over,
    /// restored or removed. A refresh moves the files it replaces aside to
    /// the next free name (`<name>.prev-1`) instead, and removes exactly those
    /// once it succeeds; a failed one puts the old set back from exactly
    /// those names.
    #[test]
    fn an_earlier_leftover_prev_is_never_renamed_over() {
        for fails in [false, true] {
            let rig = Rig::new();
            rig.bundle("a");
            deploy_bundled_copies(&rig.appdir_bin.join("proxd"), &rig.stable, &mut fs_rename)
                .unwrap();
            for name in BUNDLED_SIBLINGS.into_iter().chain(["proxd"]) {
                std::fs::write(
                    rig.stable.with_file_name(format!("{name}.prev")),
                    format!("{name}-old"),
                )
                .unwrap();
            }
            rig.bundle("b");
            let stable = rig.stable.clone();
            let mut rename = |from: &Path, to: &Path| {
                if fails && from == stable {
                    return Err(std::io::Error::other("planted move-aside fault"));
                }
                std::fs::rename(from, to)
            };
            let out =
                deploy_bundled_copies(&rig.appdir_bin.join("proxd"), &rig.stable, &mut rename);
            assert_eq!(out.is_err(), fails, "fails={fails}: {out:?}");
            let tag = if fails { "a" } else { "b" };
            for name in BUNDLED_SIBLINGS.into_iter().chain(["proxd"]) {
                assert_eq!(
                    std::fs::read(rig.stable.with_file_name(name)).unwrap(),
                    format!("{name}-{tag}").as_bytes(),
                    "fails={fails}: build {tag}'s {name}"
                );
                assert_eq!(
                    std::fs::read(rig.stable.with_file_name(format!("{name}.prev"))).unwrap(),
                    format!("{name}-old").as_bytes(),
                    "fails={fails}: the leftover {name}.prev is untouched"
                );
                assert!(
                    !rig.stable.with_file_name(format!("{name}.prev-1")).exists(),
                    "fails={fails}: this install's own aside {name}.prev-1 is gone"
                );
            }
        }
    }

    /// A bundle in a temp dir, a stable dir to install it into, a unit path,
    /// and a fake `systemctl` that records each call with the stable `proxd`
    /// and helper it would act on at that moment.
    struct Rig {
        _dir: tempfile::TempDir,
        appdir_bin: PathBuf,
        stable: PathBuf,
        unit: PathBuf,
        ops: Mutex<()>,
    }

    /// One fake `systemctl` call: its args, then the stable `proxd` and
    /// helper on disk when it ran (empty when absent).
    type Call = (String, String, String);

    impl Rig {
        fn new() -> Self {
            let dir = tempfile::tempdir().unwrap();
            let appdir_bin = dir.path().join("AppDir/usr/bin");
            std::fs::create_dir_all(&appdir_bin).unwrap();
            let stable = dir.path().join("state/bin/proxd");
            let unit = dir.path().join("config/systemd/user").join(UNIT_NAME);
            Self {
                _dir: dir,
                appdir_bin,
                stable,
                unit,
                ops: Mutex::new(()),
            }
        }

        /// Put build `tag`'s proxd and siblings in the bundle.
        fn bundle(&self, tag: &str) {
            std::fs::write(self.appdir_bin.join("proxd"), format!("proxd-{tag}")).unwrap();
            for sibling in BUNDLED_SIBLINGS {
                std::fs::write(self.appdir_bin.join(sibling), format!("{sibling}-{tag}")).unwrap();
            }
        }

        /// `deploy_unit_at` for the bundle, systemd reporting the unit's
        /// `ActiveState` as `state`.
        fn deploy(
            &self,
            refresh: bool,
            state: &str,
        ) -> (Result<Option<String>, AppError>, Vec<Call>) {
            self.deploy_renaming(refresh, state, &mut fs_rename)
        }

        /// [`Rig::deploy`] with every rename the install makes going through
        /// `rename`.
        fn deploy_renaming(
            &self,
            refresh: bool,
            state: &str,
            rename: &mut dyn FnMut(&Path, &Path) -> std::io::Result<()>,
        ) -> (Result<Option<String>, AppError>, Vec<Call>) {
            let mut calls: Vec<Call> = Vec::new();
            let mut fake = self.fake_systemctl(state, &mut calls);
            let out = deploy_unit_at(
                &self.appdir_bin.join("proxd"),
                true,
                refresh,
                &self.stable,
                &self.unit,
                &self.ops,
                &mut fake,
                rename,
            );
            drop(fake);
            (out, calls)
        }

        /// A fake `systemctl` reporting `ActiveState` `state`, recording
        /// each call into `calls`. [`UNREADABLE`] makes `show` itself fail.
        fn fake_systemctl<'a>(
            &self,
            state: &'a str,
            calls: &'a mut Vec<Call>,
        ) -> impl FnMut(&[&str]) -> Result<String, String> + 'a {
            let stable = self.stable.clone();
            move |args: &[&str]| -> Result<String, String> {
                calls.push((
                    args.join(" "),
                    std::fs::read_to_string(&stable).unwrap_or_default(),
                    std::fs::read_to_string(stable.with_file_name("proxenos-factor"))
                        .unwrap_or_default(),
                ));
                match args[0] {
                    "show" if state == UNREADABLE => {
                        Err("Failed to connect to bus: No medium found".to_string())
                    }
                    "show" => Ok(format!("{state}\n")),
                    // systemctl(1): `is-active` succeeds for these two only.
                    "is-active" if !matches!(state, "active" | "reloading") => {
                        Err(state.to_string())
                    }
                    _ => Ok(String::new()),
                }
            }
        }
    }

    /// The [`Rig`] fake's `state` for a `systemctl show` that fails.
    const UNREADABLE: &str = "<show fails>";

    fn fs_rename(from: &Path, to: &Path) -> std::io::Result<()> {
        std::fs::rename(from, to)
    }

    fn call(args: &str, tag: &str) -> Call {
        (
            args.to_string(),
            format!("proxd-{tag}"),
            format!("proxenos-factor-{tag}"),
        )
    }

    /// S8, the remaining windows (gortyn/7 secreview): a refresh stops a
    /// running unit while build A's files are still in place, and starts it
    /// only once build B's whole set is. "Running" is any `ActiveState` but
    /// `inactive` and `failed` (#665 round 1): an `activating` unit — the
    /// `Restart=on-failure` wait — or a `reloading` or `deactivating` one is
    /// stopped too. A unit-file change alone (identical files) stops it as
    /// well. (`enable()` never replaces the set:
    /// `enable_never_replaces_an_installed_binary`.)
    #[test]
    fn a_running_unit_is_stopped_before_its_files_move_and_started_after() {
        let show = format!("show --property=ActiveState --value {UNIT_NAME}");
        let stop = format!("stop {UNIT_NAME}");
        let restart = format!("restart {UNIT_NAME}");
        for state in [
            "active",
            "activating",
            "reloading",
            "deactivating",
            "inactive",
            "failed",
        ] {
            let rig = Rig::new();
            rig.bundle("a");
            deploy_bundled_copies(&rig.appdir_bin.join("proxd"), &rig.stable, &mut fs_rename)
                .unwrap();
            rig.bundle("b");
            let (out, calls) = rig.deploy(true, state);
            assert!(out.is_ok(), "{state}: {out:?}");
            let want = if matches!(state, "inactive" | "failed") {
                vec![
                    call(&show, "a"),
                    call("daemon-reload", "b"),
                    call(&restart, "b"),
                ]
            } else {
                vec![
                    call(&show, "a"),
                    call(&stop, "a"),
                    call("daemon-reload", "b"),
                    call(&restart, "b"),
                ]
            };
            assert_eq!(calls, want, "{state}");
        }

        // The same build installed, only the unit file differs: the reload
        // that moves `ExecStart` happens under no daemon.
        let rig = Rig::new();
        rig.bundle("a");
        deploy_bundled_copies(&rig.appdir_bin.join("proxd"), &rig.stable, &mut fs_rename).unwrap();
        std::fs::create_dir_all(rig.unit.parent().unwrap()).unwrap();
        std::fs::write(&rig.unit, unit_contents(Path::new("/elsewhere/proxd"))).unwrap();
        let (out, calls) = rig.deploy(true, "active");
        assert!(out.is_ok(), "unit file only: {out:?}");
        assert_eq!(
            calls,
            vec![
                call(&show, "a"),
                call(&stop, "a"),
                call("daemon-reload", "a"),
                call(&restart, "a"),
            ],
            "a unit-file change alone stops the running unit"
        );
    }

    /// S8, #665 adversarial check: while a refresh holds the lock — here
    /// inside its `stop`, build A still in place and B about to move in —
    /// the launch-at-login toggle (on: `enable()`'s body; off: `disable()`'s)
    /// and Restart each refuse before any `systemctl` call or file step, so
    /// none can start the old daemon beside the new files. The refresh then
    /// finishes as it would alone; the lock is free after it and after a
    /// panicking operation.
    #[test]
    fn a_toggle_or_restart_during_a_refresh_refuses_before_any_step() {
        let rig = Rig::new();
        rig.bundle("a");
        deploy_bundled_copies(&rig.appdir_bin.join("proxd"), &rig.stable, &mut fs_rename).unwrap();
        std::fs::create_dir_all(rig.unit.parent().unwrap()).unwrap();
        std::fs::write(&rig.unit, unit_contents(&rig.stable)).unwrap();
        rig.bundle("b");

        // Each operation's systemctl calls and renames, as "<op>: <args>".
        let steps = std::cell::RefCell::new(Vec::<String>::new());
        let record = |op: &'static str| {
            let steps = &steps;
            move |args: &[&str]| -> Result<String, String> {
                steps.borrow_mut().push(format!("{op}: {}", args.join(" ")));
                Ok(if args[0] == "show" { "inactive\n" } else { "" }.to_string())
            }
        };
        let mut refusals = Vec::new();
        let out = deploy_unit_at(
            &rig.appdir_bin.join("proxd"),
            true,
            true,
            &rig.stable,
            &rig.unit,
            &rig.ops,
            &mut |args: &[&str]| {
                steps
                    .borrow_mut()
                    .push(format!("refresh: {}", args.join(" ")));
                if args[0] == "stop" {
                    let mut rename = |from: &Path, to: &Path| {
                        steps.borrow_mut().push(format!(
                            "enable: rename {} {}",
                            from.display(),
                            to.display()
                        ));
                        std::fs::rename(from, to)
                    };
                    refusals.push(
                        deploy_unit_at(
                            &rig.appdir_bin.join("proxd"),
                            true,
                            false,
                            &rig.stable,
                            &rig.unit,
                            &rig.ops,
                            &mut record("enable"),
                            &mut rename,
                        )
                        .map(drop),
                    );
                    refusals.push(disable_at(&rig.unit, &rig.ops, &mut record("disable")));
                    refusals.push(restart_at(&rig.unit, &rig.ops, &mut record("restart")));
                }
                Ok(if args[0] == "show" { "active\n" } else { "" }.to_string())
            },
            &mut fs_rename,
        );
        assert!(out.is_ok(), "the refresh itself: {out:?}");
        assert_eq!(refusals.len(), 3);
        for refused in &refusals {
            let err = refused.as_ref().expect_err("refused inside the refresh");
            assert_eq!(err.code, "unavailable");
            assert!(err.message.contains("in progress"), "{}", err.message);
        }
        assert_eq!(
            steps.take(),
            [
                format!("refresh: show --property=ActiveState --value {UNIT_NAME}"),
                format!("refresh: stop {UNIT_NAME}"),
                "refresh: daemon-reload".to_string(),
                format!("refresh: restart {UNIT_NAME}"),
            ],
            "nothing but the refresh ran a step"
        );
        assert_eq!(std::fs::read_to_string(&rig.stable).unwrap(), "proxd-b");
        assert!(rig.unit.exists(), "disable removed no unit file");

        // Free after, and free after a panic: an operation wedges none.
        restart_at(&rig.unit, &rig.ops, &mut record("restart")).unwrap();
        let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let _held = rig.ops.try_lock().unwrap();
            panic!("an operation panics holding the lock");
        }));
        restart_at(&rig.unit, &rig.ops, &mut record("restart")).unwrap();
        assert_eq!(
            steps.take(),
            [
                format!("restart: restart {UNIT_NAME}"),
                format!("restart: restart {UNIT_NAME}"),
            ]
        );
    }

    /// #665 round 1 (operator ruling 2026-10-15): `enable()` copies the
    /// bundle only on a FIRST install. With build A installed it leaves A's
    /// whole set in place and enables it, whether the unit is running or
    /// stopped — so an older AppImage's toggle can never downgrade the daemon
    /// — and a running unit's unit file is not rewritten either (it would
    /// take effect at the next auto-restart). Only a stopped unit's unit file
    /// is written. Keeping an installed daemon says so: the notice names it,
    /// neutrally — it claims nothing about which build is newer (#665
    /// delta) — and a first install has none.
    #[test]
    fn enable_never_replaces_an_installed_binary() {
        let unit_enable = format!("enable --now {UNIT_NAME}");
        let show = format!("show --property=ActiveState --value {UNIT_NAME}");
        let stale_unit = unit_contents(Path::new("/elsewhere/proxd"));
        for (row, state) in [
            ("installed, running", "active"),
            ("installed, starting again", "activating"),
            ("installed, stopped", "inactive"),
        ] {
            let active = state != "inactive";
            let rig = Rig::new();
            rig.bundle("a");
            deploy_bundled_copies(&rig.appdir_bin.join("proxd"), &rig.stable, &mut fs_rename)
                .unwrap();
            std::fs::create_dir_all(rig.unit.parent().unwrap()).unwrap();
            std::fs::write(&rig.unit, &stale_unit).unwrap();
            rig.bundle("b");
            let (out, calls) = rig.deploy(false, state);
            assert_eq!(
                out.expect(row),
                Some(format!(
                    "Using the installed daemon at {}; Refresh updates it when the app \
                     offers a newer one.",
                    rig.stable.display()
                )),
                "{row}: the notice"
            );
            let want = if active {
                vec![call(&show, "a"), call(&unit_enable, "a")]
            } else {
                vec![
                    call(&show, "a"),
                    call("daemon-reload", "a"),
                    call(&unit_enable, "a"),
                ]
            };
            assert_eq!(calls, want, "{row}");
            for name in BUNDLED_SIBLINGS.into_iter().chain(["proxd"]) {
                assert_eq!(
                    std::fs::read(rig.stable.with_file_name(name)).unwrap(),
                    format!("{name}-a").as_bytes(),
                    "{row}: build A's {name} stays installed"
                );
            }
            let want_unit = if active {
                stale_unit.clone()
            } else {
                unit_contents(&rig.stable)
            };
            assert_eq!(
                std::fs::read_to_string(&rig.unit).unwrap(),
                want_unit,
                "{row}: the unit file"
            );
        }

        // A first install: nothing at the stable path, so the bundle goes in
        // whole before the unit is reloaded and enabled.
        let rig = Rig::new();
        rig.bundle("b");
        let (out, calls) = rig.deploy(false, "inactive");
        assert_eq!(
            out.expect("first install"),
            None,
            "first install: no notice"
        );
        assert_eq!(
            calls,
            vec![
                (show.clone(), String::new(), String::new()),
                call("daemon-reload", "b"),
                call(&unit_enable, "b"),
            ],
            "first install"
        );
        assert_eq!(
            std::fs::read(rig.stable.with_file_name("firecracker")).unwrap(),
            b"firecracker-b",
            "first install: the VMM goes in with proxd"
        );
        assert_eq!(
            std::fs::read_to_string(&rig.unit).unwrap(),
            unit_contents(&rig.stable),
            "first install: the unit runs the stable copy"
        );

        // A running unit with nothing at the stable path: still no copy,
        // and the notice says the running daemon was left as it is.
        let rig = Rig::new();
        rig.bundle("b");
        let (out, _) = rig.deploy(false, "active");
        assert_eq!(
            out.expect("running, nothing installed").as_deref(),
            Some(
                "Using the running daemon as it is; Refresh updates it when the app offers a \
                 newer one."
            ),
            "running, nothing installed: the notice"
        );
        assert!(!rig.stable.exists(), "running, nothing installed: no copy");
    }

    /// #665 round 1: when systemd's `ActiveState` cannot be read, the unit
    /// counts as RUNNING — the safe direction both ways. A refresh stops it
    /// before anything moves; `enable()` is hands-off: no copy (not even a
    /// first install's), no unit-file write, only the login wiring.
    #[test]
    fn an_unreadable_active_state_counts_as_running() {
        let show = format!("show --property=ActiveState --value {UNIT_NAME}");
        let unit_enable = format!("enable --now {UNIT_NAME}");

        let rig = Rig::new();
        rig.bundle("a");
        deploy_bundled_copies(&rig.appdir_bin.join("proxd"), &rig.stable, &mut fs_rename).unwrap();
        rig.bundle("b");
        let (out, calls) = rig.deploy(true, UNREADABLE);
        assert!(out.is_ok(), "refresh: {out:?}");
        assert_eq!(
            calls,
            vec![
                call(&show, "a"),
                call(&format!("stop {UNIT_NAME}"), "a"),
                call("daemon-reload", "b"),
                call(&format!("restart {UNIT_NAME}"), "b"),
            ],
            "refresh: stopped before the files move"
        );

        let rig = Rig::new();
        rig.bundle("a");
        deploy_bundled_copies(&rig.appdir_bin.join("proxd"), &rig.stable, &mut fs_rename).unwrap();
        let stale_unit = unit_contents(Path::new("/elsewhere/proxd"));
        std::fs::create_dir_all(rig.unit.parent().unwrap()).unwrap();
        std::fs::write(&rig.unit, &stale_unit).unwrap();
        rig.bundle("b");
        let (out, calls) = rig.deploy(false, UNREADABLE);
        assert!(out.is_ok(), "enable: {out:?}");
        assert_eq!(
            calls,
            vec![call(&show, "a"), call(&unit_enable, "a")],
            "enable: no reload"
        );
        assert_eq!(
            std::fs::read_to_string(&rig.unit).unwrap(),
            stale_unit,
            "enable: the unit file is not rewritten"
        );
        assert_eq!(
            std::fs::read(&rig.stable).unwrap(),
            b"proxd-a",
            "enable: no copy"
        );

        // Nothing installed yet: still no copy, since a unit may be running.
        let rig = Rig::new();
        rig.bundle("b");
        let (out, calls) = rig.deploy(false, UNREADABLE);
        assert!(out.is_ok(), "enable, nothing installed: {out:?}");
        assert_eq!(
            calls,
            vec![
                (show.clone(), String::new(), String::new()),
                (unit_enable.clone(), String::new(), String::new()),
            ],
            "enable, nothing installed"
        );
        assert!(!rig.stable.exists(), "enable, nothing installed: no copy");
        assert!(
            !rig.unit.exists(),
            "enable, nothing installed: no unit file"
        );
    }

    /// A failed install after the stop starts the unit again on build A's set
    /// — the unit file unrewritten, no reload, no restart — and returns the
    /// install's error: an update never leaves the daemon down. Build A's set
    /// whole at the start, whether the install failed staging (nothing moved)
    /// or at `proxd`'s step (both siblings already in, then put back).
    #[test]
    fn a_failed_install_starts_the_stopped_unit_on_the_old_set() {
        // Staging fails at a non-empty directory where the helper's temp goes
        // (it fails even as root); `proxd`'s step fails at the rename moving
        // build A's `proxd` aside (a planted `proxd.prev` no longer fails it:
        // the move-aside takes the next free name).
        for planted in ["proxenos-factor.tmp/occupied", "moving proxd aside"] {
            let rig = Rig::new();
            rig.bundle("a");
            deploy_bundled_copies(&rig.appdir_bin.join("proxd"), &rig.stable, &mut fs_rename)
                .unwrap();
            rig.bundle("b");
            let fail_from = (!planted.contains('/')).then(|| rig.stable.clone());
            if fail_from.is_none() {
                std::fs::create_dir_all(rig.stable.with_file_name(planted)).unwrap();
            }
            let mut rename = |from: &Path, to: &Path| {
                if Some(from) == fail_from.as_deref() {
                    return Err(std::io::Error::other("planted move-aside fault"));
                }
                std::fs::rename(from, to)
            };
            let (out, calls) = rig.deploy_renaming(true, "active", &mut rename);
            assert!(out.is_err(), "{planted}: the install must fail");
            assert_eq!(
                calls,
                vec![
                    call(
                        &format!("show --property=ActiveState --value {UNIT_NAME}"),
                        "a"
                    ),
                    call(&format!("stop {UNIT_NAME}"), "a"),
                    call(&format!("start {UNIT_NAME}"), "a"),
                ],
                "{planted}"
            );
            assert_eq!(
                std::fs::read(rig.stable.with_file_name("firecracker")).unwrap(),
                b"firecracker-a",
                "{planted}: build A's VMM"
            );
            assert!(
                !rig.unit.exists(),
                "{planted}: the unit file is not rewritten"
            );
        }
    }

    /// When putting the old set back fails too — here build A's
    /// `firecracker.prev` cannot be renamed back after moving `proxd` aside
    /// fails — the stable dir may hold a mixed set (B's VMM beside A's
    /// `proxd`), so the unit is never STARTED, whether or not the refresh
    /// stopped it, and the error names the failed restore (operator ruling
    /// 2026-10-15: no marker, no disable; the unit stays enabled — the
    /// recorded stopped-broken-install residual).
    #[test]
    fn a_failed_rollback_leaves_the_stopped_unit_stopped() {
        let show = format!("show --property=ActiveState --value {UNIT_NAME}");
        for state in ["active", "inactive"] {
            let rig = Rig::new();
            rig.bundle("a");
            deploy_bundled_copies(&rig.appdir_bin.join("proxd"), &rig.stable, &mut fs_rename)
                .unwrap();
            rig.bundle("b");
            let stuck = rig.stable.with_file_name("firecracker.prev");
            let stable = rig.stable.clone();
            let mut rename = |from: &Path, to: &Path| {
                if from == stable {
                    return Err(std::io::Error::other("planted move-aside fault"));
                }
                if from == stuck {
                    return Err(std::io::Error::other("planted rollback fault"));
                }
                std::fs::rename(from, to)
            };
            let (out, calls) = rig.deploy_renaming(true, state, &mut rename);
            let message = out.expect_err("the install must fail").message;
            let mut want = vec![call(&show, "a")];
            if state == "active" {
                want.push(call(&format!("stop {UNIT_NAME}"), "a"));
            }
            assert_eq!(calls, want, "{state}: no start on a mixed set");
            for part in [
                "move aside",
                "planted rollback fault",
                "firecracker",
                "left stopped",
            ] {
                assert!(
                    message.contains(part),
                    "{state}: {part:?} missing from {message:?}"
                );
            }
        }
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

        deploy_bundled_copies(&proxd, &stable, &mut fs_rename).unwrap();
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
        deploy_bundled_copies(&proxd, &odd, &mut fs_rename).unwrap();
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
        deploy_bundled_copies(&proxd, &odd_given, &mut fs_rename).unwrap();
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
        deploy_bundled_copies(&proxd, &odd_resolved, &mut fs_rename).unwrap();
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
            deploy_bundled_copies(&proxd, &stable, &mut fs_rename).unwrap();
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
        deploy_bundled_copies(&proxd, &blocked, &mut fs_rename).unwrap();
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
        deploy_bundled_copies(&proxd, &via_link, &mut fs_rename).unwrap();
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
        deploy_bundled_copies(&proxd, &stable, &mut fs_rename).unwrap();
        assert_eq!(std::fs::read(&victim).unwrap(), b"untouched");
        assert!(
            std::fs::read_to_string(&profile)
                .unwrap()
                .contains("profile proxd @{proxd_paths}")
        );
        assert!(!profile.with_extension("tmp").exists());

        // A bundle with no template: the stale profile goes.
        std::fs::remove_file(share.join("proxd")).unwrap();
        deploy_bundled_copies(&proxd, &stable, &mut fs_rename).unwrap();
        assert!(!profile.exists(), "a stale profile must not linger");
        deploy_bundled_copies(&proxd, &stable, &mut fs_rename).unwrap();
    }
}
