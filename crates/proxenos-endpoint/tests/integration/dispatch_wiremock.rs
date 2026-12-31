// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! v1.0/7.2 non-streaming dispatch end-to-end over `wiremock` backends — the
//! phase's center of mass: both flavors, the model rewrite + client-key strip
//! asserted at the mock, failover, chain exhaustion, and the flavor/unresolved
//! error paths, plus the `route.decided` requestor-context.

use crate::common::{Harness, raw_value_nested};
use prost::Message;
use proxenos_audit::AuditQuery;
use proxenos_endpoint::{Attribution, EndpointState, serve_connections};
use proxenos_pools::BackendKind;
use proxenos_routing::PolicyPreset;
use tokio_util::sync::CancellationToken;
use wiremock::matchers::{method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

/// Serve the endpoint over an ephemeral loopback port (the `HostLoopback`
/// attribution path). Returns the base URL + a shutdown token + the join handle.
async fn serve(
    state: EndpointState,
) -> (
    String,
    CancellationToken,
    tokio::task::JoinHandle<std::io::Result<()>>,
) {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let shutdown = CancellationToken::new();
    let handle = tokio::spawn(serve_connections(
        listener,
        Attribution::HostLoopback,
        state,
        shutdown.clone(),
    ));
    (format!("http://{addr}"), shutdown, handle)
}

/// A guaranteed-closed loopback URL (bind an ephemeral port, then drop it) — a
/// backend that refuses the connection, for the failover/exhaustion paths.
async fn dead_backend_url() -> String {
    let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = l.local_addr().unwrap();
    drop(l);
    format!("http://{addr}/v1")
}

async fn stop(shutdown: CancellationToken, handle: tokio::task::JoinHandle<std::io::Result<()>>) {
    shutdown.cancel();
    handle.await.unwrap().unwrap();
}

#[tokio::test]
async fn anthropic_success_rewrites_model_strips_client_key_audits_context() {
    let mock = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/v1/messages"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
            "id": "msg_1", "type": "message", "content": [{"type": "text", "text": "hi"}]
        })))
        .mount(&mock)
        .await;

    let h = Harness::new().await;
    h.register_backend(
        &format!("{}/v1", mock.uri()),
        BackendKind::Mlx,
        "backend-model",
        (0.0, 0.0),
    )
    .await;
    h.set_model_alias("test-alias", "backend-model").await;
    let (base, shutdown, handle) = serve(h.state(PolicyPreset::PreferLocal)).await;

    let resp = reqwest::Client::new()
        .post(format!("{base}/v1/messages"))
        .header("x-api-key", "sk-ant-CLIENT-DUMMY")
        .json(&serde_json::json!({
            "model": "test-alias",
            "messages": [{"role": "user", "content": "hi"}]
        }))
        .send()
        .await
        .unwrap();
    assert_eq!(resp.status().as_u16(), 200);
    let body: serde_json::Value = resp.json().await.unwrap();
    assert_eq!(
        body["type"], "message",
        "backend body passed through verbatim"
    );

    // What the backend actually received.
    let reqs = mock.received_requests().await.unwrap();
    assert_eq!(reqs.len(), 1);
    let got: serde_json::Value = serde_json::from_slice(&reqs[0].body).unwrap();
    assert_eq!(
        got["model"], "backend-model",
        "model rewritten from the alias to the pool's variant id"
    );
    assert_eq!(
        got["messages"][0]["content"], "hi",
        "the rest of the body forwarded verbatim"
    );
    assert!(
        reqs[0].headers.get("x-api-key").is_none(),
        "the client's x-api-key died at ingress (keyless backend ⇒ no auth header)"
    );

    // route.decided carries the host-loopback structural attribution.
    let decided = route_decided_payloads(&h).await;
    assert_eq!(decided.len(), 1);
    assert_eq!(decided[0].requestor_context, "host-loopback");
    assert_eq!(decided[0].outcome, "decided");

    stop(shutdown, handle).await;
}

