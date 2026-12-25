// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! The parts of the daemon refresh that do not depend on the service manager:
//! which `proxd` the login service runs, when a newer one is offered, and the
//! one lock that every operation on the service holds. `systemd.rs` and
//! `launchd.rs` bring the steps.

use crate::daemon::{DaemonState, StatusWaitExpired};
use crate::types::AppError;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;
use tokio::sync::{Mutex, MutexGuard};

/// The one lock every operation on the unit or its files holds: a refresh,
/// the launch-at-login toggle (either way) and a restart each run on their
/// own blocking thread, and the UI disables only the clicked button — so
/// without it a toggle or Restart during a refresh's stop→copy window started
/// the OLD daemon while the new files moved in beside it (S8, #665
/// adversarial check). The seams take it as a parameter so each test has its
/// own and threaded `cargo test` never sees another test's. The async mutex's
/// guard is Send: a refresh takes it before reading the connected version,
/// then carries it into the blocking work through the version check and deploy.
pub(crate) static DAEMON_OPS: Mutex<()> = Mutex::const_new(());

/// Take `ops` or refuse at once. Refuse, not wait: a waiting Restart would
/// bounce the daemon the refresh just started, dropping its sessions twice,
/// and a waiting toggle would leave its button pending for the whole drain
/// with nothing said; a refusal says why, and the retry acts on the state
/// the finished operation left. The mutex does not poison: it guards no
/// data, and every operation reads the files and unit afresh.
pub(crate) fn one_at_a_time(ops: &Mutex<()>) -> Result<MutexGuard<'_, ()>, AppError> {
    ops.try_lock().map_err(|_| {
        AppError::local(
            "unavailable",
            "another daemon operation (a refresh, a launch-at-login change or a restart) \
             is in progress; try again when it finishes",
        )
    })
}

/// The pure precedence (env override → PATH → known location → bundled), split
/// out so it's testable without mutating process env (`set_var` is `unsafe` in
/// edition 2024 and banned in this crate). `is_bundled` is true only for the
/// final (bundled) arm; every external source is marked false so the refresh
/// path defers to it (decision 3).
#[cfg(any(target_os = "linux", test))]
pub(crate) fn resolve_proxd_with(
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

/// The path the unit `ExecStart`s: the stable copy for a *bundled* proxd, the
/// external binary in place otherwise. (The copy itself happens in
/// `deploy_unit`; this is the pure path choice, split out for testing like
/// `resolve_proxd_with`.)
#[cfg(any(target_os = "linux", test))]
pub(crate) fn exec_path_for(source: &Path, is_bundled: bool, stable: &Path) -> PathBuf {
    if is_bundled {
        stable.to_path_buf()
    } else {
        source.to_path_buf()
    }
}

/// The version a `proxd` binary reports (`proxd --version` → `proxd X.Y.Z`),
/// the last whitespace token. `None` if the binary can't be run.
pub(crate) fn proxd_version(path: &Path) -> Option<String> {
    let out = Command::new(path).arg("--version").output().ok()?;
    if !out.status.success() {
        return None;
    }
    let text = String::from_utf8_lossy(&out.stdout);
    text.split_whitespace().last().map(|v| v.to_string())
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

/// Decision-4's upgrade-only rule, one comparison for the offer AND the
/// command: a bundled (not external) `proxd` whose version is strictly newer
/// than the CONNECTED daemon's. It compares what is connected, not what is
/// installed — a hand-run older daemon on the socket makes an older bundle
/// look newer.
pub(crate) fn refresh_offered(
    external: bool,
    running: Option<&str>,
    resolved: Option<&str>,
) -> bool {
    !external
        && match (running, resolved) {
            (Some(running), Some(resolved)) => version_is_newer(resolved, running),
            _ => false,
        }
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
pub(crate) async fn start_refresh<'a>(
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

/// `proxd_refresh` past reading the connected version, with the version
/// read (`proxd --version` of the resolved, i.e. bundled, binary — the one
/// the offer runs) and the deploy passed in for a test. The command re-checks
/// the offer's rule itself (#665 round 1): the offer is only what the pane
/// shows, and nothing stopped a call when it was not shown. The connected
/// version is required: with no daemon connected, [`start_refresh`] refuses
/// before this runs.
pub(crate) fn refresh_at(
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

#[cfg(test)]
mod tests {
    use super::*;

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
        let stable = Path::new("/state/proxenos/bin/proxd");
        // A bundled proxd ($APPDIR FUSE mount) is ExecStart'd from the stable
        // copy, never the source; an external one runs in place.
        assert_eq!(exec_path_for(bundled, true, stable), stable);
        assert_eq!(exec_path_for(external, false, stable), external);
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
