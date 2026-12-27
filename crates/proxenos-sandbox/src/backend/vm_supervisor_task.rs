// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! Per-AVF-VM supervisor task — macOS analog of
//! `super::supervisor_task` (the latter is
//! `cfg(target_os = "linux")` and not reachable as an intra-doc
//! link on darwin builds). Polls [`proxenos_avf::Vm::state`]
//! every 100ms, races against a wall-clock sleep, and decides
//! [`crate::sandbox::TerminationReason`] when the VM enters a
//! terminal state.
//!
//! ## Why polling, not KVO
//!
//! AVF exposes `VZVirtualMachine.state` as a KVO-observable
//! property. Bridging Objective-C KVO callbacks into tokio's
//! runtime is fiddly (you have to retain a delegate that holds a
//! tokio Sender, register/unregister observers via dispatch
//! queues, and handle the ABA of state transitions). Polling
//! every 100ms costs ~10 queue round trips/second per active VM —
//! fine for v1 with low double-digit sandbox counts. Upgrade to
//! KVO is future-hardening.
//!
//! ## Where the reads and the stop run
//!
//! `Vm::state` is a `dispatch_sync` round trip on the VM's serial
//! queue (the framework's rule: every operation on that queue), so
//! it blocks its caller until the queue answers. A tokio worker
//! must not be that caller — a hung queue would park the worker
//! and the stop's timeouts could not fire (ruling rr-avf-port-s1-1)
//! — so each read runs on `spawn_blocking`, through `SerialReads`,
//! which keeps at most ONE read in flight per sandbox: a read the
//! `select!` below abandons when the wall clock fires is the next
//! read's answer, never a second parked thread. The stop's dispatch
//! (`request_stop`, the same kind of round trip) runs on a blocking
//! thread too, under its own timeout, in
//! `NativeMacOsVmBackend::stop_vm_classified`. What stays on the
//! caller: a hung queue parks one blocking thread for that VM, with
//! no detection (`owed/release-readiness/t13/40`).
//!
//! ## The termination reason: one function
//!
//! `gate.destroy_owns_cleanup == true` → no audit, exit silently (destroy()
//! owns the row). Otherwise the row closes only on an OBSERVED stop or a
//! terminal state, and `exit_reason` alone decides what it records (the
//! operator's rulings, 2026-11-01: the structure, relayed by proxenos-cf, and
//! rr-avf-port-s3-1 for its rows). The arms that close call it and keep no
//! precedence of their own:
//!
//! 1. `BackendError { msg: "avf error state" }` if a read saw `Error`;
//! 2. else `BackendError { msg: "vm entered paused state unexpectedly" }` if
//!    any read of this loop saw `Paused` (we never call `pause`): the poll's,
//!    an enforcing poll's or the re-read under the gate's, and it stays counted;
//! 3. else `WallClockExceeded` if a supervisor attempt SENT the stop: a
//!    dispatched stop whose handler did not answer in time, a dispatch that
//!    timed out and then returned `Ok` (`late_sent`, set by the attempt's own
//!    task when the queue un-sticks), or the handler answering this attempt;
//! 4. else `Killed { signal: 9 }` if an unconfirmed `destroy()` SENT its stop
//!    (`gate.destroy_signalled`, the native-Linux hint: set by destroy on a
//!    sent failure, or by its late-returning dispatch);
//! 5. else `Graceful`.
//!
//! Which arm closes is not an input, except that the handler's answer
//! (`Exit::StopAnswered`) means this attempt's stop was sent. A `Stopped` seen
//! by the poll, by the re-read under the gate or by the stop's `canStop` guard
//! (`StopOutcome::ObservedStopped`, read in the same queue block) is one
//! input. A Paused VM stopped by a destroy's late stop records the Paused
//! reason, not `Killed { 9 }` (ruled rr-avf-port-s2-14 (2)), and its event stays
//! `sandbox.unexpected_termination`, which carries that reason: the destroy's
//! own record is not audited there. `exit_reason_table` pins every
//! combination. That a Paused VM can be stopped at all (`canStop` true) is
//! assumed, not measured: nothing live pauses a VM.
//!
//! Two reads inside the stop itself do not reach `paused_seen` (ruled
//! rr-avf-port-s3-2 (2)): a refusal's `Paused` state, which
//! `classify_stop_error` drops, and `proxenos_avf`'s read of a failed answer.
//! A VM only they saw as `Paused` is noted by the next enforcing poll, so the
//! window is a `Stopped` inside the poll's 100 ms pace.
//!
//! The VM entering `Paused` starts a stop, as the wall clock does. An
//! unconfirmed stop records and releases nothing and is retried on the shared
//! backoff (future/0118, the native-Linux arm's rule); `Paused` is not
//! terminal while a stop is enforced, so the poll keeps its pace.
//!
//! No memory-limit / OOM branch: AVF doesn't expose the guest's
//! cgroup state to the host. If the guest exhausts its memory,
//! the framework either drops the VM into `Error` (we observe
//! that) or the guest kernel's OOM-killer fires (the entrypoint
//! later signals through its own protocol; 4.5d will flesh out).

