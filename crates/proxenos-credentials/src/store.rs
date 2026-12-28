// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! SQLite-backed persistence for credentials and handles.
//!
//! `CredentialStore` is a thin wrapper around the shared
//! `proxenos_store::Store` pool — it holds no state of its own. The
//! broker (milestone 3.5) composes `CredentialStore` with a
//! `Box<dyn StorageBackend>`, an `Arc<dyn CapabilityEngine>`, and an
//! `Arc<dyn AuditLog>` to add semantics + audit-emission on top of
//! these row operations.
//!
//! Writes use `BEGIN IMMEDIATE` / `COMMIT` to take SQLite's reserved
//! lock atomically. Atomic `UPDATE ... WHERE` patterns drive the
//! handle use-count enforcement so a 10-task race against a
//! `use_count_limit = 5` handle yields exactly five successes.

use crate::error::CredentialError;
use crate::{Credential, CredentialHandle, CredentialKind, CredentialOperation};
use proxenos_types::{CapabilityId, CredentialId, HandleId, SessionId, TaskId, UserId};
use sqlx::SqlitePool;
use time::OffsetDateTime;
use uuid::Uuid;

const CRED_COLUMNS: &str = "id, owner_user, provider, kind, label, scopes, \
     backend_kind, backend_ref, created_at, last_used_at, \
     expires_at, revoked_at, revoke_reason";

const HANDLE_COLUMNS: &str = "id, credential_id, authorizing_capability, \
     granted_to_session, granted_to_task, granted_by_session, \
     allowed_operations, use_count_limit, use_count, \
     granted_at, expires_at, revoked_at, revoke_reason";

/// Internal store handle wrapping the shared SQLite pool. The broker
/// owns access; downstream callers should always go through the
/// broker, not the store, so capability and audit invariants hold.
pub struct CredentialStore {
    pool: SqlitePool,
}

impl std::fmt::Debug for CredentialStore {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("CredentialStore").finish_non_exhaustive()
    }
}

impl CredentialStore {
    /// Construct a new store over `pool`. The pool must come from
    /// `proxenos_store::Store::open`, which has already applied
    /// migration 0004.
    pub fn new(pool: SqlitePool) -> Self {
        Self { pool }
    }

    // ---- credential rows -----------------------------------------------------

    /// Insert a new credential metadata row. Caller is responsible for
    /// generating the `id` and for having already written the secret
    /// to the storage backend (the broker enforces the
    /// "backend-first, then metadata" ordering).
    pub async fn insert_credential(
        &self,
        cred: &Credential,
        backend_kind: &str,
        backend_ref: &str,
    ) -> Result<(), CredentialError> {
        let scopes = serde_json::to_string(&cred.scopes)
            .map_err(|_| CredentialError::InvalidInput("scopes JSON encoding failed"))?;

        sqlx::query(
            "INSERT INTO credentials (\
                id, owner_user, provider, kind, label, scopes, \
                backend_kind, backend_ref, created_at, last_used_at, \
                expires_at, revoked_at, revoke_reason) \
             VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
        )
        .bind(cred.id.0.to_string())
        .bind(cred.owner_user.0.to_string())
        .bind(&cred.provider)
        .bind(credential_kind_str(cred.kind))
        .bind(&cred.label)
        .bind(&scopes)
        .bind(backend_kind)
        .bind(backend_ref)
        .bind(format_ts(cred.created_at)?)
        .bind(cred.last_used_at.map(format_ts).transpose()?)
        .bind(cred.expires_at.map(format_ts).transpose()?)
        .bind(cred.revoked_at.map(format_ts).transpose()?)
        .bind(cred.revoke_reason.clone())
        .execute(&self.pool)
        .await
        .map_err(map_unique_violation)?;
        Ok(())
    }

    /// Fetch a credential by id. Returns `None` if the row does not
    /// exist (the broker maps this to [`CredentialError::NotFound`]).
    pub async fn get_credential(
        &self,
        id: CredentialId,
    ) -> Result<Option<(Credential, BackendRef)>, CredentialError> {
        let row: Option<CredentialRow> = sqlx::query_as::<_, CredentialRow>(sqlx::AssertSqlSafe(
            format!("SELECT {CRED_COLUMNS} FROM credentials WHERE id = ?"),
        ))
        .bind(id.0.to_string())
        .fetch_optional(&self.pool)
        .await?;
        row.map(CredentialRow::into_credential).transpose()
    }

