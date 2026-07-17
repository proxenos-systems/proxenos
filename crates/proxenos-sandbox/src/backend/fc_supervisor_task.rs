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
//!    [`tokio::process::Child`]: `destroy()` signals via `killpg` and
//!    this task's `wait()` collects the corpse, so no zombie outlives
//!    the sequence. The Child is spawned `kill_on_drop(false)` —
//!    S5's orphan-survival premise (a VMM must outlive a crashed
//!    daemon; reconcile owns that path), so an aborted/dropped task
//!    never takes the VM down implicitly.
//! 2. **The walk-back aborts the accept tasks.** The per-VM mux
//!    listeners are host-side `UnixListener`s that outlive the VMM
//!    (unlike AVF's in-VM socket device, whose accept loop errors out
//!    when the VM dies), so the supervisor must take the `ActiveVm`
//!    entry and abort its accept-loop tasks explicitly or they leak.
//!
//! VM-level OOM classification (`memory.events`) is byzantion/8.4's;
//! this task classifies wall-clock and spontaneous-exit only.

use crate::attribution::Attribution;
use crate::backend::control_channel::LiveControlChannel;
use crate::backend::gate::ExitGate;
use crate::sandbox::TerminationReason;
use crate::store::SandboxStore;
use proxenos_audit::{AuditLog, AuditLogExt};
use proxenos_proto::audit::SandboxUnexpectedTerminationPayload;
use proxenos_types::{SandboxId, UserId};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::Duration;
use time::OffsetDateTime;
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
    pub active_vms: Arc<RwLock<HashMap<SandboxId, super::firecracker::ActiveVm>>>,
    /// The per-sandbox socket dir (`<state_dir>/fc/<id>`), removed
    /// best-effort on supervisor-owned termination.
    pub sandbox_dir: PathBuf,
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
    tokio::spawn(run(ctx))
}

enum Outcome {
    /// Wall-clock budget exceeded; the supervisor killed the group.
    WallClock,
    /// The VMM exited on its own with this status.
    Exited(std::process::ExitStatus),
}

async fn run(mut ctx: Context) {
    let outcome = tokio::select! {
        status = ctx.child.wait() => match status {
            Ok(s) => Outcome::Exited(s),
            Err(e) => {
                // wait() on our own child failing is a daemon-side
                // defect, not a VM state; classify as backend error.
                tracing::warn!(
                    sandbox_id = %ctx.sandbox_id,
                    error = %e,
                    "firecracker supervisor: child.wait() failed"
                );
                Outcome::Exited(std::process::ExitStatus::default())
            }
        },
        _ = tokio::time::sleep(ctx.wall_time) => Outcome::WallClock,
    };

    if matches!(outcome, Outcome::WallClock) {
        ctx.gate
            .wall_clock_kill_started
            .store(true, Ordering::Release);
        super::firecracker::killpg_sigkill(ctx.pgid);
        // Reap the corpse so the kill leaves no zombie.
        let _ = ctx.child.wait().await;
    }

    let _cleanup_guard = ctx.gate.cleanup_in_progress.lock().await;

    // If destroy() already claimed cleanup, exit silently — the child
    // is reaped (wait() above returned), which was this task's last
    // responsibility.
    if ctx.gate.destroy_owns_cleanup.load(Ordering::Acquire) {
        tracing::debug!(
            sandbox_id = %ctx.sandbox_id,
            "firecracker supervisor exiting silently: destroy() owns cleanup"
        );
        return;
    }

    let (reason, exit_code) = match outcome {
        Outcome::WallClock => (TerminationReason::WallClockExceeded, -1),
        Outcome::Exited(status) => {
            let code = status.code().unwrap_or(-1);
            if status.success() {
                (TerminationReason::Graceful, 0)
            } else {
                (
                    TerminationReason::BackendError(format!("firecracker exited: {status}")),
                    code,
                )
            }
        }
    };

    // Walk-back of all per-sandbox state, matching destroy()'s order.
    // Taking the ActiveVm entry aborts the accept-loop tasks — the
    // host-side mux listeners outlive the VMM and never error out on
    // their own (module doc, difference 2). The entry's own
    // `supervisor` handle is this task; dropping it here merely
    // detaches a finishing task.
    if let Some(active) = ctx.active_vms.write().await.remove(&ctx.sandbox_id) {
        active.abort_accept_tasks();
    }
    ctx.attribution.unregister_vsock(ctx.cid).await;
    ctx.pending_nonces.write().await.remove(&ctx.sandbox_id);
    ctx.live_control_channels
        .write()
        .await
        .remove(&ctx.sandbox_id);
    let _ = std::fs::remove_dir_all(&ctx.sandbox_dir);

    let when = OffsetDateTime::now_utc();
    let _ = ctx
        .store
        .mark_sandbox_terminated(ctx.sandbox_id, when, reason.clone())
        .await;

    let payload = SandboxUnexpectedTerminationPayload {
        sandbox_id: ctx.sandbox_id.to_string(),
        termination_reason: crate::codec::termination_reason_str(&reason).to_string(),
        exit_code,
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
