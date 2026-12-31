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
// Destructive-empty + pagination completeness (R30, N2)
// =============================================================================

/// Register ONE hosted backend against `uri` and run `passes` reconcile passes
/// over the SAME registry, returning each pass's report paired with the pool
/// count that survived it.
///
/// Two passes is how the destructive-empty rule is actually observable: pass 1
/// seeds pools from a good catalog, pass 2 meets the degenerate answer and must
/// leave them standing.
async fn hosted_reconcile_passes(
    uri: &str,
    kind: BackendKind,
    provider: &str,
    passes: usize,
) -> Vec<(proxenos_backends::ReconcileReport, usize)> {
    let (_tmp, _store, _audit, reg, actor) = open_registry().await;
    let ch = cred_harness().await;
    let cred = ch.enroll(provider, b"probe-key").await;
    reg.register_backend(
        hosted_backend_config("hosted-node", kind, uri, Some(cred), vec![]),
        actor,
    )
    .await
    .unwrap();
    let registry: Arc<dyn PoolRegistry> = Arc::new(reg);

    let mut out = Vec::new();
    for _ in 0..passes {
        let report = reconcile_pools(&registry, &hosted_adapters(), &ch.resolver)
            .await
            .unwrap();
        let pools = registry.list_pools(true).await.unwrap().len();
        out.push((report, pools));
    }
    out
}

/// The destructive-empty rule on the Anthropic adapter. EVERY `ModelsPage`
/// field is `#[serde(default)]` and unknown fields are allowed, so any 200 JSON
/// body that is not the models shape — an error envelope, `{}`, another host's
/// page — parses to `data: [], has_more: false`. Pre-fix that returned
/// `Ok(reachable: true, pools: [])`, and `reconcile_one_backend`'s reachable
/// path then removed EVERY Anthropic pool: its one no-churn branch is
/// `if !result.reachable`, and there is no empty-set guard on the removal walk.
#[tokio::test]
async fn an_anthropic_error_envelope_never_deletes_the_operators_pools() {
    let server = MockServer::start().await;
    // Pass 1 serves a real two-model catalog; every later request gets a 200
    // error envelope — exactly the shape a redirect target, an overload page or
    // a proxy interstitial produces.
    Mock::given(method("GET"))
        .and(path("/v1/models"))
        .respond_with(json_200(
            r#"{"data":[{"id":"claude-opus-4-8","max_input_tokens":1000000},
                        {"id":"claude-haiku-4-5","max_input_tokens":200000}],
                "has_more":false}"#,
        ))
        .up_to_n_times(1)
        .with_priority(1)
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/v1/models"))
        .respond_with(json_200(
            r#"{"type":"error","error":{"type":"overloaded_error","message":"Overloaded"}}"#,
        ))
        .with_priority(2)
        .mount(&server)
        .await;

    let passes =
        hosted_reconcile_passes(&server.uri(), BackendKind::Anthropic, "anthropic", 2).await;
    assert_eq!(passes[0].0.pools_upserted, 2, "pass 1 seeds the catalog");
    assert_eq!(passes[0].1, 2);

    let (report, pools) = &passes[1];
    // The finding's actual claim, asserted FIRST: the pools are still there.
    assert_eq!(
        *pools, 2,
        "the operator's Anthropic pools must survive a degenerate answer"
    );
    assert_eq!(
        report.backends_unreachable, 1,
        "a 200 that carries no catalog is a FAULT — the backend records \
         Unreachable and the down-backend no-churn rule preserves the pools"
    );
    assert_eq!(report.backends_reachable, 0);
}

/// `has_more: true` with no usable `last_id` is an INCOMPLETE read, not a
/// terminal page: pre-fix it fell into the same `_ => break` as a genuine last
/// page and reported the truncated set as authoritative, which deletes every
/// model the unread pages hold.
#[tokio::test]
async fn a_truncated_anthropic_catalog_is_refused_rather_than_reported() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/v1/models"))
        .respond_with(json_200(
            r#"{"data":[{"id":"claude-opus-4-8","max_input_tokens":1000000}],"has_more":true}"#,
        ))
        .mount(&server)
        .await;

    let passes =
        hosted_reconcile_passes(&server.uri(), BackendKind::Anthropic, "anthropic", 1).await;
    assert_eq!(
        passes[0].0.backends_unreachable, 1,
        "an incomplete read must never be applied as a complete catalog"
    );
    assert_eq!(passes[0].0.pools_upserted, 0);
    assert_eq!(passes[0].1, 0);
}

/// A cursor that does not advance. Pre-fix the loop followed it forever inside
/// the daemon's SINGLE reconcile task — the 10 s reqwest timeout is per-request,
/// not per-loop, so nothing else stopped it. The bound has to be BOTH halves:
/// the no-progress check catches a fixed cursor, and `MAX_PAGES` catches a
/// cursor that advances but never terminates.
///
/// The test would HANG (not fail) on pre-fix code, which is the discriminator.
#[tokio::test]
async fn a_non_advancing_anthropic_cursor_terminates_rather_than_spinning() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/v1/models"))
        .respond_with(json_200(
            r#"{"data":[{"id":"claude-opus-4-8"}],"has_more":true,"last_id":"stuck"}"#,
        ))
        .mount(&server)
        .await;

    let passes = tokio::time::timeout(
        std::time::Duration::from_secs(20),
        hosted_reconcile_passes(&server.uri(), BackendKind::Anthropic, "anthropic", 1),
    )
    .await
    .expect("the follow must terminate; pre-fix this loops forever");
    assert_eq!(passes[0].0.backends_unreachable, 1);
    assert_eq!(passes[0].0.pools_upserted, 0);
}

