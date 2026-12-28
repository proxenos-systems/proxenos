// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! Integration tests for [`CapabilityEngineImpl`] composing
//! [`proxenos_audit::SqliteAuditLog`] with [`CapabilityStore`] over a
//! tempdir-backed [`proxenos_store::Store`].
//!
//! Verifies the full lifecycle (issue / attenuate / revoke / check),
//! every error path, and that the audit chain is intact afterwards.

use prost::Message;
use proxenos_audit::{
    AuditEntry, AuditError, AuditEvent, AuditLog, AuditQuery, ChainVerification, SqliteAuditLog,
};
use proxenos_capabilities::engine::{CapabilityEngine, CapabilityEngineImpl};
use proxenos_capabilities::store::CapabilityStore;
use proxenos_capabilities::{
    AgentApproval, BindingKind, CapabilityBinding, CapabilityError, CapabilityGrant,
    CapabilityTemplate, CheckContext, PathGlob,
};
use proxenos_proto::audit as audit_proto;
use proxenos_store::Store;
use proxenos_types::{CapabilityId, CapabilityTemplateId, SessionId, TaskId, UserId};
use sqlx::SqlitePool;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use tempfile::TempDir;
use time::OffsetDateTime;
use time::format_description::well_known::Rfc3339;
use uuid::Uuid;

// =============================================================================
// Fixtures
// =============================================================================

pub(crate) async fn open_engine() -> (TempDir, Store, CapabilityEngineImpl) {
    let tmp = TempDir::new().unwrap();
    let store = Store::open(tmp.path()).await.unwrap();
    let audit =
        Arc::new(SqliteAuditLog::open(store.pool().clone()).await.unwrap()) as Arc<dyn AuditLog>;
    let engine = CapabilityEngineImpl::new(store.pool().clone(), audit);
    (tmp, store, engine)
}

