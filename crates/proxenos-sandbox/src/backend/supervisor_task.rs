// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! Per-sandbox supervisor task: tracks the init process via pidfd,
//! enforces wall-clock limits, infers termination reason from
//! cgroup memory events, and emits the corresponding audit.
//!
//! Each native sandbox spawns one supervisor task at create-time.
//! The task `select!`s between two arms:
//!
//! - **pidfd readability** — the init process exited (gracefully or
//!   killed). The task reads `${cgroup_path}/memory.events`'s
//!   `oom_kill` counter to distinguish `MemoryLimitExceeded` from
//!   `Graceful` — sampled BEFORE the `ExitGate` mutex is awaited
//!   (future/0085): a `destroy()` holding the gate parks this task for
//!   as long as its teardown takes, and the emptied cgroup does not
//!   wait. Evidence that is still unreadable is recorded legibly
//!   (`OomEvidence::Unavailable` ⇒ one WARN, then `Graceful` — plain
//!   text: the type is crate-private, so an intra-doc link would not
//!   resolve in public docs).
//! - **wall-clock sleep** — the sandbox lived past
//!   `SandboxSpec.limits.wall_time`. When the libcontainer state loads,
//!   the task calls `SIGTERM` on the container and waits a 5-second
//!   grace; otherwise it goes straight on. Then it runs `destroy()`'s own
//!   stop (`SIGKILL`, observed within its bound; `Container::delete(true)`
//!   once the init is seen dead). Termination reason is
//!   `WallClockExceeded` — recorded ONLY on that observation
//!   (future/0118). An unconfirmed stop records and releases nothing; the
//!   task logs a WARN and retries after a backoff (10 s doubling to a
//!   300 s cap), still watching the pidfd, whose exit is then recorded as
//!   `WallClockExceeded` if an attempt issued a signal, else by the
//!   destroy hint or as `Graceful` (#607 R3).
//!
//! In all paths, if `gate.destroy_owns_cleanup` is true the task
//! exits silently — `destroy()` owns the row and audit emission.
//! `gate.destroy_signalled` is a different thing (future/0088): a
//! `destroy()` that issued a kill but could not observe the init dead
//! within its bound returns `Err`, claims nothing, and leaves the
//! entry intact; this task is then the observer, and the flag makes it
//! record `Killed { signal: 9 }` rather than `Graceful`. OOM evidence
//! still wins. Otherwise the task runs the SAME host-side teardown `destroy()`
//! runs, via `native_linux::HostState::teardown` (plain text — that
//! item is crate-internal, so an intra-doc link would not resolve in
//! public docs) (R20): the two exit paths leave identical
//! post-conditions.
//!
//! 4.4b cannot recover the init's exit code or terminating signal:
//! libcontainer's `with_detach(true)` reparents the init to PID 1
//! via an intermediate-process double-fork, so `waitid(P_PIDFD)`
//! from the daemon returns `ECHILD`. The audit emits
//! `exit_code = -1` (the documented sentinel in
//! `proto/audit_events.proto`); 4.4c may recover real exit codes
//! via the entrypoint's control channel.

use crate::attribution::Attribution;
use crate::backend::gate::ExitGate;
use crate::backend::native_linux::StopEvidence;
use crate::sandbox::TerminationReason;
use crate::store::SandboxStore;
use libcontainer::container::Container;
use proxenos_audit::{AuditLog, AuditLogExt};
use proxenos_proto::audit::SandboxUnexpectedTerminationPayload;
use proxenos_types::SandboxId;
use std::io;
use std::os::fd::OwnedFd;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::Duration;
use time::OffsetDateTime;
use tokio::io::unix::AsyncFd;
use tokio::time::sleep;

