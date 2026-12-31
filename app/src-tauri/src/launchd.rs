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
//!
//! **Daemon refresh.** An app update replaces `proxd`'s file in the bundle,
//! by the updater or by hand, and launchd keeps the old process running. So
//! the app compares the two versions and OFFERS a refresh, as on Linux
//! (`proxd_refresh.rs`): it writes the plist again and starts the job from
//! it, never on its own, since that ends running sandboxes. Until then the
//! old daemon runs beside the new files.

use crate::daemon::{ConnectedAt, DaemonState};
use crate::proxd_refresh::{
    DAEMON_OPS, LoginItem, TEMPORARY_COPY, is_default_daemon, login_item, login_item_notice,
    one_at_a_time, proxd_version, refresh_at, refresh_state, start_refresh,
};
use crate::types::{AppError, LaunchAgentStatus, ProxdRefreshState};
use std::path::{Path, PathBuf};
use std::process::Command;
use tokio::sync::{Mutex, MutexGuard};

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
fn is_loaded(launchctl: Launchctl) -> bool {
    launchctl(&["print", &format!("{}/{LABEL}", gui_domain())]).is_ok()
}

/// [`launchctl`], or a test's stand-in.
type Launchctl<'a> = &'a mut dyn FnMut(&[&str]) -> Result<(), String>;

/// The program that the installed plist starts, as macOS's own `plutil` reads
/// it. `None` with no plist, or with one that names none.
fn plist_program(plist: &Path) -> Option<PathBuf> {
    let out = Command::new("/usr/bin/plutil")
        .args(["-extract", "ProgramArguments.0", "raw", "-o", "-"])
        .arg(plist)
        .output()
        .ok()?;
    let text = String::from_utf8(out.stdout).ok()?;
    let program = text.strip_suffix('\n').unwrap_or(&text);
    (out.status.success() && !program.is_empty()).then(|| PathBuf::from(program))
}

/// Whether `proxd` is on a read-only volume: the app was opened from its disk
/// image, or macOS runs a downloaded copy from a temporary place. Both paths
/// go away, so the switch refuses to make such a copy the login item.
fn is_temporary(proxd: &Path) -> bool {
    rustix::fs::statvfs(proxd)
        .is_ok_and(|v| v.f_flag.contains(rustix::fs::StatVfsMountFlags::RDONLY))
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
    enable_at(
        &proxd,
        &plist_path()?,
        &log_path(&home()?),
        &DAEMON_OPS,
        &mut ensure_default_config,
        &mut launchctl,
    )
}

/// [`enable`] past its path resolution, under `ops` ([`DAEMON_OPS`]). A copy
/// of the app in a temporary place refuses before it writes anything: the
/// login item would name a path that goes away.
fn enable_at(
    proxd: &Path,
    plist: &Path,
    log: &Path,
    ops: &Mutex<()>,
    default_config: &mut dyn FnMut() -> Result<(), AppError>,
    launchctl: Launchctl,
) -> Result<(), AppError> {
    let one = one_at_a_time(ops)?;
    if is_temporary(proxd) {
        return Err(AppError::local("unavailable", TEMPORARY_COPY));
    }
    default_config()?;
    install_login_item(proxd, plist, log, &one, launchctl)
}

/// Write the plist for `proxd` and start the job from it, in place of the one
/// that runs: the toggle's and a refresh's last step. A `kickstart` would
/// restart the job launchd has loaded, without what a newer app's plist adds.
fn install_login_item(
    proxd: &Path,
    plist: &Path,
    log: &Path,
    _one: &MutexGuard<'_, ()>,
    launchctl: Launchctl,
) -> Result<(), AppError> {
    if let Some(parent) = plist.parent() {
        std::fs::create_dir_all(parent)
            .map_err(|e| AppError::local("io", format!("create LaunchAgents dir: {e}")))?;
    }
    // Written beside it and renamed, so a write cut short leaves the old one.
    let tmp = plist.with_extension("tmp");
    std::fs::write(&tmp, plist_contents(proxd, log))
        .and_then(|()| std::fs::rename(&tmp, plist))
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
    launchctl(&["bootstrap", &domain, &plist_str]).map_err(|e| {
        let down = if is_loaded(launchctl) {
            ""
        } else {
            "; the daemon is not running now"
        };
        AppError::local("io", format!("launchctl bootstrap: {e}{down}"))
    })
}

fn disable() -> Result<(), AppError> {
    disable_at(&plist_path()?, &DAEMON_OPS, &mut launchctl)
}

