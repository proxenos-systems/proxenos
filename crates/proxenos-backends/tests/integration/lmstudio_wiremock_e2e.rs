// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! The v1.0/phase-9 end-to-end probe test: the *real* [`LmStudioAdapter`] probing
//! a `wiremock` server that serves the committed 2026-06-20 `/api/v1/models`
//! capture, driven through [`reconcile_pools`] against a real `SqlitePoolRegistry`.
//! This exercises the full path — HTTP request, response decode, field mapping,
//! and registry write — over the wire, for the LM Studio backend specifically.
//!
//! There is no live LM Studio in CI, so the server is mocked; the fixture is a
//! real capture (see `tests/fixtures/lmstudio-2026-06-20/README.md`). Unlike
//! oMLX, LM Studio has no `/health` or `/openapi.json` — the single
//! `/api/v1/models` GET is both liveness and discovery.

use crate::common::{cred_harness, json_200, lmstudio_backend_config, open_registry};
use proxenos_backends::{BackendAdapter, LmStudioAdapter, reconcile_pools};
use proxenos_pools::{Modality, PoolRegistry, Reachability, Residency};
use std::sync::Arc;
use wiremock::matchers::{method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

const WARM: &str = include_str!("fixtures/lmstudio-2026-06-20/models.warm.json");

/// One adapter slice holding the real `LmStudioAdapter`.
fn lmstudio_adapters() -> Vec<Box<dyn BackendAdapter>> {
    vec![Box::new(LmStudioAdapter::new().expect("client init"))]
}

#[tokio::test]
async fn full_probe_maps_the_native_api_fields() {
    let server = MockServer::start().await;
    // The native REST API is the ONLY endpoint — no /health, no /openapi.json.
    Mock::given(method("GET"))
        .and(path("/api/v1/models"))
        .respond_with(json_200(WARM))
        .mount(&server)
        .await;

    let (_tmp, _store, _audit, reg, actor) = open_registry().await;
    let ch = cred_harness().await;
    let id = reg
        .register_backend(
            lmstudio_backend_config("local", &format!("{}/v1", server.uri())),
            actor,
        )
        .await
        .unwrap();
    let registry: Arc<dyn PoolRegistry> = Arc::new(reg);

    let report = reconcile_pools(&registry, &lmstudio_adapters(), &ch.resolver)
        .await
        .unwrap();
    assert_eq!(report.backends_probed, 1);
    assert_eq!(report.backends_reachable, 1);
    // 3 generative llm pools; the embedding entry is filtered out.
    assert_eq!(report.pools_upserted, 3);
    assert_eq!(report.pools_removed, 0);

    let b = registry.get_backend(&id).await.unwrap().unwrap();
    assert_eq!(b.reachability, Reachability::Reachable);
    // LM Studio reports no server version / admission ceiling.
    assert_eq!(b.backend_version, None);
    assert_eq!(b.memory_ceiling_bytes, None);
    assert!(b.last_probed_at.is_some());

    let pools = registry.list_pools(true).await.unwrap();
    assert_eq!(pools.len(), 3, "3 generative pools; embedding skipped");
    assert!(pools.iter().all(|p| p.backend_instance == id));
    assert!(pools.iter().all(
        |p| p.cost_vector.input_usd_per_mtok == 0.0 && p.cost_vector.output_usd_per_mtok == 0.0
    ));
    assert!(pools.iter().all(|p| p.effective_throughput.is_none()));
    assert!(pools.iter().all(|p| p.last_probed_at.is_some()));
    // The embedding model never becomes a pool.
    assert!(
        pools
            .iter()
            .all(|p| p.model_variant_id != "text-embedding-nomic-embed-text-v1.5"),
        "the embedding is non-generative and must not become a pool"
    );

    let by_id = |needle: &str| {
        pools
            .iter()
            .find(|p| p.model_variant_id == needle)
            .unwrap_or_else(|| panic!("pool {needle} present"))
            .clone()
    };

    // The loaded model maps to Evictable (never Resident — no pin signal), with
    // the object quantization name, the native context, and vision from the
    // capability flag. The model_variant_id is the bare `key`.
    let loaded = by_id("qwen/qwen3.6-35b-a3b");
    assert_eq!(loaded.residency, Residency::Evictable);
    assert_eq!(loaded.model_facts.quantization.as_deref(), Some("4bit"));
    assert_eq!(loaded.model_facts.context_window, Some(262_144));
    assert_eq!(loaded.model_facts.size_bytes, Some(20_429_364_306));
    assert_eq!(
        loaded.model_facts.modality,
        vec![Modality::Text, Modality::Vision]
    );

    // The not-loaded models are PagedOut.
    assert_eq!(
        pools
            .iter()
            .filter(|p| p.residency == Residency::PagedOut)
            .count(),
        2
    );
    // Resident is never reported for LM Studio.
    assert!(pools.iter().all(|p| p.residency != Residency::Resident));
}

#[tokio::test]
async fn ensure_loaded_noops_when_already_loaded() {
    // The model is reported loaded (qwen has a loaded instance in WARM). A blind
    // `POST /load` would spawn a duplicate instance, so check-then-load MUST skip
    // the load entirely — it only reads `/api/v1/models`.
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/api/v1/models"))
        .respond_with(json_200(WARM))
        .mount(&server)
        .await;
    let adapter = LmStudioAdapter::new().unwrap();
    let url = format!("{}/v1", server.uri());
    adapter
        .ensure_loaded(&url, None, "qwen/qwen3.6-35b-a3b")
        .await
        .unwrap();
    let reqs = server.received_requests().await.unwrap();
    assert!(
        reqs.iter().all(|r| r.url.path() != "/api/v1/models/load"),
        "an already-loaded model must NOT be re-loaded (LM Studio /load is not idempotent)"
    );
    assert!(
        reqs.iter().any(|r| r.url.path() == "/api/v1/models"),
        "ensure_loaded checks the model list before deciding to load"
    );
}

#[tokio::test]
async fn ensure_loaded_memoizes_a_confirmed_load() {
    // The memo (v1.0/0.10.7): once ensure_loaded confirms a model loaded, repeat
    // calls within LOAD_MEMO_TTL must NOT re-GET the model list. Dispatch widened
    // the load gate to Evictable (a loaded LM Studio model reports Evictable), so
    // without the memo every dispatch would probe; with it, only the first does.
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/api/v1/models"))
        .respond_with(json_200(WARM))
        .mount(&server)
        .await;
    let adapter = LmStudioAdapter::new().unwrap();
    let url = format!("{}/v1", server.uri());
    for _ in 0..3 {
        adapter
            .ensure_loaded(&url, None, "qwen/qwen3.6-35b-a3b")
            .await
            .unwrap();
    }
    let gets = server
        .received_requests()
        .await
        .unwrap()
        .iter()
        .filter(|r| r.url.path() == "/api/v1/models")
        .count();
    assert_eq!(
        gets, 1,
        "after a confirmed load, repeat ensure_loaded within the memo TTL must skip the live GET"
    );
}

/// Repo-correctness hardening R32: the load memo/slot was keyed by MODEL
/// ALONE, while ONE `LmStudioAdapter` is constructed at daemon startup and
/// shared by every LM Studio backend (the reconcile task, `calibrate_pool` and
/// the endpoint's `ensure_loaded` all hold the same `Arc`).
///
/// So a confirmed load on server A suppressed both the live re-check AND the
/// load POST for the same model key on server B for the whole `LOAD_MEMO_TTL`,
/// and the client then got B's model-not-loaded error with no failover — a
/// response had begun.
///
/// The trigger is two LM Studio servers on one node, which ADR 0012 forces to
/// be two ports of the same loopback host. Real, if uncommon.
#[tokio::test]
async fn a_confirmed_load_on_one_server_does_not_suppress_another() {
    // Server A: the model is already loaded (WARM reports live instances).
    let a = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/api/v1/models"))
        .respond_with(json_200(WARM))
        .mount(&a)
        .await;
    // Server B: the SAME model key, but nothing loaded — it must be asked, and
    // then loaded.
    let cold = r#"{"models":[{"type":"llm","publisher":"qwen",
        "key":"qwen/qwen3.6-35b-a3b","display_name":"Qwen3.6 35B A3B",
        "max_context_length":262144,"loaded_instances":[]}]}"#;
    let b = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/api/v1/models"))
        .respond_with(json_200(cold))
        .mount(&b)
        .await;
    Mock::given(method("POST"))
        .and(path("/api/v1/models/load"))
        .respond_with(ResponseTemplate::new(200).set_body_string(r#"{"status":"loaded"}"#))
        .mount(&b)
        .await;

    let adapter = LmStudioAdapter::new().unwrap();
    adapter
        .ensure_loaded(&format!("{}/v1", a.uri()), None, "qwen/qwen3.6-35b-a3b")
        .await
        .unwrap();
    adapter
        .ensure_loaded(&format!("{}/v1", b.uri()), None, "qwen/qwen3.6-35b-a3b")
        .await
        .unwrap();

    let b_reqs = b.received_requests().await.unwrap();
    assert_eq!(
        b_reqs
            .iter()
            .filter(|r| r.url.path() == "/api/v1/models")
            .count(),
        1,
        "server B must still be asked — A's memo says nothing about B"
    );
    assert_eq!(
        b_reqs
            .iter()
            .filter(|r| r.url.path() == "/api/v1/models/load")
            .count(),
        1,
        "server B must still be LOADED — otherwise the client gets B's \
         model-not-loaded error with no failover"
    );
}

#[tokio::test]
async fn ensure_loaded_loads_a_paged_out_model() {
    // The model is reported NOT loaded (gemma-4-e2b has zero instances in WARM) →
    // ensure_loaded issues `POST /api/v1/models/load` with `{"model": "<key>"}`.
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/api/v1/models"))
        .respond_with(json_200(WARM))
        .mount(&server)
        .await;
    Mock::given(method("POST"))
        .and(path("/api/v1/models/load"))
        .respond_with(ResponseTemplate::new(200).set_body_string(r#"{"status":"loaded"}"#))
        .mount(&server)
        .await;
    let adapter = LmStudioAdapter::new().unwrap();
    let url = format!("{}/v1", server.uri());
    adapter
        .ensure_loaded(&url, None, "google/gemma-4-e2b")
        .await
        .unwrap();
    let reqs = server.received_requests().await.unwrap();
    let load = reqs
        .iter()
        .find(|r| r.url.path() == "/api/v1/models/load")
        .expect("a paged-out model must be loaded on demand");
    let body: serde_json::Value = serde_json::from_slice(&load.body).unwrap();
    assert_eq!(
        body.get("model").and_then(|v| v.as_str()),
        Some("google/gemma-4-e2b"),
        "the load names the requested model key"
    );
}

#[tokio::test]
async fn probe_never_issues_a_load() {
    // The probe NEVER faults a model in (the never-fault-in-to-measure rule):
    // even with paged-out models in the response, a probe touches only the
    // discovery GET, never `/load`.
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/api/v1/models"))
        .respond_with(json_200(WARM))
        .mount(&server)
        .await;
    let adapter = LmStudioAdapter::new().unwrap();
    let url = format!("{}/v1", server.uri());
    adapter.probe(&url, None).await.unwrap();
    let reqs = server.received_requests().await.unwrap();
    assert!(
        reqs.iter().all(|r| r.url.path() != "/api/v1/models/load"),
        "the probe must never load a model"
    );
}

#[tokio::test]
async fn down_backend_is_reachable_false_not_an_error() {
    // The GET fails to connect → a clean reachable:false, and (down-backend
    // no-churn) no pools are touched. This is the connection-failure branch,
    // distinct from the answered-but-faulted branch below. The unreachable
    // endpoint is loopback port 1: nothing listens there (connection refused),
    // and — unlike dropping a `MockServer` to free its ephemeral port — the OS
    // never hands port 1 to a concurrently-starting wiremock server in this
    // consolidated binary, so the probe is deterministically down regardless of
    // test concurrency.
    let uri = "http://127.0.0.1:1";

    let (_tmp, _store, _audit, reg, actor) = open_registry().await;
    let ch = cred_harness().await;
    reg.register_backend(
        lmstudio_backend_config("local", &format!("{uri}/v1")),
        actor,
    )
    .await
    .unwrap();
    let registry: Arc<dyn PoolRegistry> = Arc::new(reg);

    let report = reconcile_pools(&registry, &lmstudio_adapters(), &ch.resolver)
        .await
        .unwrap();
    assert_eq!(report.backends_probed, 1);
    assert_eq!(report.backends_reachable, 0);
    assert_eq!(report.pools_upserted, 0);
}

#[tokio::test]
async fn answered_but_unparseable_marks_unreachable_and_keeps_pools() {
    // First pass: a healthy probe writes 3 pools. Second pass: the backend
    // answers /api/v1/models with garbage — the destructive-empty rule makes this
    // an Err (Unreachable), NOT a reachable-with-no-pools that would remove every
    // pool. The pools survive.
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/api/v1/models"))
        .respond_with(json_200(WARM))
        .up_to_n_times(1)
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/api/v1/models"))
        .respond_with(ResponseTemplate::new(200).set_body_string("not json"))
        .mount(&server)
        .await;

    let (_tmp, _store, _audit, reg, actor) = open_registry().await;
    let ch = cred_harness().await;
    let id = reg
        .register_backend(
            lmstudio_backend_config("local", &format!("{}/v1", server.uri())),
            actor,
        )
        .await
        .unwrap();
    let registry: Arc<dyn PoolRegistry> = Arc::new(reg);
    let adapters = lmstudio_adapters();

    let r1 = reconcile_pools(&registry, &adapters, &ch.resolver)
        .await
        .unwrap();
    assert_eq!(r1.pools_upserted, 3);

    let r2 = reconcile_pools(&registry, &adapters, &ch.resolver)
        .await
        .unwrap();
    assert_eq!(r2.backends_reachable, 0, "garbled body ⇒ unreachable");
    assert_eq!(
        r2.pools_removed, 0,
        "the destructive-empty rule keeps pools"
    );

    let b = registry.get_backend(&id).await.unwrap().unwrap();
    assert_eq!(b.reachability, Reachability::Unreachable);
    assert_eq!(
        registry.list_pools(true).await.unwrap().len(),
        3,
        "pools survive a transient garbled probe"
    );
}

/// Serve `WARM` to the first probe and `second` to every later one, run two
/// reconcile passes, and return the second pass's report with the reachability
/// and the pool count it left.
async fn second_pass_after_warm(
    second: &str,
) -> (proxenos_backends::ReconcileReport, Reachability, usize) {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/api/v1/models"))
        .respond_with(json_200(WARM))
        .up_to_n_times(1)
        .with_priority(1)
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/api/v1/models"))
        .respond_with(json_200(second))
        .with_priority(2)
        .mount(&server)
        .await;

    let (_tmp, _store, _audit, reg, actor) = open_registry().await;
    let ch = cred_harness().await;
    let id = reg
        .register_backend(
            lmstudio_backend_config("local", &format!("{}/v1", server.uri())),
            actor,
        )
        .await
        .unwrap();
    let registry: Arc<dyn PoolRegistry> = Arc::new(reg);
    let adapters = lmstudio_adapters();

    let first = reconcile_pools(&registry, &adapters, &ch.resolver)
        .await
        .unwrap();
    assert_eq!(first.pools_upserted, 3, "the first pass seeds the pools");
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
        assert_eq!(pools, 3, "{body}: the pools stay");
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
        second_pass_after_warm(r#"{"models":[{"type":"embedding","key":"text-embedding"}]}"#).await;
    assert_eq!(reachability, Reachability::Reachable);
    assert_eq!(report.backends_unreachable, 0);
    assert_eq!(report.pools_removed, 3);
    assert_eq!(pools, 0);
}