/// Inputs the supervisor task needs to do its cleanup. Bundled
/// into a struct because [`spawn`]'s argument list would otherwise
/// trip clippy's `too_many_arguments` lint, and the bundling makes
/// the call site at the backend more readable too.
pub struct SupervisorContext {
    /// Sandbox ID the task is responsible for.
    pub sandbox_id: SandboxId,
    /// PID of the container's init process. Used for SIGTERM/SIGKILL
    /// targeting via libcontainer (`Container::kill(.., true)`
    /// signals all processes in the cgroup).
    pub init_pid: i32,
    /// Pidfd opened in the daemon at create-time. Awaited via
    /// `AsyncFd::readable()`; readability fires when the init
    /// process exits.
    pub pidfd: OwnedFd,
    /// `/sys/fs/cgroup/proxenos/<id>` — the supervisor reads
    /// `${cgroup_path}/memory.events` to detect OOM kills.
    pub cgroup_path: PathBuf,
    /// Maximum wall-clock lifetime of the sandbox. After this
    /// elapses, the supervisor sends SIGTERM, then SIGKILL, then
    /// `Container::delete(true)`.
    pub wall_time: Duration,
    /// `${state_dir}/sandbox-state/<id>` — `Container::load` reads
    /// the libcontainer state from here, both for sending signals
    /// and for `delete()`.
    pub container_root: PathBuf,
    /// `${state_dir}/sandboxes/<id>` — removed at exit.
    pub bundle_path: PathBuf,
    /// Coordination state between the supervisor and `destroy()`.
    pub gate: Arc<ExitGate>,
    /// Store for `mark_sandbox_terminated`.
    pub store: Arc<SandboxStore>,
    /// Audit log for `sandbox.unexpected_termination`.
    pub audit: Arc<dyn AuditLog>,
    /// PID-attribution map; the PID is unregistered on exit.
    pub attribution: Arc<Attribution>,
    /// Actor (typically the sandbox's owning user) recorded on
    /// the `sandbox.unexpected_termination` audit entry.
    pub actor_user: proxenos_types::UserId,
    /// Handles to the backend's host-side per-sandbox state — the
    /// `active` entry (listener + inference accept tasks, control
    /// socket dir), the three control-host maps, and the egress
    /// registration. The unobserved-exit path releases exactly what
    /// `destroy()` releases (R20); before this it released NONE of it,
    /// so a container that exited on its own left a live inference
    /// accept loop and a stale `live_control_channels` entry for the
    /// daemon's lifetime.
    pub(super) host: super::native_linux::HostState,
}

impl std::fmt::Debug for SupervisorContext {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SupervisorContext")
            .field("sandbox_id", &self.sandbox_id)
            .field("init_pid", &self.init_pid)
            .field("cgroup_path", &self.cgroup_path)
            .field("wall_time", &self.wall_time)
            .finish_non_exhaustive()
    }
}

/// Outcome of the supervisor's primary `select!`. Determines which
/// cleanup arm runs next.
enum WaitOutcome {
    /// pidfd became readable: init exited (graceful, OOM, signal,
    /// or destroy()-ordered).
    Exited,
    /// `tokio::time::sleep(wall_time)` elapsed first. The
    /// supervisor needs to kill the container and mark
    /// `WallClockExceeded`.
    WallClock,
}

/// Spawn the per-sandbox supervisor task. Returns immediately;
/// the task lives until the container's init process is observed dead
/// (by the pidfd, by its own wall-clock stop, or by `destroy()`).
pub fn spawn(ctx: SupervisorContext) {
    tokio::spawn(async move {
        run(ctx, wall_clock_stop, wall_clock_retry_backoff).await;
    });
}

/// [`spawn`] over an injected wall-clock stop and retry schedule — the
/// `destroy_with_stop` pattern: the hermetic tests hand in EVIDENCE (and a
/// short schedule), and the loop, the gate and the recording stay the
/// production code.
#[cfg(test)]
pub(super) fn spawn_with_stop<F, Fut>(
    ctx: SupervisorContext,
    stop: F,
    backoff: fn(u32) -> Duration,
) -> tokio::task::JoinHandle<()>
where
    F: FnMut(i32, PathBuf, SandboxId) -> Fut + Send + 'static,
    Fut: std::future::Future<Output: Into<WallClockAttempt>> + Send,
{
    tokio::spawn(async move {
        run(ctx, stop, backoff).await;
    })
}

