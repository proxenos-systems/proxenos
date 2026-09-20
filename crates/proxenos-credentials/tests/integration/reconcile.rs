// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! Integration tests for [`BrokerImpl::reconcile`]. Drives the
//! "metadata-says-active, backend-says-missing" orphan path and
//! confirms the audit emit semantics.

use proxenos_audit::{AuditLog, AuditQuery, SqliteAuditLog};
use proxenos_capabilities::{
    CapabilityBinding, CapabilityCheckPass, CapabilityEngine, CapabilityEngineImpl, CapabilityGrant,
};
use proxenos_credentials::backend::{MemoryBackend, StorageBackend};
use proxenos_credentials::{Broker, BrokerImpl, CredentialKind, CredentialStore, Secret};
use proxenos_store::Store;
use proxenos_types::{SessionId, UserId};
use sqlx::SqlitePool;
use std::sync::Arc;
use tempfile::TempDir;
use time::OffsetDateTime;
use time::format_description::well_known::Rfc3339;
use uuid::Uuid;

// =============================================================================
// Fixtures (mirror broker_writes.rs / broker_handles.rs)
// =============================================================================

struct Harness {
    _tmp: TempDir,
    _store: Store,
    audit: Arc<dyn AuditLog>,
    engine: Arc<dyn CapabilityEngine>,
    pool: SqlitePool,
    user: UserId,
    session: SessionId,
    broker: Arc<BrokerImpl>,
}

async fn open_harness() -> Harness {
    let tmp = TempDir::new().unwrap();
    let store = Store::open(tmp.path()).await.unwrap();
    let pool = store.pool().clone();
    let audit = Arc::new(SqliteAuditLog::open(pool.clone()).await.unwrap()) as Arc<dyn AuditLog>;
    let engine: Arc<dyn CapabilityEngine> =
        Arc::new(CapabilityEngineImpl::new(pool.clone(), Arc::clone(&audit)));
    let backend: Box<dyn StorageBackend> = Box::new(MemoryBackend::new());
    let (user, session) = seed_identity(&pool).await;
    let broker = Arc::new(BrokerImpl::new(
        pool.clone(),
        backend,
        Arc::clone(&engine),
        Arc::clone(&audit),
    ));
    Harness {
        _tmp: tmp,
        _store: store,
        audit,
        engine,
        pool,
        user,
        session,
        broker,
    }
}