/// N2 (no R-number; found by the Phase-0 sweep): the same destructive-empty
/// defect on the OpenAI-compatible catch-all — the adapter every OpenRouter
/// backend runs through.
#[tokio::test]
async fn an_openrouter_error_envelope_never_deletes_the_operators_pools() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/models"))
        .respond_with(json_200(
            r#"{"data":[{"id":"vendor/a"},{"id":"vendor/b"}]}"#,
        ))
        .up_to_n_times(1)
        .with_priority(1)
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/models"))
        .respond_with(json_200(
            r#"{"error":{"code":429,"message":"rate limited"}}"#,
        ))
        .with_priority(2)
        .mount(&server)
        .await;

    let passes = hosted_reconcile_passes(
        &server.uri(),
        BackendKind::OpenAiCompatible,
        "openrouter",
        2,
    )
    .await;
    assert_eq!(passes[0].0.pools_upserted, 2, "pass 1 seeds the catalog");

    let (report, pools) = &passes[1];
    assert_eq!(*pools, 2, "the operator's OpenRouter pools must survive");
    assert_eq!(
        report.backends_unreachable, 1,
        "a 200 that carries no catalog is a fault, not an empty pool set"
    );
}

/// A cut list from an OpenAI-compatible provider. The adapter follows no pages,
/// so a list that says it has more would make the reconcile remove every pool
/// that the first page does not name.
#[tokio::test]
async fn a_cut_openai_compatible_list_never_deletes_the_operators_pools() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/models"))
        .respond_with(json_200(
            r#"{"data":[{"id":"vendor/a"},{"id":"vendor/b"}],"has_more":false}"#,
        ))
        .up_to_n_times(1)
        .with_priority(1)
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/models"))
        .respond_with(json_200(r#"{"data":[{"id":"vendor/a"}],"has_more":true}"#))
        .with_priority(2)
        .mount(&server)
        .await;

    let passes = hosted_reconcile_passes(
        &server.uri(),
        BackendKind::OpenAiCompatible,
        "openrouter",
        2,
    )
    .await;
    assert_eq!(
        passes[0].0.pools_upserted, 2,
        "`has_more: false` is a whole list"
    );

    let (report, pools) = &passes[1];
    assert_eq!(
        *pools, 2,
        "the pool that the cut list left out must survive"
    );
    assert_eq!(report.backends_unreachable, 1, "a cut list is a fault");
    assert_eq!(report.pools_upserted, 0);
}

/// Most providers send no `has_more`, and one may send `null`: both lists are
/// whole, and a model that they no longer name goes, as before.
#[tokio::test]
async fn a_list_without_has_more_or_with_null_is_whole() {
    for second in [
        r#"{"data":[{"id":"vendor/a"}]}"#,
        r#"{"data":[{"id":"vendor/a"}],"has_more":null}"#,
    ] {
        let server = MockServer::start().await;
        Mock::given(method("GET"))
            .and(path("/models"))
            .respond_with(json_200(
                r#"{"data":[{"id":"vendor/a"},{"id":"vendor/b"}]}"#,
            ))
            .up_to_n_times(1)
            .with_priority(1)
            .mount(&server)
            .await;
        Mock::given(method("GET"))
            .and(path("/models"))
            .respond_with(json_200(second))
            .with_priority(2)
            .mount(&server)
            .await;

        let passes = hosted_reconcile_passes(
            &server.uri(),
            BackendKind::OpenAiCompatible,
            "openrouter",
            2,
        )
        .await;
        assert_eq!(passes[0].1, 2);
        assert_eq!(passes[1].0.backends_reachable, 1, "{second}");
        assert_eq!(passes[1].1, 1, "{second}");
    }
}

/// A `has_more` that is no boolean leaves open whether the list is whole, so it
/// is a fault as well, and every pool stays.
#[tokio::test]
async fn a_has_more_that_is_no_boolean_removes_no_pool() {
    for second in [
        r#"{"data":[{"id":"vendor/a"}],"has_more":0}"#,
        r#"{"data":[{"id":"vendor/a"}],"has_more":"false"}"#,
    ] {
        let server = MockServer::start().await;
        Mock::given(method("GET"))
            .and(path("/models"))
            .respond_with(json_200(
                r#"{"data":[{"id":"vendor/a"},{"id":"vendor/b"}]}"#,
            ))
            .up_to_n_times(1)
            .with_priority(1)
            .mount(&server)
            .await;
        Mock::given(method("GET"))
            .and(path("/models"))
            .respond_with(json_200(second))
            .with_priority(2)
            .mount(&server)
            .await;

        let passes = hosted_reconcile_passes(
            &server.uri(),
            BackendKind::OpenAiCompatible,
            "openrouter",
            2,
        )
        .await;
        assert_eq!(passes[0].1, 2);
        assert_eq!(passes[1].0.backends_unreachable, 1, "{second}");
        assert_eq!(passes[1].1, 2, "{second}");
    }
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
