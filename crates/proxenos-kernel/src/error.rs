// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! Errors produced by the kernel's per-connection dispatch.

use proxenos_audit::AuditError;
use proxenos_capabilities::CapabilityError;
use proxenos_identity::IdentityError;
use proxenos_ipc::IpcError;

/// Errors observed while servicing a connection.
///
/// Wire-protocol error code strings (the `code` field of
/// `proxenos_proto::ipc::Error`) are picked at the dispatch site from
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
