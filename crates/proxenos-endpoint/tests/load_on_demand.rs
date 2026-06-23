// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Dustin Douglas

//! v1.0/0.10.5 Item 3 — the load-on-demand SEAM. Dispatch asks a `PagedOut`
//! target's backend adapter to [`BackendAdapter::ensure_loaded`] BEFORE
//! forwarding (so a paged-out local model serves instead of erroring), and skips
//! it for a resident target. A recording fake adapter stands in for "a backend
//! with the load capability"; the real LM Studio `ensure_loaded` (check-then-load
//! + the never-fault-in probe rule) is unit-tested in `proxenos-backends`.

mod common;

use std::sync::{Arc, Mutex};

use async_trait::async_trait;
use common::Harness;
use proxenos_backends::{AdapterError, BackendAdapter, ProbeResult};
use proxenos_credentials::Secret;
use proxenos_endpoint::{Attribution, EndpointState, serve_connections};
use proxenos_pools::{BackendKind, Residency};
use proxenos_routing::PolicyPreset;
use tokio_util::sync::CancellationToken;
use wiremock::matchers::{method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

/// A fake adapter that records every `ensure_loaded` call. Its `kind()` is
/// `LmStudio` so the dispatch lookup (by `backend.kind`) finds it.
struct RecordingAdapter {
    loaded: Arc<Mutex<Vec<String>>>,
}

#[async_trait]
impl BackendAdapter for RecordingAdapter {
    fn kind(&self) -> BackendKind {
        BackendKind::LmStudio
    }

    async fn probe(
        &self,
        _endpoint_url: &str,
        _credential: Option<&Secret>,
    ) -> Result<ProbeResult, AdapterError> {
        // Never reached by dispatch (probing is the reconcile's job).
        Ok(ProbeResult {
            reachable: false,
            backend_version: None,
            observed_memory_ceiling_bytes: None,
            pools: Vec::new(),
        })
    }

    async fn ensure_loaded(
        &self,
        _endpoint_url: &str,
        _credential: Option<&Secret>,
        model_variant_id: &str,
    ) -> Result<(), AdapterError> {
        self.loaded
            .lock()
            .unwrap()
            .push(model_variant_id.to_string());
        Ok(())
    }
}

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

/// Drive one request through a backend with the given residency; returns the
/// HTTP status and the list of models `ensure_loaded` was called for.
async fn dispatch_with_residency(residency: Residency) -> (u16, Vec<String>) {
    let mock = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/v1/messages"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
            "id": "msg_1", "type": "message", "content": [{"type": "text", "text": "hi"}]
        })))
        .mount(&mock)
        .await;

    let h = Harness::new().await;
    h.register_backend_with_residency(
        &format!("{}/v1", mock.uri()),
        BackendKind::LmStudio,
        "backend-model",
        (0.0, 0.0),
        residency,
    )
    .await;
    h.set_model_alias("test-alias", "backend-model").await;

    let loaded = Arc::new(Mutex::new(Vec::new()));
    let adapters: Arc<[Box<dyn BackendAdapter>]> = Arc::from(vec![Box::new(RecordingAdapter {
        loaded: loaded.clone(),
    })
        as Box<dyn BackendAdapter>]);
    let state = h.state_with_adapters(PolicyPreset::PreferLocal, adapters);
    let (base, shutdown, handle) = serve(state).await;

    let resp = reqwest::Client::new()
        .post(format!("{base}/v1/messages"))
        .json(&serde_json::json!({
            "model": "test-alias",
            "messages": [{"role": "user", "content": "hi"}]
        }))
        .send()
        .await
        .unwrap();
    let status = resp.status().as_u16();
    shutdown.cancel();
    handle.await.unwrap().unwrap();
    let calls = loaded.lock().unwrap().clone();
    (status, calls)
}

#[tokio::test]
async fn paged_out_target_is_loaded_before_dispatch() {
    let (status, loaded) = dispatch_with_residency(Residency::PagedOut).await;
    assert_eq!(status, 200, "dispatch still succeeds");
    assert_eq!(
        loaded,
        vec!["backend-model".to_string()],
        "a PagedOut target's backend is asked to load it before forwarding"
    );
}

#[tokio::test]
async fn resident_target_is_not_loaded() {
    let (status, loaded) = dispatch_with_residency(Residency::Resident).await;
    assert_eq!(status, 200);
    assert!(
        loaded.is_empty(),
        "a resident target is NOT load-managed (no needless load call)"
    );
}

#[tokio::test]
async fn evictable_target_is_loaded_before_dispatch() {
    // v1.0/0.10.7: the gate widened from PagedOut-only to PagedOut|Evictable.
    // LM Studio reports a loaded model as Evictable (never Resident) and the
    // snapshot is reconcile-stale, so a model JIT-evicted since the last probe
    // reads Evictable — it MUST still be offered to the adapter's (idempotent,
    // memoized) ensure_loaded, or the request hits a cold model.
    let (status, loaded) = dispatch_with_residency(Residency::Evictable).await;
    assert_eq!(status, 200, "dispatch still succeeds");
    assert_eq!(
        loaded,
        vec!["backend-model".to_string()],
        "an Evictable target's backend is asked to ensure-load it before forwarding"
    );
}
