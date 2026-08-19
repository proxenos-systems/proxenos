// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! `LlamaCppAdapter` over the HTTP boundary — the wiremock half exercises the
//! transport paths the in-module unit tests (pure mappers) cannot reach, and a
//! live-gated arm probes a real server.
//!
//! The fixture is a verbatim capture from a real server on an Intel Arc Pro B50;
//! see `fixtures/llamacpp-2026-07-26/README.md` for why it is captured rather
//! than hand-written.

use proxenos_backends::{BackendAdapter, LlamaCppAdapter};
use proxenos_pools::Residency;
use wiremock::matchers::{method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

const MODELS: &str = include_str!("fixtures/llamacpp-2026-07-26/models.json");

fn json_200(body: &str) -> ResponseTemplate {
    ResponseTemplate::new(200).set_body_raw(body.to_string(), "application/json")
}

async fn mount_models(server: &MockServer, body: &str) {
    Mock::given(method("GET"))
        .and(path("/v1/models"))
        .respond_with(json_200(body))
        .mount(server)
        .await;
}

#[tokio::test]
async fn healthy_probe_maps_the_real_capture() {
    let server = MockServer::start().await;
    mount_models(&server, MODELS).await;
    let adapter = LlamaCppAdapter::new().expect("client init");

    let result = adapter
        .probe(&format!("{}/v1", server.uri()), None)
        .await
        .expect("probe succeeds");

    assert!(result.reachable);
    assert_eq!(result.pools.len(), 1);
    let p = &result.pools[0];
    // The stored id is the basename — never the server's filesystem path.
    assert_eq!(p.model_variant_id, "qwen0.5b");
    assert_eq!(p.model_facts.context_window, Some(4096), "served n_ctx");
    assert_eq!(p.model_facts.total_params, Some(630_167_424));
    assert_eq!(p.model_facts.quantization.as_deref(), Some("Q4_K - Medium"));
    assert_eq!(p.residency, Residency::Resident);
    // llama.cpp reports no version or admission ceiling.
    assert_eq!(result.backend_version, None);
    assert_eq!(result.observed_memory_ceiling_bytes, None);
}

#[tokio::test]
async fn a_down_server_is_reachable_false_not_an_error() {
    // Nothing listening: the reconcile must mark it Unreachable and LEAVE its
    // pools alone (down-backend no-churn), never treat it as a fault.
    let adapter = LlamaCppAdapter::new().expect("client init");
    let result = adapter
        // Port 1 is reserved and never listening.
        .probe("http://127.0.0.1:1/v1", None)
        .await
        .expect("a down backend is Ok(reachable:false), not Err");
    assert!(!result.reachable);
    assert!(result.pools.is_empty());
}

#[tokio::test]
async fn reachable_but_empty_list_is_an_error_not_zero_pools() {
    // The destructive-empty rule: a reachable probe reporting no pools would
    // make the reconcile delete EVERY pool on the backend.
    let server = MockServer::start().await;
    mount_models(&server, r#"{"object":"list","data":[],"models":[]}"#).await;
    let adapter = LlamaCppAdapter::new().expect("client init");
    adapter
        .probe(&format!("{}/v1", server.uri()), None)
        .await
        .expect_err("an empty list must be a fault, never zero pools");
}

#[tokio::test]
async fn unparseable_body_is_an_error() {
    let server = MockServer::start().await;
    mount_models(&server, "not json at all").await;
    let adapter = LlamaCppAdapter::new().expect("client init");
    adapter
        .probe(&format!("{}/v1", server.uri()), None)
        .await
        .expect_err("an unparseable body is a fault");
}

#[tokio::test]
async fn unauthorized_maps_to_the_retry_once_error() {
    // `--api-key` guards /v1/models; a 401 must drive the reconcile's
    // invalidate → re-resolve → retry-once path rather than look like a fault.
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/v1/models"))
        .respond_with(ResponseTemplate::new(401))
        .mount(&server)
        .await;
    let adapter = LlamaCppAdapter::new().expect("client init");
    let err = adapter
        .probe(&format!("{}/v1", server.uri()), None)
        .await
        .expect_err("401 is an error");
    assert!(
        matches!(err, proxenos_backends::AdapterError::Unauthorized { .. }),
        "401 must map to Unauthorized, got {err:?}"
    );
}

/// Probe a REAL `llama.cpp` server. Opt-in, because it needs one running.
///
/// ```sh
/// PROXENOS_LIVE_LLAMACPP_TESTS=1 \
///   PROXENOS_LIVE_LLAMACPP_BASE_URL=http://127.0.0.1:8081/v1 \
///   cargo nextest run -p proxenos-backends -E 'test(live_llama_cpp)' --no-capture
/// ```
///
/// Loopback by construction: ADR 0012 refuses a non-loopback `endpoint_url` for
/// a local engine at registration, so a real deployment is reached through the
/// mesh rather than by pointing this at a LAN address.
#[tokio::test]
async fn live_llama_cpp_probe_reports_a_generative_pool() {
    if std::env::var("PROXENOS_LIVE_LLAMACPP_TESTS").is_err() {
        eprintln!("skipping live llama.cpp probe: set PROXENOS_LIVE_LLAMACPP_TESTS=1");
        return;
    }
    let base = std::env::var("PROXENOS_LIVE_LLAMACPP_BASE_URL")
        .unwrap_or_else(|_| "http://127.0.0.1:8081/v1".to_string());
    let adapter = LlamaCppAdapter::new().expect("client init");
    let result = adapter.probe(&base, None).await.expect("live probe");

    assert!(result.reachable, "live server must be reachable at {base}");
    assert!(
        !result.pools.is_empty(),
        "a live llama.cpp server always serves at least the model it was started with"
    );
    for p in &result.pools {
        assert!(
            !p.model_variant_id.contains(['/', '\\', ':']),
            "model_variant_id must be a basename, never a server path \
             (repo-correctness hardening R31 widened this to the Windows \
             separator and the drive-letter colon): {}",
            p.model_variant_id
        );
        assert!(
            !p.model_variant_id.ends_with(".gguf"),
            "the .gguf suffix must be stripped: {}",
            p.model_variant_id
        );
        assert_eq!(p.residency, Residency::Resident);
        assert_eq!(p.cost_vector.input_usd_per_mtok, 0.0, "local is free");
        eprintln!(
            "live pool: {} ctx={:?} params={:?} quant={:?}",
            p.model_variant_id,
            p.model_facts.context_window,
            p.model_facts.total_params,
            p.model_facts.quantization
        );
    }
}
