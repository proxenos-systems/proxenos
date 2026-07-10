// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! Credential broker: secrets at rest in OS-protected storage; opaque
//! handles in agent memory; capability-gated access; audit on every use.
//!
//! From Phase 3 onward the broker is the *only* place secret bytes
//! live in this codebase outside the OS keychain. Agents and tasks
//! receive [`HandleId`] values, never [`Secret`] values; the broker
//! attaches the secret to outbound operations at the moment of use
//! and zeroizes it immediately after.
//!
//! # Crate layout
//!
//! - [`secret`] — [`Secret`], the redaction-aware wrapper around an
//!   in-memory secret. Four `compile_fail` doctests on the type
//!   enforce that no `Display`, `Serialize`, or `PartialEq` impls
//!   exist and the inner field is private.
//! - [`error`] — [`CredentialError`] and [`BackendError`].
//! - [`backend`] — the [`StorageBackend`](backend::StorageBackend)
//!   trait and its production (`KeyringBackend`, milestone 3.3) and
//!   test (`MemoryBackend`, milestone 3.2) implementations.
//! - [`resolver`] — [`CredentialResolver`] + [`ResolveConsumer`]
//!   (v1.0/phase-5): the daemon-internal resolve-and-cache layer over
//!   [`Broker::resolve_for_daemon`] for consumers (the backend probe)
//!   that act on operator-bound configuration rather than through a
//!   session or handle.
//! - Future milestones: `store` (3.4), `broker` + `audit` (3.5–3.6),
//!   `reconcile` (3.7), `doctor` (3.8).
//!
//! # Forward-compat (orchestration-layer addendum)
//!
//! Per the orchestration-addendum carry-overs, [`CredentialKind`] is
//! `#[non_exhaustive]` and code outside this crate should not match
//! on it exhaustively. The broker dependency is wired through the
//! kernel from milestone 3.8 onward even though Phase 3 has no
//! syscall layer that consumes it; later phases drop in real
//! syscalls additively.

#![deny(missing_docs)]
#![deny(missing_debug_implementations)]

pub mod backend;
pub mod broker;
pub mod error;
pub mod resolver;
pub mod secret;
pub mod store;

pub use broker::{Broker, BrokerImpl, ReconcileReport};
pub use error::{BackendError, CredentialError};
pub use resolver::{CredentialResolver, ResolveConsumer};
pub use secret::Secret;
pub use store::{
    BackendRef, CredentialStore, credential_kind_from_str, credential_kind_str, operation_from_str,
    operation_str,
};

// Re-export the operation enum from proxenos-capabilities so consumers
// of proxenos-credentials don't need a direct dep on the capability
// crate just to name an operation kind. The enum is `#[non_exhaustive]`
// in proxenos-capabilities; that property is preserved across the
// re-export.
pub use proxenos_capabilities::CredentialOperation;

use proxenos_types::{CapabilityId, CredentialId, HandleId, SessionId, TaskId, UserId};
use time::OffsetDateTime;

/// Persisted credential metadata. Does **not** contain secret bytes —
/// the secret lives in the storage backend (OS keychain on
/// production, in-memory map in tests) addressed by an opaque
/// reference.
#[derive(Debug, Clone)]
pub struct Credential {
    /// Stable identifier; the only handle external code holds.
    pub id: CredentialId,
    /// User that owns the credential. Credentials never cross users.
    pub owner_user: UserId,
    /// Free-form provider tag (`"github"`, `"gitlab"`, `"npm"`,
    /// `"aws"`, `"ssh"`, `"generic"`, etc.). Stored as a string;
    /// typed in callers but persisted opaquely.
    pub provider: String,
    /// Coarse-grained kind for routing the secret bytes to the right
    /// handler (e.g., bearer-token vs. SSH private key).
    pub kind: CredentialKind,
    /// Human-readable label, unique per `(owner_user, provider)`.
    pub label: String,
    /// Provider-specific scope strings (OAuth scopes, SSH key
    /// comments, etc.). Persisted as a JSON array.
    pub scopes: Vec<String>,
    /// When the row was created.
    pub created_at: OffsetDateTime,
    /// Last time a handle pointing at this credential successfully
    /// fetched the secret. Updated by the broker on each successful
    /// `use_handle`.
    pub last_used_at: Option<OffsetDateTime>,
    /// Optional expiry; the broker emits a warning audit event when
    /// the credential approaches it.
    pub expires_at: Option<OffsetDateTime>,
    /// Set when the credential has been revoked.
    pub revoked_at: Option<OffsetDateTime>,
    /// Reason recorded at revocation time.
    pub revoke_reason: Option<String>,
}

/// Coarse-grained discriminator for [`Credential`]. Stored as a TEXT
/// column. `#[non_exhaustive]` so future phases can add variants
/// (cloud-provider key pairs, GPG keys, etc.) without breaking
/// downstream consumers.
///
/// Per the orchestration-layer addendum, code outside this crate
/// should not match exhaustively on this enum. The non-exhaustive
/// attribute enforces that at the type-system level.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum CredentialKind {
    /// Bearer-style API key.
    ApiKey,
    /// OAuth access token (with optional refresh token).
    OAuthToken,
    /// SSH private key (binary, may not be UTF-8).
    SshPrivateKey,
    /// Username + password tuple, encoded as a single secret blob
    /// per the PRD (callers can adopt their own scheme; the broker
    /// treats it as opaque).
    UsernamePassword,
    /// Catch-all when none of the above fit.
    Generic,
}

/// A handle granting a task or session use of a credential without
/// ever seeing the secret. Issued by the broker, validated on every
/// `use_handle`. Persisted in `credential_handles`.
#[derive(Debug, Clone)]
pub struct CredentialHandle {
    /// Stable identifier. Opaque to agents.
    pub id: HandleId,
    /// Credential the handle points at.
    pub credential_id: CredentialId,
    /// Capability whose check authorized the issuance. Re-validated
    /// on every `use_handle` call (catches post-issuance revocation
    /// of the underlying `CredentialUse` capability).
    pub authorizing_capability: CapabilityId,
    /// Session this handle was granted to, if any. Mutually exclusive
    /// with `granted_to_task` at the schema level (CHECK constraint).
    pub granted_to_session: Option<SessionId>,
    /// Task this handle was granted to, if any. Mutually exclusive
    /// with `granted_to_session`.
    pub granted_to_task: Option<TaskId>,
    /// Session that issued the handle (the IPC session that called
    /// `IssueHandle`).
    pub granted_by_session: SessionId,
    /// Set of [`CredentialOperation`] kinds the handle authorizes.
    /// `use_handle` rejects operations not in this set.
    pub allowed_operations: Vec<CredentialOperation>,
    /// Optional cap on number of uses; `None` for unlimited.
    pub use_count_limit: Option<u32>,
    /// Number of times the handle has been used so far. Incremented
    /// atomically in the database via a conditional `UPDATE`.
    pub use_count: u32,
    /// When the handle was issued.
    pub granted_at: OffsetDateTime,
    /// When the handle expires (TTL from `granted_at` recorded by
    /// the broker).
    pub expires_at: OffsetDateTime,
    /// Set when the handle has been revoked.
    pub revoked_at: Option<OffsetDateTime>,
    /// Reason recorded at revocation time.
    pub revoke_reason: Option<String>,
}
