// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! `reconcile_pools` against a real `SqlitePoolRegistry` (tempdir) driven by a
//! scripted fake adapter — no HTTP. Covers the reconcile behaviors:
//! upsert-on-reachable, vanished-model removal, down-backend no-churn, the
//! probe-`Err` → fresh-stamped-Unreachable path (refinement 3), the no-adapter
//! skip, and the v1.0/phase-5 additions: `model_filter` application, the
//! 401-triggered credential re-resolution (retry-once), and credential-failure
//! isolation. The 2.5 wiremock test exercises the same reconcile with the real
//! `MlxAdapter` over the wire; `hosted_e2e.rs` does the hosted adapters.

use crate::common::{
    backend_config, count_kind, cred_harness, hosted_backend_config, open_registry,
};
use proxenos_backends::{
    AdapterError, BackendAdapter, DiscoveredPool, ProbeResult, reconcile_pools,
};
use proxenos_credentials::Secret;
use proxenos_pools::{
    Acceleration, BackendInstanceId, BackendKind, CostVector, Modality, ModelFacts, PoolRegistry,
    ProbedPool, Reachability, Residency,
};
use proxenos_types::CredentialId;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use uuid::Uuid;

// --- the scripted fake adapter ------------------------------------------------

enum Scripted {
    Reachable {
        version: Option<String>,
        ceiling: Option<u64>,
        pools: Vec<DiscoveredPool>,
    },
    Down,
    Error,
    /// Every probe returns HTTP 401 (a key the provider always rejects).
    Unauthorized,
    /// The first probe returns 401, every subsequent one is reachable — models
    /// a rotated key the reconcile picks up via invalidate + re-resolve + retry.
    AuthThenReachable {
        pools: Vec<DiscoveredPool>,
    },
}

struct FakeAdapter {
    kind: BackendKind,
    scripted: Scripted,
    /// Probe call counter (drives [`Scripted::AuthThenReachable`]).
    calls: AtomicUsize,
}

impl FakeAdapter {
    fn new(kind: BackendKind, scripted: Scripted) -> Self {
        Self {
            kind,
            scripted,
            calls: AtomicUsize::new(0),
        }
    }
    fn reachable(version: Option<&str>, ceiling: Option<u64>, pools: Vec<DiscoveredPool>) -> Self {
        Self::new(
            BackendKind::Mlx,
            Scripted::Reachable {
                version: version.map(str::to_string),
                ceiling,
                pools,
            },
        )
    }
    fn down() -> Self {
        Self::new(BackendKind::Mlx, Scripted::Down)
    }
    fn error() -> Self {
        Self::new(BackendKind::Mlx, Scripted::Error)
    }
    fn unauthorized() -> Self {
        Self::new(BackendKind::Mlx, Scripted::Unauthorized)
    }
    fn auth_then_reachable(pools: Vec<DiscoveredPool>) -> Self {
        Self::new(BackendKind::Mlx, Scripted::AuthThenReachable { pools })
    }
}

#[async_trait::async_trait]
impl BackendAdapter for FakeAdapter {
    fn kind(&self) -> BackendKind {
        self.kind
    }
    async fn probe(
        &self,
        _endpoint_url: &str,
        _credential: Option<&Secret>,
    ) -> Result<ProbeResult, AdapterError> {
        let n = self.calls.fetch_add(1, Ordering::SeqCst);
        let unauthorized = || AdapterError::Unauthorized {
            endpoint: "/v1/models".to_string(),
        };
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
            Scripted::Unauthorized => Err(unauthorized()),
            Scripted::AuthThenReachable { pools } => {
                if n == 0 {
                    Err(unauthorized())
                } else {
                    Ok(ProbeResult {
                        reachable: true,
                        backend_version: None,
                        observed_memory_ceiling_bytes: None,
                        pools: pools.clone(),
                    })
                }
            }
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
            size_bytes: None,
        },
        acceleration: Acceleration {
            mtp_active: false,
            draft_model: None,
        },
        residency,
        effective_throughput: None,
        cost_vector: CostVector {
            input_usd_per_mtok: 0.0,
            output_usd_per_mtok: 0.0,
            free_tier_quota_tok: None,
        },
    }
}

fn adapters(a: FakeAdapter) -> Vec<Box<dyn BackendAdapter>> {
    vec![Box::new(a)]
}

/// Lift a `discovered` pool to a `ProbedPool` for direct pre-seeding (the
/// filter-removal test seeds a pool the filter later excludes).
fn probed(backend_id: BackendInstanceId, model: &str) -> ProbedPool {
    let d = discovered(model, Residency::Resident);
    ProbedPool {
        backend_instance: backend_id,
        model_variant_id: d.model_variant_id,
        serving_variant: d.serving_variant,
        model_facts: d.model_facts,
        acceleration: d.acceleration,
        cost_vector: d.cost_vector,
        residency: d.residency,
        effective_throughput: d.effective_throughput,
    }
}

