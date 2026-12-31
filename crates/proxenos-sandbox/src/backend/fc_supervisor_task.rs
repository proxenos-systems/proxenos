// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! Per-Firecracker-VM supervisor task (byzantion/8.1) — the Linux
//! micro-VM analog of `super::vm_supervisor_task` (macOS AVF; not an
//! intra-doc link — that module is `cfg(target_os = "macos")`).
//!
//! Two structural differences from the AVF twin, both deliberate:
//!
//! 1. **A real exit signal, no poll.** The VMM is an external child
//!    process this task owns, so `child.wait()` races the wall-clock
//!    sleep directly — no 100 ms state poll. `wait()` also REAPS the
//!    child, which is why the task (not `destroy()`) owns the
//!    [`tokio::process::Child`]: `destroy()` signals via its pidfd and
//!    this task's `wait()` collects the corpse, so no zombie outlives
//!    the sequence. The Child is spawned `kill_on_drop(false)`, so an
//!    aborted or dropped task never takes the VM down implicitly. A VMM
//!    that outlives proxd is the next start's to end (reconcile).
//! 2. **The walk-back ends the accept tasks.** The per-VM mux
//!    listeners are host-side `UnixListener`s that outlive the VMM
//!    and never end on a transient accept fault (future/0089). The
//!    supervisor takes the `ActiveVm` entry, whose `AcceptTasks` own
//!    the loops, and waits for their end before it clears the
//!    sandbox's control channel.
//!
//! VM-level OOM classification (byzantion/8.4, PRD ledger 14;
//! future/0085): on exit, the task reads `memory.events` from the
//! placed cgroup's EVIDENCE path — the per-VM slice the scope sits
//! in, whose hierarchical counters outlive the scope's garbage
//! collection (the scope itself is gone ~10 ms after the VMM exits,
//! and the kernel's per-file notify throttle drops the `oom_kill`
//! wake, so neither a sample on the scope nor a watcher can win that
//! race — `super::fc_cgroup`'s module doc). A nonzero `oom_kill`
//! classifies the exit `MemoryLimitExceeded`, even over exit-0. No
//! cgroup ⇒ the 8.1 arms stand (`Graceful`/`BackendError`); a placed
//! cgroup whose evidence is still unreadable is recorded LEGIBLY — the
//! `BackendError` reason carries
//! `super::oom_evidence::OOM_EVIDENCE_UNAVAILABLE_SUFFIX`, never a
//! bare signal-9 exit. A destroy hint retains `Killed` but WARNs with the
//! sandbox identity when that sample is unavailable. A failed spontaneous
//! child wait records `BackendError` and exit code -1; it supplies no exit
//! status. The task stops the slice on every exit path, after the sample
//! and after the close, which does not wait for systemd; reconcile stops
//! the slice of every surviving sandbox at startup.
//!
//! future/0088: a `destroy()` that signalled the group but could not
//! observe the VMM dead within its bound returns `Err` without claiming;
//! this task is then the observer, and `gate.destroy_signalled` makes a
//! SIGKILL exit classify `Killed { signal: 9 }` rather than a
//! `BackendError`, audited as the destroy whose kill was delivered first
//! (`super::supervisor_terminal_event`). OOM evidence still wins.

use crate::attribution::Attribution;
use crate::backend::control_channel::LiveControlChannel;
use crate::backend::control_host::{PendingClientFiles, PendingCredentials};
use crate::backend::fc_cgroup::VmmCgroup;
use crate::backend::gate::{DESTROY_KILL_BOUND, ExitGate, wall_clock_retry_backoff};
use crate::backend::oom_evidence::{
    OOM_EVIDENCE_UNAVAILABLE_SUFFIX, OomEvidence, exit_evidence, read_oom_kill_count,
};
use crate::egress::EgressProxy;
use crate::sandbox::TerminationReason;
use crate::store::SandboxStore;
use proxenos_audit::AuditLog;
use proxenos_types::{SandboxId, UserId};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::Duration;
use tokio::sync::RwLock;

