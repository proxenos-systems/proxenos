//! Kernel wiring layer: holds the identity and audit subsystems, and
//! drives the per-connection IPC state machine.
//!
//! Phase 1.6 introduces this crate: the daemon binary owns the
//! `solenoid_store::Store` directly and constructs a [`Kernel`]
//! around the identity and audit handles. Each accepted IPC connection
//! is handed to [`handle_connection`], which runs the OpenSession →
//! request loop → CloseSession lifecycle and returns when the client
//! disconnects, the session is closed, or the supplied
//! [`tokio_util::sync::CancellationToken`] fires.
#![deny(unsafe_code)]
#![deny(missing_docs)]

mod dispatch;
mod error;
pub mod error_codes;

pub use dispatch::handle_connection;
pub use error::KernelError;

use solenoid_audit::AuditLog;
use solenoid_capabilities::CapabilityEngine;
use solenoid_identity::IdentityStore;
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
    /// Capability engine (Phase 2 onward). Wraps the audit log internally
    /// for its own lifecycle audits; the dispatch layer uses it to
    /// instantiate session-bound capabilities at open and to revoke
    /// them at close.
    pub capabilities: Arc<dyn CapabilityEngine>,
    /// Daemon build version, returned in `PingResponse.daemon_version`.
    pub daemon_version: &'static str,
}

impl Kernel {
    /// Construct a new kernel.
    pub fn new(
        identity: Arc<dyn IdentityStore>,
        audit: Arc<dyn AuditLog>,
        capabilities: Arc<dyn CapabilityEngine>,
        daemon_version: &'static str,
    ) -> Self {
        Self {
            identity,
            audit,
            capabilities,
            daemon_version,
        }
    }
}
