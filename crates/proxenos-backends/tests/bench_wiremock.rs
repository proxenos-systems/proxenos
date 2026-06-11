// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Dustin Douglas

//! The v1.0/6.4 on-demand bench trigger end-to-end: the *real* [`MlxAdapter`]
//! driving oMLX's `/admin/api/bench/*` surface against a `wiremock` server that
//! serves the committed bench fixtures (`tests/fixtures/omlx-bench-2026-06-11/`,
//! real captures — see that dir's `README.md`).
//!
//! Unlike the periodic probe, `trigger_bench` is throughput's only writer. These
//! tests cover the trigger → poll → map path (`start` returns a `bench_id`,
//! `results` is polled to a terminal status), the error-status path, the hosted
//! typed-`Unsupported` default, and the full record-through: probe to create a
//! pool, calibrate, `record_pool_throughput`, and read the sample back via
//! `get_pool`.
//!
//! There is no live oMLX in CI; the server is mocked. The one genuinely-live
//! test (`live_bench_against_real_omlx`) is `#[ignore]`d and gated on
//! `PROXENOS_LIVE_OMLX_BENCH`, like the live-AVF / live-internet tests.

mod common;

use common::{backend_config, cred_harness, open_registry};
use proxenos_backends::{
    AdapterError, AnthropicAdapter, BackendAdapter, MlxAdapter, OpenAiCompatibleAdapter,
    reconcile_pools,
};
use proxenos_pools::PoolRegistry;
use std::sync::Arc;
use wiremock::matchers::{method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

const HEALTH: &str = include_str!("fixtures/omlx-0.4.2/health.json");
const OPENAPI_INFO: &str = include_str!("fixtures/omlx-0.4.2/openapi-info.json");
const WARM: &str = include_str!("fixtures/omlx-0.4.2/models-status.warm.json");
const BENCH_START: &str = include_str!("fixtures/omlx-bench-2026-06-11/start.json");
const BENCH_COMPLETED: &str = include_str!("fixtures/omlx-bench-2026-06-11/results.completed.json");
const BENCH_ERROR: &str = include_str!("fixtures/omlx-bench-2026-06-11/results.error.json");

/// The `bench_id` the committed `start.json` returns — so the adapter polls this
/// exact `/results` path.
const BENCH_ID: &str = "bench-52536889406b";

fn json_200(body: &str) -> ResponseTemplate {
    let value: serde_json::Value = serde_json::from_str(body).expect("fixture must be valid JSON");
    ResponseTemplate::new(200).set_body_json(value)
}

fn openapi_doc() -> String {
    format!(r#"{{"info":{OPENAPI_INFO}}}"#)
}

/// Mount `POST /admin/api/bench/start` (→ the `bench_id`) and
/// `GET /admin/api/bench/{BENCH_ID}/results` (→ `results_body`).
async fn mount_bench(server: &MockServer, results_body: &str) {
    Mock::given(method("POST"))
        .and(path("/admin/api/bench/start"))
        .respond_with(json_200(BENCH_START))
        .mount(server)
        .await;
    Mock::given(method("GET"))
        .and(path(format!("/admin/api/bench/{BENCH_ID}/results")))
        .respond_with(json_200(results_body))
        .mount(server)
        .await;
}

#[tokio::test]
async fn trigger_bench_completed_maps_gen_tps() {
    let server = MockServer::start().await;
    mount_bench(&server, BENCH_COMPLETED).await;
    let adapter = MlxAdapter::new().expect("client init");

    let sample = adapter
        .trigger_bench(
            &format!("{}/v1", server.uri()),
            None,
            "Qwen3.5-9B-OptiQ-4bit",
        )
        .await
        .expect("bench succeeds");

    // gen_tps (decode TG) from the committed completed fixture, at concurrency 1.
    assert_eq!(sample.tok_per_s, 76.5);
    assert_eq!(sample.measured_at_concurrency, 1);
}

#[tokio::test]
async fn trigger_bench_error_status_surfaces_backend_message() {
    let server = MockServer::start().await;
    mount_bench(&server, BENCH_ERROR).await;
    let adapter = MlxAdapter::new().expect("client init");

    let err = adapter
        .trigger_bench(
            &format!("{}/v1", server.uri()),
            None,
            "gemma-4-E2B-it-assistant-bf16",
        )
        .await
        .expect_err("error status is an Err");

    // The backend's own error message is surfaced verbatim (no secret).
    match err {
        AdapterError::MalformedResponse { detail, .. } => {
            assert!(
                detail.contains("Model type gemma4_assistant not supported"),
                "detail should carry the backend error: {detail}"
            );
        }
        other => panic!("expected MalformedResponse, got {other:?}"),
    }
}

#[tokio::test]
async fn calibrate_records_throughput_visible_via_get_pool() {
    // The full record-through: a normal probe creates the pools, the adapter
    // benches one, and record_pool_throughput makes the sample visible via
    // get_pool (and stamps last_probed_at). This is the kernel handler's path
    // exercised at the registry grain.
    let server = MockServer::start().await;
    // Probe endpoints (to create pools) + the bench endpoints (same server).
    Mock::given(method("GET"))
        .and(path("/health"))
        .respond_with(json_200(HEALTH))
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/openapi.json"))
        .respond_with(json_200(&openapi_doc()))
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/v1/models/status"))
        .respond_with(json_200(WARM))
        .mount(&server)
        .await;
    mount_bench(&server, BENCH_COMPLETED).await;

    let (_tmp, _store, _audit, reg, actor) = open_registry().await;
    let ch = cred_harness().await;
    let backend_id = reg
        .register_backend(
            backend_config("local", &format!("{}/v1", server.uri())),
            actor,
        )
        .await
        .unwrap();
    let registry: Arc<dyn PoolRegistry> = Arc::new(reg);

    let adapters: Vec<Box<dyn BackendAdapter>> = vec![Box::new(MlxAdapter::new().unwrap())];
    reconcile_pools(&registry, &adapters, &ch.resolver)
        .await
        .unwrap();

    // Pick a real pool on this backend and confirm it starts uncalibrated.
    let pool = registry
        .list_pools(true)
        .await
        .unwrap()
        .into_iter()
        .find(|p| p.backend_instance == backend_id)
        .expect("a pool exists");
    assert!(pool.effective_throughput.is_none());

    // Trigger the bench (the adapter call the kernel makes) and write it through.
    let sample = adapters[0]
        .trigger_bench(
            &format!("{}/v1", server.uri()),
            None,
            &pool.model_variant_id,
        )
        .await
        .expect("bench succeeds");
    registry
        .record_pool_throughput(&pool.id, sample)
        .await
        .unwrap();

    // Now visible via get_pool, with a fresh last_probed_at stamp.
    let after = registry.get_pool(&pool.id).await.unwrap().unwrap();
    let recorded = after.effective_throughput.expect("throughput recorded");
    assert_eq!(recorded.tok_per_s, 76.5);
    assert_eq!(recorded.measured_at_concurrency, 1);
    assert!(after.last_probed_at.is_some());
}

#[tokio::test]
async fn hosted_adapters_do_not_support_bench() {
    // The default trait impl: hosted throughput is never measured. Both hosted
    // adapters return typed Unsupported naming their own kind, without any
    // network call (so a bogus endpoint never matters).
    let anthropic = AnthropicAdapter::new().unwrap();
    let err = anthropic
        .trigger_bench("https://api.anthropic.com", None, "claude-haiku-4-5")
        .await
        .expect_err("hosted bench unsupported");
    assert!(matches!(err, AdapterError::Unsupported { .. }));

    let openai = OpenAiCompatibleAdapter::new().unwrap();
    let err = openai
        .trigger_bench("https://openrouter.ai/api/v1", None, "x/y:free")
        .await
        .expect_err("hosted bench unsupported");
    assert!(matches!(err, AdapterError::Unsupported { .. }));
}

/// A genuinely-live bench against the operator's oMLX. `#[ignore]`d and gated on
/// `PROXENOS_LIVE_OMLX_BENCH` (the one live item this phase has); honors
/// `PROXENOS_LIVE_OMLX_URL` (default `http://127.0.0.1:8000/v1`) and
/// `PROXENOS_LIVE_OMLX_BENCH_MODEL` (a generative model the instance serves).
/// This DOES fault the model in and may evict the operator's resident set.
#[tokio::test]
#[ignore = "requires a live oMLX; sets PROXENOS_LIVE_OMLX_BENCH and faults a model in"]
async fn live_bench_against_real_omlx() {
    if std::env::var("PROXENOS_LIVE_OMLX_BENCH").is_err() {
        eprintln!("PROXENOS_LIVE_OMLX_BENCH unset; skipping the live bench");
        return;
    }
    let url = std::env::var("PROXENOS_LIVE_OMLX_URL")
        .unwrap_or_else(|_| "http://127.0.0.1:8000/v1".to_string());
    let model = std::env::var("PROXENOS_LIVE_OMLX_BENCH_MODEL")
        .expect("set PROXENOS_LIVE_OMLX_BENCH_MODEL to a generative model the instance serves");

    let adapter = MlxAdapter::new().expect("client init");
    let sample = adapter
        .trigger_bench(&url, None, &model)
        .await
        .expect("live bench succeeds");
    eprintln!(
        "live bench {model}: {} tok/s @ concurrency {}",
        sample.tok_per_s, sample.measured_at_concurrency
    );
    assert!(
        sample.tok_per_s > 0.0,
        "a real bench reports positive tok/s"
    );
    assert_eq!(sample.measured_at_concurrency, 1);
}
