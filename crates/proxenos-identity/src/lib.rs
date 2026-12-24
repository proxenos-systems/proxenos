// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! Users, sessions, and authentication methods.
//!
//! Exposes the [`IdentityStore`] trait and its SQLite implementation
//! [`SqliteIdentityStore`]. The store depends on an [`proxenos_audit::AuditLog`]
//! and emits `user.created`, `session.opened`, and `session.closed` audit
//! events on the corresponding operations. Event payloads are encoded via
//! the typed [`proxenos_audit::build_event`] helper so the wire form can't
//! drift from the registered `// AUDITED` kind.

#![deny(missing_docs)]

mod sqlite;

pub use sqlite::SqliteIdentityStore;

use async_trait::async_trait;
use proxenos_types::{SandboxId, SessionId, UserId};
use time::OffsetDateTime;
use uuid::Uuid;

/// A user. Identifiers are UUID v4; `created_at` is RFC 3339 UTC.
#[derive(Debug, Clone)]
pub struct User {
    /// Stable identifier (UUID v4).
    pub id: UserId,
    /// Short human-readable login name. Unique per [`UserStatus::Active`]
    /// row in `users.handle`.
    pub handle: String,
    /// Free-form display name; for `LocalOs` users, derived from the
    /// first comma-separated segment of the OS GECOS field, falling back
    /// to the username.
    pub display_name: String,
    /// Current lifecycle state of the user.
    pub status: UserStatus,
    /// Time the row was first inserted (RFC 3339 UTC).
    pub created_at: OffsetDateTime,
}

/// Lifecycle state of a [`User`] row.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UserStatus {
    /// User can authenticate and open sessions.
    Active,
    /// Existing data is preserved; new sessions are refused. v1 has no
    /// runtime path that produces this state, but the PRD reserves it.
    Suspended,
    /// Soft-deleted; the row is preserved for audit attribution but the
    /// user can no longer authenticate. Reserved; v1 does not delete users.
    Deleted,
}

/// Auth method variants. `#[non_exhaustive]` so future SSO / WebAuthn /
/// API-token variants can be added without breaking existing matches.
#[derive(Debug, Clone)]
#[non_exhaustive]
pub enum AuthMethod {
    /// Authentication via the local OS user identity (UID on Unix, SID on
    /// Windows). The only method v1 supports.
    LocalOs {
        /// String form of the OS-level identity: decimal UID on Unix,
        /// SID on Windows. Used as the canonical-JSON `parameters` value
        /// in the `auth_methods.UNIQUE(kind, parameters)` constraint.
        uid_or_sid: String,
    },
}

/// A persisted client session.
#[derive(Debug, Clone)]
pub struct Session {
    /// Stable session identifier (UUID v4).
    pub id: SessionId,
    /// User this session belongs to.
    pub user_id: UserId,
    /// `auth_methods.id` of the row that authenticated this session.
    pub auth_method_id: Uuid,
    /// Client-supplied product name (e.g. `"proxenos-test-client"`).
    pub client_name: String,
    /// Client-supplied version string.
    pub client_version: String,
    /// Client-supplied host string. Optional in practice; empty when
    /// the client doesn't set `HOSTNAME`.
    pub client_host: String,
    /// Populated by Phase 4 when the session originates inside a tracked
    /// sandbox. `None` from Phase 1 callers.
    pub sandbox_id: Option<SandboxId>,
    /// Time the session was opened (RFC 3339 UTC).
    pub opened_at: OffsetDateTime,
    /// Time at which subsequent operations should be refused as
    /// expired (RFC 3339 UTC). Default 24 h after `opened_at`.
    pub expires_at: OffsetDateTime,
    /// Set on graceful close; `None` while the session is live.
    pub closed_at: Option<OffsetDateTime>,
}

/// OS-level identity for a client process. Passed to
/// [`IdentityStore::get_or_create_local_user`].
#[derive(Debug, Clone)]
pub struct OsUserInfo {
    /// Decimal UID on Unix, SID on Windows.
    pub uid_or_sid: String,
    /// OS login name (e.g. `pw_name` on Unix).
    pub username: String,
    /// Free-form display name (e.g. GECOS first field).
    pub display_name: String,
}

/// Client metadata recorded when a session is opened.
#[derive(Debug, Clone)]
pub struct ClientInfo {
    /// Client product name.
    pub name: String,
    /// Client version string.
    pub version: String,
    /// Hostname the client identifies itself by; empty when unknown.
    pub host: String,
}

/// A row from `role_bindings`.
#[derive(Debug, Clone)]
pub struct RoleBinding {
    /// Binding identifier (UUID v4).
    pub id: Uuid,
    /// User this binding grants the role to.
    pub user_id: UserId,
    /// Role identifier string (e.g. `"owner"`).
    pub role_id: String,
    /// Namespace-path glob the role applies under. Default `"/**"`.
    pub scope: String,
    /// User that granted the binding, when known. `None` for the
    /// first-connection auto-grant.
    pub granted_by: Option<UserId>,
    /// Time the binding was created (RFC 3339 UTC).
    pub granted_at: OffsetDateTime,
    /// Optional expiry; `None` means the binding never expires.
    pub expires_at: Option<OffsetDateTime>,
}

