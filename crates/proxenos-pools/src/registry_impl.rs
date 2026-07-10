// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! The SQLite-backed [`PoolRegistry`] implementation (v1.0/phase-1 milestone
//! 1.3).
//!
//! `SqlitePoolRegistry` mirrors `CapabilityEngineImpl`: a `PoolStore` over the
//! shared SQLite pool plus an `Arc<dyn AuditLog>`. The store owns the SQL; this
//! layer adds audit emission and actor attribution.
//!
//! **Audit is appended after the row commits.** [`AuditLog::append`] takes its
//! own connection and `BEGIN IMMEDIATE` / `COMMIT`, so it cannot enlist in the
//! store's transaction — the row write commits first, then the event is
//! appended (the `CapabilityEngineImpl::revoke` pattern). Operator-driven kinds
//! carry the acting session; probe-driven kinds are system-attributed (no
//! session — pools are ownerless). Advisory residency / throughput writes are
//! not audited.

use crate::error::PoolError;
use crate::registry::{BackendConfig, PoolFilter, PoolRegistry, ProbedPool};
use crate::store::PoolStore;
use crate::types::{
    BackendInstance, CapabilityClass, Pool, Reachability, Residency, ThroughputSample,
    backend_kind_str, capability_class_str, paging_policy_str, reachability_str,
};
use async_trait::async_trait;
use proxenos_audit::{AuditLog, build_event};
use proxenos_proto::audit as audit_proto;
use proxenos_types::{BackendInstanceId, PoolId, SessionId};
use sqlx::SqlitePool;
use std::sync::Arc;
use uuid::Uuid;

/// SQLite-backed pool registry: a `PoolStore` plus an audit log.
pub struct SqlitePoolRegistry {
    store: PoolStore,
    audit: Arc<dyn AuditLog>,
}

impl SqlitePoolRegistry {
    /// Construct over a `pool` from `proxenos_store::Store::open` (migration
    /// `0004` applied) and the daemon's audit log.
    pub fn new(pool: SqlitePool, audit: Arc<dyn AuditLog>) -> Self {
        Self {
            store: PoolStore::new(pool),
            audit,
        }
    }
}

#[async_trait]
impl PoolRegistry for SqlitePoolRegistry {
    // ---- reads --------------------------------------------------------------

    async fn list_routable_pools(&self, filter: PoolFilter) -> Result<Vec<Pool>, PoolError> {
        self.store.list_routable_pools(&filter).await
    }

    async fn get_pool(&self, id: &PoolId) -> Result<Option<Pool>, PoolError> {
        self.store.get_pool(id).await
    }

    async fn get_backend(
        &self,
        id: &BackendInstanceId,
    ) -> Result<Option<BackendInstance>, PoolError> {
        self.store.get_backend(id).await
    }

    async fn list_pools(&self, include_disabled: bool) -> Result<Vec<Pool>, PoolError> {
        self.store.list_pools(include_disabled).await
    }

    async fn list_backends(&self) -> Result<Vec<BackendInstance>, PoolError> {
        self.store.list_backends().await
    }

    // ---- probe-driven writes ------------------------------------------------

    async fn upsert_pool_from_probe(&self, probed: ProbedPool) -> Result<PoolId, PoolError> {
        let (id, inserted) = self.store.upsert_pool_from_probe(&probed).await?;
        if inserted {
            let payload = audit_proto::PoolDiscoveredPayload {
                pool_id: id.0.to_string(),
                backend_id: probed.backend_instance.0.to_string(),
                model_variant_id: probed.model_variant_id.clone(),
            };
            self.audit
                .append(build_event(payload, None, None, None, None))
                .await?;
        }
        Ok(id)
    }

    async fn record_backend_probe(
        &self,
        id: &BackendInstanceId,
        reachable: bool,
        backend_version: Option<String>,
        observed_ceiling: Option<u64>,
    ) -> Result<(), PoolError> {
        let to = if reachable {
            Reachability::Reachable
        } else {
            Reachability::Unreachable
        };
        if let Some(old) = self
            .store
            .record_backend_probe(id, reachable, backend_version, observed_ceiling)
            .await?
        {
            let payload = audit_proto::BackendReachabilityChangedPayload {
                backend_id: id.0.to_string(),
                from_state: reachability_str(old).to_string(),
                to_state: reachability_str(to).to_string(),
            };
            self.audit
                .append(build_event(payload, None, None, None, None))
                .await?;
        }
        Ok(())
    }