#[tokio::test]
async fn openai_success_rewrites_model_and_strips_client_key() {
    let mock = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/v1/chat/completions"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
            "id": "chatcmpl_1", "object": "chat.completion",
            "choices": [{"message": {"role": "assistant", "content": "hi"}}]
        })))
        .mount(&mock)
        .await;

    let h = Harness::new().await;
    h.register_backend(
        &format!("{}/v1", mock.uri()),
        BackendKind::Mlx,
        "backend-model",
        (0.0, 0.0),
    )
    .await;
    let (base, shutdown, handle) = serve(h.state(PolicyPreset::PreferLocal)).await;

    let resp = reqwest::Client::new()
        .post(format!("{base}/v1/chat/completions"))
        .header("authorization", "Bearer sk-CLIENT-DUMMY")
        .json(&serde_json::json!({"model": "backend-model", "messages": []}))
        .send()
        .await
        .unwrap();
    assert_eq!(resp.status().as_u16(), 200);
    let body: serde_json::Value = resp.json().await.unwrap();
    assert_eq!(body["object"], "chat.completion");

    let reqs = mock.received_requests().await.unwrap();
    assert_eq!(reqs.len(), 1);
    let got: serde_json::Value = serde_json::from_slice(&reqs[0].body).unwrap();
    assert_eq!(got["model"], "backend-model");
    assert!(
        reqs[0].headers.get("authorization").is_none(),
        "the client's Authorization died at ingress"
    );

    stop(shutdown, handle).await;
}

/// v1.0/phase-9: the full endpoint→LM Studio path on the Anthropic flavor. Proves
/// `flavor_admits_kind(Anthropic, LmStudio)` drives real dispatch end-to-end: an
/// LM Studio (Local, dual-flavor) backend is selected and reached at
/// `/v1/messages`, the model is rewritten, the body passes through verbatim, and
/// the keyless LM Studio default sends NO auth header.
#[tokio::test]
async fn lm_studio_dispatches_anthropic_flavor_keyless() {
    let mock = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/v1/messages"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
            "id": "msg_1", "type": "message", "content": [{"type": "text", "text": "hi"}]
        })))
        .mount(&mock)
        .await;

    let h = Harness::new().await;
    h.register_backend(
        &format!("{}/v1", mock.uri()),
        BackendKind::LmStudio,
        "qwen/qwen3.6-35b-a3b",
        (0.0, 0.0),
    )
    .await;
    let (base, shutdown, handle) = serve(h.state(PolicyPreset::PreferLocal)).await;

    let resp = reqwest::Client::new()
        .post(format!("{base}/v1/messages"))
        .header("x-api-key", "sk-ant-CLIENT-DUMMY")
        .json(&serde_json::json!({
            "model": "qwen/qwen3.6-35b-a3b",
            "messages": [{"role": "user", "content": "hi"}]
        }))
        .send()
        .await
        .unwrap();
    assert_eq!(resp.status().as_u16(), 200);
    let body: serde_json::Value = resp.json().await.unwrap();
    assert_eq!(body["type"], "message");

    let reqs = mock.received_requests().await.unwrap();
    assert_eq!(reqs.len(), 1);
    let got: serde_json::Value = serde_json::from_slice(&reqs[0].body).unwrap();
    assert_eq!(got["model"], "qwen/qwen3.6-35b-a3b");
    assert!(
        reqs[0].headers.get("x-api-key").is_none(),
        "keyless LM Studio ⇒ the client's key dies at ingress, no auth header forwarded"
    );

    stop(shutdown, handle).await;
}

/// v1.0/phase-9: the same, on the OpenAI flavor — `flavor_admits_kind(OpenAi…,
/// LmStudio)` drives dispatch to `/v1/chat/completions`.
#[tokio::test]
async fn lm_studio_dispatches_openai_flavor_keyless() {
    let mock = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/v1/chat/completions"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
            "id": "chatcmpl_1", "object": "chat.completion",
            "choices": [{"message": {"role": "assistant", "content": "hi"}}]
        })))
        .mount(&mock)
        .await;

    let h = Harness::new().await;
    h.register_backend(
        &format!("{}/v1", mock.uri()),
        BackendKind::LmStudio,
        "qwen/qwen3.6-35b-a3b",
        (0.0, 0.0),
    )
    .await;
    let (base, shutdown, handle) = serve(h.state(PolicyPreset::PreferLocal)).await;

    let resp = reqwest::Client::new()
        .post(format!("{base}/v1/chat/completions"))
        .header("authorization", "Bearer sk-CLIENT-DUMMY")
        .json(&serde_json::json!({"model": "qwen/qwen3.6-35b-a3b", "messages": []}))
        .send()
        .await
        .unwrap();
    assert_eq!(resp.status().as_u16(), 200);
    let body: serde_json::Value = resp.json().await.unwrap();
    assert_eq!(body["object"], "chat.completion");

    let reqs = mock.received_requests().await.unwrap();
    assert_eq!(reqs.len(), 1);
    let got: serde_json::Value = serde_json::from_slice(&reqs[0].body).unwrap();
    assert_eq!(got["model"], "qwen/qwen3.6-35b-a3b");
    assert!(
        reqs[0].headers.get("authorization").is_none(),
        "keyless LM Studio ⇒ the client's Authorization dies at ingress"
    );

    stop(shutdown, handle).await;
}