/// Inputs the supervisor task needs — the shape of
/// `super::vm_supervisor_task::Context` (plain text; macOS-only) with
/// the AVF `vm` handle swapped for the owned `child` + `pgid`.
pub(super) struct Context {
    pub sandbox_id: SandboxId,
    /// The spawned VMM. Owned here so `wait()` both observes AND
    /// reaps the exit (see the module doc).
    pub child: tokio::process::Child,
    /// The VMM's process group (== its PID; `create()` spawns it via
    /// `process_group(0)`). The wall-clock arm kills the whole group.
    pub pgid: i32,
    pub wall_time: Duration,
    pub gate: Arc<ExitGate>,
    pub store: Arc<SandboxStore>,
    pub audit: Arc<dyn AuditLog>,
    pub attribution: Arc<Attribution>,
    pub actor_user: UserId,
    pub cid: u32,
    pub live_control_channels: Arc<RwLock<HashMap<SandboxId, LiveControlChannel>>>,
    pub pending_nonces: Arc<RwLock<HashMap<SandboxId, [u8; 32]>>>,
    /// Pending credential resolutions deferred to post-handshake
    /// delivery. Cleared here so an unobserved exit leaves none behind
    /// (R20) — before this, only `destroy()` cleared them, on every
    /// backend.
    pub pending_credentials: Arc<RwLock<HashMap<SandboxId, PendingCredentials>>>,
    /// The VM tier's queued SSH client files (gortyn/3.3), cleared with the
    /// credentials so an unobserved exit before the handshake leaves none.
    pub pending_client_files: Arc<RwLock<HashMap<SandboxId, PendingClientFiles>>>,
    /// The agent door's refusal-notice slot (gortyn/6.2), cleared with the
    /// client files for the same reason.
    pub pending_notices: Arc<RwLock<HashMap<SandboxId, crate::agent::NoticeSlot>>>,
    /// The egress refusal-notice slot (`future/0214`), cleared with the
    /// agent's for the same reason.
    pub pending_egress_notices: Arc<RwLock<HashMap<SandboxId, crate::egress::EgressNoticeSlot>>>,
    /// Egress proxy, when wired. The sandbox's policy registration is
    /// removed here so an unobserved exit does not leak it — the three
    /// `unregister_sandbox_policy` call sites used to be in `destroy()`
    /// ONLY, which every backend acknowledged in a comment (R20).
    pub egress: Option<Arc<EgressProxy>>,
    pub active_vms: Arc<RwLock<HashMap<SandboxId, super::firecracker::ActiveVm>>>,
    /// The per-sandbox socket dir (`<state_dir>/fc/<id>`), removed
    /// best-effort on supervisor-owned termination, once the VMM was seen
    /// to end.
    pub sandbox_dir: PathBuf,
    /// The placed per-VMM cgroup (byzantion/8.4) — the OOM
    /// observation point, removed by [`run`] on EVERY exit path. `None`
    /// when placement degraded at create (no OOM classification).
    pub vmm_cgroup: Option<VmmCgroup>,
    /// `Some` (the control host's flush-id allocator) iff the VM has the
    /// recipe's harness image attached: the wall-clock arm flushes it before
    /// its kill (R1).
    pub harness_image_flush_ids: Option<Arc<std::sync::atomic::AtomicU64>>,
}

impl std::fmt::Debug for Context {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Context")
            .field("sandbox_id", &self.sandbox_id)
            .field("pgid", &self.pgid)
            .field("cid", &self.cid)
            .field("wall_time", &self.wall_time)
            .finish_non_exhaustive()
    }
}

/// Spawn the supervisor task and return its join handle. Held by the
/// backend's `ActiveVm`; `destroy()` deliberately does NOT abort it —
/// the task must survive to reap the killed VMM (module doc).
pub(super) fn spawn(ctx: Context) -> tokio::task::JoinHandle<()> {
    tokio::spawn(run(
        ctx,
        wall_clock_retry_backoff,
        VmmCgroup::remove_best_effort,
    ))
}

/// [`spawn`] over an injected schedule for the terminal row's new tries, so
/// the hermetic tests see them in milliseconds, and over an injected removal
/// of the cgroup, so that they ask no systemd.
#[cfg(test)]
pub(super) fn spawn_with(
    ctx: Context,
    backoff: fn(u32) -> Duration,
    remove: fn(VmmCgroup),
) -> tokio::task::JoinHandle<()> {
    tokio::spawn(run(ctx, backoff, remove))
}

