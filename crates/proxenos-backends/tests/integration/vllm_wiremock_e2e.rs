// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! The vLLM end-to-end probe tests (the byzantion-arc vLLM patch item): the
//! *real* [`VllmAdapter`] probing a `wiremock` server that serves the committed
//! 2026-07-16 captures, driven through [`reconcile_pools`] against a real
//! `SqlitePoolRegistry` — HTTP request, response decode, field mapping, and
//! registry write over the wire, plus the credential arms (the probe attaches
//! `Bearer`; a 401 drives the reconcile's invalidate → re-resolve → retry-once
//! path — the first local adapter on it).
//!
//! There is no live vLLM in CI, so the server is mocked; the fixtures are real
//! captures (see `tests/integration/fixtures/vllm-2026-07-16/README.md`). vLLM
//! probes the oMLX three-call shape: `/health` (2xx, zero-byte body) +
//! `/version` (best-effort) + `/v1/models` (mandatory once live).

use crate::common::{cred_harness, json_200, open_registry, vllm_backend_config};
use proxenos_backends::{BackendAdapter, VllmAdapter, reconcile_pools};
use proxenos_pools::{PoolRegistry, Reachability, Residency};
use std::sync::Arc;
use wiremock::matchers::{method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

const VERSION: &str = include_str!("fixtures/vllm-2026-07-16/version.json");
const PLAIN: &str = include_str!("fixtures/vllm-2026-07-16/models.plain.json");
const ALIASES: &str = include_str!("fixtures/vllm-2026-07-16/models.aliases.json");
const LORA: &str = include_str!("fixtures/vllm-2026-07-16/models.lora.json");
const UNAUTHORIZED: &str = include_str!("fixtures/vllm-2026-07-16/models.unauthorized.json");

/// One adapter slice holding the real `VllmAdapter`.
fn vllm_adapters() -> Vec<Box<dyn BackendAdapter>> {
    vec![Box::new(VllmAdapter::new().expect("client init"))]
}

/// Mount the healthy three-call surface: `/health` (200, empty body — the
/// live shape), `/version`, and `/v1/models` serving `models_body`.
async fn mount_healthy(server: &MockServer, models_body: &str) {
    Mock::given(method("GET"))
        .and(path("/health"))
        .respond_with(ResponseTemplate::new(200))
        .mount(server)
        .await;
    Mock::given(method("GET"))
        .and(path("/version"))
        .respond_with(json_200(VERSION))
        .mount(server)
        .await;
    Mock::given(method("GET"))
        .and(path("/v1/models"))
        .respond_with(json_200(models_body))
        .mount(server)
        .await;
}

#[tokio::test]
async fn full_probe_maps_the_plain_capture_keyless() {
    let server = MockServer::start().await;
    mount_healthy(&server, PLAIN).await;

    let (_tmp, _store, _audit, reg, actor) = open_registry().await;
    let ch = cred_harness().await;
    let id = reg
        .register_backend(
            vllm_backend_config("local", &format!("{}/v1", server.uri()), None),
            actor,
        )
        .await
        .unwrap();
    let registry: Arc<dyn PoolRegistry> = Arc::new(reg);

    let report = reconcile_pools(&registry, &vllm_adapters(), &ch.resolver)
        .await
        .unwrap();
    assert_eq!(report.backends_probed, 1);
    assert_eq!(report.backends_reachable, 1);
    assert_eq!(report.pools_upserted, 1);
    assert_eq!(report.pools_removed, 0);

    let b = registry.get_backend(&id).await.unwrap().unwrap();
    assert_eq!(b.reachability, Reachability::Reachable);
    // /version is a real probe fact for vLLM (unlike LM Studio).
    assert_eq!(b.backend_version.as_deref(), Some("0.25.1"));
    // vLLM reports no admission ceiling; its own scheduler is the authority.
    assert_eq!(b.memory_ceiling_bytes, None);
    assert!(b.last_probed_at.is_some());

    let pools = registry.list_pools(true).await.unwrap();
    assert_eq!(pools.len(), 1);
    let p = &pools[0];
    assert_eq!(p.backend_instance, id);
    assert_eq!(p.model_variant_id, "Qwen/Qwen3-0.6B");
    assert_eq!(p.residency, Residency::Resident, "Pinned ⇒ always Resident");
    assert_eq!(p.model_facts.context_window, Some(40_960));
    assert_eq!(p.cost_vector.input_usd_per_mtok, 0.0);
    assert!(p.effective_throughput.is_none());

    // Keyless default: NO auth header on any probe call.
    let reqs = server.received_requests().await.unwrap();
    assert!(
        reqs.iter()
            .all(|r| r.headers.get("authorization").is_none()),
        "a keyless vLLM probe must send no Authorization header"
    );
}

#[tokio::test]
async fn alias_capture_dedupes_to_one_pool_through_reconcile() {
    // --served-model-name A B lists two entries sharing root: ONE pool, the
    // first alias (vLLM's own echo convention), all the way to the registry.
    let server = MockServer::start().await;
    mount_healthy(&server, ALIASES).await;

    let (_tmp, _store, _audit, reg, actor) = open_registry().await;
    let ch = cred_harness().await;
    reg.register_backend(
        vllm_backend_config("local", &format!("{}/v1", server.uri()), None),
        actor,
    )
    .await
    .unwrap();
    let registry: Arc<dyn PoolRegistry> = Arc::new(reg);

    let report = reconcile_pools(&registry, &vllm_adapters(), &ch.resolver)
        .await
        .unwrap();
    assert_eq!(
        report.pools_upserted, 1,
        "two aliases of one model → one pool"
    );

    let pools = registry.list_pools(true).await.unwrap();
    assert_eq!(pools.len(), 1);
    assert_eq!(pools[0].model_variant_id, "vllm-probe-a");
}

#[tokio::test]
async fn lora_capture_pools_base_and_adapter() {
    // The live-verified LoRA arm: base + adapter each a dispatchable pool,
    // both Resident; the adapter's null max_model_len ⇒ no context claim.
    let server = MockServer::start().await;
    mount_healthy(&server, LORA).await;

    let (_tmp, _store, _audit, reg, actor) = open_registry().await;
    let ch = cred_harness().await;
    reg.register_backend(
        vllm_backend_config("local", &format!("{}/v1", server.uri()), None),
        actor,
    )
    .await
    .unwrap();
    let registry: Arc<dyn PoolRegistry> = Arc::new(reg);

    let report = reconcile_pools(&registry, &vllm_adapters(), &ch.resolver)
        .await
        .unwrap();
    assert_eq!(report.pools_upserted, 2, "base + LoRA adapter each pool");

    let pools = registry.list_pools(true).await.unwrap();
    assert_eq!(pools.len(), 2);
    let base = pools
        .iter()
        .find(|p| p.model_variant_id == "Qwen/Qwen3-0.6B")
        .expect("base pool");
    assert_eq!(base.model_facts.context_window, Some(40_960));
    let lora = pools
        .iter()
        .find(|p| p.model_variant_id == "qwen3-test-lora")
        .expect("LoRA pool");
    assert_eq!(lora.model_facts.context_window, None);
    assert!(pools.iter().all(|p| p.residency == Residency::Resident));
}

#[tokio::test]
async fn down_backend_is_reachable_false_not_an_error() {
    // Connection refused → a clean reachable:false (down-backend no-churn).
    // Loopback port 1: nothing listens there, deterministically down (the
    // consolidated-binary idiom — never a dropped MockServer's port).
    let (_tmp, _store, _audit, reg, actor) = open_registry().await;
    let ch = cred_harness().await;
    reg.register_backend(
        vllm_backend_config("local", "http://127.0.0.1:1/v1", None),
        actor,
    )
    .await
    .unwrap();
    let registry: Arc<dyn PoolRegistry> = Arc::new(reg);

    let report = reconcile_pools(&registry, &vllm_adapters(), &ch.resolver)
        .await
        .unwrap();
    assert_eq!(report.backends_probed, 1);
    assert_eq!(report.backends_reachable, 0);
    assert_eq!(report.pools_upserted, 0);
}

#[tokio::test]
async fn dead_engine_503_health_is_reachable_false_and_skips_discovery() {
    // A dead vLLM engine ANSWERS /health with 503 (the live-grounded fact) —
    // still a clean reachable:false, and the probe never proceeds to
    // /v1/models (liveness gates discovery).
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/health"))
        .respond_with(ResponseTemplate::new(503))
        .mount(&server)
        .await;

    let adapter = VllmAdapter::new().unwrap();
    let result = adapter
        .probe(&format!("{}/v1", server.uri()), None)
        .await
        .unwrap();
    assert!(!result.reachable, "an answered 503 is a dead engine");
    assert!(result.pools.is_empty());

    let reqs = server.received_requests().await.unwrap();
    assert!(
        reqs.iter().all(|r| r.url.path() != "/v1/models"),
        "a failed liveness gate must skip discovery"
    );
}

#[tokio::test]
async fn answered_but_unparseable_models_marks_unreachable_and_keeps_pools() {
    // Pass 1: healthy, 1 pool. Pass 2: /v1/models answers garbage — the
    // destructive-empty rule makes this an Err (Unreachable), never a
    // reachable-with-no-pools that would remove every pool.
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/health"))
        .respond_with(ResponseTemplate::new(200))
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/version"))
        .respond_with(json_200(VERSION))
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/v1/models"))
        .respond_with(json_200(PLAIN))
        .up_to_n_times(1)
        .with_priority(1)
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/v1/models"))
        .respond_with(ResponseTemplate::new(200).set_body_string("not json"))
        .with_priority(2)
        .mount(&server)
        .await;

    let (_tmp, _store, _audit, reg, actor) = open_registry().await;
    let ch = cred_harness().await;
    let id = reg
        .register_backend(
            vllm_backend_config("local", &format!("{}/v1", server.uri()), None),
            actor,
        )
        .await
        .unwrap();
    let registry: Arc<dyn PoolRegistry> = Arc::new(reg);
    let adapters = vllm_adapters();

    let r1 = reconcile_pools(&registry, &adapters, &ch.resolver)
        .await
        .unwrap();
    assert_eq!(r1.pools_upserted, 1);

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
    assert_eq!(registry.list_pools(true).await.unwrap().len(), 1);
}

#[tokio::test]
async fn empty_but_parseable_models_marks_unreachable_and_keeps_pools() {
    // The vLLM-specific arm beyond LM Studio: a parseable-but-EMPTY data[] is
    // structurally impossible under Pinned (one model per process, always
    // present) — an anomaly (Err/Unreachable, pools preserved), never
    // "remove every pool."
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/health"))
        .respond_with(ResponseTemplate::new(200))
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/version"))
        .respond_with(json_200(VERSION))
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/v1/models"))
        .respond_with(json_200(PLAIN))
        .up_to_n_times(1)
        .with_priority(1)
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/v1/models"))
        .respond_with(json_200(r#"{"object":"list","data":[]}"#))
        .with_priority(2)
        .mount(&server)
        .await;

    let (_tmp, _store, _audit, reg, actor) = open_registry().await;
    let ch = cred_harness().await;
    let id = reg
        .register_backend(
            vllm_backend_config("local", &format!("{}/v1", server.uri()), None),
            actor,
        )
        .await
        .unwrap();
    let registry: Arc<dyn PoolRegistry> = Arc::new(reg);
    let adapters = vllm_adapters();

    let r1 = reconcile_pools(&registry, &adapters, &ch.resolver)
        .await
        .unwrap();
    assert_eq!(r1.pools_upserted, 1);

    let r2 = reconcile_pools(&registry, &adapters, &ch.resolver)
        .await
        .unwrap();
    assert_eq!(
        r2.backends_reachable, 0,
        "an empty list under Pinned is an anomaly ⇒ unreachable"
    );
    assert_eq!(r2.pools_removed, 0, "pools survive the anomaly");

    let b = registry.get_backend(&id).await.unwrap().unwrap();
    assert_eq!(b.reachability, Reachability::Unreachable);
    assert_eq!(registry.list_pools(true).await.unwrap().len(), 1);
}

#[tokio::test]
async fn probe_attaches_bearer_only_on_the_models_call() {
    // Decision 5: the probe attaches the configured credential as
    // `Authorization: Bearer` on /v1/models (vLLM's --api-key guards it),
    // while /health and /version — open keyless on a keyed server — are
    // probed bare.
    let server = MockServer::start().await;
    mount_healthy(&server, PLAIN).await;

    let (_tmp, _store, _audit, reg, actor) = open_registry().await;
    let ch = cred_harness().await;
    let cred = ch.enroll("vllm", b"vllm-fixture-test-key").await;
    reg.register_backend(
        vllm_backend_config("local", &format!("{}/v1", server.uri()), Some(cred)),
        actor,
    )
    .await
    .unwrap();
    let registry: Arc<dyn PoolRegistry> = Arc::new(reg);

    let report = reconcile_pools(&registry, &vllm_adapters(), &ch.resolver)
        .await
        .unwrap();
    assert_eq!(report.backends_reachable, 1);
    assert_eq!(report.pools_upserted, 1);

    let reqs = server.received_requests().await.unwrap();
    let models = reqs
        .iter()
        .find(|r| r.url.path() == "/v1/models")
        .expect("a /v1/models probe");
    assert_eq!(
        models
            .headers
            .get("authorization")
            .map(|v| v.to_str().unwrap()),
        Some("Bearer vllm-fixture-test-key"),
        "the probe attaches the credential as Bearer on /v1/models"
    );
    for open_path in ["/health", "/version"] {
        let req = reqs
            .iter()
            .find(|r| r.url.path() == open_path)
            .unwrap_or_else(|| panic!("a {open_path} probe"));
        assert!(
            req.headers.get("authorization").is_none(),
            "{open_path} stays keyless (open under --api-key)"
        );
    }
}

#[tokio::test]
async fn rejected_key_recovers_via_re_resolution_over_the_wire() {
    // The first /v1/models is rejected with vLLM's real 401 body; the retry
    // succeeds — models a rotated key. The reconcile must invalidate +
    // re-resolve + retry ONCE (the hosted-only path until now; vLLM is the
    // first local adapter to exercise it).
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/health"))
        .respond_with(ResponseTemplate::new(200))
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/version"))
        .respond_with(json_200(VERSION))
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/v1/models"))
        .respond_with({
            let body: serde_json::Value = serde_json::from_str(UNAUTHORIZED).unwrap();
            ResponseTemplate::new(401).set_body_json(body)
        })
        .up_to_n_times(1)
        .with_priority(1)
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/v1/models"))
        .respond_with(json_200(PLAIN))
        .with_priority(2)
        .mount(&server)
        .await;

    let (_tmp, _store, _audit, reg, actor) = open_registry().await;
    let ch = cred_harness().await;
    let cred = ch.enroll("vllm", b"vllm-fixture-test-key").await;
    let id = reg
        .register_backend(
            vllm_backend_config("local", &format!("{}/v1", server.uri()), Some(cred)),
            actor,
        )
        .await
        .unwrap();
    let registry: Arc<dyn PoolRegistry> = Arc::new(reg);

    let report = reconcile_pools(&registry, &vllm_adapters(), &ch.resolver)
        .await
        .unwrap();
    assert_eq!(
        report.backends_reachable, 1,
        "the retry-once heals the pass"
    );
    assert_eq!(report.pools_upserted, 1);

    let b = registry.get_backend(&id).await.unwrap().unwrap();
    assert_eq!(b.reachability, Reachability::Reachable);

    // Exactly two /v1/models calls: the 401'd first and the single retry.
    let models_calls = server
        .received_requests()
        .await
        .unwrap()
        .iter()
        .filter(|r| r.url.path() == "/v1/models")
        .count();
    assert_eq!(models_calls, 2, "one 401 + one retry, never a loop");
}
