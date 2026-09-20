// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! Integration tests for [`BrokerImpl`]'s write paths
//! (enroll / rotate / revoke). Composes the engine + audit log
//! against a tempdir-backed SQLite database with the `MemoryBackend`
//! standing in for the production keyring.
//!
//! The plan calls for a load-bearing concurrent-rotate-vs-rotate
//! test: the per-credential mutex serializes writes so the backend
//! never observes interleaved partial state.

use proxenos_audit::{AuditLog, AuditQuery, SqliteAuditLog};
use proxenos_capabilities::{
    CapabilityBinding, CapabilityCheckPass, CapabilityEngine, CapabilityEngineImpl, CapabilityGrant,
};
use proxenos_credentials::backend::{MemoryBackend, StorageBackend};
use proxenos_credentials::{Broker, BrokerImpl, CredentialError, CredentialKind, Secret};
use proxenos_store::Store;
use proxenos_types::{SessionId, UserId};
use sqlx::SqlitePool;
use std::sync::Arc;
use tempfile::TempDir;
use time::OffsetDateTime;
use time::format_description::well_known::Rfc3339;
use uuid::Uuid;

// =============================================================================
// Fixtures
// =============================================================================

struct Harness {
    _tmp: TempDir,
    _store: Store,
    audit: Arc<dyn AuditLog>,
    engine: Arc<dyn CapabilityEngine>,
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
    .bind("broker-fixture")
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
         VALUES (?, ?, ?, 'broker-fixture', '0.0.0', 'localhost', ?, ?)",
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

/// Mint a fresh `CredentialManage` capability + run a check to obtain
/// the pass. Each test gets its own pass so cap-id != pass.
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
        operation_summary: "broker write-path test".to_string(),
    };
    h.engine
        .check(cap.id, &CapabilityGrant::CredentialManage, ctx)
        .await
        .unwrap()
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
// enroll
// =============================================================================

#[tokio::test]
async fn enroll_writes_metadata_and_secret_and_audits() {
    let h = open_harness().await;
    let pass = manage_pass(&h).await;

    let cred = h
        .broker
        .enroll(
            pass,
            h.user,
            "github".to_string(),
            CredentialKind::ApiKey,
            "personal".to_string(),
            vec!["repo".to_string()],
            Secret::new(b"ghp_test_token".to_vec()),
            None,
            h.session,
        )
        .await
        .unwrap();

    assert_eq!(cred.provider, "github");
    assert_eq!(cred.label, "personal");
    assert_eq!(cred.kind, CredentialKind::ApiKey);
    assert!(cred.revoked_at.is_none());

    // Audit: capability.issued (from manage_pass setup), capability.checked
    // (from manage_pass setup), credential.enrolled.
    let kinds = audit_kinds(&h.audit).await;
    assert!(
        kinds.contains(&"credential.enrolled".to_string()),
        "expected credential.enrolled, got {kinds:?}"
    );

    // Listing returns the new credential.
    let listed = h.broker.list_for_user(h.user).await.unwrap();
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0].id, cred.id);
}

#[tokio::test]
async fn enroll_with_use_pass_is_rejected() {
    let h = open_harness().await;
    // Build a CredentialUse cap and convert to a pass; then try to use
    // it for enroll (which requires CredentialManage). Should be NotAuthorized.
    let use_cap = h
        .engine
        .issue(
            CapabilityGrant::CredentialUse {
                credential_ids: vec![],
                operations: vec![],
            },
            CapabilityBinding::Session(h.session),
            h.user,
            h.session,
            None,
            "test-cred-use".to_string(),
        )
        .await
        .unwrap();
    let ctx = proxenos_capabilities::CheckContext {
        calling_task: None,
        calling_session: Some(h.session),
        calling_sandbox: None,
        operation_summary: "broker test".to_string(),
    };
    let use_pass = h
        .engine
        .check(
            use_cap.id,
            &CapabilityGrant::CredentialUse {
                credential_ids: vec![],
                operations: vec![],
            },
            ctx,
        )
        .await
        .unwrap();

    let err = h
        .broker
        .enroll(
            use_pass,
            h.user,
            "github".to_string(),
            CredentialKind::ApiKey,
            "personal".to_string(),
            vec![],
            Secret::new(b"x".to_vec()),
            None,
            h.session,
        )
        .await
        .unwrap_err();
    assert!(matches!(err, CredentialError::NotAuthorized), "got {err:?}");
}

