// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Dustin Douglas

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
//! Like launchd.rs, the unit runs a BARE `proxd`; its launch settings (above
//! all `--http-listen`, on for the loopback inference endpoint) come from
//! `<state_dir>/config.toml`, so enabling the service also writes a default
//! config (endpoint on) when none exists. An existing file is left untouched.
//!
//! **Daemon refresh (decision 4):** macOS updates `proxd` atomically inside the
//! app bundle; on Linux the GUI updates via the AppImage (carrying a fresh
//! bundled `proxd`) while the *running* user-service `proxd` is a separate copy.
//! So on connect the app compares the running version to the resolved one and
//! OFFERS to refresh (rewrite the unit + restart) — `proxd_refresh_status` /
//! `proxd_refresh`. An externally-managed `proxd` is never force-refreshed.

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
    if let Some(p) = env_override {
        if p.exists() {
            return Some((p, false));
        }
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

/// Write a default `config.toml` (endpoint on) into the DEFAULT state dir if
/// absent — the unit runs a bare proxd, which reads the default state dir, so
/// that's where the launch defaults belong. An existing file is left untouched.
/// (Mirror of launchd.rs::ensure_default_config; duplicated rather than shared
/// — two callers in two cfg-exclusive files, ~12 identical lines.)
fn ensure_default_config() -> Result<(), AppError> {
    let state_dir = proxenos_store::default_state_dir()
        .map_err(|e| AppError::local("io", format!("resolve default state dir: {e}")))?;
    let path = state_dir.join("config.toml");
    if path.exists() {
        return Ok(());
    }
    std::fs::create_dir_all(&state_dir)
        .map_err(|e| AppError::local("io", format!("create state dir: {e}")))?;
    let body = format!(
        "# Proxenos daemon launch defaults (written by the control-plane app, v1.0/10.3).\n\
         # A CLI flag or PROXENOS_* env still overrides these; edit freely.\n\
         http_listen = \"{DEFAULT_HTTP_LISTEN}\"\n",
    );
    std::fs::write(&path, body)
        .map_err(|e| AppError::local("io", format!("write {}: {e}", path.display())))
}

/// Write + (re-)enable the unit pointing at the given `proxd`. Shared by
/// `enable()` and `proxd_refresh()`; `restart` controls whether a running
/// service is bounced (refresh) vs. started if needed (enable --now).
fn deploy_unit(proxd: &Path, restart: bool) -> Result<(), AppError> {
    ensure_default_config()?;
    let unit = unit_path()?;
    std::fs::create_dir_all(unit_dir()?)
        .map_err(|e| AppError::local("io", format!("create systemd user dir: {e}")))?;
    std::fs::write(&unit, unit_contents(proxd))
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
    let (proxd, _is_bundled) = resolve_proxd().ok_or_else(|| {
        AppError::local(
            "unavailable",
            "no proxd found to manage (install proxd, set PROXENOS_PROXD, or run the packaged app)",
        )
    })?;
    deploy_unit(&proxd, false)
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
/// proxd resolved (installed or bundled); `registered` = the unit file exists;
/// `running` = the unit is active.
#[tauri::command]
pub fn launch_agent_status() -> Result<LaunchAgentStatus, AppError> {
    let proxd = resolve_proxd();
    Ok(LaunchAgentStatus {
        available: proxd.is_some(),
        registered: unit_path()?.exists(),
        running: is_active(),
        proxd_path: proxd.map(|(p, _)| p.display().to_string()),
    })
}

/// Turn launch-at-login on or off; resolves to the new status.
#[tauri::command]
pub fn launch_agent_set(enabled: bool) -> Result<LaunchAgentStatus, AppError> {
    if enabled {
        enable()?;
    } else {
        disable()?;
    }
    launch_agent_status()
}

/// Decision-4: compare the running daemon's version (passed from the connected
/// session) to the version the app would (re)deploy, and report whether a
/// refresh is offered. Never offered for an externally-managed `proxd`.
#[tauri::command]
pub fn proxd_refresh_status(
    running_version: Option<String>,
) -> Result<ProxdRefreshState, AppError> {
    let (resolved_version, external) = match resolve_proxd() {
        Some((path, is_bundled)) => (proxd_version(&path), !is_bundled),
        None => (None, false),
    };
    let refresh_available = !external
        && running_version.is_some()
        && resolved_version.is_some()
        && running_version != resolved_version;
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
/// automatic.
#[tauri::command]
pub fn proxd_refresh() -> Result<LaunchAgentStatus, AppError> {
    let (proxd, is_bundled) = resolve_proxd()
        .ok_or_else(|| AppError::local("unavailable", "no proxd resolved to refresh"))?;
    if !is_bundled {
        return Err(AppError::local(
            "unavailable",
            "proxd is externally managed; refresh skipped (the app defers to it)",
        ));
    }
    deploy_unit(&proxd, true)?;
    launch_agent_status()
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
}
