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
//!
//! The plist does name the daemon's log file: launchd throws a daemon's
//! output away unless told otherwise, and never limits a file it is given, so
//! proxd keeps the file itself (owed release-readiness/t13/208). It is an
//! environment variable and not a flag because an older proxd ignores a
//! variable it doesn't know, but refuses to start on such a flag.

use crate::types::{AppError, LaunchAgentStatus, ProxdRefreshState};
use std::path::{Path, PathBuf};
use std::process::Command;

/// The LaunchAgent label and plist basename.
const LABEL: &str = "systems.proxenos.daemon";

/// launchd's grace between SIGTERM and SIGKILL, set explicitly: its default
/// is 5 s (measured on mac-dev, 2026-10-06), and proxd's shutdown drain
/// writes every in-flight approval's row before the store closes. 50 s is
/// 1.5 × the live drain measured on mac-dev (30.055 s, which hit the drain's
/// own 30 s cap), rounded up to 5 s (`M6.5-real-fleet.md`).
const EXIT_TIMEOUT_SECS: u64 = 50;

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

fn home() -> Result<PathBuf, AppError> {
    std::env::var_os("HOME")
        .map(PathBuf::from)
        .ok_or_else(|| AppError::local("io", "HOME is not set"))
}

fn plist_path() -> Result<PathBuf, AppError> {
    Ok(home()?
        .join("Library/LaunchAgents")
        .join(format!("{LABEL}.plist")))
}

/// The daemon's log, where a Mac keeps logs (docs/user/daemon-log-on-a-mac.md).
fn log_path(home: &Path) -> PathBuf {
    home.join("Library/Logs/Proxenos/proxd.log")
}

/// The current user's launchd GUI domain target (`gui/<uid>`).
fn gui_domain() -> String {
    format!("gui/{}", rustix::process::getuid().as_raw())
}

/// Minimal XML text escaping for the interpolated paths. Paths almost never
/// contain these, but a plist is XML.
fn xml_escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

fn plist_contents(proxd: &Path, log: &Path) -> String {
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
    <key>EnvironmentVariables</key>
    <dict>
        <key>PROXENOS_LOG_FILE</key>
        <string>{log}</string>
    </dict>
    <key>RunAtLoad</key>
    <true/>
    <key>KeepAlive</key>
    <true/>
    <key>ProcessType</key>
    <string>Background</string>
    <key>ExitTimeOut</key>
    <integer>{EXIT_TIMEOUT_SECS}</integer>
</dict>
</plist>
"#,
        path = xml_escape(&proxd.display().to_string()),
        log = xml_escape(&log.display().to_string()),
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
    let body = format!(
        "# Proxenos daemon launch defaults (written by the control-plane app, v1.0/8.6).\n\
         # A CLI flag or PROXENOS_* env still overrides these; edit freely.\n\
         http_listen = \"{DEFAULT_HTTP_LISTEN}\"\n",
    );
    // The guarded writer, like every app write to this file: the lock, an
    // atomic rename (never an empty config after a crash), and a dangling
    // link refused rather than written through. An existing file stays.
    crate::config_write::create_if_absent(&path, &body)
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
    std::fs::write(&plist, plist_contents(&proxd, &log_path(&home()?)))
        .map_err(|e| AppError::local("io", format!("write plist: {e}")))?;

    // Idempotent (re-)bootstrap: bootout any stale instance first (ignore
    // a not-loaded error), then bootstrap the current plist so an updated
    // proxd path / config takes effect. The bootout names the PLIST, which
    // returns only once the old process is gone (up to ExitTimeOut,
    // measured; pinned by the live test below). A service-target bootout
    // returns at once, and a bootstrap then fails while the old process
    // drains: never switch forms here.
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
    // not-loaded result is fine. The target form returns before the old
    // process exits; nothing bootstraps after it here, and `enable`'s
    // path-form bootout still waits out a job that is mid-exit.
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
        notice: None,
    })
}