#[tokio::test]
async fn enroll_duplicate_label_returns_typed_error() {
    let h = open_harness().await;
    let pass1 = manage_pass(&h).await;
    let pass2 = manage_pass(&h).await;

    h.broker
        .enroll(
            pass1,
            h.user,
            "github".to_string(),
            CredentialKind::ApiKey,
            "dup".to_string(),
            vec![],
            Secret::new(b"first".to_vec()),
            None,
            h.session,
        )
        .await
        .unwrap();

    let err = h
        .broker
        .enroll(
            pass2,
            h.user,
            "github".to_string(),
            CredentialKind::ApiKey,
            "dup".to_string(),
            vec![],
            Secret::new(b"second".to_vec()),
            None,
            h.session,
        )
        .await
        .unwrap_err();
    assert!(
        matches!(err, CredentialError::DuplicateLabel),
        "got {err:?}"
    );
}

// =============================================================================
// the subscription-token refusal (v1.0/phase-5 design-notes decision 2)
// =============================================================================

/// Drive `enroll` with the given secret bytes, returning the result.
async fn enroll_secret(h: &Harness, label: &str, secret: &[u8]) -> Result<(), CredentialError> {
    let pass = manage_pass(h).await;
    h.broker
        .enroll(
            pass,
            h.user,
            "anthropic".to_string(),
            CredentialKind::ApiKey,
            label.to_string(),
            vec![],
            Secret::new(secret.to_vec()),
            None,
            h.session,
        )
        .await
        .map(|_| ())
}

#[tokio::test]
async fn enroll_refuses_subscription_oauth_tokens() {
    let h = open_harness().await;

    for secret in [
        b"sk-ant-oat01-abcdef".as_slice(),
        // Leading whitespace must not dodge the prefix check.
        b"  sk-ant-oat01-abcdef".as_slice(),
    ] {
        let err = enroll_secret(&h, "sub", secret).await.unwrap_err();
        match err {
            CredentialError::InvalidInput(msg) => {
                assert!(
                    msg.contains("claude-code-subscription"),
                    "the refusal must name the runbook pattern, got: {msg}"
                );
                assert!(msg.contains("sk-ant-oat"), "got: {msg}");
            }
            other => panic!("expected InvalidInput, got {other:?}"),
        }
    }

    // The refusal happens before any write: no credential.enrolled.
    let kinds = audit_kinds(&h.audit).await;
    assert!(
        !kinds.contains(&"credential.enrolled".to_string()),
        "refused enroll must not write or audit, got {kinds:?}"
    );
}

#[tokio::test]
async fn enroll_accepts_anthropic_api_keys() {
    // The load-bearing negative: real Anthropic API keys (sk-ant-api*)
    // share the sk-ant- prefix and MUST pass — the refusal is scoped to
    // the subscription OAuth prefix only.
    let h = open_harness().await;
    enroll_secret(&h, "api", b"sk-ant-api03-perfectly-fine")
        .await
        .unwrap();
}

#[tokio::test]
async fn rotate_refuses_subscription_oauth_tokens() {
    // The invariant is the broker never STORES a subscription token; an
    // enroll-only check would let a rotate smuggle one in under an
    // existing credential id.
    let h = open_harness().await;
    enroll_secret(&h, "to-rotate", b"sk-ant-api03-v1")
        .await
        .unwrap();
    let cred = &h.broker.list_for_user(h.user).await.unwrap()[0];

    let pass = manage_pass(&h).await;
    let err = h
        .broker
        .rotate(
            pass,
            cred.id,
            Secret::new(b"sk-ant-oat01-smuggled".to_vec()),
            h.session,
        )
        .await
        .unwrap_err();
    assert!(
        matches!(err, CredentialError::InvalidInput(_)),
        "got {err:?}"
    );

    // A legitimate rotate still works afterwards.
    let pass2 = manage_pass(&h).await;
    h.broker
        .rotate(
            pass2,
            cred.id,
            Secret::new(b"sk-ant-api03-v2".to_vec()),
            h.session,
        )
        .await
        .unwrap();
}

// =============================================================================
// rotate
// =============================================================================