async fn run<F, Fut>(ctx: SupervisorContext, mut stop: F, backoff: fn(u32) -> Duration)
where
    F: FnMut(i32, PathBuf, SandboxId) -> Fut,
    Fut: std::future::Future<Output: Into<WallClockAttempt>>,
{
    // Destructure to move `pidfd` separately into AsyncFd; the
    // remaining fields rebuild a borrow-friendly cleanup context
    // for the handlers.
    let SupervisorContext {
        sandbox_id,
        init_pid,
        pidfd,
        cgroup_path,
        wall_time,
        container_root,
        bundle_path,
        gate,
        store,
        audit,
        attribution,
        actor_user,
        host,
    } = ctx;

    // Wrap the pidfd in an AsyncFd so tokio's reactor handles
    // edge-triggered readability for us.
    let async_fd = match AsyncFd::new(pidfd) {
        Ok(fd) => fd,
        Err(e) => {
            tracing::error!(
                sandbox_id = %sandbox_id,
                error = %e,
                "supervisor: AsyncFd::new on pidfd failed; cannot watch sandbox"
            );
            return;
        }
    };

    let cleanup = CleanupCtx {
        sandbox_id,
        init_pid,
        cgroup_path,
        container_root,
        bundle_path,
        gate,
        store,
        audit,
        attribution,
        actor_user,
        host,
    };

    // future/0118: the wall clock is ENFORCED until a stop is observed, not
    // fired once. An attempt that cannot observe the init dead records
    // nothing and is retried after a backoff; the pidfd stays the observer
    // throughout, so a death in between is recorded by the exit arm.
    let mut deadline = tokio::time::Instant::now() + wall_time;
    let mut failed_attempts: u32 = 0;
    // A failed attempt that ISSUED a signal (a SIGTERM or kill call that
    // ran, even if it errored partway): the hint the exit arm reads.
    let mut wall_clock_signalled = false;
    loop {
        // `biased`: when the init has died AND the deadline has passed, the
        // exit wins — its OOM sample is the evidence, and a stop would only
        // observe a corpse and record `WallClockExceeded` over it.
        let outcome = tokio::select! {
            biased;
            readable = async_fd.readable() => {
                match readable {
                    Ok(_guard) => WaitOutcome::Exited,
                    Err(e) => {
                        tracing::error!(
                            sandbox_id = %sandbox_id,
                            error = %e,
                            "supervisor: AsyncFd::readable error; treating as exited"
                        );
                        WaitOutcome::Exited
                    }
                }
            }
            _ = tokio::time::sleep_until(deadline) => WaitOutcome::WallClock,
        };

        // future/0085: sample the cgroup's `memory.events` NOW, before any
        // other await — in particular before `handle_exited` waits on the
        // `ExitGate`. The wall-clock arm does not use the sample (the
        // timer is the reason); reading it unconditionally keeps the one
        // sample point ahead of every await.
        let evidence = exit_evidence(Some(read_oom_kill_count(&cleanup.cgroup_path)));

        let outcome_str = match outcome {
            WaitOutcome::Exited => "exited",
            WaitOutcome::WallClock => "wall_clock",
        };
        tracing::info!(sandbox_id = %sandbox_id, init_pid, outcome = outcome_str, "supervisor: wait outcome");
        match outcome {
            WaitOutcome::Exited => {
                handle_exited(&cleanup, evidence, wall_clock_signalled).await;
                return;
            }
            WaitOutcome::WallClock => match handle_wall_clock(&cleanup, &mut stop).await {
                Enforcement::Closed => return,
                Enforcement::Unconfirmed(attempt) => {
                    failed_attempts = failed_attempts.saturating_add(1);
                    wall_clock_signalled |= attempt.signalled();
                    let retry_in = backoff(failed_attempts);
                    tracing::warn!(
                        sandbox_id = %sandbox_id,
                        init_pid,
                        attempt = failed_attempts,
                        retry_in_secs = retry_in.as_secs(),
                        sigterm_issued = attempt.sigterm_issued,
                        evidence = ?attempt.evidence,
                        "supervisor: wall-clock stop unconfirmed; the sandbox stays ACTIVE with \
                         its entry, observer and egress policy — retrying (future/0118)"
                    );
                    deadline = tokio::time::Instant::now() + retry_in;
                }
            },
        }
    }
}

/// What one wall-clock enforcement attempt established (future/0118).
enum Enforcement {
    /// The row is closed: this attempt observed the init dead and recorded
    /// `WallClockExceeded`, or `destroy()` already owned it.
    Closed,
    /// The stop was not observed: NOTHING was recorded or released. Carries
    /// the attempt for the WARN and the exit arm's hint.
    Unconfirmed(WallClockAttempt),
}

/// What one wall-clock stop did: the shared [`StopEvidence`] plus whether a
/// SIGTERM call ran, which `StopEvidence` (destroy's type) does not carry. A
/// bare `StopEvidence` (the tests' injected stops) issued no SIGTERM.
#[derive(Debug)]
pub(super) struct WallClockAttempt {
    pub(super) sigterm_issued: bool,
    pub(super) evidence: StopEvidence,
}

impl From<StopEvidence> for WallClockAttempt {
    fn from(evidence: StopEvidence) -> Self {
        Self {
            sigterm_issued: false,
            evidence,
        }
    }
}

impl WallClockAttempt {
    /// The attempt ISSUED a signal: a SIGTERM call ran, or a kill call ran
    /// (Ok, or an `Err` — libcontainer's `kill(.., all)` stops at the first
    /// non-ESRCH error AFTER signalling earlier pids, so an `Err` may still
    /// have reached the init). Only an attempt that addressed nothing (no
    /// state, the cgroup unprovable) is not this exit's cause. Deliberately
    /// wider than the destroy hint's test, which stays "the kill returned Ok"
    /// (future/0088, unchanged).
    fn signalled(&self) -> bool {
        self.sigterm_issued || self.evidence.kill.is_some()
    }
}

/// The first retry after an unconfirmed wall-clock stop, and the cap the
/// doubling stops at. Chosen, not measured: what bounds the cost is each
/// attempt's gate hold (`WALL_CLOCK_GRACE` + `DESTROY_KILL_BOUND`), and at the
/// cap an attempt holds the gate for at most 10 s in every 300 s.
const WALL_CLOCK_RETRY_FIRST: Duration = Duration::from_secs(10);
const WALL_CLOCK_RETRY_CAP: Duration = Duration::from_secs(300);