    /// All non-revoked credentials owned by `user`.
    pub async fn list_credentials_for_user(
        &self,
        user: UserId,
    ) -> Result<Vec<Credential>, CredentialError> {
        let rows: Vec<CredentialRow> =
            sqlx::query_as::<_, CredentialRow>(sqlx::AssertSqlSafe(format!(
                "SELECT {CRED_COLUMNS} FROM credentials WHERE owner_user = ? AND revoked_at IS NULL"
            )))
            .bind(user.0.to_string())
            .fetch_all(&self.pool)
            .await?;
        rows.into_iter()
            .map(|r| r.into_credential().map(|(c, _)| c))
            .collect()
    }

    /// All credentials (including revoked) owned by `user`. Used by
    /// reconciliation and the `cred list` test-client subcommand
    /// when the caller asks for the full history.
    pub async fn list_all_credentials_for_user(
        &self,
        user: UserId,
    ) -> Result<Vec<Credential>, CredentialError> {
        let rows: Vec<CredentialRow> = sqlx::query_as::<_, CredentialRow>(sqlx::AssertSqlSafe(
            format!("SELECT {CRED_COLUMNS} FROM credentials WHERE owner_user = ?"),
        ))
        .bind(user.0.to_string())
        .fetch_all(&self.pool)
        .await?;
        rows.into_iter()
            .map(|r| r.into_credential().map(|(c, _)| c))
            .collect()
    }

    /// All credential rows that are not revoked. Reconciliation
    /// (3.7) uses this to walk every active credential and confirm
    /// the backend has a matching entry.
    pub async fn list_all_active_credentials(
        &self,
    ) -> Result<Vec<(Credential, BackendRef)>, CredentialError> {
        let rows: Vec<CredentialRow> = sqlx::query_as::<_, CredentialRow>(sqlx::AssertSqlSafe(
            format!("SELECT {CRED_COLUMNS} FROM credentials WHERE revoked_at IS NULL"),
        ))
        .fetch_all(&self.pool)
        .await?;
        rows.into_iter()
            .map(CredentialRow::into_credential)
            .collect()
    }

    /// Update `last_used_at` to the current time. Best-effort; called
    /// by the broker after a successful `use_handle`.
    pub async fn update_last_used(
        &self,
        id: CredentialId,
        at: OffsetDateTime,
    ) -> Result<(), CredentialError> {
        sqlx::query("UPDATE credentials SET last_used_at = ? WHERE id = ? AND revoked_at IS NULL")
            .bind(format_ts(at)?)
            .bind(id.0.to_string())
            .execute(&self.pool)
            .await?;
        Ok(())
    }

