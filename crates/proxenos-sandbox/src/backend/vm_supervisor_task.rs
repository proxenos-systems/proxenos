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
//! - Wall-clock arm fired → `WallClockExceeded` (stop the VM,
//!   then update the row).
//! - VM state → `Stopped` AND `gate.destroy_owns_cleanup == true`
//!   → no audit, exit silently (destroy() owns the row).
//! - VM state → `Stopped` (graceful) → `Graceful`.
//! - VM state → `Error` → `BackendError { msg: "avf error
//!   state" }`.
//! - VM state → `Paused` (unexpected) → `BackendError { msg: "vm
//!   entered paused state unexpectedly" }`.
//!
//! No memory-limit / OOM branch: AVF doesn't expose the guest's
//! cgroup state to the host. If the guest exhausts its memory,
//! the framework either drops the VM into `Error` (we observe
//! that) or the guest kernel's OOM-killer fires (the entrypoint
//! later signals through its own protocol; 4.5d will flesh out).

use crate::attribution::Attribution;
use crate::backend::control_channel::LiveControlChannel;
use crate::backend::control_host::{PendingClientFiles, PendingCredentials};
use crate::backend::gate::ExitGate;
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
    /// Shared AVF VM handle. The supervisor only reads state +
    /// calls `stop` on it; the create() path and destroy() path
    /// hold their own Arc clones.
    pub vm: Arc<VirtualMachine>,
    /// Maximum wall-clock lifetime of the sandbox. After this
    /// elapses, the supervisor calls `stop` and marks termination
    /// reason `WallClockExceeded`.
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

/// Spawn the supervisor task and return its join handle. The
/// handle is held by the backend's `ActiveVm` and aborted by
/// `destroy()` after taking the cleanup mutex.
pub(super) fn spawn(ctx: Context) -> tokio::task::JoinHandle<()> {
    tokio::spawn(run(ctx))
}

async fn run(ctx: Context) {
    let outcome = wait_for_terminal(ctx.vm.clone(), ctx.wall_time).await;
    let _cleanup_guard = ctx.gate.cleanup_in_progress.lock().await;

    // If destroy() already claimed cleanup, exit silently.
    if ctx.gate.destroy_owns_cleanup.load(Ordering::Acquire) {
        tracing::debug!(
            sandbox_id = %ctx.sandbox_id,
            "supervisor exiting silently: destroy() owns cleanup"
        );
        return;
    }

    let (reason, stop_first) = match outcome {
        Outcome::WallClock => (TerminationReason::WallClockExceeded, true),
        Outcome::Stopped => (TerminationReason::Graceful, false),
        Outcome::Error => (
            TerminationReason::BackendError("avf error state".into()),
            false,
        ),
        Outcome::Paused => (
            TerminationReason::BackendError("vm entered paused state unexpectedly".into()),
            true,
        ),
    };

    if stop_first {
        let _ = super::native_macos_vm::NativeMacOsVmBackend::stop_vm_async(&ctx.vm).await;
    }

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
    /// Wall-clock budget exceeded; the supervisor decided to
    /// stop the VM.
    WallClock,
    /// VM transitioned to `Stopped` on its own.
    Stopped,
    /// VM transitioned to `Error`.
    Error,
    /// VM transitioned to `Paused` (unexpected for a Proxenos VM —
    /// we never call `pause`).
    Paused,
}

async fn wait_for_terminal(vm: Arc<VirtualMachine>, wall_time: Duration) -> Outcome {
    tokio::select! {
        observed = state_poll_loop(vm) => observed,
        _ = tokio::time::sleep(wall_time) => Outcome::WallClock,
    }
}

/// Poll `vm.state()` every 100ms (Decision 6). Returns when a
/// terminal state is observed.
async fn state_poll_loop(vm: Arc<VirtualMachine>) -> Outcome {
    loop {
        match vm.state() {
            VirtualMachineState::Running
            | VirtualMachineState::Starting
            | VirtualMachineState::Stopping
            | VirtualMachineState::Pausing
            | VirtualMachineState::Resuming
            | VirtualMachineState::Saving
            | VirtualMachineState::Restoring => {
                tokio::time::sleep(Duration::from_millis(100)).await;
            }
            VirtualMachineState::Stopped => return Outcome::Stopped,
            VirtualMachineState::Error => return Outcome::Error,
            VirtualMachineState::Paused => return Outcome::Paused,
        }
    }
}