/// How long the SIGTERM may take before the stop escalates to SIGKILL.
const WALL_CLOCK_GRACE: Duration = Duration::from_secs(5);

/// The wait before retry number `failed_attempts + 1`: 10 s, doubling, capped
/// at 300 s; unlimited attempts — the sandbox stays enforced until a stop is
/// observed or `destroy()` claims it.
pub(super) fn wall_clock_retry_backoff(failed_attempts: u32) -> Duration {
    let doublings = failed_attempts.saturating_sub(1).min(31);
    WALL_CLOCK_RETRY_FIRST
        .saturating_mul(1u32 << doublings)
        .min(WALL_CLOCK_RETRY_CAP)
}

/// Subset of [`SupervisorContext`] used by the cleanup handlers
/// after the pidfd has been moved into [`AsyncFd`]. Carrying it
/// separately avoids partial-move issues across the `select!`.
struct CleanupCtx {
    sandbox_id: SandboxId,
    init_pid: i32,
    cgroup_path: PathBuf,
    container_root: PathBuf,
    bundle_path: PathBuf,
    gate: Arc<ExitGate>,
    store: Arc<SandboxStore>,
    audit: Arc<dyn AuditLog>,
    attribution: Arc<Attribution>,
    actor_user: proxenos_types::UserId,
    host: super::native_linux::HostState,
}

/// Pidfd-readable arm: init exited on its own. Distinguish OOM
/// from graceful via the cgroup `memory.events` sample the caller
/// took BEFORE this arm waits on the gate (future/0085).
///
/// `wall_clock_signalled`: an unconfirmed wall-clock attempt of this task
/// DELIVERED a signal (future/0118, #607 R3) — the exit observed now is that
/// enforcement's, so it is recorded as `WallClockExceeded`. Attempts that
/// delivered nothing leave the reason to the destroy hint or `Graceful`.
async fn handle_exited(ctx: &CleanupCtx, evidence: OomEvidence, wall_clock_signalled: bool) {
    let _cleanup_guard = ctx.gate.cleanup_in_progress.lock().await;
    if ctx.gate.destroy_owns_cleanup.load(Ordering::Acquire) {
        // destroy() owns the cleanup + audit.
        return;
    }

    // OOM first; then the reason hint from an unconfirmed `destroy()`
    // (future/0088 — a kill was issued and this exit is what it did);
    // else `Graceful`: we cannot distinguish "exit 0" from "killed by
    // signal" without reaping the grandchild (4.4b Decision 3,
    // Decision 4). 4.4c may recover real exit codes via the
    // entrypoint's control channel.
    let reason = if matches!(evidence, OomEvidence::Observed(n) if n > 0) {
        TerminationReason::MemoryLimitExceeded
    } else if wall_clock_signalled {
        TerminationReason::WallClockExceeded
    } else if ctx.gate.destroy_signalled.load(Ordering::Acquire) {
        TerminationReason::Killed { signal: 9 }
    } else {
        TerminationReason::Graceful
    };
    if evidence == OomEvidence::Unavailable {
        // The cgroup was gone (or unreadable) at the sample: the reason
        // may be wrong, and the record must say so somewhere — this
        // WARN is that somewhere on the container tier (the VM tier
        // carries it in the reason string).
        tracing::warn!(
            sandbox_id = %ctx.sandbox_id,
            cgroup = %ctx.cgroup_path.display(),
            reason = %crate::codec::termination_reason_str(&reason),
            "supervisor: oom evidence unavailable (cgroup already reaped); recording without it"
        );
    }

    remove_container_state_once_dead(ctx);
    finalize_termination(ctx, reason).await;
}

/// future/0086: the ordinary exit deletes the libcontainer state and its
/// cgroup, as the wall-clock arm and `destroy()` always have — but only once
/// the init is OBSERVED dead. The pidfd firing is that observation in the
/// common case; the `AsyncFd::readable` error arm and a recycled PID are
/// not, and `delete(true)` on a live container would stop something this
/// arm never saw die. A failed delete leaks state, never a process.
fn remove_container_state_once_dead(ctx: &CleanupCtx) {
    match pid_alive(ctx.init_pid) {
        Ok(false) => {}
        observation => {
            tracing::warn!(
                sandbox_id = %ctx.sandbox_id,
                init_pid = ctx.init_pid,
                ?observation,
                "supervisor: init not observed dead; keeping its container state \
                 (future/0086 leak shape)"
            );
            return;
        }
    }
    if let Ok(mut container) = Container::load(ctx.container_root.clone())
        && let Err(e) = container.delete(true)
    {
        tracing::warn!(
            sandbox_id = %ctx.sandbox_id,
            error = %e,
            "supervisor: libcontainer delete failed after the init died; state dir may leak"
        );
    }
    let _ = std::fs::remove_dir_all(&ctx.container_root);
}

