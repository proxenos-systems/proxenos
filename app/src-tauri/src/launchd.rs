// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! Launch-at-login helper (v1.0/8.6): register the bundled `proxd` as a
//! per-user macOS LaunchAgent so the daemon runs at login — and the app
//! and `proxenos` CLI always find it.
//!
//! Uses `launchctl` (a process spawn) rather than `SMAppService`: the
//! latter needs `objc2` `unsafe` (banned in this crate — the no-`unsafe`
//! invariant lists only ipc/sandbox/agent-entrypoint) and a Developer-ID
//! signature to register, while `launchctl` is plain-safe Rust and works
//! under the ad-hoc dev DMG too. Operators who prefer to manage the agent
//! by hand can `launchctl bootstrap`/`bootout` the same plist directly;
//! this is the convenience path, not the only one.
//!
//! The plist runs a BARE `proxd`; its launch settings — above all
//! `--http-listen`, which must be on for the loopback inference endpoint
//! — come from the daemon's `<state_dir>/config.toml` (v1.0/8.6). So
//! enabling the toggle also writes a default `config.toml` (endpoint on)
//! when none exists yet, which is what makes the packaged daemon actually
//! serve the endpoint. An existing file is left untouched (the operator
//! owns it).

use crate::types::{AppError, LaunchAgentStatus, ProxdRefreshState};
use std::path::{Path, PathBuf};
use std::process::Command;

/// The LaunchAgent label and plist basename.
const LABEL: &str = "systems.proxenos.daemon";

/// The default loopback inference-endpoint address written into a
/// freshly-created `config.toml` (matches the daemon README's example).
const DEFAULT_HTTP_LISTEN: &str = "127.0.0.1:8645";

/// Resolve the bundled `proxd` path, but ONLY when running from a `.app`
/// bundle (`…/Contents/MacOS/proxenos-app` ⇒ sibling `proxd`). In a
/// `cargo run` dev build the sibling `target/debug/proxd` also exists,
/// and we don't want the toggle to register a dev binary — so a
/// non-bundle launch returns `None` and the toggle disables itself.
fn bundled_proxd_path() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    let dir = exe.parent()?;
    if !dir.ends_with("Contents/MacOS") {
        return None;
    }
    let proxd = dir.join("proxd");
    proxd.exists().then_some(proxd)
}

fn plist_path() -> Result<PathBuf, AppError> {
    let home = std::env::var_os("HOME").ok_or_else(|| AppError::local("io", "HOME is not set"))?;
    Ok(PathBuf::from(home)
        .join("Library/LaunchAgents")
        .join(format!("{LABEL}.plist")))
}

/// The current user's launchd GUI domain target (`gui/<uid>`).
fn gui_domain() -> String {
    format!("gui/{}", rustix::process::getuid().as_raw())
}

/// Minimal XML text escaping for the one interpolated value (the proxd
/// path). Paths almost never contain these, but a plist is XML.
fn xml_escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

fn plist_contents(proxd: &Path) -> String {
    format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
    <key>Label</key>
    <string>{LABEL}</string>
    <key>ProgramArguments</key>
    <array>
        <string>{path}</string>
    </array>
    <key>RunAtLoad</key>
    <true/>
    <key>KeepAlive</key>
    <true/>
    <key>ProcessType</key>
    <string>Background</string>
</dict>
</plist>
"#,
        path = xml_escape(&proxd.display().to_string()),
    )
}

/// Run `launchctl` with args; `Ok(())` on exit 0, else the trimmed
/// stderr. Callers ignore the error for best-effort bootout (a
/// not-loaded agent is not a failure).
fn launchctl(args: &[&str]) -> Result<(), String> {
    let out = Command::new("/bin/launchctl")
        .args(args)
        .output()
        .map_err(|e| e.to_string())?;
    if out.status.success() {
        Ok(())
    } else {
        Err(String::from_utf8_lossy(&out.stderr).trim().to_string())
    }
}

/// Whether launchd currently reports the agent loaded.
/// `launchctl print gui/<uid>/<label>` exits 0 iff the service exists.
fn is_loaded() -> bool {
    launchctl(&["print", &format!("{}/{LABEL}", gui_domain())]).is_ok()
}

