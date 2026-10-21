// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! Per-HCS-UVM supervisor task — the Windows analog of
//! `super::vm_supervisor_task` (macOS/AVF) and `super::supervisor_task`
//! (Linux/youki); both of those are `cfg`-gated off Windows, so the references
//! here are plain text rather than intra-doc links. Coordinates the wall-clock
//! lifetime cap against `destroy()`'s cleanup path through the shared
//! [`crate::backend::gate::ExitGate`], decides the
//! [`crate::sandbox::TerminationReason`], and walks back the per-sandbox state
//! on termination — structurally identical to the AVF twin.
//!
//! ## Wall-clock only in M12.3 (the honest-descope seam)
//!
//! The macOS twin races a wall-clock sleep against a
//! `arcbox_vz::VirtualMachine::state` poll loop, so it also catches a UVM that
//! exits on its own (`Graceful`/`Error`/`Paused`). The `proxenos-hcs` binding
//! (M12.2) exposes no compute-system state/exit primitive — only the
//! operation-completion `wait()` for `create`/`start`/`shutdown` — so today the
//! only termination this task can observe is the wall-clock cap. That is
//! sufficient for M12.3: there is no Windows guest image yet (M12.4), so no
//! in-UVM workload exists that could exit and need observing. When the guest
//! lands, register an HCS `SystemExited` callback
//! (`HcsSetComputeSystemCallback`) in `proxenos-hcs` and add the
//! spontaneous-exit arm here — see the `wait_for_terminal` comment. The gate
//! coordination, walk-back, row update, and `sandbox.unexpected_termination`
//! audit (`exit_code: -1` sentinel) all carry over from the AVF twin unchanged.

use crate::backend::control_channel::LiveControlChannel;
use crate::backend::control_host::PendingCredentials;
use crate::backend::gate::ExitGate;
use crate::egress::EgressProxy;
use crate::sandbox::TerminationReason;
use crate::store::SandboxStore;
use proxenos_audit::{AuditLog, AuditLogExt};
use proxenos_hcs_helper::HelperClient;
use proxenos_proto::audit::SandboxUnexpectedTerminationPayload;
use proxenos_types::{Guid, SandboxId, UserId};
use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;
use time::OffsetDateTime;
use tokio::sync::RwLock;

/// Inputs the supervisor task needs to do its cleanup. Bundled to dodge clippy's
/// `too_many_arguments` and to keep the call site at
/// `NativeWindowsVmBackend::create()` readable.
///
/// `pub(super)` rather than `pub`: only the sibling
/// [`super::native_windows_vm`] module constructs it. Mirrors the shape of
/// `super::vm_supervisor_task::Context` (macOS/AVF), swapping the AVF VM handle
/// + vsock CID for the HCS compute-system handle + the 128-bit `VmId` GUID.
pub(super) struct Context {
    /// Sandbox ID the task is responsible for.
    pub sandbox_id: SandboxId,
    /// Client for the privileged HCS-lifecycle helper. The supervisor's wall-clock
    /// arm asks the helper to shut the UVM down by `vm_id` (M12.5b — the daemon
    /// holds no HCS handle); `destroy()` does the same on its path.
    pub helper: HelperClient,
    /// Maximum wall-clock lifetime of the sandbox. After this elapses the
    /// supervisor shuts the UVM down and marks termination reason
    /// `WallClockExceeded`.
    pub wall_time: Duration,
    /// Gate shared with `destroy()` per [`crate::backend::gate::ExitGate`].
    pub gate: Arc<ExitGate>,
    /// Persistence layer; the task calls `mark_sandbox_terminated` on
    /// termination.
    pub store: Arc<SandboxStore>,
    /// Hash-chained audit log; the task appends `sandbox.unexpected_termination`
    /// for any termination it owns (i.e. `destroy()` hasn't claimed the row).
    pub audit: Arc<dyn AuditLog>,
    /// User that owns the sandbox. Stamped as the actor on the
    /// `sandbox.unexpected_termination` audit.
    pub actor_user: UserId,
    /// The compute-system GUID (HvSocket `VmId`). Used to clear the backend-local
    /// `vm_attribution` map — the GUID counterpart of the AVF twin's
    /// `attribution.unregister_vsock(cid)`.
    pub vm_id: Guid,
    /// Backend-local `VmId` -> `SandboxId` attribution map (the frozen
    /// `attribute_connection_vsock(u32)` can't carry a GUID). Cleared on
    /// termination so a stale GUID can't re-attribute.
    pub vm_attribution: Arc<RwLock<HashMap<Guid, SandboxId>>>,
    /// Live control-channel map. Cleared on termination so a post-termination
    /// `exec_in` returns `NotFound` rather than writing to a dead channel.
    pub live_control_channels: Arc<RwLock<HashMap<SandboxId, LiveControlChannel>>>,
    /// Pending-nonce map. Cleared on termination in case
    /// `accept_control_handshake` never ran.
    pub pending_nonces: Arc<RwLock<HashMap<SandboxId, [u8; 32]>>>,
    /// Pending credential resolutions deferred to post-handshake
    /// delivery. Cleared here so an unobserved exit leaves none behind
    /// (R20) — before this, only `destroy()` cleared them, on any of
    /// the four backends.
    pub pending_credentials: Arc<RwLock<HashMap<SandboxId, PendingCredentials>>>,
    /// Egress proxy, when wired. The sandbox's policy registration is
    /// removed here so an unobserved exit does not leak it — the three
    /// `unregister_sandbox_policy` call sites used to be in `destroy()`
    /// ONLY, which every backend acknowledged in a comment (R20).
    pub egress: Option<Arc<EgressProxy>>,
    /// Active-UVM map. Cleared on termination so a subsequent `destroy()` is a
    /// no-op (returns `Ok(())`).
    pub active_vms: Arc<RwLock<HashMap<SandboxId, super::native_windows_vm::ActiveUvm>>>,
    /// The control host's flush-id allocator, `Some` iff the sandbox attaches
    /// a harness image (release-readiness harness image): the wall-clock arm
    /// flushes it before the stop, as `destroy()` does.
    pub harness_image_flush_ids: Option<Arc<AtomicU64>>,
    /// Where the harness image's hold goes when the wall-clock stop is not
    /// confirmed: kept for the daemon's life, never released after an
    /// unobserved stop.
    pub stranded_images: Arc<std::sync::Mutex<Vec<super::native_windows_vm::HarnessImageHold>>>,
}