/// Wall-clock arm: the timer expired. Stop the sandbox and record
/// `WallClockExceeded` ONLY once the init is observed dead (future/0118, the
/// rule future/0088 set for `destroy()`): an unconfirmed stop — the kill
/// failed, the init outlived the bounds, or `/proc` could not be read —
/// records nothing and releases nothing, so the active entry, the observer
/// and the egress policy all survive for the retry, and a `destroy()` in
/// between is the ordinary call.
async fn handle_wall_clock<F, Fut>(ctx: &CleanupCtx, stop: &mut F) -> Enforcement
where
    F: FnMut(i32, PathBuf, SandboxId) -> Fut,
    Fut: std::future::Future<Output: Into<WallClockAttempt>>,
{
    let _cleanup_guard = ctx.gate.cleanup_in_progress.lock().await;
    if ctx.gate.destroy_owns_cleanup.load(Ordering::Acquire) {
        return Enforcement::Closed;
    }

    let attempt: WallClockAttempt = stop(ctx.init_pid, ctx.container_root.clone(), ctx.sandbox_id)
        .await
        .into();
    if attempt.evidence.init_dead != Ok(true) {
        return Enforcement::Unconfirmed(attempt);
    }

    // The stop deleted the libcontainer state when it could load it; the
    // directory goes either way.
    let _ = std::fs::remove_dir_all(&ctx.container_root);
    finalize_termination(ctx, TerminationReason::WallClockExceeded).await;
    Enforcement::Closed
}

/// The production wall-clock stop: when the libcontainer state loads, SIGTERM
/// the whole cgroup and give the entrypoint's handler `WALL_CLOCK_GRACE` (it is
/// the PID-namespace init, which otherwise ignores un-handled signals); when it
/// does not, no SIGTERM and no grace. Then `destroy()`'s own stop —
/// SIGKILL through libcontainer, or the identity-checked `cgroup.kill` when
/// the state is gone, then OBSERVE within `DESTROY_KILL_BOUND`. An init that
/// died in the grace reads dead there at once, and that stop deletes the
/// libcontainer state once death is observed. Kills stay cgroup-scoped.
pub(super) async fn wall_clock_stop(
    init_pid: i32,
    container_root: PathBuf,
    sandbox_id: SandboxId,
) -> WallClockAttempt {
    // The SIGTERM call runs whenever the state loads. Its result is not
    // read: libcontainer's kill can fail after signalling part of the cgroup
    // (it stops at the first non-ESRCH error), so an `Err` may still have
    // reached the handler. A call that ran counts as issued.
    let sigterm_issued = Container::load(container_root.clone())
        .map(|mut container| {
            let _ = container.kill(
                libcontainer::signal::Signal::try_from("SIGTERM")
                    .expect("SIGTERM is a valid signal name"),
                true,
            );
        })
        .is_ok();
    // The grace exists for the SIGTERM handler, so it runs whenever one was
    // issued: an attempt holds the gate, and a state-absent sandbox retried
    // at the cap must not spend 5 s of it waiting for nothing. Its own result
    // decides nothing either way: the observation below does.
    if sigterm_issued {
        let _ = wait_for_death(init_pid, WALL_CLOCK_GRACE).await;
    }
    WallClockAttempt {
        sigterm_issued,
        evidence: super::native_linux::NativeLinuxBackend::stop_container(
            init_pid,
            container_root,
            sandbox_id,
        )
        .await,
    }
}

/// Persist the termination reason, unregister the PID, emit the
/// `sandbox.unexpected_termination` audit entry, and remove the
/// bundle directory.
async fn finalize_termination(ctx: &CleanupCtx, reason: TerminationReason) {
    // R20: release the host-side state FIRST, so a sandbox stops being
    // reachable the moment it is known dead. This is the same
    // `HostState::teardown` `destroy()` runs — the accept tasks (the
    // inference loop owns the sandbox's `InferenceChannelHandle`), the
    // control-socket directory, `pending_nonces`,
    // `pending_credentials`, `live_control_channels`, and the egress
    // policy registration. Idempotent, so racing `destroy()` is safe.
    ctx.host.teardown(ctx.sandbox_id).await;

    let when = OffsetDateTime::now_utc();
    let _ = ctx
        .store
        .mark_sandbox_terminated(ctx.sandbox_id, when, reason.clone())
        .await;
    ctx.attribution.unregister_pid(ctx.init_pid).await;

    let payload = SandboxUnexpectedTerminationPayload {
        sandbox_id: ctx.sandbox_id.to_string(),
        termination_reason: crate::codec::termination_reason_str(&reason).to_string(),
        // -1 documented sentinel: daemon cannot reap a grandchild
        // (4.4b Decision 3). 4.4c may recover via control channel.
        exit_code: -1,
    };
    let event = proxenos_audit::build_event(payload, Some(ctx.actor_user), None, None, None);
    ctx.audit.append_or_log(event).await;

    // Best-effort bundle cleanup. On failure, 4.4d's reconcile
    // pass (deferred) will sweep stragglers.
    let _ = std::fs::remove_dir_all(&ctx.bundle_path);
}