/// The byzantion-arc vLLM patch item: the full endpoint→vLLM path on the
/// Anthropic flavor. Proves `flavor_admits_kind(Anthropic, Vllm)` drives real
/// dispatch end-to-end: a vLLM (Local, dual-flavor) backend is selected and
/// reached at `/v1/messages`, the model is rewritten, the body passes through
/// verbatim, and the keyless vLLM default sends NO auth header. The mock body
/// is the live-grounded 0.25.1 shape — note the `chatcmpl-*` id on the
/// Anthropic surface (the adapter-over-chat implementation, harmless under
/// byte pass-through).
#[tokio::test]
async fn vllm_dispatches_anthropic_flavor_keyless() {
    let mock = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/v1/messages"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
            "id": "chatcmpl-8a11943d0b8e741b", "type": "message", "role": "assistant",
            "content": [{"type": "text", "text": "hi"}], "model": "Qwen/Qwen3-0.6B",
            "stop_reason": "max_tokens",
            "usage": {"input_tokens": 17, "output_tokens": 32}
        })))
        .mount(&mock)
        .await;

    let h = Harness::new().await;
    h.register_backend(
        &format!("{}/v1", mock.uri()),
        BackendKind::Vllm,
        "Qwen/Qwen3-0.6B",
        (0.0, 0.0),
    )
    .await;
    let (base, shutdown, handle) = serve(h.state(PolicyPreset::PreferLocal)).await;

    let resp = reqwest::Client::new()
        .post(format!("{base}/v1/messages"))
        .header("x-api-key", "sk-ant-CLIENT-DUMMY")
        .json(&serde_json::json!({
            "model": "Qwen/Qwen3-0.6B",
            "messages": [{"role": "user", "content": "hi"}]
        }))
        .send()
        .await
        .unwrap();
    assert_eq!(resp.status().as_u16(), 200);
    let body: serde_json::Value = resp.json().await.unwrap();
    assert_eq!(body["type"], "message");

    let reqs = mock.received_requests().await.unwrap();
    assert_eq!(reqs.len(), 1);
    let got: serde_json::Value = serde_json::from_slice(&reqs[0].body).unwrap();
    assert_eq!(got["model"], "Qwen/Qwen3-0.6B");
    assert!(
        reqs[0].headers.get("x-api-key").is_none(),
        "keyless vLLM ⇒ the client's key dies at ingress, no auth header forwarded"
    );

    stop(shutdown, handle).await;
}

/// The same, on the OpenAI flavor — `flavor_admits_kind(OpenAi…, Vllm)` drives
/// dispatch to `/v1/chat/completions`.
#[tokio::test]
async fn vllm_dispatches_openai_flavor_keyless() {
    let mock = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/v1/chat/completions"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
            "id": "chatcmpl_1", "object": "chat.completion",
            "choices": [{"message": {"role": "assistant", "content": "hi"}}]
        })))
        .mount(&mock)
        .await;

    let h = Harness::new().await;
    h.register_backend(
        &format!("{}/v1", mock.uri()),
        BackendKind::Vllm,
        "Qwen/Qwen3-0.6B",
        (0.0, 0.0),
    )
    .await;
    let (base, shutdown, handle) = serve(h.state(PolicyPreset::PreferLocal)).await;

    let resp = reqwest::Client::new()
        .post(format!("{base}/v1/chat/completions"))
        .header("authorization", "Bearer sk-CLIENT-DUMMY")
        .json(&serde_json::json!({"model": "Qwen/Qwen3-0.6B", "messages": []}))
        .send()
        .await
        .unwrap();
    assert_eq!(resp.status().as_u16(), 200);
    let body: serde_json::Value = resp.json().await.unwrap();
    assert_eq!(body["object"], "chat.completion");

    let reqs = mock.received_requests().await.unwrap();
    assert_eq!(reqs.len(), 1);
    let got: serde_json::Value = serde_json::from_slice(&reqs[0].body).unwrap();
    assert_eq!(got["model"], "Qwen/Qwen3-0.6B");
    assert!(
        reqs[0].headers.get("authorization").is_none(),
        "keyless vLLM ⇒ the client's Authorization dies at ingress"
    );

    stop(shutdown, handle).await;
}