impl std::fmt::Debug for Context {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Context")
            .field("sandbox_id", &self.sandbox_id)
            .field("vm_id", &self.vm_id)
            .field("wall_time", &self.wall_time)
            .finish_non_exhaustive()
    }
}

/// Spawn the supervisor task and return its join handle. The handle is held by
/// the backend's `ActiveUvm` and aborted by `destroy()` after the cleanup mutex
/// is taken.
pub(super) fn spawn(ctx: Context) -> tokio::task::JoinHandle<()> {
    tokio::spawn(run(ctx))
}

async fn run(ctx: Context) {
    wait_for_terminal(ctx.wall_time).await;
    // R1: flush the harness image before the stop, OUTSIDE the gate, so the
    // bound never holds a concurrent destroy. A destroy that already claimed
    // cleanup flushed on its own path.
    if let Some(flush_ids) = &ctx.harness_image_flush_ids
        && !ctx.gate.destroy_owns_cleanup.load(Ordering::Acquire)
    {
        super::control_host::flush_harness_image_on(
            &ctx.live_control_channels,
            flush_ids,
            "native_windows_vm",
            ctx.sandbox_id,
        )
        .await;
    }
    let _cleanup_guard = ctx.gate.cleanup_in_progress.lock().await;

    // If destroy() already claimed cleanup, exit silently (it owns the row).
    if ctx.gate.destroy_owns_cleanup.load(Ordering::Acquire) {
        tracing::debug!(
            sandbox_id = %ctx.sandbox_id,
            "windows uvm supervisor exiting silently: destroy() owns cleanup"
        );
        return;
    }

    // M12.3: the wall-clock arm is the only outcome this task can observe (the
    // HCS binding exposes no spontaneous-exit signal yet). `Graceful`/`Error`
    // termination detection arrives with the HCS `SystemExited` callback in
    // M12.4/M12.5.
    let reason = TerminationReason::WallClockExceeded;

    // Best-effort graceful poweroff — delegated to the privileged helper by
    // `vm_id` (mirrors `destroy()`; the daemon holds no HCS handle). Its
    // outcome decides only the harness image's release below: the row close
    // that follows a FAILED shutdown here is pre-existing and owed
    // (`owed/release-readiness/t7/11`), but the image's lock and ACE never
    // follow it.
    let stopped = ctx.helper.shutdown_uvm(ctx.vm_id).await.is_ok();

    // Walk-back of all per-sandbox state. Match destroy()'s cleanup order so the
    // post-condition is identical regardless of which path won.
    ctx.vm_attribution.write().await.remove(&ctx.vm_id);
    ctx.pending_nonces.write().await.remove(&ctx.sandbox_id);
    ctx.live_control_channels
        .write()
        .await
        .remove(&ctx.sandbox_id);
    let removed = ctx.active_vms.write().await.remove(&ctx.sandbox_id);
    super::native_windows_vm::settle_harness_image(
        removed.and_then(|mut active| active.take_harness_image()),
        stopped,
        &ctx.stranded_images,
        ctx.sandbox_id,
    );
    ctx.pending_credentials
        .write()
        .await
        .remove(&ctx.sandbox_id);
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
        // Documented sentinel: HCS doesn't surface a guest exit code to the host
        // (the same posture as the AVF twin).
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

/// Block until a terminal condition. M12.3 has exactly one arm — the wall-clock
/// cap. When `proxenos-hcs` grows an HCS `SystemExited` callback (M12.4/M12.5),
/// add a `tokio::select!` racing that signal against this sleep, mirroring the
/// AVF twin's `state_poll_loop`.
async fn wait_for_terminal(wall_time: Duration) {
    tokio::time::sleep(wall_time).await;
}
