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
//! ## Termination-reason decision tree (Decision 7, brief)
//!
//! - `gate.destroy_owns_cleanup == true` → no audit, exit silently
//!   (destroy() owns the row).
//! - Wall-clock arm fired, or the VM entered `Paused` (unexpected —
//!   we never call `pause`) → stop the VM. Only an OBSERVED stop
//!   closes the row: `stop()` returned `Ok(Stopped)` (its handler
//!   answered) → `WallClockExceeded`, or `BackendError { msg: "vm
//!   entered paused state unexpectedly" }`; `Ok(ObservedStopped)`
//!   (the `canStop` guard found the VM already `Stopped`, read in the
//!   same queue block — an observation, not this attempt's doing) →
//!   recorded like a polled `Stopped`, below. An unconfirmed stop
//!   records and releases nothing and is retried on the shared backoff
//!   (future/0118, the native-Linux arm's rule).
//! - VM state → `Error` → `BackendError { msg: "avf error state" }`.
//! - VM state → `Stopped` → the reason of what came before it, attempt
//!   or none: the Paused reason if a Paused VM started the stop, else
//!   `WallClockExceeded` if any attempt SENT the stop (a dispatched stop
//!   whose handler did not answer in time, or a dispatch that timed out
//!   and then returned `Ok` — `late_sent`, set by the attempt's own task
//!   when the queue un-sticks), else `Killed { signal: 9 }` if an
//!   unconfirmed `destroy()` SENT its stop (`gate.destroy_signalled`, the
//!   native-Linux hint: set by destroy on a sent failure, or by its
//!   late-returning dispatch — no supervisor attempt need have run), else
//!   `Graceful`.
//!
//! Precedence for any close the supervisor records: `Error` state >
//! the Paused reason > `WallClockExceeded` (sent) > `Killed { 9 }`
//! (destroy's stop sent) > `Graceful` — the native-Linux order
//! (`supervisor_task::observed_reason`'s twin), pinned by
//! `observed_reason_precedence_table`, and the same on all three arms
//! that record an observed `Stopped` (polled, re-read under the gate,
//! and the guard's own `ObservedStopped`): a Paused VM that a destroy's
//! late stop then stopped records the Paused reason, not `Killed { 9 }`
//! — ruled rr-avf-port-s2-14 (2); the destroy's own record is t11/06's
//! gap on every path.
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
use proxenos_audit::{AuditLog, AuditLogExt};
use proxenos_avf::{Vm, VmState};
use proxenos_proto::audit::SandboxUnexpectedTerminationPayload;
use proxenos_types::{SandboxId, UserId};
use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;
use time::OffsetDateTime;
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
    /// Hash-chained audit log; the task appends
    /// `sandbox.unexpected_termination` for any termination it
    /// owns (i.e., destroy() hasn't claimed the row).
    pub audit: Arc<dyn AuditLog>,
    /// Attribution map. The supervisor unregisters the sandbox's
    /// CID on terminal state so future lookups don't return
    /// stale data.
    pub attribution: Arc<Attribution>,
    /// User that owns the sandbox. Stamped as the actor on the
    /// `sandbox.unexpected_termination` audit.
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
    /// Egress proxy, when wired. The sandbox's policy registration is
    /// removed here so an unobserved exit does not leak it — the three
    /// `unregister_sandbox_policy` call sites used to be in `destroy()`
    /// ONLY, which every backend acknowledged in a comment (R20).
    pub egress: Option<Arc<EgressProxy>>,
    /// Active-VM map. Cleared on terminal state so a subsequent
    /// `destroy()` is a no-op (returns Ok(())).
    pub active_vms: Arc<RwLock<HashMap<SandboxId, super::native_macos_vm::ActiveVm>>>,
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
    pub(super) message: String,
}