async fn seed_identity(pool: &SqlitePool) -> (UserId, SessionId) {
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
    .bind("reconcile-fixture")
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
         VALUES (?, ?, ?, 'reconcile-fixture', '0.0.0', 'localhost', ?, ?)",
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

async fn manage_pass(h: &Harness) -> CapabilityCheckPass {
    let cap = h
        .engine
        .issue(
            CapabilityGrant::CredentialManage,
            CapabilityBinding::Session(h.session),
            h.user,
            h.session,
            None,
            "test-cred-manage".to_string(),
        )
        .await
        .unwrap();
    let ctx = proxenos_capabilities::CheckContext {
        calling_task: None,
        calling_session: Some(h.session),
        calling_sandbox: None,
        operation_summary: "reconcile test".to_string(),
    };
    h.engine
        .check(cap.id, &CapabilityGrant::CredentialManage, ctx)
        .await
        .unwrap()
}

// =============================================================================
// Tests
// =============================================================================

#[tokio::test]
async fn reconcile_on_clean_database_reports_zero_orphans() {
    let h = open_harness().await;
    // Enroll one credential normally.
    let p = manage_pass(&h).await;
    h.broker
        .enroll(
            p,
            h.user,
            "github".to_string(),
            CredentialKind::ApiKey,
            "clean".to_string(),
            vec![],
            Secret::new(b"x".to_vec()),
            None,
            h.session,
        )
        .await
        .unwrap();

    let report = h.broker.reconcile().await.unwrap();
    assert_eq!(report.probed, 1);
    assert_eq!(report.orphaned_revoked, 0);
}

#[tokio::test]
async fn reconcile_revokes_metadata_without_backend_entry() {
    let h = open_harness().await;

    // Insert a credential row directly via the store, bypassing the
    // broker -- so the metadata exists but the backend doesn't.
    let cstore = CredentialStore::new(h.pool.clone());
    let now = OffsetDateTime::now_utc();
    let cred = proxenos_credentials::Credential {
        id: proxenos_types::CredentialId(Uuid::new_v4()),
        owner_user: h.user,
        provider: "github".to_string(),
        kind: CredentialKind::ApiKey,
        label: "orphan".to_string(),
        scopes: vec![],
        created_at: now,
        last_used_at: None,
        expires_at: None,
        revoked_at: None,
        revoke_reason: None,
    };
    cstore
        .insert_credential(&cred, "memory", &cred.id.0.to_string())
        .await
        .unwrap();

    // Confirm the row is active before reconcile.
    let pre = h.broker.get_metadata(cred.id).await.unwrap().unwrap();
    assert!(pre.revoked_at.is_none());

    // Run reconcile. The backend has no matching entry, so this row
    // should be marked revoked.
    let report = h.broker.reconcile().await.unwrap();
    assert_eq!(report.probed, 1);
    assert_eq!(report.orphaned_revoked, 1);

    // Confirm the row is revoked with the canonical reason.
    let post = h.broker.get_metadata(cred.id).await.unwrap().unwrap();
    assert!(post.revoked_at.is_some());
    assert_eq!(
        post.revoke_reason.as_deref(),
        Some("orphaned: backend entry missing on startup")
    );

    // Audit chain has one credential.revoked entry with the same
    // reason.
    let entries = h.audit.query(AuditQuery::default()).await.unwrap();
    let revoked: Vec<_> = entries
        .iter()
        .filter(|e| e.event_kind == "credential.revoked")
        .collect();
    assert_eq!(revoked.len(), 1);
}

#[tokio::test]
async fn reconcile_is_idempotent_across_calls() {
    let h = open_harness().await;

    // Plant an orphan.
    let cstore = CredentialStore::new(h.pool.clone());
    let cred = proxenos_credentials::Credential {
        id: proxenos_types::CredentialId(Uuid::new_v4()),
        owner_user: h.user,
        provider: "github".to_string(),
        kind: CredentialKind::ApiKey,
        label: "orphan".to_string(),
        scopes: vec![],
        created_at: OffsetDateTime::now_utc(),
        last_used_at: None,
        expires_at: None,
        revoked_at: None,
        revoke_reason: None,
    };
    cstore
        .insert_credential(&cred, "memory", &cred.id.0.to_string())
        .await
        .unwrap();

    // First call revokes it.
    let r1 = h.broker.reconcile().await.unwrap();
    assert_eq!(r1.orphaned_revoked, 1);

    // Second call: the credential is now revoked, so
    // list_all_active_credentials skips it. probed should be 0.
    let r2 = h.broker.reconcile().await.unwrap();
    assert_eq!(r2.probed, 0);
    assert_eq!(r2.orphaned_revoked, 0);
}

#[tokio::test]
async fn reconcile_skips_credentials_with_other_backend_kind() {
    // A credential whose backend_kind doesn't match the configured
    // backend (e.g., "keyring"-backed credential when daemon was
    // started with --backend memory) is logged but not revoked.
    let h = open_harness().await;

    let cstore = CredentialStore::new(h.pool.clone());
    let cred = proxenos_credentials::Credential {
        id: proxenos_types::CredentialId(Uuid::new_v4()),
        owner_user: h.user,
        provider: "github".to_string(),
        kind: CredentialKind::ApiKey,
        label: "other-backend".to_string(),
        scopes: vec![],
        created_at: OffsetDateTime::now_utc(),
        last_used_at: None,
        expires_at: None,
        revoked_at: None,
        revoke_reason: None,
    };
    cstore
        .insert_credential(&cred, "keyring", "cred-stub-ref")
        .await
        .unwrap();

    let report = h.broker.reconcile().await.unwrap();
    // The credential is probed (counted in `probed`) but not
    // revoked.
    assert_eq!(report.probed, 1);
    assert_eq!(report.orphaned_revoked, 0);

    let still_active = h.broker.get_metadata(cred.id).await.unwrap().unwrap();
    assert!(still_active.revoked_at.is_none());
}

#[tokio::test]
async fn reconcile_mixed_orphan_and_clean_credentials() {
    let h = open_harness().await;

    // One healthy credential via the broker.
    let p = manage_pass(&h).await;
    let healthy = h
        .broker
        .enroll(
            p,
            h.user,
            "github".to_string(),
            CredentialKind::ApiKey,
            "healthy".to_string(),
            vec![],
            Secret::new(b"x".to_vec()),
            None,
            h.session,
        )
        .await
        .unwrap();

    // One orphan via direct store insertion.
    let cstore = CredentialStore::new(h.pool.clone());
    let orphan = proxenos_credentials::Credential {
        id: proxenos_types::CredentialId(Uuid::new_v4()),
        owner_user: h.user,
        provider: "gitlab".to_string(),
        kind: CredentialKind::ApiKey,
        label: "orphan".to_string(),
        scopes: vec![],
        created_at: OffsetDateTime::now_utc(),
        last_used_at: None,
        expires_at: None,
        revoked_at: None,
        revoke_reason: None,
    };
    cstore
        .insert_credential(&orphan, "memory", &orphan.id.0.to_string())
        .await
        .unwrap();

    let report = h.broker.reconcile().await.unwrap();
    assert_eq!(report.probed, 2);
    assert_eq!(report.orphaned_revoked, 1);

    // Healthy stays active.
    let h_meta = h.broker.get_metadata(healthy.id).await.unwrap().unwrap();
    assert!(h_meta.revoked_at.is_none());
    // Orphan is revoked.
    let o_meta = h.broker.get_metadata(orphan.id).await.unwrap().unwrap();
    assert!(o_meta.revoked_at.is_some());
}
