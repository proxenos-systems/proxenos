// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Dustin Douglas

//! v1.0/7.1 host-listener end-to-end: stand up the real registries over a
//! tempdir-backed `Store` (the project's testing convention — no hand-rolled
//! doubles), serve the endpoint over a loopback `TcpListener`, and drive every
//! route with `reqwest`. The `/v1/models` ordering/dedup logic is unit-tested in
//! `src/models.rs`; this proves the live wiring of the whole skeleton.

use std::collections::BTreeSet;
use std::sync::Arc;

use proxenos_audit::{AuditLog, SqliteAuditLog};
use proxenos_endpoint::{Attribution, EndpointState, serve_connections};
use proxenos_pools::{PoolRegistry, SqlitePoolRegistry};
use proxenos_routing::{RouteAliasRegistry, SqliteRouteAliasRegistry};
use proxenos_store::Store;
use tokio_util::sync::CancellationToken;

#[tokio::test]
async fn host_listener_serves_the_skeleton() {
    // --- real registries over a tempdir store (kept alive for the test) -------
    let dir = tempfile::tempdir().expect("tempdir");
    let store = Store::open(dir.path()).await.expect("open store");
    let audit: Arc<dyn AuditLog> = Arc::new(
        SqliteAuditLog::open(store.pool().clone())
            .await
            .expect("open audit log"),
    );
    let pools: Arc<dyn PoolRegistry> =
        Arc::new(SqlitePoolRegistry::new(store.pool().clone(), audit.clone()));
    let aliases_impl = SqliteRouteAliasRegistry::new(store.pool().clone(), audit.clone());
    aliases_impl
        .seed_default_aliases()
        .await
        .expect("seed default aliases");
    let aliases: Arc<dyn RouteAliasRegistry> = Arc::new(aliases_impl);
    let state = EndpointState::new(pools, aliases);

    // --- serve on an ephemeral loopback port (bound here so we know the port) -
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .expect("bind loopback");
    let addr = listener.local_addr().expect("local addr");
    let shutdown = CancellationToken::new();
    let server = tokio::spawn(serve_connections(
        listener,
        Attribution::HostLoopback,
        state,
        shutdown.clone(),
    ));

    let base = format!("http://{addr}");
    let client = reqwest::Client::new();

    // --- health ---------------------------------------------------------------
    let r = client.get(format!("{base}/healthz")).send().await.unwrap();
    assert_eq!(r.status().as_u16(), 200);
    assert_eq!(r.text().await.unwrap(), "ok");

    // --- /v1/models: the 4 seeded aliases, no pools registered ----------------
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

    // --- /v1/embeddings: typed not-supported, OpenAI error shape --------------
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

    // --- /v1/messages stub: 503, Anthropic error shape ------------------------
    let r = client
        .post(format!("{base}/v1/messages"))
        .json(&serde_json::json!({ "model": "proxenos/small", "messages": [] }))
        .send()
        .await
        .unwrap();
    assert_eq!(r.status().as_u16(), 503);
    let b: serde_json::Value = r.json().await.unwrap();
    assert_eq!(b["type"], "error", "Anthropic shape is type:error");
    assert!(b["error"]["message"].is_string());

    // --- /v1/chat/completions stub: 503, OpenAI error shape -------------------
    let r = client
        .post(format!("{base}/v1/chat/completions"))
        .json(&serde_json::json!({ "model": "proxenos/small", "messages": [] }))
        .send()
        .await
        .unwrap();
    assert_eq!(r.status().as_u16(), 503);
    let b: serde_json::Value = r.json().await.unwrap();
    assert!(
        b.get("type").is_none(),
        "OpenAI shape has no top-level type"
    );
    assert!(b["error"]["message"].is_string());

    // --- graceful shutdown ----------------------------------------------------
    shutdown.cancel();
    server
        .await
        .expect("server task joins")
        .expect("server exits cleanly");

    // keep the store + tempdir alive until here.
    drop(store);
    drop(dir);
}