/// Test-only door onto [`handle_exited`] — the REAL gated arm, entered
/// through `gate.cleanup_in_progress` and the `destroy_owns_cleanup`
/// recheck.
///
/// [`finalize_termination_for_test`] deliberately bypasses BOTH lock
/// acquisitions: it pins the post-condition of the inner function, which is
/// what R20 needed. It therefore cannot discriminate the gate itself — a
/// test built on it passes just as well with the gate deleted. This door
/// exists so the exclusion the [`ExitGate`] was added for has a test that
/// fails when the gate is removed.
///
/// `evidence` is what the real arm sampled before parking on the gate;
/// the R20 gate tests pass [`OomEvidence::NoCgroup`] and the arm
/// classifies `Graceful` — the ordinary unobserved-exit reason.
/// `cgroup_path` is left empty (this door reads nothing itself); the init
/// pid is [`NO_SUCH_PID`], so the arm takes its ordinary dead-init branch.
#[cfg(test)]
#[expect(clippy::too_many_arguments, reason = "a test door onto a private ctx")]
pub(super) async fn handle_exited_for_test(
    sandbox_id: SandboxId,
    bundle_path: PathBuf,
    gate: Arc<ExitGate>,
    store: Arc<SandboxStore>,
    audit: Arc<dyn AuditLog>,
    attribution: Arc<Attribution>,
    actor_user: proxenos_types::UserId,
    host: super::native_linux::HostState,
    evidence: OomEvidence,
) {
    handle_exited_with_state_for_test(
        sandbox_id,
        bundle_path,
        gate,
        store,
        audit,
        attribution,
        actor_user,
        host,
        evidence,
        NO_SUCH_PID,
        // Absent by construction (a fresh sandbox id), never "": the arm's
        // `Container::load` and `remove_dir_all` must not resolve against
        // the test's working directory.
        std::env::temp_dir().join(format!("proxenos-no-such-state-{sandbox_id}")),
    )
    .await;
}

/// The init pid [`handle_exited_for_test`] hands the arm: above any
/// `pid_max`, so `/proc/<pid>` is absent and the arm takes the ORDINARY
/// dead-init branch (an exit the pidfd observed), not the keep-state WARN.
#[cfg(test)]
const NO_SUCH_PID: i32 = i32::MAX;

/// [`handle_exited_for_test`] with the init pid and the libcontainer state
/// dir supplied, for the future/0086 pins: the arm removes `container_root`
/// only once `init_pid` is observed dead.
#[cfg(test)]
#[expect(clippy::too_many_arguments, reason = "a test door onto a private ctx")]
pub(super) async fn handle_exited_with_state_for_test(
    sandbox_id: SandboxId,
    bundle_path: PathBuf,
    gate: Arc<ExitGate>,
    store: Arc<SandboxStore>,
    audit: Arc<dyn AuditLog>,
    attribution: Arc<Attribution>,
    actor_user: proxenos_types::UserId,
    host: super::native_linux::HostState,
    evidence: OomEvidence,
    init_pid: i32,
    container_root: PathBuf,
) {
    let ctx = CleanupCtx {
        sandbox_id,
        init_pid,
        cgroup_path: PathBuf::new(),
        container_root,
        bundle_path,
        gate,
        store,
        audit,
        attribution,
        actor_user,
        host,
    };
    handle_exited(&ctx, evidence, false).await;
}

/// Test-only door onto [`finalize_termination`], so the sibling
/// backend's teardown suite can assert the UNOBSERVED-EXIT
/// post-condition through the real function rather than through the
/// shared helper it calls (R20). Without this the wiring — the one
/// line that made an unobserved exit release anything at all — would
/// have no test that discriminates.
///
/// NOT a gate test: it enters below both lock acquisitions. Use
/// [`handle_exited_for_test`] to exercise the [`ExitGate`].
#[cfg(test)]
pub(super) async fn finalize_termination_for_test(
    sandbox_id: SandboxId,
    bundle_path: PathBuf,
    store: Arc<SandboxStore>,
    audit: Arc<dyn AuditLog>,
    attribution: Arc<Attribution>,
    actor_user: proxenos_types::UserId,
    host: super::native_linux::HostState,
) {
    let ctx = CleanupCtx {
        sandbox_id,
        init_pid: 1,
        cgroup_path: PathBuf::new(),
        container_root: PathBuf::new(),
        bundle_path,
        gate: Arc::new(ExitGate::default()),
        store,
        audit,
        attribution,
        actor_user,
        host,
    };
    finalize_termination(&ctx, TerminationReason::Graceful).await;
}

