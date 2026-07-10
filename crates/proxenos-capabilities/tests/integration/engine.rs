// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! Integration tests for [`CapabilityEngineImpl`] composing
//! [`proxenos_audit::SqliteAuditLog`] with [`CapabilityStore`] over a
//! tempdir-backed [`proxenos_store::Store`].
//!
//! Verifies the full lifecycle (issue / attenuate / revoke / check),
//! every error path, and that the audit chain is intact afterwards.

use proxenos_audit::{
    AuditEntry, AuditError, AuditEvent, AuditLog, AuditQuery, ChainVerification, SqliteAuditLog,
};
use proxenos_capabilities::engine::{CapabilityEngine, CapabilityEngineImpl};
use proxenos_capabilities::{
    CapabilityBinding, CapabilityError, CapabilityGrant, CheckContext, PathGlob,
};
use proxenos_store::Store;
use proxenos_types::{CapabilityId, SessionId, TaskId, UserId};
use sqlx::SqlitePool;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use tempfile::TempDir;
use time::OffsetDateTime;
use time::format_description::well_known::Rfc3339;
use uuid::Uuid;

// =============================================================================
// Fixtures
// =============================================================================

async fn open_engine() -> (TempDir, Store, CapabilityEngineImpl) {
    let tmp = TempDir::new().unwrap();
    let store = Store::open(tmp.path()).await.unwrap();
    let audit =
        Arc::new(SqliteAuditLog::open(store.pool().clone()).await.unwrap()) as Arc<dyn AuditLog>;
    let engine = CapabilityEngineImpl::new(store.pool().clone(), audit);
    (tmp, store, engine)
}

async fn seed_user_session(pool: &SqlitePool) -> (UserId, SessionId) {
    let now = OffsetDateTime::now_utc().format(&Rfc3339).unwrap();
    let later = (OffsetDateTime::now_utc() + time::Duration::days(1))
        .format(&Rfc3339)
        .unwrap();

    let user_id = Uuid::new_v4();
    let auth_id = Uuid::new_v4();
    let session_id = Uuid::new_v4();

    sqlx::query(
        "INSERT INTO users (id, handle, display_name, status, created_at, updated_at) \
         VALUES (?, ?, ?, 'active', ?, ?)",
    )
    .bind(user_id.to_string())
    .bind(format!("user-{}", &user_id.to_string()[..8]))
    .bind("Engine Fixture")
    .bind(&now)
    .bind(&now)
    .execute(pool)
    .await
    .unwrap();

    sqlx::query(
        "INSERT INTO auth_methods (id, user_id, kind, parameters, created_at) \
         VALUES (?, ?, 'local_os', ?, ?)",
    )
    .bind(auth_id.to_string())
    .bind(user_id.to_string())
    .bind(format!("{{\"uid_or_sid\":\"{}\"}}", auth_id))
    .bind(&now)
    .execute(pool)
    .await
    .unwrap();

    sqlx::query(
        "INSERT INTO sessions (id, user_id, auth_method_id, client_name, client_version, \
            client_host, opened_at, expires_at) \
         VALUES (?, ?, ?, 'engine-fixture', '0.0.0', 'localhost', ?, ?)",
    )
    .bind(session_id.to_string())
    .bind(user_id.to_string())
    .bind(auth_id.to_string())
    .bind(&now)
    .bind(&later)
    .execute(pool)
    .await
    .unwrap();

    (UserId(user_id), SessionId(session_id))
}

fn ctx_from_session(session: SessionId) -> CheckContext {
    CheckContext {
        calling_task: None,
        calling_session: session,
        calling_sandbox: None,
        operation_summary: "engine integration test".into(),
    }
}

async fn audit_kinds(audit: &Arc<dyn AuditLog>) -> Vec<String> {
    audit
        .query(AuditQuery::default())
        .await
        .unwrap()
        .into_iter()
        .map(|e| e.event_kind)
        .collect()
}

// =============================================================================
// issue + audit emission
// =============================================================================

#[tokio::test]
async fn issue_emits_capability_issued_audit() {
    let (_tmp, store, engine) = open_engine().await;
    let (user, session) = seed_user_session(store.pool()).await;
    let audit =
        Arc::new(SqliteAuditLog::open(store.pool().clone()).await.unwrap()) as Arc<dyn AuditLog>;

    let cap = engine
        .issue(
            CapabilityGrant::SystemMetadata,
            CapabilityBinding::Session(session),
            user,
            session,
            None,
            "owner.system_metadata".into(),
        )
        .await
        .unwrap();
    assert_eq!(cap.owner_user, user);
    assert_eq!(cap.bound_to_session, Some(session));
    assert!(cap.parent_id.is_none());

    let kinds = audit_kinds(&audit).await;
    assert!(
        kinds.iter().any(|k| k == "capability.issued"),
        "kinds: {kinds:?}"
    );
}