/// Write a default `config.toml` (endpoint on) into the DEFAULT state
/// dir if absent — the launchd plist runs a bare proxd, which reads the
/// default state dir, so that's where the launch defaults belong. An
/// existing file is left untouched.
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
        "# Proxenos daemon launch defaults (written by the control-plane app, v1.0/8.6).\n\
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

    let plist = plist_path()?;
    if let Some(parent) = plist.parent() {
        std::fs::create_dir_all(parent)
            .map_err(|e| AppError::local("io", format!("create LaunchAgents dir: {e}")))?;
    }
    std::fs::write(&plist, plist_contents(&proxd))
        .map_err(|e| AppError::local("io", format!("write plist: {e}")))?;

    // Idempotent (re-)bootstrap: bootout any stale instance first (ignore
    // a not-loaded error), then bootstrap the current plist so an updated
    // proxd path / config takes effect.
    let domain = gui_domain();
    let plist_str = plist.display().to_string();
    let _ = launchctl(&["bootout", &domain, &plist_str]);
    launchctl(&["bootstrap", &domain, &plist_str])
        .map_err(|e| AppError::local("io", format!("launchctl bootstrap: {e}")))
}

fn disable() -> Result<(), AppError> {
    let plist = plist_path()?;
    let domain = gui_domain();
    // Bootout by path if the plist is present, else by service target in
    // case the file is gone but the agent is still loaded. Either way a
    // not-loaded result is fine.
    if plist.exists() {
        let _ = launchctl(&["bootout", &domain, &plist.display().to_string()]);
        std::fs::remove_file(&plist)
            .map_err(|e| AppError::local("io", format!("remove plist: {e}")))?;
    } else {
        let _ = launchctl(&["bootout", &format!("{domain}/{LABEL}")]);
    }
    Ok(())
}

/// The launch-at-login state for the Settings toggle.
#[tauri::command]
pub fn launch_agent_status() -> Result<LaunchAgentStatus, AppError> {
    let proxd = bundled_proxd_path();
    Ok(LaunchAgentStatus {
        available: proxd.is_some(),
        registered: plist_path()?.exists(),
        running: is_loaded(),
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

/// Decision-4 (macOS): the daemon updates atomically with the app bundle —
/// `proxd` lives in `Contents/MacOS` and is replaced wholesale on app update —
/// so there is no separate service-refresh step. These commands exist for
/// handler-list + `ipc.ts` symmetry with the Linux systemd lifecycle and always
/// report no-refresh-needed (running == resolved). The Linux realization
/// (`systemd.rs`) does the real version-check-and-redeploy.
#[tauri::command]
pub fn proxd_refresh_status(
    running_version: Option<String>,
) -> Result<ProxdRefreshState, AppError> {
    Ok(ProxdRefreshState {
        resolved_version: running_version.clone(),
        running_version,
        external: false,
        refresh_available: false,
    })
}

/// No-op on macOS (atomic bundle update); reports the current launch status.
#[tauri::command]
pub fn proxd_refresh() -> Result<LaunchAgentStatus, AppError> {
    launch_agent_status()
}

/// byzantion/6.3: bounce the login-item daemon so a staged
/// `relay_selection` (or any config.toml launch default) applies.
/// `launchctl kickstart -k` kills-and-restarts the service in place —
/// distinct from `proxd_refresh`, which on macOS is the no-op
/// version-refresh (the atomic bundle swap). Refuses when launchd
/// doesn't manage the daemon here (a dev run / not registered); the UI
/// degrades to a "restart manually" hint.
#[tauri::command]
pub fn proxd_restart() -> Result<LaunchAgentStatus, AppError> {
    if !is_loaded() {
        return Err(AppError::local(
            "unavailable",
            "the daemon isn't running as the login item — restart it manually",
        ));
    }
    launchctl(&["kickstart", "-k", &format!("{}/{LABEL}", gui_domain())])
        .map_err(|e| AppError::local("io", format!("launchctl kickstart: {e}")))?;
    launch_agent_status()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn xml_escape_handles_specials() {
        assert_eq!(xml_escape("a&b<c>d"), "a&amp;b&lt;c&gt;d");
        assert_eq!(
            xml_escape("/Applications/Proxenos.app"),
            "/Applications/Proxenos.app"
        );
    }

    #[test]
    fn plist_has_label_path_and_runatload() {
        let p = Path::new("/Applications/Proxenos.app/Contents/MacOS/proxd");
        let s = plist_contents(p);
        assert!(s.contains(&format!("<string>{LABEL}</string>")));
        assert!(s.contains("<string>/Applications/Proxenos.app/Contents/MacOS/proxd</string>"));
        assert!(s.contains("<key>RunAtLoad</key>"));
        assert!(s.contains("<key>KeepAlive</key>"));
        // Well-formed enough to start with the XML prolog + DOCTYPE.
        assert!(s.starts_with("<?xml"));
        assert!(s.contains("<!DOCTYPE plist"));
    }

    #[test]
    fn plist_escapes_an_ampersand_path() {
        let p = Path::new("/Users/a&b/Proxenos.app/Contents/MacOS/proxd");
        let s = plist_contents(p);
        assert!(s.contains("/Users/a&amp;b/Proxenos.app/Contents/MacOS/proxd"));
        assert!(!s.contains("a&b/"));
    }
}
