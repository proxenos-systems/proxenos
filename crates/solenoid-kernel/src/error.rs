//! Errors produced by the kernel's per-connection dispatch.

use solenoid_audit::AuditError;
use solenoid_capabilities::CapabilityError;
use solenoid_identity::IdentityError;
use solenoid_ipc::IpcError;

/// Errors observed while servicing a connection.
///
/// Wire-protocol error code strings (the `code` field of
/// `solenoid_proto::ipc::Error`) are picked at the dispatch site from
/// [`crate::error_codes`]; this enum is the internal Rust error and is
/// not part of the wire-format invariant.
#[derive(Debug, thiserror::Error)]
pub enum KernelError {
    /// Transport-level failure (decode, frame too large, peer closed,
    /// underlying I/O).
    #[error("ipc error: {0}")]
    Ipc(#[from] IpcError),

    /// Identity store rejected the operation.
    #[error("identity error: {0}")]
    Identity(#[from] IdentityError),

    /// Audit append or query failed.
    #[error("audit error: {0}")]
    Audit(#[from] AuditError),

    /// Capability engine returned an error.
    #[error("capability error: {0}")]
    Capability(#[from] CapabilityError),
}