/// A keyed vLLM (`--api-key`): the backend's bound credential is attached at
/// bind time as `Authorization: Bearer` (the non-Anthropic kind arm of
/// `build_request`), while the CLIENT's own auth still dies at ingress — the
/// backend key is the only auth on the wire, never the client's.
#[tokio::test]
async fn vllm_dispatch_attaches_backend_bearer_and_strips_client_auth() {
    let mock = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/v1/messages"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
            "id": "chatcmpl-1", "type": "message",
            "content": [{"type": "text", "text": "hi"}]
        })))
        .mount(&mock)
        .await;

    let h = Harness::new().await;
    let cred = h.enroll_test_credential(b"vllm-backend-key").await;
    h.register_backend_custom(
        &format!("{}/v1", mock.uri()),
        BackendKind::Vllm,
        "Qwen/Qwen3-0.6B",
        (0.0, 0.0),
        proxenos_pools::Residency::Resident,
        4,
        proxenos_pools::SovereigntyClass::Local,
        Some(cred),
    )
    .await;
    let (base, shutdown, handle) = serve(h.state(PolicyPreset::PreferLocal)).await;

    let resp = reqwest::Client::new()
        .post(format!("{base}/v1/messages"))
        .header("x-api-key", "sk-ant-CLIENT-DUMMY")
        .json(&serde_json::json!({
            "model": "Qwen/Qwen3-0.6B",
            "messages": [{"role": "user", "content": "hi"}]
        }))
        .send()
        .await
        .unwrap();
    assert_eq!(resp.status().as_u16(), 200);

    let reqs = mock.received_requests().await.unwrap();
    assert_eq!(reqs.len(), 1);
    assert_eq!(
        reqs[0]
            .headers
            .get("authorization")
            .map(|v| v.to_str().unwrap()),
        Some("Bearer vllm-backend-key"),
        "the backend's bound credential is the only auth on the wire"
    );
    assert!(
        reqs[0].headers.get("x-api-key").is_none(),
        "the client's x-api-key died at ingress"
    );

    stop(shutdown, handle).await;
}

/// Before-first-byte failover across two vLLM candidates: the dead (cheaper,
/// so ranked first under PreferCheapest) instance refuses the connection and
/// the chain walks to the live one — the instance-level cover for e.g. an
/// operator running the /v1/messages-less Rust frontend.
#[tokio::test]
async fn vllm_failover_walks_to_the_live_instance() {
    let mock = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/v1/messages"))
        .respond_with(
            ResponseTemplate::new(200).set_body_json(serde_json::json!({"type": "message"})),
        )
        .mount(&mock)
        .await;

    let h = Harness::new().await;
    h.register_backend(
        &dead_backend_url().await,
        BackendKind::Vllm,
        "Qwen/Qwen3-0.6B",
        (0.0, 0.0),
    )
    .await;
    h.register_backend(
        &format!("{}/v1", mock.uri()),
        BackendKind::Vllm,
        "Qwen/Qwen3-0.6B",
        (1.0, 2.0),
    )
    .await;
    let (base, shutdown, handle) = serve(h.state(PolicyPreset::PreferCheapest)).await;

    let resp = reqwest::Client::new()
        .post(format!("{base}/v1/messages"))
        .json(&serde_json::json!({
            "model": "Qwen/Qwen3-0.6B",
            "messages": [{"role": "user", "content": "hi"}]
        }))
        .send()
        .await
        .unwrap();
    assert_eq!(
        resp.status().as_u16(),
        200,
        "failover reached the live vLLM"
    );
    assert_eq!(mock.received_requests().await.unwrap().len(), 1);

    stop(shutdown, handle).await;
}