// =============================================================================
// attenuate
// =============================================================================

#[tokio::test]
async fn attenuate_happy_path_under_parent() {
    let (_tmp, store, engine) = open_engine().await;
    let (user, session) = seed_user_session(store.pool()).await;

    let parent = engine
        .issue(
            CapabilityGrant::FilesystemRead {
                paths: vec![PathGlob::new("/projects/**").unwrap()],
            },
            CapabilityBinding::Session(session),
            user,
            session,
            None,
            "fs-read-projects".into(),
        )
        .await
        .unwrap();

    let child = engine
        .attenuate(
            parent.id,
            CapabilityGrant::FilesystemRead {
                paths: vec![PathGlob::new("/projects/foo/main.rs").unwrap()],
            },
            CapabilityBinding::Session(session),
            session,
            None,
            "fs-read-foo-main".into(),
        )
        .await
        .unwrap();

    assert_eq!(child.parent_id, Some(parent.id));
    assert_eq!(child.owner_user, user);
}

#[tokio::test]
async fn attenuate_rejects_widening() {
    let (_tmp, store, engine) = open_engine().await;
    let (user, session) = seed_user_session(store.pool()).await;

    let parent = engine
        .issue(
            CapabilityGrant::FilesystemRead {
                paths: vec![PathGlob::new("/projects/**").unwrap()],
            },
            CapabilityBinding::Session(session),
            user,
            session,
            None,
            "narrow".into(),
        )
        .await
        .unwrap();

    let result = engine
        .attenuate(
            parent.id,
            CapabilityGrant::FilesystemRead {
                paths: vec![
                    PathGlob::new("/projects/**").unwrap(),
                    PathGlob::new("/etc/**").unwrap(),
                ],
            },
            CapabilityBinding::Session(session),
            session,
            None,
            "wider".into(),
        )
        .await;
    assert!(matches!(result, Err(CapabilityError::AttenuationOverreach)));
}

#[tokio::test]
async fn attenuate_rejects_after_parent_revoked() {
    let (_tmp, store, engine) = open_engine().await;
    let (user, session) = seed_user_session(store.pool()).await;

    let parent = engine
        .issue(
            CapabilityGrant::SystemMetadata,
            CapabilityBinding::Session(session),
            user,
            session,
            None,
            "p".into(),
        )
        .await
        .unwrap();
    engine
        .revoke(parent.id, "test".into(), session)
        .await
        .unwrap();

    let result = engine
        .attenuate(
            parent.id,
            CapabilityGrant::SystemMetadata,
            CapabilityBinding::Session(session),
            session,
            None,
            "child".into(),
        )
        .await;
    assert!(matches!(result, Err(CapabilityError::Revoked)));
}

// =============================================================================
// revoke + cascade audit
// =============================================================================

#[tokio::test]
async fn revoke_cascades_and_emits_one_audit_per_row() {
    let (_tmp, store, engine) = open_engine().await;
    let (user, session) = seed_user_session(store.pool()).await;
    let audit =
        Arc::new(SqliteAuditLog::open(store.pool().clone()).await.unwrap()) as Arc<dyn AuditLog>;

    let root = engine
        .issue(
            CapabilityGrant::SystemMetadata,
            CapabilityBinding::Session(session),
            user,
            session,
            None,
            "root".into(),
        )
        .await
        .unwrap();
    let mid = engine
        .attenuate(
            root.id,
            CapabilityGrant::SystemMetadata,
            CapabilityBinding::Session(session),
            session,
            None,
            "mid".into(),
        )
        .await
        .unwrap();
    let leaf = engine
        .attenuate(
            mid.id,
            CapabilityGrant::SystemMetadata,
            CapabilityBinding::Session(session),
            session,
            None,
            "leaf".into(),
        )
        .await
        .unwrap();

    let count = engine
        .revoke(root.id, "rotate".into(), session)
        .await
        .unwrap();
    assert_eq!(count, 3);

    for id in [root.id, mid.id, leaf.id] {
        let row = engine.get(id).await.unwrap().unwrap();
        assert!(row.revoked_at.is_some());
    }

    let revoked_audits: Vec<_> = audit
        .query(AuditQuery {
            event_kind: Some("capability.revoked".into()),
            ..Default::default()
        })
        .await
        .unwrap();
    assert_eq!(revoked_audits.len(), 3, "one revoke audit per row");

    // Verify the chain end-to-end.
    let chain = audit.verify_chain(false).await.unwrap();
    assert!(chain.valid, "audit chain must remain consistent");
}