use crate::attribution::Attribution;
use crate::backend::control_channel::LiveControlChannel;
use crate::backend::control_host::{PendingClientFiles, PendingCredentials};
use crate::backend::gate::{ExitGate, wall_clock_retry_backoff};
use crate::egress::EgressProxy;
use crate::sandbox::TerminationReason;
use crate::store::SandboxStore;
use proxenos_audit::AuditLog;
use proxenos_avf::{Vm, VmState};
use proxenos_types::{SandboxId, UserId};
use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;
use tokio::sync::RwLock;

/// Inputs the supervisor task needs to do its cleanup. Bundled
/// to dodge clippy's `too_many_arguments` and to keep the call
/// site at `NativeMacOsVmBackend::create()` readable.
///
/// `pub(super)` rather than `pub`: only the sibling
/// [`super::native_macos_vm`] module constructs it. Mirrors the
/// shape of `super::supervisor_task::SupervisorContext` (plain
/// text — the latter is `cfg(target_os = "linux")` and not an
/// intra-doc link target on darwin builds).
pub(super) struct Context {
    /// Sandbox ID the task is responsible for.
    pub sandbox_id: SandboxId,
    /// Maximum wall-clock lifetime of the sandbox. After this
    /// elapses, the supervisor stops the VM and, once the stop is
    /// observed, marks termination reason `WallClockExceeded`.
    pub wall_time: Duration,
    /// Gate shared with `destroy()` per
    /// [`crate::backend::gate::ExitGate`].
    pub gate: Arc<ExitGate>,
    /// Persistence layer; the task calls
    /// `mark_sandbox_terminated` on terminal-state observation.
    pub store: Arc<SandboxStore>,
    /// Hash-chained audit log; the task appends the terminal event
    /// (`super::supervisor_terminal_event`) for any termination it
    /// owns (i.e., destroy() hasn't claimed the row).
    pub audit: Arc<dyn AuditLog>,
    /// Attribution map. The supervisor unregisters the sandbox's
    /// CID on terminal state so future lookups don't return
    /// stale data.
    pub attribution: Arc<Attribution>,
    /// User that owns the sandbox. Stamped as the actor on the
    /// terminal event.
    pub actor_user: UserId,
    /// Allocated guest CID. Used for `attribution.unregister_vsock`.
    pub cid: u32,
    /// Live control-channel map. Cleared on terminal state so a
    /// post-termination `exec_in` returns `NotFound` rather than
    /// trying to write to a dead channel.
    pub live_control_channels: Arc<RwLock<HashMap<SandboxId, LiveControlChannel>>>,
    /// Pending-nonce map. Cleared on terminal state in case
    /// `accept_control_handshake` never ran.
    pub pending_nonces: Arc<RwLock<HashMap<SandboxId, [u8; 32]>>>,
    /// Pending credential resolutions deferred to post-handshake
    /// delivery. Cleared here so an unobserved exit leaves none behind
    /// (R20) — before this, only `destroy()` cleared them, on any of
    /// the four backends.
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
    /// Active-VM map. Cleared on terminal state so a subsequent
    /// `destroy()` is a no-op (returns Ok(())).
    pub active_vms: Arc<RwLock<HashMap<SandboxId, super::native_macos_vm::ActiveVm>>>,
    /// The control host's flush id allocator, `Some` iff the spec carries a
    /// harness image (the AVF build, off behind
    /// [`crate::spec::AVF_HARNESS_IMAGE`]): the wall-clock arm flushes it
    /// before its stop (R1).
    pub harness_image_flush_ids: Option<Arc<std::sync::atomic::AtomicU64>>,
}