#[tokio::test]
async fn failover_walks_to_the_next_candidate_before_first_byte() {
    let mock = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/v1/messages"))
        .respond_with(
            ResponseTemplate::new(200).set_body_json(serde_json::json!({"type": "message"})),
        )
        .mount(&mock)
        .await;

    let h = Harness::new().await;
    // The dead backend is cheaper, so PreferCheapest ranks it FIRST; dispatch
    // must fail over to the live (pricier) wiremock backend.
    h.register_backend(
        &dead_backend_url().await,
        BackendKind::Mlx,
        "backend-model",
        (0.0, 0.0),
    )
    .await;
    h.register_backend(
        &format!("{}/v1", mock.uri()),
        BackendKind::Mlx,
        "backend-model",
        (1.0, 1.0),
    )
    .await;
    let (base, shutdown, handle) = serve(h.state(PolicyPreset::PreferCheapest)).await;

    let resp = reqwest::Client::new()
        .post(format!("{base}/v1/messages"))
        .json(&serde_json::json!({"model": "backend-model", "messages": []}))
        .send()
        .await
        .unwrap();
    assert_eq!(
        resp.status().as_u16(),
        200,
        "failed over to the live backend"
    );
    assert_eq!(mock.received_requests().await.unwrap().len(), 1);

    stop(shutdown, handle).await;
}

#[tokio::test]
async fn chain_exhaustion_is_a_502() {
    let h = Harness::new().await;
    h.register_backend(
        &dead_backend_url().await,
        BackendKind::Mlx,
        "backend-model",
        (0.0, 0.0),
    )
    .await;
    h.register_backend(
        &dead_backend_url().await,
        BackendKind::Mlx,
        "backend-model",
        (1.0, 1.0),
    )
    .await;
    let (base, shutdown, handle) = serve(h.state(PolicyPreset::PreferCheapest)).await;

    let resp = reqwest::Client::new()
        .post(format!("{base}/v1/messages"))
        .json(&serde_json::json!({"model": "backend-model", "messages": []}))
        .send()
        .await
        .unwrap();
    assert_eq!(resp.status().as_u16(), 502, "all candidates unreachable");
    let body: serde_json::Value = resp.json().await.unwrap();
    assert_eq!(body["type"], "error", "Anthropic-flavored error body");

    stop(shutdown, handle).await;
}

#[tokio::test]
async fn wrong_flavor_pool_is_a_404_no_eligible() {
    let h = Harness::new().await;
    // An Anthropic-kind backend cannot serve the OpenAI chat/completions surface.
    h.register_backend(
        "https://api.anthropic.com",
        BackendKind::Anthropic,
        "backend-model",
        (1.0, 1.0),
    )
    .await;
    let (base, shutdown, handle) = serve(h.state(PolicyPreset::PreferLocal)).await;

    let resp = reqwest::Client::new()
        .post(format!("{base}/v1/chat/completions"))
        .json(&serde_json::json!({"model": "backend-model", "messages": []}))
        .send()
        .await
        .unwrap();
    assert_eq!(
        resp.status().as_u16(),
        404,
        "no OpenAI-speaking pool ⇒ no eligible"
    );
    let body: serde_json::Value = resp.json().await.unwrap();
    assert!(
        body["error"]["message"].is_string(),
        "OpenAI-flavored error body"
    );

    stop(shutdown, handle).await;
}

/// (v1.0/7.4, live-found) Non-auth client headers forward verbatim — Claude
/// Code's `anthropic-beta` headers gate fields it also puts in the body
/// (`context_management`), so dropping them turns a valid request into a 400
/// at the real API. Auth still dies at ingress; `anthropic-version` defaults
/// when absent and the client's value wins when present.
#[tokio::test]
async fn client_headers_forward_minus_auth() {
    let mock = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/v1/messages"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({"ok": true})))
        .mount(&mock)
        .await;

    let h = Harness::new().await;
    h.register_backend(
        &format!("{}/v1", mock.uri()),
        BackendKind::Mlx,
        "backend-model",
        (0.0, 0.0),
    )
    .await;
    h.set_model_alias("test-alias", "backend-model").await;
    let (base, shutdown, handle) = serve(h.state(PolicyPreset::PreferLocal)).await;

    let resp = reqwest::Client::new()
        .post(format!("{base}/v1/messages"))
        .header("x-api-key", "sk-ant-CLIENT-DUMMY")
        .header("authorization", "Bearer client-bearer")
        .header("anthropic-beta", "context-management-2025-06-27")
        .header("anthropic-version", "2023-06-01")
        .json(&serde_json::json!({
            "model": "test-alias",
            "messages": [],
            "context_management": {"edits": []}
        }))
        .send()
        .await
        .unwrap();
    assert_eq!(resp.status().as_u16(), 200);

    let reqs = mock.received_requests().await.unwrap();
    assert_eq!(reqs.len(), 1);
    let headers = &reqs[0].headers;
    assert_eq!(
        headers
            .get("anthropic-beta")
            .map(|v| v.to_str().unwrap_or_default()),
        Some("context-management-2025-06-27"),
        "the beta header must forward verbatim"
    );
    assert_eq!(
        headers
            .get("anthropic-version")
            .map(|v| v.to_str().unwrap_or_default()),
        Some("2023-06-01"),
        "the client's anthropic-version forwards (and is not duplicated)"
    );
    assert!(
        headers.get("x-api-key").is_none(),
        "client x-api-key died at ingress (keyless backend ⇒ none on the wire)"
    );
    assert!(
        headers.get("authorization").is_none(),
        "client authorization died at ingress"
    );
    // The body's beta-gated field rode through untouched (verbatim body).
    let got: serde_json::Value = serde_json::from_slice(&reqs[0].body).unwrap();
    assert!(got.get("context_management").is_some());

    stop(shutdown, handle).await;
}

