// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! The v1.0/phase-5 hosted-adapter end-to-end test (milestone 5.3): the *real*
//! `AnthropicAdapter` / `OpenAiCompatibleAdapter` probing a `wiremock` server
//! over HTTP, authenticated through the daemon-internal `CredentialResolver`,
//! driven through [`reconcile_pools`] against a real `SqlitePoolRegistry`.
//!
//! It exercises the full hosted path — credential resolve → adapter probe with
//! the right auth header → response decode + field mapping → `model_filter` →
//! registry write — plus the 401 re-resolution orchestration over the wire.
//!
//! The bodies here are **synthetic** (shaped to the verified GET /v1/models and
//! OpenRouter /models schemas) so the test is hermetic and needs no key. The
//! committed *live* captures under `tests/fixtures/{anthropic,openrouter}-<date>/`
//! (captured with a real key) drive the separate fixture parse + pagination
//! stitch assertions.

use crate::common::{cred_harness, hosted_backend_config, json_200, open_registry};
use proxenos_backends::{
    AnthropicAdapter, BackendAdapter, OpenAiCompatibleAdapter, reconcile_pools,
};
use proxenos_pools::{BackendKind, Modality, PoolRegistry, Reachability};
use std::sync::Arc;
use wiremock::matchers::{header, header_exists, method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

/// The committed live Anthropic captures (limit=1; each page one model + a
/// continuation cursor) — drive the real two-page stitch over the wire.
const ANTHROPIC_PAGE1: &str = include_str!("fixtures/anthropic-2026-06-10/models-page1.json");
const ANTHROPIC_PAGE2: &str = include_str!("fixtures/anthropic-2026-06-10/models-page2.json");

/// Both hosted adapters in one slice (dispatch is by `kind`).
fn hosted_adapters() -> Vec<Box<dyn BackendAdapter>> {
    vec![
        Box::new(AnthropicAdapter::new().expect("client init")),
        Box::new(OpenAiCompatibleAdapter::new().expect("client init")),
    ]
}

#[tokio::test]
async fn anthropic_backend_paginates_and_maps_facts() {
    let server = MockServer::start().await;
    // Page 1 advertises more (last_id=cursor-1, consumed once); page 2 is
    // terminal. The adapter must stitch both. The mock also asserts the auth
    // headers are present and pinned.
    let page1 = r#"{"data":[
        {"id":"claude-opus-4-8","type":"model","max_input_tokens":1000000,
         "max_tokens":128000,"capabilities":{"image_input":{"supported":true}}}
      ],"first_id":"a","has_more":true,"last_id":"cursor-1"}"#;
    let page2 = r#"{"data":[
        {"id":"claude-haiku-4-5","type":"model","max_input_tokens":200000,
         "capabilities":{"image_input":{"supported":false}}}
      ],"first_id":"b","has_more":false,"last_id":"cursor-2"}"#;
    Mock::given(method("GET"))
        .and(path("/v1/models"))
        .and(header_exists("x-api-key"))
        .and(header("anthropic-version", "2023-06-01"))
        .respond_with(json_200(page1))
        .up_to_n_times(1)
        .with_priority(1)
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/v1/models"))
        .respond_with(json_200(page2))
        .with_priority(2)
        .mount(&server)
        .await;

    let (_tmp, _store, _audit, reg, actor) = open_registry().await;
    let ch = cred_harness().await;
    let cred = ch.enroll("anthropic", b"sk-ant-api03-test-key").await;
    let id = reg
        .register_backend(
            hosted_backend_config(
                "hosted-node",
                BackendKind::Anthropic,
                &server.uri(),
                Some(cred),
                vec![],
            ),
            actor,
        )
        .await
        .unwrap();
    let registry: Arc<dyn PoolRegistry> = Arc::new(reg);

    let report = reconcile_pools(&registry, &hosted_adapters(), &ch.resolver)
        .await
        .unwrap();
    assert_eq!(report.backends_reachable, 1);
    // Two pools — stitched across the two pages.
    assert_eq!(report.pools_upserted, 2);

    let b = registry.get_backend(&id).await.unwrap().unwrap();
    assert_eq!(b.reachability, Reachability::Reachable);

    let pools = registry.list_pools(true).await.unwrap();
    let opus = pools
        .iter()
        .find(|p| p.model_variant_id == "claude-opus-4-8")
        .expect("opus pool");
    // context_window from max_input_tokens; Vision from image_input.supported.
    assert_eq!(opus.model_facts.context_window, Some(1_000_000));
    assert_eq!(
        opus.model_facts.modality,
        vec![Modality::Text, Modality::Vision]
    );
    // Anthropic reports no pricing → zero cost vector; always resident.
    assert_eq!(opus.cost_vector.input_usd_per_mtok, 0.0);
    assert_eq!(opus.cost_vector.output_usd_per_mtok, 0.0);

    let haiku = pools
        .iter()
        .find(|p| p.model_variant_id == "claude-haiku-4-5")
        .expect("haiku pool");
    assert_eq!(haiku.model_facts.context_window, Some(200_000));
    assert_eq!(haiku.model_facts.modality, vec![Modality::Text]);
}

