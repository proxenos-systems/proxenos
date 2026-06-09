// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Dustin Douglas

//! `reconcile_pools` against a real `SqlitePoolRegistry` (tempdir) driven by a
//! scripted fake adapter — no HTTP. Covers the four reconcile behaviors:
//! upsert-on-reachable, vanished-model removal, down-backend no-churn, and the
//! probe-`Err` → fresh-stamped-Unreachable path (refinement 3), plus the
//! no-adapter skip. The 2.5 wiremock test exercises the same reconcile with the
//! real `MlxAdapter` over the wire.

mod common;

use common::{backend_config, count_kind, open_registry};
use proxenos_backends::{
    AdapterError, BackendAdapter, DiscoveredPool, ProbeResult, reconcile_pools,
};
use proxenos_pools::{
    Acceleration, BackendKind, Modality, ModelFacts, PoolRegistry, Reachability, Residency,
};
use std::sync::Arc;

// --- the scripted fake adapter ------------------------------------------------

enum Scripted {
    Reachable {
        version: Option<String>,
        ceiling: Option<u64>,
        pools: Vec<DiscoveredPool>,
    },
    Down,
    Error,
}

struct FakeAdapter {
    kind: BackendKind,
    scripted: Scripted,
}

impl FakeAdapter {
    fn reachable(version: Option<&str>, ceiling: Option<u64>, pools: Vec<DiscoveredPool>) -> Self {
        Self {
            kind: BackendKind::Mlx,
            scripted: Scripted::Reachable {
                version: version.map(str::to_string),
                ceiling,
                pools,
            },
        }
    }
    fn down() -> Self {
        Self {
            kind: BackendKind::Mlx,
            scripted: Scripted::Down,
        }
    }
    fn error() -> Self {
        Self {
            kind: BackendKind::Mlx,
            scripted: Scripted::Error,
        }
    }
}

#[async_trait::async_trait]
impl BackendAdapter for FakeAdapter {
    fn kind(&self) -> BackendKind {
        self.kind
    }
    async fn probe(&self, _endpoint_url: &str) -> Result<ProbeResult, AdapterError> {
        match &self.scripted {
            Scripted::Reachable {
                version,
                ceiling,
                pools,
            } => Ok(ProbeResult {
                reachable: true,
                backend_version: version.clone(),
                observed_memory_ceiling_bytes: *ceiling,
                pools: pools.clone(),
            }),
            Scripted::Down => Ok(ProbeResult {
                reachable: false,
                backend_version: None,
                observed_memory_ceiling_bytes: None,
                pools: Vec::new(),
            }),
            Scripted::Error => Err(AdapterError::MalformedResponse {
                endpoint: "/v1/models/status".to_string(),
                detail: "fake fault".to_string(),
            }),
        }
    }
}

fn discovered(model: &str, residency: Residency) -> DiscoveredPool {
    DiscoveredPool {
        model_variant_id: model.to_string(),
        serving_variant: None,
        model_facts: ModelFacts {
            total_params: None,
            active_params: None,
            context_window: Some(8192),
            modality: vec![Modality::Text],
            quantization: None,
            mtp_capable: false,
            family: Some("test".to_string()),
        },
        acceleration: Acceleration {
            mtp_active: false,
            draft_model: None,
        },
        residency,
        effective_throughput: None,
    }
}

fn adapters(a: FakeAdapter) -> Vec<Box<dyn BackendAdapter>> {
    vec![Box::new(a)]
}

// --- the scenarios ------------------------------------------------------------

#[tokio::test]
async fn reachable_probe_records_facts_and_upserts_pools() {
    let (_tmp, _store, _audit, reg, actor) = open_registry().await;
    let id = reg
        .register_backend(backend_config("local", "http://127.0.0.1:8000/v1"), actor)
        .await
        .unwrap();
    let registry: Arc<dyn PoolRegistry> = Arc::new(reg);

    let report = reconcile_pools(
        &registry,
        &adapters(FakeAdapter::reachable(
            Some("0.4.2"),
            Some(115_448_725_504),
            vec![
                discovered("modelA", Residency::Resident),
                discovered("modelB", Residency::PagedOut),
            ],
        )),
    )
    .await
    .unwrap();

    assert_eq!(report.backends_probed, 1);
    assert_eq!(report.backends_reachable, 1);
    assert_eq!(report.pools_upserted, 2);
    assert_eq!(report.pools_removed, 0);

    // The backend shows reachable + the observed version/ceiling + a stamp.
    let b = registry.get_backend(&id).await.unwrap().unwrap();
    assert_eq!(b.reachability, Reachability::Reachable);
    assert_eq!(b.backend_version.as_deref(), Some("0.4.2"));
    assert_eq!(b.memory_ceiling_bytes, Some(115_448_725_504));
    assert!(b.last_probed_at.is_some());

    // Two pools, on this backend, with the reconcile-supplied local-free cost.
    let pools = registry.list_pools(true).await.unwrap();
    assert_eq!(pools.len(), 2);
    assert!(pools.iter().all(|p| p.backend_instance == id));
    assert!(pools.iter().all(
        |p| p.cost_vector.input_usd_per_mtok == 0.0 && p.cost_vector.output_usd_per_mtok == 0.0
    ));
    let resident = pools
        .iter()
        .find(|p| p.model_variant_id == "modelA")
        .unwrap();
    assert_eq!(resident.residency, Residency::Resident);
}