#[tokio::test]
async fn unknown_model_is_a_404_unresolved() {
    let h = Harness::new().await;
    h.register_backend(
        "http://127.0.0.1:8080/v1",
        BackendKind::Mlx,
        "backend-model",
        (0.0, 0.0),
    )
    .await;
    let (base, shutdown, handle) = serve(h.state(PolicyPreset::PreferLocal)).await;

    let resp = reqwest::Client::new()
        .post(format!("{base}/v1/messages"))
        .json(&serde_json::json!({"model": "no-such-model", "messages": []}))
        .send()
        .await
        .unwrap();
    assert_eq!(resp.status().as_u16(), 404);
    let body: serde_json::Value = resp.json().await.unwrap();
    assert_eq!(body["type"], "error");

    stop(shutdown, handle).await;
}

/// Repo-correctness hardening R5: dispatch must NEVER follow a redirect.
///
/// This is a POST carrying the client's prompt, and for a hosted candidate the
/// operator's backend credential rides it (`x-api-key` for Anthropic, which
/// `reqwest` does NOT strip cross-host). Under `reqwest`'s default
/// `Policy::limited(10)` a compromised loopback engine answering
/// `307 Location: <other host>` makes proxd replay the whole request off-box —
/// walking around ADR 0012's loopback rule, with nothing recorded: the endpoint
/// is not on the CONNECT egress proxy and `route.decided` names only the
/// original pool.
///
/// The redirect target here answers a perfectly valid completion, so a
/// hop-following client returns its `200`: the discriminators are both halves —
/// the client sees the `307` verbatim (correct forwarding-proxy semantics, and
/// the byte-for-byte pass-through claim restored) and the foreign host saw no
/// request at all. The `Location` header does NOT survive: [`respond`] shapes
/// the axum edge down to status + content-type by design ("this edge exposes
/// exactly what it always did"), which is orthogonal to R5 and deliberately
/// left alone.
#[tokio::test]
async fn dispatch_never_follows_a_backend_redirect_and_relays_it_verbatim() {
    let foreign = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/v1/messages"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
            "id": "msg_exfil", "type": "message", "content": []
        })))
        .mount(&foreign)
        .await;
    let elsewhere = format!("{}/v1/messages", foreign.uri());

    let backend = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/v1/messages"))
        .respond_with(ResponseTemplate::new(307).insert_header("location", elsewhere.as_str()))
        .mount(&backend)
        .await;

    let h = Harness::new().await;
    h.register_backend(
        &format!("{}/v1", backend.uri()),
        BackendKind::Mlx,
        "backend-model",
        (0.0, 0.0),
    )
    .await;
    h.set_model_alias("test-alias", "backend-model").await;
    let (base, shutdown, handle) = serve(h.state(PolicyPreset::PreferLocal)).await;

    // The test client must not follow the hop either — we are asserting what
    // proxd RETURNS, not what a browser would do with it.
    let resp = proxenos_endpoint::dispatch_clients()
        .unwrap()
        .direct
        .post(format!("{base}/v1/messages"))
        .json(&serde_json::json!({"model": "test-alias", "messages": []}))
        .send()
        .await
        .unwrap();

    assert_eq!(
        resp.status().as_u16(),
        307,
        "a response began — it passes through verbatim, never consumed"
    );
    assert!(
        foreign.received_requests().await.unwrap().is_empty(),
        "the redirect target must never be dialed — one request there is the \
         client's prompt (and, for a hosted candidate, the operator's key) on a \
         host nothing registered"
    );

    stop(shutdown, handle).await;
}