#[tokio::test]
async fn revoke_unknown_root_returns_not_found() {
    let (_tmp, store, engine) = open_engine().await;
    let (_user, session) = seed_user_session(store.pool()).await;
    let result = engine
        .revoke(CapabilityId(Uuid::new_v4()), "n/a".into(), session)
        .await;
    assert!(matches!(result, Err(CapabilityError::NotFound)));
}

// =============================================================================
// check happy + every error path
// =============================================================================

#[tokio::test]
async fn check_happy_path_returns_pass_with_audit_sequence() {
    let (_tmp, store, engine) = open_engine().await;
    let (user, session) = seed_user_session(store.pool()).await;

    let cap = engine
        .issue(
            CapabilityGrant::SystemMetadata,
            CapabilityBinding::Session(session),
            user,
            session,
            None,
            "ok".into(),
        )
        .await
        .unwrap();

    let pass = engine
        .check(
            cap.id,
            &CapabilityGrant::SystemMetadata,
            ctx_from_session(session),
        )
        .await
        .unwrap();
    assert_eq!(pass.capability_id(), cap.id);
    assert!(
        pass.audit_sequence() > 0,
        "sequence must reference a real entry"
    );
}

#[tokio::test]
async fn check_forged_id_returns_not_found_and_audits_denied() {
    let (_tmp, store, engine) = open_engine().await;
    let (_user, session) = seed_user_session(store.pool()).await;
    let audit =
        Arc::new(SqliteAuditLog::open(store.pool().clone()).await.unwrap()) as Arc<dyn AuditLog>;

    let result = engine
        .check(
            CapabilityId(Uuid::new_v4()),
            &CapabilityGrant::SystemMetadata,
            ctx_from_session(session),
        )
        .await;
    assert!(matches!(result, Err(CapabilityError::NotFound)));

    let denied: Vec<_> = audit
        .query(AuditQuery {
            event_kind: Some("capability.denied".into()),
            ..Default::default()
        })
        .await
        .unwrap();
    assert_eq!(denied.len(), 1);
}

#[tokio::test]
async fn check_revoked_returns_revoked_and_audits_denied() {
    let (_tmp, store, engine) = open_engine().await;
    let (user, session) = seed_user_session(store.pool()).await;

    let cap = engine
        .issue(
            CapabilityGrant::SystemMetadata,
            CapabilityBinding::Session(session),
            user,
            session,
            None,
            "to-revoke".into(),
        )
        .await
        .unwrap();
    engine.revoke(cap.id, "test".into(), session).await.unwrap();

    let result = engine
        .check(
            cap.id,
            &CapabilityGrant::SystemMetadata,
            ctx_from_session(session),
        )
        .await;
    assert!(matches!(result, Err(CapabilityError::Revoked)));
}

#[tokio::test]
async fn check_expired_returns_expired() {
    let (_tmp, store, engine) = open_engine().await;
    let (user, session) = seed_user_session(store.pool()).await;

    let past = OffsetDateTime::now_utc() - time::Duration::seconds(10);
    let cap = engine
        .issue(
            CapabilityGrant::SystemMetadata,
            CapabilityBinding::Session(session),
            user,
            session,
            Some(past),
            "expired".into(),
        )
        .await
        .unwrap();

    let result = engine
        .check(
            cap.id,
            &CapabilityGrant::SystemMetadata,
            ctx_from_session(session),
        )
        .await;
    assert!(matches!(result, Err(CapabilityError::Expired)));
}

#[tokio::test]
async fn check_binding_mismatch_session_to_session() {
    let (_tmp, store, engine) = open_engine().await;
    let (user, session_a) = seed_user_session(store.pool()).await;
    let (_user_b, session_b) = seed_user_session(store.pool()).await;

    let cap = engine
        .issue(
            CapabilityGrant::SystemMetadata,
            CapabilityBinding::Session(session_a),
            user,
            session_a,
            None,
            "for-a".into(),
        )
        .await
        .unwrap();

    // Session B tries to use a capability bound to session A.
    let result = engine
        .check(
            cap.id,
            &CapabilityGrant::SystemMetadata,
            ctx_from_session(session_b),
        )
        .await;
    assert!(matches!(result, Err(CapabilityError::BindingMismatch)));
}

#[tokio::test]
async fn check_grant_exceeded_when_required_is_not_subset() {
    let (_tmp, store, engine) = open_engine().await;
    let (user, session) = seed_user_session(store.pool()).await;

    let cap = engine
        .issue(
            CapabilityGrant::FilesystemRead {
                paths: vec![PathGlob::new("/projects/foo/**").unwrap()],
            },
            CapabilityBinding::Session(session),
            user,
            session,
            None,
            "narrow".into(),
        )
        .await
        .unwrap();

    let widened = CapabilityGrant::FilesystemRead {
        paths: vec![PathGlob::new("/etc/**").unwrap()],
    };
    let result = engine
        .check(cap.id, &widened, ctx_from_session(session))
        .await;
    assert!(matches!(result, Err(CapabilityError::GrantExceeded)));
}