/// How a stop ended without failing. `Stopped`: the stop was sent and its
/// handler answered, so the VM's stop is this attempt's. `ObservedStopped`:
/// the `canStop` guard found the VM already `Stopped`, read in the same
/// queue block (`AvfError::Refused { state: Stopped }`) — an observation
/// of a stop that was not this attempt's, recorded as a polled `Stopped`
/// would be (`observed_reason`): the guest's own, unless an earlier attempt
/// had sent one. The same observation `StopHandle::settled` makes of a
/// failed answer on a VM that reads `Stopped`, minus settled's attribution
/// (its stop was sent; this one was refused) — #796's third delta, finding 2.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum StopOutcome {
    Stopped,
    ObservedStopped,
}

/// What a supervisor stop is enforcing — the reason an observed stop
/// records.
#[derive(Debug, Clone, Copy)]
enum Trigger {
    WallClock,
    Paused,
}

impl Trigger {
    fn reason(self) -> TerminationReason {
        match self {
            Self::WallClock => TerminationReason::WallClockExceeded,
            Self::Paused => paused_reason(),
        }
    }
}

fn paused_reason() -> TerminationReason {
    TerminationReason::BackendError("vm entered paused state unexpectedly".into())
}

/// The reason for a `Stopped` or `Error` state the supervisor
/// OBSERVED, given the attempts before it (the module doc's
/// precedence). `destroy_sent` is `gate.destroy_signalled`: an
/// unconfirmed `destroy()` whose stop is known to have gone out, so a
/// VM it then stopped is recorded `Killed { 9 }` and never the guest's
/// own exit (the native-Linux hint; #796's third delta, finding 1).
fn observed_reason(
    errored: bool,
    enforcing: Option<Trigger>,
    stop_sent: bool,
    destroy_sent: bool,
) -> TerminationReason {
    if errored {
        return TerminationReason::BackendError("avf error state".into());
    }
    match enforcing {
        Some(Trigger::Paused) => paused_reason(),
        Some(Trigger::WallClock) if stop_sent => TerminationReason::WallClockExceeded,
        _ if destroy_sent => TerminationReason::Killed { signal: 9 },
        _ => TerminationReason::Graceful,
    }
}

/// What woke the loop.
enum Event {
    /// The poll saw a terminal state (`Paused` only before enforcing).
    Observed(Outcome),
    /// The wall clock, or the retry after an unconfirmed attempt.
    Deadline,
}

