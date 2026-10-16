// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! SQLite-backed implementation of [`crate::IdentityStore`].

use crate::{
    ClientInfo, IdentityError, IdentityStore, OsUserInfo, RoleBinding, Session, User, UserStatus,
};
use async_trait::async_trait;
use proxenos_audit::{AuditLog, build_event};
use proxenos_proto::audit::{SessionClosedPayload, SessionOpenedPayload, UserCreatedPayload};
use proxenos_types::{SandboxId, SessionId, UserId};
use sqlx::SqlitePool;
use std::collections::BTreeMap;
use std::sync::Arc;
use time::OffsetDateTime;
use time::format_description::well_known::Rfc3339;
use uuid::Uuid;

/// `NT AUTHORITY\SYSTEM`'s SID, as the Windows pipe peer presents it
/// (`proxenos_ipc::LOCAL_SYSTEM_SID`'s literal; this crate does not depend on
/// `proxenos-ipc` for one string). It never becomes a store's owner
/// (gortyn/phase-8 code security review, W4).
const LOCAL_SYSTEM_SID: &str = "S-1-5-18";

/// Default session lifetime. PRD: "default expiry of 24 hours".
const SESSION_DEFAULT_TTL: time::Duration = time::Duration::hours(24);

/// Produce the canonical JSON encoding of the `parameters` column for a
/// `local_os` auth method. Uses `BTreeMap` for stable key ordering; the
/// `auth_methods.UNIQUE(kind, parameters)` constraint relies on byte
/// equality of this string.
fn canonical_local_os_params(uid_or_sid: &str) -> String {
    let mut map: BTreeMap<&str, &str> = BTreeMap::new();
    map.insert("uid_or_sid", uid_or_sid);
    serde_json::to_string(&map)
        .expect("canonical JSON serialization over BTreeMap<&str, &str> cannot fail")
}

/// The user whose `local_os` auth method carries exactly `params`, if any.
async fn local_os_user<'e, E>(params: &str, executor: E) -> Result<Option<UserId>, IdentityError>
where
    E: sqlx::Executor<'e, Database = sqlx::Sqlite>,
{
    let user_id: Option<String> = sqlx::query_scalar(
        "SELECT user_id FROM auth_methods WHERE kind = 'local_os' AND parameters = ? LIMIT 1",
    )
    .bind(params)
    .fetch_optional(executor)
    .await?;
    user_id
        .map(|id| {
            Uuid::parse_str(&id)
                .map(UserId)
                .map_err(|_| IdentityError::UserNotFound)
        })
        .transpose()
}

/// SQLite-backed [`IdentityStore`]. Constructed with a pool from
/// `proxenos_store::Store::pool()` and an [`AuditLog`] for emitting the
/// `user.created` / `session.opened` / `session.closed` events.
pub struct SqliteIdentityStore {
    pool: SqlitePool,
    audit: Arc<dyn AuditLog>,
}

impl SqliteIdentityStore {
    /// Wrap an existing pool + audit log into an identity store.
    pub fn new(pool: SqlitePool, audit: Arc<dyn AuditLog>) -> Self {
        Self { pool, audit }
    }

    async fn load_user(&self, user_id: UserId) -> Result<Option<User>, IdentityError> {
        let row: Option<UserRow> = sqlx::query_as(
            "SELECT id, handle, display_name, status, created_at FROM users WHERE id = ?",
        )
        .bind(user_id.0.to_string())
        .fetch_optional(&self.pool)
        .await?;
        row.map(UserRow::into_user).transpose()
    }
}