enum Outcome {
    /// Wall-clock budget exceeded; the supervisor killed the group.
    WallClock,
    /// The VMM exited on its own with this status.
    Exited(std::process::ExitStatus),
    /// Waiting failed; there is no observed exit status to classify.
    WaitFailed(String),
}

impl Outcome {
    fn from_wait(result: std::io::Result<std::process::ExitStatus>) -> Self {
        match result {
            Ok(status) => Self::Exited(status),
            Err(error) => Self::WaitFailed(error.to_string()),
        }
    }
}

/// Pure classification of a VMM exit (byzantion/8.4, ledger 14): OOM
/// evidence from the cgroup's `memory.events` wins — even over exit-0
/// (a fired ceiling kill IS the reason, whichever
/// process in the scope died first) — else the 8.1 arms stand:
/// spontaneous exit without OOM evidence stays `Graceful` /
/// `BackendError`. Evidence that was placed but could not be read
/// (future/0085) makes the `BackendError` reason say so; no cgroup at
/// all gets no suffix (create already WARNed the degrade). A SIGKILL
/// exit after an unconfirmed `destroy()` (`destroy_signalled`) is the
/// kill destroy issued: `Killed { signal: 9 }` (future/0088).
pub(super) fn classify_exit(
    status: std::process::ExitStatus,
    evidence: OomEvidence,
    destroy_signalled: bool,
) -> (TerminationReason, i32) {
    use std::os::unix::process::ExitStatusExt;

    let code = status.code().unwrap_or(-1);
    if matches!(evidence, OomEvidence::Observed(n) if n > 0) {
        return (TerminationReason::MemoryLimitExceeded, code);
    }
    if status.success() {
        return (TerminationReason::Graceful, 0);
    }
    if destroy_signalled && status.signal() == Some(9) {
        return (TerminationReason::Killed { signal: 9 }, code);
    }
    let mut reason = format!("firecracker exited: {status}");
    if evidence == OomEvidence::Unavailable {
        reason.push_str(OOM_EVIDENCE_UNAVAILABLE_SUFFIX);
    }
    (TerminationReason::BackendError(reason), code)
}

/// The terminal owner classifies once under the gate. A destroy hint keeps its
/// Killed reason when OOM evidence is unavailable, but must disclose that gap.
fn classify_outcome(
    sandbox_id: SandboxId,
    outcome: Outcome,
    evidence: OomEvidence,
    destroy_signalled: bool,
) -> (TerminationReason, i32) {
    let unavailable = evidence == OomEvidence::Unavailable;
    let result = match outcome {
        Outcome::WallClock => (TerminationReason::WallClockExceeded, -1),
        Outcome::Exited(status) => classify_exit(status, evidence, destroy_signalled),
        Outcome::WaitFailed(error) => (
            TerminationReason::BackendError(format!("firecracker wait failed: {error}")),
            -1,
        ),
    };
    if unavailable && matches!(result.0, TerminationReason::Killed { signal: 9 }) {
        tracing::warn!(
            sandbox_id = %sandbox_id,
            "firecracker supervisor: oom evidence unavailable; recording kill from destroy hint"
        );
    }
    result
}

/// `backoff` is the schedule of the terminal row's new tries. They run after
/// [`run_to_close`] has returned, and with it given the exit gate back.
/// `remove` stops the units of the VMM's cgroup.
async fn run(mut ctx: Context, backoff: fn(u32) -> Duration, remove: fn(VmmCgroup)) {
    let unwritten = run_to_close(&mut ctx).await;
    // byzantion/8.4: this task runs on EVERY exit path (spontaneous,
    // wall-clock, destroy-killed), and `run_to_close` comes back here on each,
    // so it owns the scope removal AND the slice stop (future/0085):
    // best-effort, after the read (the scope self-GCs, the slice does not).
    // `destroy()` never touches the cgroup, so this needs no gate. It comes
    // after the close, since a systemd that does not answer can hold it for
    // tens of seconds, and the sandbox's connections end only once the close
    // has taken the policy out; and before the row's new tries, which can take
    // about five minutes.
    if let Some(cgroup) = ctx.vmm_cgroup.take() {
        let _ = tokio::task::spawn_blocking(move || remove(cgroup)).await;
    }
    if let Some(row) = unwritten {
        row.retry(&ctx.store, &*ctx.audit, backoff).await;
    }
}