impl std::fmt::Debug for Context {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Context")
            .field("sandbox_id", &self.sandbox_id)
            .field("cid", &self.cid)
            .field("wall_time", &self.wall_time)
            .finish_non_exhaustive()
    }
}

/// Spawn the supervisor task over `vm` and return its join handle.
/// The handle is held by the backend's `ActiveVm` and aborted by
/// `destroy()` after taking the cleanup mutex.
pub(super) fn spawn(ctx: Context, vm: Arc<Vm>) -> tokio::task::JoinHandle<()> {
    let sandbox_id = ctx.sandbox_id;
    let late_sent = Arc::new(AtomicBool::new(false));
    let reads = Arc::new(SerialReads::new({
        let vm = Arc::clone(&vm);
        move || vm.state()
    }));
    let late = Arc::clone(&late_sent);
    let gate = Arc::clone(&ctx.gate);
    tokio::spawn(run(
        ctx,
        move || {
            let reads = Arc::clone(&reads);
            async move { reads.next().await }
        },
        move || {
            let vm = Arc::clone(&vm);
            let late = Arc::clone(&late);
            let gate = Arc::clone(&gate);
            async move {
                super::native_macos_vm::NativeMacOsVmBackend::stop_vm_classified(
                    sandbox_id,
                    &vm,
                    move || {
                        super::native_macos_vm::store_under_gate(gate, move || {
                            late.store(true, Ordering::Release);
                        })
                    },
                )
                .await
            }
        },
        wall_clock_retry_backoff,
        late_sent,
    ))
}

/// [`spawn`] over an injected state source, stop, retry schedule and
/// late-dispatch flag — the native-Linux `spawn_with_stop` pattern: AVF
/// builds no VM in an unsigned test binary, so the hermetic tests hand in
/// the VM's states and the stops' outcomes, and the loop, the gate and
/// the recording stay the production code. `state` answers at once; the
/// production reader's blocking thread is [`SerialReads`]' own pin.
#[cfg(test)]
pub(super) fn spawn_with<S, F, Fut>(
    ctx: Context,
    state: S,
    stop: F,
    backoff: fn(u32) -> Duration,
    late_sent: Arc<AtomicBool>,
) -> tokio::task::JoinHandle<()>
where
    S: Fn() -> VmState + Send + Sync + 'static,
    F: FnMut() -> Fut + Send + 'static,
    Fut: std::future::Future<Output = Result<StopOutcome, StopFailure>> + Send + 'static,
{
    tokio::spawn(run(
        ctx,
        move || std::future::ready(Some(state())),
        stop,
        backoff,
        late_sent,
    ))
}

/// The supervisor's `state()` reads, each a queue round trip on a blocking
/// thread, at most ONE in flight per sandbox (ruling rr-avf-port-s1-1). The
/// poll runs under a `select!` against the wall clock, so a read it abandons
/// mid-await (the deadline fired) is still running; the next read awaits THAT
/// one instead of parking a second thread on the same queue. The read is a
/// closure, so the pin drives a blocking stand-in; production passes
/// `Vm::state`.
pub(super) struct SerialReads<R> {
    read: R,
    /// A read abandoned mid-await, kept for the next caller.
    inflight: std::sync::Mutex<Option<tokio::task::JoinHandle<VmState>>>,
}