/// Run one reconcile pass with a fresh keyless resolver (nothing enrolled) — the
/// wrapper the credential-unaware scenarios use so they don't each stand up a
/// broker. Credential scenarios call `reconcile_pools` directly with an enrolled
/// [`cred_harness`].
async fn run(
    registry: &Arc<dyn PoolRegistry>,
    adapters: &[Box<dyn BackendAdapter>],
) -> Result<proxenos_backends::ReconcileReport, proxenos_pools::PoolError> {
    let ch = cred_harness().await;
    reconcile_pools(registry, adapters, &ch.resolver).await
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

    let report = run(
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
    run(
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
    let report = run(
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
    run(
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
    let report = run(&registry, &adapters(FakeAdapter::down()))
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
    run(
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
    let report = run(&registry, &adapters(FakeAdapter::error()))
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
    let report = run(&registry, &no_adapters).await.unwrap();
    assert_eq!(report.backends_probed, 1);
    assert_eq!(report.backends_skipped, 1);
    assert_eq!(report.backends_reachable, 0);

    // The skipped backend is never written — still Unreachable, never probed.
    let b = registry.get_backend(&id).await.unwrap().unwrap();
    assert_eq!(b.reachability, Reachability::Unreachable);
    assert_eq!(b.last_probed_at, None);
}

// --- v1.0/phase-5: model_filter -----------------------------------------------

#[tokio::test]
async fn model_filter_excludes_nonmatching_models_before_upsert() {
    let (_tmp, _store, _audit, reg, actor) = open_registry().await;
    reg.register_backend(
        hosted_backend_config(
            "local",
            BackendKind::Mlx,
            "http://127.0.0.1:8000/v1",
            None,
            vec!["keep-".to_string()],
        ),
        actor,
    )
    .await
    .unwrap();
    let registry: Arc<dyn PoolRegistry> = Arc::new(reg);

    // The adapter serves two matching + one non-matching model; only the matches
    // become pools (the adapter stays filter-unaware; the reconcile filters).
    let report = run(
        &registry,
        &adapters(FakeAdapter::reachable(
            None,
            None,
            vec![
                discovered("keep-1", Residency::Resident),
                discovered("keep-2", Residency::Resident),
                discovered("drop-1", Residency::Resident),
            ],
        )),
    )
    .await
    .unwrap();
    assert_eq!(report.pools_upserted, 2);

    let pools = registry.list_pools(true).await.unwrap();
    assert_eq!(pools.len(), 2);
    assert!(
        pools
            .iter()
            .all(|p| p.model_variant_id.starts_with("keep-"))
    );
}

#[tokio::test]
async fn model_filter_removes_an_existing_excluded_pool() {
    // The narrowing-removes-pools semantics: a pool that exists but is now
    // filtered out is indistinguishable from a vanished one, so it is removed.
    let (_tmp, _store, _audit, reg, actor) = open_registry().await;
    let id = reg
        .register_backend(
            hosted_backend_config(
                "local",
                BackendKind::Mlx,
                "http://127.0.0.1:8000/v1",
                None,
                vec!["keep-".to_string()],
            ),
            actor,
        )
        .await
        .unwrap();
    let registry: Arc<dyn PoolRegistry> = Arc::new(reg);
    // Pre-seed a pool the filter excludes (as if created under a looser filter).
    registry
        .upsert_pool_from_probe(probed(id, "drop-9"))
        .await
        .unwrap();
    assert_eq!(registry.list_pools(true).await.unwrap().len(), 1);

    // A pass where the adapter still serves drop-9 (+ keep-1): the filter drops
    // drop-9 from the served set, so it is removed; keep-1 is upserted.
    let report = run(
        &registry,
        &adapters(FakeAdapter::reachable(
            None,
            None,
            vec![
                discovered("keep-1", Residency::Resident),
                discovered("drop-9", Residency::Resident),
            ],
        )),
    )
    .await
    .unwrap();
    assert_eq!(report.pools_upserted, 1);
    assert_eq!(report.pools_removed, 1);

    let pools = registry.list_pools(true).await.unwrap();
    assert_eq!(pools.len(), 1);
    assert_eq!(pools[0].model_variant_id, "keep-1");
}

// --- v1.0/phase-5: credential resolution + 401 orchestration ------------------

#[tokio::test]
async fn rejected_credential_triggers_one_re_resolution_and_retry() {
    let (_tmp, _store, _audit, reg, actor) = open_registry().await;
    let ch = cred_harness().await;
    let cred = ch.enroll("anthropic", b"sk-ant-api03-test-key").await;
    let id = reg
        .register_backend(
            hosted_backend_config(
                "local",
                BackendKind::Mlx,
                "https://example.invalid",
                Some(cred),
                vec![],
            ),
            actor,
        )
        .await
        .unwrap();
    let registry: Arc<dyn PoolRegistry> = Arc::new(reg);

    // First probe → 401; the reconcile invalidates, re-resolves, retries once →
    // the second probe is reachable.
    let report = reconcile_pools(
        &registry,
        &adapters(FakeAdapter::auth_then_reachable(vec![discovered(
            "modelA",
            Residency::Resident,
        )])),
        &ch.resolver,
    )
    .await
    .unwrap();
    assert_eq!(report.backends_reachable, 1);
    assert_eq!(report.pools_upserted, 1);

    let b = registry.get_backend(&id).await.unwrap().unwrap();
    assert_eq!(b.reachability, Reachability::Reachable);
    assert_eq!(registry.list_pools(true).await.unwrap().len(), 1);
}

#[tokio::test]
async fn persistently_rejected_credential_marks_unreachable_and_keeps_pools() {
    let (_tmp, _store, _audit, reg, actor) = open_registry().await;
    let ch = cred_harness().await;
    let cred = ch.enroll("anthropic", b"sk-ant-api03-test-key").await;
    let id = reg
        .register_backend(
            hosted_backend_config(
                "local",
                BackendKind::Mlx,
                "https://example.invalid",
                Some(cred),
                vec![],
            ),
            actor,
        )
        .await
        .unwrap();
    let registry: Arc<dyn PoolRegistry> = Arc::new(reg);

    // Pass 1: reachable, seeds a pool.
    reconcile_pools(
        &registry,
        &adapters(FakeAdapter::reachable(
            None,
            None,
            vec![discovered("modelA", Residency::Resident)],
        )),
        &ch.resolver,
    )
    .await
    .unwrap();
    let stamp_before = registry.list_pools(true).await.unwrap()[0]
        .last_probed_at
        .clone();

    // Pass 2: every probe is 401 — still failing after the one retry → the
    // backend is Unreachable (a fresh stamp), and the pool survives (no-churn).
    let report = reconcile_pools(
        &registry,
        &adapters(FakeAdapter::unauthorized()),
        &ch.resolver,
    )
    .await
    .unwrap();
    assert_eq!(report.backends_unreachable, 1);
    assert_eq!(report.pools_removed, 0);

    let b = registry.get_backend(&id).await.unwrap().unwrap();
    assert_eq!(b.reachability, Reachability::Unreachable);
    assert!(b.last_probed_at.is_some());
    let pools = registry.list_pools(true).await.unwrap();
    assert_eq!(pools.len(), 1);
    assert_eq!(pools[0].last_probed_at, stamp_before);
}

#[tokio::test]
async fn credential_resolution_failure_isolates_one_backend() {
    let (_tmp, _store, _audit, reg, actor) = open_registry().await;
    let ch = cred_harness().await;
    // Backend 1: references a credential that does not exist in the broker →
    // resolution fails (NotFound) before the probe.
    let bogus = CredentialId(Uuid::new_v4());
    let bad_id = reg
        .register_backend(
            hosted_backend_config(
                "node-a",
                BackendKind::Mlx,
                "https://a.invalid",
                Some(bogus),
                vec![],
            ),
            actor,
        )
        .await
        .unwrap();
    // Backend 2: keyless and healthy — must still be processed.
    let good_id = reg
        .register_backend(backend_config("node-b", "http://127.0.0.1:8000/v1"), actor)
        .await
        .unwrap();
    let registry: Arc<dyn PoolRegistry> = Arc::new(reg);

    let report = reconcile_pools(
        &registry,
        &adapters(FakeAdapter::reachable(
            None,
            None,
            vec![discovered("modelA", Residency::Resident)],
        )),
        &ch.resolver,
    )
    .await
    .unwrap();
    assert_eq!(report.backends_probed, 2);
    // Credential failure is probe failure — one backend Unreachable, one healthy.
    assert_eq!(report.backends_unreachable, 1);
    assert_eq!(report.backends_reachable, 1);

    let bad = registry.get_backend(&bad_id).await.unwrap().unwrap();
    assert_eq!(bad.reachability, Reachability::Unreachable);
    // The credential-failure path freshly stamps last_probed_at (refinement C).
    assert!(bad.last_probed_at.is_some());

    let good = registry.get_backend(&good_id).await.unwrap().unwrap();
    assert_eq!(good.reachability, Reachability::Reachable);
    // The healthy backend produced its pool despite the other's failure.
    assert_eq!(registry.list_pools(true).await.unwrap().len(), 1);
}
