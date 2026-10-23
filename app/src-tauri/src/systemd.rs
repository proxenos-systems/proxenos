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
//! one when the bundle carries none. The YubiKey approval helper
//! (`proxenos-factor`, gortyn/phase-7) rides the same way: the daemon resolves
//! it beside its own executable and never from `PATH` (`BUNDLED_SIBLINGS`).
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
//! resolved one and OFFERS to refresh (stop the running unit, re-copy the
//! bundled `proxd` + rewrite the unit, start it again) — `proxd_refresh_status`
//! / `proxd_refresh`. An
//! externally-managed `proxd` is never force-refreshed. The refresh is the ONLY
//! path that replaces an installed `proxd`: the launch-at-login toggle copies
//! the bundle only on a first install and never changes what a running unit
//! runs (`deploy_unit_at_guarded`).

use crate::daemon::{DaemonState, StatusWaitExpired};
use crate::types::{AppError, LaunchAgentStatus, ProxdRefreshState};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;
use tokio::sync::{Mutex, MutexGuard};

/// The systemd user-unit name (the `systemctl --user` target).
const UNIT_NAME: &str = "proxd.service";

/// The default loopback inference-endpoint address written into a freshly
/// created `config.toml` (matches launchd.rs + the daemon README example).
const DEFAULT_HTTP_LISTEN: &str = "127.0.0.1:8645";

/// The one lock every operation on the unit or its files holds: a refresh,
/// the launch-at-login toggle (either way) and a restart each run on their
/// own blocking thread, and the UI disables only the clicked button — so
/// without it a toggle or Restart during a refresh's stop→copy window started
/// the OLD daemon while the new files moved in beside it (S8, #665
/// adversarial check). The seams take it as a parameter so each test has its
/// own and threaded `cargo test` never sees another test's. The async mutex's
/// guard is Send: a refresh takes it before reading the connected version,
/// then carries it into the blocking work through the version check and deploy.
static DAEMON_OPS: Mutex<()> = Mutex::const_new(());

/// Take `ops` or refuse at once. Refuse, not wait: a waiting Restart would
/// bounce the daemon the refresh just started, dropping its sessions twice,
/// and a waiting toggle would leave its button pending for the whole drain
/// with nothing said; a refusal says why, and the retry acts on the state
/// the finished operation left. The mutex does not poison: it guards no
/// data, and every operation reads the files and unit afresh.
fn one_at_a_time(ops: &Mutex<()>) -> Result<MutexGuard<'_, ()>, AppError> {
    ops.try_lock().map_err(|_| {
        AppError::local(
            "unavailable",
            "another daemon operation (a refresh, a launch-at-login change or a restart) \
             is in progress; try again when it finishes",
        )
    })
}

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
    match systemctl(&["show", "--property=ActiveState", "--value", UNIT_NAME]) {
        Ok(state) => !matches!(state.trim(), "inactive" | "failed"),
        Err(_) => true,
    }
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
        notice: None,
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
        Ok(LaunchAgentStatus {
            notice,
            ..launch_agent_status()?
        })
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
    let refresh_available = refresh_offered(
        external,
        running_version.as_deref(),
        resolved_version.as_deref(),
    );
    Ok(ProxdRefreshState {
        running_version,
        resolved_version,
        external,
        refresh_available,
    })
}

/// Decision-4's upgrade-only rule, one comparison for the offer AND the
/// command: a bundled (not external) `proxd` whose version is strictly newer
/// than the CONNECTED daemon's. It compares what is connected, not what is
/// installed — a hand-run older daemon on the socket makes an older bundle
/// look newer.
fn refresh_offered(external: bool, running: Option<&str>, resolved: Option<&str>) -> bool {
    !external
        && match (running, resolved) {
            (Some(running), Some(resolved)) => version_is_newer(resolved, running),
            _ => false,
        }
}