/// The fields needed to observe a process without treating unreadable evidence
/// as death. Linux permits arbitrary bytes in `comm`, including `)` and bytes
/// that are not UTF-8; only the fields after its last `)` are ASCII.
pub(super) struct ProcStat {
    pub(super) state: u8,
    pub(super) starttime: u64,
}

fn parse_proc_stat(stat: &[u8]) -> io::Result<ProcStat> {
    let invalid = || io::Error::new(io::ErrorKind::InvalidData, "malformed /proc stat");
    let end = stat.iter().rposition(|b| *b == b')').ok_or_else(invalid)?;
    let mut fields = stat[end + 1..]
        .split(|b| b.is_ascii_whitespace())
        .filter(|s| !s.is_empty());
    let state = fields.next().filter(|s| s.len() == 1).ok_or_else(invalid)?[0];
    // Having consumed field 3 (state), field 22 (starttime) is index 18.
    let starttime = fields
        .nth(18)
        .and_then(|s| std::str::from_utf8(s).ok())
        .and_then(|s| s.parse().ok())
        .ok_or_else(invalid)?;
    Ok(ProcStat { state, starttime })
}

/// Only ENOENT establishes absence. EMFILE, permission failures and malformed
/// contents leave the observation unavailable, never "already dead".
pub(super) fn read_proc_stat(pid: i32) -> io::Result<Option<ProcStat>> {
    match std::fs::read(format!("/proc/{pid}/stat")) {
        Ok(stat) => parse_proc_stat(&stat).map(Some),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e),
    }
}

/// Zombies are dead even though their reaper has not removed `/proc/<pid>`.
/// Other read failures are unavailable evidence and must not authorize cleanup.
pub(super) fn pid_alive(pid: i32) -> io::Result<bool> {
    Ok(read_proc_stat(pid)?.is_some_and(|stat| !matches!(stat.state, b'Z' | b'X')))
}

/// Poll every 50 ms until death or the bound. Unavailable evidence returns an
/// error; callers must retain a possibly live sandbox rather than claim death.
pub(super) async fn wait_for_death(pid: i32, bound: Duration) -> io::Result<bool> {
    let deadline = std::time::Instant::now() + bound;
    loop {
        if !pid_alive(pid)? {
            return Ok(true);
        }
        if std::time::Instant::now() >= deadline {
            return Ok(false);
        }
        sleep(Duration::from_millis(50)).await;
    }
}

/// What the supervisor knows about OOM at exit (future/0085). The
/// three arms are distinct on purpose: "no evidence" used to collapse
/// "nothing happened" and "the evidence was collected before I could
/// read it" into one `0`, and a real ceiling kill was then recorded as
/// a bare signal-9 backend error.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum OomEvidence {
    /// No cgroup was placed (placement degraded at create) — there was
    /// never anything to sample, and create already WARNed.
    NoCgroup,
    /// A cgroup was placed but its `memory.events` could not be read
    /// at exit — the cgroup was reaped first, or the read failed. The
    /// classification that follows may be wrong and must say so.
    Unavailable,
    /// The `oom_kill` counter, read successfully.
    Observed(u64),
}

/// Fold the exit-time sample into [`OomEvidence`]: `None` when no
/// cgroup was placed, else the read's outcome.
pub(crate) fn exit_evidence(read: Option<io::Result<u64>>) -> OomEvidence {
    match read {
        None => OomEvidence::NoCgroup,
        Some(Err(_)) => OomEvidence::Unavailable,
        Some(Ok(n)) => OomEvidence::Observed(n),
    }
}

/// The legible form of [`OomEvidence::Unavailable`] on the VM tier:
/// appended to the `BackendError` reason so a recorded signal-9 exit is
/// never mistaken for "no OOM happened" (future/0085).
pub(crate) const OOM_EVIDENCE_UNAVAILABLE_SUFFIX: &str =
    "; oom evidence unavailable (cgroup scope already reaped)";

/// Read the cgroup's `memory.events` and parse its `oom_kill` counter.
/// A missing or unreadable file is an `Err` — the caller folds it into
/// [`OomEvidence::Unavailable`], which is NOT the same as a counter of
/// zero (future/0085). A nonzero count at exit means the cgroup OOM
/// killer fired at least once during the sandbox's lifetime — treated
/// as `MemoryLimitExceeded` regardless of which process inside the
/// cgroup was killed (consistent with Docker/k8s semantics).
/// `pub(crate)` since byzantion/8.4: the Firecracker supervisor reads
/// its VMM's evidence through the same parser.
pub(crate) fn read_oom_kill_count(cgroup_path: &std::path::Path) -> io::Result<u64> {
    let contents = std::fs::read_to_string(cgroup_path.join("memory.events"))?;
    Ok(parse_oom_kill(&contents))
}