#[async_trait]
impl IdentityStore for SqliteIdentityStore {
    async fn get_or_create_local_user(&self, os_user: OsUserInfo) -> Result<User, IdentityError> {
        let params = canonical_local_os_params(&os_user.uid_or_sid);

        // 1. Existing auth method? Load and return its user. Every later
        //    connection by the owner's identity ends here, without a write lock.
        if let Some(user_id) = local_os_user(&params, &self.pool).await? {
            return self
                .load_user(user_id)
                .await?
                .ok_or(IdentityError::UserNotFound);
        }

        // 2. A miss: create the first user, or refuse. Decided under the write
        //    lock (`BEGIN IMMEDIATE`), so two first connections cannot both see
        //    an empty table and both become owner: the second waits, then finds
        //    its own row (the same identity) or a populated table (another).
        let mut tx = self.pool.begin_with("BEGIN IMMEDIATE").await?;
        if let Some(user_id) = local_os_user(&params, &mut *tx).await? {
            drop(tx);
            return self
                .load_user(user_id)
                .await?
                .ok_or(IdentityError::UserNotFound);
        }
        let user_count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM users")
            .fetch_one(&mut *tx)
            .await?;
        if user_count > 0 {
            // Name both sides: without this the refusal reads like a daemon bug
            // (future/0132). The identities stay in the local log; the wire
            // answer names neither.
            let stored: Vec<String> = sqlx::query_scalar(
                "SELECT parameters FROM auth_methods WHERE kind = 'local_os' ORDER BY created_at",
            )
            .fetch_all(&mut *tx)
            .await?;
            tracing::warn!(
                presented = %os_user.uid_or_sid,
                stored = ?stored,
                "refused a connection: its OS identity matches no local_os identity of \
                 this store, which already has an owner (a stored \"0\" is a Windows \
                 store created before R39, future/0132)"
            );
            return Err(IdentityError::AutoCreateRefused);
        }
        // An empty store, and LocalSystem first: refused, never the owner
        // (gortyn/phase-8 review W4; operator ruling 2026-10-16). The Windows
        // host pipe's DACL admits SYSTEM (an installer, a future supervisor
        // must reach the daemon), so without this a SYSTEM client that
        // connected before the operator's first would own the store, latch the
        // grant plane's subject, and lock the operator out for the store's
        // life. It answers as a populated store's refusal does; the operator's
        // own account remains the first connection that creates the owner.
        if os_user.uid_or_sid == LOCAL_SYSTEM_SID {
            tracing::warn!(
                presented = %os_user.uid_or_sid,
                "refused a connection: LocalSystem (NT AUTHORITY\\SYSTEM) never becomes this \
                 store's owner; the first connection from the daemon's own account creates it"
            );
            return Err(IdentityError::AutoCreateRefused);
        }

        // 3. First-ever user: create user + auth method + owner role
        //    binding atomically, then emit user.created.
        let user_id = Uuid::new_v4();
        let auth_method_id = Uuid::new_v4();
        let role_binding_id = Uuid::new_v4();
        let now = OffsetDateTime::now_utc();
        let now_str = now
            .format(&Rfc3339)
            .expect("Rfc3339 formatter cannot fail on a valid OffsetDateTime");

        sqlx::query(
            "INSERT INTO users (id, handle, display_name, status, created_at, updated_at) \
             VALUES (?, ?, ?, 'active', ?, ?)",
        )
        .bind(user_id.to_string())
        .bind(&os_user.username)
        .bind(&os_user.display_name)
        .bind(&now_str)
        .bind(&now_str)
        .execute(&mut *tx)
        .await?;

        sqlx::query(
            "INSERT INTO auth_methods (id, user_id, kind, parameters, created_at) \
             VALUES (?, ?, 'local_os', ?, ?)",
        )
        .bind(auth_method_id.to_string())
        .bind(user_id.to_string())
        .bind(&params)
        .bind(&now_str)
        .execute(&mut *tx)
        .await?;

        sqlx::query(
            "INSERT INTO role_bindings (id, user_id, role_id, scope, granted_at) \
             VALUES (?, ?, 'owner', '/**', ?)",
        )
        .bind(role_binding_id.to_string())
        .bind(user_id.to_string())
        .bind(&now_str)
        .execute(&mut *tx)
        .await?;

        tx.commit().await?;

        let event = build_event(
            UserCreatedPayload {
                uid_or_sid: os_user.uid_or_sid.clone(),
                username: os_user.username.clone(),
            },
            Some(UserId(user_id)),
            None,
            None,
            None,
        );
        self.audit.append(event).await?;

        Ok(User {
            id: UserId(user_id),
            handle: os_user.username,
            display_name: os_user.display_name,
            status: UserStatus::Active,
            created_at: now,
        })
    }