/// Decision-4: refresh the service to the app's bundled `proxd` (rewrite the
/// unit at the resolved path + restart). Refuses for an externally-managed
/// `proxd` — the app never overrides an operator-provided binary (decision 3)
/// — and unless the bundle is strictly newer than the connected daemon
/// ([`refresh_at`]). A restart drops live sessions, so this is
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
    let (one, running_version) = start_refresh(&DAEMON_OPS, &state).await?;
    tauri::async_runtime::spawn_blocking(move || {
        refresh_at(
            &one,
            resolve_proxd(),
            &running_version,
            &proxd_version,
            &mut |proxd: &Path| deploy_unit_guarded(proxd, true, true, &one).map(drop),
        )?;
        launch_agent_status()
    })
    .await
    .map_err(|e| AppError::local("io", format!("refresh task: {e}")))?
}

/// How long a refresh waits in all, holding [`DAEMON_OPS`], to read the
/// connected daemon's version: the session slot, then a ping. Unbounded, a
/// daemon that kept its connection open but never answered held the lock
/// until the app restarted, and with it Restart, the way out of a hung
/// daemon, and the toggle. 2 s is the app's deadline for its other
/// local-service probe (the local-engine `GET` in onboarding.rs); a ping over
/// the local socket does less work than that request. The hung-daemon test
/// pins it from above.
const REFRESH_STATUS_DEADLINE: Duration = Duration::from_secs(2);

/// The slot wait's share of [`REFRESH_STATUS_DEADLINE`]. Another command
/// still waiting on the daemon holds the slot; past this the refresh refuses
/// without touching the session, and the retry reads afresh. Half, so the
/// ping keeps at least the other half from its send (a test pins that
/// relation).
const REFRESH_SLOT_WAIT: Duration = Duration::from_secs(1);

/// Acquire before reading the connected version. Ping through the existing
/// session guard so a completed refresh's dead connection cannot supply its
/// cached old version to a second call. The returned Send guard follows the
/// snapshot into [`refresh_at`]'s blocking work; a read past its bounds, or
/// one that finds no daemon connected, refuses and releases it.
async fn start_refresh<'a>(
    ops: &'a Mutex<()>,
    state: &DaemonState,
) -> Result<(MutexGuard<'a, ()>, String), AppError> {
    let one = one_at_a_time(ops)?;
    let running = crate::daemon::status_within(state, REFRESH_SLOT_WAIT, REFRESH_STATUS_DEADLINE)
        .await
        .map_err(|expired| {
            AppError::local(
                "unavailable",
                // Each says what is true afterwards: a busy slot leaves the
                // session, so a retry reads afresh; a cut-off ping drops it,
                // so a retry would only find no daemon connected. The text
                // names the step, reconnecting, and no button: it shows in
                // the Settings pane, whose button is "Apply & reconnect", not
                // Connect (the Fleet pane's Restart shows only while
                // connected).
                match expired {
                    StatusWaitExpired::SlotBusy => {
                        "refresh skipped: another operation is still using the daemon \
                         connection; try again when it finishes"
                    }
                    StatusWaitExpired::NoAnswer => {
                        "refresh skipped: the running daemon did not answer in time, and its \
                         session was closed; reconnect to open a new one"
                    }
                },
            )
        })?
        .daemon_version;
    // No session, or a dead one the ping just dropped: there is no version
    // for the upgrade-only rule to compare, so refuse here, before the
    // command's thread hop and the bundled `proxd --version`, rather than
    // hold the operation lock (and refuse Restart and the toggle) through
    // work whose outcome is already known. This is the one "none connected"
    // refusal: [`refresh_at`] takes the version, not an `Option`. Like the
    // NoAnswer text, it names the step, not a button the Settings pane does
    // not have.
    let running = running.ok_or_else(|| {
        AppError::local(
            "unavailable",
            "refresh skipped: no connected daemon to compare this app's bundled daemon with \
             (none connected); connect to the daemon first",
        )
    })?;
    Ok((one, running))
}