impl<R: Fn() -> VmState + Clone + Send + 'static> SerialReads<R> {
    pub(super) fn new(read: R) -> Self {
        Self {
            read,
            inflight: std::sync::Mutex::new(None),
        }
    }

    /// The next state: the abandoned read's answer if one is in flight, else
    /// a fresh read's. Cancel-safe: a caller dropped mid-await hands the read
    /// to the next caller. `None` is a read that panicked, which observes
    /// nothing: the row closes on an observation only, so the caller polls
    /// on.
    pub(super) async fn next(&self) -> Option<VmState> {
        let handle = self.take_inflight().unwrap_or_else(|| {
            let read = self.read.clone();
            tokio::task::spawn_blocking(read)
        });
        let mut keep = KeepInflight {
            slot: &self.inflight,
            handle: Some(handle),
        };
        let joined = keep.handle.as_mut().expect("set just above").await;
        keep.handle = None;
        match joined {
            Ok(state) => Some(state),
            Err(e) => {
                tracing::error!(error = %e, "supervisor: the VM state read panicked");
                None
            }
        }
    }

    fn take_inflight(&self) -> Option<tokio::task::JoinHandle<VmState>> {
        self.inflight
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .take()
    }

    /// How many reads are in flight (test instrument).
    #[cfg(test)]
    pub(super) fn has_inflight(&self) -> bool {
        self.inflight
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .is_some()
    }
}

/// Puts an unfinished read back for the next caller when its awaiter is dropped.
struct KeepInflight<'a> {
    slot: &'a std::sync::Mutex<Option<tokio::task::JoinHandle<VmState>>>,
    handle: Option<tokio::task::JoinHandle<VmState>>,
}

impl Drop for KeepInflight<'_> {
    fn drop(&mut self) {
        if let Some(handle) = self.handle.take() {
            *self
                .slot
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner) = Some(handle);
        }
    }
}

/// Why an AVF stop returned without observing `Stopped`, and whether
/// it SENT the stop to the VM (future/0118): `proxenos_avf::AvfError::sent`,
/// read at the two timeouts too. Not sent: `canStop` was false (`Refused`),
/// the dispatch threw, or the dispatch timed out before its block was seen
/// to return (`DispatchTimedOut`; a later `Ok` sets the attempt's flag —
/// the supervisor's `late_sent`, or destroy's `destroy_signalled`). Sent:
/// the stop was dispatched and its handler failed,
/// was lost, or did not answer within the bound (`HandlerTimedOut`), so
/// the stop may still take effect.
#[derive(Debug)]
pub(super) struct StopFailure {
    pub(super) sent: bool,
    /// The handler answered with an error (`AvfError::Framework`): sent, but
    /// nothing says that it stopped the VM, so no destroy is named for a later
    /// `Stopped` because of it (`native_macos_vm::record_destroy_stop`).
    pub(super) answered_error: bool,
    pub(super) message: String,
}

/// How a stop ended without failing. `Stopped`: the stop was sent and its
/// handler answered, so the VM's stop is this attempt's. `ObservedStopped`:
/// the `canStop` guard found the VM already `Stopped`, read in the same
/// queue block (`AvfError::Refused { state: Stopped }`) — an observation
/// of a stop that was not this attempt's, recorded as a polled `Stopped`
/// would be (`exit_reason`). The same observation `StopHandle::settled` makes of a
/// failed answer on a VM that reads `Stopped`, minus settled's attribution
/// (its stop was sent; this one was refused) — #796's third delta, finding 2.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum StopOutcome {
    Stopped,
    ObservedStopped,
}

/// How the close knows the VM is done. A `Stopped` read and the guard's
/// `ObservedStopped` are one input: the arm that saw it decides nothing.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
enum Exit {
    /// A read (the poll, the re-read under the gate, the `canStop` guard) saw
    /// `Stopped`.
    Stopped,
    /// A read saw `Error`. The guard has no such case: a refusal on an errored
    /// VM is an unconfirmed attempt, and the next read records the `Error`.
    Error,
    /// This attempt's stop handler answered: its stop was sent.
    StopAnswered,
}

