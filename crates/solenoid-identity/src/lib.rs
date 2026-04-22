//! Users, sessions, and authentication methods.
//!
//! Exposes the [`IdentityStore`] trait and its SQLite implementation
//! [`SqliteIdentityStore`]. The store depends on an [`solenoid_audit::AuditLog`]
//! and emits `user.created`, `session.opened`, and `session.closed` audit
//! events on the corresponding operations. Event payloads are encoded via
//! the typed [`solenoid_audit::build_event`] helper so the wire form can't
//! drift from the registered `// AUDITED` kind.

mod sqlite;

pub use sqlite::SqliteIdentityStore;

use async_trait::async_trait;
use solenoid_types::{SandboxId, SessionId, UserId};
use time::OffsetDateTime;
use uuid::Uuid;

/// A user. Identifiers are UUID v4; `created_at` is RFC 3339 UTC.
#[derive(Debug, Clone)]
pub struct User {
    pub id: UserId,
    pub handle: String,
    pub display_name: String,
    pub status: UserStatus,
    pub created_at: OffsetDateTime,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UserStatus {
    Active,
    Suspended,
    Deleted,
}

/// Auth method variants. `#[non_exhaustive]` so future SSO / WebAuthn /
/// API-token variants can be added without breaking existing matches.
#[derive(Debug, Clone)]
#[non_exhaustive]
pub enum AuthMethod {
    /// Authentication via the local OS user identity (UID on Unix, SID on
    /// Windows). The only method v1 supports.
    LocalOs { uid_or_sid: String },
}

/// A persisted client session.
#[derive(Debug, Clone)]
pub struct Session {
    pub id: SessionId,
    pub user_id: UserId,
    pub auth_method_id: Uuid,
    pub client_name: String,
    pub client_version: String,
    pub client_host: String,
    /// Populated by Phase 4 when the session originates inside a tracked
    /// sandbox. `None` from Phase 1 callers.
    pub sandbox_id: Option<SandboxId>,
    pub opened_at: OffsetDateTime,
    pub expires_at: OffsetDateTime,
    pub closed_at: Option<OffsetDateTime>,
}

/// OS-level identity for a client process. Passed to
/// [`IdentityStore::get_or_create_local_user`].
#[derive(Debug, Clone)]
pub struct OsUserInfo {
    pub uid_or_sid: String,
    pub username: String,
    pub display_name: String,
}

/// Client metadata recorded when a session is opened.
#[derive(Debug, Clone)]
pub struct ClientInfo {
    pub name: String,
    pub version: String,
    pub host: String,
}

/// A row from `role_bindings`.
#[derive(Debug, Clone)]
pub struct RoleBinding {
    pub id: Uuid,
    pub user_id: UserId,
    pub role_id: String,
    pub scope: String,
    pub granted_by: Option<UserId>,
    pub granted_at: OffsetDateTime,
    pub expires_at: Option<OffsetDateTime>,
}

/// Errors produced by this crate.
#[derive(Debug, thiserror::Error)]
pub enum IdentityError {
    #[error("user not found")]
    UserNotFound,
    #[error("session not found")]
    SessionNotFound,
    #[error("session expired")]
    SessionExpired,
    /// `get_or_create_local_user` refuses to create a second user when
    /// the table already has an unrelated entry. The PRD mandates this
    /// behavior; the typed variant makes the refusal machine-readable.
    #[error(
        "refusing to auto-create a second user (users table non-empty, no match for this OS user)"
    )]
    AutoCreateRefused,
    #[error("storage error: {0}")]
    Storage(#[from] sqlx::Error),
    /// An audit append failed during an identity operation. The
    /// underlying SQL state may still be committed (identity writes and
    /// audit writes are separate transactions); callers treating this as
    /// fatal should expect a possibly-consistent-but-unaudited mutation.
    #[error("audit log error: {0}")]
    Audit(#[from] solenoid_audit::AuditError),
}

/// Identity store trait. Implementations must persist users, sessions,
/// and auth methods, emit the correct audit events on mutating calls,
/// and be `Send + Sync`.
#[async_trait]
pub trait IdentityStore: Send + Sync {
    async fn get_or_create_local_user(&self, os_user: OsUserInfo) -> Result<User, IdentityError>;
    async fn open_session(&self, user: &User, client: ClientInfo)
    -> Result<Session, IdentityError>;
    async fn close_session(&self, session_id: SessionId, reason: &str)
    -> Result<(), IdentityError>;
    async fn get_session(&self, session_id: SessionId) -> Result<Option<Session>, IdentityError>;
    async fn list_role_bindings(&self, user_id: UserId) -> Result<Vec<RoleBinding>, IdentityError>;
}
