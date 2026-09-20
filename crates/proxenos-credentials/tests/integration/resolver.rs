// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! Integration tests for [`CredentialResolver`] +
//! [`Broker::resolve_for_daemon`] (v1.0/phase-5 milestone 5.2) over the
//! `MemoryBackend` harness: cache hit/miss/evict semantics, the
//! per-resolution (store-egress) audit contract, the id-stable-rotation
//! pickup after invalidation, and the re-validate-every-call posture
//! (a revoked credential fails on the next resolve even when cached).

use prost::Message;
use proxenos_audit::{
    AuditEntry, AuditLog, AuditQuery, CREDENTIAL_RESOLVE_CONSUMERS, SqliteAuditLog,
};
use proxenos_capabilities::{
    CapabilityBinding, CapabilityCheckPass, CapabilityEngine, CapabilityEngineImpl, CapabilityGrant,
};
use proxenos_credentials::backend::{MemoryBackend, StorageBackend};
use proxenos_credentials::{
    Broker, BrokerImpl, CredentialError, CredentialKind, CredentialResolver, ResolveConsumer,
    Secret,
};
use proxenos_store::Store;
use proxenos_types::{CredentialId, SessionId, UserId};
use sqlx::SqlitePool;
use std::sync::Arc;
use tempfile::TempDir;
use time::OffsetDateTime;
use time::format_description::well_known::Rfc3339;
use uuid::Uuid;

// =============================================================================
// Fixtures (the broker_writes.rs harness, plus a resolver)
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
    .bind("resolver-fixture")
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
         VALUES (?, ?, ?, 'resolver-fixture', '0.0.0', 'localhost', ?, ?)",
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
        operation_summary: "resolver test".to_string(),
    };
    h.engine
        .check(cap.id, &CapabilityGrant::CredentialManage, ctx)
        .await
        .unwrap()
}

async fn enroll(h: &Harness, secret: &[u8]) -> CredentialId {
    let pass = manage_pass(h).await;
    h.broker
        .enroll(
            pass,
            h.user,
            "anthropic".to_string(),
            CredentialKind::ApiKey,
            "probe".to_string(),
            vec![],
            Secret::new(secret.to_vec()),
            None,
            h.session,
        )
        .await
        .unwrap()
        .id
}

fn probe_consumer() -> ResolveConsumer {
    ResolveConsumer::BackendProbe {
        backend_id: "00000000-0000-4000-8000-0000000000be".to_string(),
    }
}

async fn resolved_events(audit: &Arc<dyn AuditLog>) -> Vec<AuditEntry> {
    audit
        .query(AuditQuery {
            event_kind: Some("credential.resolved".to_string()),
            ..Default::default()
        })
        .await
        .unwrap()
}

// =============================================================================
// Cache + audit semantics
// =============================================================================

#[tokio::test]
async fn miss_reads_store_and_audits_hit_is_silent() {
    let h = open_harness().await;
    let id = enroll(&h, b"sk-ant-api03-test-bytes").await;
    let resolver = CredentialResolver::new(h.broker.clone() as Arc<dyn Broker>);

    // Miss: store egress, one audit event.
    let s1 = resolver.resolve(id, &probe_consumer()).await.unwrap();
    assert_eq!(s1.as_bytes(), b"sk-ant-api03-test-bytes");
    let events = resolved_events(&h.audit).await;
    assert_eq!(events.len(), 1, "one credential.resolved per store egress");

    // The payload carries ids + discriminants only; attribution is
    // owner + kernel (no session).
    let payload =
        proxenos_proto::audit::CredentialResolvedPayload::decode(events[0].payload.as_slice())
            .unwrap();
    assert_eq!(payload.credential_id, id.0.to_string());
    assert_eq!(payload.consumer, "backend_probe");
    assert_eq!(payload.context, "00000000-0000-4000-8000-0000000000be");
    assert_eq!(events[0].actor_user, Some(h.user));
    assert_eq!(events[0].actor_session, None, "kernel-attributed");

    // Hit: plaintext does not leave the store; deliberately silent.
    let s2 = resolver.resolve(id, &probe_consumer()).await.unwrap();
    assert_eq!(s2.as_bytes(), b"sk-ant-api03-test-bytes");
    assert_eq!(
        resolved_events(&h.audit).await.len(),
        1,
        "a cache hit must not audit"
    );
}

#[tokio::test]
async fn invalidate_picks_up_rotation_and_reaudits() {
    let h = open_harness().await;
    let id = enroll(&h, b"old-bytes").await;
    let resolver = CredentialResolver::new(h.broker.clone() as Arc<dyn Broker>);

    let s1 = resolver.resolve(id, &probe_consumer()).await.unwrap();
    assert_eq!(s1.as_bytes(), b"old-bytes");

    // Rotate is id-stable: backend bytes swap under the same id.
    let pass = manage_pass(&h).await;
    h.broker
        .rotate(pass, id, Secret::new(b"new-bytes".to_vec()), h.session)
        .await
        .unwrap();

    // Still cached: the stale window between rotate and eviction is the
    // documented design (the probe's 401 handler drives invalidate).
    let stale = resolver.resolve(id, &probe_consumer()).await.unwrap();
    assert_eq!(stale.as_bytes(), b"old-bytes");
    assert_eq!(resolved_events(&h.audit).await.len(), 1);

    // Evict -> next resolve re-reads the store: new bytes, new audit.
    resolver.invalidate(id);
    let fresh = resolver.resolve(id, &probe_consumer()).await.unwrap();
    assert_eq!(fresh.as_bytes(), b"new-bytes");
    assert_eq!(resolved_events(&h.audit).await.len(), 2);
}