/// Turn launch-at-login on or off; resolves to the new status. Async,
/// with the work on a blocking thread: a sync command runs on the main
/// thread, and a path-form bootout waits out the old daemon's drain (up
/// to `EXIT_TIMEOUT_SECS`), which would freeze the whole window.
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
/// degrades to a "restart manually" hint. `kickstart -k` can block beyond
/// the exit grace (10.049 s at ExitTimeOut 4 in the M6.5 probe), so the
/// work runs on a blocking thread, never the main one. The probe does not
/// establish a bound on the command's total duration.
#[tauri::command]
pub async fn proxd_restart() -> Result<LaunchAgentStatus, AppError> {
    tauri::async_runtime::spawn_blocking(|| {
        if !is_loaded() {
            return Err(AppError::local(
                "unavailable",
                "the daemon isn't running as the login item — restart it manually",
            ));
        }
        launchctl(&["kickstart", "-k", &format!("{}/{LABEL}", gui_domain())])
            .map_err(|e| AppError::local("io", format!("launchctl kickstart: {e}")))?;
        launch_agent_status()
    })
    .await
    .map_err(|e| AppError::local("io", format!("restart task: {e}")))?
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
        let s = plist_contents(p, Path::new("/l"));
        assert!(s.contains(&format!("<string>{LABEL}</string>")));
        assert!(s.contains("<string>/Applications/Proxenos.app/Contents/MacOS/proxd</string>"));
        assert!(s.contains("<key>RunAtLoad</key>"));
        assert!(s.contains("<key>KeepAlive</key>"));
        // Well-formed enough to start with the XML prolog + DOCTYPE.
        assert!(s.starts_with("<?xml"));
        assert!(s.contains("<!DOCTYPE plist"));
    }

    use std::time::{Duration, Instant};

    /// The probe agent's grace: short, so the live test runs in seconds.
    const PROBE_EXIT_TIMEOUT_SECS: u64 = 3;

    /// A throwaway agent that ignores SIGTERM (the disposition survives
    /// exec, so `sleep` ignores it too), standing in for a proxd whose
    /// drain outlasts the bootout: only launchd's SIGKILL ends it. It
    /// writes its pid to `ready` once the trap is set; a TERM before that
    /// kills it at once and the drain never opens.
    fn probe_plist(label: &str, ready: &Path) -> String {
        format!(
            r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
    <key>Label</key>
    <string>{label}</string>
    <key>ProgramArguments</key>
    <array>
        <string>/bin/sh</string>
        <string>-c</string>
        <string>trap "" TERM; echo $$ > '{ready}'; while :; do sleep 1; done</string>
    </array>
    <key>RunAtLoad</key>
    <true/>
    <key>KeepAlive</key>
    <true/>
    <key>ExitTimeOut</key>
    <integer>{PROBE_EXIT_TIMEOUT_SECS}</integer>
</dict>
</plist>
"#,
            ready = xml_escape(&ready.display().to_string()),
        )
    }

    fn probe_pid(service: &str) -> Option<u32> {
        let out = Command::new("/bin/launchctl")
            .args(["print", service])
            .output()
            .ok()?;
        if !out.status.success() {
            return None;
        }
        String::from_utf8_lossy(&out.stdout)
            .lines()
            .find_map(|l| l.trim().strip_prefix("pid = ")?.parse().ok())
    }

    /// The probe's pid once launchd runs it AND it has set its trap.
    fn ready_pid(service: &str, ready: &Path) -> u32 {
        let start = Instant::now();
        loop {
            let pid = probe_pid(service).filter(|p| {
                std::fs::read_to_string(ready).is_ok_and(|s| s.trim() == p.to_string())
            });
            if let Some(pid) = pid {
                return pid;
            }
            assert!(
                start.elapsed() < Duration::from_secs(5),
                "the probe running, trap set"
            );
            std::thread::sleep(Duration::from_millis(100));
        }
    }

    fn alive(pid: u32) -> bool {
        Command::new("/bin/kill")
            .args(["-0", &pid.to_string()])
            .status()
            .is_ok_and(|s| s.success())
    }

    /// What one `bootout` left behind at the moment it returned, and
    /// whether a bootstrap straight after it succeeded.
    struct Bootout {
        took: Duration,
        loaded_at_return: bool,
        old_alive_at_return: bool,
        bootstrap: Result<(), String>,
    }

    fn bootout_then_bootstrap(
        bootout: &[&str],
        service: &str,
        domain: &str,
        plist: &str,
        old: u32,
    ) -> Bootout {
        let start = Instant::now();
        let _ = launchctl(bootout);
        let took = start.elapsed();
        let loaded_at_return = launchctl(&["print", service]).is_ok();
        let old_alive_at_return = alive(old);
        let bootstrap = launchctl(&["bootstrap", domain, plist]);
        Bootout {
            took,
            loaded_at_return,
            old_alive_at_return,
            bootstrap,
        }
    }

    /// Boots the probe out on every exit path, a panic included.
    struct ProbeGuard {
        service: String,
    }

    impl Drop for ProbeGuard {
        fn drop(&mut self) {
            let _ = launchctl(&["bootout", &self.service]);
            let start = Instant::now();
            while launchctl(&["print", &self.service]).is_ok()
                && start.elapsed() < Duration::from_secs(PROBE_EXIT_TIMEOUT_SECS + 5)
            {
                std::thread::sleep(Duration::from_millis(100));
            }
        }
    }

    /// Live, opt-in (`PROXENOS_LIVE_LAUNCHD_TESTS=1`; ~10 s): the tripwire
    /// for `enable`'s bootout→bootstrap, and selfhost's `svc_up` twin. They
    /// need no wait because a bootout that names the PLIST returns only
    /// once the old process is gone (measured on mac-dev 2026-10-06: 4.05 s
    /// at ExitTimeOut 4, 50.05 s at 50). The control arm is the
    /// service-target form, which returns at once with the job still
    /// loaded, and the bootstrap after it fails `5: Input/output error`:
    /// it shows this probe detects the race, so the path arm passing means
    /// launchd still waits. If a macOS release makes the path form
    /// asynchronous, the path arm fails here, and both callers need a wait
    /// on `launchctl print` before they bootstrap.
    #[test]
    fn live_bootout_by_plist_path_returns_once_the_old_process_is_gone() {
        if std::env::var_os("PROXENOS_LIVE_LAUNCHD_TESTS").is_none() {
            eprintln!("SKIP: opt-in: set PROXENOS_LIVE_LAUNCHD_TESTS=1 to drive the real launchd");
            return;
        }
        let dir = tempfile::tempdir().unwrap();
        let label = format!("systems.proxenos.test.bootout.{}", std::process::id());
        let plist = dir.path().join(format!("{label}.plist"));
        let ready = dir.path().join("ready");
        std::fs::write(&plist, probe_plist(&label, &ready)).unwrap();
        let domain = gui_domain();
        let service = format!("{domain}/{label}");
        let plist_s = plist.display().to_string();
        let grace = Duration::from_secs(PROBE_EXIT_TIMEOUT_SECS);
        let _guard = ProbeGuard {
            service: service.clone(),
        };
        launchctl(&["bootstrap", &domain, &plist_s]).unwrap();

        // The path form: what enable() and svc_up run.
        let first = ready_pid(&service, &ready);
        let path = bootout_then_bootstrap(
            &["bootout", &domain, &plist_s],
            &service,
            &domain,
            &plist_s,
            first,
        );
        assert!(
            !path.loaded_at_return,
            "the path-form bootout returned with the job still loaded ({:?})",
            path.took
        );
        assert!(
            !path.old_alive_at_return,
            "the path-form bootout returned with the old process alive"
        );
        assert!(
            path.took >= grace - Duration::from_millis(500),
            "the path-form bootout waited out the grace ({:?})",
            path.took
        );
        path.bootstrap
            .expect("a bootstrap straight after a path-form bootout");

        // The control: the service-target form.
        let second = ready_pid(&service, &ready);
        assert_ne!(second, first, "the bootstrap started a fresh process");
        let target =
            bootout_then_bootstrap(&["bootout", &service], &service, &domain, &plist_s, second);
        assert!(
            target.took < grace,
            "the target-form bootout returned at once ({:?})",
            target.took
        );
        assert!(
            target.loaded_at_return && target.old_alive_at_return,
            "the target-form bootout left the job draining"
        );
        let raced = target
            .bootstrap
            .expect_err("a bootstrap during the drain fails: the race this probe must see");
        assert!(
            raced.contains("5: Input/output error"),
            "the race's error: {raced}"
        );
    }

    /// The grace parses as the integer `launchd.plist(5)` documents, not
    /// merely as text in the file: `plutil` ships in every macOS base system.
    #[test]
    fn plist_sets_exit_timeout_50_as_an_integer() {
        let dir = tempfile::tempdir().unwrap();
        let f = dir.path().join("p.plist");
        let proxd = Path::new("/Applications/Proxenos.app/Contents/MacOS/proxd");
        std::fs::write(&f, plist_contents(proxd, Path::new("/l"))).unwrap();
        let out = Command::new("/usr/bin/plutil")
            .args(["-extract", "ExitTimeOut", "raw", "-expect", "integer"])
            .arg(&f)
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
        assert_eq!(String::from_utf8_lossy(&out.stdout).trim(), "50");
    }

    /// The variable proxd reads, as launchd reads the plist: the usual place
    /// in the user's own folder, its `&` escaped.
    #[test]
    fn plist_names_the_log_file_for_the_daemon() {
        let dir = tempfile::tempdir().unwrap();
        let f = dir.path().join("p.plist");
        let proxd = Path::new("/Applications/Proxenos.app/Contents/MacOS/proxd");
        let log = log_path(Path::new("/home-of/a&b"));
        std::fs::write(&f, plist_contents(proxd, &log)).unwrap();
        let out = Command::new("/usr/bin/plutil")
            .args(["-extract", "EnvironmentVariables.PROXENOS_LOG_FILE"])
            .args(["raw", "-expect", "string"])
            .arg(&f)
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
        assert_eq!(
            String::from_utf8_lossy(&out.stdout).trim(),
            "/home-of/a&b/Library/Logs/Proxenos/proxd.log"
        );
    }

    #[test]
    fn plist_escapes_an_ampersand_path() {
        let p = Path::new("/Users/a&b/Proxenos.app/Contents/MacOS/proxd");
        let s = plist_contents(p, Path::new("/l"));
        assert!(s.contains("/Users/a&amp;b/Proxenos.app/Contents/MacOS/proxd"));
        assert!(!s.contains("a&b/"));
    }
}