/// [`proxd_refresh`] past reading the connected version, with the version
/// read (`proxd --version` of the resolved, i.e. bundled, binary — the one
/// the offer runs) and the deploy passed in for a test. The command re-checks
/// the offer's rule itself (#665 round 1): the offer is only what the pane
/// shows, and nothing stopped a call when it was not shown. The connected
/// version is required: with no daemon connected, [`start_refresh`] refuses
/// before this runs.
fn refresh_at(
    _one: &MutexGuard<'_, ()>,
    resolved: Option<(PathBuf, bool)>,
    running_version: &str,
    version_of: &dyn Fn(&Path) -> Option<String>,
    deploy: &mut dyn FnMut(&Path) -> Result<(), AppError>,
) -> Result<(), AppError> {
    let (proxd, is_bundled) =
        resolved.ok_or_else(|| AppError::local("unavailable", "no proxd resolved to refresh"))?;
    if !is_bundled {
        return Err(AppError::local(
            "unavailable",
            "proxd is externally managed; refresh skipped (the app defers to it)",
        ));
    }
    let resolved_version = version_of(&proxd);
    if !refresh_offered(false, Some(running_version), resolved_version.as_deref()) {
        return Err(AppError::local(
            "unavailable",
            format!(
                "refresh skipped: this app's bundled daemon ({}) is not newer than the \
                 connected daemon ({})",
                resolved_version.as_deref().unwrap_or("version unknown"),
                running_version,
            ),
        ));
    }
    deploy(&proxd)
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

    /// The refresh lock covers the connected-version snapshot and the bundle
    /// lookup, not just deploy: otherwise two calls can both read the old
    /// version and the delayed one deploys after the first has already updated
    /// the daemon. Pause the first in its lookup and drive the second through
    /// the command's same snapshot/check/deploy sequence. The first and the
    /// retry take the guard directly: with no session connected
    /// `start_refresh` refuses, and their versions come from the seam anyway.
    #[test]
    fn a_second_refresh_refuses_before_reading_either_version() {
        use std::cell::Cell;
        use std::sync::mpsc;
        use std::time::Duration;

        let ops = Mutex::new(());
        let bundled = Some((PathBuf::from("/AppDir/usr/bin/proxd"), true));
        let state = DaemonState::default();
        let one = one_at_a_time(&ops).unwrap();
        let (in_lookup, reached_lookup) = mpsc::channel();
        let (release, released) = mpsc::channel();
        let lookups = Cell::new(0);
        let deployments = Cell::new(0);
        std::thread::scope(|scope| {
            let first_bundle = bundled.clone();
            let first = scope.spawn(move || {
                refresh_at(
                    &one,
                    first_bundle,
                    // The deployment seam supplies the old handshake version;
                    // the real session read is covered by the closed-peer row.
                    "0.29.0",
                    &|_| {
                        in_lookup.send(()).unwrap();
                        released.recv_timeout(Duration::from_secs(10)).unwrap();
                        Some("0.29.1".to_string())
                    },
                    &mut |_| Ok(()),
                )
            });
            reached_lookup
                .recv_timeout(Duration::from_secs(10))
                .unwrap();
            // If the second call reads the session before taking DAEMON_OPS,
            // it waits here instead of immediately refusing. No timing race:
            // this guard remains held until the second call has returned.
            let session_held = tauri::async_runtime::block_on(state.lock());
            let second = (|| -> Result<(), AppError> {
                let (one, running) = tauri::async_runtime::block_on(async {
                    tokio::time::timeout(Duration::from_secs(1), start_refresh(&ops, &state)).await
                })
                .map_err(|_| {
                    AppError::local("test_timeout", "waited for the session snapshot")
                })??;
                refresh_at(
                    &one,
                    bundled.clone(),
                    &running,
                    &|_| {
                        lookups.set(lookups.get() + 1);
                        Some("0.29.1".to_string())
                    },
                    &mut |_| {
                        deployments.set(deployments.get() + 1);
                        Ok(())
                    },
                )
            })();
            drop(session_held);
            // Release and join before asserting, so an assertion cannot leave
            // the first worker waiting while scope tries to join it.
            release.send(()).unwrap();
            first.join().unwrap().unwrap();
            let error = second.expect_err("the overlapping refresh must refuse");
            assert_eq!(error.code, "unavailable");
            assert!(error.message.contains("in progress"));
        });
        assert_eq!(lookups.get(), 0, "no second bundled --version process");
        assert_eq!(deployments.get(), 0, "no second deployment");

        // Once the first refresh finishes, its guard is free again, and a
        // retry against the newly connected version is refused by the
        // equal-version rule without deploying.
        let one = one_at_a_time(&ops).unwrap();
        let retry = refresh_at(
            &one,
            bundled,
            "0.29.1",
            &|_| Some("0.29.1".to_string()),
            &mut |_| panic!("equal-version retry must not deploy"),
        );
        assert!(retry.unwrap_err().message.contains("not newer"));
    }

    /// A completed refresh leaves the old session object until an IPC read
    /// notices its closed transport. Preparation must ping and drop it through
    /// SessionSlot, rather than approving another deploy with its cached version.
    /// With the session gone the refresh refuses there, before the command's
    /// blocking work: no guard or version comes back to reach the deploy.
    #[tokio::test]
    async fn a_refresh_cannot_use_a_dead_sessions_cached_version() {
        let dir = tempfile::tempdir().unwrap();
        let socket = dir.path().join("daemon.sock");
        let listener = tokio::net::UnixListener::bind(&socket).unwrap();
        let peer = tokio::spawn(async move {
            let (stream, _) = listener.accept().await.unwrap();
            drop(stream);
        });
        let conn = proxenos_ipc::Connection::connect(&socket).await.unwrap();
        peer.await.unwrap();
        let state = DaemonState::default();
        *state.lock().await = Some(crate::daemon::DaemonSession::over_stub(
            conn,
            "before-refresh",
            socket,
            dir.path().to_path_buf(),
        ));
        let ops = Mutex::new(());
        let refused = start_refresh(&ops, &state)
            .await
            .expect_err("a closed connection supplies no version to refresh against");
        assert!(
            refused
                .message
                .contains("(none connected); connect to the daemon first"),
            "{}",
            refused.message
        );
        assert!(
            state.lock().await.is_none(),
            "the existing session guard drops it"
        );
        drop(one_at_a_time(&ops).expect("the refusal releases the operation lock"));
    }

    /// No session at all: the refresh refuses "none connected" from
    /// `start_refresh`, so `proxd_refresh` returns before its blocking task,
    /// the `proxd` resolution and the bundled `--version` subprocess, and the
    /// operation lock is free at once. The refusal shows in Settings, which
    /// has no Connect button, so it names the step and no button.
    #[tokio::test]
    async fn a_refresh_with_no_session_refuses_before_any_work() {
        let state = DaemonState::default();
        let ops = Mutex::new(());
        let refused = start_refresh(&ops, &state)
            .await
            .expect_err("with no daemon connected there is nothing to refresh against");
        assert_eq!(refused.code, "unavailable");
        assert!(
            refused
                .message
                .contains("(none connected); connect to the daemon first")
                && !refused.message.contains("Connect"),
            "{}",
            refused.message
        );
        drop(one_at_a_time(&ops).expect("the refusal releases the operation lock"));
    }

    /// A daemon that keeps its connection open but never answers: the
    /// refresh reads the connected version while holding DAEMON_OPS, so an
    /// unbounded read held the lock until the app restarted, and with it
    /// Restart, the way out of a hung daemon. The read refuses at the
    /// deadline and the lock is free again. The session, its ping sent and
    /// the reply unread, is dropped rather than left to hand that reply to
    /// the next command. The outer timeout is a literal, so it pins the 2 s
    /// total from above (a raised total, or none, fails here rather than
    /// hanging). On the paused clock the read refuses at exactly the total,
    /// whatever the runner does (linux-app-check does not retry), so the
    /// outer timeout needs no stall budget: the total plus 0.1 s, well over
    /// the timer's 1 ms tick.
    #[tokio::test(start_paused = true)]
    async fn a_hung_daemon_cannot_hold_the_operation_lock() {
        let dir = tempfile::tempdir().unwrap();
        let socket = dir.path().join("daemon.sock");
        let listener = tokio::net::UnixListener::bind(&socket).unwrap();
        let peer = tokio::spawn(async move {
            let (_open, _) = listener.accept().await.unwrap();
            std::future::pending::<()>().await;
        });
        let conn = proxenos_ipc::Connection::connect(&socket).await.unwrap();
        let state = DaemonState::default();
        *state.lock().await = Some(crate::daemon::DaemonSession::over_stub(
            conn,
            "hung",
            socket,
            dir.path().to_path_buf(),
        ));
        let ops = Mutex::new(());

        let refused =
            tokio::time::timeout(Duration::from_millis(2100), start_refresh(&ops, &state))
                .await
                .expect("the refresh must give up on the hung daemon within its 2 s total")
                .expect_err("a daemon that never answers must refuse the refresh");
        assert_eq!(refused.code, "unavailable");
        // The session is gone, so "try again" would only meet "none
        // connected", and no Restart button shows while disconnected. The
        // refusal shows in Settings, whose button is "Apply & reconnect": it
        // names the step and no button.
        assert!(
            refused
                .message
                .contains("session was closed; reconnect to open a new one")
                && !refused.message.contains("try again")
                && !refused.message.contains("Restart")
                && !refused.message.contains("Connect"),
            "{}",
            refused.message
        );
        drop(one_at_a_time(&ops).expect("Restart and the toggle can take the lock again"));
        assert!(
            state.lock().await.is_none(),
            "the session with an unread reply is dropped"
        );
        peer.abort();
    }

    /// The wait for the session slot, which another command holds while it
    /// waits on the daemon, is bounded too. DAEMON_OPS stays held while the
    /// refresh waits: released before the read and re-taken after, two
    /// refreshes could both read the old version and both deploy (A3). On the
    /// paused clock, so a stalled runner cannot let the slot wait expire
    /// during the probe below.
    #[tokio::test(start_paused = true)]
    async fn a_busy_session_slot_cannot_hold_the_operation_lock() {
        let state = DaemonState::default();
        let busy = state.lock().await;
        let ops = Mutex::new(());

        let mut refresh = std::pin::pin!(start_refresh(&ops, &state));
        assert!(
            tokio::time::timeout(REFRESH_SLOT_WAIT / 4, refresh.as_mut())
                .await
                .is_err(),
            "the refresh waits on the held slot"
        );
        assert!(
            one_at_a_time(&ops).is_err(),
            "the refresh holds the operation lock while it waits to read the version"
        );
        let refused = tokio::time::timeout(REFRESH_STATUS_DEADLINE * 5, refresh)
            .await
            .expect("the refresh must give up on the busy slot by itself")
            .expect_err("a slot held past its bound must refuse the refresh");
        assert!(
            refused
                .message
                .contains("another operation is still using the daemon connection; try again"),
            "{}",
            refused.message
        );
        drop(one_at_a_time(&ops).expect("Restart and the toggle can take the lock again"));
        drop(busy);
    }

    /// The slot wait's share must leave the ping at least 1 s inside the
    /// total: a ping goes out only before the slot bound and is cut at the
    /// total, so this is the least time a healthy daemon ever gets to answer.
    /// A slot bound raised to the total (one deadline again) would hand the
    /// ping whatever was left. The timed rows derive their schedules from
    /// these constants, so they move with a raised bound and stay green;
    /// this row pins the relation itself, without wall time. A smaller slot
    /// bound only refuses sooner, and passes.
    #[test]
    fn the_slot_wait_leaves_the_ping_at_least_a_second() {
        let ping_floor = REFRESH_STATUS_DEADLINE.saturating_sub(REFRESH_SLOT_WAIT);
        assert!(
            ping_floor >= Duration::from_secs(1),
            "a {REFRESH_SLOT_WAIT:?} slot wait leaves a ping sent at its end {ping_floor:?} \
             of the {REFRESH_STATUS_DEADLINE:?} total"
        );
    }

    /// A slot handed over after the slot wait's bound but EMPTY is not a busy
    /// slot: no ping goes out either way, and the refusal names what a retry
    /// would meet, "none connected", rather than sending it to find the same
    /// empty slot under another reason.
    #[tokio::test(start_paused = true)]
    async fn an_empty_slot_handed_over_late_refuses_none_connected() {
        let state = DaemonState::default();
        let busy = state.lock().await;
        let ops = Mutex::new(());

        let mut refresh = std::pin::pin!(start_refresh(&ops, &state));
        assert!(
            tokio::time::timeout(REFRESH_SLOT_WAIT / 4, refresh.as_mut())
                .await
                .is_err(),
            "the refresh waits on the held slot"
        );
        // Past the bound with the slot still held, then free it: tokio's
        // Timeout polls the lock before its expired timer, so the refresh's
        // next poll takes the slot late.
        tokio::time::advance(REFRESH_SLOT_WAIT).await;
        drop(busy);
        let refused = tokio::time::timeout(REFRESH_STATUS_DEADLINE, refresh)
            .await
            .expect("the refresh must finish by itself")
            .expect_err("an empty slot has no version to refresh against");
        assert!(
            refused
                .message
                .contains("(none connected); connect to the daemon first"),
            "{}",
            refused.message
        );
        drop(one_at_a_time(&ops).expect("the refusal releases the operation lock"));
    }

    /// Drive `fut` on the paused clock in steps of at most 1 ms. Auto-advance
    /// moves the clock toward the next timer whenever the runtime idles, and
    /// it idles while a frame is still in the socket: a ping can be cut
    /// before the stub reads it, or the stub's reply read only once the clock
    /// has jumped most of the way to the ping's deadline. A 1 ms tick raced
    /// with `fut` caps each jump, so a socket hop costs one tick and the
    /// stub's reply delay, not where a jump lands, decides the race with the
    /// deadline.
    async fn on_paused_ticks<F: std::future::Future + Unpin>(mut fut: F) -> F::Output {
        loop {
            tokio::select! {
                biased;
                out = &mut fut => return out,
                () = tokio::time::sleep(Duration::from_millis(1)) => {}
            }
        }
    }

    /// Contention for the session slot must not cost a healthy session its
    /// life. With one deadline for the slot wait and the ping, a slot freed
    /// just before it let the ping go out with almost no time left; the
    /// cut-off ping dropped the session, and with it its daemon-side jobs and
    /// session capabilities. The stub daemon answers every ping 0.75 s after
    /// it arrives: inside the ping's own time, and later than what a shared
    /// deadline leaves it in either phase below. Every clock here (the
    /// bounds, the stub's delay, the test's waits) is a tokio timer on the
    /// paused clock, so a stalled runner moves none of them.
    #[tokio::test(start_paused = true)]
    async fn a_slot_freed_near_its_deadline_keeps_a_healthy_session() {
        use proxenos_proto::ipc as proto;
        const REPLY_DELAY: Duration = Duration::from_millis(750);
        let dir = tempfile::tempdir().unwrap();
        let socket = dir.path().join("daemon.sock");
        let listener = proxenos_ipc::Listener::bind(socket.clone(), dir.path().join("socket-path"))
            .await
            .unwrap();
        let peer = tokio::spawn(async move {
            let (_peer, mut conn) = listener.accept().await.unwrap();
            while let Ok(Some(frame)) = conn.recv::<proto::ClientFrame>().await {
                tokio::time::sleep(REPLY_DELAY).await;
                let reply = proto::ServerFrame {
                    request_id: frame.request_id,
                    body: Some(proto::server_frame::Body::Ping(proto::PingResponse {
                        daemon_version: "0.0.0-stub".into(),
                    })),
                };
                let _ = conn.send(&reply).await;
            }
        });
        let conn = proxenos_ipc::Connection::connect(&socket).await.unwrap();
        let state = DaemonState::default();
        *state.lock().await = Some(crate::daemon::DaemonSession::over_stub(
            conn,
            "healthy",
            socket,
            dir.path().to_path_buf(),
        ));
        let ops = Mutex::new(());

        // 1. The slot frees after the slot wait's bound but well inside the
        // total. Advancing the clock past the bound with the slot held makes
        // the late hand-over certain: the refresh's next poll finds the slot
        // free AND its timer expired, and tokio's Timeout polls the lock
        // first, so it gets the slot. No ping may go out then; a shared
        // deadline sent one with ~0.45 s left.
        let busy = state.lock().await;
        let mut refresh = std::pin::pin!(start_refresh(&ops, &state));
        assert!(
            tokio::time::timeout(Duration::from_millis(50), refresh.as_mut())
                .await
                .is_err(),
            "the refresh waits on the held slot"
        );
        tokio::time::advance(REFRESH_SLOT_WAIT + (REFRESH_STATUS_DEADLINE - REFRESH_SLOT_WAIT) / 2)
            .await;
        drop(busy);
        let late = tokio::time::timeout(REFRESH_STATUS_DEADLINE * 5, on_paused_ticks(refresh))
            .await
            .expect("the refresh must finish by itself");
        assert!(
            state.lock().await.is_some(),
            "a slot handed over late must not cost the session its life"
        );
        let refused = late.expect_err("a slot handed over late refuses the refresh");
        assert!(
            refused.message.contains("using the daemon connection"),
            "{}",
            refused.message
        );

        // 2. The slot frees halfway through the slot wait: the ping keeps
        // its own time and the refresh reads the version.
        let busy = state.lock().await;
        let mut refresh = std::pin::pin!(start_refresh(&ops, &state));
        assert!(
            tokio::time::timeout(REFRESH_SLOT_WAIT / 2, refresh.as_mut())
                .await
                .is_err(),
            "the refresh waits on the held slot"
        );
        drop(busy);
        let read = tokio::time::timeout(REFRESH_STATUS_DEADLINE * 5, on_paused_ticks(refresh))
            .await
            .expect("the refresh must finish by itself");
        assert!(
            state.lock().await.is_some(),
            "a slot freed before its bound must not cost the session its life"
        );
        let (one, running) = read.expect("a healthy daemon's answer reads the version");
        assert_eq!(running, "0.0.0-stub");
        drop(one);
        peer.abort();
    }

    /// #665 round 1: the refresh command re-checks the offer's rule itself —
    /// it deploys only a bundled `proxd` strictly newer than the CONNECTED
    /// daemon, and refuses an equal, older, unknown or external one without
    /// deploying anything. A call with no daemon connected never reaches it:
    /// `start_refresh` refuses first
    /// (`a_refresh_with_no_session_refuses_before_any_work`).
    #[test]
    fn refresh_deploys_only_a_bundle_newer_than_the_connected_daemon() {
        let bundled = Some((PathBuf::from("/AppDir/usr/bin/proxd"), true));
        // (row, what resolved, the connected version, the bundle's, deploys)
        type Row<'a> = (
            &'a str,
            Option<(PathBuf, bool)>,
            &'a str,
            Option<&'a str>,
            bool,
        );
        let rows: [Row; 6] = [
            ("newer", bundled.clone(), "0.29.0", Some("0.29.1"), true),
            ("equal", bundled.clone(), "0.29.0", Some("0.29.0"), false),
            ("older", bundled.clone(), "0.29.0", Some("0.28.9"), false),
            ("unknown bundle", bundled.clone(), "0.29.0", None, false),
            (
                "external",
                Some((PathBuf::from("/usr/bin/proxd"), false)),
                "0.29.0",
                Some("0.29.1"),
                false,
            ),
            ("none resolved", None, "0.29.0", Some("0.29.1"), false),
        ];
        for (row, resolved, running, version, want) in rows {
            let ops = Mutex::new(());
            let mut deployed: Vec<PathBuf> = Vec::new();
            let out = refresh_at(
                &one_at_a_time(&ops).unwrap(),
                resolved,
                running,
                &|_: &Path| version.map(str::to_string),
                &mut |proxd: &Path| {
                    deployed.push(proxd.to_path_buf());
                    Ok(())
                },
            );
            assert_eq!(out.is_ok(), want, "{row}: {out:?}");
            assert_eq!(
                deployed,
                if want {
                    vec![PathBuf::from("/AppDir/usr/bin/proxd")]
                } else {
                    Vec::new()
                },
                "{row}: what was deployed"
            );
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
        // `proxd_refresh_status` passes the frontend's optional version: with
        // no daemon connected there is nothing to be newer than, so no offer.
        // The command never reaches this case (`start_refresh` refuses first),
        // so this is the arm's only pin.
        assert!(
            !refresh_offered(false, None, Some("0.10.7")),
            "no daemon connected must NOT offer"
        );
    }
}
