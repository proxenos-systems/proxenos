// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! The v1.0/phase-2 end-to-end test (milestone 2.5): the *real* [`MlxAdapter`]
//! probing a `wiremock` server that serves the committed oMLX 0.4.2 fixtures,
//! driven through [`reconcile_pools`] against a real `SqlitePoolRegistry`. This
//! is the only test that exercises the full path — HTTP request, response
//! decode, field mapping, and registry write — over the wire; the
//! `reconcile.rs` suite covers the reconcile *logic* with a scripted adapter.
//!
//! There is no live oMLX in CI, so the server is mocked; the fixtures are real
//! captures (see `tests/fixtures/omlx-0.4.2/README.md`).

use crate::common::{backend_config, count_kind, cred_harness, json_200, open_registry};
use proxenos_backends::{BackendAdapter, MlxAdapter, reconcile_pools};
use proxenos_pools::{Modality, PoolRegistry, Reachability, Residency};
use std::sync::Arc;
use wiremock::matchers::{method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

const HEALTH: &str = include_str!("fixtures/omlx-0.4.2/health.json");
const OPENAPI_INFO: &str = include_str!("fixtures/omlx-0.4.2/openapi-info.json");
const WARM: &str = include_str!("fixtures/omlx-0.4.2/models-status.warm.json");
const SECOND_PASS: &str = include_str!("fixtures/omlx-0.4.2/models-status.second-pass.json");

/// The adapter reads `.info.version` from `/openapi.json`; the committed
/// `openapi-info.json` fixture is just that `.info` object, so wrap it.
fn openapi_doc() -> String {
    format!(r#"{{"info":{OPENAPI_INFO}}}"#)
}

/// Mount the two always-on endpoints (`/health`, `/openapi.json`). The caller
/// mounts `/v1/models/status` itself (single- or multi-response).
async fn mount_liveness_and_version(server: &MockServer) {
    Mock::given(method("GET"))
        .and(path("/health"))
        .respond_with(json_200(HEALTH))
        .mount(server)
        .await;
    Mock::given(method("GET"))
        .and(path("/openapi.json"))
        .respond_with(json_200(&openapi_doc()))
        .mount(server)
        .await;
}

/// One adapter slice holding the real `MlxAdapter`.
fn mlx_adapters() -> Vec<Box<dyn BackendAdapter>> {
    vec![Box::new(MlxAdapter::new().expect("client init"))]
}

#[tokio::test]
async fn full_probe_maps_every_observed_field() {
    let server = MockServer::start().await;
    mount_liveness_and_version(&server).await;
    Mock::given(method("GET"))
        .and(path("/v1/models/status"))
        .respond_with(json_200(WARM))
        .mount(&server)
        .await;

    let (_tmp, _store, _audit, reg, actor) = open_registry().await;
    let ch = cred_harness().await;
    let id = reg
        .register_backend(
            backend_config("local", &format!("{}/v1", server.uri())),
            actor,
        )
        .await
        .unwrap();
    let registry: Arc<dyn PoolRegistry> = Arc::new(reg);

    let report = reconcile_pools(&registry, &mlx_adapters(), &ch.resolver)
        .await
        .unwrap();
    assert_eq!(report.backends_probed, 1);
    assert_eq!(report.backends_reachable, 1);
    assert_eq!(report.pools_upserted, 11);
    assert_eq!(report.pools_removed, 0);

    // The backend: reachable, with the observed version + ceiling and a stamp.
    let b = registry.get_backend(&id).await.unwrap().unwrap();
    assert_eq!(b.reachability, Reachability::Reachable);
    assert_eq!(b.backend_version.as_deref(), Some("0.4.2"));
    assert_eq!(b.memory_ceiling_bytes, Some(115_448_725_504));
    assert!(b.last_probed_at.is_some());

    // Exactly the 11 generative models (8 llm + 3 vlm) become pools; the
    // embedding / TTS / markitdown entries are filtered out. Every pool is on
    // this backend, local-free, never benchmarked, and freshly stamped.
    let pools = registry.list_pools(true).await.unwrap();
    assert_eq!(pools.len(), 11);
    assert!(pools.iter().all(|p| p.backend_instance == id));
    assert!(pools.iter().all(
        |p| p.cost_vector.input_usd_per_mtok == 0.0 && p.cost_vector.output_usd_per_mtok == 0.0
    ));
    assert!(pools.iter().all(|p| p.effective_throughput.is_none()));
    assert!(pools.iter().all(|p| p.last_probed_at.is_some()));
    for non_generative in [
        "Qwen3-TTS-12Hz-1.7B-Base-8bit",
        "bge-m3-mlx-fp16",
        "MarkItDown",
    ] {
        assert!(
            pools.iter().all(|p| p.model_variant_id != non_generative),
            "{non_generative} is non-generative and must not become a pool"
        );
    }

    let by_id = |needle: &str| {
        pools
            .iter()
            .find(|p| p.model_variant_id == needle)
            .unwrap_or_else(|| panic!("pool {needle} present"))
            .clone()
    };

    // The pinned model is the single Resident pool, with its facts mapped.
    let resident = by_id("Qwen3.6-35B-A3B-OptiQ-4bit");
    assert_eq!(resident.residency, Residency::Resident);
    assert_eq!(resident.model_facts.family.as_deref(), Some("qwen3_5_moe"));
    assert_eq!(resident.model_facts.quantization.as_deref(), Some("4bit"));
    assert_eq!(resident.model_facts.context_window, Some(262_144));
    assert_eq!(resident.model_facts.modality, vec![Modality::Text]);

    // The loaded-unpinned generative model is the single Evictable pool; mxfp4
    // is recognized ahead of the trailing -Q8.
    let evictable = by_id("gpt-oss-120b-MXFP4-Q8");
    assert_eq!(evictable.residency, Residency::Evictable);
    assert_eq!(evictable.model_facts.quantization.as_deref(), Some("mxfp4"));
    assert_eq!(evictable.model_facts.family.as_deref(), Some("gpt_oss"));

    // A cold vlm: PagedOut, Text + Vision.
    let vlm = by_id("Qwen3.5-9B-MLX-4bit");
    assert_eq!(vlm.residency, Residency::PagedOut);
    assert_eq!(
        vlm.model_facts.modality,
        vec![Modality::Text, Modality::Vision]
    );
}

#[tokio::test]
async fn second_pass_removes_models_that_vanished_from_the_backend() {
    let server = MockServer::start().await;
    mount_liveness_and_version(&server).await;
    // The first probe gets the full warm capture (consumed once); every probe
    // after that gets the reduced second-pass body. `with_priority(1)` is the
    // highest priority, so the warm mock wins until its single use is spent, at
    // which point the lower-priority reduced mock takes over.
    Mock::given(method("GET"))
        .and(path("/v1/models/status"))
        .respond_with(json_200(WARM))
        .up_to_n_times(1)
        .with_priority(1)
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/v1/models/status"))
        .respond_with(json_200(SECOND_PASS))
        .with_priority(2)
        .mount(&server)
        .await;

    let (_tmp, _store, audit, reg, actor) = open_registry().await;
    let ch = cred_harness().await;
    reg.register_backend(
        backend_config("local", &format!("{}/v1", server.uri())),
        actor,
    )
    .await
    .unwrap();
    let registry: Arc<dyn PoolRegistry> = Arc::new(reg);
    let adapters = mlx_adapters();

    // Pass 1: the 11 generative models.
    let r1 = reconcile_pools(&registry, &adapters, &ch.resolver)
        .await
        .unwrap();
    assert_eq!(r1.pools_upserted, 11);
    assert_eq!(r1.pools_removed, 0);
    assert_eq!(registry.list_pools(true).await.unwrap().len(), 11);

    // Pass 2: only 3 generative models remain; the other 8 are removed.
    let r2 = reconcile_pools(&registry, &adapters, &ch.resolver)
        .await
        .unwrap();
    assert_eq!(r2.pools_upserted, 3);
    assert_eq!(r2.pools_removed, 8);

    let pools = registry.list_pools(true).await.unwrap();
    let mut surviving: Vec<&str> = pools.iter().map(|p| p.model_variant_id.as_str()).collect();
    surviving.sort_unstable();
    assert_eq!(
        surviving,
        [
            "Qwen3-Coder-Next-8bit",
            "Qwen3.5-9B-MLX-4bit",
            "Qwen3.6-35B-A3B-OptiQ-4bit",
        ]
    );
    assert_eq!(count_kind(&audit, "pool.removed").await, 8);
}

#[tokio::test]
async fn malformed_status_marks_unreachable_and_preserves_known_state() {
    let server = MockServer::start().await;
    mount_liveness_and_version(&server).await;
    // A good first probe seeds the version + pools; every probe after returns a
    // 200 whose body the adapter cannot parse (a fault, not a clean down).
    Mock::given(method("GET"))
        .and(path("/v1/models/status"))
        .respond_with(json_200(WARM))
        .up_to_n_times(1)
        .with_priority(1)
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/v1/models/status"))
        .respond_with(ResponseTemplate::new(200).set_body_string("not json at all"))
        .with_priority(2)
        .mount(&server)
        .await;

    let (_tmp, _store, _audit, reg, actor) = open_registry().await;
    let ch = cred_harness().await;
    let id = reg
        .register_backend(
            backend_config("local", &format!("{}/v1", server.uri())),
            actor,
        )
        .await
        .unwrap();
    let registry: Arc<dyn PoolRegistry> = Arc::new(reg);
    let adapters = mlx_adapters();

    reconcile_pools(&registry, &adapters, &ch.resolver)
        .await
        .unwrap();

    // The faulting pass marks the backend Unreachable but is NOT a backend
    // error (an adapter parse fault is isolated), removes nothing, and — via
    // record_backend_probe(_, false, None, None) — leaves a fresh stamp and the
    // last-known version intact.
    let report = reconcile_pools(&registry, &adapters, &ch.resolver)
        .await
        .unwrap();
    assert_eq!(report.backends_reachable, 0);
    assert_eq!(report.backends_unreachable, 1);
    assert_eq!(report.backend_errors, 0);
    assert_eq!(report.pools_removed, 0);

    let b = registry.get_backend(&id).await.unwrap().unwrap();
    assert_eq!(b.reachability, Reachability::Unreachable);
    assert!(b.last_probed_at.is_some());
    assert_eq!(b.backend_version.as_deref(), Some("0.4.2"));
    assert_eq!(b.memory_ceiling_bytes, Some(115_448_725_504));
    assert_eq!(registry.list_pools(true).await.unwrap().len(), 11);
}

/// Serve `WARM` to the first probe and `second` to every later one, run two
/// reconcile passes, and return the second pass's report with the reachability
/// and the pool count it left. `/health` passes throughout.
async fn second_pass_after_warm(
    second: &str,
) -> (proxenos_backends::ReconcileReport, Reachability, usize) {
    let server = MockServer::start().await;
    mount_liveness_and_version(&server).await;
    Mock::given(method("GET"))
        .and(path("/v1/models/status"))
        .respond_with(json_200(WARM))
        .up_to_n_times(1)
        .with_priority(1)
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/v1/models/status"))
        .respond_with(json_200(second))
        .with_priority(2)
        .mount(&server)
        .await;

    let (_tmp, _store, _audit, reg, actor) = open_registry().await;
    let ch = cred_harness().await;
    let id = reg
        .register_backend(
            backend_config("local", &format!("{}/v1", server.uri())),
            actor,
        )
        .await
        .unwrap();
    let registry: Arc<dyn PoolRegistry> = Arc::new(reg);
    let adapters = mlx_adapters();

    let first = reconcile_pools(&registry, &adapters, &ch.resolver)
        .await
        .unwrap();
    assert_eq!(first.pools_upserted, 11, "the first pass seeds the pools");
    let report = reconcile_pools(&registry, &adapters, &ch.resolver)
        .await
        .unwrap();
    let reachability = registry
        .get_backend(&id)
        .await
        .unwrap()
        .unwrap()
        .reachability;
    let pools = registry.list_pools(true).await.unwrap().len();
    (report, reachability, pools)
}

/// owed t13/29: `models` is `#[serde(default)]`, so each of these 200 bodies
/// parses to no models. That is a fault, never zero pools.
#[tokio::test]
async fn an_empty_model_list_marks_unreachable_and_keeps_pools() {
    for body in [
        r#"{"models":[]}"#,
        "{}",
        r#"{"error":{"message":"server is starting"}}"#,
    ] {
        let (report, reachability, pools) = second_pass_after_warm(body).await;
        assert_eq!(pools, 11, "{body}: the pools stay");
        assert_eq!(report.pools_removed, 0, "{body}");
        assert_eq!(report.backends_unreachable, 1, "{body}");
        assert_eq!(report.backend_errors, 0, "{body}");
        assert_eq!(reachability, Reachability::Unreachable, "{body}");
    }
}

/// The rule reads the RAW list: one that names only an embedding model is a
/// complete answer, so the generative pools it no longer names go.
#[tokio::test]
async fn a_list_of_only_embedding_models_is_reachable_and_removes_pools() {
    let (report, reachability, pools) =
        second_pass_after_warm(r#"{"models":[{"id":"embed","model_type":"embedding"}]}"#).await;
    assert_eq!(reachability, Reachability::Reachable);
    assert_eq!(report.backends_unreachable, 0);
    assert_eq!(report.pools_removed, 11);
    assert_eq!(pools, 0);
}