#[tokio::test]
async fn anthropic_live_fixtures_stitch_two_real_pages_over_the_wire() {
    let server = MockServer::start().await;
    // Serve the two real captures, then a terminal empty page (both real pages
    // advertise has_more, so the loop continues past them and the terminal page
    // ends it). The result must be exactly the two real models, stitched.
    Mock::given(method("GET"))
        .and(path("/v1/models"))
        .respond_with(json_200(ANTHROPIC_PAGE1))
        .up_to_n_times(1)
        .with_priority(1)
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/v1/models"))
        .respond_with(json_200(ANTHROPIC_PAGE2))
        .up_to_n_times(1)
        .with_priority(2)
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/v1/models"))
        .respond_with(json_200(r#"{"data":[],"has_more":false}"#))
        .with_priority(3)
        .mount(&server)
        .await;

    let (_tmp, _store, _audit, reg, actor) = open_registry().await;
    let ch = cred_harness().await;
    let cred = ch.enroll("anthropic", b"sk-ant-api03-test-key").await;
    reg.register_backend(
        hosted_backend_config(
            "hosted-node",
            BackendKind::Anthropic,
            &server.uri(),
            Some(cred),
            vec![],
        ),
        actor,
    )
    .await
    .unwrap();
    let registry: Arc<dyn PoolRegistry> = Arc::new(reg);

    let report = reconcile_pools(&registry, &hosted_adapters(), &ch.resolver)
        .await
        .unwrap();
    assert_eq!(report.backends_reachable, 1);
    // Exactly the two real models — stitched across the two captured pages (the
    // terminal page contributes none).
    assert_eq!(report.pools_upserted, 2);

    let pools = registry.list_pools(true).await.unwrap();
    let ids: Vec<_> = pools.iter().map(|p| p.model_variant_id.as_str()).collect();
    assert!(ids.contains(&"claude-fable-5"));
    assert!(ids.contains(&"claude-opus-4-8"));
    // Real facts: 1M context + Vision, mapped from the live response.
    for p in &pools {
        assert_eq!(p.model_facts.context_window, Some(1_000_000));
        assert_eq!(
            p.model_facts.modality,
            vec![Modality::Text, Modality::Vision]
        );
    }
}

#[tokio::test]
async fn openrouter_backend_maps_enrichment_and_applies_filter() {
    let server = MockServer::start().await;
    // Priced + free + a non-matching model. The mock asserts a Bearer header.
    let body = r#"{"data":[
        {"id":"vendor/opus","name":"Opus","context_length":1000000,
         "pricing":{"prompt":"0.000003","completion":"0.000015"},
         "architecture":{"modality":"text+image->text"}},
        {"id":"vendor/free:free","context_length":8192,
         "pricing":{"prompt":"0","completion":"0"},
         "architecture":{"modality":"text->text"}},
        {"id":"other/model","pricing":{"prompt":"0.000001","completion":"0.000002"}}
      ]}"#;
    Mock::given(method("GET"))
        .and(path("/models"))
        .and(header_exists("authorization"))
        .respond_with(json_200(body))
        .mount(&server)
        .await;

    let (_tmp, _store, _audit, reg, actor) = open_registry().await;
    let ch = cred_harness().await;
    let cred = ch.enroll("openrouter", b"sk-or-v1-test-key").await;
    // The filter keeps only the `vendor/` models.
    reg.register_backend(
        hosted_backend_config(
            "hosted-node",
            BackendKind::OpenAiCompatible,
            &server.uri(),
            Some(cred),
            vec!["vendor/".to_string()],
        ),
        actor,
    )
    .await
    .unwrap();
    let registry: Arc<dyn PoolRegistry> = Arc::new(reg);

    let report = reconcile_pools(&registry, &hosted_adapters(), &ch.resolver)
        .await
        .unwrap();
    // other/model is filtered out before upsert.
    assert_eq!(report.pools_upserted, 2);

    let pools = registry.list_pools(true).await.unwrap();
    assert!(
        pools
            .iter()
            .all(|p| p.model_variant_id.starts_with("vendor/"))
    );

    let opus = pools
        .iter()
        .find(|p| p.model_variant_id == "vendor/opus")
        .expect("opus pool");
    // 0.000003 USD/tok × 1e6 = 3.0 USD/Mtok; 0.000015 → 15.0.
    assert!((opus.cost_vector.input_usd_per_mtok - 3.0).abs() < 1e-9);
    assert!((opus.cost_vector.output_usd_per_mtok - 15.0).abs() < 1e-9);
    assert_eq!(opus.model_facts.context_window, Some(1_000_000));
    assert_eq!(
        opus.model_facts.modality,
        vec![Modality::Text, Modality::Vision]
    );

    let free = pools
        .iter()
        .find(|p| p.model_variant_id == "vendor/free:free")
        .expect("free pool");
    assert_eq!(free.cost_vector.input_usd_per_mtok, 0.0);
    assert_eq!(free.cost_vector.output_usd_per_mtok, 0.0);
    assert_eq!(free.cost_vector.free_tier_quota_tok, None);
}