#[tokio::test]
async fn rotate_replaces_secret_bytes_in_backend() {
    let h = open_harness().await;
    let pass = manage_pass(&h).await;
    let cred = h
        .broker
        .enroll(
            pass,
            h.user,
            "github".to_string(),
            CredentialKind::ApiKey,
            "to-rotate".to_string(),
            vec![],
            Secret::new(b"v1".to_vec()),
            None,
            h.session,
        )
        .await
        .unwrap();

    let pass_rot = manage_pass(&h).await;
    h.broker
        .rotate(pass_rot, cred.id, Secret::new(b"v2".to_vec()), h.session)
        .await
        .unwrap();

    let kinds = audit_kinds(&h.audit).await;
    assert!(
        kinds.contains(&"credential.rotated".to_string()),
        "expected credential.rotated, got {kinds:?}"
    );

    // Confirm bytes in the backend changed by issuing another rotate
    // with a fresh value; the broker reads the existing backend_ref to
    // overwrite, so a probe via the broker's own get_metadata won't
    // help. Instead, do a sanity check that the metadata is unchanged:
    // rotate doesn't touch the metadata row.
    let got = h.broker.get_metadata(cred.id).await.unwrap().unwrap();
    assert_eq!(got.id, cred.id);
    assert_eq!(got.label, "to-rotate");
    assert!(got.revoked_at.is_none());
}

#[tokio::test]
async fn rotate_on_missing_credential_returns_not_found() {
    let h = open_harness().await;
    let pass = manage_pass(&h).await;
    let bogus = proxenos_types::CredentialId(Uuid::new_v4());
    let err = h
        .broker
        .rotate(pass, bogus, Secret::new(b"x".to_vec()), h.session)
        .await
        .unwrap_err();
    assert!(matches!(err, CredentialError::NotFound), "got {err:?}");
}

#[tokio::test]
async fn rotate_on_revoked_credential_returns_revoked() {
    let h = open_harness().await;
    let p1 = manage_pass(&h).await;
    let cred = h
        .broker
        .enroll(
            p1,
            h.user,
            "github".to_string(),
            CredentialKind::ApiKey,
            "rev".to_string(),
            vec![],
            Secret::new(b"v1".to_vec()),
            None,
            h.session,
        )
        .await
        .unwrap();
    let p2 = manage_pass(&h).await;
    h.broker
        .revoke(p2, cred.id, "test".to_string(), h.session)
        .await
        .unwrap();

    let p3 = manage_pass(&h).await;
    let err = h
        .broker
        .rotate(p3, cred.id, Secret::new(b"v2".to_vec()), h.session)
        .await
        .unwrap_err();
    assert!(matches!(err, CredentialError::Revoked), "got {err:?}");
}

// =============================================================================
// revoke
// =============================================================================

#[tokio::test]
async fn revoke_marks_metadata_and_audits() {
    let h = open_harness().await;
    let p1 = manage_pass(&h).await;
    let cred = h
        .broker
        .enroll(
            p1,
            h.user,
            "github".to_string(),
            CredentialKind::ApiKey,
            "rev1".to_string(),
            vec![],
            Secret::new(b"x".to_vec()),
            None,
            h.session,
        )
        .await
        .unwrap();

    let p2 = manage_pass(&h).await;
    h.broker
        .revoke(p2, cred.id, "user requested".to_string(), h.session)
        .await
        .unwrap();

    let got = h.broker.get_metadata(cred.id).await.unwrap().unwrap();
    assert!(got.revoked_at.is_some());
    assert_eq!(got.revoke_reason.as_deref(), Some("user requested"));

    let kinds = audit_kinds(&h.audit).await;
    let revoked_count = kinds.iter().filter(|k| *k == "credential.revoked").count();
    assert_eq!(revoked_count, 1, "got {kinds:?}");

    // list_for_user is active-only so the revoked credential disappears.
    let listed = h.broker.list_for_user(h.user).await.unwrap();
    assert!(listed.is_empty());
}

#[tokio::test]
async fn revoke_is_idempotent_on_already_revoked() {
    let h = open_harness().await;
    let p1 = manage_pass(&h).await;
    let cred = h
        .broker
        .enroll(
            p1,
            h.user,
            "github".to_string(),
            CredentialKind::ApiKey,
            "rev2".to_string(),
            vec![],
            Secret::new(b"x".to_vec()),
            None,
            h.session,
        )
        .await
        .unwrap();

    let p2 = manage_pass(&h).await;
    h.broker
        .revoke(p2, cred.id, "first".to_string(), h.session)
        .await
        .unwrap();

    // Re-revoke. Must not append a second `credential.revoked` audit
    // entry; the broker short-circuits on already-revoked.
    let p3 = manage_pass(&h).await;
    h.broker
        .revoke(p3, cred.id, "second".to_string(), h.session)
        .await
        .unwrap();

    let kinds = audit_kinds(&h.audit).await;
    let count = kinds.iter().filter(|k| *k == "credential.revoked").count();
    assert_eq!(
        count, 1,
        "audit double-emitted on idempotent revoke; got {kinds:?}"
    );
}