    async fn set_pool_residency(&self, id: &PoolId, residency: Residency) -> Result<(), PoolError> {
        self.store.set_pool_residency(id, residency).await
    }

    async fn record_pool_throughput(
        &self,
        id: &PoolId,
        sample: ThroughputSample,
    ) -> Result<(), PoolError> {
        self.store.record_pool_throughput(id, sample).await
    }

    async fn remove_pool(&self, id: &PoolId) -> Result<(), PoolError> {
        self.store.remove_pool(id).await?;
        let payload = audit_proto::PoolRemovedPayload {
            pool_id: id.0.to_string(),
            reason: "probe_unserved".to_string(),
        };
        self.audit
            .append(build_event(payload, None, None, None, None))
            .await?;
        Ok(())
    }

    // ---- management ---------------------------------------------------------

    async fn register_backend(
        &self,
        config: BackendConfig,
        actor: SessionId,
    ) -> Result<BackendInstanceId, PoolError> {
        let backend = BackendInstance {
            id: BackendInstanceId(Uuid::new_v4()),
            node: config.node,
            kind: config.kind,
            paging_policy: config.paging_policy,
            endpoint_url: config.endpoint_url,
            memory_ceiling_bytes: config.memory_ceiling_bytes,
            concurrency_budget: config.concurrency_budget,
            concurrency_profile: config.concurrency_profile,
            batch_behavior: config.batch_behavior,
            sovereignty_default: config.sovereignty_default,
            trust_class_isolation: config.trust_class_isolation,
            backend_management: config.backend_management,
            // The v1.0/phase-2 probe fills these in.
            reachability: Reachability::Unreachable,
            last_probed_at: None,
            backend_version: None,
            credential: config.credential,
            model_filter: config.model_filter,
        };
        self.store.insert_backend(&backend).await?;
        let payload = audit_proto::BackendRegisteredPayload {
            backend_id: backend.id.0.to_string(),
            node_id: backend.node.as_str().to_string(),
            backend_kind: backend_kind_str(backend.kind).to_string(),
            paging_policy: paging_policy_str(backend.paging_policy).to_string(),
        };
        self.audit
            .append(build_event(payload, None, Some(actor), None, None))
            .await?;
        Ok(backend.id)
    }

    async fn remove_backend(
        &self,
        id: &BackendInstanceId,
        actor: SessionId,
    ) -> Result<(), PoolError> {
        let pools_removed = self.store.remove_backend(id).await?;
        let payload = audit_proto::BackendRemovedPayload {
            backend_id: id.0.to_string(),
            pools_removed,
        };
        self.audit
            .append(build_event(payload, None, Some(actor), None, None))
            .await?;
        Ok(())
    }

    async fn set_pool_enablement(
        &self,
        id: &PoolId,
        enabled: bool,
        actor: SessionId,
    ) -> Result<(), PoolError> {
        self.store.set_pool_enablement(id, enabled).await?;
        let payload = audit_proto::PoolEnablementChangedPayload {
            pool_id: id.0.to_string(),
            enabled,
        };
        self.audit
            .append(build_event(payload, None, Some(actor), None, None))
            .await?;
        Ok(())
    }

    async fn get_class_override(
        &self,
        model_variant_id: &str,
    ) -> Result<Option<CapabilityClass>, PoolError> {
        let key = trim_model_variant_id(model_variant_id)?;
        self.store.get_class_override(key).await
    }

    async fn set_class_override(
        &self,
        model_variant_id: &str,
        class: Option<CapabilityClass>,
        actor: SessionId,
    ) -> Result<(), PoolError> {
        let key = trim_model_variant_id(model_variant_id)?;
        self.store.set_class_override(key, class).await?;
        let payload = audit_proto::PoolOverrideSetPayload {
            model_variant_id: key.to_string(),
            override_kind: "class".to_string(),
            value: class.map(capability_class_str).unwrap_or("").to_string(),
        };
        self.audit
            .append(build_event(payload, None, Some(actor), None, None))
            .await?;
        Ok(())
    }
}

/// Trim an operator-supplied `model_variant_id` and reject empty-after-trim.
/// The override table is exact-string-keyed, so a stray space would silently
/// never match — fail it loudly (`InvalidDescriptor`) instead.
fn trim_model_variant_id(raw: &str) -> Result<&str, PoolError> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(PoolError::InvalidDescriptor("model_variant_id is empty"));
    }
    Ok(trimmed)
}