/// The task up to its close: `Some` is a terminal row that could not be
/// written yet.
async fn run_to_close(ctx: &mut Context) -> Option<super::UnwrittenRow> {
    let outcome = tokio::select! {
        status = ctx.child.wait() => {
            if let Err(error) = &status {
                tracing::warn!(
                    sandbox_id = %ctx.sandbox_id,
                    %error,
                    "firecracker supervisor: child.wait() failed"
                );
            }
            Outcome::from_wait(status)
        },
        _ = tokio::time::sleep(ctx.wall_time) => Outcome::WallClock,
    };
    let mut seen_to_end = matches!(outcome, Outcome::Exited(_));

    // byzantion/8.4 (ledger 14) + future/0085: sample the EVIDENCE
    // path's `memory.events` before any other await — the slice
    // outlives the scope's GC, so this is no longer a race, but the
    // sample still precedes the gate, and the removal in `run`. In the
    // WallClock arm the child is still alive here and the value goes
    // unused (the wall-clock claimed the kill).
    let evidence = exit_evidence(
        ctx.vmm_cgroup
            .as_ref()
            .map(|cg| read_oom_kill_count(&cg.evidence_path)),
    );

    if matches!(outcome, Outcome::WallClock) {
        // R1: flush the harness image first — before the gate, so the bound
        // never holds a concurrent destroy. A destroy that already claimed
        // cleanup flushed on its own path.
        if let Some(flush_ids) = &ctx.harness_image_flush_ids
            && !ctx.gate.destroy_owns_cleanup.load(Ordering::Acquire)
        {
            super::control_host::flush_harness_image_on(
                &ctx.live_control_channels,
                flush_ids,
                "firecracker",
                ctx.sandbox_id,
            )
            .await;
        }
        // The kill decision is the only part of the wall-clock arm that
        // belongs under this first gate acquisition, and it is one syscall
        // wide. A destroy that ALREADY claimed terminal ownership suppresses
        // this signal. If the supervisor signals first, then releases the gate
        // to reap, a destroy signals the VMM again only if its peek finds it
        // still running (its pidfd keeps naming that one process, so that is
        // safe); one that already exited is this task's to record.
        let stopping = {
            let _kill_guard = ctx.gate.cleanup_in_progress.lock().await;
            let stopping = !ctx.gate.destroy_owns_cleanup.load(Ordering::Acquire);
            if stopping {
                // Unlike `destroy`, this site needs no PID-reuse guard (R16):
                // `ctx.child` is owned here and has not been `wait()`ed, so the
                // kernel cannot have reaped the PID, and it therefore cannot
                // have been recycled. `destroy` has no such ownership — the
                // supervisor may already have reaped the corpse — which is why
                // it signals through the VMM's pidfd instead.
                if let Err(error) = super::firecracker::killpg_sigkill(ctx.pgid) {
                    tracing::warn!(
                        sandbox_id = %ctx.sandbox_id,
                        pgid = ctx.pgid,
                        %error,
                        "firecracker supervisor: the VM is past its time limit and could not be \
                         killed"
                    );
                }
            }
            stopping
        };
        // Reap the corpse so the kill leaves no zombie — deliberately
        // OUTSIDE the gate. `wait()` on a VMM wedged in uninterruptible
        // sleep (the most plausible cause being a hung 9p backend, which
        // runs in THIS daemon) has no bound, and the gate is what every
        // concurrent `destroy()` blocks on. The spontaneous-exit arm
        // already reaps ungated in the `select!` above, which is exactly
        // the case destroy's pidfd exists to make safe; this
        // makes the wall-clock arm match it rather than trading a bounded
        // race for an unbounded stall.
        seen_to_end = wait_past_the_time_limit(ctx, stopping).await;
    }

    // Claim terminal row/audit ownership: the gate covers the claim, the
    // active-map take, the row update and the audit append. The potentially
    // unbounded child reap deliberately happened outside, and the cgroup's
    // removal comes after it (`run`).
    let _cleanup_guard = ctx.gate.cleanup_in_progress.lock().await;
    let destroy_owns_cleanup = ctx.gate.destroy_owns_cleanup.load(Ordering::Acquire);
    let destroy_signalled = ctx.gate.destroy_signalled.load(Ordering::Acquire);

    // If destroy() already claimed cleanup, exit silently — the child
    // is reaped (wait() above returned), which was this task's last
    // responsibility.
    if destroy_owns_cleanup {
        tracing::debug!(
            sandbox_id = %ctx.sandbox_id,
            "firecracker supervisor exiting silently: destroy() owns cleanup"
        );
        return None;
    }

    let (reason, exit_code) =
        classify_outcome(ctx.sandbox_id, outcome, evidence, destroy_signalled);

    // Walk-back of all per-sandbox state, matching destroy()'s order.
    // The policy goes first, as in destroy(): a connection that a loop accepted
    // lives on in a task of its own, and the wait for the loops can take its
    // bound.
    if let Some(egress) = &ctx.egress {
        egress.unregister_sandbox_policy(ctx.sandbox_id).await;
    }
    // The accept loops (`AcceptTasks`) end first: the host-side mux listeners
    // outlive the VMM and never error out on their own (module doc,
    // difference 2), and the control loop runs the handshake, which puts the
    // channel in `live_control_channels`, so that map is cleared after it.
    // Bound first, so the wait is not under the map's lock. The entry's own
    // `supervisor` handle is this task; dropping it here merely detaches a
    // finishing task.
    let removed = ctx.active_vms.write().await.remove(&ctx.sandbox_id);
    if let Some(mut active) = removed {
        active.accept.end(ctx.sandbox_id).await;
    }
    ctx.attribution.unregister_vsock(ctx.cid).await;
    ctx.pending_nonces.write().await.remove(&ctx.sandbox_id);
    ctx.live_control_channels
        .write()
        .await
        .remove(&ctx.sandbox_id);
    // The record of the VMM in the folder is all that a later start could find
    // it by, once the row is closed: without a sight of its end, it stays.
    if seen_to_end {
        let _ = std::fs::remove_dir_all(&ctx.sandbox_dir);
    }
    ctx.pending_credentials
        .write()
        .await
        .remove(&ctx.sandbox_id);
    ctx.pending_client_files
        .write()
        .await
        .remove(&ctx.sandbox_id);
    ctx.pending_notices.write().await.remove(&ctx.sandbox_id);
    ctx.pending_egress_notices
        .write()
        .await
        .remove(&ctx.sandbox_id);

    let unwritten = super::UnwrittenRow::write(&ctx.store, ctx.sandbox_id, &reason).await;

    let event = super::supervisor_terminal_event(
        &ctx.gate,
        ctx.sandbox_id,
        &reason,
        exit_code,
        ctx.actor_user,
        Some(ctx.sandbox_id),
    );
    super::UnwrittenRow::append(unwritten, &*ctx.audit, event).await
}