/// [`disable`] past its path resolution, under `ops` ([`DAEMON_OPS`]).
fn disable_at(plist: &Path, ops: &Mutex<()>, launchctl: Launchctl) -> Result<(), AppError> {
    let _one = one_at_a_time(ops)?;
    let domain = gui_domain();
    // Bootout by path if the plist is present, else by service target in
    // case the file is gone but the agent is still loaded. Either way a
    // not-loaded result is fine. The target form returns before the old
    // process exits; nothing bootstraps after it here, and `enable`'s
    // path-form bootout still waits out a job that is mid-exit.
    if plist.exists() {
        let _ = launchctl(&["bootout", &domain, &plist.display().to_string()]);
        std::fs::remove_file(plist)
            .map_err(|e| AppError::local("io", format!("remove plist: {e}")))?;
    } else {
        let _ = launchctl(&["bootout", &format!("{domain}/{LABEL}")]);
    }
    Ok(())
}

/// The launch-at-login state for the Settings toggle. `async`: it starts
/// programs, and a slow one must not stop the window.
#[tauri::command(async)]
pub fn launch_agent_status() -> Result<LaunchAgentStatus, AppError> {
    let proxd = bundled_proxd_path();
    let plist = plist_path()?;
    let notice = proxd.as_deref().and_then(|own| {
        let item = login_item(plist_program(&plist), Some(own));
        login_item_notice(&item, is_temporary(own))
    });
    Ok(LaunchAgentStatus {
        available: proxd.is_some(),
        default_dir: crate::daemon::looks_in_default_dir(),
        registered: plist.exists(),
        running: is_loaded(&mut launchctl),
        proxd_path: proxd.map(|p| p.display().to_string()),
        notice,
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

/// Whether a refresh here replaces the daemon the app is connected to:
/// launchd runs the login item, the item starts this app's own `proxd`, and
/// the connected daemon is the one of the default state dir, which the login
/// item's bare `proxd` uses. Another state dir's daemon would stay as it is
/// while the login item's sandboxes end. A daemon started by hand on the
/// DEFAULT state dir is not told apart: the login item's cannot run beside it,
/// and launchd still has the job (linux-packaging.md, "known limits").
fn refresh_reaches_it(loaded: bool, item: &LoginItem, default_daemon: bool) -> bool {
    loaded && *item == LoginItem::Own && default_daemon
}

/// [`refresh_reaches_it`] on this Mac, for the daemon connected `at`.
/// The `bool` beside the bundled `proxd` is [`refresh_at`]'s: whether the
/// refresh may replace the daemon with it.
fn resolve_refresh(at: Option<&ConnectedAt>) -> Option<(PathBuf, bool)> {
    let own = bundled_proxd_path()?;
    let item = login_item(plist_program(&plist_path().ok()?), Some(&own));
    let loaded = is_loaded(&mut launchctl);
    let reaches = refresh_reaches_it(loaded, &item, is_default_daemon(at));
    Some((own, reaches))
}

/// Compare the running daemon's version (from the connected session) with the
/// bundled `proxd`'s, and say whether a refresh is offered: only for a
/// strictly newer bundle, and only when [`refresh_reaches_it`]. On a blocking
/// thread: it starts programs, one of them perhaps for the first time.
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

/// Start the bundled `proxd` in place of the running one, on the user's word.
/// The rule of the offer is checked again under the operation lock, against
/// the daemon's own answer. Booting the old job out waits for its drain (up
/// to `EXIT_TIMEOUT_SECS`), so the work runs on a blocking thread.
#[tauri::command]
pub async fn proxd_refresh(
    state: tauri::State<'_, DaemonState>,
) -> Result<LaunchAgentStatus, AppError> {
    let (one, running) = start_refresh(&DAEMON_OPS, &state).await?;
    tauri::async_runtime::spawn_blocking(move || {
        let plist = plist_path()?;
        let log = log_path(&home()?);
        refresh_at(
            &one,
            resolve_refresh(running.at.as_ref()),
            &running.version,
            &proxd_version,
            &mut |proxd: &Path| install_login_item(proxd, &plist, &log, &one, &mut launchctl),
        )?;
        launch_agent_status()
    })
    .await
    .map_err(|e| AppError::local("io", format!("refresh task: {e}")))?
}

/// byzantion/6.3: bounce the login-item daemon so a staged
/// `relay_selection` (or any config.toml launch default) applies.
/// `launchctl kickstart -k` kills-and-restarts the service in place —
/// distinct from `proxd_refresh`, which also writes the plist again. Refuses
/// while another daemon operation runs, and when launchd
/// doesn't manage the daemon here (a dev run / not registered); the UI
/// degrades to a "restart manually" hint. `kickstart -k` can block beyond
/// the exit grace (10.049 s at ExitTimeOut 4 in the M6.5 probe), so the
/// work runs on a blocking thread, never the main one. The probe does not
/// establish a bound on the command's total duration.
#[tauri::command]
pub async fn proxd_restart() -> Result<LaunchAgentStatus, AppError> {
    tauri::async_runtime::spawn_blocking(|| {
        restart_at(&DAEMON_OPS, &mut launchctl)?;
        launch_agent_status()
    })
    .await
    .map_err(|e| AppError::local("io", format!("restart task: {e}")))?
}

/// [`proxd_restart`] under `ops` ([`DAEMON_OPS`]).
fn restart_at(ops: &Mutex<()>, launchctl: Launchctl) -> Result<(), AppError> {
    let _one = one_at_a_time(ops)?;
    if !is_loaded(launchctl) {
        return Err(AppError::local(
            "unavailable",
            "the daemon isn't running as the login item — restart it manually",
        ));
    }
    launchctl(&["kickstart", "-k", &format!("{}/{LABEL}", gui_domain())])
        .map_err(|e| AppError::local("io", format!("launchctl kickstart: {e}")))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::proxd_refresh::refresh_offered;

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

    /// The program is read back from the very plist `enable` writes, whatever
    /// the path holds, and judged against this app's own.
    #[test]
    fn the_login_items_program_is_judged_against_this_apps_own() {
        let dir = tempfile::tempdir().unwrap();
        let plist = dir.path().join("p.plist");
        let copy = |name: &str| {
            let bin = dir.path().join(name).join("Contents/MacOS");
            std::fs::create_dir_all(&bin).unwrap();
            std::fs::write(bin.join("proxd"), b"").unwrap();
            bin.join("proxd")
        };
        let own = copy("A & B <1>.app");
        let other = copy("Other.app");
        std::os::unix::fs::symlink(own.parent().unwrap(), dir.path().join("link")).unwrap();
        let linked = dir.path().join("link/proxd");
        let gone = dir.path().join("Gone.app/Contents/MacOS/proxd");
        let judged = |program: &Path| {
            std::fs::write(&plist, plist_contents(program, Path::new("/l"))).unwrap();
            login_item(plist_program(&plist), Some(&own))
        };
        assert_eq!(judged(&own), LoginItem::Own);
        assert_eq!(judged(&linked), LoginItem::Own, "one file, two spellings");
        assert_eq!(judged(&other), LoginItem::Other(other.clone()));
        assert_eq!(judged(&gone), LoginItem::Gone(gone.clone()));
        std::fs::write(&plist, "not a plist").unwrap();
        assert_eq!(
            login_item(plist_program(&plist), Some(&own)),
            LoginItem::Unknown
        );
        std::fs::remove_file(&plist).unwrap();
        assert_eq!(
            login_item(plist_program(&plist), Some(&own)),
            LoginItem::Unknown
        );
    }

    /// An app update leaves the old daemon running, so a newer bundled `proxd`
    /// is offered; and only where the refresh would replace the daemon the app
    /// is connected to.
    #[test]
    fn a_newer_bundle_is_offered_where_the_refresh_reaches_the_daemon() {
        let other = LoginItem::Other("/Other.app/Contents/MacOS/proxd".into());
        let gone = LoginItem::Gone("/Gone.app/Contents/MacOS/proxd".into());
        let own = LoginItem::Own;
        // (row, launchd runs it, the item, the default state dir's daemon,
        // the bundle's version, offered) against a running 0.31.1
        let rows = [
            ("newer", true, &own, true, Some("0.31.2"), true),
            ("equal", true, &own, true, Some("0.31.1"), false),
            ("older", true, &own, true, Some("0.31.0"), false),
            ("no version", true, &own, true, None, false),
            ("not loaded", false, &own, true, Some("0.31.2"), false),
            ("another copy's", true, &other, true, Some("0.31.2"), false),
            ("gone", true, &gone, true, Some("0.31.2"), false),
            (
                "unknown",
                true,
                &LoginItem::Unknown,
                true,
                Some("0.31.2"),
                false,
            ),
            ("another daemon", true, &own, false, Some("0.31.2"), false),
        ];
        for (row, loaded, item, default_daemon, bundled, want) in rows {
            let reaches = refresh_reaches_it(loaded, item, default_daemon);
            assert_eq!(
                refresh_offered(!reaches, Some("0.31.1"), bundled),
                want,
                "{row}"
            );
        }
    }

    /// Only a read-only volume is temporary: the system's own is one, and the
    /// place a test may write to is not.
    #[test]
    fn a_read_only_volume_is_a_temporary_place() {
        let dir = tempfile::tempdir().unwrap();
        assert!(!is_temporary(dir.path()));
        assert!(is_temporary(Path::new("/usr/bin/true")));
    }

    /// The refresh writes this build's plist before it starts the job from it,
    /// and boots the old job out first, by the plist's path.
    #[test]
    fn a_refresh_writes_the_plist_and_starts_the_job_from_it() {
        let dir = tempfile::tempdir().unwrap();
        let plist = dir.path().join("LaunchAgents/p.plist");
        let proxd = Path::new("/Applications/Proxenos.app/Contents/MacOS/proxd");
        let ops = Mutex::new(());
        let one = one_at_a_time(&ops).unwrap();
        let mut calls: Vec<Vec<String>> = Vec::new();
        refresh_at(
            &one,
            Some((proxd.to_path_buf(), true)),
            "0.31.1",
            &|_| Some("0.31.2".to_string()),
            &mut |proxd| {
                install_login_item(proxd, &plist, Path::new("/new.log"), &one, &mut |args| {
                    let written = std::fs::read_to_string(&plist).unwrap();
                    assert!(written.contains("<string>/new.log</string>"));
                    calls.push(args.iter().map(ToString::to_string).collect());
                    Ok(())
                })
            },
        )
        .unwrap();
        assert!(!plist.with_extension("tmp").exists());
        let (domain, plist_s) = (gui_domain(), plist.display().to_string());
        assert_eq!(
            calls,
            [
                ["bootout", &domain, &plist_s],
                ["bootstrap", &domain, &plist_s]
            ]
        );
    }

    /// When the new job cannot be started, the error says that no daemon runs,
    /// unless launchd still has the old one.
    #[test]
    fn a_failed_start_says_whether_a_daemon_still_runs() {
        let dir = tempfile::tempdir().unwrap();
        let plist = dir.path().join("p.plist");
        let ops = Mutex::new(());
        for (loaded, want) in [
            (false, "error; the daemon is not running now"),
            (true, "error"),
        ] {
            let failed = install_login_item(
                Path::new("/p/proxd"),
                &plist,
                Path::new("/l"),
                &one_at_a_time(&ops).unwrap(),
                &mut |args| match args[0] {
                    "bootstrap" => Err("5: Input/output error".to_string()),
                    "print" if !loaded => Err("no such service".to_string()),
                    _ => Ok(()),
                },
            );
            let said = failed.unwrap_err().message;
            assert!(said.ends_with(want), "loaded {loaded}: {said}");
        }
    }

    /// Turned on in a copy of the app on a read-only volume, as an opened disk
    /// image is, the toggle refuses and leaves everything as it was. The same
    /// call in a lasting place writes the login item.
    #[test]
    fn a_copy_in_a_temporary_place_is_never_made_the_login_item() {
        let dir = tempfile::tempdir().unwrap();
        let lasting = dir.path().join("proxd");
        std::fs::write(&lasting, b"").unwrap();
        let ops = Mutex::new(());
        for (proxd, want) in [(Path::new("/usr/bin/true"), 0), (&*lasting, 1)] {
            let plist = dir.path().join(format!("{want}.plist"));
            let (mut configs, mut calls) = (0, 0);
            let done = enable_at(
                proxd,
                &plist,
                Path::new("/l"),
                &ops,
                &mut || {
                    configs += 1;
                    Ok(())
                },
                &mut |_| {
                    calls += 1;
                    Ok(())
                },
            );
            assert_eq!((configs, calls), (want, 2 * want), "{proxd:?}: {done:?}");
            assert_eq!(plist.exists(), want == 1, "{proxd:?}");
            if want == 0 {
                assert_eq!(done.unwrap_err().message, TEMPORARY_COPY);
            } else {
                done.unwrap();
            }
        }
    }

    /// While a refresh holds the lock, turning the toggle on or off and
    /// Restart refuse before any step.
    #[test]
    fn a_toggle_or_restart_during_a_refresh_refuses_before_any_step() {
        let dir = tempfile::tempdir().unwrap();
        let plist = dir.path().join("p.plist");
        std::fs::write(&plist, "kept").unwrap();
        let ops = Mutex::new(());
        let _held = one_at_a_time(&ops).unwrap();
        let mut none = |args: &[&str]| -> Result<(), String> { panic!("ran {args:?}") };
        let mut no_config = || -> Result<(), AppError> { panic!("wrote the config") };
        let log = Path::new("/l");
        for refused in [
            enable_at(&plist, &plist, log, &ops, &mut no_config, &mut none),
            disable_at(&plist, &ops, &mut none),
            restart_at(&ops, &mut none),
        ] {
            assert!(refused.unwrap_err().message.contains("in progress"));
        }
        assert_eq!(std::fs::read_to_string(&plist).unwrap(), "kept");
    }

    #[test]
    fn plist_escapes_an_ampersand_path() {
        let p = Path::new("/Users/a&b/Proxenos.app/Contents/MacOS/proxd");
        let s = plist_contents(p, Path::new("/l"));
        assert!(s.contains("/Users/a&amp;b/Proxenos.app/Contents/MacOS/proxd"));
        assert!(!s.contains("a&b/"));
    }
}