    async fn open_session(
        &self,
        user: &User,
        client: ClientInfo,
    ) -> Result<Session, IdentityError> {
        let auth_method_id_str: String = sqlx::query_scalar(
            "SELECT id FROM auth_methods WHERE user_id = ? AND kind = 'local_os' LIMIT 1",
        )
        .bind(user.id.0.to_string())
        .fetch_one(&self.pool)
        .await?;

        let auth_method_id =
            Uuid::parse_str(&auth_method_id_str).map_err(|_| IdentityError::UserNotFound)?;

        let session_id = Uuid::new_v4();
        let now = OffsetDateTime::now_utc();
        let expires = now + SESSION_DEFAULT_TTL;
        let now_str = now
            .format(&Rfc3339)
            .expect("Rfc3339 formatter cannot fail on a valid OffsetDateTime");
        let expires_str = expires
            .format(&Rfc3339)
            .expect("Rfc3339 formatter cannot fail on a valid OffsetDateTime");

        sqlx::query(
            "INSERT INTO sessions \
                (id, user_id, auth_method_id, client_name, client_version, client_host, \
                 sandbox_id, opened_at, expires_at) \
             VALUES (?, ?, ?, ?, ?, ?, NULL, ?, ?)",
        )
        .bind(session_id.to_string())
        .bind(user.id.0.to_string())
        .bind(&auth_method_id_str)
        .bind(&client.name)
        .bind(&client.version)
        .bind(&client.host)
        .bind(&now_str)
        .bind(&expires_str)
        .execute(&self.pool)
        .await?;

        let event = build_event(
            SessionOpenedPayload {
                client_name: client.name.clone(),
                client_version: client.version.clone(),
                client_host: client.host.clone(),
            },
            Some(user.id),
            Some(SessionId(session_id)),
            None,
            None,
        );
        if let Err(e) = self.audit.append(event).await {
            // Compensating delete (M10/R33), the credential broker's
            // backend-first idiom. The INSERT above has already committed and
            // the caller never learns the id on this path, so an orphaned row
            // would be a live `sessions` entry nothing can ever close — and
            // there is no expiry sweep to collect it. Nothing references the
            // row yet: the append that would have is the one that just failed.
            if let Err(delete_err) = sqlx::query("DELETE FROM sessions WHERE id = ?")
                .bind(session_id.to_string())
                .execute(&self.pool)
                .await
            {
                tracing::warn!(
                    session_id = %session_id,
                    error = %delete_err,
                    "session.opened audit append failed AND the compensating \
                     delete failed; an unclosable sessions row remains"
                );
            }
            return Err(e.into());
        }

        Ok(Session {
            id: SessionId(session_id),
            user_id: user.id,
            auth_method_id,
            client_name: client.name,
            client_version: client.version,
            client_host: client.host,
            sandbox_id: None,
            opened_at: now,
            expires_at: expires,
            closed_at: None,
        })
    }

    async fn close_session(
        &self,
        session_id: SessionId,
        reason: &str,
    ) -> Result<(), IdentityError> {
        // Capture user_id for audit attribution and enforce "only open
        // sessions can be closed" at read time.
        let user_id_str: Option<String> =
            sqlx::query_scalar("SELECT user_id FROM sessions WHERE id = ? AND closed_at IS NULL")
                .bind(session_id.0.to_string())
                .fetch_optional(&self.pool)
                .await?;

        let user_id_str = user_id_str.ok_or(IdentityError::SessionNotFound)?;
        let user_id = Uuid::parse_str(&user_id_str).map_err(|_| IdentityError::SessionNotFound)?;

        let now = OffsetDateTime::now_utc();
        let now_str = now
            .format(&Rfc3339)
            .expect("Rfc3339 formatter cannot fail on a valid OffsetDateTime");

        let result = sqlx::query(
            "UPDATE sessions SET closed_at = ?, close_reason = ? \
             WHERE id = ? AND closed_at IS NULL",
        )
        .bind(&now_str)
        .bind(reason)
        .bind(session_id.0.to_string())
        .execute(&self.pool)
        .await?;

        if result.rows_affected() == 0 {
            // Raced with another closer between our SELECT and UPDATE.
            return Err(IdentityError::SessionNotFound);
        }

        let event = build_event(
            SessionClosedPayload {
                close_reason: reason.to_string(),
            },
            Some(UserId(user_id)),
            Some(session_id),
            None,
            None,
        );
        self.audit.append(event).await?;

        Ok(())
    }

    async fn get_session(&self, session_id: SessionId) -> Result<Option<Session>, IdentityError> {
        let row: Option<SessionRow> = sqlx::query_as(
            "SELECT id, user_id, auth_method_id, client_name, client_version, client_host, \
                    sandbox_id, opened_at, expires_at, closed_at \
             FROM sessions WHERE id = ?",
        )
        .bind(session_id.0.to_string())
        .fetch_optional(&self.pool)
        .await?;
        row.map(SessionRow::into_session).transpose()
    }

    async fn list_role_bindings(&self, user_id: UserId) -> Result<Vec<RoleBinding>, IdentityError> {
        let rows: Vec<RoleBindingRow> = sqlx::query_as(
            "SELECT id, user_id, role_id, scope, granted_by, granted_at, expires_at \
             FROM role_bindings WHERE user_id = ?",
        )
        .bind(user_id.0.to_string())
        .fetch_all(&self.pool)
        .await?;
        rows.into_iter().map(RoleBindingRow::into_binding).collect()
    }

    async fn seat_user(&self) -> Result<Option<User>, IdentityError> {
        // LIMIT 2, not COUNT-then-fetch: "exactly one" becomes the query's own
        // shape in a single round trip, and there is no window between the
        // count and the read for a second row to appear in.
        let mut rows: Vec<UserRow> = sqlx::query_as(
            "SELECT id, handle, display_name, status, created_at FROM users LIMIT 2",
        )
        .fetch_all(&self.pool)
        .await?;
        if rows.len() != 1 {
            return Ok(None);
        }
        rows.pop().expect("len checked == 1").into_user().map(Some)
    }
}

