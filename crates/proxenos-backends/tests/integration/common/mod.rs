// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! Shared harness for the registry-backed tests: the 2.4 `reconcile_pools`
//! tests (a scripted fake adapter) and the 2.5 wiremock end-to-end test (the
//! real `MlxAdapter`). Mirrors `proxenos-pools/tests/integration/registry.rs`: a tempdir
//! [`proxenos_store::Store`] (migration 0004) + a real [`SqliteAuditLog`] +
//! an [`SqlitePoolRegistry`], plus a seeded FK-valid session for the
//! operator-attributed `backend.registered` event.
//!
//! `#![allow(dead_code)]` because each integration test binary `mod common;`'s
//! this file and uses a different subset of the helpers.
#![allow(dead_code)]

use proxenos_audit::{AuditLog, AuditQuery, SqliteAuditLog};
use proxenos_capabilities::{
    CapabilityBinding, CapabilityCheckPass, CapabilityEngine, CapabilityEngineImpl,
    CapabilityGrant, CheckContext,
};
use proxenos_credentials::backend::{MemoryBackend, StorageBackend};
use proxenos_credentials::{Broker, BrokerImpl, CredentialKind, CredentialResolver, Secret};
use proxenos_pools::{
    BackendConfig, BackendKind, BackendManagement, BatchBehavior, ConcurrencyProfile, NodeId,
    PagingPolicy, SovereigntyClass, SqlitePoolRegistry, TrustClassIsolation,
};
use proxenos_store::Store;
use proxenos_types::{CredentialId, SessionId, UserId};
use std::sync::Arc;
use tempfile::TempDir;
use time::OffsetDateTime;
use time::format_description::well_known::Rfc3339;
use uuid::Uuid;
use wiremock::ResponseTemplate;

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

/// An LM Studio register config (v1.0/phase-9): a local, demand-paged,
/// dual-flavor engine — `DemandPaged` (so loaded models map to `Evictable`) and
/// `Local` sovereignty (routes without `allow_hosted`), keyless by default. The
/// reconcile probes `{endpoint_url}` → `/api/v1/models` via the adapter's origin.
pub fn lmstudio_backend_config(node: &str, endpoint_url: &str) -> BackendConfig {
    BackendConfig {
        node: NodeId::new(node).unwrap(),
        kind: BackendKind::LmStudio,
        paging_policy: PagingPolicy::DemandPaged,
        endpoint_url: endpoint_url.to_string(),
        memory_ceiling_bytes: None,
        concurrency_budget: 4,
        concurrency_profile: ConcurrencyProfile::ConcurrentOk,
        batch_behavior: BatchBehavior::Neutral,
        sovereignty_default: SovereigntyClass::Local,
        trust_class_isolation: TrustClassIsolation::Shared,
        backend_management: BackendManagement::External,
        credential: None,
        model_filter: vec![],
    }
}

/// A vLLM register config (the byzantion-arc vLLM patch item): a local,
/// **Pinned**, dual-flavor engine — one model per process (every listed model
/// maps `Resident`), `SerializesWithQueue` + `RewardsBatch` (vLLM continuous
/// batching), `Local` sovereignty (routes without `allow_hosted`). Keyless by
/// default; `credential` set exercises the probe's Bearer attach + the 401
/// retry path (vLLM's `--api-key` guards `/v1/models`).
pub fn vllm_backend_config(
    node: &str,
    endpoint_url: &str,
    credential: Option<CredentialId>,
) -> BackendConfig {
    BackendConfig {
        node: NodeId::new(node).unwrap(),
        kind: BackendKind::Vllm,
        paging_policy: PagingPolicy::Pinned,
        endpoint_url: endpoint_url.to_string(),
        memory_ceiling_bytes: None,
        concurrency_budget: 8,
        concurrency_profile: ConcurrencyProfile::SerializesWithQueue { depth: 8 },
        batch_behavior: BatchBehavior::RewardsBatch,
        sovereignty_default: SovereigntyClass::Local,
        trust_class_isolation: TrustClassIsolation::Shared,
        backend_management: BackendManagement::External,
        credential,
        model_filter: vec![],
    }
}

/// A hosted-backend register config: `Hosted` paging, the given kind / endpoint
/// / credential / model_filter, `HostedTrusted` sovereignty (v1.0/phase-5).
pub fn hosted_backend_config(
    node: &str,
    kind: BackendKind,
    endpoint_url: &str,
    credential: Option<CredentialId>,
    model_filter: Vec<String>,
) -> BackendConfig {
    BackendConfig {
        node: NodeId::new(node).unwrap(),
        kind,
        paging_policy: PagingPolicy::Hosted,
        endpoint_url: endpoint_url.to_string(),
        memory_ceiling_bytes: None,
        concurrency_budget: 8,
        concurrency_profile: ConcurrencyProfile::ConcurrentOk,
        batch_behavior: BatchBehavior::Neutral,
        sovereignty_default: SovereigntyClass::HostedTrusted,
        trust_class_isolation: TrustClassIsolation::Shared,
        backend_management: BackendManagement::External,
        credential,
        model_filter,
    }
}