/// Wait, without a bound, for the VMM's end after its time limit, and say
/// whether it was seen. If the stop was this task's (`stopping`; else a
/// destroy's) and the VMM is still there after [`DESTROY_KILL_BOUND`], the log
/// says so once, and once more when it has ended.
async fn wait_past_the_time_limit(ctx: &mut Context, stopping: bool) -> bool {
    let since = tokio::time::Instant::now();
    if stopping {
        if let Ok(status) = tokio::time::timeout(DESTROY_KILL_BOUND, ctx.child.wait()).await {
            return status.is_ok();
        }
        tracing::warn!(
            sandbox_id = %ctx.sandbox_id,
            pgid = ctx.pgid,
            waited_secs = since.elapsed().as_secs(),
            "firecracker supervisor: the VM is past its time limit and has not ended; until it \
             does, the sandbox stays active and keeps its memory — still waiting"
        );
    }
    let ended = ctx.child.wait().await.is_ok();
    if stopping && ended {
        tracing::info!(
            sandbox_id = %ctx.sandbox_id,
            waited_secs = since.elapsed().as_secs(),
            "firecracker supervisor: the VM past its time limit has ended after all"
        );
    }
    ended
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::backend::oom_evidence::parse_oom_kill;
    use std::os::unix::process::ExitStatusExt;
    use std::process::ExitStatus;

    #[test]
    fn failed_child_wait_is_backend_error() {
        let id = SandboxId(uuid::Uuid::new_v4());
        for evidence in [
            OomEvidence::NoCgroup,
            OomEvidence::Observed(0),
            OomEvidence::Observed(1),
            OomEvidence::Unavailable,
        ] {
            for hint in [false, true] {
                let error =
                    std::io::Error::from_raw_os_error(rustix::io::Errno::CHILD.raw_os_error());
                let expected =
                    TerminationReason::BackendError(format!("firecracker wait failed: {error}"));
                // The actual wait-result conversion is part of this proof:
                // manufacturing a success there must fail the classification.
                let outcome = Outcome::from_wait(Err(error));
                assert_eq!(
                    classify_outcome(id, outcome, evidence.clone(), hint),
                    (expected, -1)
                );
            }
        }
        let observed = Outcome::from_wait(Ok(std::process::ExitStatus::from_raw(0)));
        assert_eq!(
            classify_outcome(id, observed, OomEvidence::NoCgroup, false),
            (TerminationReason::Graceful, 0)
        );
    }

    fn sigkill() -> ExitStatus {
        // Raw wait status: low byte = terminating signal.
        ExitStatus::from_raw(9)
    }

    fn exit_code(code: i32) -> ExitStatus {
        ExitStatus::from_raw(code << 8)
    }

    #[test]
    fn destroy_hint_with_unavailable_oom_evidence_warns_and_stays_killed() {
        let events = Arc::new(crate::test_support::SandboxEvents::for_tests_module(
            module_path!(),
        ));
        let id = SandboxId(uuid::Uuid::new_v4());
        tracing::subscriber::with_default(events.clone(), || {
            assert_eq!(
                classify_outcome(
                    id,
                    Outcome::Exited(sigkill()),
                    OomEvidence::Unavailable,
                    true
                ),
                (TerminationReason::Killed { signal: 9 }, -1)
            );
            assert_eq!(
                events.snapshot(),
                vec![(tracing::Level::WARN, id.to_string())]
            );

            // Positive OOM evidence still wins; readable/no-placement evidence
            // needs no gap warning. A bare unavailable exit retains its suffix.
            for evidence in [OomEvidence::Observed(0), OomEvidence::NoCgroup] {
                assert_eq!(
                    classify_outcome(id, Outcome::Exited(sigkill()), evidence, true),
                    (TerminationReason::Killed { signal: 9 }, -1)
                );
            }
            assert_eq!(
                classify_outcome(
                    id,
                    Outcome::Exited(sigkill()),
                    OomEvidence::Observed(1),
                    true
                ),
                (TerminationReason::MemoryLimitExceeded, -1)
            );
            assert!(matches!(
                classify_outcome(id, Outcome::Exited(sigkill()), OomEvidence::Unavailable, false).0,
                TerminationReason::BackendError(ref message) if message.ends_with(OOM_EVIDENCE_UNAVAILABLE_SUFFIX)
            ));
            assert_eq!(
                events.snapshot().len(),
                1,
                "only the missing-evidence kill needs this WARN"
            );
        });
    }

    /// T10 (future/0085): the classifier over the three evidence arms.
    #[test]
    fn classify_exit_matrix() {
        // A SIGKILLed VMM with OOM evidence is the ceiling kill.
        assert_eq!(
            classify_exit(sigkill(), OomEvidence::Observed(1), false),
            (TerminationReason::MemoryLimitExceeded, -1)
        );
        // OOM evidence wins even over a clean exit.
        assert!(matches!(
            classify_exit(exit_code(0), OomEvidence::Observed(2), false),
            (TerminationReason::MemoryLimitExceeded, _)
        ));
        // No evidence: the 8.1 arms stand.
        assert_eq!(
            classify_exit(exit_code(0), OomEvidence::Observed(0), false),
            (TerminationReason::Graceful, 0)
        );
        assert_eq!(
            classify_exit(exit_code(0), OomEvidence::NoCgroup, false),
            (TerminationReason::Graceful, 0)
        );
        assert!(matches!(
            classify_exit(exit_code(1), OomEvidence::Observed(0), false),
            (TerminationReason::BackendError(_), 1)
        ));
        // The bare signal-9 reason: a placed cgroup that said 0, or no
        // cgroup at all — neither carries the suffix.
        for evidence in [OomEvidence::Observed(0), OomEvidence::NoCgroup] {
            let (reason, code) = classify_exit(sigkill(), evidence, false);
            assert_eq!(code, -1);
            let TerminationReason::BackendError(msg) = reason else {
                panic!("expected BackendError, got {reason:?}");
            };
            assert!(
                !msg.contains("oom evidence"),
                "no suffix without an unavailable read: {msg}"
            );
        }
        // Unavailable evidence must be legible in the recorded reason.
        let (reason, code) = classify_exit(sigkill(), OomEvidence::Unavailable, false);
        assert_eq!(code, -1);
        let TerminationReason::BackendError(msg) = reason else {
            panic!("expected BackendError, got {reason:?}");
        };
        assert!(
            msg.ends_with(OOM_EVIDENCE_UNAVAILABLE_SUFFIX),
            "unavailable evidence must be legible in the recorded reason: {msg}"
        );
        assert!(msg.starts_with("firecracker exited: "));
        // ...and round-trips through the TEXT column unchanged.
        let text =
            crate::codec::termination_reason_str(&TerminationReason::BackendError(msg.clone()));
        assert_eq!(
            crate::codec::termination_reason_from_str(&text),
            Some(TerminationReason::BackendError(msg))
        );
        // A clean exit with unavailable evidence is still graceful: the
        // suffix is for the arm whose reason could be wrong.
        assert_eq!(
            classify_exit(exit_code(0), OomEvidence::Unavailable, false),
            (TerminationReason::Graceful, 0)
        );
        // future/0088: a SIGKILL exit after an unconfirmed destroy is the
        // kill destroy issued — `Killed { 9 }`, not a backend error
        // (splice: drop the arm ⇒ `BackendError`)...
        assert_eq!(
            classify_exit(sigkill(), OomEvidence::Observed(0), true),
            (TerminationReason::Killed { signal: 9 }, -1)
        );
        // ...but the hint names SIGKILL only: any other exit after an
        // unconfirmed destroy is still whatever it was, and OOM wins.
        assert!(matches!(
            classify_exit(exit_code(1), OomEvidence::Observed(0), true),
            (TerminationReason::BackendError(_), 1)
        ));
        assert_eq!(
            classify_exit(sigkill(), OomEvidence::Observed(1), true),
            (TerminationReason::MemoryLimitExceeded, -1)
        );
    }

    /// The PRD-named hermetic arm: OOM classification from a
    /// synthesized `memory.events` — the real reader over a real file,
    /// folded and composed into the real classifier.
    #[test]
    fn oom_classification_from_synthesized_memory_events() {
        let tmp = tempfile::TempDir::new().unwrap();
        std::fs::write(
            tmp.path().join("memory.events"),
            "low 0\nhigh 4\nmax 12\noom 3\noom_kill 2\n",
        )
        .unwrap();
        let evidence = exit_evidence(Some(read_oom_kill_count(tmp.path())));
        assert_eq!(evidence, OomEvidence::Observed(2));
        assert_eq!(
            classify_exit(sigkill(), evidence, false),
            (TerminationReason::MemoryLimitExceeded, -1)
        );
    }

    #[test]
    fn memory_events_parser_is_defensive() {
        let tmp = tempfile::TempDir::new().unwrap();
        // Missing file ⇒ an Err, NOT 0 (future/0085): the fold makes it
        // `Unavailable`, which classifies legibly.
        let missing = read_oom_kill_count(tmp.path());
        assert!(missing.is_err(), "a missing file must not read as 0");
        assert_eq!(exit_evidence(Some(missing)), OomEvidence::Unavailable);
        // Malformed count ⇒ 0.
        assert_eq!(parse_oom_kill("oom_kill x\n"), 0);
        // A file without the oom_kill line ⇒ 0.
        assert_eq!(parse_oom_kill("low 0\noom 3\n"), 0);
        // Whitespace around the count is tolerated.
        assert_eq!(parse_oom_kill("low 0\noom_kill 7 \n"), 7);
        // And a readable 0 never classifies as OOM.
        std::fs::write(tmp.path().join("memory.events"), "low 0\noom 3\n").unwrap();
        assert_eq!(
            classify_exit(
                exit_code(0),
                exit_evidence(Some(read_oom_kill_count(tmp.path()))),
                false
            ),
            (TerminationReason::Graceful, 0)
        );
    }
}