// --- Row types ---

#[derive(sqlx::FromRow)]
struct UserRow {
    id: String,
    handle: String,
    display_name: String,
    status: String,
    created_at: String,
}

impl UserRow {
    fn into_user(self) -> Result<User, IdentityError> {
        Ok(User {
            id: UserId(Uuid::parse_str(&self.id).map_err(|_| IdentityError::UserNotFound)?),
            handle: self.handle,
            display_name: self.display_name,
            status: match self.status.as_str() {
                "active" => UserStatus::Active,
                "suspended" => UserStatus::Suspended,
                "deleted" => UserStatus::Deleted,
                _ => return Err(IdentityError::UserNotFound),
            },
            created_at: OffsetDateTime::parse(&self.created_at, &Rfc3339)
                .map_err(|_| IdentityError::UserNotFound)?,
        })
    }
}

#[derive(sqlx::FromRow)]
struct SessionRow {
    id: String,
    user_id: String,
    auth_method_id: String,
    client_name: String,
    client_version: String,
    client_host: String,
    sandbox_id: Option<String>,
    opened_at: String,
    expires_at: String,
    closed_at: Option<String>,
}

impl SessionRow {
    fn into_session(self) -> Result<Session, IdentityError> {
        let parse_time = |s: &str| {
            OffsetDateTime::parse(s, &Rfc3339).map_err(|_| IdentityError::SessionNotFound)
        };

        Ok(Session {
            id: SessionId(Uuid::parse_str(&self.id).map_err(|_| IdentityError::SessionNotFound)?),
            user_id: UserId(
                Uuid::parse_str(&self.user_id).map_err(|_| IdentityError::SessionNotFound)?,
            ),
            auth_method_id: Uuid::parse_str(&self.auth_method_id)
                .map_err(|_| IdentityError::SessionNotFound)?,
            client_name: self.client_name,
            client_version: self.client_version,
            client_host: self.client_host,
            sandbox_id: self
                .sandbox_id
                .as_deref()
                .map(Uuid::parse_str)
                .transpose()
                .map_err(|_| IdentityError::SessionNotFound)?
                .map(SandboxId),
            opened_at: parse_time(&self.opened_at)?,
            expires_at: parse_time(&self.expires_at)?,
            closed_at: self.closed_at.as_deref().map(parse_time).transpose()?,
        })
    }
}

#[derive(sqlx::FromRow)]
struct RoleBindingRow {
    id: String,
    user_id: String,
    role_id: String,
    scope: String,
    granted_by: Option<String>,
    granted_at: String,
    expires_at: Option<String>,
}

