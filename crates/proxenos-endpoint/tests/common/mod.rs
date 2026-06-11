// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Dustin Douglas

//! Shared test harness for the endpoint crate: a full `EndpointState` over real
//! registries (a tempdir-backed `Store`) + a real credential resolver (over an
//! in-memory broker, inert for the keyless backends these tests use). Helpers
//! register routable pools pointing at arbitrary URLs (a `wiremock` mock, or a
//! dead port for failover) and seed exact-model aliases.

#![allow(dead_code)] // each test binary uses a different subset.

use std::sync::Arc;

use proxenos_audit::{AuditLog, SqliteAuditLog};
use proxenos_capabilities::{CapabilityEngine, CapabilityEngineImpl};
use proxenos_credentials::backend::MemoryBackend;
use proxenos_credentials::{Broker, BrokerImpl, CredentialResolver};
use proxenos_endpoint::EndpointState;
use proxenos_pools::{
    Acceleration, BackendConfig, BackendKind, BackendManagement, BatchBehavior, ConcurrencyProfile,
    CostVector, Modality, ModelFacts, NodeId, PagingPolicy, PoolRegistry, ProbedPool, Residency,
    SovereigntyClass, SqlitePoolRegistry, TrustClassIsolation,
};
use proxenos_routing::{
    AliasTarget, PolicyPreset, RouteAlias, RouteAliasRegistry, RouterState,
    SqliteRouteAliasRegistry,
};
use proxenos_store::Store;
use proxenos_types::SessionId;
use tempfile::TempDir;
use time::OffsetDateTime;
use time::format_description::well_known::Rfc3339;
use uuid::Uuid;

/// A full endpoint test fixture. Owns the tempdir + store (kept alive for the
/// test) and the concrete registries + resolver an [`EndpointState`] is built from.
pub struct Harness {
    _tmp: TempDir,
    _store: Store,
    pub audit: Arc<dyn AuditLog>,
    pub pools: Arc<SqlitePoolRegistry>,
    pub aliases: Arc<SqliteRouteAliasRegistry>,
    pub resolver: Arc<CredentialResolver>,
    pub actor: SessionId,
}

impl Harness {
    pub async fn new() -> Self {
        let tmp = TempDir::new().unwrap();
        let store = Store::open(tmp.path()).await.unwrap();
        let audit: Arc<dyn AuditLog> =
            Arc::new(SqliteAuditLog::open(store.pool().clone()).await.unwrap());
        let capabilities: Arc<dyn CapabilityEngine> = Arc::new(CapabilityEngineImpl::new(
            store.pool().clone(),
            audit.clone(),
        ));
        // A real broker over the in-memory backend — never exercised by the
        // keyless dispatch tests (no backend has a credential), but required to
        // construct the resolver `EndpointState` holds.
        let broker: Arc<dyn Broker> = Arc::new(BrokerImpl::new(
            store.pool().clone(),
            Box::new(MemoryBackend::new()),
            capabilities,
            audit.clone(),
        ));
        let resolver = Arc::new(CredentialResolver::new(broker));
        let pools = Arc::new(SqlitePoolRegistry::new(store.pool().clone(), audit.clone()));
        let aliases = Arc::new(SqliteRouteAliasRegistry::new(
            store.pool().clone(),
            audit.clone(),
        ));
        let actor = seed_session(store.pool()).await;
        Self {
            _tmp: tmp,
            _store: store,
            audit,
            pools,
            aliases,
            resolver,
            actor,
        }
    }

    /// Register a keyless backend at `url` serving one pool of `model` at the
    /// given `(input, output)` cost (cost steers `PreferCheapest` ranking for
    /// deterministic failover ordering). Sovereignty is `Local` so the hosted
    /// gate never interferes.
    pub async fn register_backend(
        &self,
        url: &str,
        kind: BackendKind,
        model: &str,
        cost: (f64, f64),
    ) {
        let cfg = BackendConfig {
            node: NodeId::local(),
            kind,
            paging_policy: PagingPolicy::DemandPaged,
            endpoint_url: url.to_string(),
            memory_ceiling_bytes: None,
            concurrency_budget: 4,
            concurrency_profile: ConcurrencyProfile::ConcurrentOk,
            batch_behavior: BatchBehavior::Neutral,
            sovereignty_default: SovereigntyClass::Local,
            trust_class_isolation: TrustClassIsolation::Shared,
            backend_management: BackendManagement::External,
            credential: None,
            model_filter: vec![],
        };
        let backend = self.pools.register_backend(cfg, self.actor).await.unwrap();
        self.pools
            .record_backend_probe(&backend, true, None, None)
            .await
            .unwrap();
        self.pools
            .upsert_pool_from_probe(ProbedPool {
                backend_instance: backend,
                model_variant_id: model.to_string(),
                serving_variant: None,
                model_facts: ModelFacts {
                    total_params: Some(8_000_000_000),
                    active_params: None,
                    context_window: Some(131_072),
                    modality: vec![Modality::Text],
                    quantization: None,
                    mtp_capable: false,
                    family: None,
                },
                acceleration: Acceleration {
                    mtp_active: false,
                    draft_model: None,
                },
                cost_vector: CostVector {
                    input_usd_per_mtok: cost.0,
                    output_usd_per_mtok: cost.1,
                    free_tier_quota_tok: None,
                },
                residency: Residency::Resident,
                effective_throughput: None,
            })
            .await
            .unwrap();
    }

    /// Seed an exact-model alias (`name` → `model`), so a client can send `name`
    /// and the dispatch path rewrites `model` to `model` — making the rewrite
    /// visible at the backend without class-derivation fiddliness.
    pub async fn set_model_alias(&self, name: &str, model: &str) {
        self.aliases
            .set_alias(
                RouteAlias {
                    name: name.to_string(),
                    target: AliasTarget::Model(model.to_string()),
                    policy: None,
                    allow_hosted: false,
                },
                self.actor,
            )
            .await
            .unwrap();
    }

    /// Build an `EndpointState` over the harness registries + resolver, with the
    /// given default preset and a fresh dispatch HTTP client (short connect
    /// timeout so a dead backend fails over fast).
    pub fn state(&self, default_preset: PolicyPreset) -> EndpointState {
        let http = reqwest::Client::builder()
            .connect_timeout(std::time::Duration::from_secs(2))
            .build()
            .unwrap();
        EndpointState::new(
            self.pools.clone() as Arc<dyn PoolRegistry>,
            self.aliases.clone() as Arc<dyn RouteAliasRegistry>,
            Arc::new(RouterState::new()),
            self.resolver.clone(),
            self.audit.clone(),
            default_preset,
            http,
        )
    }
}

/// Seed a real `users`/`auth_methods`/`sessions` row chain (the `register_backend`
/// audit's `actor_session` has an FK to `sessions(id)`); returns the session id.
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
    .bind("Endpoint Fixture")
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
         VALUES (?, ?, ?, 'endpoint-fixture', '0.0.0', 'localhost', ?, ?)",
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