#[tokio::test]
async fn revoked_fails_on_next_resolve_even_when_cached() {
    let h = open_harness().await;
    let id = enroll(&h, b"to-be-revoked").await;
    let resolver = CredentialResolver::new(h.broker.clone() as Arc<dyn Broker>);

    resolver.resolve(id, &probe_consumer()).await.unwrap();

    let pass = manage_pass(&h).await;
    h.broker
        .revoke(pass, id, "test".to_string(), h.session)
        .await
        .unwrap();

    // The metadata re-check on every call means the cache never serves
    // a revoked credential's plaintext.
    let err = resolver.resolve(id, &probe_consumer()).await.unwrap_err();
    assert!(matches!(err, CredentialError::Revoked), "{err:?}");
    assert_eq!(
        resolved_events(&h.audit).await.len(),
        1,
        "no egress event for the refused resolve"
    );
}

#[tokio::test]
async fn missing_credential_is_not_found() {
    let h = open_harness().await;
    let resolver = CredentialResolver::new(h.broker.clone() as Arc<dyn Broker>);
    let err = resolver
        .resolve(CredentialId(Uuid::new_v4()), &probe_consumer())
        .await
        .unwrap_err();
    assert!(matches!(err, CredentialError::NotFound), "{err:?}");
}

#[tokio::test]
async fn broker_resolve_for_daemon_refuses_revoked_directly() {
    // Defense in depth: the broker method re-checks revocation itself,
    // independent of the resolver's metadata pre-check.
    let h = open_harness().await;
    let id = enroll(&h, b"bytes").await;
    let pass = manage_pass(&h).await;
    h.broker
        .revoke(pass, id, "test".to_string(), h.session)
        .await
        .unwrap();

    let err = h
        .broker
        .resolve_for_daemon(id, &probe_consumer())
        .await
        .unwrap_err();
    assert!(matches!(err, CredentialError::Revoked), "{err:?}");
    assert!(resolved_events(&h.audit).await.is_empty());
}

#[tokio::test]
async fn resolve_stamps_last_used_at() {
    let h = open_harness().await;
    let id = enroll(&h, b"bytes").await;
    let resolver = CredentialResolver::new(h.broker.clone() as Arc<dyn Broker>);

    assert!(
        h.broker
            .get_metadata(id)
            .await
            .unwrap()
            .unwrap()
            .last_used_at
            .is_none()
    );
    resolver.resolve(id, &probe_consumer()).await.unwrap();
    assert!(
        h.broker
            .get_metadata(id)
            .await
            .unwrap()
            .unwrap()
            .last_used_at
            .is_some(),
        "a resolution is a use; last_used_at stamps (best-effort)"
    );
}

// =============================================================================
// Consumer discriminants
// =============================================================================

#[test]
fn consumer_str_is_in_the_append_only_set() {
    // Every ResolveConsumer discriminant must be registered in the append-only
    // proxenos_audit::CREDENTIAL_RESOLVE_CONSUMERS set, and carry its backend id
    // as the audit context. MeshDispatch included — the byzantion/4.3 variant
    // had no coverage of its own before M5.
    for consumer in [
        ResolveConsumer::BackendProbe {
            backend_id: "b".to_string(),
        },
        ResolveConsumer::PoolCalibrate {
            backend_id: "b".to_string(),
        },
        ResolveConsumer::EndpointDispatch {
            backend_id: "b".to_string(),
        },
        ResolveConsumer::MeshDispatch {
            backend_id: "b".to_string(),
        },
    ] {
        assert!(
            CREDENTIAL_RESOLVE_CONSUMERS.contains(&consumer.consumer_str()),
            "{} must be registered in CREDENTIAL_RESOLVE_CONSUMERS (append-only)",
            consumer.consumer_str()
        );
        assert_eq!(consumer.context().as_deref(), Some("b"));
    }
    // Pin the exact strings too -- consumer_str's match arms are
    // append-only, so a copy-paste collision between two variants must
    // fail here even though both would still pass the set-membership
    // check above.
    assert_eq!(
        ResolveConsumer::BackendProbe {
            backend_id: "b".into()
        }
        .consumer_str(),
        "backend_probe"
    );
    assert_eq!(
        ResolveConsumer::PoolCalibrate {
            backend_id: "b".into()
        }
        .consumer_str(),
        "pool_calibrate"
    );
    assert_eq!(
        ResolveConsumer::EndpointDispatch {
            backend_id: "b".into()
        }
        .consumer_str(),
        "endpoint_dispatch"
    );
    assert_eq!(
        ResolveConsumer::MeshDispatch {
            backend_id: "b".into()
        }
        .consumer_str(),
        "mesh_dispatch"
    );
}

#[tokio::test]
async fn resolver_debug_never_leaks_and_reports_cache_size() {
    let h = open_harness().await;
    let resolver = CredentialResolver::new(h.broker.clone() as Arc<dyn Broker>);
    assert!(format!("{resolver:?}").contains("cached_entries: 0"));

    let id = enroll(&h, b"resolver-debug-secret").await;
    resolver.resolve(id, &probe_consumer()).await.unwrap();
    let formatted = format!("{resolver:?}");
    assert!(formatted.contains("CredentialResolver"), "{formatted}");
    assert!(formatted.contains("cached_entries: 1"), "{formatted}");
    assert!(
        !formatted.contains("resolver-debug-secret"),
        "Debug output leaked cached secret bytes: {formatted}"
    );
}