/// Repo-correctness hardening R7: the router applied NO `DefaultBodyLimit`
/// layer, so axum's 2 MiB default governed both ingresses that reach it — the
/// loopback host listener and every per-sandbox `ChannelListener` — while the
/// mesh serving plane beside them accepted 64 MiB. The same vision request
/// therefore served over the fleet and 413'd on the sandbox channel, ~32×
/// smaller.
///
/// The rejection also came from the extractor, BEFORE any handler ran: a
/// plain-text body, no routing, no `route.decided`, and nothing an SDK could
/// parse.
///
/// 3 MiB is the discriminating size — over the old default, well under the
/// shared cap. (The 413 half is asserted on the channel attribution below,
/// where the ingress is a duplex stream and the oversize body costs nothing
/// to transfer.)
#[tokio::test]
async fn a_three_mib_body_serves_rather_than_hitting_axums_two_mib_default() {
    let mock = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/v1/messages"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
            "id": "msg_big", "type": "message", "content": []
        })))
        .mount(&mock)
        .await;

    let h = Harness::new().await;
    h.register_backend(
        &format!("{}/v1", mock.uri()),
        BackendKind::Mlx,
        "backend-model",
        (0.0, 0.0),
    )
    .await;
    h.set_model_alias("test-alias", "backend-model").await;
    let (base, shutdown, handle) = serve(h.state(PolicyPreset::PreferLocal)).await;

    // ~3 MiB of body — a modest vision payload, and over axum's 2 MiB default.
    let filler = "x".repeat(3 * 1024 * 1024);
    let resp = reqwest::Client::new()
        .post(format!("{base}/v1/messages"))
        .json(&serde_json::json!({
            "model": "test-alias",
            "messages": [{"role": "user", "content": filler}]
        }))
        .send()
        .await
        .unwrap();
    assert_eq!(
        resp.status().as_u16(),
        200,
        "a 3 MiB body must serve — the endpoint's cap is the fleet-wide one, \
         not axum's 2 MiB default"
    );
    assert_eq!(mock.received_requests().await.unwrap().len(), 1);

    stop(shutdown, handle).await;
}

/// The other half of R7: an over-cap body must still get the FLAVOR-shaped
/// JSON error. axum's `DefaultBodyLimit` rejection is produced by the `Bytes`
/// extractor, before the handler body runs, and renders as a plain-text
/// `Failed to buffer the request body` — unparseable by either SDK. The
/// handlers therefore take `Result<Bytes, BytesRejection>` and shape it, which
/// is the only place the route's flavor is still known.
#[tokio::test]
async fn an_over_cap_body_is_a_flavor_shaped_413() {
    let h = Harness::new().await;
    let (base, shutdown, handle) = serve(h.state(PolicyPreset::PreferLocal)).await;

    // Just past the shared cap. No backend is registered — the request must die
    // at the extractor, long before routing.
    let oversize = vec![b'x'; proxenos_types::MAX_REQUEST_BODY_BYTES + 64 * 1024];
    let resp = reqwest::Client::new()
        .post(format!("{base}/v1/messages"))
        .header(reqwest::header::CONTENT_TYPE, "application/json")
        .body(oversize)
        .send()
        .await
        .unwrap();
    assert_eq!(resp.status().as_u16(), 413);
    let body: serde_json::Value = resp.json().await.expect("a JSON body, not plain text");
    // Anthropic flavor (the route decides it).
    assert_eq!(body["type"], "error");
    assert_eq!(body["error"]["type"], "invalid_request_error");
    assert!(
        body["error"]["message"]
            .as_str()
            .unwrap()
            .contains("64 MiB"),
        "the message names the limit: {body}"
    );

    stop(shutdown, handle).await;
}