/// The daemon-internal credential machinery for the resolver-aware reconcile
/// tests (v1.0/phase-5): a real `BrokerImpl` over an in-process `MemoryBackend`
/// plus a [`CredentialResolver`] over it. Decoupled from the pool registry — the
/// only link is the [`CredentialId`] string a backend stores. Keyless reconcile
/// tests use `harness.resolver` without enrolling anything.
pub struct CredHarness {
    /// The resolver to hand `reconcile_pools`.
    pub resolver: CredentialResolver,
    /// The broker the resolver reads through (for revoke/rotate in tests).
    pub broker: Arc<BrokerImpl>,
    /// The capability engine (mints the `CredentialManage` pass for enroll).
    pub engine: Arc<dyn CapabilityEngine>,
    /// The owner the credentials are enrolled under.
    pub user: UserId,
    /// The session the enroll/revoke are attributed to.
    pub session: SessionId,
    _tmp: TempDir,
    _store: Store,
}

/// Build a [`CredHarness`] (own tempdir store; nothing enrolled).
pub async fn cred_harness() -> CredHarness {
    let tmp = TempDir::new().unwrap();
    let store = Store::open(tmp.path()).await.unwrap();
    let pool = store.pool().clone();
    let audit = Arc::new(SqliteAuditLog::open(pool.clone()).await.unwrap()) as Arc<dyn AuditLog>;
    let engine: Arc<dyn CapabilityEngine> =
        Arc::new(CapabilityEngineImpl::new(pool.clone(), Arc::clone(&audit)));
    let backend: Box<dyn StorageBackend> = Box::new(MemoryBackend::new());
    let (user, session) = seed_session_for_user(&pool).await;
    let broker = Arc::new(BrokerImpl::new(
        pool.clone(),
        backend,
        Arc::clone(&engine),
        Arc::clone(&audit),
    ));
    let resolver = CredentialResolver::new(broker.clone() as Arc<dyn Broker>);
    CredHarness {
        resolver,
        broker,
        engine,
        user,
        session,
        _tmp: tmp,
        _store: store,
    }
}

impl CredHarness {
    /// Enroll an `ApiKey` credential for `provider` (label unique per provider)
    /// and return its id.
    pub async fn enroll(&self, provider: &str, secret: &[u8]) -> CredentialId {
        let pass = self.manage_pass().await;
        self.broker
            .enroll(
                pass,
                self.user,
                provider.to_string(),
                CredentialKind::ApiKey,
                format!("probe-{provider}"),
                vec![],
                Secret::new(secret.to_vec()),
                None,
                self.session,
            )
            .await
            .unwrap()
            .id
    }

    /// Revoke a credential (drives the credential-failure-isolation path).
    pub async fn revoke(&self, id: CredentialId) {
        let pass = self.manage_pass().await;
        self.broker
            .revoke(pass, id, "test".to_string(), self.session)
            .await
            .unwrap();
    }

    async fn manage_pass(&self) -> CapabilityCheckPass {
        let cap = self
            .engine
            .issue(
                CapabilityGrant::CredentialManage,
                CapabilityBinding::Session(self.session),
                self.user,
                self.session,
                None,
                "test-cred-manage".to_string(),
            )
            .await
            .unwrap();
        let ctx = CheckContext {
            calling_task: None,
            calling_session: Some(self.session),
            calling_sandbox: None,
            operation_summary: "hosted reconcile test".to_string(),
        };
        self.engine
            .check(cap.id, &CapabilityGrant::CredentialManage, ctx)
            .await
            .unwrap()
    }
}

/// Wrap a JSON-string fixture in a wiremock 200 response. Shared by the
/// adapter wiremock e2e tests (oMLX, hosted, bench).
pub fn json_200(body: &str) -> ResponseTemplate {
    let value: serde_json::Value = serde_json::from_str(body).expect("fixture must be valid JSON");
    ResponseTemplate::new(200).set_body_json(value)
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
    seed_session_for_user(pool).await.1
}

/// The shared seed: a FK-valid `(user, auth_method, session)` chain. Returns
/// both ids.
async fn seed_session_for_user(pool: &sqlx::SqlitePool) -> (UserId, SessionId) {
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
    (UserId(user_id), SessionId(session_id))
}