/// The reason for every close the supervisor records, and the only place that
/// decides one (the module doc's order). `sent` is any earlier attempt's sent
/// stop, `destroy_sent` is `gate.destroy_signalled`. Pure; `exit_reason_table`
/// pins every combination.
fn exit_reason(exit: Exit, paused_seen: bool, sent: bool, destroy_sent: bool) -> TerminationReason {
    if exit == Exit::Error {
        TerminationReason::BackendError("avf error state".into())
    } else if paused_seen {
        TerminationReason::BackendError("vm entered paused state unexpectedly".into())
    } else if sent || exit == Exit::StopAnswered {
        TerminationReason::WallClockExceeded
    } else if destroy_sent {
        TerminationReason::Killed { signal: 9 }
    } else {
        TerminationReason::Graceful
    }
}

/// What woke the loop.
enum Event {
    /// The poll saw a terminal state (`Paused` only before enforcing).
    Observed(Outcome),
    /// The wall clock, or the retry after an unconfirmed attempt.
    Deadline,
}

/// `state` and `stop` hold the VM, and [`run_to_close`] drops them with the
/// exit gate, so the new tries for an unwritten row hold neither.
async fn run<S, SF, F, Fut>(
    ctx: Context,
    state: S,
    stop: F,
    backoff: fn(u32) -> Duration,
    late_sent: Arc<AtomicBool>,
) where
    S: Fn() -> SF,
    SF: std::future::Future<Output = Option<VmState>>,
    F: FnMut() -> Fut,
    Fut: std::future::Future<Output = Result<StopOutcome, StopFailure>>,
{
    if let Some(row) = run_to_close(&ctx, state, stop, backoff, late_sent).await {
        row.retry(&ctx.store, &*ctx.audit, backoff).await;
    }
}