async fn run<S, SF, F, Fut>(
    ctx: Context,
    state: S,
    mut stop: F,
    backoff: fn(u32) -> Duration,
    late_sent: Arc<AtomicBool>,
) where
    S: Fn() -> SF,
    SF: std::future::Future<Output = Option<VmState>>,
    F: FnMut() -> Fut,
    Fut: std::future::Future<Output = Result<StopOutcome, StopFailure>>,
{
    // future/0118: the stop is ENFORCED until it is observed, not
    // issued once. `enforcing` is set by the first unconfirmed attempt
    // and keeps its trigger; `stop_sent` is sticky across attempts, and
    // `late_sent` is set by an attempt whose dispatch timed out and then
    // returned `Ok` (the queue un-stuck): that VM's stop is ours too.
    let mut deadline = tokio::time::Instant::now() + ctx.wall_time;
    let mut enforcing: Option<Trigger> = None;
    let mut stop_sent = false;
    let mut failed_attempts: u32 = 0;
    loop {
        // `biased`: a VM the poll sees stopped is recorded as stopped,
        // never stopped again into `Refused` at the deadline.
        let event = tokio::select! {
            biased;
            observed = state_poll_loop(&state, enforcing.is_some()) => Event::Observed(observed),
            _ = tokio::time::sleep_until(deadline) => Event::Deadline,
        };
        let _cleanup_guard = ctx.gate.cleanup_in_progress.lock().await;

        // If destroy() already claimed cleanup, exit silently.
        if ctx.gate.destroy_owns_cleanup.load(Ordering::Acquire) {
            tracing::debug!(
                sandbox_id = %ctx.sandbox_id,
                "supervisor exiting silently: destroy() owns cleanup"
            );
            return;
        }

        // Read at each close, not once per round: a late dispatch that
        // returns while this round's read is in flight still labels the
        // `Stopped` it caused (the window left is the store racing this load).
        // The destroy hint is read the same way: destroy's own late dispatch
        // stores it from its task.
        let sent = || stop_sent || late_sent.load(Ordering::Acquire);
        let destroy_sent = || ctx.gate.destroy_signalled.load(Ordering::Acquire);
        let polled_pause = match event {
            Event::Observed(Outcome::Paused) => true,
            Event::Observed(Outcome::Stopped) => {
                return close(
                    &ctx,
                    observed_reason(false, enforcing, sent(), destroy_sent()),
                )
                .await;
            }
            Event::Observed(Outcome::Error) => {
                return close(
                    &ctx,
                    observed_reason(true, enforcing, sent(), destroy_sent()),
                )
                .await;
            }
            Event::Deadline => false,
        };
        // Read again under the gate: a VM that stopped since the last
        // poll is an observation, not a stop target. A read that observed
        // nothing is not one either: the stop attempt goes ahead.
        let state_now = state().await;
        match state_now {
            Some(VmState::Stopped) => {
                return close(
                    &ctx,
                    observed_reason(false, enforcing, sent(), destroy_sent()),
                )
                .await;
            }
            Some(VmState::Error) => {
                return close(
                    &ctx,
                    observed_reason(true, enforcing, sent(), destroy_sent()),
                )
                .await;
            }
            _ => {}
        }
        // The first attempt's cause decides, and later attempts keep it. A
        // pause, polled or seen here at the wall clock, outranks the wall
        // clock (the precedence puts its reason above `WallClockExceeded`).
        let trigger = enforcing.unwrap_or(if polled_pause || state_now == Some(VmState::Paused) {
            Trigger::Paused
        } else {
            Trigger::WallClock
        });

        match stop().await {
            Ok(StopOutcome::Stopped) => return close(&ctx, trigger.reason()).await,
            // The guard observed the VM stopped: not this attempt's stop. The
            // reason is what started this attempt — `trigger` is `enforcing`
            // when an earlier attempt set it, else this round's cause: a
            // Paused VM keeps the Paused reason (a paused guest stops nothing
            // itself); a wall clock's first attempt sent nothing, so the
            // destroy hint or the guest's own (#796's fourth delta, finding 1).
            Ok(StopOutcome::ObservedStopped) => {
                return close(
                    &ctx,
                    observed_reason(false, Some(trigger), sent(), destroy_sent()),
                )
                .await;
            }
            Err(failure) => {
                // Nothing recorded, nothing released: the entry, the
                // observer, the channels and the egress policy all stay,
                // and a destroy() between attempts is the ordinary call.
                enforcing = Some(trigger);
                stop_sent |= failure.sent;
                failed_attempts = failed_attempts.saturating_add(1);
                let retry_in = backoff(failed_attempts);
                tracing::warn!(
                    sandbox_id = %ctx.sandbox_id,
                    attempt = failed_attempts,
                    retry_in_secs = retry_in.as_secs(),
                    trigger = ?trigger,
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
/// record `reason`, emit `sandbox.unexpected_termination`. Called under
/// the gate, after a stop or a terminal state was OBSERVED.
async fn close(ctx: &Context, reason: TerminationReason) {
    // Walk-back of all per-sandbox state. Match destroy()'s
    // cleanup order so post-condition is identical regardless of
    // which path won.
    ctx.attribution.unregister_vsock(ctx.cid).await;
    ctx.pending_nonces.write().await.remove(&ctx.sandbox_id);
    ctx.live_control_channels
        .write()
        .await
        .remove(&ctx.sandbox_id);
    // Dropping the entry aborts its accept loops, which drop their
    // listeners, which release the VM (`ActiveVm`'s construction).
    drop(ctx.active_vms.write().await.remove(&ctx.sandbox_id));
    ctx.pending_credentials
        .write()
        .await
        .remove(&ctx.sandbox_id);
    ctx.pending_client_files
        .write()
        .await
        .remove(&ctx.sandbox_id);
    ctx.pending_notices.write().await.remove(&ctx.sandbox_id);
    if let Some(egress) = &ctx.egress {
        egress.unregister_sandbox_policy(ctx.sandbox_id).await;
    }

    let when = OffsetDateTime::now_utc();
    let _ = ctx
        .store
        .mark_sandbox_terminated(ctx.sandbox_id, when, reason.clone())
        .await;

    let payload = SandboxUnexpectedTerminationPayload {
        sandbox_id: ctx.sandbox_id.to_string(),
        termination_reason: crate::codec::termination_reason_str(&reason).to_string(),
        // Documented sentinel: AVF doesn't expose a guest exit
        // code to the host (the guest's `init` exit doesn't
        // propagate through the framework's VM-level state
        // transitions).
        exit_code: -1,
    };
    let event = proxenos_audit::build_event(
        payload,
        Some(ctx.actor_user),
        None,
        None,
        Some(ctx.sandbox_id),
    );
    ctx.audit.append_or_log(event).await;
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
/// terminal state is observed. While `enforcing` a stop, `Paused` is
/// not terminal: the poll would otherwise return at once on every
/// pass, and the retry is the deadline's. Each read is awaited before
/// the next tick, so the reads of one sandbox are sequential.
async fn state_poll_loop<S, SF>(state: &S, enforcing: bool) -> Outcome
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
            Some(VmState::Paused) if enforcing => {
                tokio::time::sleep(Duration::from_millis(100)).await;
            }
            Some(VmState::Stopped) => return Outcome::Stopped,
            Some(VmState::Error) => return Outcome::Error,
            Some(VmState::Paused) => return Outcome::Paused,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::AtomicUsize;

    /// The module doc's precedence, every row: `Error` state > the Paused
    /// reason > `WallClockExceeded` (sent) > `Killed { 9 }` (destroy's stop
    /// sent) > `Graceful`. The native-Linux order; the destroy row is
    /// #796's third delta, finding 1.
    #[test]
    fn observed_reason_precedence_table() {
        let paused = paused_reason();
        let error = TerminationReason::BackendError("avf error state".into());
        type Row = (
            &'static str,
            bool,
            Option<Trigger>,
            bool,
            bool,
            TerminationReason,
        );
        let cases: [Row; 10] = [
            (
                "nothing",
                false,
                None,
                false,
                false,
                TerminationReason::Graceful,
            ),
            (
                "destroy sent",
                false,
                None,
                false,
                true,
                TerminationReason::Killed { signal: 9 },
            ),
            (
                "wall clock, not sent",
                false,
                Some(Trigger::WallClock),
                false,
                false,
                TerminationReason::Graceful,
            ),
            (
                "wall clock, not sent, destroy sent",
                false,
                Some(Trigger::WallClock),
                false,
                true,
                TerminationReason::Killed { signal: 9 },
            ),
            (
                "wall clock sent",
                false,
                Some(Trigger::WallClock),
                true,
                false,
                TerminationReason::WallClockExceeded,
            ),
            (
                "wall clock sent over destroy sent",
                false,
                Some(Trigger::WallClock),
                true,
                true,
                TerminationReason::WallClockExceeded,
            ),
            (
                "paused over everything but error",
                false,
                Some(Trigger::Paused),
                true,
                true,
                paused.clone(),
            ),
            (
                "paused, nothing sent",
                false,
                Some(Trigger::Paused),
                false,
                false,
                paused,
            ),
            (
                "error over all",
                true,
                Some(Trigger::Paused),
                true,
                true,
                error.clone(),
            ),
            ("error alone", true, None, false, false, error),
        ];
        for (what, errored, enforcing, sent, destroy_sent, want) in cases {
            assert_eq!(
                observed_reason(errored, enforcing, sent, destroy_sent),
                want,
                "{what}"
            );
        }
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
        assert!(matches!(
            state_poll_loop(&source, false).await,
            Outcome::Stopped
        ));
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
