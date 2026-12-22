// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! Integration tests for [`BrokerImpl`]'s handle paths
//! (issue_handle / revoke_handle / use_handle / use_handle_from_sandbox).
//!
//! Composes the engine + audit log against a tempdir-backed SQLite
//! database with the `MemoryBackend` standing in for the production
//! keyring.
//!
//! Load-bearing tests:
//! - **post_issuance_capability_revoke_invalidates_handle** — proves
//!   the broker re-checks `authorizing_capability` on every
//!   `use_handle`, not just at issue time.
//! - **concurrent_use_respects_use_count_limit** — 10 parallel
//!   `use_handle` calls against `use_count_limit = 3`; exactly 3
//!   succeed.
//! - **use_handle_from_sandbox_attribution** — sandbox audit field
//!   is populated and distinguishable from regular `use_handle`.

use proxenos_audit::{AuditLog, AuditQuery, SqliteAuditLog};
use proxenos_capabilities::{
    CapabilityBinding, CapabilityCheckPass, CapabilityEngine, CapabilityEngineImpl,
    CapabilityGrant, CredentialOperation,
};
use proxenos_credentials::backend::{MemoryBackend, StorageBackend};
use proxenos_credentials::{
    Broker, BrokerImpl, Credential, CredentialError, CredentialKind, Secret,
};
use proxenos_store::Store;
use proxenos_types::{CredentialId, HandleId, SessionId, TaskId, UserId};
use sqlx::SqlitePool;
use std::sync::Arc;
use std::time::Duration;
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

/// Insert a `sandboxes` row directly via raw SQL so audit entries
/// referencing a `SandboxId` satisfy the `audit_entries.actor_sandbox`
/// FK introduced by Phase 4 / migration 0002. Returns the new
/// `SandboxId`. Used by `use_handle_from_sandbox_attribution` --
/// the broker emits `handle.used` audit with `actor_sandbox` set
/// to the supplied id, and the FK now demands a real row.
async fn seed_sandbox(
    pool: &SqlitePool,
    owner: UserId,
    session: SessionId,
    authorizing_capability: proxenos_types::CapabilityId,
) -> proxenos_types::SandboxId {
    let now = OffsetDateTime::now_utc().format(&Rfc3339).unwrap();
    let id = Uuid::new_v4();
    sqlx::query(
        "INSERT INTO sandboxes (\
            id, kind, name, owner_user, owning_task, created_by_session, \
            authorizing_capability, spec_payload, limits_payload, \
            wasm_module_id, backend_handle, effective_cpu_millicores, \
            created_at, terminated_at, termination_reason, label) \
         VALUES (?, 'native_linux', 'fixture-sandbox', ?, NULL, ?, ?, X'00', X'00', \
                 NULL, NULL, 0, ?, NULL, NULL, 'fixture')",
    )
    .bind(id.to_string())
    .bind(owner.0.to_string())
    .bind(session.0.to_string())
    .bind(authorizing_capability.0.to_string())
    .bind(&now)
    .execute(pool)
    .await
    .unwrap();
    proxenos_types::SandboxId(id)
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
    .bind("handle-fixture")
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
         VALUES (?, ?, ?, 'handle-fixture', '0.0.0', 'localhost', ?, ?)",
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
        operation_summary: "broker handle test".to_string(),
    };
    h.engine
        .check(cap.id, &CapabilityGrant::CredentialManage, ctx)
        .await
        .unwrap()
}

/// Issue a `CredentialUse { credential_ids: [cred], operations }`
/// capability + check it to obtain the pass.
async fn use_pass(
    h: &Harness,
    cred: CredentialId,
    operations: Vec<CredentialOperation>,
) -> (CapabilityCheckPass, proxenos_types::CapabilityId) {
    let grant = CapabilityGrant::CredentialUse {
        credential_ids: vec![cred],
        operations: operations.clone(),
    };
    let cap = h
        .engine
        .issue(
            grant.clone(),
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
        operation_summary: "broker handle test".to_string(),
    };
    let pass = h.engine.check(cap.id, &grant, ctx).await.unwrap();
    (pass, cap.id)
}