/// The task up to its close: `Some` is a terminal row that could not be
/// written yet.
async fn run_to_close<S, SF, F, Fut>(
    ctx: &Context,
    state: S,
    mut stop: F,
    backoff: fn(u32) -> Duration,
    late_sent: Arc<AtomicBool>,
) -> Option<super::UnwrittenRow>
where
    S: Fn() -> SF,
    SF: std::future::Future<Output = Option<VmState>>,
    F: FnMut() -> Fut,
    Fut: std::future::Future<Output = Result<StopOutcome, StopFailure>>,
{
    // future/0118: the stop is ENFORCED until it is observed, not issued
    // once. `enforcing` is set by the first unconfirmed attempt; `stop_sent` is
    // sticky across attempts, and `late_sent` is set by an attempt whose
    // dispatch timed out and then returned `Ok` (the queue un-stuck): that VM's
    // stop is ours too. `paused_seen` is every read's, and sticky.
    let mut deadline = tokio::time::Instant::now() + ctx.wall_time;
    let mut enforcing = false;
    let mut paused_seen = false;
    let mut stop_sent = false;
    let mut failed_attempts: u32 = 0;
    loop {
        // `biased`: a VM the poll sees stopped is recorded as stopped,
        // never stopped again into `Refused` at the deadline.
        let event = tokio::select! {
            biased;
            observed = state_poll_loop(&state, enforcing, &mut paused_seen) => Event::Observed(observed),
            _ = tokio::time::sleep_until(deadline) => Event::Deadline,
        };
        // R1: the wall clock flushes the harness image before its first stop,
        // outside the gate, so the flush's bound never holds a concurrent
        // destroy; a destroy that already claimed cleanup flushed on its own
        // path, and a retry after an unconfirmed stop does not flush again.
        if matches!(event, Event::Deadline)
            && !enforcing
            && let Some(flush_ids) = &ctx.harness_image_flush_ids
            && !ctx.gate.destroy_owns_cleanup.load(Ordering::Acquire)
        {
            super::control_host::flush_harness_image_on(
                &ctx.live_control_channels,
                flush_ids,
                "native_macos_vm",
                ctx.sandbox_id,
            )
            .await;
        }
        let _cleanup_guard = ctx.gate.cleanup_in_progress.lock().await;

        // If destroy() already claimed cleanup, exit silently.
        if ctx.gate.destroy_owns_cleanup.load(Ordering::Acquire) {
            tracing::debug!(
                sandbox_id = %ctx.sandbox_id,
                "supervisor exiting silently: destroy() owns cleanup"
            );
            return None;
        }

        // The flags are read at each close, not once per round: a late dispatch
        // that returns while this round's read is in flight still labels the
        // `Stopped` it caused (the window left is the store racing this load).
        // The destroy hint is read the same way: destroy's own late dispatch
        // stores it from its task.
        let reason = |exit, paused_seen| {
            exit_reason(
                exit,
                paused_seen,
                stop_sent || late_sent.load(Ordering::Acquire),
                ctx.gate.destroy_signalled.load(Ordering::Acquire),
            )
        };
        match event {
            Event::Observed(Outcome::Stopped) => {
                return close(ctx, reason(Exit::Stopped, paused_seen)).await;
            }
            Event::Observed(Outcome::Error) => {
                return close(ctx, reason(Exit::Error, paused_seen)).await;
            }
            Event::Observed(Outcome::Paused) | Event::Deadline => {}
        }
        // Read again under the gate: a VM that stopped since the last poll is
        // an observation, not a stop target. A read that observed nothing is
        // not one either: the stop attempt goes ahead.
        match state().await {
            Some(VmState::Stopped) => {
                return close(ctx, reason(Exit::Stopped, paused_seen)).await;
            }
            Some(VmState::Error) => {
                return close(ctx, reason(Exit::Error, paused_seen)).await;
            }
            Some(VmState::Paused) => paused_seen = true,
            _ => {}
        }

        match stop().await {
            Ok(StopOutcome::Stopped) => {
                return close(ctx, reason(Exit::StopAnswered, paused_seen)).await;
            }
            // The guard observed the VM stopped: not this attempt's stop, so
            // a `Stopped` read like any other (#796's fourth delta, finding 1).
            Ok(StopOutcome::ObservedStopped) => {
                return close(ctx, reason(Exit::Stopped, paused_seen)).await;
            }
            Err(failure) => {
                // Nothing recorded, nothing released: the entry, the
                // observer, the channels and the egress policy all stay,
                // and a destroy() between attempts is the ordinary call.
                enforcing = true;
                stop_sent |= failure.sent;
                failed_attempts = failed_attempts.saturating_add(1);
                let retry_in = backoff(failed_attempts);
                tracing::warn!(
                    sandbox_id = %ctx.sandbox_id,
                    attempt = failed_attempts,
                    retry_in_secs = retry_in.as_secs(),
                    paused_seen,
                    stop_sent = failure.sent,
                    error = %failure.message,
                    "supervisor: VM stop unconfirmed; the sandbox stays ACTIVE with its entry, \
                     observer and egress policy — retrying (future/0118)"
                );
                deadline = tokio::time::Instant::now() + retry_in;
            }
        }
    }
}

/// Close the row the supervisor owns: walk back the per-sandbox state,
/// record `reason`, emit the terminal event
/// (`super::supervisor_terminal_event`). Called under
/// the gate, after a stop or a terminal state was OBSERVED. `Some` is a row
/// that could not be written yet, for [`run`] to try again without the gate.
async fn close(ctx: &Context, reason: TerminationReason) -> Option<super::UnwrittenRow> {
    // Walk-back of all per-sandbox state. Match destroy()'s
    // cleanup order so post-condition is identical regardless of
    // which path won.
    // The policy goes first, as in destroy(): a connection that a loop accepted
    // lives on in a task of its own, and the wait for the loops can take its
    // bound.
    if let Some(egress) = &ctx.egress {
        egress.unregister_sandbox_policy(ctx.sandbox_id).await;
    }
    // The entry's accept loops end first. They drop their listeners, which
    // release the VM (`ActiveVm`'s construction), and the control loop runs the
    // handshake, which puts the channel in `live_control_channels`: that map is
    // cleared after it. Bound first, so the wait is not under the map's lock.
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
        // Documented sentinel: AVF doesn't expose a guest exit
        // code to the host (the guest's `init` exit doesn't
        // propagate through the framework's VM-level state
        // transitions).
        -1,
        ctx.actor_user,
        Some(ctx.sandbox_id),
    );
    super::UnwrittenRow::append(unwritten, &*ctx.audit, event).await
}

