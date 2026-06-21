// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Dustin Douglas

//! Linux daemon-lifecycle helper (v1.0/10.2): register the bundled `proxd` as a
//! per-user **systemd user service** so the daemon runs at login — the Linux
//! counterpart of macOS's `launchd.rs` LaunchAgent, exposing the same two Tauri
//! commands (`launch_agent_status` / `launch_agent_set`) so the handler list
//! and the frontend's `ipc.ts` stay platform-agnostic.
//!
//! A *user* service (`~/.config/systemd/user/proxd.service`, driven by
//! `systemctl --user`) is deliberate: it needs no root and touches no system or
//! immutable-distro base — the AppImage + user-service shape installs and
//! manages the daemon entirely under `$HOME` (decision 2). Operators who prefer
//! to manage the unit by hand can `systemctl --user enable`/`disable` the same
//! file directly; this is the convenience path, not the only one.
//!
//! Like launchd.rs, the unit runs a BARE `proxd`; its launch settings (above
//! all `--http-listen`, on for the loopback inference endpoint) come from
//! `<state_dir>/config.toml`, so enabling the service also writes a default
//! config (endpoint on) when none exists. An existing file is left untouched.
//!
//! v1.0/10.2 ships the bundled-proxd lifecycle; v1.0/10.3 adds the
//! installed-then-bundled resolution precedence (decision 2/3) and the
//! version-check-and-refresh offer (decision 4).

use crate::types::{AppError, LaunchAgentStatus};
use std::path::{Path, PathBuf};
use std::process::Command;

/// The systemd user-unit name (the `systemctl --user` target).
const UNIT_NAME: &str = "proxd.service";

/// The default loopback inference-endpoint address written into a freshly
/// created `config.toml` (matches launchd.rs + the daemon README example).
const DEFAULT_HTTP_LISTEN: &str = "127.0.0.1:8645";

/// Resolve the bundled `proxd`. Under an AppImage the runtime exports `$APPDIR`
/// and the Tauri externalBin sidecar lands at `$APPDIR/usr/bin/proxd`; fall
/// back to a sibling of the running exe, but ONLY when it sits under a `usr/bin`
/// layout (the packaged shape) so a `cargo run` dev build — whose sibling
/// `target/debug/proxd` also exists — returns `None` and the toggle disables
/// itself (the Linux form of launchd.rs's "Contents/MacOS only" guard).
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
        "# Proxenos daemon launch defaults (written by the control-plane app, v1.0/10.2).\n\
         # A CLI flag or PROXENOS_* env still overrides these; edit freely.\n\
         http_listen = \"{DEFAULT_HTTP_LISTEN}\"\n",
    );
    std::fs::write(&path, body)
        .map_err(|e| AppError::local("io", format!("write {}: {e}", path.display())))
}

fn enable() -> Result<(), AppError> {
    let proxd = bundled_proxd_path().ok_or_else(|| {
        AppError::local(
            "unavailable",
            "launch at login is available only in the packaged app (no bundled proxd found)",
        )
    })?;
    ensure_default_config()?;

    let unit = unit_path()?;
    std::fs::create_dir_all(unit_dir()?)
        .map_err(|e| AppError::local("io", format!("create systemd user dir: {e}")))?;
    std::fs::write(&unit, unit_contents(&proxd))
        .map_err(|e| AppError::local("io", format!("write unit: {e}")))?;

    // Pick up the new/changed unit, then enable + start. `enable --now` is
    // idempotent; a re-enable after a unit rewrite (a fresh proxd path) takes
    // effect on the next start.
    systemctl(&["daemon-reload"])
        .map_err(|e| AppError::local("io", format!("systemctl --user daemon-reload: {e}")))?;
    systemctl(&["enable", "--now", UNIT_NAME])
        .map_err(|e| AppError::local("io", format!("systemctl --user enable --now: {e}")))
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
/// bundled proxd was found; `registered` = the unit file exists; `running` =
/// the unit is active.
#[tauri::command]
pub fn launch_agent_status() -> Result<LaunchAgentStatus, AppError> {
    let proxd = bundled_proxd_path();
    Ok(LaunchAgentStatus {
        available: proxd.is_some(),
        registered: unit_path()?.exists(),
        running: is_active(),
        proxd_path: proxd.map(|p| p.display().to_string()),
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
}
