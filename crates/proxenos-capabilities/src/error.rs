// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! Error type for the capability engine.

use thiserror::Error;

/// Errors produced by the capability engine.
#[derive(Debug, Error)]
pub enum CapabilityError {
    /// No capability exists with the requested id.
    #[error("capability not found")]
    NotFound,
    /// The capability has been explicitly revoked (or its parent has).
    #[error("capability revoked")]
    Revoked,
    /// The capability's `expires_at` has passed.
    #[error("capability expired")]
    Expired,
    /// The capability is bound to a different task or session than the
    /// caller.
    #[error("capability binding mismatch")]
    BindingMismatch,
    /// The requested grant is not a subset of the capability's grant.
    #[error("requested grant exceeds capability")]
    GrantExceeded,
    /// `attenuate` was called with a child grant that is not strictly
    /// weaker than the parent.
    #[error("attenuation failed: child is not strictly weaker than parent")]
    AttenuationOverreach,
    /// A constructor for a [`crate::policy::NetworkPolicy`],
    /// [`crate::policy::AllowedDestination`], or
    /// [`crate::policy::DnsHostPattern`] rejected its input as
    /// malformed. The reason string is a static, append-only
    /// discriminant; reviewers must not add new reason strings
    /// without recording them in the test suite.
    #[error("invalid network policy: {0}")]
    InvalidNetworkPolicy(&'static str),
    /// No template exists with the requested id.
    #[error("template not found")]
    TemplateNotFound,
    /// The caller is not authorized to perform the requested operation
    /// (e.g. issuing a capability without the `CapabilityIssue` grant).
    #[error("not authorized")]
    NotAuthorized,
    /// A binding configuration was rejected at insert time: both
    /// `bound_to_task` and `bound_to_session` were set, or neither was
    /// when one was required by the issue path. Distinct from
    /// [`CapabilityError::BindingMismatch`], which is for the *check*
    /// side.
    #[error("invalid binding: {0}")]
    InvalidBinding(&'static str),
    /// A stored row's `grant_payload` could not be decoded as
    /// `CapabilityGrantProto`. Indicates DB corruption or a schema
    /// drift bug — should never happen in a healthy daemon.
    #[error("grant payload decode error: {0}")]
    GrantDecode(#[from] prost::DecodeError),
    /// Underlying SQLite / sqlx error.
    #[error("storage error: {0}")]
    Storage(#[from] sqlx::Error),
    /// Audit-log write failed. Capability operations that mutate state
    /// (issue, attenuate, revoke) emit an audit entry; if that emission
    /// fails the operation is reported as failed even when the row write
    /// itself succeeded.
    #[error("audit write failed: {0}")]
    AuditWrite(#[from] proxenos_audit::AuditError),
}
