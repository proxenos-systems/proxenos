// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Dustin Douglas

//! Shared harness for the registry-backed tests: the 2.4 `reconcile_pools`
//! tests (a scripted fake adapter) and the 2.5 wiremock end-to-end test (the
//! real `MlxAdapter`). Mirrors `proxenos-pools/tests/registry.rs`: a tempdir
//! [`proxenos_store::Store`] (migration 0004) + a real [`SqliteAuditLog`] +
//! an [`SqlitePoolRegistry`], plus a seeded FK-valid session for the
//! operator-attributed `backend.registered` event.
//!
//! `#![allow(dead_code)]` because each integration test binary `mod common;`'s
//! this file and uses a different subset of the helpers.
#![allow(dead_code)]

use proxenos_audit::{AuditLog, AuditQuery, SqliteAuditLog};
use proxenos_pools::{
    BackendConfig, BackendKind, BackendManagement, BatchBehavior, ConcurrencyProfile, NodeId,
    PagingPolicy, SovereigntyClass, SqlitePoolRegistry, TrustClassIsolation,
};
use proxenos_store::Store;
use proxenos_types::SessionId;
use std::sync::Arc;
use tempfile::TempDir;
use time::OffsetDateTime;
use time::format_description::well_known::Rfc3339;
use uuid::Uuid;

/// Open a tempdir-backed registry + audit log and seed an operator session. The
/// `TempDir` / `Store` are returned so the caller keeps them (and the DB file)
/// alive for the test's duration.
pub async fn open_registry() -> (
    TempDir,
    Store,
    Arc<dyn AuditLog>,
    SqlitePoolRegistry,
    SessionId,
) {
    let tmp = TempDir::new().unwrap();
    let store = Store::open(tmp.path()).await.unwrap();
    let audit =
        Arc::new(SqliteAuditLog::open(store.pool().clone()).await.unwrap()) as Arc<dyn AuditLog>;
    let actor = seed_session(store.pool()).await;
    let registry = SqlitePoolRegistry::new(store.pool().clone(), audit.clone());
    (tmp, store, audit, registry, actor)
}

/// A backend-register config for `node`: MLX / demand-paged, with the given
/// loopback endpoint (the reconcile probes this URL through the adapter).
pub fn backend_config(node: &str, endpoint_url: &str) -> BackendConfig {
    BackendConfig {
        node: NodeId::new(node).unwrap(),
        kind: BackendKind::Mlx,
        paging_policy: PagingPolicy::DemandPaged,
        endpoint_url: endpoint_url.to_string(),
        memory_ceiling_bytes: None,
        concurrency_budget: 8,
        concurrency_profile: ConcurrencyProfile::SerializesWithQueue { depth: 8 },
        batch_behavior: BatchBehavior::RewardsBatch,
        sovereignty_default: SovereigntyClass::Local,
        trust_class_isolation: TrustClassIsolation::Shared,
        backend_management: BackendManagement::External,
        credential: None,
        model_filter: vec![],
    }
}

/// Count audit events of a given kind (e.g. `pool.removed`).
pub async fn count_kind(audit: &Arc<dyn AuditLog>, kind: &str) -> usize {
    audit
        .query(AuditQuery {
            event_kind: Some(kind.to_string()),
            ..Default::default()
        })
        .await
        .unwrap()
        .len()
}

/// Seed a FK-valid `(user, auth_method, session)` chain and return the session
/// id — `register_backend` attributes its `backend.registered` event to it, and
/// `audit_entries.actor_session` has an FK to `sessions(id)`.
async fn seed_session(pool: &sqlx::SqlitePool) -> SessionId {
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
    .bind("Reconcile Fixture")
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
    .bind(format!("{{\"uid_or_sid\":\"{auth_id}\"}}"))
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
    SessionId(session_id)
}