impl RoleBindingRow {
    fn into_binding(self) -> Result<RoleBinding, IdentityError> {
        let parse_time =
            |s: &str| OffsetDateTime::parse(s, &Rfc3339).map_err(|_| IdentityError::UserNotFound);

        Ok(RoleBinding {
            id: Uuid::parse_str(&self.id).map_err(|_| IdentityError::UserNotFound)?,
            user_id: UserId(
                Uuid::parse_str(&self.user_id).map_err(|_| IdentityError::UserNotFound)?,
            ),
            role_id: self.role_id,
            scope: self.scope,
            granted_by: self
                .granted_by
                .as_deref()
                .map(Uuid::parse_str)
                .transpose()
                .map_err(|_| IdentityError::UserNotFound)?
                .map(UserId),
            granted_at: parse_time(&self.granted_at)?,
            expires_at: self.expires_at.as_deref().map(parse_time).transpose()?,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use prost::Message as _;
    use proxenos_audit::{AuditQuery, SqliteAuditLog};
    use proxenos_store::Store;
    use tempfile::TempDir;

    async fn fresh_env() -> (SqliteIdentityStore, Arc<dyn AuditLog>, Store, TempDir) {
        let tmp = TempDir::new().unwrap();
        let store = Store::open(tmp.path()).await.unwrap();
        let audit: Arc<dyn AuditLog> =
            Arc::new(SqliteAuditLog::open(store.pool().clone()).await.unwrap());
        let identity = SqliteIdentityStore::new(store.pool().clone(), audit.clone());
        (identity, audit, store, tmp)
    }

    /// An [`AuditLog`] whose `append` always fails — the only way to reach
    /// `open_session`'s compensating-delete path deterministically (M10/R33).
    struct AppendAlwaysFails;

    #[async_trait]
    impl AuditLog for AppendAlwaysFails {
        async fn append(
            &self,
            _event: proxenos_audit::AuditEvent,
        ) -> Result<proxenos_audit::AuditEntry, proxenos_audit::AuditError> {
            Err(proxenos_audit::AuditError::ChainBroken(0))
        }

        async fn query(
            &self,
            _filter: proxenos_audit::AuditQuery,
        ) -> Result<Vec<proxenos_audit::AuditEntry>, proxenos_audit::AuditError> {
            Ok(vec![])
        }

        async fn verify_chain(
            &self,
            _fast: bool,
        ) -> Result<proxenos_audit::ChainVerification, proxenos_audit::AuditError> {
            unreachable!("not exercised")
        }
    }

    /// M10/R33 — `open_session` INSERTs the row and THEN appends
    /// `session.opened`, so an append failure used to leave a live `sessions`
    /// row whose id the caller never learns. `close_session` has exactly one
    /// production caller and nothing sweeps `sessions` by `expires_at`, so
    /// that row would have been unclosable for the life of the database.
    #[tokio::test]
    async fn open_session_deletes_its_row_when_the_audit_append_fails() {
        let tmp = TempDir::new().unwrap();
        let store = Store::open(tmp.path()).await.unwrap();
        // The user is created through a WORKING audit log, so only the
        // session append is the injected failure.
        let good: Arc<dyn AuditLog> =
            Arc::new(SqliteAuditLog::open(store.pool().clone()).await.unwrap());
        let seeder = SqliteIdentityStore::new(store.pool().clone(), good);
        let user = seeder
            .get_or_create_local_user(sample_os_user("1000", "alice"))
            .await
            .unwrap();

        let identity = SqliteIdentityStore::new(store.pool().clone(), Arc::new(AppendAlwaysFails));
        let err = identity
            .open_session(&user, sample_client())
            .await
            .unwrap_err();
        assert!(
            matches!(err, IdentityError::Audit(_)),
            "the append failure is reported, not swallowed: {err:?}"
        );

        let rows: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM sessions")
            .fetch_one(store.pool())
            .await
            .unwrap();
        assert_eq!(
            rows, 0,
            "the committed row is compensated away; an orphan here can never \
             be closed and no sweep exists to collect it"
        );
        store.close().await;
    }

    /// Start `first` then `second` against a store whose write lock is held,
    /// so both reach the create-or-refuse decision before either can make
    /// it; then release the lock and return both results in start order.
    /// Before creation was serialized both saw an empty table, and both
    /// inserted.
    async fn race_first_connections(
        identity: Arc<SqliteIdentityStore>,
        store: &Store,
        first: OsUserInfo,
        second: OsUserInfo,
    ) -> (Result<User, IdentityError>, Result<User, IdentityError>) {
        let mut holder = store.pool().acquire().await.unwrap();
        sqlx::query("BEGIN IMMEDIATE")
            .execute(&mut *holder)
            .await
            .unwrap();
        let spawn = |os_user: OsUserInfo| {
            let identity = identity.clone();
            tokio::spawn(async move { identity.get_or_create_local_user(os_user).await })
        };
        let a = spawn(first);
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
        let b = spawn(second);
        tokio::time::sleep(std::time::Duration::from_millis(250)).await;
        sqlx::query("ROLLBACK").execute(&mut *holder).await.unwrap();
        drop(holder);
        (a.await.unwrap(), b.await.unwrap())
    }

    async fn owner_count(store: &Store) -> (i64, i64) {
        let users: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM users")
            .fetch_one(store.pool())
            .await
            .unwrap();
        let owners: i64 =
            sqlx::query_scalar("SELECT COUNT(*) FROM role_bindings WHERE role_id = 'owner'")
                .fetch_one(store.pool())
                .await
                .unwrap();
        (users, owners)
    }

    /// Two different identities' first connections on an empty store, in
    /// both orders: exactly one becomes the owner and the other is refused.
    /// On Windows the pipe admits the daemon's account and LocalSystem, so
    /// both can arrive at once.
    #[tokio::test]
    async fn two_first_connections_by_different_identities_make_one_owner() {
        for (first, second) in [("1000", "1001"), ("1001", "1000")] {
            let (identity, _audit, store, _tmp) = fresh_env().await;
            let (a, b) = race_first_connections(
                Arc::new(identity),
                &store,
                sample_os_user(first, &format!("u{first}")),
                sample_os_user(second, &format!("u{second}")),
            )
            .await;
            let refused = [&a, &b]
                .iter()
                .filter(|r| matches!(r, Err(IdentityError::AutoCreateRefused)))
                .count();
            let created = [&a, &b].iter().filter(|r| r.is_ok()).count();
            assert_eq!(
                (created, refused),
                (1, 1),
                "{first} then {second}: {a:?} / {b:?}"
            );
            assert_eq!(owner_count(&store).await, (1, 1), "{first} then {second}");
            store.close().await;
        }
    }

    /// W4 (gortyn/phase-8 review): LocalSystem first on an EMPTY store is
    /// refused like a second identity, creates nothing and audits nothing, and
    /// the operator's account is still the first connection that becomes
    /// owner. Platform-neutral: the SID is only a string here.
    #[tokio::test]
    async fn local_system_first_on_an_empty_store_never_becomes_owner() {
        let (identity, audit, store, _tmp) = fresh_env().await;
        match identity
            .get_or_create_local_user(sample_os_user(LOCAL_SYSTEM_SID, "SYSTEM"))
            .await
        {
            Err(IdentityError::AutoCreateRefused) => {}
            other => panic!("expected AutoCreateRefused for LocalSystem, got {other:?}"),
        }
        assert_eq!(owner_count(&store).await, (0, 0), "SYSTEM created nothing");
        let created = audit
            .query(AuditQuery {
                event_kind: Some("user.created".to_string()),
                ..AuditQuery::default()
            })
            .await
            .unwrap();
        assert!(created.is_empty(), "no user.created for SYSTEM");

        let operator = "S-1-5-21-720390108-2935705586-3133287330-1000";
        identity
            .get_or_create_local_user(sample_os_user(operator, "operator"))
            .await
            .expect("the operator's first connection creates the owner");
        assert_eq!(owner_count(&store).await, (1, 1));
        // And SYSTEM after the owner is the ordinary populated-store refusal.
        assert!(matches!(
            identity
                .get_or_create_local_user(sample_os_user(LOCAL_SYSTEM_SID, "SYSTEM"))
                .await,
            Err(IdentityError::AutoCreateRefused)
        ));
        store.close().await;
    }

    /// W4, raced: LocalSystem and the operator's first connections at once,
    /// in both orders — the operator is the owner either way.
    #[tokio::test]
    async fn local_system_racing_the_operator_never_becomes_owner() {
        let operator = "S-1-5-21-720390108-2935705586-3133287330-1000";
        for (first, second) in [(LOCAL_SYSTEM_SID, operator), (operator, LOCAL_SYSTEM_SID)] {
            let (identity, _audit, store, _tmp) = fresh_env().await;
            let (a, b) = race_first_connections(
                Arc::new(identity),
                &store,
                sample_os_user(first, "first"),
                sample_os_user(second, "second"),
            )
            .await;
            let operator_result = if first == operator { &a } else { &b };
            let system_result = if first == operator { &b } else { &a };
            assert!(
                operator_result.is_ok(),
                "{first} then {second}: {operator_result:?}"
            );
            assert!(
                matches!(system_result, Err(IdentityError::AutoCreateRefused)),
                "{first} then {second}: {system_result:?}"
            );
            assert_eq!(owner_count(&store).await, (1, 1), "{first} then {second}");
            store.close().await;
        }
    }

    /// The same identity's first connection twice at once: both get the one
    /// user. Before, the second hit `UNIQUE(handle)` and its connection
    /// dropped.
    #[tokio::test]
    async fn two_first_connections_by_the_same_identity_get_one_user() {
        let (identity, _audit, store, _tmp) = fresh_env().await;
        let (a, b) = race_first_connections(
            Arc::new(identity),
            &store,
            sample_os_user("1000", "alice"),
            sample_os_user("1000", "alice"),
        )
        .await;
        let (a, b) = (a.unwrap(), b.unwrap());
        assert_eq!(a.id, b.id);
        assert_eq!(owner_count(&store).await, (1, 1));
        store.close().await;
    }

    fn sample_os_user(uid: &str, username: &str) -> OsUserInfo {
        OsUserInfo {
            uid_or_sid: uid.to_string(),
            username: username.to_string(),
            display_name: format!("{username} (test)"),
        }
    }

    fn sample_client() -> ClientInfo {
        ClientInfo {
            name: "proxenos-test-client".to_string(),
            version: "0.0.1".to_string(),
            host: "localhost".to_string(),
        }
    }

    #[tokio::test]
    async fn seat_user_on_an_empty_table_answers_none_and_creates_nobody() {
        let (identity, _audit, store, _tmp) = fresh_env().await;

        assert!(identity.seat_user().await.unwrap().is_none());

        // The assertion that matters. Resolving the seat subject through
        // `get_or_create_local_user` instead would land the DAEMON's own uid in
        // the single-user slot on a root-run daemon, and the real operator's
        // first connection would then hit AutoCreateRefused forever. A reader
        // must not be able to claim that slot by reading.
        let count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM users")
            .fetch_one(store.pool())
            .await
            .unwrap();
        assert_eq!(count, 0, "a read must not populate the users table");
    }

    #[tokio::test]
    async fn seat_user_names_the_sole_owner() {
        let (identity, _audit, _store, _tmp) = fresh_env().await;
        let created = identity
            .get_or_create_local_user(sample_os_user("1000", "alice"))
            .await
            .unwrap();

        let seat = identity.seat_user().await.unwrap().expect("one user");
        assert_eq!(seat.id, created.id);
        assert_eq!(seat.handle, created.handle);
    }

    #[tokio::test]
    async fn seat_user_refuses_a_populated_multi_user_table_rather_than_picking_one() {
        // Unreachable through the auto-create path (it refuses a second user),
        // so the second row goes in directly: the point is that the LOOKUP
        // fails closed on its own. A seat whose single-user assumption has
        // already broken must not silently bind every grant to whichever row
        // sorted first.
        let (identity, _audit, store, _tmp) = fresh_env().await;
        identity
            .get_or_create_local_user(sample_os_user("1000", "alice"))
            .await
            .unwrap();
        sqlx::query(
            "INSERT INTO users (id, handle, display_name, status, created_at, updated_at) \
             VALUES (?, 'bob', 'Bob', 'active', '2026-08-14T00:00:00Z', '2026-08-14T00:00:00Z')",
        )
        .bind(Uuid::new_v4().to_string())
        .execute(store.pool())
        .await
        .unwrap();

        assert!(
            identity.seat_user().await.unwrap().is_none(),
            "two owners name no seat subject"
        );
    }

    #[test]
    fn canonical_local_os_params_is_stable() {
        assert_eq!(
            canonical_local_os_params("1000"),
            r#"{"uid_or_sid":"1000"}"#
        );
    }

    #[tokio::test]
    async fn get_or_create_local_user_creates_on_empty_db() {
        let (identity, audit, _store, _tmp) = fresh_env().await;

        let user = identity
            .get_or_create_local_user(sample_os_user("1000", "alice"))
            .await
            .unwrap();
        assert_eq!(user.handle, "alice");
        assert_eq!(user.status, UserStatus::Active);

        let bindings = identity.list_role_bindings(user.id).await.unwrap();
        assert_eq!(bindings.len(), 1);
        assert_eq!(bindings[0].role_id, "owner");
        assert_eq!(bindings[0].scope, "/**");

        let entries = audit
            .query(AuditQuery {
                event_kind: Some("user.created".to_string()),
                ..Default::default()
            })
            .await
            .unwrap();
        assert_eq!(entries.len(), 1);
        let payload = UserCreatedPayload::decode(&*entries[0].payload).unwrap();
        assert_eq!(payload.uid_or_sid, "1000");
        assert_eq!(payload.username, "alice");
    }

    #[tokio::test]
    async fn get_or_create_local_user_is_idempotent() {
        let (identity, _audit, _store, _tmp) = fresh_env().await;

        let a = identity
            .get_or_create_local_user(sample_os_user("1000", "alice"))
            .await
            .unwrap();
        let b = identity
            .get_or_create_local_user(sample_os_user("1000", "alice"))
            .await
            .unwrap();
        assert_eq!(a.id.0, b.id.0);
    }

    #[tokio::test]
    async fn get_or_create_local_user_refuses_second_different_user() {
        let (identity, _audit, store, _tmp) = fresh_env().await;

        let _alice = identity
            .get_or_create_local_user(sample_os_user("1000", "alice"))
            .await
            .unwrap();

        match identity
            .get_or_create_local_user(sample_os_user("1001", "bob"))
            .await
        {
            Err(IdentityError::AutoCreateRefused) => {}
            Err(other) => panic!("expected AutoCreateRefused, got {other:?}"),
            Ok(_) => panic!("expected AutoCreateRefused, got Ok"),
        }

        // Sanity: users table has exactly one row.
        let count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM users")
            .fetch_one(store.pool())
            .await
            .unwrap();
        assert_eq!(count, 1);
    }

    #[tokio::test]
    async fn open_session_persists_and_audits() {
        let (identity, audit, store, _tmp) = fresh_env().await;

        let user = identity
            .get_or_create_local_user(sample_os_user("1000", "alice"))
            .await
            .unwrap();

        let session = identity.open_session(&user, sample_client()).await.unwrap();
        assert_eq!(session.user_id, user.id);
        assert_eq!(session.closed_at, None);
        assert_eq!(session.sandbox_id, None);

        let row_count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM sessions WHERE id = ?")
            .bind(session.id.0.to_string())
            .fetch_one(store.pool())
            .await
            .unwrap();
        assert_eq!(row_count, 1);

        let entries = audit
            .query(AuditQuery {
                event_kind: Some("session.opened".to_string()),
                ..Default::default()
            })
            .await
            .unwrap();
        assert_eq!(entries.len(), 1);
        let payload = SessionOpenedPayload::decode(&*entries[0].payload).unwrap();
        assert_eq!(payload.client_name, "proxenos-test-client");
        assert_eq!(entries[0].actor_user, Some(user.id));
        assert_eq!(entries[0].actor_session, Some(session.id));
    }

    #[tokio::test]
    async fn open_session_sets_24h_expiry() {
        let (identity, _audit, _store, _tmp) = fresh_env().await;
        let user = identity
            .get_or_create_local_user(sample_os_user("1000", "alice"))
            .await
            .unwrap();
        let session = identity.open_session(&user, sample_client()).await.unwrap();
        let delta = session.expires_at - session.opened_at;
        assert!(
            (delta - time::Duration::hours(24)).abs() < time::Duration::seconds(2),
            "expected ~24h expiry, got {delta:?}"
        );
    }

    #[tokio::test]
    async fn close_session_sets_closed_at_and_audits() {
        let (identity, audit, _store, _tmp) = fresh_env().await;
        let user = identity
            .get_or_create_local_user(sample_os_user("1000", "alice"))
            .await
            .unwrap();
        let session = identity.open_session(&user, sample_client()).await.unwrap();

        identity
            .close_session(session.id, "client_disconnect")
            .await
            .unwrap();

        let reloaded = identity.get_session(session.id).await.unwrap().unwrap();
        assert!(reloaded.closed_at.is_some());

        let entries = audit
            .query(AuditQuery {
                event_kind: Some("session.closed".to_string()),
                ..Default::default()
            })
            .await
            .unwrap();
        assert_eq!(entries.len(), 1);
        let payload = SessionClosedPayload::decode(&*entries[0].payload).unwrap();
        assert_eq!(payload.close_reason, "client_disconnect");
    }

    #[tokio::test]
    async fn close_session_twice_errors() {
        let (identity, _audit, _store, _tmp) = fresh_env().await;
        let user = identity
            .get_or_create_local_user(sample_os_user("1000", "alice"))
            .await
            .unwrap();
        let session = identity.open_session(&user, sample_client()).await.unwrap();

        identity.close_session(session.id, "first").await.unwrap();
        match identity.close_session(session.id, "second").await {
            Err(IdentityError::SessionNotFound) => {}
            other => panic!("expected SessionNotFound, got {other:?}"),
        }
    }

    #[tokio::test]
    async fn get_session_returns_none_for_missing() {
        let (identity, _audit, _store, _tmp) = fresh_env().await;
        let res = identity
            .get_session(SessionId(Uuid::new_v4()))
            .await
            .unwrap();
        assert!(res.is_none());
    }

    #[tokio::test]
    async fn multi_user_schema_test_disjoint_bindings() {
        // Auto-create refuses a second user via the public API; go through
        // the pool directly to simulate a future multi-user world.
        let (identity, _audit, store, _tmp) = fresh_env().await;
        let alice = identity
            .get_or_create_local_user(sample_os_user("1000", "alice"))
            .await
            .unwrap();

        let bob_id = Uuid::new_v4();
        let bob_am_id = Uuid::new_v4();
        let bob_rb_id = Uuid::new_v4();
        let now = "2024-01-01T00:00:00Z";
        sqlx::query(
            "INSERT INTO users (id, handle, display_name, status, created_at, updated_at) \
             VALUES (?, 'bob', 'Bob', 'active', ?, ?)",
        )
        .bind(bob_id.to_string())
        .bind(now)
        .bind(now)
        .execute(store.pool())
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO auth_methods (id, user_id, kind, parameters, created_at) \
             VALUES (?, ?, 'local_os', ?, ?)",
        )
        .bind(bob_am_id.to_string())
        .bind(bob_id.to_string())
        .bind(canonical_local_os_params("1001"))
        .bind(now)
        .execute(store.pool())
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO role_bindings (id, user_id, role_id, scope, granted_at) \
             VALUES (?, ?, 'operator', '/**', ?)",
        )
        .bind(bob_rb_id.to_string())
        .bind(bob_id.to_string())
        .bind(now)
        .execute(store.pool())
        .await
        .unwrap();

        let alice_bindings = identity.list_role_bindings(alice.id).await.unwrap();
        let bob_bindings = identity.list_role_bindings(UserId(bob_id)).await.unwrap();

        assert_eq!(alice_bindings.len(), 1);
        assert_eq!(alice_bindings[0].role_id, "owner");
        assert_eq!(bob_bindings.len(), 1);
        assert_eq!(bob_bindings[0].role_id, "operator");
    }
}