#[derive(Debug)]
enum Outcome {
    /// VM transitioned to `Stopped`.
    Stopped,
    /// VM transitioned to `Error`.
    Error,
    /// VM transitioned to `Paused` (unexpected for a Proxenos VM —
    /// we never call `pause`).
    Paused,
}

/// Poll the VM's state every 100ms (Decision 6). Returns when a
/// terminal state is observed. Every `Paused` read is noted in `paused_seen`,
/// which outlives this future: the `select!` drops it at the deadline. While
/// `enforcing` a stop, `Paused` is not terminal: the poll would otherwise
/// return at once on every pass, and the retry is the deadline's. Each read is
/// awaited before the next tick, so the reads of one sandbox are sequential.
async fn state_poll_loop<S, SF>(state: &S, enforcing: bool, paused_seen: &mut bool) -> Outcome
where
    S: Fn() -> SF,
    SF: std::future::Future<Output = Option<VmState>>,
{
    loop {
        match state().await {
            None
            | Some(
                VmState::Running
                | VmState::Starting
                | VmState::Stopping
                | VmState::Pausing
                | VmState::Resuming
                | VmState::Saving
                | VmState::Restoring,
            ) => {
                tokio::time::sleep(Duration::from_millis(100)).await;
            }
            Some(VmState::Paused) => {
                *paused_seen = true;
                if !enforcing {
                    return Outcome::Paused;
                }
                tokio::time::sleep(Duration::from_millis(100)).await;
            }
            Some(VmState::Stopped) => return Outcome::Stopped,
            Some(VmState::Error) => return Outcome::Error,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::AtomicUsize;

    /// Every combination of `exit_reason`'s inputs, written out rather than
    /// recomputed, in the operator's order: `Error` state > the Paused reason >
    /// `WallClockExceeded` (sent, or the handler answered) > `Killed { 9 }`
    /// (destroy's stop sent) > `Graceful` (rr-avf-port-s3-1, option 1). The doc
    /// table's 120 cells are these 24 rows: the poll, the re-read and the guard
    /// are `Stopped` or `Error`, and any Paused read is `paused_seen`. The
    /// production-loop rows in `native_macos_vm`'s rig land here too.
    #[test]
    fn exit_reason_table() {
        use Exit::{Error, StopAnswered, Stopped};
        let paused =
            || TerminationReason::BackendError("vm entered paused state unexpectedly".into());
        let error = || TerminationReason::BackendError("avf error state".into());
        let wall = || TerminationReason::WallClockExceeded;
        let killed = || TerminationReason::Killed { signal: 9 };
        let graceful = || TerminationReason::Graceful;
        #[rustfmt::skip]
        let rows: [(Exit, bool, bool, bool, TerminationReason); 24] = [
            // exit, paused_seen, sent, destroy_sent, reason
            (Stopped,      false, false, false, graceful()),
            (Stopped,      false, false, true,  killed()),
            (Stopped,      false, true,  false, wall()),
            (Stopped,      false, true,  true,  wall()),
            (Stopped,      true,  false, false, paused()),
            (Stopped,      true,  false, true,  paused()),
            (Stopped,      true,  true,  false, paused()),
            (Stopped,      true,  true,  true,  paused()),
            (Error,        false, false, false, error()),
            (Error,        false, false, true,  error()),
            (Error,        false, true,  false, error()),
            (Error,        false, true,  true,  error()),
            (Error,        true,  false, false, error()),
            (Error,        true,  false, true,  error()),
            (Error,        true,  true,  false, error()),
            (Error,        true,  true,  true,  error()),
            (StopAnswered, false, false, false, wall()),
            (StopAnswered, false, false, true,  wall()),
            (StopAnswered, false, true,  false, wall()),
            (StopAnswered, false, true,  true,  wall()),
            (StopAnswered, true,  false, false, paused()),
            (StopAnswered, true,  false, true,  paused()),
            (StopAnswered, true,  true,  false, paused()),
            (StopAnswered, true,  true,  true,  paused()),
        ];
        let mut inputs = std::collections::HashSet::new();
        for (exit, paused_seen, sent, destroy_sent, want) in rows {
            assert!(
                inputs.insert((exit, paused_seen, sent, destroy_sent)),
                "row {exit:?} {paused_seen} {sent} {destroy_sent} is listed twice"
            );
            assert_eq!(
                exit_reason(exit, paused_seen, sent, destroy_sent),
                want,
                "{exit:?} paused_seen={paused_seen} sent={sent} destroy_sent={destroy_sent}"
            );
        }
        assert_eq!(inputs.len(), 3 * 2 * 2 * 2, "every combination is a row");
    }

    /// A read that panicked observes nothing: `next` answers `None`, keeps
    /// nothing in flight, and the poll treats it as non-terminal — the row
    /// closes on an observation only, so a `None` before a `Stopped` still
    /// ends in `Stopped`, never `Error`.
    #[tokio::test]
    async fn a_read_that_observed_nothing_is_not_terminal() {
        let reads = SerialReads::new(|| panic!("the read panicked (a pin's row)"));
        assert_eq!(reads.next().await, None);
        assert!(!reads.has_inflight(), "a panicked read is not kept");

        let calls = Arc::new(AtomicUsize::new(0));
        let source = {
            let calls = Arc::clone(&calls);
            move || {
                let n = calls.fetch_add(1, Ordering::SeqCst);
                std::future::ready(if n == 0 { None } else { Some(VmState::Stopped) })
            }
        };
        let mut paused_seen = false;
        assert!(matches!(
            state_poll_loop(&source, false, &mut paused_seen).await,
            Outcome::Stopped
        ));
        assert!(!paused_seen, "no read said Paused");
        assert_eq!(calls.load(Ordering::SeqCst), 2, "the None was polled past");
    }

    /// Ruling rr-avf-port-s1-1's bound: a read the poll abandons mid-await
    /// (the wall clock fired while the queue had not answered) is the next
    /// read's answer, so a hung queue parks ONE blocking thread for its
    /// sandbox, never one more per retry. The stand-in read blocks on a
    /// channel the test releases, and counts how often it was started.
    #[tokio::test]
    async fn an_abandoned_state_read_is_the_next_reads_answer() {
        let started = Arc::new(AtomicUsize::new(0));
        let (release, gate) = std::sync::mpsc::channel::<VmState>();
        let gate = Arc::new(std::sync::Mutex::new(gate));
        let reads = SerialReads::new({
            let started = Arc::clone(&started);
            move || {
                started.fetch_add(1, Ordering::SeqCst);
                gate.lock().unwrap().recv().unwrap()
            }
        });

        // The first caller gives up on a read the queue has not answered.
        assert!(
            tokio::time::timeout(Duration::from_millis(50), reads.next())
                .await
                .is_err(),
            "the read must still be blocked"
        );
        assert!(reads.has_inflight(), "the abandoned read is kept");
        assert_eq!(started.load(Ordering::SeqCst), 1);

        // The queue un-sticks: the next caller gets THAT read's answer.
        release.send(VmState::Stopping).unwrap();
        assert_eq!(reads.next().await, Some(VmState::Stopping));
        assert_eq!(
            started.load(Ordering::SeqCst),
            1,
            "a second read was started while one was in flight"
        );
        assert!(!reads.has_inflight());

        // A fresh read after a finished one starts anew.
        release.send(VmState::Stopped).unwrap();
        assert_eq!(reads.next().await, Some(VmState::Stopped));
        assert_eq!(started.load(Ordering::SeqCst), 2);
    }
}