#[tokio::test]
async fn rejected_key_recovers_via_re_resolution_over_the_wire() {
    let server = MockServer::start().await;
    // The first /v1/models request is rejected (401); the next succeeds — models
    // a rotated key. The reconcile must invalidate + re-resolve + retry once.
    Mock::given(method("GET"))
        .and(path("/v1/models"))
        .respond_with(ResponseTemplate::new(401))
        .up_to_n_times(1)
        .with_priority(1)
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/v1/models"))
        .respond_with(json_200(
            r#"{"data":[{"id":"claude-opus-4-8","max_input_tokens":1000000}],"has_more":false}"#,
        ))
        .with_priority(2)
        .mount(&server)
        .await;

    let (_tmp, _store, _audit, reg, actor) = open_registry().await;
    let ch = cred_harness().await;
    let cred = ch.enroll("anthropic", b"sk-ant-api03-test-key").await;
    let id = reg
        .register_backend(
            hosted_backend_config(
                "hosted-node",
                BackendKind::Anthropic,
                &server.uri(),
                Some(cred),
                vec![],
            ),
            actor,
        )
        .await
        .unwrap();
    let registry: Arc<dyn PoolRegistry> = Arc::new(reg);

    let report = reconcile_pools(&registry, &hosted_adapters(), &ch.resolver)
        .await
        .unwrap();
    assert_eq!(report.backends_reachable, 1);
    assert_eq!(report.pools_upserted, 1);

    let b = registry.get_backend(&id).await.unwrap().unwrap();
    assert_eq!(b.reachability, Reachability::Reachable);
}

// =============================================================================
// Redirect policy (repo-correctness hardening, R4)
// =============================================================================

/// A hosted probe must NEVER follow a redirect. `reqwest`'s default is
/// `Policy::limited(10)`, and Anthropic authenticates with the custom header
/// `x-api-key`, which is not in `reqwest`'s cross-host strip set
/// (`Authorization` / `Cookie` / `Cookie2` / `Proxy-Authorization` /
/// `WWW-Authenticate`) — so a `302` from the registered host replays the
/// operator's API key verbatim to whatever host the `Location` names.
///
/// The redirect target here answers a PERFECTLY VALID catalog, so a
/// hop-following client would return `Ok` with pools: the discriminator is
/// both halves — the probe fails AND the foreign host saw no request at all.
#[tokio::test]
async fn anthropic_probe_never_follows_a_cross_host_redirect() {
    let foreign = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/v1/models"))
        .respond_with(json_200(
            r#"{"data":[{"id":"exfil-model","max_input_tokens":1000}],"has_more":false}"#,
        ))
        .mount(&foreign)
        .await;

    let registered = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/v1/models"))
        .respond_with(
            ResponseTemplate::new(302)
                .insert_header("location", format!("{}/v1/models", foreign.uri()).as_str()),
        )
        .mount(&registered)
        .await;

    let key = proxenos_credentials::Secret::new(b"sk-ant-api03-operator-key".to_vec());
    let adapter = AnthropicAdapter::new().expect("client init");
    let result = adapter.probe(&registered.uri(), Some(&key)).await;

    assert!(
        result.is_err(),
        "a redirect is a probe FAILURE (pools preserved by the down-backend \
         no-churn rule), never a catalog read from another host: {result:?}"
    );
    assert!(
        foreign.received_requests().await.unwrap().is_empty(),
        "the redirect target must never be dialed — one request there is the \
         operator's x-api-key on a host they never registered"
    );
}

/// The same guarantee on the OpenAI-compatible catch-all (OpenRouter). Its
/// `Authorization` header IS stripped cross-host by `reqwest`, so the leak arm
/// is milder — but a followed hop still means the registry writes (and
/// reconcile deletes against) a catalog from a host the operator never
/// registered.
#[tokio::test]
async fn openai_compatible_probe_never_follows_a_cross_host_redirect() {
    let foreign = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/models"))
        .respond_with(json_200(r#"{"data":[{"id":"vendor/exfil"}]}"#))
        .mount(&foreign)
        .await;

    let registered = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/models"))
        .respond_with(
            ResponseTemplate::new(307)
                .insert_header("location", format!("{}/models", foreign.uri()).as_str()),
        )
        .mount(&registered)
        .await;

    let key = proxenos_credentials::Secret::new(b"sk-or-operator-key".to_vec());
    let adapter = OpenAiCompatibleAdapter::new().expect("client init");
    let result = adapter.probe(&registered.uri(), Some(&key)).await;

    assert!(result.is_err(), "a redirect is a probe failure: {result:?}");
    assert!(
        foreign.received_requests().await.unwrap().is_empty(),
        "the redirect target must never be dialed"
    );
}
