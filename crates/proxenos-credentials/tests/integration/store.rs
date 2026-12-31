// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! Integration tests for [`CredentialStore`] against a real
//! (tempdir-backed) SQLite database opened via
//! `proxenos_store::Store::open`.
//!
//! Fixtures seed the minimum identity + capability chain (auth_method
//! → user → session → capability) directly via SQL so the store-level
//! tests don't pull in the broker, capability engine, or audit log.

use proxenos_credentials::store::CredentialStore;
use proxenos_credentials::{
    Credential, CredentialError, CredentialHandle, CredentialKind, CredentialOperation,
};
use proxenos_store::Store;
use proxenos_types::{CapabilityId, CredentialId, HandleId, SessionId, TaskId, UserId};
use sqlx::SqlitePool;
use tempfile::TempDir;
use time::OffsetDateTime;
use time::format_description::well_known::Rfc3339;
use uuid::Uuid;

// =============================================================================
// Fixtures
// =============================================================================

async fn open_store() -> (TempDir, Store) {
    let tmp = TempDir::new().unwrap();
    let store = Store::open(tmp.path()).await.unwrap();
    (tmp, store)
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
    .bind("Fixture User")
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
         VALUES (?, ?, ?, 'fixture', '0.0.0', 'localhost', ?, ?)",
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

/// Insert a placeholder capability row and return its id. Handles
/// reference `authorizing_capability` via FK; this gives us a target
/// without needing to spin up the engine.
async fn seed_capability(pool: &SqlitePool, owner: UserId, session: SessionId) -> CapabilityId {
    let cap_id = Uuid::new_v4();
    let now = OffsetDateTime::now_utc().format(&Rfc3339).unwrap();
    sqlx::query(
        "INSERT INTO capabilities (\
            id, parent_id, grant_kind, grant_payload, owner_user, \
            bound_to_task, bound_to_session, issued_by_session, \
            issued_at, expires_at, revoked_at, revoke_reason, label) \
         VALUES (?, NULL, 'credential_use', X'00', ?, NULL, ?, ?, ?, NULL, NULL, NULL, 'fixture-cap')",
    )
    .bind(cap_id.to_string())
    .bind(owner.0.to_string())
    .bind(session.0.to_string())
    .bind(session.0.to_string())
    .bind(&now)
    .execute(pool)
    .await
    .unwrap();
    CapabilityId(cap_id)
}

fn now() -> OffsetDateTime {
    OffsetDateTime::now_utc()
}

fn make_credential(id: CredentialId, owner: UserId, provider: &str, label: &str) -> Credential {
    Credential {
        id,
        owner_user: owner,
        provider: provider.to_string(),
        kind: CredentialKind::ApiKey,
        label: label.to_string(),
        scopes: vec!["repo".to_string(), "read:user".to_string()],
        created_at: now(),
        last_used_at: None,
        expires_at: None,
        revoked_at: None,
        revoke_reason: None,
    }
}

fn make_handle(
    id: HandleId,
    cred: CredentialId,
    cap: CapabilityId,
    session: SessionId,
    use_count_limit: Option<u32>,
) -> CredentialHandle {
    let granted = now();
    CredentialHandle {
        id,
        credential_id: cred,
        authorizing_capability: cap,
        granted_to_session: Some(session),
        granted_to_task: None,
        granted_by_session: session,
        allowed_operations: vec![CredentialOperation::HttpAuthBearer],
        use_count_limit,
        use_count: 0,
        granted_at: granted,
        expires_at: granted + time::Duration::hours(1),
        revoked_at: None,
        revoke_reason: None,
    }
}

// =============================================================================
// Credential row tests
// =============================================================================

#[tokio::test]
async fn round_trip_every_credential_kind() {
    let (_tmp, store) = open_store().await;
    let pool = store.pool().clone();
    let cstore = CredentialStore::new(pool.clone());
    let (user, _session) = seed_identity(&pool).await;

    use CredentialKind as K;
    for (i, kind) in [
        K::ApiKey,
        K::OAuthToken,
        K::SshPrivateKey,
        K::UsernamePassword,
        K::Generic,
    ]
    .iter()
    .enumerate()
    {
        let cred_id = CredentialId(Uuid::new_v4());
        let mut cred = make_credential(cred_id, user, "github", &format!("test-{i}"));
        cred.kind = *kind;
        cstore
            .insert_credential(&cred, "memory", &format!("mem-ref-{i}"))
            .await
            .unwrap();

        let (got, backend) = cstore.get_credential(cred_id).await.unwrap().unwrap();
        assert_eq!(got.id, cred_id);
        assert_eq!(got.kind, *kind);
        assert_eq!(backend.kind, "memory");
        assert_eq!(backend.reference, format!("mem-ref-{i}"));
    }
}

#[tokio::test]
async fn duplicate_label_returns_typed_error() {
    let (_tmp, store) = open_store().await;
    let pool = store.pool().clone();
    let cstore = CredentialStore::new(pool.clone());
    let (user, _session) = seed_identity(&pool).await;

    let id_a = CredentialId(Uuid::new_v4());
    let id_b = CredentialId(Uuid::new_v4());
    let cred_a = make_credential(id_a, user, "github", "dup-label");
    let cred_b = make_credential(id_b, user, "github", "dup-label");

    cstore
        .insert_credential(&cred_a, "memory", "ref-a")
        .await
        .unwrap();
    let err = cstore
        .insert_credential(&cred_b, "memory", "ref-b")
        .await
        .unwrap_err();
    assert!(
        matches!(err, CredentialError::DuplicateLabel),
        "got {err:?}"
    );
}

#[tokio::test]
async fn list_credentials_for_user_excludes_revoked() {
    let (_tmp, store) = open_store().await;
    let pool = store.pool().clone();
    let cstore = CredentialStore::new(pool.clone());
    let (user, _session) = seed_identity(&pool).await;

    let id_a = CredentialId(Uuid::new_v4());
    let id_b = CredentialId(Uuid::new_v4());
    let cred_a = make_credential(id_a, user, "github", "active");
    let cred_b = make_credential(id_b, user, "github", "to-revoke");

    cstore
        .insert_credential(&cred_a, "memory", "ref-a")
        .await
        .unwrap();
    cstore
        .insert_credential(&cred_b, "memory", "ref-b")
        .await
        .unwrap();

    cstore
        .mark_credential_revoked(id_b, now(), "test")
        .await
        .unwrap();

    let active = cstore.list_credentials_for_user(user).await.unwrap();
    assert_eq!(active.len(), 1);
    assert_eq!(active[0].id, id_a);

    let all = cstore.list_all_credentials_for_user(user).await.unwrap();
    assert_eq!(all.len(), 2);
}

#[tokio::test]
async fn mark_credential_revoked_is_idempotent() {
    let (_tmp, store) = open_store().await;
    let pool = store.pool().clone();
    let cstore = CredentialStore::new(pool.clone());
    let (user, _session) = seed_identity(&pool).await;

    let id = CredentialId(Uuid::new_v4());
    let cred = make_credential(id, user, "github", "to-revoke");
    cstore
        .insert_credential(&cred, "memory", "ref")
        .await
        .unwrap();

    cstore
        .mark_credential_revoked(id, now(), "first")
        .await
        .unwrap();
    let (got1, _) = cstore.get_credential(id).await.unwrap().unwrap();
    let revoked_at_first = got1.revoked_at.unwrap();
    let reason_first = got1.revoke_reason.clone().unwrap();

    // Re-revoking with a different reason must NOT overwrite the
    // first revocation. The WHERE clause `revoked_at IS NULL`
    // protects history.
    cstore
        .mark_credential_revoked(id, now() + time::Duration::seconds(60), "second")
        .await
        .unwrap();
    let (got2, _) = cstore.get_credential(id).await.unwrap().unwrap();
    assert_eq!(got2.revoked_at.unwrap(), revoked_at_first);
    assert_eq!(got2.revoke_reason.unwrap(), reason_first);
}

#[tokio::test]
async fn update_last_used_writes_timestamp() {
    let (_tmp, store) = open_store().await;
    let pool = store.pool().clone();
    let cstore = CredentialStore::new(pool.clone());
    let (user, _session) = seed_identity(&pool).await;

    let id = CredentialId(Uuid::new_v4());
    let cred = make_credential(id, user, "github", "test");
    cstore
        .insert_credential(&cred, "memory", "ref")
        .await
        .unwrap();

    let stamp = now();
    cstore.update_last_used(id, stamp).await.unwrap();

    let (got, _) = cstore.get_credential(id).await.unwrap().unwrap();
    assert!(got.last_used_at.is_some());
}

// =============================================================================
// Handle row tests
// =============================================================================

#[tokio::test]
async fn round_trip_handle_with_session_binding() {
    let (_tmp, store) = open_store().await;
    let pool = store.pool().clone();
    let cstore = CredentialStore::new(pool.clone());
    let (user, session) = seed_identity(&pool).await;
    let cap = seed_capability(&pool, user, session).await;

    let cred_id = CredentialId(Uuid::new_v4());
    let cred = make_credential(cred_id, user, "github", "test");
    cstore
        .insert_credential(&cred, "memory", "ref")
        .await
        .unwrap();

    let handle_id = HandleId(Uuid::new_v4());
    let handle = make_handle(handle_id, cred_id, cap, session, Some(5));
    cstore.insert_handle(&handle).await.unwrap();

    let got = cstore.get_handle(handle_id).await.unwrap().unwrap();
    assert_eq!(got.id, handle_id);
    assert_eq!(got.credential_id, cred_id);
    assert_eq!(got.authorizing_capability, cap);
    assert_eq!(got.granted_to_session, Some(session));
    assert_eq!(got.granted_to_task, None);
    assert_eq!(got.use_count_limit, Some(5));
    assert_eq!(got.use_count, 0);
    assert_eq!(got.allowed_operations.len(), 1);
}

#[tokio::test]
async fn handle_with_neither_binding_rejected() {
    let (_tmp, store) = open_store().await;
    let pool = store.pool().clone();
    let cstore = CredentialStore::new(pool.clone());
    let (user, session) = seed_identity(&pool).await;
    let cap = seed_capability(&pool, user, session).await;

    let cred_id = CredentialId(Uuid::new_v4());
    cstore
        .insert_credential(
            &make_credential(cred_id, user, "github", "test"),
            "memory",
            "ref",
        )
        .await
        .unwrap();

    let mut handle = make_handle(HandleId(Uuid::new_v4()), cred_id, cap, session, None);
    handle.granted_to_session = None;
    // granted_to_task already None

    let err = cstore.insert_handle(&handle).await.unwrap_err();
    assert!(
        matches!(err, CredentialError::InvalidInput(_)),
        "got {err:?}"
    );
}

#[tokio::test]
async fn handle_with_both_bindings_rejected() {
    let (_tmp, store) = open_store().await;
    let pool = store.pool().clone();
    let cstore = CredentialStore::new(pool.clone());
    let (user, session) = seed_identity(&pool).await;
    let cap = seed_capability(&pool, user, session).await;

    let cred_id = CredentialId(Uuid::new_v4());
    cstore
        .insert_credential(
            &make_credential(cred_id, user, "github", "test"),
            "memory",
            "ref",
        )
        .await
        .unwrap();

    let mut handle = make_handle(HandleId(Uuid::new_v4()), cred_id, cap, session, None);
    handle.granted_to_task = Some(TaskId(Uuid::new_v4()));
    // granted_to_session also set from make_handle.

    let err = cstore.insert_handle(&handle).await.unwrap_err();
    assert!(
        matches!(err, CredentialError::InvalidInput(_)),
        "got {err:?}"
    );
}

#[tokio::test]
async fn increment_use_count_respects_limit() {
    let (_tmp, store) = open_store().await;
    let pool = store.pool().clone();
    let cstore = CredentialStore::new(pool.clone());
    let (user, session) = seed_identity(&pool).await;
    let cap = seed_capability(&pool, user, session).await;

    let cred_id = CredentialId(Uuid::new_v4());
    cstore
        .insert_credential(
            &make_credential(cred_id, user, "github", "test"),
            "memory",
            "ref",
        )
        .await
        .unwrap();

    let handle_id = HandleId(Uuid::new_v4());
    let handle = make_handle(handle_id, cred_id, cap, session, Some(3));
    cstore.insert_handle(&handle).await.unwrap();

    // Three increments succeed.
    for i in 1..=3 {
        let ok = cstore
            .increment_handle_use_count(handle_id, now())
            .await
            .unwrap();
        assert!(ok, "expected ok on increment {i}");
    }
    // Fourth fails — limit reached.
    let ok = cstore
        .increment_handle_use_count(handle_id, now())
        .await
        .unwrap();
    assert!(!ok, "fourth increment should fail (limit hit)");

    let got = cstore.get_handle(handle_id).await.unwrap().unwrap();
    assert_eq!(got.use_count, 3);
}

#[tokio::test]
async fn increment_use_count_unlimited_handle() {
    let (_tmp, store) = open_store().await;
    let pool = store.pool().clone();
    let cstore = CredentialStore::new(pool.clone());
    let (user, session) = seed_identity(&pool).await;
    let cap = seed_capability(&pool, user, session).await;

    let cred_id = CredentialId(Uuid::new_v4());
    cstore
        .insert_credential(
            &make_credential(cred_id, user, "github", "test"),
            "memory",
            "ref",
        )
        .await
        .unwrap();

    let handle_id = HandleId(Uuid::new_v4());
    let handle = make_handle(handle_id, cred_id, cap, session, None);
    cstore.insert_handle(&handle).await.unwrap();

    // 50 increments all succeed against an unlimited handle.
    for _ in 0..50 {
        assert!(
            cstore
                .increment_handle_use_count(handle_id, now())
                .await
                .unwrap()
        );
    }
    let got = cstore.get_handle(handle_id).await.unwrap().unwrap();
    assert_eq!(got.use_count, 50);
}

#[tokio::test]
async fn increment_use_count_blocks_revoked_handle() {
    let (_tmp, store) = open_store().await;
    let pool = store.pool().clone();
    let cstore = CredentialStore::new(pool.clone());
    let (user, session) = seed_identity(&pool).await;
    let cap = seed_capability(&pool, user, session).await;

    let cred_id = CredentialId(Uuid::new_v4());
    cstore
        .insert_credential(
            &make_credential(cred_id, user, "github", "test"),
            "memory",
            "ref",
        )
        .await
        .unwrap();

    let handle_id = HandleId(Uuid::new_v4());
    let handle = make_handle(handle_id, cred_id, cap, session, None);
    cstore.insert_handle(&handle).await.unwrap();

    cstore
        .mark_handle_revoked(handle_id, now(), "test")
        .await
        .unwrap();

    let ok = cstore
        .increment_handle_use_count(handle_id, now())
        .await
        .unwrap();
    assert!(!ok, "increment must fail on a revoked handle");
}

/// The expiry is compared as an instant, not as its text: a use inside the second
/// of the expiry is judged by which of the two comes first, whatever the length
/// of their fractions. At the expiry itself the handle is gone.
#[tokio::test]
async fn increment_use_count_judges_the_expiry_to_the_instant() {
    let (_tmp, store) = open_store().await;
    let pool = store.pool().clone();
    let cstore = CredentialStore::new(pool.clone());
    let (user, session) = seed_identity(&pool).await;
    let cap = seed_capability(&pool, user, session).await;
    let cred_id = CredentialId(Uuid::new_v4());
    let cred = make_credential(cred_id, user, "github", "test");
    cstore
        .insert_credential(&cred, "memory", "ref")
        .await
        .unwrap();

    let at = |text| OffsetDateTime::parse(text, &Rfc3339).unwrap();
    let mut wrong = Vec::new();
    for (expires, used, works) in [
        ("2026-12-24T10:00:05Z", "2026-12-24T10:00:04.9Z", true),
        ("2026-12-24T10:00:05Z", "2026-12-24T10:00:05Z", false),
        ("2026-12-24T10:00:05Z", "2026-12-24T10:00:05.9Z", false),
        ("2026-12-24T10:00:05.12Z", "2026-12-24T10:00:05.125Z", false),
        ("2026-12-24T10:00:05.125Z", "2026-12-24T10:00:05.12Z", true),
        ("2026-12-24T10:00:05.9Z", "2026-12-24T10:00:05Z", true),
    ] {
        let id = HandleId(Uuid::new_v4());
        let mut handle = make_handle(id, cred_id, cap, session, None);
        handle.expires_at = at(expires);
        cstore.insert_handle(&handle).await.unwrap();
        let worked = cstore
            .increment_handle_use_count(id, at(used))
            .await
            .unwrap();
        if worked != works {
            wrong.push(format!("expires {expires}, used {used}: {worked}"));
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

#[tokio::test]
async fn increment_use_count_blocks_expired_handle() {
    let (_tmp, store) = open_store().await;
    let pool = store.pool().clone();
    let cstore = CredentialStore::new(pool.clone());
    let (user, session) = seed_identity(&pool).await;
    let cap = seed_capability(&pool, user, session).await;

    let cred_id = CredentialId(Uuid::new_v4());
    cstore
        .insert_credential(
            &make_credential(cred_id, user, "github", "test"),
            "memory",
            "ref",
        )
        .await
        .unwrap();

    let handle_id = HandleId(Uuid::new_v4());
    let mut handle = make_handle(handle_id, cred_id, cap, session, None);
    // Already-expired.
    handle.expires_at = now() - time::Duration::seconds(60);
    cstore.insert_handle(&handle).await.unwrap();

    let ok = cstore
        .increment_handle_use_count(handle_id, now())
        .await
        .unwrap();
    assert!(!ok, "increment must fail on an expired handle");
}

#[tokio::test]
async fn concurrent_increment_respects_limit() {
    // The PRD's load-bearing concurrency test: 10 parallel tasks
    // call increment_handle_use_count against a handle with
    // use_count_limit = 5. Exactly 5 must succeed; no over-
    // increment past the limit.
    let (_tmp, store) = open_store().await;
    let pool = store.pool().clone();
    let cstore = std::sync::Arc::new(CredentialStore::new(pool.clone()));
    let (user, session) = seed_identity(&pool).await;
    let cap = seed_capability(&pool, user, session).await;

    let cred_id = CredentialId(Uuid::new_v4());
    cstore
        .insert_credential(
            &make_credential(cred_id, user, "github", "test"),
            "memory",
            "ref",
        )
        .await
        .unwrap();

    let handle_id = HandleId(Uuid::new_v4());
    let handle = make_handle(handle_id, cred_id, cap, session, Some(5));
    cstore.insert_handle(&handle).await.unwrap();

    let mut handles = Vec::new();
    for _ in 0..10 {
        let cstore = std::sync::Arc::clone(&cstore);
        handles.push(tokio::spawn(async move {
            cstore
                .increment_handle_use_count(handle_id, now())
                .await
                .unwrap()
        }));
    }
    let mut succeeded = 0u32;
    for h in handles {
        if h.await.unwrap() {
            succeeded += 1;
        }
    }
    assert_eq!(succeeded, 5, "exactly 5 concurrent increments must succeed");
    let got = cstore.get_handle(handle_id).await.unwrap().unwrap();
    assert_eq!(got.use_count, 5, "use_count must not exceed limit");
}

#[tokio::test]
async fn list_handles_for_session_returns_all_bindings() {
    let (_tmp, store) = open_store().await;
    let pool = store.pool().clone();
    let cstore = CredentialStore::new(pool.clone());
    let (user, session) = seed_identity(&pool).await;
    let cap = seed_capability(&pool, user, session).await;

    let cred_id = CredentialId(Uuid::new_v4());
    cstore
        .insert_credential(
            &make_credential(cred_id, user, "github", "test"),
            "memory",
            "ref",
        )
        .await
        .unwrap();

    for _ in 0..3 {
        let h = make_handle(HandleId(Uuid::new_v4()), cred_id, cap, session, None);
        cstore.insert_handle(&h).await.unwrap();
    }

    let listed = cstore.list_handles_for_session(session).await.unwrap();
    assert_eq!(listed.len(), 3);
}

#[tokio::test]
async fn list_handles_for_task_returns_only_task_bindings() {
    let (_tmp, store) = open_store().await;
    let pool = store.pool().clone();
    let cstore = CredentialStore::new(pool.clone());
    let (user, session) = seed_identity(&pool).await;
    let cap = seed_capability(&pool, user, session).await;

    let cred_id = CredentialId(Uuid::new_v4());
    cstore
        .insert_credential(
            &make_credential(cred_id, user, "github", "test"),
            "memory",
            "ref",
        )
        .await
        .unwrap();

    let task = TaskId(Uuid::new_v4());
    let mut h = make_handle(HandleId(Uuid::new_v4()), cred_id, cap, session, None);
    h.granted_to_session = None;
    h.granted_to_task = Some(task);
    cstore.insert_handle(&h).await.unwrap();

    // Plus one session-bound handle that should NOT appear in the
    // task-bound listing.
    cstore
        .insert_handle(&make_handle(
            HandleId(Uuid::new_v4()),
            cred_id,
            cap,
            session,
            None,
        ))
        .await
        .unwrap();

    let listed = cstore.list_handles_for_task(task).await.unwrap();
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0].granted_to_task, Some(task));
}

// =============================================================================
// Operation-string round trip
// =============================================================================

#[tokio::test]
async fn handle_round_trips_every_operation_kind() {
    let (_tmp, store) = open_store().await;
    let pool = store.pool().clone();
    let cstore = CredentialStore::new(pool.clone());
    let (user, session) = seed_identity(&pool).await;
    let cap = seed_capability(&pool, user, session).await;

    let cred_id = CredentialId(Uuid::new_v4());
    cstore
        .insert_credential(
            &make_credential(cred_id, user, "github", "test"),
            "memory",
            "ref",
        )
        .await
        .unwrap();

    use CredentialOperation as O;
    let ops = vec![
        O::HttpAuthBearer,
        O::HttpAuthBasic,
        O::GitHttpsAuth,
        O::GitSshAuth,
        O::EnvInject("GITHUB_TOKEN".to_string()),
        O::McpServerStdio,
        O::Generic,
    ];

    let handle_id = HandleId(Uuid::new_v4());
    let mut handle = make_handle(handle_id, cred_id, cap, session, None);
    handle.allowed_operations = ops.clone();
    cstore.insert_handle(&handle).await.unwrap();

    let got = cstore.get_handle(handle_id).await.unwrap().unwrap();
    assert_eq!(got.allowed_operations.len(), ops.len());
    // EnvInject carries a string payload; assert the round-trip.
    let env = got
        .allowed_operations
        .iter()
        .find(|op| matches!(op, O::EnvInject(_)))
        .unwrap();
    if let O::EnvInject(name) = env {
        assert_eq!(name, "GITHUB_TOKEN");
    } else {
        panic!("expected EnvInject");
    }
}

// =============================================================================
// Debug
// =============================================================================

#[tokio::test]
async fn store_debug_never_leaks_row_data() {
    let (_tmp, store) = open_store().await;
    let cstore = CredentialStore::new(store.pool().clone());
    let formatted = format!("{cstore:?}");
    assert!(formatted.contains("CredentialStore"), "{formatted}");
}

// =============================================================================
// Malformed stored UUIDs report their own context (ctx_uuid)
// =============================================================================

/// Every distinct `ctx_uuid` arm, isolated: a row with every UUID-shaped
/// column valid EXCEPT the one under test. `credential_id`, `owner_user`
/// (on credentials) and `credential_id`/`authorizing_capability`/
/// `granted_to_session`/`granted_by_session` (on handles) all carry a real
/// SQLite FOREIGN KEY, so an ordinary write can never produce a malformed
/// value there — FK enforcement OFF on a dedicated connection is the
/// honest model of the only way such a row could exist (a tool reaching
/// around the app, or file-level corruption), same as
/// proxenos-capabilities' equivalent test. `credentials.id`,
/// `credential_handles.id`, and `granted_to_task` carry no FK and corrupt
/// directly.
#[tokio::test]
async fn malformed_credential_uuid_columns_report_their_own_context() {
    let cases: [(&str, &str); 2] = [
        ("id", "stored credential id is not a UUID"),
        ("owner_user", "stored credential owner_user is not a UUID"),
    ];
    for (column, expected) in cases {
        let (_tmp, store) = open_store().await;
        let pool = store.pool().clone();
        let cstore = CredentialStore::new(pool.clone());
        let (user, _session) = seed_identity(&pool).await;

        let id = CredentialId(Uuid::new_v4());
        cstore
            .insert_credential(
                &make_credential(id, user, "github", "corrupt"),
                "memory",
                "ref",
            )
            .await
            .unwrap();

        let mut conn = pool.acquire().await.unwrap();
        sqlx::query("PRAGMA foreign_keys = OFF")
            .execute(&mut *conn)
            .await
            .unwrap();
        sqlx::query(sqlx::AssertSqlSafe(format!(
            "UPDATE credentials SET {column} = 'not-a-uuid' WHERE id = ?"
        )))
        .bind(id.0.to_string())
        .execute(&mut *conn)
        .await
        .unwrap();
        drop(conn);

        // Fetch via a column that stays valid: owner_user, unless THAT is
        // the column under test, in which case fall back to a lookup that
        // doesn't need it.
        let result = if column == "owner_user" {
            cstore.list_all_active_credentials().await.map(|_| ())
        } else {
            cstore.list_credentials_for_user(user).await.map(|_| ())
        };
        match result.unwrap_err() {
            CredentialError::InvalidInput(msg) => assert_eq!(msg, expected, "column {column}"),
            other => panic!("column {column}: wrong error variant: {other:?}"),
        }
    }
}

#[tokio::test]
async fn malformed_handle_uuid_columns_report_their_own_context() {
    let cases: [(&str, &str); 6] = [
        ("id", "stored handle id is not a UUID"),
        ("credential_id", "stored handle credential_id is not a UUID"),
        (
            "authorizing_capability",
            "stored handle authorizing_capability is not a UUID",
        ),
        (
            "granted_to_session",
            "stored handle granted_to_session is not a UUID",
        ),
        (
            "granted_to_task",
            "stored handle granted_to_task is not a UUID",
        ),
        (
            "granted_by_session",
            "stored handle granted_by_session is not a UUID",
        ),
    ];
    for (column, expected) in cases {
        let (_tmp, store) = open_store().await;
        let pool = store.pool().clone();
        let cstore = CredentialStore::new(pool.clone());
        let (user, session) = seed_identity(&pool).await;
        let cap = seed_capability(&pool, user, session).await;

        let cred_id = CredentialId(Uuid::new_v4());
        cstore
            .insert_credential(
                &make_credential(cred_id, user, "github", "corrupt"),
                "memory",
                "ref",
            )
            .await
            .unwrap();
        let handle_id = HandleId(Uuid::new_v4());
        // Task-bind the handle when testing granted_to_task so it starts
        // out legal (exactly one of task/session set); every other case
        // uses the default session-bound shape.
        let mut handle = make_handle(handle_id, cred_id, cap, session, None);
        if column == "granted_to_task" {
            handle.granted_to_session = None;
            handle.granted_to_task = Some(TaskId(Uuid::new_v4()));
        }
        cstore.insert_handle(&handle).await.unwrap();

        let mut conn = pool.acquire().await.unwrap();
        sqlx::query("PRAGMA foreign_keys = OFF")
            .execute(&mut *conn)
            .await
            .unwrap();
        sqlx::query(sqlx::AssertSqlSafe(format!(
            "UPDATE credential_handles SET {column} = 'not-a-uuid' WHERE id = ?"
        )))
        .bind(handle_id.0.to_string())
        .execute(&mut *conn)
        .await
        .unwrap();
        drop(conn);

        // Fetch via whichever column stays valid in this case.
        let result = if column == "id" {
            if let Some(task_id) = handle.granted_to_task {
                cstore.list_handles_for_task(task_id).await.map(|_| ())
            } else {
                cstore.list_handles_for_session(session).await.map(|_| ())
            }
        } else {
            cstore.get_handle(handle_id).await.map(|_| ())
        };
        match result.unwrap_err() {
            CredentialError::InvalidInput(msg) => assert_eq!(msg, expected, "column {column}"),
            other => panic!("column {column}: wrong error variant: {other:?}"),
        }
    }
}