async fn enroll_test_credential(h: &Harness, label: &str, secret: &[u8]) -> Credential {
    let pass = manage_pass(h).await;
    h.broker
        .enroll(
            pass,
            h.user,
            "github".to_string(),
            CredentialKind::ApiKey,
            label.to_string(),
            vec![],
            Secret::new(secret.to_vec()),
            None,
            h.session,
        )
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
// issue_handle
// =============================================================================

#[tokio::test]
async fn issue_handle_writes_row_and_audits() {
    let h = open_harness().await;
    let cred = enroll_test_credential(&h, "issue-test", b"token-bytes").await;
    let (pass, _cap_id) = use_pass(&h, cred.id, vec![CredentialOperation::HttpAuthBearer]).await;

    let handle = h
        .broker
        .issue_handle(
            pass,
            cred.id,
            None,
            Some(h.session),
            vec![CredentialOperation::HttpAuthBearer],
            Duration::from_secs(60),
            Some(5),
            h.session,
        )
        .await
        .unwrap();

    assert_eq!(handle.credential_id, cred.id);
    assert_eq!(handle.granted_to_session, Some(h.session));
    assert_eq!(handle.granted_to_task, None);
    assert_eq!(handle.use_count, 0);
    assert_eq!(handle.use_count_limit, Some(5));

    let kinds = audit_kinds(&h.audit).await;
    assert!(
        kinds.contains(&"handle.issued".to_string()),
        "expected handle.issued, got {kinds:?}"
    );
}

/// Repo-correctness hardening R9, the BROKER half (the kernel's dispatch door
/// range-checks first; this makes the broker total for any caller).
///
/// Two arms, and they fail differently pre-fix:
///
/// - `u64::MAX` casts to `-1i64`, so `now + Duration::seconds(-1)` is in the
///   PAST — an already-expired handle was minted and `Ok`'d, not refused.
/// - Past `OffsetDateTime`'s year-9999 ceiling, `impl Add<Duration>` is
///   `checked_add(..).expect("resulting value is out of range")` — a PANIC.
#[tokio::test]
async fn an_out_of_range_ttl_is_a_typed_refusal_never_an_expired_handle() {
    let h = open_harness().await;
    let cred = enroll_test_credential(&h, "ttl-range", b"token-bytes").await;

    for ttl in [
        Duration::from_secs(u64::MAX),
        // Comfortably past year 9999 (~2.5e11 s from now) without wrapping i64.
        Duration::from_secs(1 << 60),
    ] {
        let (pass, _cap_id) =
            use_pass(&h, cred.id, vec![CredentialOperation::HttpAuthBearer]).await;
        let err = h
            .broker
            .issue_handle(
                pass,
                cred.id,
                None,
                Some(h.session),
                vec![CredentialOperation::HttpAuthBearer],
                ttl,
                None,
                h.session,
            )
            .await
            .expect_err("an out-of-range ttl must refuse, never mint or panic");
        assert!(
            matches!(err, CredentialError::InvalidInput(m) if m.contains("ttl_seconds")),
            "got {err:?}"
        );
    }
}

#[tokio::test]
async fn issue_handle_with_manage_pass_is_rejected() {
    // CredentialManage is not enough -- issue_handle requires
    // CredentialUse.
    let h = open_harness().await;
    let cred = enroll_test_credential(&h, "wrong-pass", b"x").await;
    let manage = manage_pass(&h).await;

    let err = h
        .broker
        .issue_handle(
            manage,
            cred.id,
            None,
            Some(h.session),
            vec![CredentialOperation::HttpAuthBearer],
            Duration::from_secs(60),
            None,
            h.session,
        )
        .await
        .unwrap_err();
    assert!(matches!(err, CredentialError::NotAuthorized), "got {err:?}");
}

/// owed/release-readiness/t13/19: a pass made before its capability expired
/// mints no handle, and leaves no row and no `handle.issued`.
#[tokio::test]
async fn issue_handle_with_a_pass_whose_capability_has_expired_is_rejected() {
    let h = open_harness().await;
    let cred = enroll_test_credential(&h, "expired-pass", b"x").await;
    let (pass, cap_id) = use_pass(&h, cred.id, vec![CredentialOperation::HttpAuthBearer]).await;
    // Its expiry passes between the check and the mint.
    sqlx::query("UPDATE capabilities SET expires_at = ? WHERE id = ?")
        .bind(OffsetDateTime::now_utc().format(&Rfc3339).unwrap())
        .bind(cap_id.0.to_string())
        .execute(&h.pool)
        .await
        .unwrap();

    let err = h
        .broker
        .issue_handle(
            pass,
            cred.id,
            None,
            Some(h.session),
            vec![CredentialOperation::HttpAuthBearer],
            Duration::from_secs(60),
            None,
            h.session,
        )
        .await
        .unwrap_err();
    assert!(matches!(err, CredentialError::NotAuthorized), "got {err:?}");
    let rows: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM credential_handles")
        .fetch_one(&h.pool)
        .await
        .unwrap();
    assert_eq!(rows, 0, "no handle row");
    let kinds = audit_kinds(&h.audit).await;
    assert!(!kinds.iter().any(|k| k == "handle.issued"), "{kinds:?}");
}

/// owed/release-readiness/t13/19: a pass made before its capability was revoked
/// mints no handle, and leaves no row and no `handle.issued`.
#[tokio::test]
async fn issue_handle_with_a_pass_whose_capability_was_revoked_is_rejected() {
    let h = open_harness().await;
    let cred = enroll_test_credential(&h, "revoked-pass", b"x").await;
    let (pass, cap_id) = use_pass(&h, cred.id, vec![CredentialOperation::HttpAuthBearer]).await;
    h.engine
        .revoke(cap_id, "test".to_string(), h.session)
        .await
        .unwrap();

    let err = h
        .broker
        .issue_handle(
            pass,
            cred.id,
            None,
            Some(h.session),
            vec![CredentialOperation::HttpAuthBearer],
            Duration::from_secs(60),
            None,
            h.session,
        )
        .await
        .unwrap_err();
    assert!(matches!(err, CredentialError::NotAuthorized), "got {err:?}");
    let rows: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM credential_handles")
        .fetch_one(&h.pool)
        .await
        .unwrap();
    assert_eq!(rows, 0, "no handle row");
    let kinds = audit_kinds(&h.audit).await;
    assert!(!kinds.iter().any(|k| k == "handle.issued"), "{kinds:?}");
}

#[tokio::test]
async fn issue_handle_for_different_credential_id_is_rejected() {
    // The pass authorizes cred_a, but the caller tries to bind to
    // cred_b. pass_covers_credential_and_ops catches this.
    let h = open_harness().await;
    let cred_a = enroll_test_credential(&h, "a", b"a").await;
    let cred_b = enroll_test_credential(&h, "b", b"b").await;

    let (pass, _) = use_pass(&h, cred_a.id, vec![CredentialOperation::HttpAuthBearer]).await;

    let err = h
        .broker
        .issue_handle(
            pass,
            cred_b.id,
            None,
            Some(h.session),
            vec![CredentialOperation::HttpAuthBearer],
            Duration::from_secs(60),
            None,
            h.session,
        )
        .await
        .unwrap_err();
    assert!(matches!(err, CredentialError::NotAuthorized), "got {err:?}");
}

#[tokio::test]
async fn issue_handle_with_unauthorized_operation_is_rejected() {
    let h = open_harness().await;
    let cred = enroll_test_credential(&h, "op-test", b"x").await;
    let (pass, _) = use_pass(&h, cred.id, vec![CredentialOperation::HttpAuthBearer]).await;

    let err = h
        .broker
        .issue_handle(
            pass,
            cred.id,
            None,
            Some(h.session),
            vec![CredentialOperation::GitHttpsAuth], // not in pass's operations
            Duration::from_secs(60),
            None,
            h.session,
        )
        .await
        .unwrap_err();
    assert!(matches!(err, CredentialError::NotAuthorized), "got {err:?}");
}

#[tokio::test]
async fn issue_handle_for_revoked_credential_returns_revoked() {
    let h = open_harness().await;
    let cred = enroll_test_credential(&h, "rev", b"x").await;
    let mp = manage_pass(&h).await;
    h.broker
        .revoke(mp, cred.id, "test".to_string(), h.session)
        .await
        .unwrap();

    let (pass, _) = use_pass(&h, cred.id, vec![CredentialOperation::HttpAuthBearer]).await;
    let err = h
        .broker
        .issue_handle(
            pass,
            cred.id,
            None,
            Some(h.session),
            vec![CredentialOperation::HttpAuthBearer],
            Duration::from_secs(60),
            None,
            h.session,
        )
        .await
        .unwrap_err();
    assert!(matches!(err, CredentialError::Revoked), "got {err:?}");
}

// =============================================================================
// Broker::get_handle (never called directly by any existing test — every
// other test reaches handle state via the CredentialStore-level get_handle
// or via issue_handle's own return value)
// =============================================================================

#[tokio::test]
async fn broker_get_handle_returns_the_persisted_row_or_none() {
    let h = open_harness().await;
    let cred = enroll_test_credential(&h, "get-handle", b"x").await;
    let (pass, _) = use_pass(&h, cred.id, vec![CredentialOperation::HttpAuthBearer]).await;
    let issued = h
        .broker
        .issue_handle(
            pass,
            cred.id,
            None,
            Some(h.session),
            vec![CredentialOperation::HttpAuthBearer],
            Duration::from_secs(60),
            None,
            h.session,
        )
        .await
        .unwrap();

    let got = h.broker.get_handle(issued.id).await.unwrap();
    assert_eq!(got.map(|hd| hd.id), Some(issued.id));

    let missing = h.broker.get_handle(HandleId(Uuid::new_v4())).await.unwrap();
    assert!(missing.is_none());
}

#[tokio::test]
async fn issue_handle_expires_at_honours_the_subsecond_ttl_component() {
    // Every other issue_handle test passes a whole-second TTL
    // (Duration::from_secs(N)), whose subsec_nanos() is always 0 — the
    // nanoseconds half of `now + Duration::seconds(..) +
    // Duration::nanoseconds(..)` adds zero either way regardless of sign,
    // making a `+`->`-` mutation on it invisible. A sub-second component
    // is the only input that crosses that.
    let h = open_harness().await;
    let cred = enroll_test_credential(&h, "subsecond-ttl", b"x").await;
    let (pass, _) = use_pass(&h, cred.id, vec![CredentialOperation::HttpAuthBearer]).await;

    let before = OffsetDateTime::now_utc();
    let handle = h
        .broker
        .issue_handle(
            pass,
            cred.id,
            None,
            Some(h.session),
            vec![CredentialOperation::HttpAuthBearer],
            Duration::from_millis(1_500),
            None,
            h.session,
        )
        .await
        .unwrap();
    let after = OffsetDateTime::now_utc();

    let min_expected = before + time::Duration::milliseconds(1_500);
    let max_expected = after + time::Duration::milliseconds(1_500);
    assert!(
        handle.expires_at >= min_expected && handle.expires_at <= max_expected,
        "expires_at {} must fall within [{min_expected}, {max_expected}] for a 1.5s ttl",
        handle.expires_at
    );
}

// =============================================================================
// revoke_handle
// =============================================================================

#[tokio::test]
async fn revoke_handle_marks_revoked_and_audits() {
    let h = open_harness().await;
    let cred = enroll_test_credential(&h, "revoke-handle", b"x").await;
    let (pass, _) = use_pass(&h, cred.id, vec![CredentialOperation::HttpAuthBearer]).await;
    let handle = h
        .broker
        .issue_handle(
            pass,
            cred.id,
            None,
            Some(h.session),
            vec![CredentialOperation::HttpAuthBearer],
            Duration::from_secs(60),
            None,
            h.session,
        )
        .await
        .unwrap();

    h.broker
        .revoke_handle(handle.id, "test".to_string(), h.session)
        .await
        .unwrap();

    let kinds = audit_kinds(&h.audit).await;
    let count = kinds.iter().filter(|k| *k == "handle.revoked").count();
    assert_eq!(count, 1, "expected 1 handle.revoked, got {kinds:?}");
}

#[tokio::test]
async fn revoke_handle_idempotent() {
    let h = open_harness().await;
    let cred = enroll_test_credential(&h, "idem", b"x").await;
    let (pass, _) = use_pass(&h, cred.id, vec![CredentialOperation::HttpAuthBearer]).await;
    let handle = h
        .broker
        .issue_handle(
            pass,
            cred.id,
            None,
            Some(h.session),
            vec![CredentialOperation::HttpAuthBearer],
            Duration::from_secs(60),
            None,
            h.session,
        )
        .await
        .unwrap();

    h.broker
        .revoke_handle(handle.id, "first".to_string(), h.session)
        .await
        .unwrap();
    h.broker
        .revoke_handle(handle.id, "second".to_string(), h.session)
        .await
        .unwrap();

    let kinds = audit_kinds(&h.audit).await;
    let count = kinds.iter().filter(|k| *k == "handle.revoked").count();
    assert_eq!(count, 1, "second revoke should be a no-op; got {kinds:?}");
}

#[tokio::test]
async fn revoke_handle_missing_returns_handle_not_found() {
    let h = open_harness().await;
    let err = h
        .broker
        .revoke_handle(HandleId(Uuid::new_v4()), "test".to_string(), h.session)
        .await
        .unwrap_err();
    assert!(
        matches!(err, CredentialError::HandleNotFound),
        "got {err:?}"
    );
}

// =============================================================================
// use_handle (happy path)
// =============================================================================

#[tokio::test]
async fn use_handle_returns_secret_and_audits_used() {
    let h = open_harness().await;
    let cred = enroll_test_credential(&h, "use-test", b"my-secret-bytes").await;
    let (pass, _) = use_pass(&h, cred.id, vec![CredentialOperation::HttpAuthBearer]).await;
    let handle = h
        .broker
        .issue_handle(
            pass,
            cred.id,
            None,
            Some(h.session),
            vec![CredentialOperation::HttpAuthBearer],
            Duration::from_secs(60),
            None,
            h.session,
        )
        .await
        .unwrap();

    let secret = h
        .broker
        .use_handle(handle.id, CredentialOperation::HttpAuthBearer, None)
        .await
        .unwrap();
    assert_eq!(secret.as_bytes(), b"my-secret-bytes");

    let kinds = audit_kinds(&h.audit).await;
    assert!(kinds.contains(&"handle.used".to_string()), "got {kinds:?}");
    // No use_denied audit on the happy path.
    assert!(
        !kinds.contains(&"handle.use_denied".to_string()),
        "got {kinds:?}"
    );
}

// =============================================================================
// use_handle (error paths)
// =============================================================================

#[tokio::test]
async fn use_handle_missing_id_returns_handle_not_found() {
    let h = open_harness().await;
    let err = h
        .broker
        .use_handle(
            HandleId(Uuid::new_v4()),
            CredentialOperation::HttpAuthBearer,
            None,
        )
        .await
        .unwrap_err();
    assert!(
        matches!(err, CredentialError::HandleNotFound),
        "got {err:?}"
    );

    // handle.use_denied audited with reason "not_found".
    let kinds = audit_kinds(&h.audit).await;
    assert!(
        kinds.contains(&"handle.use_denied".to_string()),
        "got {kinds:?}"
    );
}

#[tokio::test]
async fn use_handle_revoked_returns_handle_revoked() {
    let h = open_harness().await;
    let cred = enroll_test_credential(&h, "uh-rev", b"x").await;
    let (pass, _) = use_pass(&h, cred.id, vec![CredentialOperation::HttpAuthBearer]).await;
    let handle = h
        .broker
        .issue_handle(
            pass,
            cred.id,
            None,
            Some(h.session),
            vec![CredentialOperation::HttpAuthBearer],
            Duration::from_secs(60),
            None,
            h.session,
        )
        .await
        .unwrap();
    h.broker
        .revoke_handle(handle.id, "test".to_string(), h.session)
        .await
        .unwrap();

    let err = h
        .broker
        .use_handle(handle.id, CredentialOperation::HttpAuthBearer, None)
        .await
        .unwrap_err();
    assert!(matches!(err, CredentialError::HandleRevoked), "got {err:?}");
}

#[tokio::test]
async fn use_handle_operation_not_in_allowed_set_is_rejected() {
    let h = open_harness().await;
    let cred = enroll_test_credential(&h, "op-narrow", b"x").await;
    let (pass, _) = use_pass(
        &h,
        cred.id,
        vec![
            CredentialOperation::HttpAuthBearer,
            CredentialOperation::GitHttpsAuth,
        ],
    )
    .await;
    // Issue handle authorizing only Bearer; then try to use as Git.
    let handle = h
        .broker
        .issue_handle(
            pass,
            cred.id,
            None,
            Some(h.session),
            vec![CredentialOperation::HttpAuthBearer],
            Duration::from_secs(60),
            None,
            h.session,
        )
        .await
        .unwrap();

    let err = h
        .broker
        .use_handle(handle.id, CredentialOperation::GitHttpsAuth, None)
        .await
        .unwrap_err();
    assert!(
        matches!(err, CredentialError::OperationNotPermitted(_)),
        "got {err:?}"
    );
}

#[tokio::test]
async fn use_handle_task_bound_with_session_caller_is_rejected() {
    let h = open_harness().await;
    let cred = enroll_test_credential(&h, "task-bound", b"x").await;
    let (pass, _) = use_pass(&h, cred.id, vec![CredentialOperation::HttpAuthBearer]).await;
    let task = TaskId(Uuid::new_v4());
    let handle = h
        .broker
        .issue_handle(
            pass,
            cred.id,
            Some(task),
            None,
            vec![CredentialOperation::HttpAuthBearer],
            Duration::from_secs(60),
            None,
            h.session,
        )
        .await
        .unwrap();

    // calling_task = None against a task-bound handle.
    let err = h
        .broker
        .use_handle(handle.id, CredentialOperation::HttpAuthBearer, None)
        .await
        .unwrap_err();
    assert!(
        matches!(err, CredentialError::HandleBindingMismatch { .. }),
        "got {err:?}"
    );

    // Wrong task.
    let other_task = TaskId(Uuid::new_v4());
    let err = h
        .broker
        .use_handle(
            handle.id,
            CredentialOperation::HttpAuthBearer,
            Some(other_task),
        )
        .await
        .unwrap_err();
    assert!(
        matches!(err, CredentialError::HandleBindingMismatch { .. }),
        "got {err:?}"
    );

    // Correct task succeeds.
    let secret = h
        .broker
        .use_handle(handle.id, CredentialOperation::HttpAuthBearer, Some(task))
        .await
        .unwrap();
    assert_eq!(secret.as_bytes(), b"x");
}

#[tokio::test]
async fn use_handle_use_count_limit_returns_typed_error() {
    let h = open_harness().await;
    let cred = enroll_test_credential(&h, "limit", b"x").await;
    let (pass, _) = use_pass(&h, cred.id, vec![CredentialOperation::HttpAuthBearer]).await;
    let handle = h
        .broker
        .issue_handle(
            pass,
            cred.id,
            None,
            Some(h.session),
            vec![CredentialOperation::HttpAuthBearer],
            Duration::from_secs(60),
            Some(2),
            h.session,
        )
        .await
        .unwrap();

    h.broker
        .use_handle(handle.id, CredentialOperation::HttpAuthBearer, None)
        .await
        .unwrap();
    h.broker
        .use_handle(handle.id, CredentialOperation::HttpAuthBearer, None)
        .await
        .unwrap();
    let err = h
        .broker
        .use_handle(handle.id, CredentialOperation::HttpAuthBearer, None)
        .await
        .unwrap_err();
    assert!(
        matches!(err, CredentialError::HandleUseLimitExceeded),
        "got {err:?}"
    );
}

#[tokio::test]
async fn post_issuance_capability_revoke_invalidates_handle() {
    // The load-bearing test: revoking the CredentialUse cap *after*
    // handle issuance must cause subsequent use_handle to fail with
    // AuthorizingCapabilityInvalid. Proves the broker re-checks
    // the capability on every call, not just at issue time.
    let h = open_harness().await;
    let cred = enroll_test_credential(&h, "post-revoke", b"x").await;
    let (pass, cap_id) = use_pass(&h, cred.id, vec![CredentialOperation::HttpAuthBearer]).await;
    let handle = h
        .broker
        .issue_handle(
            pass,
            cred.id,
            None,
            Some(h.session),
            vec![CredentialOperation::HttpAuthBearer],
            Duration::from_secs(60),
            None,
            h.session,
        )
        .await
        .unwrap();

    // First use succeeds.
    h.broker
        .use_handle(handle.id, CredentialOperation::HttpAuthBearer, None)
        .await
        .unwrap();

    // Revoke the backing capability via the engine. Note that
    // `revoke_handle` would set the handle's revoked_at directly;
    // here we want to test the *capability* revocation path.
    h.engine
        .revoke(cap_id, "test".to_string(), h.session)
        .await
        .unwrap();

    // Use after capability revocation -> AuthorizingCapabilityInvalid.
    let err = h
        .broker
        .use_handle(handle.id, CredentialOperation::HttpAuthBearer, None)
        .await
        .unwrap_err();
    assert!(
        matches!(err, CredentialError::AuthorizingCapabilityInvalid),
        "got {err:?}"
    );
}

#[tokio::test]
async fn use_handle_after_credential_revoke_returns_revoked() {
    let h = open_harness().await;
    let cred = enroll_test_credential(&h, "post-cred-revoke", b"x").await;
    let (pass, _) = use_pass(&h, cred.id, vec![CredentialOperation::HttpAuthBearer]).await;
    let handle = h
        .broker
        .issue_handle(
            pass,
            cred.id,
            None,
            Some(h.session),
            vec![CredentialOperation::HttpAuthBearer],
            Duration::from_secs(60),
            None,
            h.session,
        )
        .await
        .unwrap();

    let mp = manage_pass(&h).await;
    h.broker
        .revoke(mp, cred.id, "test".to_string(), h.session)
        .await
        .unwrap();

    let err = h
        .broker
        .use_handle(handle.id, CredentialOperation::HttpAuthBearer, None)
        .await
        .unwrap_err();
    assert!(matches!(err, CredentialError::Revoked), "got {err:?}");
}

// =============================================================================
// use_handle_from_sandbox
// =============================================================================

#[tokio::test]
async fn use_handle_from_sandbox_attribution() {
    let h = open_harness().await;
    let cred = enroll_test_credential(&h, "sandbox", b"sandbox-secret").await;
    let (pass, cap_id) = use_pass(&h, cred.id, vec![CredentialOperation::HttpAuthBearer]).await;
    let handle = h
        .broker
        .issue_handle(
            pass,
            cred.id,
            None,
            Some(h.session),
            vec![CredentialOperation::HttpAuthBearer],
            Duration::from_secs(60),
            None,
            h.session,
        )
        .await
        .unwrap();

    // Seed a real `sandboxes` row so the `audit_entries.actor_sandbox`
    // FK (added in Phase 4 / migration 0002) accepts the
    // `handle.used` audit emitted from `use_handle_from_sandbox`.
    let sandbox = seed_sandbox(&h.pool, h.user, h.session, cap_id).await;
    let secret = h
        .broker
        .use_handle_from_sandbox(
            handle.id,
            CredentialOperation::HttpAuthBearer,
            None,
            sandbox,
        )
        .await
        .unwrap();
    assert_eq!(secret.as_bytes(), b"sandbox-secret");

    // Confirm the audit entry carries the sandbox id. We do this by
    // querying the audit log and inspecting the actor_sandbox field
    // on the most recent `handle.used` entry.
    let entries = h.audit.query(AuditQuery::default()).await.unwrap();
    let used = entries
        .iter()
        .rev()
        .find(|e| e.event_kind == "handle.used")
        .expect("handle.used entry");
    assert_eq!(
        used.actor_sandbox.map(|s| s.0),
        Some(sandbox.0),
        "expected actor_sandbox = {sandbox:?}, got {:?}",
        used.actor_sandbox
    );
}

#[tokio::test]
async fn use_handle_audits_with_empty_sandbox_field() {
    let h = open_harness().await;
    let cred = enroll_test_credential(&h, "no-sandbox", b"x").await;
    let (pass, _) = use_pass(&h, cred.id, vec![CredentialOperation::HttpAuthBearer]).await;
    let handle = h
        .broker
        .issue_handle(
            pass,
            cred.id,
            None,
            Some(h.session),
            vec![CredentialOperation::HttpAuthBearer],
            Duration::from_secs(60),
            None,
            h.session,
        )
        .await
        .unwrap();

    h.broker
        .use_handle(handle.id, CredentialOperation::HttpAuthBearer, None)
        .await
        .unwrap();

    let entries = h.audit.query(AuditQuery::default()).await.unwrap();
    let used = entries
        .iter()
        .rev()
        .find(|e| e.event_kind == "handle.used")
        .expect("handle.used entry");
    assert_eq!(
        used.actor_sandbox, None,
        "expected no actor_sandbox for use_handle, got {:?}",
        used.actor_sandbox
    );
}

// =============================================================================
// Concurrency
// =============================================================================

#[tokio::test]
async fn concurrent_use_respects_use_count_limit() {
    // 10 parallel use_handle against a handle with use_count_limit = 3.
    // Exactly 3 must succeed; remaining 7 fail with HandleUseLimitExceeded.
    let h = open_harness().await;
    let cred = enroll_test_credential(&h, "limit-race", b"x").await;
    let (pass, _) = use_pass(&h, cred.id, vec![CredentialOperation::HttpAuthBearer]).await;
    let handle = h
        .broker
        .issue_handle(
            pass,
            cred.id,
            None,
            Some(h.session),
            vec![CredentialOperation::HttpAuthBearer],
            Duration::from_secs(60),
            Some(3),
            h.session,
        )
        .await
        .unwrap();

    let mut tasks = Vec::new();
    for _ in 0..10 {
        let broker = Arc::clone(&h.broker);
        let id = handle.id;
        tasks.push(tokio::spawn(async move {
            broker
                .use_handle(id, CredentialOperation::HttpAuthBearer, None)
                .await
        }));
    }

    let mut succeeded = 0u32;
    let mut limited = 0u32;
    for t in tasks {
        match t.await.unwrap() {
            Ok(_) => succeeded += 1,
            Err(CredentialError::HandleUseLimitExceeded) => limited += 1,
            Err(other) => panic!("unexpected error in concurrent use: {other:?}"),
        }
    }
    assert_eq!(succeeded, 3);
    assert_eq!(limited, 7);
}