/// Errors produced by this crate.
#[derive(Debug, thiserror::Error)]
pub enum IdentityError {
    /// No matching user row.
    #[error("user not found")]
    UserNotFound,
    /// No matching session row.
    #[error("session not found")]
    SessionNotFound,
    /// Session row exists but `expires_at` is in the past.
    #[error("session expired")]
    SessionExpired,
    /// `get_or_create_local_user` refuses to create a second user when
    /// the table already has an unrelated entry. The PRD mandates this
    /// behavior; the typed variant makes the refusal machine-readable.
    /// Also [`IdentityStore::local_user`]'s answer to an OS identity the store
    /// does not know, on an empty table too.
    #[error(
        "refusing to auto-create a user (no match for this OS user, and either the users table \
         is non-empty or this OS user may not create the owner)"
    )]
    AutoCreateRefused,
    /// Underlying SQLite / sqlx failure.
    #[error("storage error: {0}")]
    Storage(#[from] sqlx::Error),
    /// An audit append failed during an identity operation. The
    /// underlying SQL state may still be committed (identity writes and
    /// audit writes are separate transactions); callers treating this as
    /// fatal should expect a possibly-consistent-but-unaudited mutation.
    #[error("audit log error: {0}")]
    Audit(#[from] proxenos_audit::AuditError),
}

/// Identity store trait. Implementations must persist users, sessions,
/// and auth methods, emit the correct audit events on mutating calls,
/// and be `Send + Sync`.
#[async_trait]
pub trait IdentityStore: Send + Sync {
    /// Look up the user matching `os_user`'s `LocalOs` identity, or
    /// create one when the `users` table is empty (the first
    /// connection's path, decided under the write lock so two first
    /// connections cannot both become owner). Returns
    /// [`IdentityError::AutoCreateRefused`] if the table already holds an
    /// unrelated user. Emits `user.created` on the
    /// creation path. Idempotent on subsequent calls with the same
    /// `os_user.uid_or_sid`.
    ///
    /// WHO may create the owner is the caller's decision, not the store's: the
    /// dispatch door calls this only for the daemon's own account, and
    /// [`Self::local_user`] for every other peer.
    async fn get_or_create_local_user(&self, os_user: OsUserInfo) -> Result<User, IdentityError>;
    /// Look up the user matching `os_user`'s `LocalOs` identity and never
    /// create one. A miss is [`IdentityError::AutoCreateRefused`], logged as
    /// `get_or_create_local_user`'s refusal is, on an empty table too.
    async fn local_user(&self, os_user: &OsUserInfo) -> Result<User, IdentityError>;
    /// Open a session for `user`. Writes the row, emits `session.opened`,
    /// and returns the persisted [`Session`].
    async fn open_session(&self, user: &User, client: ClientInfo)
    -> Result<Session, IdentityError>;
    /// Mark the session closed with `reason` and emit `session.closed`.
    /// Idempotent: calling on an already-closed session is a no-op.
    async fn close_session(&self, session_id: SessionId, reason: &str)
    -> Result<(), IdentityError>;
    /// Fetch the session by id; `Ok(None)` when the row does not exist.
    /// Does not check `expires_at`; the caller decides what to do with
    /// an expired-but-still-present row.
    async fn get_session(&self, session_id: SessionId) -> Result<Option<Session>, IdentityError>;
    /// List every active role binding for `user_id`, ordered by
    /// `granted_at`.
    async fn list_role_bindings(&self, user_id: UserId) -> Result<Vec<RoleBinding>, IdentityError>;
    /// The seat's sole owner, or `None` when the `users` table holds zero rows
    /// **or more than one**. Read-only: it never creates, never audits, and
    /// never refuses — an unownable seat is a state its caller reports, not an
    /// error (gortyn/1.1).
    ///
    /// The grant plane is the caller that needs one. A factor grant names a
    /// human `subject_user`, and the enforcement points that must resolve it —
    /// the inference endpoint's host listener above all — run with no session
    /// and therefore no `user` to read it from.
    ///
    /// **Why this and not `get_or_create_local_user`.** The obvious shortcut is
    /// to resolve the daemon's own uid through the create path at startup, and
    /// it is a trap: on a root-run daemon that call lands FIRST and creates the
    /// row for `root`, after which the real operator's first connection hits
    /// [`IdentityError::AutoCreateRefused`] forever. Auto-create is a
    /// first-connection path and must stay one; a reader must not be able to
    /// claim the single-user slot as a side effect of reading it.
    ///
    /// Returning `None` on two-or-more is deliberate rather than
    /// "first by rowid". v1 is single-user by construction — auto-create
    /// refuses a second — so a populated multi-row table means an assumption
    /// this method rests on has already broken, and picking one of them would
    /// silently bind every grant on the seat to whichever row sorted first.
    /// Fail closed and let the caller say so.
    async fn seat_user(&self) -> Result<Option<User>, IdentityError>;
}
