// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! Error types for the credential broker and its storage backends.

use proxenos_capabilities::CredentialOperation;
use proxenos_types::TaskId;

/// Top-level error type returned by [`Broker`] operations and store
/// methods. Maps onto Phase 1's wire error codes per
/// `dispatch.rs::map_credential_error_to_wire` (added in milestone
/// 3.8).
///
/// [`Broker`]: crate
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum CredentialError {
    /// No credential row matches the supplied id.
    #[error("credential not found")]
    NotFound,
    /// The credential exists but has been revoked.
    #[error("credential revoked")]
    Revoked,
    /// No handle row matches the supplied id.
    #[error("handle not found")]
    HandleNotFound,
    /// The handle exists but has expired (`expires_at` in the past).
    #[error("handle expired")]
    HandleExpired,
    /// The handle has been revoked.
    #[error("handle revoked")]
    HandleRevoked,
    /// The handle's `use_count` already equals its `use_count_limit`.
    #[error("handle use limit exceeded")]
    HandleUseLimitExceeded,
    /// The handle is bound to a task other than the calling task, or
    /// to a session, or vice versa.
    #[error("handle binding mismatch: handle bound to task {bound:?}, caller task {caller:?}")]
    HandleBindingMismatch {
        /// Task the handle was bound to (or `None` if session-bound).
        bound: Option<TaskId>,
        /// Task the caller claims to be (or `None` if session-call).
        caller: Option<TaskId>,
    },
    /// The requested operation is not in the handle's
    /// `allowed_operations` set.
    #[error("operation {0:?} not permitted by handle")]
    OperationNotPermitted(CredentialOperation),
    /// The capability that authorized this handle has been revoked or
    /// expired since issuance. Caught on the post-issuance
    /// re-validation in `use_handle`.
    #[error("authorizing capability revoked or expired")]
    AuthorizingCapabilityInvalid,
    /// A unique-constraint violation on enrollment (typically the
    /// `(owner_user, provider, label)` UNIQUE).
    #[error("a credential with this label already exists for this provider")]
    DuplicateLabel,
    /// The supplied [`CapabilityCheckPass`] does not authorize the
    /// requested operation (wrong grant kind, wrong credential id,
    /// etc.).
    ///
    /// [`CapabilityCheckPass`]: proxenos_capabilities::CapabilityCheckPass
    #[error("not authorized")]
    NotAuthorized,
    /// Caller-supplied input violated a structural invariant (e.g.,
    /// both `granted_to_session` and `granted_to_task` set). The
    /// inner string names the specific violation for the audit log.
    #[error("invalid input: {0}")]
    InvalidInput(&'static str),
    /// The storage backend returned an error.
    #[error("backend error: {0}")]
    Backend(#[from] BackendError),
    /// Audit log append failed. Should be exceedingly rare.
    #[error("audit append failed: {0}")]
    AuditWrite(#[from] proxenos_audit::AuditError),
    /// Underlying SQLite error.
    #[error("storage error: {0}")]
    Storage(#[from] sqlx::Error),
}

/// Error returned by a [`StorageBackend`](crate::backend::StorageBackend)
/// implementation. The broker maps this onto [`CredentialError`] for
/// callers.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum BackendError {
    /// The backend has no entry for the supplied reference.
    #[error("backend entry not found")]
    NotFound,
    /// The backend is reachable but refused the operation
    /// (e.g., macOS Keychain refused due to ACL; Secret Service
    /// session is locked).
    #[error("permission denied")]
    PermissionDenied,
    /// The backend is unreachable (e.g., Secret Service not running,
    /// macOS Keychain inaccessible). Maps to wire `unavailable`.
    #[error("backend unavailable: {0}")]
    Unavailable(String),
    /// Catch-all for unexpected backend errors. The string carries
    /// the platform error verbatim.
    #[error("backend error: {0}")]
    Other(String),
}