    /// Mark a credential revoked with a reason string. Idempotent —
    /// re-revoking a revoked credential is a no-op (the WHERE clause
    /// excludes already-revoked rows).
    pub async fn mark_credential_revoked(
        &self,
        id: CredentialId,
        at: OffsetDateTime,
        reason: &str,
    ) -> Result<(), CredentialError> {
        sqlx::query(
            "UPDATE credentials SET revoked_at = ?, revoke_reason = ? \
             WHERE id = ? AND revoked_at IS NULL",
        )
        .bind(format_ts(at)?)
        .bind(reason)
        .bind(id.0.to_string())
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    // ---- handle rows ---------------------------------------------------------

    /// Insert a new handle row. The broker fills in the row fields;
    /// this function persists them.
    pub async fn insert_handle(&self, handle: &CredentialHandle) -> Result<(), CredentialError> {
        validate_handle_binding(
            handle.granted_to_task.is_some(),
            handle.granted_to_session.is_some(),
        )?;
        let allowed = serde_json::to_string(
            &handle
                .allowed_operations
                .iter()
                .map(operation_str)
                .collect::<Vec<_>>(),
        )
        .map_err(|_| CredentialError::InvalidInput("allowed_operations JSON encoding failed"))?;

        sqlx::query(
            "INSERT INTO credential_handles (\
                id, credential_id, authorizing_capability, \
                granted_to_session, granted_to_task, granted_by_session, \
                allowed_operations, use_count_limit, use_count, \
                granted_at, expires_at, revoked_at, revoke_reason) \
             VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
        )
        .bind(handle.id.0.to_string())
        .bind(handle.credential_id.0.to_string())
        .bind(handle.authorizing_capability.0.to_string())
        .bind(handle.granted_to_session.map(|id| id.0.to_string()))
        .bind(handle.granted_to_task.map(|id| id.0.to_string()))
        .bind(handle.granted_by_session.0.to_string())
        .bind(&allowed)
        .bind(handle.use_count_limit.map(|n| n as i64))
        .bind(handle.use_count as i64)
        .bind(format_ts(handle.granted_at)?)
        .bind(format_ts(handle.expires_at)?)
        .bind(handle.revoked_at.map(format_ts).transpose()?)
        .bind(handle.revoke_reason.clone())
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    /// Fetch a handle by id.
    pub async fn get_handle(
        &self,
        id: HandleId,
    ) -> Result<Option<CredentialHandle>, CredentialError> {
        let row: Option<HandleRow> = sqlx::query_as::<_, HandleRow>(sqlx::AssertSqlSafe(format!(
            "SELECT {HANDLE_COLUMNS} FROM credential_handles WHERE id = ?"
        )))
        .bind(id.0.to_string())
        .fetch_optional(&self.pool)
        .await?;
        row.map(HandleRow::into_handle).transpose()
    }

    /// Mark a handle revoked. Idempotent.
    pub async fn mark_handle_revoked(
        &self,
        id: HandleId,
        at: OffsetDateTime,
        reason: &str,
    ) -> Result<(), CredentialError> {
        sqlx::query(
            "UPDATE credential_handles SET revoked_at = ?, revoke_reason = ? \
             WHERE id = ? AND revoked_at IS NULL",
        )
        .bind(format_ts(at)?)
        .bind(reason)
        .bind(id.0.to_string())
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    /// Atomically increment a handle's use count, asserting it stays
    /// within `use_count_limit` (or is unlimited). Returns
    /// `Ok(true)` if the increment landed; `Ok(false)` if it didn't
    /// (limit hit, handle revoked, or expired).
    ///
    /// The single conditional UPDATE is what gives the broker its
    /// "exactly N succeed under N parallel attempts" property without
    /// a per-handle mutex.
    pub async fn increment_handle_use_count(
        &self,
        id: HandleId,
        now: OffsetDateTime,
    ) -> Result<bool, CredentialError> {
        let now_str = format_ts(now)?;
        let result = sqlx::query(sqlx::AssertSqlSafe(format!(
            "UPDATE credential_handles \
             SET use_count = use_count + 1 \
             WHERE id = ? \
               AND revoked_at IS NULL \
               AND {} > {} \
               AND (use_count_limit IS NULL OR use_count < use_count_limit)",
            proxenos_store::time_sort_key("expires_at"),
            proxenos_store::time_sort_key("?"),
        )))
        .bind(id.0.to_string())
        .bind(now_str)
        .execute(&self.pool)
        .await?;
        Ok(result.rows_affected() > 0)
    }

    /// All handles bound to `task` (active and revoked).
    pub async fn list_handles_for_task(
        &self,
        task: TaskId,
    ) -> Result<Vec<CredentialHandle>, CredentialError> {
        let rows: Vec<HandleRow> = sqlx::query_as::<_, HandleRow>(sqlx::AssertSqlSafe(format!(
            "SELECT {HANDLE_COLUMNS} FROM credential_handles WHERE granted_to_task = ?"
        )))
        .bind(task.0.to_string())
        .fetch_all(&self.pool)
        .await?;
        rows.into_iter().map(HandleRow::into_handle).collect()
    }

    /// All handles bound to `session` (active and revoked).
    pub async fn list_handles_for_session(
        &self,
        session: SessionId,
    ) -> Result<Vec<CredentialHandle>, CredentialError> {
        let rows: Vec<HandleRow> = sqlx::query_as::<_, HandleRow>(sqlx::AssertSqlSafe(format!(
            "SELECT {HANDLE_COLUMNS} FROM credential_handles WHERE granted_to_session = ?"
        )))
        .bind(session.0.to_string())
        .fetch_all(&self.pool)
        .await?;
        rows.into_iter().map(HandleRow::into_handle).collect()
    }
}

/// Backend reference for a credential (the opaque string the
/// `StorageBackend` returned at enrollment time). Returned alongside
/// the metadata so the broker can fetch from the backend.
#[derive(Debug, Clone)]
pub struct BackendRef {
    /// Discriminator: `"keyring"` or `"memory"`.
    pub kind: String,
    /// Backend-specific reference; opaque to the broker.
    pub reference: String,
}

// =============================================================================
// kind <-> string mapping (append-only)
// =============================================================================

/// Stringify a [`CredentialKind`] for the `credentials.kind` column
/// and audit payloads. The mapping is append-only — once a variant
/// ships, its string never changes.
pub fn credential_kind_str(kind: CredentialKind) -> &'static str {
    match kind {
        CredentialKind::ApiKey => "api_key",
        CredentialKind::OAuthToken => "oauth_token",
        CredentialKind::SshPrivateKey => "ssh_private_key",
        CredentialKind::UsernamePassword => "username_password",
        CredentialKind::Generic => "generic",
    }
}

/// Inverse of [`credential_kind_str`]. Returns `None` if `s` is not
/// a recognized v1 string. Future-phase variants of `CredentialKind`
/// (the enum is `#[non_exhaustive]`) must extend this map in
/// lockstep with the enum.
pub fn credential_kind_from_str(s: &str) -> Option<CredentialKind> {
    Some(match s {
        "api_key" => CredentialKind::ApiKey,
        "oauth_token" => CredentialKind::OAuthToken,
        "ssh_private_key" => CredentialKind::SshPrivateKey,
        "username_password" => CredentialKind::UsernamePassword,
        "generic" => CredentialKind::Generic,
        _ => return None,
    })
}

/// Stringify a [`CredentialOperation`] for the
/// `credential_handles.allowed_operations` JSON array and audit
/// payloads. Append-only.
///
/// `EnvInject(String)` carries an env-var name; the string form is
/// `env_inject:<NAME>` so the round-trip is lossless. All other
/// variants are simple discriminants.
pub fn operation_str(op: &CredentialOperation) -> String {
    use CredentialOperation as O;
    match op {
        O::HttpAuthBearer => "http_auth_bearer".to_string(),
        O::HttpAuthBasic => "http_auth_basic".to_string(),
        O::GitHttpsAuth => "git_https_auth".to_string(),
        O::GitSshAuth => "git_ssh_auth".to_string(),
        O::EnvInject(name) => format!("env_inject:{name}"),
        O::McpServerStdio => "mcp_server_stdio".to_string(),
        O::Generic => "generic".to_string(),
        // CredentialOperation is #[non_exhaustive]; the explicit
        // catch-all keeps this function compiling if a future phase
        // adds a variant. At runtime, an unrecognized variant is
        // serialized as its Debug form to make the failure visible
        // in the audit log; in-tree code adds explicit arms in
        // lockstep.
        _ => format!("{op:?}"),
    }
}

/// Inverse of [`operation_str`]. Returns `None` if the input is
/// neither a known v1 discriminant nor an `env_inject:NAME` form.
pub fn operation_from_str(s: &str) -> Option<CredentialOperation> {
    use CredentialOperation as O;
    if let Some(name) = s.strip_prefix("env_inject:") {
        return Some(O::EnvInject(name.to_string()));
    }
    Some(match s {
        "http_auth_bearer" => O::HttpAuthBearer,
        "http_auth_basic" => O::HttpAuthBasic,
        "git_https_auth" => O::GitHttpsAuth,
        "git_ssh_auth" => O::GitSshAuth,
        "mcp_server_stdio" => O::McpServerStdio,
        "generic" => O::Generic,
        _ => return None,
    })
}

// =============================================================================
// Row → struct conversions
// =============================================================================

#[derive(sqlx::FromRow, Debug)]
struct CredentialRow {
    id: String,
    owner_user: String,
    provider: String,
    kind: String,
    label: String,
    scopes: String,
    backend_kind: String,
    backend_ref: String,
    created_at: String,
    last_used_at: Option<String>,
    expires_at: Option<String>,
    revoked_at: Option<String>,
    revoke_reason: Option<String>,
}

impl CredentialRow {
    fn into_credential(self) -> Result<(Credential, BackendRef), CredentialError> {
        let id = CredentialId(parse_uuid(&self.id, "credential id")?);
        let owner_user = UserId(parse_uuid(&self.owner_user, "credential owner_user")?);
        let kind = credential_kind_from_str(&self.kind).ok_or(CredentialError::InvalidInput(
            "credentials.kind unrecognized",
        ))?;
        let scopes: Vec<String> = serde_json::from_str(&self.scopes)
            .map_err(|_| CredentialError::InvalidInput("credentials.scopes invalid JSON"))?;
        let backend = BackendRef {
            kind: self.backend_kind,
            reference: self.backend_ref,
        };
        let cred = Credential {
            id,
            owner_user,
            provider: self.provider,
            kind,
            label: self.label,
            scopes,
            created_at: parse_ts(&self.created_at)?,
            last_used_at: self.last_used_at.as_deref().map(parse_ts).transpose()?,
            expires_at: self.expires_at.as_deref().map(parse_ts).transpose()?,
            revoked_at: self.revoked_at.as_deref().map(parse_ts).transpose()?,
            revoke_reason: self.revoke_reason,
        };
        Ok((cred, backend))
    }
}

#[derive(sqlx::FromRow, Debug)]
struct HandleRow {
    id: String,
    credential_id: String,
    authorizing_capability: String,
    granted_to_session: Option<String>,
    granted_to_task: Option<String>,
    granted_by_session: String,
    allowed_operations: String,
    use_count_limit: Option<i64>,
    use_count: i64,
    granted_at: String,
    expires_at: String,
    revoked_at: Option<String>,
    revoke_reason: Option<String>,
}

impl HandleRow {
    fn into_handle(self) -> Result<CredentialHandle, CredentialError> {
        let allowed_strs: Vec<String> =
            serde_json::from_str(&self.allowed_operations).map_err(|_| {
                CredentialError::InvalidInput("credential_handles.allowed_operations invalid JSON")
            })?;
        let allowed_operations: Vec<CredentialOperation> = allowed_strs
            .iter()
            .map(|s| {
                operation_from_str(s).ok_or(CredentialError::InvalidInput(
                    "allowed_operations contains unrecognized op",
                ))
            })
            .collect::<Result<_, _>>()?;

        Ok(CredentialHandle {
            id: HandleId(parse_uuid(&self.id, "handle id")?),
            credential_id: CredentialId(parse_uuid(&self.credential_id, "handle credential_id")?),
            authorizing_capability: CapabilityId(parse_uuid(
                &self.authorizing_capability,
                "handle authorizing_capability",
            )?),
            granted_to_session: self
                .granted_to_session
                .as_deref()
                .map(|s| parse_uuid(s, "handle granted_to_session"))
                .transpose()?
                .map(SessionId),
            granted_to_task: self
                .granted_to_task
                .as_deref()
                .map(|s| parse_uuid(s, "handle granted_to_task"))
                .transpose()?
                .map(TaskId),
            granted_by_session: SessionId(parse_uuid(
                &self.granted_by_session,
                "handle granted_by_session",
            )?),
            allowed_operations,
            use_count_limit: self.use_count_limit.map(|n| n as u32),
            use_count: self.use_count as u32,
            granted_at: parse_ts(&self.granted_at)?,
            expires_at: parse_ts(&self.expires_at)?,
            revoked_at: self.revoked_at.as_deref().map(parse_ts).transpose()?,
            revoke_reason: self.revoke_reason,
        })
    }
}

// =============================================================================
// Helpers
// =============================================================================

fn validate_handle_binding(has_task: bool, has_session: bool) -> Result<(), CredentialError> {
    if has_task && has_session {
        Err(CredentialError::InvalidInput(
            "handle has both granted_to_task and granted_to_session",
        ))
    } else if !has_task && !has_session {
        Err(CredentialError::InvalidInput(
            "handle requires exactly one of granted_to_task or granted_to_session",
        ))
    } else {
        Ok(())
    }
}

fn parse_uuid(s: &str, ctx: &'static str) -> Result<Uuid, CredentialError> {
    Uuid::parse_str(s).map_err(|_| CredentialError::InvalidInput(ctx_uuid(ctx)))
}

fn ctx_uuid(ctx: &'static str) -> &'static str {
    match ctx {
        "credential id" => "stored credential id is not a UUID",
        "credential owner_user" => "stored credential owner_user is not a UUID",
        "handle id" => "stored handle id is not a UUID",
        "handle credential_id" => "stored handle credential_id is not a UUID",
        "handle authorizing_capability" => "stored handle authorizing_capability is not a UUID",
        "handle granted_to_session" => "stored handle granted_to_session is not a UUID",
        "handle granted_to_task" => "stored handle granted_to_task is not a UUID",
        "handle granted_by_session" => "stored handle granted_by_session is not a UUID",
        _ => "stored UUID column is malformed",
    }
}

fn format_ts(t: OffsetDateTime) -> Result<String, CredentialError> {
    proxenos_store::format_rfc3339(t)
        .map_err(|_| CredentialError::InvalidInput("timestamp format failed"))
}

fn parse_ts(s: &str) -> Result<OffsetDateTime, CredentialError> {
    proxenos_store::parse_rfc3339(s)
        .map_err(|_| CredentialError::InvalidInput("timestamp parse failed"))
}

fn map_unique_violation(e: sqlx::Error) -> CredentialError {
    if proxenos_store::is_unique_violation(&e) {
        CredentialError::DuplicateLabel
    } else {
        CredentialError::Storage(e)
    }
}