#[tokio::test]
async fn vanished_models_are_removed_on_the_next_pass() {
    let (_tmp, _store, audit, reg, actor) = open_registry().await;
    reg.register_backend(backend_config("local", "http://127.0.0.1:8000/v1"), actor)
        .await
        .unwrap();
    let registry: Arc<dyn PoolRegistry> = Arc::new(reg);

    // Pass 1: two models.
    reconcile_pools(
        &registry,
        &adapters(FakeAdapter::reachable(
            Some("0.4.2"),
            Some(1 << 40),
            vec![
                discovered("modelA", Residency::Resident),
                discovered("modelB", Residency::Evictable),
            ],
        )),
    )
    .await
    .unwrap();
    assert_eq!(registry.list_pools(true).await.unwrap().len(), 2);

    // Pass 2: modelB has vanished from the backend.
    let report = reconcile_pools(
        &registry,
        &adapters(FakeAdapter::reachable(
            Some("0.4.2"),
            Some(1 << 40),
            vec![discovered("modelA", Residency::Resident)],
        )),
    )
    .await
    .unwrap();
    assert_eq!(report.pools_upserted, 1);
    assert_eq!(report.pools_removed, 1);

    let pools = registry.list_pools(true).await.unwrap();
    assert_eq!(pools.len(), 1);
    assert_eq!(pools[0].model_variant_id, "modelA");
    assert_eq!(count_kind(&audit, "pool.removed").await, 1);
}

#[tokio::test]
async fn down_backend_keeps_its_pools() {
    let (_tmp, _store, _audit, reg, actor) = open_registry().await;
    let id = reg
        .register_backend(backend_config("local", "http://127.0.0.1:8000/v1"), actor)
        .await
        .unwrap();
    let registry: Arc<dyn PoolRegistry> = Arc::new(reg);

    // Seed a pool via a reachable pass.
    reconcile_pools(
        &registry,
        &adapters(FakeAdapter::reachable(
            Some("0.4.2"),
            Some(1 << 40),
            vec![discovered("modelA", Residency::Resident)],
        )),
    )
    .await
    .unwrap();
    let pool_stamp_before = registry.list_pools(true).await.unwrap()[0]
        .last_probed_at
        .clone();

    // The backend goes down (a clean reachable: false).
    let report = reconcile_pools(&registry, &adapters(FakeAdapter::down()))
        .await
        .unwrap();
    assert_eq!(report.backends_unreachable, 1);
    assert_eq!(report.pools_upserted, 0);
    assert_eq!(report.pools_removed, 0);

    // The pool survives untouched (no-churn — the row is not rewritten), and the
    // backend flipped to Unreachable.
    let pools = registry.list_pools(true).await.unwrap();
    assert_eq!(pools.len(), 1);
    assert_eq!(pools[0].model_variant_id, "modelA");
    assert_eq!(pools[0].last_probed_at, pool_stamp_before);
    let b = registry.get_backend(&id).await.unwrap().unwrap();
    assert_eq!(b.reachability, Reachability::Unreachable);
}

#[tokio::test]
async fn probe_error_marks_unreachable_with_fresh_stamp_and_keeps_facts() {
    let (_tmp, _store, _audit, reg, actor) = open_registry().await;
    let id = reg
        .register_backend(backend_config("local", "http://127.0.0.1:8000/v1"), actor)
        .await
        .unwrap();
    let registry: Arc<dyn PoolRegistry> = Arc::new(reg);

    // A first reachable pass establishes the version/ceiling + a pool.
    reconcile_pools(
        &registry,
        &adapters(FakeAdapter::reachable(
            Some("0.4.2"),
            Some(1 << 40),
            vec![discovered("modelA", Residency::Resident)],
        )),
    )
    .await
    .unwrap();

    // Now the adapter faults (a body it cannot parse).
    let report = reconcile_pools(&registry, &adapters(FakeAdapter::error()))
        .await
        .unwrap();
    assert_eq!(report.backends_unreachable, 1);
    assert_eq!(report.pools_removed, 0);
    assert_eq!(report.backend_errors, 0); // an adapter fault is not a backend error

    // Refinement 3: the Err path routes through record_backend_probe(_, false,
    // None, None) — Unreachable, a fresh last_probed_at, the pools preserved,
    // and the last-known version/ceiling untouched (None args don't clobber).
    let b = registry.get_backend(&id).await.unwrap().unwrap();
    assert_eq!(b.reachability, Reachability::Unreachable);
    assert!(b.last_probed_at.is_some());
    assert_eq!(b.backend_version.as_deref(), Some("0.4.2"));
    assert_eq!(b.memory_ceiling_bytes, Some(1 << 40));
    assert_eq!(registry.list_pools(true).await.unwrap().len(), 1);
}

#[tokio::test]
async fn backend_without_a_matching_adapter_is_skipped() {
    let (_tmp, _store, _audit, reg, actor) = open_registry().await;
    let id = reg
        .register_backend(backend_config("local", "http://127.0.0.1:8000/v1"), actor)
        .await
        .unwrap();
    let registry: Arc<dyn PoolRegistry> = Arc::new(reg);

    // No adapters at all — nothing matches the Mlx backend.
    let no_adapters: Vec<Box<dyn BackendAdapter>> = Vec::new();
    let report = reconcile_pools(&registry, &no_adapters).await.unwrap();
    assert_eq!(report.backends_probed, 1);
    assert_eq!(report.backends_skipped, 1);
    assert_eq!(report.backends_reachable, 0);

    // The skipped backend is never written — still Unreachable, never probed.
    let b = registry.get_backend(&id).await.unwrap().unwrap();
    assert_eq!(b.reachability, Reachability::Unreachable);
    assert_eq!(b.last_probed_at, None);
}
