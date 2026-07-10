// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! v1.0/7.3 streaming dispatch e2e: SSE byte pass-through (both flavors), the
//! in-flight counter balanced on completion and on client cancel, and no
//! mid-stream retry. The happy path uses wiremock; the half-close cases (a body
//! that wiremock can't truncate or hold open) use raw-TCP backends.

use std::sync::atomic::Ordering;
use std::time::Duration;

use crate::common::{Harness, spawn_hold_open_backend, spawn_truncating_backend};
use futures_util::StreamExt;
use proxenos_endpoint::{Attribution, EndpointState, serve_connections};
use proxenos_pools::{BackendInstanceId, BackendKind};
use proxenos_routing::PolicyPreset;
use tokio_util::sync::CancellationToken;
use wiremock::matchers::{method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

/// A few SSE events — the body the endpoint must relay byte-for-byte.
const SSE_BODY: &str = "event: message_start\ndata: {\"type\":\"message_start\"}\n\n\
                        event: content_block_delta\ndata: {\"delta\":\"hi\"}\n\n\
                        event: message_stop\ndata: {}\n\n";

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

/// Poll `in_flight(&id)` until 0 or a bounded deadline — the decrement fires when
/// the response body is dropped, slightly after the client stops reading.
async fn await_drained(h: &Harness, id: &BackendInstanceId) {
    for _ in 0..300 {
        if h.router_state.in_flight(id) == 0 {
            return;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    panic!(
        "in-flight counter never drained to 0 (stuck at {})",
        h.router_state.in_flight(id)
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn anthropic_sse_passes_through_byte_identical() {
    let mock = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/v1/messages"))
        .respond_with(
            ResponseTemplate::new(200).set_body_raw(SSE_BODY.as_bytes(), "text/event-stream"),
        )
        .mount(&mock)
        .await;

    let h = Harness::new().await;
    h.register_backend(
        &format!("{}/v1", mock.uri()),
        BackendKind::Mlx,
        "m",
        (0.0, 0.0),
    )
    .await;
    let (base, shutdown, handle) = serve(h.state(PolicyPreset::PreferLocal)).await;

    let resp = reqwest::Client::new()
        .post(format!("{base}/v1/messages"))
        .json(&serde_json::json!({"model": "m", "messages": [], "stream": true}))
        .send()
        .await
        .unwrap();
    assert_eq!(resp.status().as_u16(), 200);
    assert_eq!(
        resp.headers().get("content-type").unwrap(),
        "text/event-stream"
    );
    assert_eq!(
        resp.text().await.unwrap(),
        SSE_BODY,
        "the SSE body is relayed byte-for-byte"
    );

    shutdown.cancel();
    handle.await.unwrap().unwrap();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn openai_sse_passes_through_byte_identical() {
    let mock = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/v1/chat/completions"))
        .respond_with(
            ResponseTemplate::new(200).set_body_raw(SSE_BODY.as_bytes(), "text/event-stream"),
        )
        .mount(&mock)
        .await;

    let h = Harness::new().await;
    h.register_backend(
        &format!("{}/v1", mock.uri()),
        BackendKind::Mlx,
        "m",
        (0.0, 0.0),
    )
    .await;
    let (base, shutdown, handle) = serve(h.state(PolicyPreset::PreferLocal)).await;

    let resp = reqwest::Client::new()
        .post(format!("{base}/v1/chat/completions"))
        .json(&serde_json::json!({"model": "m", "messages": [], "stream": true}))
        .send()
        .await
        .unwrap();
    assert_eq!(resp.status().as_u16(), 200);
    assert_eq!(resp.text().await.unwrap(), SSE_BODY);

    shutdown.cancel();
    handle.await.unwrap().unwrap();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn counter_balances_after_stream_completes() {
    let mock = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/v1/messages"))
        .respond_with(
            ResponseTemplate::new(200).set_body_raw(SSE_BODY.as_bytes(), "text/event-stream"),
        )
        .mount(&mock)
        .await;

    let h = Harness::new().await;
    let id = h
        .register_backend(
            &format!("{}/v1", mock.uri()),
            BackendKind::Mlx,
            "m",
            (0.0, 0.0),
        )
        .await;
    let (base, shutdown, handle) = serve(h.state(PolicyPreset::PreferLocal)).await;

    let resp = reqwest::Client::new()
        .post(format!("{base}/v1/messages"))
        .json(&serde_json::json!({"model": "m", "messages": [], "stream": true}))
        .send()
        .await
        .unwrap();
    let _ = resp.text().await.unwrap(); // drain + drop the stream
    await_drained(&h, &id).await;

    shutdown.cancel();
    handle.await.unwrap().unwrap();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn mid_stream_death_propagates_without_retry() {
    let (dead_url, dead_conns, kill, _backend) = spawn_truncating_backend().await;
    let mock = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/v1/messages"))
        .respond_with(ResponseTemplate::new(200).set_body_string("should-not-be-hit"))
        .mount(&mock)
        .await;

    let h = Harness::new().await;
    // The truncating backend is cheaper → ranked FIRST; the wiremock is the
    // would-be failover target.
    h.register_backend(&dead_url, BackendKind::Mlx, "m", (0.0, 0.0))
        .await;
    h.register_backend(
        &format!("{}/v1", mock.uri()),
        BackendKind::Mlx,
        "m",
        (1.0, 1.0),
    )
    .await;
    let (base, shutdown, handle) = serve(h.state(PolicyPreset::PreferCheapest)).await;

    let resp = reqwest::Client::new()
        .post(format!("{base}/v1/messages"))
        .json(&serde_json::json!({"model": "m", "messages": [], "stream": true}))
        .send()
        .await
        .unwrap();
    // The endpoint committed to the first backend (send() returned Ok → 200).
    // Read the first relayed chunk BEFORE killing the backend: it proves the
    // head + chunk were flushed to the client while the upstream still lived.
    // (Killing earlier races that flush — hyper aborts the client connection
    // headless when the upstream chunk and error land in one poll cycle.)
    assert_eq!(resp.status().as_u16(), 200);
    let mut stream = resp.bytes_stream();
    let first = stream.next().await;
    assert!(
        matches!(&first, Some(Ok(b)) if !b.is_empty()),
        "the first chunk was relayed before the death: {first:?}"
    );

    // NOW the backend dies mid-stream. Consume the rest (it ends in a
    // truncation error) — the point is what does NOT happen next.
    kill.send(())
        .expect("the truncating backend holds the stream open");
    while let Some(item) = stream.next().await {
        if item.is_err() {
            break;
        }
    }

    assert_eq!(
        dead_conns.load(Ordering::SeqCst),
        1,
        "the first backend was hit exactly once"
    );
    assert_eq!(
        mock.received_requests().await.unwrap().len(),
        0,
        "NO mid-stream failover to the second backend"
    );

    shutdown.cancel();
    handle.await.unwrap().unwrap();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn client_cancel_balances_the_counter() {
    let (hold_url, observed, _backend) = spawn_hold_open_backend().await;

    let h = Harness::new().await;
    let id = h
        .register_backend(&hold_url, BackendKind::Mlx, "m", (0.0, 0.0))
        .await;
    let (base, shutdown, handle) = serve(h.state(PolicyPreset::PreferLocal)).await;

    let resp = reqwest::Client::new()
        .post(format!("{base}/v1/messages"))
        .json(&serde_json::json!({"model": "m", "messages": [], "stream": true}))
        .send()
        .await
        .unwrap();
    assert_eq!(resp.status().as_u16(), 200);

    // Read the first SSE chunk to confirm streaming started, then CANCEL (drop the
    // stream → drop the response → the endpoint aborts the upstream).
    let mut stream = resp.bytes_stream();
    assert!(
        stream.next().await.is_some(),
        "received the first SSE chunk"
    );
    drop(stream);

    // The in-flight counter drains (the guard dropped with the streamed body)...
    await_drained(&h, &id).await;
    // ...and the backend observes the endpoint half-closing the upstream.
    for _ in 0..300 {
        if observed.load(Ordering::SeqCst) {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    assert!(
        observed.load(Ordering::SeqCst),
        "the backend observed the upstream cancellation"
    );

    shutdown.cancel();
    handle.await.unwrap().unwrap();
}
