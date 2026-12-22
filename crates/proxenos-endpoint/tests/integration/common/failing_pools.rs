// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! A [`PoolRegistry`] whose `list_pools` always fails, for the endpoint's
//! read-failure answers (`owed/release-readiness/t13/35`).

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use async_trait::async_trait;
use proxenos_pools::{
    BackendConfig, BackendInstance, BackendInstanceId, CapabilityClass, Pool, PoolError,
    PoolFilter, PoolId, PoolRegistry, ProbedPool, Residency, ThroughputSample,
};
use proxenos_types::SessionId;

/// Every method but `list_pools` is the real registry's, so a request still
/// builds its snapshot and reaches the down check, whose read then fails.
pub struct FailingListPools {
    real: Arc<dyn PoolRegistry>,
    failed: AtomicUsize,
}

impl FailingListPools {
    pub fn over(real: Arc<dyn PoolRegistry>) -> Arc<Self> {
        Arc::new(Self {
            real,
            failed: AtomicUsize::new(0),
        })
    }

    /// How many reads have failed: a test's proof that its request got to one.
    pub fn failed(&self) -> usize {
        self.failed.load(Ordering::SeqCst)
    }
}

#[async_trait]
impl PoolRegistry for FailingListPools {
    async fn list_pools(&self, _include_disabled: bool) -> Result<Vec<Pool>, PoolError> {
        self.failed.fetch_add(1, Ordering::SeqCst);
        Err(PoolError::Storage(sqlx::Error::PoolClosed))
    }

    async fn list_routable_pools(&self, filter: PoolFilter) -> Result<Vec<Pool>, PoolError> {
        self.real.list_routable_pools(filter).await
    }

    async fn get_pool(&self, id: &PoolId) -> Result<Option<Pool>, PoolError> {
        self.real.get_pool(id).await
    }

    async fn get_backend(
        &self,
        id: &BackendInstanceId,
    ) -> Result<Option<BackendInstance>, PoolError> {
        self.real.get_backend(id).await
    }

    async fn list_backends(&self) -> Result<Vec<BackendInstance>, PoolError> {
        self.real.list_backends().await
    }

    async fn upsert_pool_from_probe(&self, probed: ProbedPool) -> Result<PoolId, PoolError> {
        self.real.upsert_pool_from_probe(probed).await
    }

    async fn record_backend_probe(
        &self,
        id: &BackendInstanceId,
        reachable: bool,
        backend_version: Option<String>,
        observed_ceiling: Option<u64>,
    ) -> Result<(), PoolError> {
        self.real
            .record_backend_probe(id, reachable, backend_version, observed_ceiling)
            .await
    }

    async fn set_pool_residency(&self, id: &PoolId, residency: Residency) -> Result<(), PoolError> {
        self.real.set_pool_residency(id, residency).await
    }

    async fn record_pool_throughput(
        &self,
        id: &PoolId,
        sample: ThroughputSample,
    ) -> Result<(), PoolError> {
        self.real.record_pool_throughput(id, sample).await
    }

    async fn remove_pool(&self, id: &PoolId) -> Result<(), PoolError> {
        self.real.remove_pool(id).await
    }

    async fn register_backend(
        &self,
        config: BackendConfig,
        actor: SessionId,
    ) -> Result<BackendInstanceId, PoolError> {
        self.real.register_backend(config, actor).await
    }

    async fn remove_backend(
        &self,
        id: &BackendInstanceId,
        actor: SessionId,
    ) -> Result<(), PoolError> {
        self.real.remove_backend(id, actor).await
    }

    async fn set_pool_enablement(
        &self,
        id: &PoolId,
        enabled: bool,
        actor: SessionId,
    ) -> Result<(), PoolError> {
        self.real.set_pool_enablement(id, enabled, actor).await
    }

    async fn get_class_override(
        &self,
        model_variant_id: &str,
    ) -> Result<Option<CapabilityClass>, PoolError> {
        self.real.get_class_override(model_variant_id).await
    }

    async fn set_class_override(
        &self,
        model_variant_id: &str,
        class: Option<CapabilityClass>,
        actor: SessionId,
    ) -> Result<(), PoolError> {
        self.real
            .set_class_override(model_variant_id, class, actor)
            .await
    }
}