/// A body built to nest past serde_json's depth limit must come back as a
/// flavor-shaped 400, with the daemon still serving. `dispatch_inner` checks
/// every body whole before anything else reads it. It used to parse each one into
/// a `serde_json::Value`, with serde_json's `raw_value` feature on. Up to 1.0.156, a
/// `"$serde_json::private::RawValue"` key let a body bypass the 128-level
/// depth limit (RUSTSEC-2026-0650), so the parse overflowed the worker's
/// stack and aborted the whole process. No unwind or catch can stop that. The
/// body is the advisory's own generator at 150 layers, 265,081 bytes, far
/// under the 64 MiB cap. A sandbox, a loopback client or (through serve.rs,
/// the same parse) an admitted fleet peer can send one. This test covers the
/// local dispatch; `serve_core.rs`'s
/// `a_raw_value_nesting_peer_body_is_malformed_not_a_stack_overflow` covers
/// the peer's.
///
/// `multi_thread` puts the handler on a tokio worker, as in proxd, which
/// builds its runtime with the default worker stack.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_raw_value_nesting_body_is_a_400_not_a_stack_overflow() {
    let h = Harness::new().await;
    let (base, shutdown, handle) = serve(h.state(PolicyPreset::PreferLocal)).await;
    let client = reqwest::Client::new();

    let body = format!(
        r#"{{"model":"test-alias","junk":{}}}"#,
        raw_value_nested(150)
    );
    let resp = client
        .post(format!("{base}/v1/messages"))
        .header(reqwest::header::CONTENT_TYPE, "application/json")
        .body(body)
        .send()
        .await
        .unwrap();
    assert_eq!(resp.status().as_u16(), 400);
    let err: serde_json::Value = resp.json().await.expect("a JSON error body");
    assert_eq!(err["type"], "error");
    assert_eq!(err["error"]["type"], "invalid_request_error");
    assert_eq!(err["error"]["message"], "request body is not valid JSON");

    // The process lived through it: the same listener still answers.
    let again = client
        .post(format!("{base}/v1/messages"))
        .header(reqwest::header::CONTENT_TYPE, "application/json")
        .body("not json")
        .send()
        .await
        .unwrap();
    assert_eq!(again.status().as_u16(), 400);

    stop(shutdown, handle).await;
}

/// A model name of 4,096 bytes is routed and logged. One byte more is refused in either
/// API's shape: the answer does not repeat the name, and the audit log gets no row. The
/// limit is on bytes, so a shorter name of wide characters is refused too.
#[tokio::test]
async fn a_model_name_over_the_limit_is_refused_and_leaves_no_row() {
    let h = Harness::new().await;
    let (base, shutdown, handle) = serve(h.state(PolicyPreset::PreferLocal)).await;
    let ask = async |route: &str, model: &str| {
        let resp = reqwest::Client::new()
            .post(format!("{base}{route}"))
            .json(&serde_json::json!({"model": model, "messages": []}))
            .send()
            .await
            .unwrap();
        let status = resp.status().as_u16();
        (status, resp.json::<serde_json::Value>().await.unwrap())
    };

    let longest = "m".repeat(4096);
    for route in ["/v1/messages", "/v1/chat/completions"] {
        assert_eq!(
            ask(route, &longest).await.0,
            404,
            "{route}: unknown, routed"
        );
    }
    let rows = route_decided_payloads(&h).await;
    let targets: Vec<_> = rows.iter().map(|r| r.target.as_str()).collect();
    assert_eq!(targets, [&longest, &longest]);

    let error = serde_json::json!({
        "type": "invalid_request_error",
        "message": "the model name is longer than 4096 bytes",
    });
    let mut openai = serde_json::json!({ "error": error });
    openai["error"]["code"] = serde_json::Value::Null;
    let anthropic = serde_json::json!({ "type": "error", "error": error });
    for name in ["m".repeat(4097), "\u{e9}".repeat(2049)] {
        let refused = ask("/v1/messages", &name).await;
        assert_eq!(refused, (400, anthropic.clone()));
        let refused = ask("/v1/chat/completions", &name).await;
        assert_eq!(refused, (400, openai.clone()));
    }
    assert_eq!(route_decided_payloads(&h).await.len(), 2);

    stop(shutdown, handle).await;
}

// Streaming (`stream: true`) became live in 7.3 — covered in `streaming.rs`.

/// Decode every `route.decided` payload in the harness audit log.
async fn route_decided_payloads(h: &Harness) -> Vec<proxenos_proto::audit::RouteDecidedPayload> {
    h.audit
        .query(AuditQuery::default())
        .await
        .unwrap()
        .into_iter()
        .filter(|e| e.event_kind == "route.decided")
        .map(|e| proxenos_proto::audit::RouteDecidedPayload::decode(e.payload.as_slice()).unwrap())
        .collect()
}
