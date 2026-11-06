// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! v1.0/7.1 host-listener skeleton e2e: the non-dispatch routes (`/v1/models`,
//! health, embeddings) over the live serve path, plus the loopback-only guard on
//! `serve_host_listener`. Live dispatch is covered in `dispatch_wiremock.rs`.

use std::collections::BTreeSet;

use crate::common::Harness;
use proxenos_endpoint::{Attribution, serve_connections, serve_host_listener};
use proxenos_routing::{PolicyPreset, RouteAliasRegistry};
use tokio_util::sync::CancellationToken;

#[tokio::test]
async fn skeleton_routes_serve() {
    let h = Harness::new().await;
    h.aliases.seed_default_aliases().await.unwrap();
    let state = h.state(PolicyPreset::PreferLocal);

    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let shutdown = CancellationToken::new();
    let server = tokio::spawn(serve_connections(
        listener,
        Attribution::HostLoopback,
        state,
        shutdown.clone(),
    ));

    let base = format!("http://{addr}");
    let client = reqwest::Client::new();

    // health
    let r = client.get(format!("{base}/healthz")).send().await.unwrap();
    assert_eq!(r.status().as_u16(), 200);
    assert_eq!(r.text().await.unwrap(), "ok");

    // /v1/models — the 4 seeded class aliases, no pools registered.
    let r = client
        .get(format!("{base}/v1/models"))
        .send()
        .await
        .unwrap();
    assert_eq!(r.status().as_u16(), 200);
    let body: serde_json::Value = r.json().await.unwrap();
    assert_eq!(body["object"], "list");
    let got: BTreeSet<String> = body["data"]
        .as_array()
        .unwrap()
        .iter()
        .map(|m| m["id"].as_str().unwrap().to_string())
        .collect();
    let want: BTreeSet<String> = [
        "proxenos/small",
        "proxenos/mid",
        "proxenos/large",
        "proxenos/frontier",
    ]
    .iter()
    .map(|s| s.to_string())
    .collect();
    assert_eq!(got, want, "the 4 seeded class aliases should be listed");

    // embeddings — typed not-supported, OpenAI error shape.
    let r = client
        .post(format!("{base}/v1/embeddings"))
        .json(&serde_json::json!({ "model": "x", "input": "y" }))
        .send()
        .await
        .unwrap();
    assert_eq!(r.status().as_u16(), 404);
    let b: serde_json::Value = r.json().await.unwrap();
    assert!(
        b.get("type").is_none(),
        "OpenAI shape has no top-level type"
    );
    assert!(b["error"]["message"].is_string());

    shutdown.cancel();
    server.await.unwrap().unwrap();
}

#[tokio::test]
async fn host_listener_guard_refuses_a_browser_origin(/* v1.0/8r, Finding A */) {
    let h = Harness::new().await;
    h.aliases.seed_default_aliases().await.unwrap();
    let state = h.state(PolicyPreset::PreferLocal);

    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let shutdown = CancellationToken::new();
    let server = tokio::spawn(serve_connections(
        listener,
        Attribution::HostLoopback,
        state,
        shutdown.clone(),
    ));
    let base = format!("http://{addr}");
    let client = reqwest::Client::new();

    // A browser `Origin` on the loopback inference endpoint is refused at the
    // guard — 403, BEFORE dispatch. Dispatch's only 403 is a grant-plane
    // refusal after a chain walk (gortyn/1.1), and no pool is registered here,
    // so a 403 proves the guard pre-empted routing and no `route.decided` was
    // emitted. This is the DNS-rebinding-via-browser close.
    let r = client
        .post(format!("{base}/v1/messages"))
        .header(reqwest::header::ORIGIN, "https://evil.example")
        .json(&serde_json::json!({ "model": "proxenos/small" }))
        .send()
        .await
        .unwrap();
    assert_eq!(r.status().as_u16(), 403, "a browser Origin must be refused");

    // The same request from a normal loopback client (reqwest sends a loopback
    // `Host` and no `Origin`) passes the guard and reaches dispatch — here it
    // 404s because no pools are registered, NOT 403. Legit clients are served.
    let r = client
        .post(format!("{base}/v1/messages"))
        .json(&serde_json::json!({ "model": "proxenos/small" }))
        .send()
        .await
        .unwrap();
    assert_ne!(
        r.status().as_u16(),
        403,
        "a loopback client with no Origin must pass the guard"
    );

    shutdown.cancel();
    server.await.unwrap().unwrap();
}

#[tokio::test]
async fn host_listener_refuses_a_non_loopback_bind() {
    let h = Harness::new().await;
    let state = h.state(PolicyPreset::PreferLocal);
    let addr = "0.0.0.0:0".parse().unwrap();
    let err = serve_host_listener(addr, state, CancellationToken::new())
        .await
        .expect_err("a non-loopback bind must be refused");
    assert_eq!(err.kind(), std::io::ErrorKind::InvalidInput);
}