/// Defensive parser over the file's text: a missing `oom_kill` line or
/// an unparseable count is 0 (the file was readable; the counter is
/// simply not there).
pub(crate) fn parse_oom_kill(contents: &str) -> u64 {
    for line in contents.lines() {
        if let Some(rest) = line.strip_prefix("oom_kill ") {
            return rest.trim().parse::<u64>().unwrap_or(0);
        }
    }
    0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn unavailable_proc_stat_is_not_death() {
        if std::env::var_os("NEXTEST").is_none() {
            eprintln!("skipping descriptor exhaustion: needs nextest process isolation");
            return;
        }
        let pid = std::process::id() as i32;
        assert!(pid_alive(pid).unwrap());
        let (hogs, restore) = crate::test_support::exhaust_descriptors();
        let observation = wait_for_death(pid, Duration::ZERO).await;
        drop(hogs);
        drop(restore);
        assert_eq!(observation.unwrap_err().raw_os_error(), Some(24));
        assert!(pid_alive(pid).unwrap());
    }

    #[test]
    fn proc_stat_accepts_non_utf8_process_names_and_rejects_malformed_fields() {
        use std::io::BufRead as _;
        use std::process::{Command, Stdio};

        // The shell remains alive in `read`; closing stdin below lets it exit
        // even if an assertion fails. No external sleep process is left behind.
        let mut child = Command::new("sh")
            .args([
                "-c",
                "printf '\\377 ) x' > /proc/$$/comm; printf 'ready\\n'; read reply",
            ])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let mut ready = String::new();
        std::io::BufReader::new(child.stdout.take().unwrap())
            .read_line(&mut ready)
            .unwrap();
        let pid = child.id() as i32;
        let bytes = std::fs::read(format!("/proc/{pid}/stat")).unwrap();
        let alive = pid_alive(pid);
        let starttime = super::super::firecracker::read_proc_starttime(pid);
        drop(child.stdin.take());
        child.wait().unwrap();
        assert_eq!(ready, "ready\n");
        assert!(std::str::from_utf8(&bytes).is_err(), "real non-UTF-8 comm");
        assert!(
            alive.unwrap(),
            "a live process with an arbitrary name stays live"
        );
        assert!(
            starttime.is_some(),
            "the same bytes preserve the VMM identity"
        );
        assert!(parse_proc_stat(b"123 (x) R").is_err());
        assert!(parse_proc_stat(b"garbage").is_err());
    }

    /// T8 (future/0085): the three evidence arms stay distinct.
    #[test]
    fn exit_evidence_table() {
        assert_eq!(exit_evidence(None), OomEvidence::NoCgroup);
        assert_eq!(
            exit_evidence(Some(Err(io::Error::from(io::ErrorKind::NotFound)))),
            OomEvidence::Unavailable,
            "an unreadable file is NOT a count of zero"
        );
        assert_eq!(exit_evidence(Some(Ok(0))), OomEvidence::Observed(0));
        assert_eq!(exit_evidence(Some(Ok(3))), OomEvidence::Observed(3));
    }

    /// T13 (future/0088): the liveness wait is zombie-aware and bounded.
    ///
    /// A killed-but-unreaped child is exactly what `destroy()` observes
    /// on the container tier (the init is reparented; nobody in this
    /// process reaps it promptly). Its `/proc/<pid>` entry persists, so
    /// the pre-fix `/proc/<pid>` existence poll never saw the death and
    /// burned its full bound on every successful kill.
    ///
    /// Discrimination: with `wait_for_death` swapped back to the
    /// existence poll, the second assertion is red (a zombie keeps its
    /// `/proc` entry) — the burn-the-bound sub-defect.
    #[tokio::test]
    async fn wait_for_death_is_zombie_aware() {
        let mut child = std::process::Command::new("sleep")
            .arg("30")
            .spawn()
            .expect("spawn sleep");
        let pid = i32::try_from(child.id()).unwrap();

        // Alive: the wait runs its bound out and says so.
        let started = std::time::Instant::now();
        assert!(
            !wait_for_death(pid, Duration::from_millis(200))
                .await
                .unwrap(),
            "a running process must read alive"
        );
        assert!(started.elapsed() >= Duration::from_millis(200));

        // Kill WITHOUT waiting: the child is now a zombie — `/proc/<pid>`
        // still exists (state `Z`).
        child.kill().expect("kill");
        assert!(
            wait_for_death(pid, Duration::from_secs(2)).await.unwrap(),
            "a zombie must read dead — its /proc entry is still there"
        );
        assert!(
            std::path::Path::new(&format!("/proc/{pid}")).exists(),
            "positive control: the zombie's /proc entry persists until reaped"
        );
        let _ = child.wait();
    }
}