pub(crate) async fn seed_user_session(pool: &SqlitePool) -> (UserId, SessionId) {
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
        calling_session: Some(session),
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

#[tokio::test]
async fn attenuate_succeeds_under_a_parent_with_a_future_expiry() {
    // No existing attenuate test issues a parent WITH an expires_at set, so
    // the `exp <= now()` guard was only ever evaluated on `None` (never
    // entering the branch at all). A future expiry must not itself read as
    // already-expired.
    let (_tmp, store, engine) = open_engine().await;
    let (user, session) = seed_user_session(store.pool()).await;
    let future = OffsetDateTime::now_utc() + time::Duration::hours(1);

    let parent = engine
        .issue(
            CapabilityGrant::SystemMetadata,
            CapabilityBinding::Session(session),
            user,
            session,
            Some(future),
            "parent-future".into(),
        )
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
    assert!(
        result.is_ok(),
        "a parent with a FUTURE expiry must not itself read as expired: {result:?}"
    );
}

#[tokio::test]
async fn attenuate_emits_capability_attenuated_audit_with_the_binding_label() {
    let (_tmp, store, engine) = open_engine().await;
    let (user, session) = seed_user_session(store.pool()).await;
    let audit =
        Arc::new(SqliteAuditLog::open(store.pool().clone()).await.unwrap()) as Arc<dyn AuditLog>;

    let parent = engine
        .issue(
            CapabilityGrant::SystemMetadata,
            CapabilityBinding::Session(session),
            user,
            session,
            None,
            "parent".into(),
        )
        .await
        .unwrap();
    let child = engine
        .attenuate(
            parent.id,
            CapabilityGrant::SystemMetadata,
            CapabilityBinding::Session(session),
            session,
            None,
            "child".into(),
        )
        .await
        .unwrap();

    let entries: Vec<_> = audit
        .query(AuditQuery {
            event_kind: Some("capability.attenuated".into()),
            ..Default::default()
        })
        .await
        .unwrap();
    assert_eq!(entries.len(), 1, "attenuate must emit exactly one entry");
    let payload =
        audit_proto::CapabilityAttenuatedPayload::decode(entries[0].payload.as_slice()).unwrap();
    assert_eq!(payload.new_capability_id, child.id.0.to_string());
    assert_eq!(payload.parent_id, parent.id.0.to_string());
    assert_eq!(payload.grant_kind, "system_metadata");
    assert_eq!(
        payload.binding,
        proxenos_capabilities::binding_kind_str(BindingKind::SessionBound),
        "binding_label must render the ACTUAL binding kind, not a stub"
    );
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

    // The root's own entry carries the cascade total; every other entry
    // carries 0 — pins the `idx == 0` distinction, not just the count.
    let payloads: Vec<_> = revoked_audits
        .iter()
        .map(|e| audit_proto::CapabilityRevokedPayload::decode(e.payload.as_slice()).unwrap())
        .collect();
    let find = |id: CapabilityId| {
        payloads
            .iter()
            .find(|p| p.capability_id == id.0.to_string())
            .unwrap_or_else(|| panic!("no revoked audit for {id:?}"))
    };
    assert_eq!(find(root.id).cascade_count, 3);
    assert_eq!(find(mid.id).cascade_count, 0);
    assert_eq!(find(leaf.id).cascade_count, 0);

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

/// owed/release-readiness/t13/04: the revocation generation moves on BOTH
/// revocation writers, a descendant-only revoke included, and an issue does
/// not move it. A holder subscribed before its check re-checks on the move.
#[tokio::test]
async fn the_revocation_generation_moves_on_both_revoke_paths() {
    let (_tmp, store, engine) = open_engine().await;
    let (user, session) = seed_user_session(store.pool()).await;
    let mut revocations = engine.revocations();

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
    let child = engine
        .attenuate(
            root.id,
            CapabilityGrant::SystemMetadata,
            CapabilityBinding::Session(session),
            session,
            None,
            "child".into(),
        )
        .await
        .unwrap();
    assert!(
        !revocations.has_changed().unwrap(),
        "an issue is not a revocation"
    );

    engine
        .revoke(child.id, "descendant only".into(), session)
        .await
        .unwrap();
    assert!(revocations.has_changed().unwrap(), "`revoke` moves it");
    revocations.borrow_and_update();

    let n = engine
        .revoke_session_capabilities(session, "session close")
        .await
        .unwrap();
    assert_eq!(n, 1, "the root alone was still live");
    assert!(
        revocations.has_changed().unwrap(),
        "the session-close cascade moves it"
    );
}

/// Records the revocation generation at every `capability.revoked` append
/// (`owed/release-readiness/t13/04`, the PR review's ordering finding).
struct RevokeOrderProbe {
    inner: Arc<dyn AuditLog>,
    generation: std::sync::Mutex<Option<tokio::sync::watch::Receiver<u64>>>,
    at_revoked_rows: std::sync::Mutex<Vec<u64>>,
}

#[async_trait::async_trait]
impl AuditLog for RevokeOrderProbe {
    async fn append(&self, event: AuditEvent) -> Result<AuditEntry, AuditError> {
        if event.kind == "capability.revoked"
            && let Some(generation) = self.generation.lock().unwrap().as_ref()
        {
            let now = *generation.borrow();
            self.at_revoked_rows.lock().unwrap().push(now);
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

/// The generation moves once per revocation, after that revocation's
/// `capability.revoked` rows: `revoke` (a root plus its child) and each root
/// of a two-root session cascade. So a holder woken by a move records its
/// `capability.denied` after the rows it cites, and a tunnel under the first
/// root of a cascade is woken without waiting for the rest.
#[tokio::test]
async fn the_revocation_generation_moves_after_the_revoked_rows() {
    let tmp = TempDir::new().unwrap();
    let store = Store::open(tmp.path()).await.unwrap();
    let (user, session) = seed_user_session(store.pool()).await;
    let probe = Arc::new(RevokeOrderProbe {
        inner: Arc::new(SqliteAuditLog::open(store.pool().clone()).await.unwrap()),
        generation: std::sync::Mutex::new(None),
        at_revoked_rows: std::sync::Mutex::new(Vec::new()),
    });
    let engine = CapabilityEngineImpl::new(store.pool().clone(), probe.clone());
    let issue = |label: &'static str| {
        engine.issue(
            CapabilityGrant::SystemMetadata,
            CapabilityBinding::Session(session),
            user,
            session,
            None,
            label.into(),
        )
    };
    let root = issue("root").await.unwrap();
    engine
        .attenuate(
            root.id,
            CapabilityGrant::SystemMetadata,
            CapabilityBinding::Session(session),
            session,
            None,
            "child".into(),
        )
        .await
        .unwrap();
    issue("second root").await.unwrap();
    issue("third root").await.unwrap();
    *probe.generation.lock().unwrap() = Some(engine.revocations());

    assert_eq!(
        engine
            .revoke(root.id, "owner".into(), session)
            .await
            .unwrap(),
        2
    );
    assert_eq!(
        engine
            .revoke_session_capabilities(session, "session close")
            .await
            .unwrap(),
        2,
        "the two roots still live"
    );
    // Each row carries the generation from BEFORE its own revocation's move.
    assert_eq!(*probe.at_revoked_rows.lock().unwrap(), [0, 0, 1, 2]);
    assert_eq!(*engine.revocations().borrow(), 3, "one move per revocation");
}

/// A revocation whose audit append fails still moves the generation: its
/// rows committed, so a holder must re-check.
#[tokio::test]
async fn a_failed_revoked_append_still_moves_the_generation() {
    let tmp = TempDir::new().unwrap();
    let store = Store::open(tmp.path()).await.unwrap();
    let (user, session) = seed_user_session(store.pool()).await;
    let fail = Arc::new(AtomicBool::new(false));
    let audit = Arc::new(FaultInjectingAuditLog {
        inner: Arc::new(SqliteAuditLog::open(store.pool().clone()).await.unwrap()),
        fail: fail.clone(),
    });
    let engine = CapabilityEngineImpl::new(store.pool().clone(), audit);
    let mut observer = engine.revocations();
    let cap = engine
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
    fail.store(true, Ordering::SeqCst);
    assert!(
        engine
            .revoke(cap.id, "owner".into(), session)
            .await
            .is_err()
    );
    assert!(
        observer.has_changed().unwrap(),
        "the error exit moves it too"
    );
    assert!(
        engine
            .get(cap.id)
            .await
            .unwrap()
            .unwrap()
            .revoked_at
            .is_some()
    );
    assert_eq!(*observer.borrow_and_update(), 1, "one move");
}

/// `capability.revoked` rows, decoded to (capability id, actor user, actor
/// session), in chain order.
async fn revoked_rows(
    audit: &Arc<dyn AuditLog>,
) -> Vec<(String, Option<UserId>, Option<SessionId>)> {
    audit
        .query(AuditQuery {
            event_kind: Some("capability.revoked".into()),
            ..Default::default()
        })
        .await
        .unwrap()
        .into_iter()
        .map(|e| {
            let p = audit_proto::CapabilityRevokedPayload::decode(e.payload.as_slice()).unwrap();
            (p.capability_id, e.actor_user, e.actor_session)
        })
        .collect()
}

/// future/0156: a direct revoke's rows name the capability's OWNER and the
/// revoking session. The two come from different sessions (and users) here so
/// each is pinned on its own source: the owner from the row, the session from
/// the argument (the doors make the two one user — `handle_revoke_capability`
/// answers `not_found` to a non-owner).
#[tokio::test]
async fn a_revoke_rows_carry_the_owner_and_the_revoking_session() {
    let (_tmp, store, engine) = open_engine().await;
    let (owner, issuing) = seed_user_session(store.pool()).await;
    let (_, revoking) = seed_user_session(store.pool()).await;
    let audit =
        Arc::new(SqliteAuditLog::open(store.pool().clone()).await.unwrap()) as Arc<dyn AuditLog>;
    let root = engine
        .issue(
            CapabilityGrant::SystemMetadata,
            CapabilityBinding::User(owner),
            owner,
            issuing,
            None,
            "root".into(),
        )
        .await
        .unwrap();
    let child = engine
        .attenuate(
            root.id,
            CapabilityGrant::SystemMetadata,
            CapabilityBinding::User(owner),
            issuing,
            None,
            "child".into(),
        )
        .await
        .unwrap();

    assert_eq!(
        engine
            .revoke(root.id, "owner".into(), revoking)
            .await
            .unwrap(),
        2
    );

    let rows = revoked_rows(&audit).await;
    assert_eq!(rows.len(), 2);
    for id in [root.id, child.id] {
        let row = rows
            .iter()
            .find(|(cap, ..)| *cap == id.0.to_string())
            .unwrap_or_else(|| panic!("no row for {id:?}"));
        assert_eq!(row.1, Some(owner), "actor_user is the owner");
        assert_eq!(
            row.2,
            Some(revoking),
            "actor_session is the revoking session"
        );
    }
}

/// future/0156: a session close's rows name each root's owner beside the
/// closing session.
#[tokio::test]
async fn a_session_close_rows_carry_the_owner_and_the_session() {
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
    engine
        .attenuate(
            root.id,
            CapabilityGrant::SystemMetadata,
            CapabilityBinding::Session(session),
            session,
            None,
            "child".into(),
        )
        .await
        .unwrap();

    assert_eq!(
        engine
            .revoke_session_capabilities(session, "session close")
            .await
            .unwrap(),
        2
    );

    let rows = revoked_rows(&audit).await;
    assert_eq!(rows.len(), 2);
    for (cap, actor_user, actor_session) in rows {
        assert_eq!(actor_user, Some(user), "{cap}: actor_user is the owner");
        assert_eq!(actor_session, Some(session), "{cap}: actor_session");
    }
}

/// Fails the `capability.revoked` appends at the given 0-based ordinals and
/// delegates everything else.
struct FailRevokedAppends {
    inner: Arc<dyn AuditLog>,
    fail_at: &'static [usize],
    seen: AtomicUsize,
}

#[async_trait::async_trait]
impl AuditLog for FailRevokedAppends {
    async fn append(&self, event: AuditEvent) -> Result<AuditEntry, AuditError> {
        if event.kind == "capability.revoked"
            && self
                .fail_at
                .contains(&self.seen.fetch_add(1, Ordering::SeqCst))
        {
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

async fn fail_revoked_engine(
    fail_at: &'static [usize],
) -> (TempDir, Store, Arc<dyn AuditLog>, CapabilityEngineImpl) {
    let tmp = TempDir::new().unwrap();
    let store = Store::open(tmp.path()).await.unwrap();
    let audit: Arc<dyn AuditLog> = Arc::new(FailRevokedAppends {
        inner: Arc::new(SqliteAuditLog::open(store.pool().clone()).await.unwrap()),
        fail_at,
        seen: AtomicUsize::new(0),
    });
    let engine = CapabilityEngineImpl::new(store.pool().clone(), audit.clone());
    (tmp, store, audit, engine)
}

/// future/0156 (revoke wins): a failed row loses only itself. The root's row
/// fails; the revocation stands, the child's row still lands, and the caller
/// is told.
#[tokio::test]
async fn a_failed_row_does_not_skip_the_rest_of_the_cascade() {
    let (_tmp, store, audit, engine) = fail_revoked_engine(&[0]).await;
    let (user, session) = seed_user_session(store.pool()).await;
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
    let child = engine
        .attenuate(
            root.id,
            CapabilityGrant::SystemMetadata,
            CapabilityBinding::Session(session),
            session,
            None,
            "child".into(),
        )
        .await
        .unwrap();

    assert!(
        engine
            .revoke(root.id, "owner".into(), session)
            .await
            .is_err()
    );

    for id in [root.id, child.id] {
        assert!(engine.get(id).await.unwrap().unwrap().revoked_at.is_some());
    }
    let rows = revoked_rows(&audit).await;
    assert_eq!(rows.len(), 1, "only the failed row is missing");
    assert_eq!(rows[0].0, child.id.0.to_string());
}

/// owed/release-readiness/t13/15: a session close whose first root's row
/// fails still revokes the next root, moves the generation once per root and
/// returns the error. The close's read has no order, so the roots are told
/// apart by their state, never by issue order.
#[tokio::test]
async fn a_session_close_revokes_every_root_past_a_failed_one() {
    let (_tmp, store, audit, engine) = fail_revoked_engine(&[0]).await;
    let (user, session) = seed_user_session(store.pool()).await;
    let mut roots = Vec::new();
    for label in ["first root", "second root"] {
        roots.push(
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
                .unwrap()
                .id,
        );
    }
    let generation = engine.revocations();

    assert!(
        engine
            .revoke_session_capabilities(session, "session close")
            .await
            .is_err()
    );

    for id in &roots {
        assert!(
            engine.get(*id).await.unwrap().unwrap().revoked_at.is_some(),
            "every root is revoked"
        );
    }
    let rows = revoked_rows(&audit).await;
    assert_eq!(
        rows.len(),
        1,
        "one root's row was refused, the other's landed"
    );
    assert!(roots.iter().any(|id| rows[0].0 == id.0.to_string()));
    assert_eq!(*generation.borrow(), 2, "one move per root");
}

/// owed/release-readiness/t13/15: a session close whose walk of one root
/// fails (here a trigger refusing that root's `UPDATE`) still revokes the
/// other root and returns the error. The refused root stays live, with no row.
/// Run twice, refusing each of the two roots in turn, on two fresh stores
/// built by the same inserts: an early return past the failed walk leaves the
/// other root live only when the refused root is walked first. The close's read
/// declares no order; the pin relies on two identically built stores walking
/// the roots in the SAME order (SQLite's plan is deterministic for identical
/// state; today, insertion order), not on which order that is.
#[tokio::test]
async fn a_session_close_revokes_every_root_past_a_failed_walk() {
    for refuse in 0..2 {
        let (_tmp, store, engine) = open_engine().await;
        let (user, session) = seed_user_session(store.pool()).await;
        let audit = Arc::new(SqliteAuditLog::open(store.pool().clone()).await.unwrap())
            as Arc<dyn AuditLog>;
        let mut roots = Vec::new();
        for label in ["first root", "second root"] {
            roots.push(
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
                    .unwrap()
                    .id,
            );
        }
        let (refused, other) = (roots[refuse], roots[1 - refuse]);
        sqlx::query(sqlx::AssertSqlSafe(format!(
            "CREATE TRIGGER refuse_one_revoke BEFORE UPDATE OF revoked_at ON capabilities \
             WHEN OLD.id = '{}' BEGIN SELECT RAISE(ABORT, 'refused'); END",
            refused.0
        )))
        .execute(store.pool())
        .await
        .unwrap();

        assert!(
            engine
                .revoke_session_capabilities(session, "session close")
                .await
                .is_err(),
            "run {refuse}"
        );

        assert!(
            engine
                .get(refused)
                .await
                .unwrap()
                .unwrap()
                .revoked_at
                .is_none(),
            "run {refuse}: the refused root stays live"
        );
        assert!(
            engine
                .get(other)
                .await
                .unwrap()
                .unwrap()
                .revoked_at
                .is_some(),
            "run {refuse}: the other root is revoked past the failed walk"
        );
        let rows = revoked_rows(&audit).await;
        assert_eq!(rows.len(), 1, "run {refuse}");
        assert_eq!(rows[0].0, other.0.to_string(), "run {refuse}");
    }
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

/// gortyn/phase-6 (P6-18, O2 RULED): ONE presence check yields the rung the
/// engine judged — the HELD grant's, read in the same judgment — with no probe
/// (so no `capability.denied` row) and no later `get()`. A capability that is
/// not tag 28 reports none.
#[tokio::test]
async fn one_presence_check_reports_the_held_approval_rung_without_a_probe() {
    let (_tmp, store, engine) = open_engine().await;
    let (user, session) = seed_user_session(store.pool()).await;
    let audit =
        Arc::new(SqliteAuditLog::open(store.pool().clone()).await.unwrap()) as Arc<dyn AuditLog>;

    for (held, reported) in [
        (AgentApproval::Deny, Some(AgentApproval::Deny)),
        (AgentApproval::Prompt, Some(AgentApproval::Prompt)),
    ] {
        let cap = engine
            .issue(
                CapabilityGrant::AgentBrokering { approval: held },
                CapabilityBinding::Session(session),
                user,
                session,
                None,
                "agent".into(),
            )
            .await
            .unwrap();
        let pass = engine
            .check(
                cap.id,
                &CapabilityGrant::agent_brokering_presence(),
                ctx_from_session(session),
            )
            .await
            .expect("either rung satisfies presence");
        assert_eq!(pass.agent_approval(), reported);
    }
    let other = engine
        .issue(
            CapabilityGrant::SystemMetadata,
            CapabilityBinding::Session(session),
            user,
            session,
            None,
            "meta".into(),
        )
        .await
        .unwrap();
    let pass = engine
        .check(
            other.id,
            &CapabilityGrant::SystemMetadata,
            ctx_from_session(session),
        )
        .await
        .unwrap();
    assert_eq!(pass.agent_approval(), None, "not a tag-28 grant");

    let kinds = audit_kinds(&audit).await;
    assert_eq!(
        kinds.iter().filter(|k| *k == "capability.checked").count(),
        3,
        "one check each"
    );
    assert!(
        !kinds.iter().any(|k| k == "capability.denied"),
        "learning the rung wrote no denial"
    );
}

/// gortyn/phase-6 (P6-18): a `Deny` grant can neither SATISFY a `Prompt`
/// requirement nor ATTENUATE to one; a `Prompt` grant attenuates down.
#[tokio::test]
async fn a_deny_grant_neither_satisfies_nor_attenuates_to_prompt() {
    let (_tmp, store, engine) = open_engine().await;
    let (user, session) = seed_user_session(store.pool()).await;
    let prompt = CapabilityGrant::AgentBrokering {
        approval: AgentApproval::Prompt,
    };
    let deny = engine
        .issue(
            CapabilityGrant::agent_brokering_presence(),
            CapabilityBinding::Session(session),
            user,
            session,
            None,
            "deny".into(),
        )
        .await
        .unwrap();
    assert!(matches!(
        engine
            .check(deny.id, &prompt, ctx_from_session(session))
            .await,
        Err(CapabilityError::GrantExceeded)
    ));
    assert!(matches!(
        engine
            .attenuate(
                deny.id,
                prompt.clone(),
                CapabilityBinding::Session(session),
                session,
                None,
                "widened".into(),
            )
            .await,
        Err(CapabilityError::AttenuationOverreach)
    ));

    let asker = engine
        .issue(
            prompt,
            CapabilityBinding::Session(session),
            user,
            session,
            None,
            "prompt".into(),
        )
        .await
        .unwrap();
    let narrowed = engine
        .attenuate(
            asker.id,
            CapabilityGrant::agent_brokering_presence(),
            CapabilityBinding::Session(session),
            session,
            None,
            "narrowed".into(),
        )
        .await
        .expect("prompt attenuates to deny");
    assert_eq!(narrowed.grant, CapabilityGrant::agent_brokering_presence());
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

#[tokio::test]
async fn check_task_bound_capability_requires_matching_task() {
    // Every existing check_* test uses a SESSION-bound capability; the
    // TASK-bound arm of check_binding (a separate match guard) had no
    // coverage at all.
    let (_tmp, store, engine) = open_engine().await;
    let (user, session) = seed_user_session(store.pool()).await;
    let task = TaskId(Uuid::new_v4());
    let other_task = TaskId(Uuid::new_v4());

    let cap = engine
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

    let ok_ctx = CheckContext {
        calling_task: Some(task),
        calling_session: Some(session),
        calling_sandbox: None,
        operation_summary: "match".into(),
    };
    engine
        .check(cap.id, &CapabilityGrant::TaskManage, ok_ctx)
        .await
        .expect("a matching calling_task must pass");

    let wrong_ctx = CheckContext {
        calling_task: Some(other_task),
        calling_session: Some(session),
        calling_sandbox: None,
        operation_summary: "mismatch".into(),
    };
    let result = engine
        .check(cap.id, &CapabilityGrant::TaskManage, wrong_ctx)
        .await;
    assert!(matches!(result, Err(CapabilityError::BindingMismatch)));

    let none_ctx = CheckContext {
        calling_task: None,
        calling_session: Some(session),
        calling_sandbox: None,
        operation_summary: "absent".into(),
    };
    let result2 = engine
        .check(cap.id, &CapabilityGrant::TaskManage, none_ctx)
        .await;
    assert!(matches!(result2, Err(CapabilityError::BindingMismatch)));
}

#[tokio::test]
async fn check_audit_sequence_increases_across_calls() {
    // The existing happy-path test only asserts `audit_sequence() > 0`,
    // which a constant-1 stub also satisfies on a fresh store (issue()
    // already wrote entry 1, so the first check's real sequence is 2). Two
    // checks in a row is the boundary a constant return cannot pass.
    let (_tmp, store, engine) = open_engine().await;
    let (user, session) = seed_user_session(store.pool()).await;

    let cap = engine
        .issue(
            CapabilityGrant::SystemMetadata,
            CapabilityBinding::Session(session),
            user,
            session,
            None,
            "seq".into(),
        )
        .await
        .unwrap();

    let first = engine
        .check(
            cap.id,
            &CapabilityGrant::SystemMetadata,
            ctx_from_session(session),
        )
        .await
        .unwrap();
    let second = engine
        .check(
            cap.id,
            &CapabilityGrant::SystemMetadata,
            ctx_from_session(session),
        )
        .await
        .unwrap();
    assert!(
        second.audit_sequence() > first.audit_sequence(),
        "each check's audit_sequence must reference its OWN entry, not a \
         fixed value: first={}, second={}",
        first.audit_sequence(),
        second.audit_sequence()
    );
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

#[tokio::test]
async fn list_for_session_returns_bound_capabilities() {
    // The third list_for_* method — list_for_user and list_for_task both
    // have coverage above, list_for_session had none.
    let (_tmp, store, engine) = open_engine().await;
    let (user, session) = seed_user_session(store.pool()).await;

    engine
        .issue(
            CapabilityGrant::SystemMetadata,
            CapabilityBinding::Session(session),
            user,
            session,
            None,
            "a".into(),
        )
        .await
        .unwrap();
    engine
        .issue(
            CapabilityGrant::TaskManage,
            CapabilityBinding::Session(session),
            user,
            session,
            None,
            "b".into(),
        )
        .await
        .unwrap();

    let caps = engine.list_for_session(session).await.unwrap();
    assert_eq!(caps.len(), 2);
    assert!(caps.iter().all(|c| c.bound_to_session == Some(session)));
}

// =============================================================================
// issue_from_template / find_session_template /
// instantiate_session_capabilities / revoke_session_capabilities
//
// None of these four methods had ANY coverage before M5 — the survivor
// list is almost entirely whole-body stub replacements
// (`Ok(vec![])`/`Ok(None)`/`Ok(0)`), which is exactly what "never called"
// looks like under mutation.
// =============================================================================

#[tokio::test]
async fn issue_from_template_happy_path_binds_and_labels() {
    let (_tmp, store, engine) = open_engine().await;
    let (user, session) = seed_user_session(store.pool()).await;
    let cap_store = CapabilityStore::new(store.pool().clone());
    let tpl = CapabilityTemplate {
        id: CapabilityTemplateId(Uuid::new_v4()),
        role_id: "owner".into(),
        grant: CapabilityGrant::SystemMetadata,
        binding_kind: BindingKind::SessionBound,
        label_prefix: "owner.system_metadata.".into(),
        introduced_in_version: "0.0.1".into(),
    };
    cap_store
        .insert_template(&tpl, OffsetDateTime::now_utc())
        .await
        .unwrap();

    let cap = engine
        .issue_from_template(tpl.id, CapabilityBinding::Session(session), user, session)
        .await
        .unwrap();
    assert_eq!(cap.grant, CapabilityGrant::SystemMetadata);
    assert_eq!(cap.bound_to_session, Some(session));
    assert_eq!(
        cap.label,
        format!("owner.system_metadata.{}", session.0),
        "label_uniquifier must render the actual session id"
    );
}

#[tokio::test]
async fn issue_from_template_rejects_binding_kind_mismatch() {
    let (_tmp, store, engine) = open_engine().await;
    let (user, session) = seed_user_session(store.pool()).await;
    let cap_store = CapabilityStore::new(store.pool().clone());
    let tpl = CapabilityTemplate {
        id: CapabilityTemplateId(Uuid::new_v4()),
        role_id: "owner".into(),
        grant: CapabilityGrant::TaskManage,
        binding_kind: BindingKind::TaskBound,
        label_prefix: "owner.task_manage.".into(),
        introduced_in_version: "0.0.1".into(),
    };
    cap_store
        .insert_template(&tpl, OffsetDateTime::now_utc())
        .await
        .unwrap();

    // A SESSION binding against a TASK-bound template must be refused.
    let result = engine
        .issue_from_template(tpl.id, CapabilityBinding::Session(session), user, session)
        .await;
    assert!(matches!(result, Err(CapabilityError::InvalidBinding(_))));
}

#[tokio::test]
async fn find_session_template_matches_role_and_grant_kind() {
    let (_tmp, store, engine) = open_engine().await;
    let cap_store = CapabilityStore::new(store.pool().clone());
    let tpl = CapabilityTemplate {
        id: CapabilityTemplateId(Uuid::new_v4()),
        role_id: "owner".into(),
        grant: CapabilityGrant::sandbox_lifecycle_all(),
        binding_kind: BindingKind::SessionBound,
        label_prefix: "owner.sandbox_lifecycle.".into(),
        introduced_in_version: "0.0.1".into(),
    };
    cap_store
        .insert_template(&tpl, OffsetDateTime::now_utc())
        .await
        .unwrap();

    let found = engine
        .find_session_template("owner", "sandbox_lifecycle")
        .await
        .unwrap();
    assert_eq!(
        found.map(|t| t.id),
        Some(tpl.id),
        "must find the matching template"
    );

    let wrong_kind = engine
        .find_session_template("owner", "task_manage")
        .await
        .unwrap();
    assert!(
        wrong_kind.is_none(),
        "a different grant_kind must not match"
    );

    let wrong_role = engine
        .find_session_template("observer", "sandbox_lifecycle")
        .await
        .unwrap();
    assert!(wrong_role.is_none(), "a different role must not match");
}

#[tokio::test]
async fn instantiate_session_capabilities_issues_one_per_session_bound_template() {
    let (_tmp, store, engine) = open_engine().await;
    let (user, session) = seed_user_session(store.pool()).await;
    let cap_store = CapabilityStore::new(store.pool().clone());

    let session_tpl = CapabilityTemplate {
        id: CapabilityTemplateId(Uuid::new_v4()),
        role_id: "observer".into(),
        grant: CapabilityGrant::SystemMetadata,
        binding_kind: BindingKind::SessionBound,
        label_prefix: "observer.system_metadata.".into(),
        introduced_in_version: "0.0.1".into(),
    };
    let task_tpl = CapabilityTemplate {
        id: CapabilityTemplateId(Uuid::new_v4()),
        role_id: "observer".into(),
        grant: CapabilityGrant::TaskManage,
        binding_kind: BindingKind::TaskBound,
        label_prefix: "observer.task_manage.".into(),
        introduced_in_version: "0.0.1".into(),
    };
    cap_store
        .insert_template(&session_tpl, OffsetDateTime::now_utc())
        .await
        .unwrap();
    cap_store
        .insert_template(&task_tpl, OffsetDateTime::now_utc())
        .await
        .unwrap();

    let issued = engine
        .instantiate_session_capabilities(
            &["observer".to_string(), "unknown-role".to_string()],
            user,
            session,
        )
        .await
        .unwrap();
    assert_eq!(
        issued.len(),
        1,
        "only the session-bound template instantiates; the task-bound \
         template and the unknown role both contribute zero"
    );
    let cap = engine.get(issued[0]).await.unwrap().unwrap();
    assert_eq!(cap.grant, CapabilityGrant::SystemMetadata);
    assert_eq!(cap.bound_to_session, Some(session));
}

#[tokio::test]
async fn revoke_session_capabilities_revokes_only_this_sessions_roots_and_cascades() {
    let (_tmp, store, engine) = open_engine().await;
    let (user, session) = seed_user_session(store.pool()).await;
    let audit =
        Arc::new(SqliteAuditLog::open(store.pool().clone()).await.unwrap()) as Arc<dyn AuditLog>;

    // Root A with an attenuated child, both bound to `session`.
    let root_a = engine
        .issue(
            CapabilityGrant::SystemMetadata,
            CapabilityBinding::Session(session),
            user,
            session,
            None,
            "root-a".into(),
        )
        .await
        .unwrap();
    let child_a = engine
        .attenuate(
            root_a.id,
            CapabilityGrant::SystemMetadata,
            CapabilityBinding::Session(session),
            session,
            None,
            "child-a".into(),
        )
        .await
        .unwrap();
    // A second, standalone root in the same session.
    let root_b = engine
        .issue(
            CapabilityGrant::TaskManage,
            CapabilityBinding::Session(session),
            user,
            session,
            None,
            "root-b".into(),
        )
        .await
        .unwrap();

    // A capability in a DIFFERENT session must survive untouched.
    let (_user2, other_session) = seed_user_session(store.pool()).await;
    let other = engine
        .issue(
            CapabilityGrant::SystemMetadata,
            CapabilityBinding::Session(other_session),
            user,
            other_session,
            None,
            "other".into(),
        )
        .await
        .unwrap();

    let count = engine
        .revoke_session_capabilities(session, "session close")
        .await
        .unwrap();
    assert_eq!(
        count, 3,
        "root_a's cascade (root_a + child_a = 2) plus root_b (1) = 3"
    );

    for id in [root_a.id, child_a.id, root_b.id] {
        let row = engine.get(id).await.unwrap().unwrap();
        assert!(row.revoked_at.is_some(), "{id:?} must be revoked");
    }
    let other_row = engine.get(other.id).await.unwrap().unwrap();
    assert!(
        other_row.revoked_at.is_none(),
        "a capability in a different session must survive"
    );

    // The root of each cascade carries the real count; the rest carry 0 —
    // pins the `idx == 0` distinction in THIS function's own audit loop,
    // independent of `revoke`'s (tested separately above).
    let payloads: Vec<_> = audit
        .query(AuditQuery {
            event_kind: Some("capability.revoked".into()),
            ..Default::default()
        })
        .await
        .unwrap()
        .iter()
        .map(|e| audit_proto::CapabilityRevokedPayload::decode(e.payload.as_slice()).unwrap())
        .collect();
    let find = |id: CapabilityId| {
        payloads
            .iter()
            .find(|p| p.capability_id == id.0.to_string())
            .unwrap_or_else(|| panic!("no revoked audit for {id:?}"))
    };
    assert_eq!(find(root_a.id).cascade_count, 2);
    assert_eq!(find(child_a.id).cascade_count, 0);
    assert_eq!(find(root_b.id).cascade_count, 1);
}

#[tokio::test]
async fn a_session_close_revokes_the_live_child_of_an_already_revoked_root() {
    // The close reads LIVE rows only, so a root revoked without its child (the
    // store's non-cascading primitive; no production path does it) leaves
    // that child with no live parent: it is a root of its own, and must not
    // stay live under a closed session (owed/release-readiness/t13/15).
    //
    // The revoked root itself must not be walked again. Its child in ANOTHER
    // session shows that: only a walk FROM the root reaches it, so it stays
    // live, whatever order the rows are read in.
    let (_tmp, store, engine) = open_engine().await;
    let (user, session) = seed_user_session(store.pool()).await;
    let (_, other_session) = seed_user_session(store.pool()).await;
    let cap_store = CapabilityStore::new(store.pool().clone());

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
    let child = engine
        .attenuate(
            root.id,
            CapabilityGrant::SystemMetadata,
            CapabilityBinding::Session(session),
            session,
            None,
            "child".into(),
        )
        .await
        .unwrap();
    let elsewhere = engine
        .attenuate(
            root.id,
            CapabilityGrant::SystemMetadata,
            CapabilityBinding::Session(other_session),
            session,
            None,
            "child in another session".into(),
        )
        .await
        .unwrap();

    // Revoke ONLY the root directly (no cascade) — a partially-revoked
    // subtree, reachable via the store's non-cascading primitive.
    cap_store
        .mark_revoked(root.id, OffsetDateTime::now_utc(), "solo")
        .await
        .unwrap();

    let audit =
        Arc::new(SqliteAuditLog::open(store.pool().clone()).await.unwrap()) as Arc<dyn AuditLog>;
    let count = engine
        .revoke_session_capabilities(session, "session close")
        .await
        .unwrap();

    assert_eq!(count, 1, "this session's child alone");
    let root_row = engine.get(root.id).await.unwrap().unwrap();
    assert_eq!(root_row.revoke_reason.as_deref(), Some("solo"));
    let child_row = engine.get(child.id).await.unwrap().unwrap();
    assert_eq!(child_row.revoke_reason.as_deref(), Some("session close"));
    assert!(
        engine
            .get(elsewhere.id)
            .await
            .unwrap()
            .unwrap()
            .revoked_at
            .is_none(),
        "the revoked root was not walked again"
    );
    let rows = revoked_rows(&audit).await;
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].0, child.id.0.to_string());
}

/// owed/release-readiness/t13/15: a row whose grant this build cannot decode
/// (one written by a newer daemon, say) does not stop its session's close. The
/// close never reads a grant, so that row is revoked with the rest.
#[tokio::test]
async fn a_session_close_revokes_past_a_grant_it_cannot_decode() {
    let (_tmp, store, engine) = open_engine().await;
    let (user, session) = seed_user_session(store.pool()).await;
    let mut ids = Vec::new();
    for label in ["before", "undecodable", "after"] {
        ids.push(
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
                .unwrap()
                .id,
        );
    }
    sqlx::query(
        "UPDATE capabilities SET grant_kind = 'from_a_newer_daemon', grant_payload = X'FF' \
         WHERE id = ?",
    )
    .bind(ids[1].0.to_string())
    .execute(store.pool())
    .await
    .unwrap();
    assert!(
        engine.list_for_session(session).await.is_err(),
        "the fixture: this row fails the session's listing"
    );

    assert_eq!(
        engine
            .revoke_session_capabilities(session, "session close")
            .await
            .unwrap(),
        3
    );
    assert_eq!(live_in_session(&store, session).await, Vec::<String>::new());
}

/// owed/release-readiness/t13/15: a row whose owner cannot be read (text that
/// is not a UUID, or no text at all) cannot name its owner on a
/// `capability.revoked` row, so the close skips it, revokes the rest, and
/// returns the error. The skipped row's child is revoked too: with no readable
/// parent it is a root of its own.
#[tokio::test]
async fn a_session_close_revokes_past_a_row_it_cannot_read() {
    for (stored, error) in [
        ("'not-a-uuid'", "stored owner_user is not a UUID"),
        ("X'FF'", "error occurred while decoding column"),
    ] {
        let (_tmp, store, engine) = open_engine().await;
        let (user, session) = seed_user_session(store.pool()).await;
        let issue = |label: &str| {
            engine.issue(
                CapabilityGrant::SystemMetadata,
                CapabilityBinding::Session(session),
                user,
                session,
                None,
                label.into(),
            )
        };
        issue("before").await.unwrap();
        let damaged = issue("damaged").await.unwrap();
        engine
            .attenuate(
                damaged.id,
                CapabilityGrant::SystemMetadata,
                CapabilityBinding::Session(session),
                session,
                None,
                "child of the damaged row".into(),
            )
            .await
            .unwrap();
        issue("after").await.unwrap();
        damage(&store, damaged.id, "owner_user", stored).await;

        let closed = engine
            .revoke_session_capabilities(session, "session close")
            .await
            .unwrap_err();
        assert!(
            closed.to_string().contains(error),
            "{stored}: the damaged row's own error, got {closed:?}"
        );
        assert_eq!(
            live_in_session(&store, session).await,
            ["damaged"],
            "{stored}: every other row is revoked"
        );
    }
}

/// Store `stored`, a SQL literal, in `column` of `id`'s row, as damage could.
/// These columns have foreign keys, so only a connection with enforcement off
/// can (as in `malformed_uuid_columns_report_their_own_context`); it goes back
/// to the pool with enforcement on again.
async fn damage(store: &Store, id: CapabilityId, column: &str, stored: &str) {
    let mut conn = store.pool().acquire().await.unwrap();
    for sql in [
        "PRAGMA foreign_keys = OFF".to_string(),
        format!(
            "UPDATE capabilities SET {column} = {stored} WHERE id = '{}'",
            id.0
        ),
        "PRAGMA foreign_keys = ON".to_string(),
    ] {
        sqlx::query(sqlx::AssertSqlSafe(sql))
            .execute(&mut *conn)
            .await
            .unwrap();
    }
}

/// owed/release-readiness/t13/15: a row whose parent id alone cannot be read
/// is walked as a root, so the close revokes it and its child in another
/// session, which no other walk reaches. The error is still returned.
#[tokio::test]
async fn a_session_close_revokes_a_row_whose_parent_id_it_cannot_read() {
    for (stored, error) in [
        ("'not-a-uuid'", "stored capability parent_id is not a UUID"),
        ("X'FF'", "error occurred while decoding column"),
    ] {
        let (_tmp, store, engine) = open_engine().await;
        let (user, session) = seed_user_session(store.pool()).await;
        let (_, other_session) = seed_user_session(store.pool()).await;
        let damaged = close_fixture_cap(&engine, user, session, "damaged").await;
        close_fixture_child(&engine, damaged, session, other_session, "child").await;
        damage(&store, damaged, "parent_id", stored).await;

        let closed = engine
            .revoke_session_capabilities(session, "session close")
            .await
            .unwrap_err();

        assert!(
            closed.to_string().contains(error),
            "{stored}: the damaged column's own error, got {closed:?}"
        );
        for session in [session, other_session] {
            assert_eq!(
                live_in_session(&store, session).await,
                Vec::<String>::new(),
                "{stored}"
            );
        }
    }
}

/// owed/release-readiness/t13/15: damaged parent ids can leave a live row with
/// no root above it: one that is its own parent, or two that name each other.
/// The close revokes them, and a child in another session, all the same.
#[tokio::test]
async fn a_session_close_revokes_a_parent_loop_that_has_no_root() {
    for looped in [1, 2] {
        let (_tmp, store, engine) = open_engine().await;
        let (user, session) = seed_user_session(store.pool()).await;
        let (_, other_session) = seed_user_session(store.pool()).await;
        let mut ids = Vec::new();
        for _ in 0..looped {
            ids.push(close_fixture_cap(&engine, user, session, "in the loop").await);
        }
        close_fixture_child(&engine, ids[0], session, other_session, "child").await;
        for (i, id) in ids.iter().enumerate() {
            damage_parent(&store, *id, ids[(i + 1) % looped]).await;
        }

        let count = engine
            .revoke_session_capabilities(session, "session close")
            .await
            .unwrap();

        assert_eq!(count as usize, looped + 1, "a loop of {looped}");
        for session in [session, other_session] {
            assert_eq!(
                live_in_session(&store, session).await,
                Vec::<String>::new(),
                "a loop of {looped}"
            );
        }
    }
}

/// owed/release-readiness/t13/15: one unreadable id fails the walk from every
/// row above it. The close then tries the rows below the root one by one, so a
/// sound child does not stay live with the root, whether it is tried before or
/// after the row whose own walk fails, and whether the id is text that is not a
/// UUID or no text at all.
#[tokio::test]
async fn a_session_close_revokes_the_sound_child_of_a_root_it_cannot_revoke() {
    for (stored, error) in [
        ("'not-a-uuid'", "stored capability id is not a UUID"),
        ("X'FF'", "error occurred while decoding column"),
    ] {
        for order in [["middle", "sound"], ["sound", "middle"]] {
            let (_tmp, store, engine) = open_engine().await;
            let (user, session) = seed_user_session(store.pool()).await;
            let root = close_fixture_cap(&engine, user, session, "root").await;
            let mut middle = root;
            for label in order {
                let id = close_fixture_child(&engine, root, session, session, label).await;
                if label == "middle" {
                    middle = id;
                }
            }
            let unreadable =
                close_fixture_child(&engine, middle, session, session, "unreadable").await;
            damage(&store, unreadable, "id", stored).await;

            let closed = engine
                .revoke_session_capabilities(session, "session close")
                .await
                .unwrap_err();

            assert!(closed.to_string().contains(error), "{stored}: {closed:?}");
            let mut live = live_in_session(&store, session).await;
            live.sort();
            assert_eq!(
                live,
                ["middle", "root", "unreadable"],
                "{stored}, {order:?}: the sound child is revoked"
            );
        }
    }
}

/// Past the roots, the close stops at the first walk the database fails: with
/// the database locked, each try waits out the busy timeout while the close
/// holds every mint out. (A damaged row does not stop it: the test above.)
/// Three rows that are their own parents have no root, and a trigger refuses
/// one of them, each in turn. The close's read declares no order; what each
/// run leaves live says how far it got, and together they must be one row, two
/// and three, whichever order it is.
#[tokio::test]
async fn a_session_close_stops_past_the_roots_when_the_database_fails() {
    let mut left = Vec::new();
    for refused in 0..3 {
        let (_tmp, store, engine) = open_engine().await;
        let (user, session) = seed_user_session(store.pool()).await;
        let mut ids = Vec::new();
        for _ in 0..3 {
            let id = close_fixture_cap(&engine, user, session, "its own parent").await;
            damage_parent(&store, id, id).await;
            ids.push(id);
        }
        sqlx::query(sqlx::AssertSqlSafe(format!(
            "CREATE TRIGGER refuse_one_revoke BEFORE UPDATE OF revoked_at ON capabilities \
             WHEN OLD.id = '{}' BEGIN SELECT RAISE(ABORT, 'refused'); END",
            ids[refused].0
        )))
        .execute(store.pool())
        .await
        .unwrap();

        let closed = engine
            .revoke_session_capabilities(session, "session close")
            .await
            .unwrap_err();

        assert!(closed.to_string().contains("refused"), "{closed:?}");
        left.push(live_in_session(&store, session).await.len());
    }
    left.sort();
    assert_eq!(left, [1, 2, 3], "nothing is tried after the refused walk");
}

/// A live capability bound to `session`.
async fn close_fixture_cap(
    engine: &CapabilityEngineImpl,
    user: UserId,
    session: SessionId,
    label: &str,
) -> CapabilityId {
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
        .unwrap()
        .id
}

/// A live child of `parent`, attenuated in `session` and bound to `bound_to`.
async fn close_fixture_child(
    engine: &CapabilityEngineImpl,
    parent: CapabilityId,
    session: SessionId,
    bound_to: SessionId,
    label: &str,
) -> CapabilityId {
    engine
        .attenuate(
            parent,
            CapabilityGrant::SystemMetadata,
            CapabilityBinding::Session(bound_to),
            session,
            None,
            label.into(),
        )
        .await
        .unwrap()
        .id
}

/// How long a walk over a parent loop may take before its test fails. A walk
/// that ends takes milliseconds.
const WALK_LIMIT: std::time::Duration = std::time::Duration::from_secs(10);

/// Make `parent` the stored parent of `id`, as a damaged row could: no mint
/// makes a loop, since a parent is always older than its child.
async fn damage_parent(store: &Store, id: CapabilityId, parent: CapabilityId) {
    sqlx::query("UPDATE capabilities SET parent_id = ? WHERE id = ?")
        .bind(parent.0.to_string())
        .bind(id.0.to_string())
        .execute(store.pool())
        .await
        .unwrap();
}

/// A session close ends when a damaged parent id loops through a capability
/// already revoked. The loop's live row has no live parent, so the close walks
/// from it; a walk that never ended would hold the write lock and the seal.
#[tokio::test]
async fn a_session_close_ends_on_a_parent_loop_through_a_revoked_child() {
    let (_tmp, store, engine) = open_engine().await;
    let (user, session) = seed_user_session(store.pool()).await;
    let parent = engine
        .issue(
            CapabilityGrant::SystemMetadata,
            CapabilityBinding::Session(session),
            user,
            session,
            None,
            "parent".into(),
        )
        .await
        .unwrap();
    let child = engine
        .attenuate(
            parent.id,
            CapabilityGrant::SystemMetadata,
            CapabilityBinding::Session(session),
            session,
            None,
            "child".into(),
        )
        .await
        .unwrap();
    engine
        .revoke(child.id, "alone".into(), session)
        .await
        .unwrap();
    damage_parent(&store, parent.id, child.id).await;

    let count = tokio::time::timeout(
        WALK_LIMIT,
        engine.revoke_session_capabilities(session, "session close"),
    )
    .await
    .expect("the close ends")
    .unwrap();

    assert_eq!(count, 1, "the live row alone");
    assert_eq!(live_in_session(&store, session).await, Vec::<String>::new());
    let reason = async |id| engine.get(id).await.unwrap().unwrap().revoke_reason;
    assert_eq!(reason(parent.id).await.as_deref(), Some("session close"));
    assert_eq!(reason(child.id).await.as_deref(), Some("alone"));
}

/// A direct revoke of a capability whose damaged row names itself as its
/// parent ends, and revokes it and its child once each.
#[tokio::test]
async fn a_revoke_of_a_capability_that_is_its_own_parent_ends() {
    let (_tmp, store, engine) = open_engine().await;
    let (user, session) = seed_user_session(store.pool()).await;
    let audit =
        Arc::new(SqliteAuditLog::open(store.pool().clone()).await.unwrap()) as Arc<dyn AuditLog>;
    let own_parent = engine
        .issue(
            CapabilityGrant::SystemMetadata,
            CapabilityBinding::Session(session),
            user,
            session,
            None,
            "its own parent".into(),
        )
        .await
        .unwrap();
    let child = engine
        .attenuate(
            own_parent.id,
            CapabilityGrant::SystemMetadata,
            CapabilityBinding::Session(session),
            session,
            None,
            "child".into(),
        )
        .await
        .unwrap();
    damage_parent(&store, own_parent.id, own_parent.id).await;

    let count = tokio::time::timeout(
        WALK_LIMIT,
        engine.revoke(own_parent.id, "revoked".into(), session),
    )
    .await
    .expect("the revoke ends")
    .unwrap();

    assert_eq!(count, 2);
    assert_eq!(live_in_session(&store, session).await, Vec::<String>::new());
    let rows: Vec<String> = revoked_rows(&audit)
        .await
        .into_iter()
        .map(|r| r.0)
        .collect();
    assert_eq!(
        rows,
        [own_parent.id.0.to_string(), child.id.0.to_string()],
        "one row each, the revoked capability first"
    );
}

/// The labels of `session`'s live capabilities, read without decoding them.
async fn live_in_session(store: &Store, session: SessionId) -> Vec<String> {
    sqlx::query_scalar(
        "SELECT label FROM capabilities WHERE bound_to_session = ? AND revoked_at IS NULL",
    )
    .bind(session.0.to_string())
    .fetch_all(store.pool())
    .await
    .unwrap()
}

#[tokio::test]
async fn revoke_session_capabilities_treats_a_cross_session_parent_as_this_sessions_root() {
    // The `!session_cap_ids.contains(&parent)` half of the roots filter:
    // a capability whose PARENT belongs to a different session has no
    // local ancestor to inherit revocation from, so it must be treated as
    // a root of THIS session — the inverted (missing-`!`) reading would
    // exclude it instead, since its parent genuinely is absent from
    // `session_cap_ids`.
    let (_tmp, store, engine) = open_engine().await;
    let (user, session) = seed_user_session(store.pool()).await;
    let (_user2, other_session) = seed_user_session(store.pool()).await;

    let parent = engine
        .issue(
            CapabilityGrant::SystemMetadata,
            CapabilityBinding::Session(other_session),
            user,
            other_session,
            None,
            "parent-elsewhere".into(),
        )
        .await
        .unwrap();
    let child = engine
        .attenuate(
            parent.id,
            CapabilityGrant::SystemMetadata,
            CapabilityBinding::Session(session),
            session,
            None,
            "child-here".into(),
        )
        .await
        .unwrap();

    let count = engine
        .revoke_session_capabilities(session, "close")
        .await
        .unwrap();
    assert_eq!(
        count, 1,
        "the child has no LOCAL parent, so it is this session's root"
    );
    let child_row = engine.get(child.id).await.unwrap().unwrap();
    assert!(
        child_row.revoked_at.is_some(),
        "a cap whose parent belongs to another session must still be \
         revoked when THIS session closes"
    );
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

/// The BASELINE for gortyn/4.4's `calling_session: Option` change: every row a
/// SESSIONED caller writes must stay byte-identical, actor columns included.
///
/// Written and greened BEFORE the field became an `Option`. Widening the deny
/// path's attribution for sessioned callers would pin a cross-user attempt on
/// its victim, so the one thing this test must never tolerate is
/// `capability.denied` acquiring an `actor_user` when a session is present.
#[tokio::test]
async fn a_sessioned_check_writes_the_rows_it_always_wrote() {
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
            "baseline".into(),
        )
        .await
        .unwrap();

    // ---- the PASS row ----
    engine
        .check(
            cap.id,
            &CapabilityGrant::SystemMetadata,
            ctx_from_session(session),
        )
        .await
        .expect("a sessioned check of its own session-bound capability passes");

    let checked: Vec<AuditEntry> = audit
        .query(AuditQuery {
            event_kind: Some("capability.checked".into()),
            ..Default::default()
        })
        .await
        .unwrap();
    assert_eq!(checked.len(), 1);
    let row = &checked[0];
    assert_eq!(row.actor_user, Some(user), "the owner names the pass");
    assert_eq!(row.actor_session, Some(session));
    assert_eq!(row.actor_task, None);
    assert_eq!(row.actor_sandbox, None);
    assert_eq!(
        row.payload,
        audit_proto::CapabilityCheckedPayload {
            capability_id: cap.id.0.to_string(),
            required_grant_kind: "system_metadata".to_string(),
            calling_task: String::new(),
            calling_session: session.0.to_string(),
            calling_sandbox: String::new(),
            operation_summary: "engine integration test".to_string(),
        }
        .encode_to_vec(),
        "the checked payload is byte-identical"
    );

    // ---- the DENIAL row ----
    engine
        .revoke(cap.id, "baseline".into(), session)
        .await
        .unwrap();
    let denied_result = engine
        .check(
            cap.id,
            &CapabilityGrant::SystemMetadata,
            ctx_from_session(session),
        )
        .await;
    assert!(matches!(denied_result, Err(CapabilityError::Revoked)));

    let denied: Vec<AuditEntry> = audit
        .query(AuditQuery {
            event_kind: Some("capability.denied".into()),
            ..Default::default()
        })
        .await
        .unwrap();
    assert_eq!(denied.len(), 1);
    let row = &denied[0];
    assert_eq!(
        row.actor_user, None,
        "a SESSIONED denial names no user — a cross-user attempt must never be \
         pinned on its victim"
    );
    assert_eq!(row.actor_session, Some(session));
    assert_eq!(row.actor_task, None);
    assert_eq!(row.actor_sandbox, None);
    assert_eq!(
        row.payload,
        audit_proto::CapabilityDeniedPayload {
            capability_id: cap.id.0.to_string(),
            required_grant_kind: "system_metadata".to_string(),
            reason: "revoked".to_string(),
            calling_task: String::new(),
            calling_session: session.0.to_string(),
            calling_sandbox: String::new(),
        }
        .encode_to_vec(),
        "the denied payload is byte-identical"
    );
}

/// The session-less context gortyn/4.4's host-side agent door presents: the
/// caller reached a uid-checked socket, not a session-opening handshake.
fn ctx_without_session() -> CheckContext {
    CheckContext {
        calling_task: None,
        calling_session: None,
        calling_sandbox: None,
        operation_summary: "engine integration test".into(),
    }
}

/// Absence never satisfies a binding. This is the one line in the change where
/// a wrong edit is a security bug rather than a compile error: writing
/// `if let Some(c) = ctx.calling_session && c != bound_session` would let a
/// session-less caller pass a capability bound to someone's live session.
///
/// It also pins the other half of P4-49: a session-less denial about an
/// EXISTING capability names that capability's owner, because there is no
/// other local principal to name and its ownership is what reached the door.
#[tokio::test]
async fn a_session_bound_capability_checked_with_no_session_is_a_binding_mismatch() {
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
            "session-bound".into(),
        )
        .await
        .unwrap();

    let result = engine
        .check(
            cap.id,
            &CapabilityGrant::SystemMetadata,
            ctx_without_session(),
        )
        .await;
    assert!(
        matches!(result, Err(CapabilityError::BindingMismatch)),
        "a session-bound capability must not be usable without a session"
    );

    let denied: Vec<AuditEntry> = audit
        .query(AuditQuery {
            event_kind: Some("capability.denied".into()),
            ..Default::default()
        })
        .await
        .unwrap();
    assert_eq!(denied.len(), 1);
    assert_eq!(
        denied[0].actor_user,
        Some(user),
        "a SESSION-LESS denial about an existing capability names its owner"
    );
    assert_eq!(denied[0].actor_session, None);
    let payload = audit_proto::CapabilityDeniedPayload::decode(&denied[0].payload[..]).unwrap();
    assert_eq!(payload.reason, "binding_mismatch");
    assert_eq!(payload.capability_id, cap.id.0.to_string());
    assert_eq!(
        payload.calling_session, "",
        "the absent session is the empty string, as `calling_task` and \
         `calling_sandbox` already are"
    );
}

/// The User-bound arm of `check_binding` had NO coverage before this commit —
/// no test in the repo had ever issued a User-bound capability and checked it.
/// It is the arm gortyn/4.4's owner-armed pair rides.
#[tokio::test]
async fn a_user_bound_capability_checked_with_no_session_passes_attributed_to_its_owner() {
    let (_tmp, store, engine) = open_engine().await;
    let (user, session) = seed_user_session(store.pool()).await;
    let audit =
        Arc::new(SqliteAuditLog::open(store.pool().clone()).await.unwrap()) as Arc<dyn AuditLog>;

    let cap = engine
        .issue(
            CapabilityGrant::SystemMetadata,
            CapabilityBinding::User(user),
            user,
            session,
            None,
            "user-bound".into(),
        )
        .await
        .unwrap();

    engine
        .check(
            cap.id,
            &CapabilityGrant::SystemMetadata,
            ctx_without_session(),
        )
        .await
        .expect("a user-bound capability is usable without a session");

    let checked: Vec<AuditEntry> = audit
        .query(AuditQuery {
            event_kind: Some("capability.checked".into()),
            ..Default::default()
        })
        .await
        .unwrap();
    assert_eq!(checked.len(), 1);
    assert_eq!(checked[0].actor_user, Some(user));
    assert_eq!(checked[0].actor_session, None);
    let payload = audit_proto::CapabilityCheckedPayload::decode(&checked[0].payload[..]).unwrap();
    assert_eq!(
        payload.calling_session, "",
        "an absent session must not render as a nil UUID — the column is empty"
    );
}

/// The same capability through the ordinary IPC path is unchanged: the pass
/// row still carries the session. A `None` in the payload builder would have
/// silently dropped it for EVERY caller.
#[tokio::test]
async fn a_user_bound_capability_checked_with_a_session_is_unchanged() {
    let (_tmp, store, engine) = open_engine().await;
    let (user, session) = seed_user_session(store.pool()).await;
    let audit =
        Arc::new(SqliteAuditLog::open(store.pool().clone()).await.unwrap()) as Arc<dyn AuditLog>;

    let cap = engine
        .issue(
            CapabilityGrant::SystemMetadata,
            CapabilityBinding::User(user),
            user,
            session,
            None,
            "user-bound".into(),
        )
        .await
        .unwrap();

    engine
        .check(
            cap.id,
            &CapabilityGrant::SystemMetadata,
            ctx_from_session(session),
        )
        .await
        .unwrap();

    let checked: Vec<AuditEntry> = audit
        .query(AuditQuery {
            event_kind: Some("capability.checked".into()),
            ..Default::default()
        })
        .await
        .unwrap();
    assert_eq!(checked.len(), 1);
    assert_eq!(checked[0].actor_session, Some(session));
    let payload = audit_proto::CapabilityCheckedPayload::decode(&checked[0].payload[..]).unwrap();
    assert_eq!(payload.calling_session, session.0.to_string());
}

/// The task arm is orthogonal to the session arm: dropping the session must
/// not turn a task binding into a free pass.
#[tokio::test]
async fn a_task_bound_capability_checked_with_no_session_still_binds_on_its_task() {
    let (_tmp, store, engine) = open_engine().await;
    let (user, session) = seed_user_session(store.pool()).await;
    let task = TaskId(Uuid::new_v4());
    let other_task = TaskId(Uuid::new_v4());

    let cap = engine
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
        .check(
            cap.id,
            &CapabilityGrant::TaskManage,
            CheckContext {
                calling_task: Some(task),
                calling_session: None,
                calling_sandbox: None,
                operation_summary: "match, no session".into(),
            },
        )
        .await
        .expect("a matching task passes without a session");

    for (label, calling_task) in [("wrong task", Some(other_task)), ("no task", None)] {
        let result = engine
            .check(
                cap.id,
                &CapabilityGrant::TaskManage,
                CheckContext {
                    calling_task,
                    calling_session: None,
                    calling_sandbox: None,
                    operation_summary: label.into(),
                },
            )
            .await;
        assert!(
            matches!(result, Err(CapabilityError::BindingMismatch)),
            "{label} must still be a binding mismatch with no session"
        );
    }
}

// =============================================================================
// gortyn/5.1 P5-1a — decode stays lenient for the fleet-seat shape rule
// =============================================================================

/// A pre-rule `*.mesh` `NetworkPolicy` row (`recipe register --ssh` and
/// `IssueCapability` accepted such rows until the rule) still LISTS, and its
/// session's close revokes EVERY capability in the session — the reason the
/// rule is kept out of `AllowedDestination::new` and decode. One row that
/// failed to decode would fail `list_by_session` whole. The session's close
/// no longer reads grants (owed/release-readiness/t13/15), so it would still
/// revoke.
///
/// The policy is built by struct literal, not through `new`, so the fixture
/// stays a legacy row even under a splice that moves the rule into `new`.
#[tokio::test]
async fn a_pre_rule_mesh_policy_row_lists_and_its_session_close_revokes_everything() {
    use proxenos_capabilities::{AllowedDestination, DnsHostPattern, NetworkPolicy, Protocol};
    let (_tmp, store, engine) = open_engine().await;
    let (user, session) = seed_user_session(store.pool()).await;
    let legacy = CapabilityGrant::NetworkPolicy(NetworkPolicy {
        allowed_destinations: vec![AllowedDestination {
            host_pattern: DnsHostPattern::parse("*.mesh").unwrap(),
            ports: vec![],
            protocols: vec![Protocol::Ssh],
            allow_private_addresses: false,
        }],
        allow_http: false,
        mitm_enabled: false,
        bandwidth_cap_bps: None,
    });
    let issue = |grant: CapabilityGrant, label: &str| {
        engine.issue(
            grant,
            CapabilityBinding::Session(session),
            user,
            session,
            None,
            label.into(),
        )
    };
    let before = issue(CapabilityGrant::SystemMetadata, "before")
        .await
        .unwrap();
    let row = issue(legacy.clone(), "legacy").await.unwrap();
    let after = issue(CapabilityGrant::SystemMetadata, "after")
        .await
        .unwrap();

    let cap_store = CapabilityStore::new(store.pool().clone());
    let listed = cap_store
        .list_by_session(session)
        .await
        .expect("one pre-rule row never fails the session listing");
    assert!(listed.iter().any(|c| c.id == row.id && c.grant == legacy));
    assert_eq!(
        cap_store.list_by_user(user).await.unwrap().len(),
        3,
        "the user listing decodes the row too"
    );

    assert_eq!(
        engine
            .revoke_session_capabilities(session, "session close")
            .await
            .unwrap(),
        3
    );
    for id in [before.id, row.id, after.id] {
        assert!(
            engine.get(id).await.unwrap().unwrap().revoked_at.is_some(),
            "{id:?} revoked at session close"
        );
    }
}
