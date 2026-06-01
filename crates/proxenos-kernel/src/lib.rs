//! Kernel wiring layer: holds the identity and audit subsystems, and
//! drives the per-connection IPC state machine.
//!
//! Phase 1.6 introduces this crate: the daemon binary owns the
//! `proxenos_store::Store` directly and constructs a [`Kernel`]
//! around the identity and audit handles. Each accepted IPC connection
//! is handed to [`handle_connection`], which runs the OpenSession →
//! request loop → CloseSession lifecycle and returns when the client
//! disconnects, the session is closed, or the supplied
//! [`tokio_util::sync::CancellationToken`] fires.
#![deny(unsafe_code)]
#![deny(missing_docs)]

pub mod control;
mod dispatch;
mod error;
pub mod error_codes;

pub use dispatch::handle_connection;
pub use error::KernelError;

use proxenos_audit::AuditLog;
use proxenos_capabilities::CapabilityEngine;
use proxenos_credentials::Broker;
use proxenos_identity::IdentityStore;
use proxenos_sandbox::SandboxRegistry;
use proxenos_sandbox::supervisor::SandboxSupervisor;
use std::sync::Arc;

/// Shared state for every per-connection task.
///
/// `daemon_version` is `&'static str` because callers populate it from
/// `env!("CARGO_PKG_VERSION")` at the binary entry point.
pub struct Kernel {
    /// Identity store (users, sessions, role bindings).
    pub identity: Arc<dyn IdentityStore>,
    /// Hash-chained audit log.
    pub audit: Arc<dyn AuditLog>,
    /// Capability engine. Wraps the audit log internally for its
    /// own lifecycle audits; the dispatch layer uses it to
    /// instantiate session-bound capabilities at open and to revoke
    /// them at close.
    pub capabilities: Arc<dyn CapabilityEngine>,
    /// Credential broker (Phase 3 / workspace 0.0.2 onward). The
    /// dispatch layer's `cred_*` and `handle_*` arms delegate here.
    /// Wired through the kernel even where Phase 3 has no syscall
    /// consumer yet — the orchestration-layer addendum's
    /// "additive-not-refactor" forward-compat rule.
    pub broker: Arc<dyn Broker>,
    /// Sandbox supervisor (Phase 4 / 4.4c-1 onward). `None` on
    /// platforms without a native sandbox backend (currently
    /// macOS, where 4.5 will land AVF). The dispatch layer's
    /// first-frame branch hands `SandboxControlHello` connections
    /// here for nonce verification + handshake completion.
    pub sandbox_supervisor: Option<Arc<dyn SandboxSupervisor>>,
    /// Sandbox registry (Phase 4 / 4.7 onward). The single supervisor
    /// surface for sandbox create/exec/signal/destroy/list and peer
    /// attribution. `None` on platforms without a native backend
    /// (same condition as `sandbox_supervisor`). Wired through the
    /// kernel ahead of its consumer — the sandbox-management IPC RPCs
    /// land at 4.8 — per the "additive-not-refactor" forward-compat
    /// rule the broker already follows.
    pub sandbox_registry: Option<Arc<dyn SandboxRegistry>>,
    /// Daemon build version, returned in `PingResponse.daemon_version`.
    pub daemon_version: &'static str,
}

impl Kernel {
    /// Construct a new kernel.
    pub fn new(
        identity: Arc<dyn IdentityStore>,
        audit: Arc<dyn AuditLog>,
        capabilities: Arc<dyn CapabilityEngine>,
        broker: Arc<dyn Broker>,
        sandbox_supervisor: Option<Arc<dyn SandboxSupervisor>>,
        sandbox_registry: Option<Arc<dyn SandboxRegistry>>,
        daemon_version: &'static str,
    ) -> Self {
        Self {
            identity,
            audit,
            capabilities,
            broker,
            sandbox_supervisor,
            sandbox_registry,
            daemon_version,
        }
    }
}