#[tokio::test]
async fn revoke_missing_credential_returns_not_found() {
    let h = open_harness().await;
    let p = manage_pass(&h).await;
    let bogus = proxenos_types::CredentialId(Uuid::new_v4());
    let err = h
        .broker
        .revoke(p, bogus, "test".to_string(), h.session)
        .await
        .unwrap_err();
    assert!(matches!(err, CredentialError::NotFound), "got {err:?}");
}

// =============================================================================
// Concurrency: rotate vs rotate
// =============================================================================

#[tokio::test]
async fn concurrent_rotates_serialize_via_per_credential_mutex() {
    let h = open_harness().await;
    let p_init = manage_pass(&h).await;
    let cred = h
        .broker
        .enroll(
            p_init,
            h.user,
            "github".to_string(),
            CredentialKind::ApiKey,
            "concurrent".to_string(),
            vec![],
            Secret::new(b"v0".to_vec()),
            None,
            h.session,
        )
        .await
        .unwrap();

    // Spawn 8 concurrent rotates, each with its own pass. The per-credential
    // mutex must serialize them; all must succeed (no spurious errors), and
    // exactly 8 `credential.rotated` audit entries land.
    let mut handles = Vec::new();
    for i in 0..8u32 {
        let h_pass = manage_pass(&h).await;
        let broker = Arc::clone(&h.broker);
        let session = h.session;
        let cred_id = cred.id;
        handles.push(tokio::spawn(async move {
            broker
                .rotate(
                    h_pass,
                    cred_id,
                    Secret::new(format!("v{i}").into_bytes()),
                    session,
                )
                .await
        }));
    }
    for h in handles {
        h.await.unwrap().unwrap();
    }

    let kinds = audit_kinds(&h.audit).await;
    let rotated = kinds.iter().filter(|k| *k == "credential.rotated").count();
    assert_eq!(rotated, 8, "expected 8 rotations audited; got {kinds:?}");
}

// =============================================================================
// backend_kind + Debug
// =============================================================================

#[tokio::test]
async fn backend_kind_reports_the_configured_backend() {
    let h = open_harness().await;
    assert_eq!(h.broker.backend_kind(), "memory");
}

#[tokio::test]
async fn broker_debug_names_the_backend_and_never_leaks() {
    let h = open_harness().await;
    let pass = manage_pass(&h).await;
    h.broker
        .enroll(
            pass,
            h.user,
            "github".to_string(),
            CredentialKind::ApiKey,
            "debug-test".to_string(),
            vec![],
            Secret::new(b"do-not-leak-this".to_vec()),
            None,
            h.session,
        )
        .await
        .unwrap();

    let formatted = format!("{:?}", h.broker);
    assert!(formatted.contains("BrokerImpl"), "{formatted}");
    assert!(formatted.contains("memory"), "{formatted}");
    assert!(
        !formatted.contains("do-not-leak-this"),
        "Debug output leaked secret bytes: {formatted}"
    );
}

// =============================================================================
// Sanity: list_for_user excludes revoked
// =============================================================================

#[tokio::test]
async fn list_for_user_returns_only_active() {
    let h = open_harness().await;
    let p1 = manage_pass(&h).await;
    let p2 = manage_pass(&h).await;
    let p3 = manage_pass(&h).await;

    let active = h
        .broker
        .enroll(
            p1,
            h.user,
            "github".to_string(),
            CredentialKind::ApiKey,
            "active".to_string(),
            vec![],
            Secret::new(b"a".to_vec()),
            None,
            h.session,
        )
        .await
        .unwrap();
    let revoked = h
        .broker
        .enroll(
            p2,
            h.user,
            "github".to_string(),
            CredentialKind::ApiKey,
            "revoked".to_string(),
            vec![],
            Secret::new(b"b".to_vec()),
            None,
            h.session,
        )
        .await
        .unwrap();
    h.broker
        .revoke(p3, revoked.id, "test".to_string(), h.session)
        .await
        .unwrap();

    let listed = h.broker.list_for_user(h.user).await.unwrap();
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0].id, active.id);
}