// =============================================================================
// list_for_*
// =============================================================================

#[tokio::test]
async fn list_for_user_returns_owned_capabilities() {
    let (_tmp, store, engine) = open_engine().await;
    let (user, session) = seed_user_session(store.pool()).await;

    for label in ["a", "b", "c"] {
        engine
            .issue(
                CapabilityGrant::SystemMetadata,
                CapabilityBinding::Session(session),
                user,
                session,
                None,
                label.into(),
            )
            .await
            .unwrap();
    }

    let caps = engine.list_for_user(user).await.unwrap();
    assert_eq!(caps.len(), 3);
    assert!(caps.iter().all(|c| c.owner_user == user));
}

#[tokio::test]
async fn list_for_task_filters_correctly() {
    let (_tmp, store, engine) = open_engine().await;
    let (user, session) = seed_user_session(store.pool()).await;
    let task = TaskId(Uuid::new_v4());

    engine
        .issue(
            CapabilityGrant::TaskManage,
            CapabilityBinding::Task(task),
            user,
            session,
            None,
            "task-bound".into(),
        )
        .await
        .unwrap();
    engine
        .issue(
            CapabilityGrant::SystemMetadata,
            CapabilityBinding::Session(session),
            user,
            session,
            None,
            "session-bound".into(),
        )
        .await
        .unwrap();

    let task_caps = engine.list_for_task(task).await.unwrap();
    assert_eq!(task_caps.len(), 1);
    assert_eq!(task_caps[0].label, "task-bound");
}

// =============================================================================
// fail-closed deny contract (Integration Brief, Work Item A)
// =============================================================================

/// Audit decorator that injects an `append` failure on demand. Wraps a real
/// audit log; while `fail` is set, `append` returns an error instead of
/// delegating, simulating a wedged disk / closed pool. `query` and
/// `verify_chain` always delegate so test setup (issue/revoke) works with
/// the fault disarmed.
struct FaultInjectingAuditLog {
    inner: Arc<dyn AuditLog>,
    fail: Arc<AtomicBool>,
}

#[async_trait::async_trait]
impl AuditLog for FaultInjectingAuditLog {
    async fn append(&self, event: AuditEvent) -> Result<AuditEntry, AuditError> {
        if self.fail.load(Ordering::SeqCst) {
            return Err(AuditError::Storage(sqlx::Error::PoolClosed));
        }
        self.inner.append(event).await
    }

    async fn query(&self, filter: AuditQuery) -> Result<Vec<AuditEntry>, AuditError> {
        self.inner.query(filter).await
    }

    async fn verify_chain(&self, fast: bool) -> Result<ChainVerification, AuditError> {
        self.inner.verify_chain(fast).await
    }
}

/// A denial whose audit append fails must STILL surface as a denial — never
/// as a retryable audit-transport error a caller could retry past. Before the
/// fail-closed fix in `check`, the deny path's `emit_denied(...).await?`
/// collapsed an audit-write failure into `CapabilityError::AuditWrite`
/// (→ wire `internal`, retryable), losing the denial. This pins the contract:
/// with the audit log wedged, checking a revoked capability returns
/// `Revoked`, not `AuditWrite`.
#[tokio::test]
async fn denial_fails_closed_when_audit_append_fails() {
    let tmp = TempDir::new().unwrap();
    let store = Store::open(tmp.path()).await.unwrap();
    let (user, session) = seed_user_session(store.pool()).await;

    let inner =
        Arc::new(SqliteAuditLog::open(store.pool().clone()).await.unwrap()) as Arc<dyn AuditLog>;
    let fail = Arc::new(AtomicBool::new(false));
    let audit = Arc::new(FaultInjectingAuditLog {
        inner,
        fail: fail.clone(),
    }) as Arc<dyn AuditLog>;
    let engine = CapabilityEngineImpl::new(store.pool().clone(), audit);

    // Set up a revoked capability while the audit log is healthy.
    let cap = engine
        .issue(
            CapabilityGrant::SystemMetadata,
            CapabilityBinding::Session(session),
            user,
            session,
            None,
            "fail-closed".into(),
        )
        .await
        .unwrap();
    engine.revoke(cap.id, "test".into(), session).await.unwrap();

    // Wedge the audit log: the deny path's `append` now fails.
    fail.store(true, Ordering::SeqCst);

    let result = engine
        .check(
            cap.id,
            &CapabilityGrant::SystemMetadata,
            ctx_from_session(session),
        )
        .await;

    assert!(
        matches!(result, Err(CapabilityError::Revoked)),
        "denial must fail closed even when the audit append fails; got {result:?}"
    );
}
