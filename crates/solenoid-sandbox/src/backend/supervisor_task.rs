//! Per-sandbox supervisor task: detects unexpected init exits, runs
//! cleanup, emits the corresponding audit.
//!
//! Each native sandbox spawns one supervisor task at create-time.
//! The task polls `/proc/<pid>` for liveness and on disappearance
//! does the cleanup work the explicit `destroy()` path would have
//! done — except for the audit kind: an unobserved exit fires
//! `sandbox.unexpected_termination`, while the `destroy()` path
//! signals the supervisor (via the shared `terminated` flag) that
//! the cleanup is *expected* and should *not* re-emit an audit.
//!
//! Milestone 4.4a uses /proc-polling. 4.4b can swap in a pidfd-based
//! tokio readiness path for tighter latency; the public surface
//! ([`spawn`]) stays the same.

use crate::attribution::Attribution;
use crate::sandbox::TerminationReason;
use crate::store::SandboxStore;
use solenoid_audit::AuditLog;
use solenoid_proto::audit::SandboxUnexpectedTerminationPayload;
use solenoid_types::SandboxId;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;
use time::OffsetDateTime;
use tokio::time::sleep;

/// Shared state between [`spawn`]'s task and the backend's
/// `destroy()` path. The `terminated` flag is set by `destroy()`
/// before it kills the container; the supervisor task checks it
/// when it observes the init exit and skips the
/// `unexpected_termination` emission if `destroy()` is responsible.
#[derive(Debug, Default)]
pub struct ExitGate {
    /// `true` once `destroy()` has decided this sandbox is going
    /// down. The supervisor task observes the flag on exit and
    /// becomes a no-op.
    pub terminated: AtomicBool,
}

/// Inputs the supervisor task needs to do its cleanup. Bundled
/// into a struct because [`spawn`]'s argument list would otherwise
/// trip clippy's `too_many_arguments` lint, and the bundling makes
/// the call site at the backend more readable too.
pub struct SupervisorContext {
    /// Sandbox ID the task is responsible for.
    pub sandbox_id: SandboxId,
    /// PID of the container's init process; the task polls
    /// `/proc/<pid>` for absence to detect exit.
    pub init_pid: i32,
    /// `${state_dir}/sandboxes/<id>` — removed at exit.
    pub bundle_path: PathBuf,
    /// Coordination flag: `destroy()` flips it before killing
    /// the container so the task knows the exit is expected.
    pub gate: Arc<ExitGate>,
    /// Store for `mark_sandbox_terminated`.
    pub store: Arc<SandboxStore>,
    /// Audit log for `sandbox.unexpected_termination`.
    pub audit: Arc<dyn AuditLog>,
    /// PID-attribution map; the PID is unregistered on exit.
    pub attribution: Arc<Attribution>,
    /// Actor (typically the sandbox's owning user) recorded on
    /// the `sandbox.unexpected_termination` audit entry.
    pub actor_user: solenoid_types::UserId,
}

impl std::fmt::Debug for SupervisorContext {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SupervisorContext")
            .field("sandbox_id", &self.sandbox_id)
            .field("init_pid", &self.init_pid)
            .field("bundle_path", &self.bundle_path)
            .finish_non_exhaustive()
    }
}

/// Spawn the per-sandbox supervisor task. Returns immediately;
/// the task lives until the container's init process exits.
///
/// The task takes ownership of nothing — every dependency is an
/// `Arc` clone — so the backend can drop its handle on the task
/// without affecting the task's run-to-completion.
pub fn spawn(ctx: SupervisorContext) {
    tokio::spawn(async move {
        // Poll /proc/<pid> for liveness. 100ms is fine for v1
        // (test-suite latency tolerance is much higher); the pidfd
        // upgrade in 4.4b will tighten this.
        let proc_path = PathBuf::from(format!("/proc/{}", ctx.init_pid));
        loop {
            if !proc_path.exists() {
                break;
            }
            sleep(Duration::from_millis(100)).await;
        }

        if ctx.gate.terminated.load(Ordering::Acquire) {
            // destroy() owns the cleanup + audit; we exit silently.
            return;
        }

        // Unobserved exit. Mark terminated, unregister PID,
        // best-effort cleanup, emit audit. We cannot determine the
        // exact reason from /proc-polling alone; 4.4b will read
        // exit code + cgroup OOM counter via libcontainer to
        // populate this richly. For 4.4a we record `Graceful`
        // (which means "init exited without our intervention" —
        // accurate for the entrypoint stub or a one-shot /bin/true).
        let reason = TerminationReason::Graceful;
        let when = OffsetDateTime::now_utc();
        let _ = ctx
            .store
            .mark_sandbox_terminated(ctx.sandbox_id, when, reason.clone())
            .await;
        ctx.attribution.unregister_pid(ctx.init_pid).await;

        let payload = SandboxUnexpectedTerminationPayload {
            sandbox_id: ctx.sandbox_id.to_string(),
            termination_reason: crate::codec::termination_reason_str(&reason).to_string(),
            exit_code: 0,
        };
        let event = solenoid_audit::build_event(payload, Some(ctx.actor_user), None, None, None);
        let _ = ctx.audit.append(event).await;

        // Bundle cleanup. Best-effort; on failure the next
        // reconciliation pass (4.4d) will clean it up.
        let _ = std::fs::remove_dir_all(&ctx.bundle_path);
    });
}
