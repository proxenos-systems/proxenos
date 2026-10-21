// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! Per-AVF-VM supervisor task — macOS analog of
//! `super::supervisor_task` (the latter is
//! `cfg(target_os = "linux")` and not reachable as an intra-doc
//! link on darwin builds). Polls
//! [`arcbox_vz::VirtualMachine::state`] every 100ms, races
//! against a wall-clock sleep, and decides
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
//! every 100ms costs ~10 syscalls/second per active VM — fine
//! for v1 with low double-digit sandbox counts. Upgrade to KVO
//! is future-hardening.
//!
//! ## Termination-reason decision tree (Decision 7, brief)
//!
//! - `gate.destroy_owns_cleanup == true` → no audit, exit silently
//!   (destroy() owns the row).
//! - Wall-clock arm fired, or the VM entered `Paused` (unexpected —
//!   we never call `pause`) → stop the VM. Only an OBSERVED stop
//!   (`stop()` returned `Ok`: it polled `Stopped`) closes the row:
//!   `WallClockExceeded`, or `BackendError { msg: "vm entered paused
//!   state unexpectedly" }`. An unconfirmed stop records and
//!   releases nothing and is retried on the shared backoff
//!   (future/0118, the native-Linux arm's rule).
//! - VM state → `Error` → `BackendError { msg: "avf error state" }`.
//! - VM state → `Stopped` → after an unconfirmed attempt, the
//!   attempt's reason: the Paused reason if a Paused VM started the
//!   stop, else `WallClockExceeded` if any attempt SENT the stop (a
//!   timeout: AVF may have delivered it), else `Graceful`.
//!
//! Precedence for any close the supervisor records: `Error` state >
//! the Paused reason > `WallClockExceeded` (sent) > `Graceful`.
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
use arcbox_vz::{VirtualMachine, VirtualMachineState};
use proxenos_audit::{AuditLog, AuditLogExt};
use proxenos_proto::audit::SandboxUnexpectedTerminationPayload;
use proxenos_types::{SandboxId, UserId};
use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::Ordering;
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
pub(super) fn spawn(ctx: Context, vm: Arc<VirtualMachine>) -> tokio::task::JoinHandle<()> {
    let polled = Arc::clone(&vm);
    tokio::spawn(run(
        ctx,
        move || polled.state(),
        move || {
            let vm = Arc::clone(&vm);
            async move { super::native_macos_vm::NativeMacOsVmBackend::stop_vm_classified(&vm).await }
        },
        wall_clock_retry_backoff,
    ))
}

/// [`spawn`] over an injected state source, stop and retry schedule —
/// the native-Linux `spawn_with_stop` pattern: AVF builds no VM in an
/// unsigned test binary, so the hermetic tests hand in the VM's states
/// and the stops' outcomes, and the loop, the gate and the recording
/// stay the production code.
#[cfg(test)]
pub(super) fn spawn_with<S, F, Fut>(
    ctx: Context,
    state: S,
    stop: F,
    backoff: fn(u32) -> Duration,
) -> tokio::task::JoinHandle<()>
where
    S: Fn() -> VirtualMachineState + Send + Sync + 'static,
    F: FnMut() -> Fut + Send + 'static,
    Fut: std::future::Future<Output = Result<(), StopFailure>> + Send + 'static,
{
    tokio::spawn(run(ctx, state, stop, backoff))
}

/// Why an AVF stop returned without observing `Stopped`, and whether
/// it SENT the stop to the VM (future/0118). Not sent: `can_stop` was
/// false (`InvalidState`), or the dispatch threw; nothing reached the
/// VM. Sent: the dispatch ran but `Stopped` was not seen within the
/// bound — arcbox-vz's 10 s poll, or the outer 12 s timeout — so the
/// stop may still take effect.
#[derive(Debug)]
pub(super) struct StopFailure {
    pub(super) sent: bool,
    pub(super) message: String,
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
/// precedence).
fn observed_reason(
    errored: bool,
    enforcing: Option<Trigger>,
    stop_sent: bool,
) -> TerminationReason {
    if errored {
        return TerminationReason::BackendError("avf error state".into());
    }
    match enforcing {
        Some(Trigger::Paused) => paused_reason(),
        Some(Trigger::WallClock) if stop_sent => TerminationReason::WallClockExceeded,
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

async fn run<S, F, Fut>(ctx: Context, state: S, mut stop: F, backoff: fn(u32) -> Duration)
where
    S: Fn() -> VirtualMachineState,
    F: FnMut() -> Fut,
    Fut: std::future::Future<Output = Result<(), StopFailure>>,
{
    // future/0118: the stop is ENFORCED until it is observed, not
    // issued once. `enforcing` is set by the first unconfirmed attempt
    // and keeps its trigger; `stop_sent` is sticky across attempts.
    let mut deadline = tokio::time::Instant::now() + ctx.wall_time;
    let mut enforcing: Option<Trigger> = None;
    let mut stop_sent = false;
    let mut failed_attempts: u32 = 0;
    loop {
        // `biased`: a VM the poll sees stopped is recorded as stopped,
        // never stopped again into `InvalidState` at the deadline.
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

        let polled_pause = match event {
            Event::Observed(Outcome::Paused) => true,
            Event::Observed(Outcome::Stopped) => {
                return close(&ctx, observed_reason(false, enforcing, stop_sent)).await;
            }
            Event::Observed(Outcome::Error) => {
                return close(&ctx, observed_reason(true, enforcing, stop_sent)).await;
            }
            Event::Deadline => false,
        };
        // Read again under the gate: a VM that stopped since the last
        // poll is an observation, not a stop target.
        let state_now = state();
        match state_now {
            VirtualMachineState::Stopped => {
                return close(&ctx, observed_reason(false, enforcing, stop_sent)).await;
            }
            VirtualMachineState::Error => {
                return close(&ctx, observed_reason(true, enforcing, stop_sent)).await;
            }
            _ => {}
        }
        // The first attempt's cause decides, and later attempts keep it. A
        // pause, polled or seen here at the wall clock, outranks the wall
        // clock (the precedence puts its reason above `WallClockExceeded`).
        let trigger = enforcing.unwrap_or(
            if polled_pause || state_now == VirtualMachineState::Paused {
                Trigger::Paused
            } else {
                Trigger::WallClock
            },
        );

        match stop().await {
            Ok(()) => return close(&ctx, trigger.reason()).await,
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
    if let Some(active) = ctx.active_vms.write().await.remove(&ctx.sandbox_id) {
        active.abort_accept_tasks();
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
/// pass, and the retry is the deadline's.
async fn state_poll_loop<S: Fn() -> VirtualMachineState>(state: &S, enforcing: bool) -> Outcome {
    loop {
        match state() {
            VirtualMachineState::Running
            | VirtualMachineState::Starting
            | VirtualMachineState::Stopping
            | VirtualMachineState::Pausing
            | VirtualMachineState::Resuming
            | VirtualMachineState::Saving
            | VirtualMachineState::Restoring => {
                tokio::time::sleep(Duration::from_millis(100)).await;
            }
            VirtualMachineState::Paused if enforcing => {
                tokio::time::sleep(Duration::from_millis(100)).await;
            }
            VirtualMachineState::Stopped => return Outcome::Stopped,
            VirtualMachineState::Error => return Outcome::Error,
            VirtualMachineState::Paused => return Outcome::Paused,
        }
    }
}
