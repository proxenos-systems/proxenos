// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! Direct serve-core tests (byzantion/4.3): the mesh serving seat's entry
//! (`resolve_serve_target` + `serve_target`) and the requester-side remote
//! divert (`forward_chain` → `MeshInferenceDialer`), driven with a fake
//! dialer. The existing dispatch/streaming suites stay the local path's
//! regression bar — everything here covers the NEW surfaces only.

use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use axum::http::{HeaderMap, header};
use futures_util::stream::{self, BoxStream};
use futures_util::{FutureExt, StreamExt};
use proxenos_endpoint::{
    Attribution, ByteStreamError, EgressAuthorizer, EgressOp, EgressVerdict, EndpointState,
    MeshDialError, MeshInferenceDialer, MeshInferenceRequest, MeshInferenceResponse, ParseGate,
    ServeBody, ServeError, resolve_serve_target, serve_connections, serve_target,
};
use proxenos_pools::{
    Acceleration, BackendInstance, BackendInstanceId, BackendKind, BackendManagement,
    BatchBehavior, ConcurrencyProfile, CostVector, FleetView, Modality, ModelFacts, NodeId,
    PagingPolicy, Pool, PoolFilter, PoolId, PoolRegistry, ProbedPool, Reachability, Residency,
    SovereigntyClass, TrustClassIsolation,
};
use proxenos_routing::{ApiFlavor, PolicyPreset};
use serde_json::json;
use tokio_util::sync::CancellationToken;
use uuid::Uuid;
use wiremock::matchers::method;
use wiremock::{Mock, MockServer, ResponseTemplate};

use crate::common::*;

// =============================================================================
// Helpers
// =============================================================================

/// Serve the endpoint over an ephemeral loopback port (the divert tests
/// drive the full HTTP path so `forward_chain` runs for real).
async fn serve(
    state: EndpointState,
) -> (
    String,
    CancellationToken,
    tokio::task::JoinHandle<std::io::Result<()>>,
) {
    serve_as(state, Attribution::HostLoopback).await
}

/// [`serve`] under a chosen ingress attribution: a TCP listener stands in for
/// the per-sandbox channel's byte stream, which reaches the same router.
async fn serve_as(
    state: EndpointState,
    attribution: Attribution,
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
        attribution,
        state,
        shutdown.clone(),
    ));
    (format!("http://{addr}"), shutdown, handle)
}

/// A body with `model` + `stream` + fields the pipeline must never touch.
fn body_bytes(model: &str, stream: bool) -> axum::body::Bytes {
    axum::body::Bytes::from(
        serde_json::to_vec(&json!({
            "model": model,
            "stream": stream,
            "messages": [{"role": "user", "content": "hi"}],
            "custom_field": 42,
        }))
        .unwrap(),
    )
}

/// Headers a hostile peer might present: client auth (must die at the
/// serve-core re-strip) + a survivor the backend must still see.
fn peer_headers() -> HeaderMap {
    let mut h = HeaderMap::new();
    h.insert(header::AUTHORIZATION, "Bearer stolen".parse().unwrap());
    h.insert("x-api-key", "sk-peer-injected".parse().unwrap());
    h.insert("x-custom-echo", "survives".parse().unwrap());
    h
}

/// The routable pool id a harness registration created for `backend`.
async fn pool_id_of(h: &Harness, backend: &BackendInstanceId) -> PoolId {
    h.pools
        .list_routable_pools(PoolFilter::default())
        .await
        .unwrap()
        .into_iter()
        .find(|p| p.backend_instance == *backend)
        .expect("registered pool is routable")
        .id
}

/// A wiremock that answers 200 JSON and lets tests inspect what it received.
/// Path-agnostic: tests that need several backends register distinct
/// path-prefixed URLs against ONE server (the registry enforces one backend
/// per `(endpoint_url, node)`).
async fn mock_backend() -> MockServer {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({"ok": true})))
        .mount(&server)
        .await;
    server
}

/// Build a fleet view holding one remote peer with the given pools
/// (`(pool_id, model, cost)` triples on one remote backend). The endpoint's
/// `build_snapshot` merges it when `state.fleet_view` is `Some`.
fn remote_fleet(
    device_uuid: &str,
    node: &str,
    remote_backend: BackendInstanceId,
    pools: &[(PoolId, &str, (f64, f64))],
) -> Arc<FleetView> {
    let backend = BackendInstance {
        id: remote_backend,
        node: NodeId::new(node).unwrap(),
        kind: BackendKind::LmStudio,
        paging_policy: PagingPolicy::DemandPaged,
        // Never dialed by the requester — remote inference goes through the
        // owning daemon (the endpoint_url stays node-local by contract; a
        // TEST-N address here would scream if anything tried).
        endpoint_url: "http://192.0.2.1:1/v1".to_string(),
        memory_ceiling_bytes: None,
        concurrency_budget: 4,
        concurrency_profile: ConcurrencyProfile::ConcurrentOk,
        batch_behavior: BatchBehavior::Neutral,
        sovereignty_default: SovereigntyClass::Local,
        trust_class_isolation: TrustClassIsolation::Shared,
        backend_management: BackendManagement::External,
        reachability: Reachability::Reachable,
        last_probed_at: None,
        backend_version: None,
        credential: None,
        model_filter: vec![],
    };
    let view = backend.cross_node_view().expect("Local projects");
    let pool_rows: Vec<Pool> = pools
        .iter()
        .map(|(id, model, cost)| Pool {
            id: *id,
            backend_instance: remote_backend,
            node: NodeId::new(node).unwrap(),
            model_variant_id: model.to_string(),
            serving_variant: None,
            model_facts: ModelFacts {
                total_params: Some(8_000_000_000),
                active_params: None,
                context_window: Some(131_072),
                modality: vec![Modality::Text],
                quantization: None,
                mtp_capable: false,
                family: None,
                size_bytes: None,
            },
            acceleration: Acceleration {
                mtp_active: false,
                draft_model: None,
            },
            cost_vector: CostVector {
                input_usd_per_mtok: cost.0,
                output_usd_per_mtok: cost.1,
                free_tier_quota_tok: None,
            },
            residency: Residency::Resident,
            effective_throughput: None,
            enabled: true,
            last_probed_at: None,
        })
        .collect();
    let fleet = Arc::new(FleetView::new(Duration::from_secs(30)));
    fleet.ingest(
        device_uuid,
        vec![view],
        pool_rows,
        Some(5),
        time::OffsetDateTime::now_utc(),
    );
    fleet
}

fn bid(b: u8) -> BackendInstanceId {
    let mut bytes = [0u8; 16];
    bytes[15] = b;
    BackendInstanceId(Uuid::from_bytes(bytes))
}

fn pid(p: u8) -> PoolId {
    let mut bytes = [0u8; 16];
    bytes[0] = 0xF0;
    bytes[15] = p;
    PoolId(Uuid::from_bytes(bytes))
}

// =============================================================================
// resolve_serve_target — the validation half
// =============================================================================

#[tokio::test]
async fn resolve_rejects_unknown_then_unroutable_then_hosted() {
    let h = Harness::new().await;
    let state = h.state(PolicyPreset::PreferLocal);

    // unknown_pool: remote pools never enter the SQLite registry, so a
    // random id IS the "exists locally" refusal.
    let missing = PoolId(Uuid::new_v4());
    assert!(matches!(
        resolve_serve_target(&state, &missing).await,
        Err(ServeError::UnknownPool)
    ));

    // not_routable: a pool whose backend went unreachable after discovery.
    let dead = h
        .register_backend(
            "http://127.0.0.1:1/v1",
            BackendKind::LmStudio,
            "m-dead",
            (1.0, 1.0),
        )
        .await;
    let dead_pool = pool_id_of(&h, &dead).await;
    h.pools
        .record_backend_probe(&dead, false, None, None)
        .await
        .unwrap();
    assert!(matches!(
        resolve_serve_target(&state, &dead_pool).await,
        Err(ServeError::NotRoutable)
    ));

    // hosted_excluded: a routable non-Local pool refuses fail-closed (the
    // third belt — projection and ingest already exclude hosted rows).
    let hosted = h
        .register_backend_custom(
            "http://127.0.0.1:2/v1",
            BackendKind::Anthropic,
            "m-hosted",
            (1.0, 1.0),
            Residency::Resident,
            4,
            SovereigntyClass::HostedTrusted,
            None,
        )
        .await;
    let hosted_pool = pool_id_of(&h, &hosted).await;
    assert!(matches!(
        resolve_serve_target(&state, &hosted_pool).await,
        Err(ServeError::HostedExcluded)
    ));

    // Nothing above ever raised a counter.
    assert_eq!(h.router_state.in_flight(&dead), 0);
    assert_eq!(h.router_state.in_flight(&hosted), 0);
}

// =============================================================================
// serve_target — saturation, budget-0, malformed, and the happy path
// =============================================================================

#[tokio::test]
async fn saturated_fast_rejects_but_budget_zero_never_does() {
    let h = Harness::new().await;
    let server = mock_backend().await;

    // budget = 1 + one parked flight ⇒ saturated, pre-enter (the counter is
    // untouched by the reject).
    let b1 = h
        .register_backend_custom(
            &format!("{}/v1", server.uri()),
            BackendKind::LmStudio,
            "m-budget1",
            (1.0, 1.0),
            Residency::Resident,
            1,
            SovereigntyClass::Local,
            None,
        )
        .await;
    let p1 = pool_id_of(&h, &b1).await;
    let state = h.state(PolicyPreset::PreferLocal);
    let target = resolve_serve_target(&state, &p1).await.unwrap();
    h.router_state.set_in_flight(b1, 1);
    let got = serve_target(
        &state,
        &target,
        ApiFlavor::OpenAiCompatible,
        false,
        &HeaderMap::new(),
        body_bytes("m-budget1", false),
        &ParseGate::default(),
    )
    .await;
    assert!(matches!(got, Err(ServeError::Saturated)));
    assert_eq!(h.router_state.in_flight(&b1), 1, "reject never increments");
    h.router_state.set_in_flight(b1, 0);

    // budget = 0 is unbounded: a preposterous in-flight count still serves.
    let b0 = h
        .register_backend_custom(
            &format!("{}/b0/v1", server.uri()),
            BackendKind::LmStudio,
            "m-budget0",
            (1.0, 1.0),
            Residency::Resident,
            0,
            SovereigntyClass::Local,
            None,
        )
        .await;
    let p0 = pool_id_of(&h, &b0).await;
    let target = resolve_serve_target(&state, &p0).await.unwrap();
    h.router_state.set_in_flight(b0, 1000);
    let reply = serve_target(
        &state,
        &target,
        ApiFlavor::OpenAiCompatible,
        false,
        &HeaderMap::new(),
        body_bytes("m-budget0", false),
        &ParseGate::default(),
    )
    .await
    .unwrap();
    assert_eq!(reply.status, 200);
    // The serve entered + dropped its own guard: net unchanged.
    assert_eq!(h.router_state.in_flight(&b0), 1000);
}

/// The last place at the backend goes while a peer's body waits to be read: the
/// budget is asked for again after that wait.
#[tokio::test]
async fn a_request_that_waited_at_the_gate_is_saturated_too() {
    let h = Harness::new().await;
    let server = mock_backend().await;
    let b = h
        .register_backend_custom(
            &format!("{}/v1", server.uri()),
            BackendKind::LmStudio,
            "m-budget1",
            (1.0, 1.0),
            Residency::Resident,
            1,
            SovereigntyClass::Local,
            None,
        )
        .await;
    let state = h.state(PolicyPreset::PreferLocal);
    let pool = pool_id_of(&h, &b).await;
    let target = resolve_serve_target(&state, &pool).await.unwrap();
    let (gate, headers) = (ParseGate::default(), HeaderMap::new());

    let held = gate.hold().await;
    let mut serve = std::pin::pin!(serve_target(
        &state,
        &target,
        ApiFlavor::OpenAiCompatible,
        false,
        &headers,
        body_bytes("m-budget1", false),
        &gate,
    ));
    // The backend is free, so the first check lets it pass, and it waits.
    assert!(serve.as_mut().now_or_never().is_none());
    h.router_state.set_in_flight(b, 1);
    drop(held);

    assert!(matches!(serve.await, Err(ServeError::Saturated)));
    assert_eq!(h.router_state.in_flight(&b), 1, "reject never increments");
    assert!(server.received_requests().await.unwrap().is_empty());
}

/// The budget is a peer's limit: this seat's own request is served above it.
#[tokio::test]
async fn the_seat_s_own_request_is_never_saturated() {
    let h = Harness::new().await;
    let server = mock_backend().await;
    let b = h
        .register_backend_custom(
            &format!("{}/v1", server.uri()),
            BackendKind::LmStudio,
            "m-budget1",
            (1.0, 1.0),
            Residency::Resident,
            1,
            SovereigntyClass::Local,
            None,
        )
        .await;
    h.router_state.set_in_flight(b, 1);
    let state = h.state(PolicyPreset::PreferLocal);
    let (status, _) = post_once(state, "/v1/chat/completions", "m-budget1").await;
    assert_eq!(status, 200);
}

/// The `malformed` gate is SEMANTIC, not just syntactic (repo-correctness
/// hardening, R6).
///
/// `b"not json"` is the syntax case, and it was the only one covered. But `[]`,
/// `1`, `"x"` and `true` all PARSE — and the mesh plane hands `serve_target` a
/// peer's collected body verbatim, with no object check anywhere on that path.
/// Each of those reached `serve_resolved`'s `out_body["model"] = ...`, whose
/// `serde_json::Value: IndexMut<&str>` panics for every non-object except
/// `Null`. The panic unwound the spawned `serve_inference_conn`; the supervisor
/// reap only warn-logs it, so each malformed request dropped one request and
/// left one zombie registration that nothing reaped: the QUIC idle timeout
/// never fires on a reachable peer (iroh's transport keepalive), and before
/// 0.28.1 the requester never closed its side either.
///
/// `null` is included as the non-panicking sibling — `IndexMut` would have
/// silently PROMOTED it to an object, so pre-fix it produced a forwarded
/// request rather than a refusal. It must refuse too.
#[tokio::test]
async fn malformed_body_rejects_without_touching_the_backend() {
    let h = Harness::new().await;
    let server = mock_backend().await;
    let b = h
        .register_backend(
            &format!("{}/v1", server.uri()),
            BackendKind::LmStudio,
            "m-json",
            (1.0, 1.0),
        )
        .await;
    let p = pool_id_of(&h, &b).await;
    let state = h.state(PolicyPreset::PreferLocal);
    let target = resolve_serve_target(&state, &p).await.unwrap();

    for body in [
        &b"not json"[..],
        b"[]",
        b"1",
        b"\"x\"",
        b"true",
        b"null",
        b"[{\"model\":\"m-json\"}]",
    ] {
        let got = serve_target(
            &state,
            &target,
            ApiFlavor::OpenAiCompatible,
            false,
            &HeaderMap::new(),
            axum::body::Bytes::copy_from_slice(body),
            &ParseGate::default(),
        )
        .await;
        assert!(
            matches!(got, Err(ServeError::MalformedBody)),
            "body {:?} must be refused as malformed, got {:?}",
            String::from_utf8_lossy(body),
            got.map(|r| r.status)
        );
        assert!(
            server.received_requests().await.unwrap().is_empty(),
            "body {:?} reached the backend",
            String::from_utf8_lossy(body)
        );
        assert_eq!(h.router_state.in_flight(&b), 0);
    }
}

/// The peer's twin of `dispatch_wiremock.rs`'s
/// `a_raw_value_nesting_body_is_a_400_not_a_stack_overflow`: the mesh plane
/// hands `serve_target` a peer's body verbatim, and its check is the same one.
/// When it was a parse into a `serde_json::Value`, up to serde_json 1.0.156, the
/// advisory's body (RUSTSEC-2026-0650) overflowed the worker's stack there and
/// aborted proxd; now it is refused as malformed before any backend contact.
///
/// `multi_thread` puts the parse on a tokio worker, as in proxd, which builds
/// its runtime with the default worker stack.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_raw_value_nesting_peer_body_is_malformed_not_a_stack_overflow() {
    let h = Harness::new().await;
    let server = mock_backend().await;
    let b = h
        .register_backend(
            &format!("{}/v1", server.uri()),
            BackendKind::LmStudio,
            "m-json",
            (1.0, 1.0),
        )
        .await;
    let p = pool_id_of(&h, &b).await;
    let state = h.state(PolicyPreset::PreferLocal);
    let target = resolve_serve_target(&state, &p).await.unwrap();

    let body = format!(r#"{{"model":"m-json","junk":{}}}"#, raw_value_nested(150));
    let got = tokio::spawn(async move {
        serve_target(
            &state,
            &target,
            ApiFlavor::OpenAiCompatible,
            false,
            &HeaderMap::new(),
            axum::body::Bytes::from(body),
            &ParseGate::default(),
        )
        .await
    })
    .await
    .unwrap();
    assert!(
        matches!(got, Err(ServeError::MalformedBody)),
        "the nested body must be refused as malformed, got {:?}",
        got.map(|r| r.status)
    );
    assert!(server.received_requests().await.unwrap().is_empty());
    assert_eq!(h.router_state.in_flight(&b), 0);
}

/// The bodies that a parse into a `serde_json::Value` refused and a read of the
/// top level alone would pass on: refused as before, on the peer's path and on
/// the local one, and the backend never sees them.
#[tokio::test]
async fn a_body_that_only_a_full_read_refuses_is_refused_on_both_paths() {
    let h = Harness::new().await;
    let server = mock_backend().await;
    let b = h
        .register_backend(
            &format!("{}/v1", server.uri()),
            BackendKind::LmStudio,
            "m-json",
            (1.0, 1.0),
        )
        .await;
    let p = pool_id_of(&h, &b).await;
    let state = h.state(PolicyPreset::PreferLocal);
    let target = resolve_serve_target(&state, &p).await.unwrap();
    let (base, shutdown, handle) = serve(state.clone()).await;
    let client = reqwest::Client::new();

    let nested = |depth: usize| format!("{}{}", "[".repeat(depth), "]".repeat(depth));
    let half_a_pair = format!(r#""{}ud800""#, 0x5c as char);
    // The body's own object is the first level.
    for (junk, passes) in [
        (nested(126), true),
        (nested(127), false),
        (nested(128), false),
        (half_a_pair, false),
        ("1e999".to_string(), false),
    ] {
        let before = server.received_requests().await.unwrap().len();
        let body = format!(r#"{{"model":"m-json","junk":{junk}}}"#);
        let peer = serve_target(
            &state,
            &target,
            ApiFlavor::OpenAiCompatible,
            false,
            &HeaderMap::new(),
            axum::body::Bytes::from(body.clone()),
            &ParseGate::default(),
        )
        .await;
        let local = client
            .post(format!("{base}/v1/chat/completions"))
            .header(header::CONTENT_TYPE, "application/json")
            .body(body)
            .send()
            .await
            .unwrap();
        let sent = server.received_requests().await.unwrap().len() - before;
        if passes {
            assert_eq!(peer.unwrap().status, 200, "{junk}");
            assert_eq!(local.status().as_u16(), 200, "{junk}");
            assert_eq!(sent, 2, "{junk}");
        } else {
            assert!(matches!(peer, Err(ServeError::MalformedBody)), "{junk}");
            assert_eq!(local.status().as_u16(), 400, "{junk}");
            assert_eq!(sent, 0, "{junk} reached the backend");
        }
        assert_eq!(h.router_state.in_flight(&b), 0);
    }
    shutdown.cancel();
    handle.await.unwrap().unwrap();
}

/// Below the top level the backend reads the bytes that the client sent, on both
/// paths: spacing, order, a key that stands twice, every digit of a number.
#[tokio::test]
async fn nested_values_reach_the_backend_as_they_were_sent() {
    let h = Harness::new().await;
    let server = mock_backend().await;
    let b = h
        .register_backend(
            &format!("{}/v1", server.uri()),
            BackendKind::LmStudio,
            "m-json",
            (1.0, 1.0),
        )
        .await;
    let p = pool_id_of(&h, &b).await;
    let state = h.state(PolicyPreset::PreferLocal);
    let target = resolve_serve_target(&state, &p).await.unwrap();
    let (base, shutdown, handle) = serve(state.clone()).await;

    let nested = r#"[ {"z": 1, "a":0.12345678901234567890123, "a" : 1E2} ]"#;
    let body = format!(r#"{{"model":"m-json", "messages": {nested}}}"#);
    let wanted = format!(r#"{{"messages":{nested},"model":"m-json"}}"#);
    serve_target(
        &state,
        &target,
        ApiFlavor::OpenAiCompatible,
        false,
        &HeaderMap::new(),
        axum::body::Bytes::from(body.clone()),
        &ParseGate::default(),
    )
    .await
    .unwrap();
    reqwest::Client::new()
        .post(format!("{base}/v1/chat/completions"))
        .header(header::CONTENT_TYPE, "application/json")
        .body(body)
        .send()
        .await
        .unwrap();
    let seen = server.received_requests().await.unwrap();
    assert_eq!(seen.len(), 2);
    for request in seen {
        assert_eq!(String::from_utf8(request.body).unwrap(), wanted);
        assert_eq!(request.headers[header::CONTENT_TYPE], "application/json");
    }
    shutdown.cancel();
    handle.await.unwrap().unwrap();
}

#[tokio::test]
async fn serve_core_restrips_peer_auth_and_rewrites_model() {
    let h = Harness::new().await;
    let server = mock_backend().await;
    let b = h
        .register_backend(
            &format!("{}/v1", server.uri()),
            BackendKind::LmStudio,
            "the-real-variant",
            (1.0, 1.0),
        )
        .await;
    let p = pool_id_of(&h, &b).await;
    let state = h.state(PolicyPreset::PreferLocal);
    let target = resolve_serve_target(&state, &p).await.unwrap();

    // The mesh path never crossed the axum ingress strip — the serve-core
    // re-strip is the ONLY thing between a hostile peer's headers and the
    // backend.
    let reply = serve_target(
        &state,
        &target,
        ApiFlavor::OpenAiCompatible,
        false,
        &peer_headers(),
        body_bytes("whatever-the-peer-sent", false),
        &ParseGate::default(),
    )
    .await
    .unwrap();
    assert_eq!(reply.status, 200);

    let reqs = server.received_requests().await.unwrap();
    assert_eq!(reqs.len(), 1);
    let req = &reqs[0];
    assert!(
        req.headers.get(header::AUTHORIZATION).is_none(),
        "peer authorization must die at the re-strip"
    );
    assert!(
        req.headers.get("x-api-key").is_none(),
        "peer x-api-key must die at the re-strip"
    );
    assert_eq!(
        req.headers.get("x-custom-echo").unwrap(),
        "survives",
        "non-auth headers forward verbatim"
    );

    // The ONE model rewrite happened here, on the serving seat; every other
    // body field is verbatim.
    let sent: serde_json::Value = serde_json::from_slice(&req.body).unwrap();
    assert_eq!(sent["model"], "the-real-variant");
    assert_eq!(sent["custom_field"], 42);
    assert_eq!(sent["messages"][0]["content"], "hi");
    assert_eq!(h.router_state.in_flight(&b), 0, "guard balanced");
}

#[tokio::test]
async fn consumer_discriminant_threads_to_credential_resolved() {
    let h = Harness::new().await;
    let server = mock_backend().await;

    // Two keyed backends with two distinct credentials — the resolver cache
    // is per-credential, so each serve is a real store egress and audits.
    let cred_mesh = h.enroll_test_credential(b"sk-mesh-secret").await;
    let cred_local = h.enroll_test_credential(b"sk-local-secret").await;
    let b_mesh = h
        .register_backend_custom(
            &format!("{}/v1", server.uri()),
            BackendKind::LmStudio,
            "m-mesh-keyed",
            (1.0, 1.0),
            Residency::Resident,
            4,
            SovereigntyClass::Local,
            Some(cred_mesh),
        )
        .await;
    let b_local = h
        .register_backend_custom(
            &format!("{}/local/v1", server.uri()),
            BackendKind::LmStudio,
            "m-local-keyed",
            (1.0, 1.0),
            Residency::Resident,
            4,
            SovereigntyClass::Local,
            Some(cred_local),
        )
        .await;
    let state = h.state(PolicyPreset::PreferLocal);

    // The mesh door names its own consumer: a caller cannot relabel the row.
    let p = pool_id_of(&h, &b_mesh).await;
    let target = resolve_serve_target(&state, &p).await.unwrap();
    let reply = serve_target(
        &state,
        &target,
        ApiFlavor::OpenAiCompatible,
        false,
        &HeaderMap::new(),
        body_bytes("m-mesh-keyed", false),
        &ParseGate::default(),
    )
    .await
    .unwrap();
    assert_eq!(reply.status, 200);
    // The other consumer is the axum path's, through its real door.
    let (status, _) = post_once(state, "/v1/chat/completions", "m-local-keyed").await;
    assert_eq!(status, 200);

    // Decode every credential.resolved payload: one per consumer, each
    // carrying its own backend id as context.
    use prost::Message;
    let mut seen: Vec<(String, String)> = h
        .audit
        .query(proxenos_audit::AuditQuery {
            event_kind: Some("credential.resolved".to_string()),
            ..Default::default()
        })
        .await
        .unwrap()
        .into_iter()
        .map(|e| {
            let p = proxenos_proto::audit::CredentialResolvedPayload::decode(e.payload.as_slice())
                .unwrap();
            (p.consumer, p.context)
        })
        .collect();
    seen.sort();
    assert_eq!(
        seen,
        vec![
            ("endpoint_dispatch".to_string(), b_local.0.to_string()),
            ("mesh_dispatch".to_string(), b_mesh.0.to_string()),
        ]
    );
}

#[tokio::test]
async fn cold_pool_serves_through_ensure_loaded() {
    use proxenos_backends::{AdapterError, BackendAdapter, ProbeResult};
    use proxenos_credentials::Secret;

    /// Records `ensure_loaded` calls (the serve-through-load arm's witness).
    struct RecordingAdapter {
        loaded: Arc<Mutex<Vec<String>>>,
    }

    #[async_trait::async_trait]
    impl BackendAdapter for RecordingAdapter {
        fn kind(&self) -> BackendKind {
            BackendKind::LmStudio
        }

        async fn probe(
            &self,
            _endpoint_url: &str,
            _credential: Option<&Secret>,
        ) -> Result<ProbeResult, AdapterError> {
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

    let h = Harness::new().await;
    let server = mock_backend().await;
    let b = h
        .register_backend_custom(
            &format!("{}/v1", server.uri()),
            BackendKind::LmStudio,
            "m-cold",
            (1.0, 1.0),
            Residency::Evictable,
            4,
            SovereigntyClass::Local,
            None,
        )
        .await;
    let p = pool_id_of(&h, &b).await;
    let loaded = Arc::new(Mutex::new(Vec::new()));
    let adapters: Arc<[Box<dyn BackendAdapter>]> = Arc::from(vec![Box::new(RecordingAdapter {
        loaded: loaded.clone(),
    })
        as Box<dyn BackendAdapter>]);
    let state = h.state_with_adapters(PolicyPreset::PreferLocal, adapters);

    let target = resolve_serve_target(&state, &p).await.unwrap();
    let reply = serve_target(
        &state,
        &target,
        ApiFlavor::OpenAiCompatible,
        false,
        &HeaderMap::new(),
        body_bytes("m-cold", false),
        &ParseGate::default(),
    )
    .await
    .unwrap();

    // Cold is never a reject: the request served THROUGH the load.
    assert_eq!(reply.status, 200);
    assert_eq!(loaded.lock().unwrap().as_slice(), ["m-cold".to_string()]);
}

/// A cold model's load can take minutes, and a request that waits for it has the
/// backend's place already: at a budget of 1 the next one is told so at once. The
/// place is free again however the first one ends.
#[tokio::test]
async fn one_place_is_taken_once_while_a_model_loads() {
    use proxenos_backends::{AdapterError, BackendAdapter, ProbeResult};
    use proxenos_credentials::Secret;

    /// Loads for as long as nobody says how the load ended.
    struct SlowAdapter(tokio::sync::Mutex<tokio::sync::mpsc::Receiver<bool>>);

    #[async_trait::async_trait]
    impl BackendAdapter for SlowAdapter {
        fn kind(&self) -> BackendKind {
            BackendKind::LmStudio
        }

        async fn probe(
            &self,
            _endpoint_url: &str,
            _credential: Option<&Secret>,
        ) -> Result<ProbeResult, AdapterError> {
            unreachable!("nobody probes here")
        }

        async fn ensure_loaded(
            &self,
            _endpoint_url: &str,
            _credential: Option<&Secret>,
            _model_variant_id: &str,
        ) -> Result<(), AdapterError> {
            match self.0.lock().await.recv().await {
                Some(true) => Ok(()),
                _ => Err(AdapterError::ClientInit("the load failed".to_string())),
            }
        }
    }

    let h = Harness::new().await;
    let server = mock_backend().await;
    let b = h
        .register_backend_custom(
            &format!("{}/v1", server.uri()),
            BackendKind::LmStudio,
            "m-cold",
            (1.0, 1.0),
            Residency::Evictable,
            1,
            SovereigntyClass::Local,
            None,
        )
        .await;
    let p = pool_id_of(&h, &b).await;
    let (load_ends, loads) = tokio::sync::mpsc::channel(1);
    let adapter = SlowAdapter(tokio::sync::Mutex::new(loads));
    let adapters = Arc::from(vec![Box::new(adapter) as Box<dyn BackendAdapter>]);
    let state = h.state_with_adapters(PolicyPreset::PreferLocal, adapters);
    let target = resolve_serve_target(&state, &p).await.unwrap();
    let (gate, headers) = (ParseGate::default(), HeaderMap::new());
    let serve = || {
        let body = body_bytes("m-cold", false);
        let flavor = ApiFlavor::OpenAiCompatible;
        serve_target(&state, &target, flavor, false, &headers, body, &gate)
    };

    // A load that fails is no refusal: the request goes to the backend anyway.
    for end in [Some(true), Some(false), None] {
        let mut first = Box::pin(serve());
        assert!(first.as_mut().now_or_never().is_none(), "it loads");
        assert_eq!(h.router_state.in_flight(&b), 1);
        assert!(matches!(serve().await, Err(ServeError::Saturated)));
        assert_eq!(h.router_state.in_flight(&b), 1);
        match end {
            Some(loaded) => {
                load_ends.send(loaded).await.unwrap();
                assert_eq!(first.await.unwrap().status, 200);
            }
            // The peer has gone.
            None => drop(first),
        }
        assert_eq!(h.router_state.in_flight(&b), 0);
    }
    assert_eq!(server.received_requests().await.unwrap().len(), 2);
}

#[tokio::test]
async fn connect_failure_is_failover_eligible_and_balances() {
    let h = Harness::new().await;
    let b = h
        .register_backend(
            "http://127.0.0.1:1/v1",
            BackendKind::LmStudio,
            "m-conn",
            (1.0, 1.0),
        )
        .await;
    let p = pool_id_of(&h, &b).await;
    let state = h.state(PolicyPreset::PreferLocal);
    let target = resolve_serve_target(&state, &p).await.unwrap();
    let got = serve_target(
        &state,
        &target,
        ApiFlavor::OpenAiCompatible,
        false,
        &HeaderMap::new(),
        body_bytes("m-conn", false),
        &ParseGate::default(),
    )
    .await;
    let Err(e) = got else {
        panic!("dead backend must fail")
    };
    assert!(matches!(e, ServeError::ConnectFailed(_)));
    assert!(e.failover_eligible());
    assert!(!e.audit_as_denied());
    assert_eq!(h.router_state.in_flight(&b), 0, "guard dropped on the miss");
}

#[tokio::test]
async fn streamed_reply_drop_balances_the_counter() {
    let h = Harness::new().await;
    let (url, observed_close, _task) = spawn_hold_open_backend().await;
    let b = h
        .register_backend(&url, BackendKind::LmStudio, "m-stream", (1.0, 1.0))
        .await;
    let p = pool_id_of(&h, &b).await;
    let state = h.state(PolicyPreset::PreferLocal);
    let target = resolve_serve_target(&state, &p).await.unwrap();
    let reply = serve_target(
        &state,
        &target,
        ApiFlavor::OpenAiCompatible,
        true,
        &HeaderMap::new(),
        body_bytes("m-stream", true),
        &ParseGate::default(),
    )
    .await
    .unwrap();
    let ServeBody::Streamed(mut s) = reply.body else {
        panic!("stream=true must yield a streamed body")
    };
    // First chunk arrives; the flight is up.
    let first = s.next().await.unwrap().unwrap();
    assert!(!first.is_empty());
    assert_eq!(h.router_state.in_flight(&b), 1);
    // The consumer walks away mid-body: the guard must drop and the upstream
    // must observe the abort.
    drop(s);
    for _ in 0..100 {
        if h.router_state.in_flight(&b) == 0
            && observed_close.load(std::sync::atomic::Ordering::SeqCst)
        {
            return;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    panic!(
        "counter/upstream not drained: in_flight={} closed={}",
        h.router_state.in_flight(&b),
        observed_close.load(std::sync::atomic::Ordering::SeqCst)
    );
}

// =============================================================================
// The remote divert (forward_chain → MeshInferenceDialer), via the HTTP path
// =============================================================================

/// What the fake dialer records about the one request it saw.
struct Recorded {
    peer_device_uuid: String,
    pool_id: PoolId,
    model_variant_id: String,
    stream: bool,
    headers: HeaderMap,
    body: axum::body::Bytes,
    /// The requester's in-flight count for the remote backend, read INSIDE
    /// the dial — proves the guard was entered before the dial.
    in_flight_at_dial: u32,
}

enum DialBehavior {
    /// Respond 200 with these body chunks.
    Ok(Vec<Result<&'static [u8], &'static str>>),
    Refuse(&'static str),
}

struct FakeDialer {
    behavior: DialBehavior,
    recorded: Mutex<Option<Recorded>>,
    router_state: Arc<proxenos_routing::RouterState>,
    remote_backend: BackendInstanceId,
    dials: AtomicU32,
}

#[async_trait::async_trait]
impl MeshInferenceDialer for FakeDialer {
    async fn dial_inference(
        &self,
        request: MeshInferenceRequest,
    ) -> Result<MeshInferenceResponse, MeshDialError> {
        self.dials.fetch_add(1, Ordering::SeqCst);
        *self.recorded.lock().unwrap() = Some(Recorded {
            peer_device_uuid: request.peer_device_uuid,
            pool_id: request.pool_id,
            model_variant_id: request.model_variant_id,
            stream: request.stream,
            headers: request.headers,
            body: request.body,
            in_flight_at_dial: self.router_state.in_flight(&self.remote_backend),
        });
        match &self.behavior {
            DialBehavior::Refuse(reason) => Err(MeshDialError::Refused(reason.to_string())),
            DialBehavior::Ok(chunks) => {
                let items: Vec<Result<axum::body::Bytes, ByteStreamError>> = chunks
                    .iter()
                    .map(|c| match c {
                        Ok(bytes) => Ok(axum::body::Bytes::from_static(bytes)),
                        Err(msg) => Err(Box::<dyn std::error::Error + Send + Sync>::from(
                            msg.to_string(),
                        )),
                    })
                    .collect();
                let mut headers = HeaderMap::new();
                headers.insert(header::CONTENT_TYPE, "application/json".parse().unwrap());
                let body: BoxStream<'static, Result<axum::body::Bytes, ByteStreamError>> =
                    stream::iter(items).boxed();
                Ok(MeshInferenceResponse {
                    status: 200,
                    headers,
                    body,
                })
            }
        }
    }
}

/// A dialer that answers 200 and then emits `count` chunks of `chunk_bytes`
/// each — a peer that keeps writing. The chunks are refcount clones of one
/// buffer, so driving past the cap costs one allocation, not the full volume.
struct FloodDialer {
    chunk_bytes: usize,
    count: usize,
}

#[async_trait::async_trait]
impl MeshInferenceDialer for FloodDialer {
    async fn dial_inference(
        &self,
        _request: MeshInferenceRequest,
    ) -> Result<MeshInferenceResponse, MeshDialError> {
        let chunk = axum::body::Bytes::from(vec![b'x'; self.chunk_bytes]);
        let items: Vec<Result<axum::body::Bytes, ByteStreamError>> =
            (0..self.count).map(|_| Ok(chunk.clone())).collect();
        let mut headers = HeaderMap::new();
        headers.insert(header::CONTENT_TYPE, "application/json".parse().unwrap());
        Ok(MeshInferenceResponse {
            status: 200,
            headers,
            body: stream::iter(items).boxed(),
        })
    }
}

const ODIN_UUID: &str = "0d3f-odin-device-uuid";

/// Repo-correctness hardening R8: the requester-side buffer for a mesh peer's
/// NON-STREAMED response had no cumulative bound at all. The only limit on the
/// path was `coord::MAX_FRAME_LEN` (4 MiB) PER FRAME, and
/// `MAX_REQUEST_BODY_BYTES` guarded the serving side's REQUEST direction only —
/// so an admitted seat that kept emitting `InfChunk`s grew `collected` on the
/// requester until it ran out of memory. The bytes are peer-controlled: they
/// arrive over `proxenos/inference/1` from the serving seat.
///
/// The refusal is the same 502 the mid-buffer error arm returns — the response
/// began, so it is never failed over (decision 6).
#[tokio::test]
async fn a_remote_response_past_the_cap_is_a_502_not_an_unbounded_buffer() {
    let h = Harness::new().await;
    let remote_bid = bid(9);
    let remote_pid = pid(9);
    let fleet = remote_fleet(
        ODIN_UUID,
        "odin",
        remote_bid,
        &[(remote_pid, "odin-flood-model", (0.0, 0.0))],
    );
    // 1 MiB chunks, enough of them to pass the 64 MiB cap.
    let dialer = Arc::new(FloodDialer {
        chunk_bytes: 1024 * 1024,
        count: (proxenos_types::MAX_REQUEST_BODY_BYTES / (1024 * 1024)) + 4,
    });
    let mut state = h.state(PolicyPreset::PreferLocal);
    state.fleet_view = Some(fleet);
    state = state.with_mesh_dialer(dialer);

    let (base, shutdown, _h1) = serve(state).await;
    let resp = reqwest::Client::new()
        .post(format!("{base}/v1/chat/completions"))
        .body(body_bytes("odin-flood-model", false))
        .send()
        .await
        .unwrap();
    assert_eq!(
        resp.status().as_u16(),
        502,
        "an over-cap remote response is refused, not buffered"
    );
    let body: serde_json::Value = resp.json().await.unwrap();
    assert!(
        body["error"]["message"]
            .as_str()
            .unwrap()
            .contains("exceeded the maximum size"),
        "the 502 names the cause: {body}"
    );
    // The in-flight guard still balanced on the refusal path.
    assert_eq!(h.router_state.in_flight(&remote_bid), 0);

    shutdown.cancel();
}

/// Repo-correctness hardening R12: `build_snapshot` computed `unique_models`
/// from the LOCAL pool list and populated `class_overrides` BEFORE
/// `merge_fleet` appended the peers' pools. The engine then looks the override
/// up by `pool.model_variant_id`, so a model that exists ONLY on a peer never
/// had an entry.
///
/// The impact is total rather than partial: `derive.rs:31-35` documents that
/// `total_params` is `None` for every current adapter — "real classification
/// flows through the override table" — and `evaluate_pool`'s
/// `AliasTarget::Class(floor)` arm returns `Err(FilterStage::TargetMatch)` on
/// `None` UNCONDITIONALLY. So the four seeded class aliases
/// (`proxenos/small|mid|large|frontier`) could never select a fleet pool. A
/// hard filter, not a scoring nuance.
///
/// This drives the real `build_snapshot` through the router, which is the
/// point: `remote_table.rs::any_and_class_targets_admit_remote_pools_floor_unchanged`
/// asserts the same admission but injects the override straight into the
/// snapshot via `SnapshotBuilder::class(..)`, bypassing the builder where the
/// defect lives — it MASKS R12 rather than pinning it.
#[tokio::test]
async fn a_class_floor_alias_selects_a_remote_only_model_via_its_override() {
    let h = Harness::new().await;
    let remote_bid = bid(7);
    let remote_pid = pid(7);
    let fleet = remote_fleet(
        ODIN_UUID,
        "odin",
        remote_bid,
        &[(remote_pid, "odin-only-model", (0.0, 0.0))],
    );
    // The operator classifies the peer's model. The fixture's 8B `total_params`
    // would otherwise derive `Mid`, which does not clear a Frontier floor.
    h.pools
        .set_class_override(
            "odin-only-model",
            Some(proxenos_pools::CapabilityClass::Frontier),
            h.actor,
        )
        .await
        .unwrap();
    // A class-FLOOR alias, the shape of the four seeded `proxenos/*` aliases.
    use proxenos_routing::RouteAliasRegistry as _;
    h.aliases
        .set_alias(
            proxenos_routing::RouteAlias {
                name: "frontier-alias".to_string(),
                target: proxenos_routing::AliasTarget::Class(
                    proxenos_pools::CapabilityClass::Frontier,
                ),
                policy: None,
                allow_hosted: false,
            },
            h.actor,
        )
        .await
        .unwrap();

    let dialer = Arc::new(FakeDialer {
        behavior: DialBehavior::Ok(vec![Ok(br#"{"ok":"remote"}"#)]),
        recorded: Mutex::new(None),
        router_state: h.router_state.clone(),
        remote_backend: remote_bid,
        dials: AtomicU32::new(0),
    });
    let mut state = h.state(PolicyPreset::PreferLocal);
    state.fleet_view = Some(fleet);
    state = state.with_mesh_dialer(dialer.clone());

    let (base, shutdown, _h1) = serve(state).await;
    let resp = reqwest::Client::new()
        .post(format!("{base}/v1/chat/completions"))
        .body(body_bytes("frontier-alias", false))
        .send()
        .await
        .unwrap();
    assert_eq!(
        resp.status().as_u16(),
        200,
        "the class floor must admit the remote-only model the operator classified"
    );
    let rec = dialer
        .recorded
        .lock()
        .unwrap()
        .take()
        .expect("the remote candidate was dialed");
    assert_eq!(rec.model_variant_id, "odin-only-model");

    shutdown.cancel();
}

#[tokio::test]
async fn divert_forwards_verbatim_and_relays_the_reply() {
    let h = Harness::new().await;
    let remote_bid = bid(2);
    let remote_pid = pid(2);
    let fleet = remote_fleet(
        ODIN_UUID,
        "odin",
        remote_bid,
        &[(remote_pid, "odin-only-model", (0.0, 0.0))],
    );
    let dialer = Arc::new(FakeDialer {
        behavior: DialBehavior::Ok(vec![Ok(br#"{"ok":"remote"}"#)]),
        recorded: Mutex::new(None),
        router_state: h.router_state.clone(),
        remote_backend: remote_bid,
        dials: AtomicU32::new(0),
    });
    let mut state = h.state(PolicyPreset::PreferLocal);
    state.fleet_view = Some(fleet);
    state = state.with_mesh_dialer(dialer.clone());

    let (base, shutdown, _h1) = serve(state).await;
    let sent = body_bytes("odin-only-model", false);
    let client = reqwest::Client::new();
    let resp = client
        .post(format!("{base}/v1/chat/completions"))
        .header(header::AUTHORIZATION, "Bearer client-key")
        .header("x-custom-echo", "survives")
        .body(sent.clone())
        .send()
        .await
        .unwrap();
    assert_eq!(resp.status().as_u16(), 200);
    let body = resp.bytes().await.unwrap();
    assert_eq!(&body[..], br#"{"ok":"remote"}"#);

    let rec = dialer.recorded.lock().unwrap().take().unwrap();
    // VERBATIM: the exact client bytes, no requester-side rewrite.
    assert_eq!(rec.body, sent);
    // Post-strip: client auth died at ingress; survivors forward.
    assert!(rec.headers.get(header::AUTHORIZATION).is_none());
    assert_eq!(rec.headers.get("x-custom-echo").unwrap(), "survives");
    // Threading: the origin's device UUID + the remote pool identity + the
    // grant-mint input.
    assert_eq!(rec.peer_device_uuid, ODIN_UUID);
    assert_eq!(rec.pool_id, remote_pid);
    assert_eq!(rec.model_variant_id, "odin-only-model");
    assert!(!rec.stream);
    // The advisory self-throttle: the flight was counted under the REMOTE
    // BackendInstanceId before the dial...
    assert_eq!(rec.in_flight_at_dial, 1);
    // ...and balanced once the buffered reply was consumed.
    assert_eq!(h.router_state.in_flight(&remote_bid), 0);

    shutdown.cancel();
}

#[tokio::test]
async fn divert_refusal_walks_the_chain_to_a_local_candidate() {
    let h = Harness::new().await;
    let server = mock_backend().await;
    // Local candidate is EXPENSIVE, remote is free ⇒ under PreferCheapest
    // the remote ranks first, so the refusal→walk-on is observable.
    let local_b = h
        .register_backend(
            &format!("{}/v1", server.uri()),
            BackendKind::LmStudio,
            "shared-model",
            (9.0, 9.0),
        )
        .await;
    let remote_bid = bid(3);
    let fleet = remote_fleet(
        ODIN_UUID,
        "odin",
        remote_bid,
        &[(pid(3), "shared-model", (0.0, 0.0))],
    );
    let dialer = Arc::new(FakeDialer {
        behavior: DialBehavior::Refuse("saturated"),
        recorded: Mutex::new(None),
        router_state: h.router_state.clone(),
        remote_backend: remote_bid,
        dials: AtomicU32::new(0),
    });
    let mut state = h.state(PolicyPreset::PreferCheapest);
    state.fleet_view = Some(fleet);
    state = state.with_mesh_dialer(dialer.clone());

    let (base, shutdown, _h1) = serve(state).await;
    let resp = reqwest::Client::new()
        .post(format!("{base}/v1/chat/completions"))
        .body(body_bytes("shared-model", false))
        .send()
        .await
        .unwrap();
    // The refusal was before-first-byte: the chain walked on to the local
    // candidate and the client never saw the miss.
    assert_eq!(resp.status().as_u16(), 200);
    assert_eq!(dialer.dials.load(Ordering::SeqCst), 1);
    assert_eq!(server.received_requests().await.unwrap().len(), 1);
    // Both guards balanced: the remote miss dropped at the walk, the local
    // serve at response completion.
    assert_eq!(h.router_state.in_flight(&remote_bid), 0);
    assert_eq!(h.router_state.in_flight(&local_b), 0);

    shutdown.cancel();
}

#[tokio::test]
async fn dialer_none_makes_the_remote_arm_structurally_dead() {
    let h = Harness::new().await;
    let remote_bid = bid(4);
    let fleet = remote_fleet(
        ODIN_UUID,
        "odin",
        remote_bid,
        &[(pid(4), "odin-only-model", (0.0, 0.0))],
    );
    // fleet_view set but NO dialer: the remote candidate is skipped like a
    // local candidate whose backend vanished — the chain exhausts.
    let mut state = h.state(PolicyPreset::PreferLocal);
    state.fleet_view = Some(fleet);

    let (base, shutdown, _h1) = serve(state).await;
    let resp = reqwest::Client::new()
        .post(format!("{base}/v1/chat/completions"))
        .body(body_bytes("odin-only-model", false))
        .send()
        .await
        .unwrap();
    assert_eq!(resp.status().as_u16(), 502);
    assert_eq!(h.router_state.in_flight(&remote_bid), 0);

    shutdown.cancel();
}

/// A model served ONLY by a peer that has gone (a laptop seat asleep, a box
/// offline) is a retryable 503 naming the peer — never the "no eligible pool"
/// 404, which reads as a pool-config fault and which clients never retry. The
/// same fleet PRESENT dials and serves (the control): only presence differs.
#[tokio::test]
async fn a_model_only_on_a_gone_peer_is_a_503_naming_the_peer() {
    let h = Harness::new().await;
    let remote_bid = bid(6);
    let fleet = remote_fleet(
        ODIN_UUID,
        "odin",
        remote_bid,
        &[(pid(6), "odin-only-model", (0.0, 0.0))],
    );
    let dialer = Arc::new(FakeDialer {
        behavior: DialBehavior::Ok(vec![Ok(b"{\"ok\":true}")]),
        recorded: Mutex::new(None),
        router_state: h.router_state.clone(),
        remote_backend: remote_bid,
        dials: AtomicU32::new(0),
    });
    let mut state = h.state(PolicyPreset::PreferLocal);
    state.fleet_view = Some(fleet.clone());
    state = state.with_mesh_dialer(dialer.clone());
    let (base, shutdown, _h1) = serve(state).await;
    let client = reqwest::Client::new();

    // Control: present, it routes to the peer.
    let resp = client
        .post(format!("{base}/v1/chat/completions"))
        .body(body_bytes("odin-only-model", false))
        .send()
        .await
        .unwrap();
    assert_eq!(resp.status().as_u16(), 200);
    assert_eq!(dialer.dials.load(Ordering::SeqCst), 1);

    // The peer goes: its slice stays (never pruned) but is not present.
    fleet.sync_presence(&std::collections::HashMap::new());
    for (path, message_of) in [
        (
            "/v1/chat/completions",
            (|b: &serde_json::Value| b["error"]["message"].clone()) as fn(&_) -> _,
        ),
        ("/v1/messages", |b: &serde_json::Value| {
            assert_eq!(b["type"], "error");
            b["error"]["message"].clone()
        }),
    ] {
        let resp = client
            .post(format!("{base}{path}"))
            .body(body_bytes("odin-only-model", false))
            .send()
            .await
            .unwrap();
        assert_eq!(resp.status().as_u16(), 503, "{path}");
        let body: serde_json::Value = resp.json().await.unwrap();
        assert_eq!(body["error"]["type"], "api_error", "{path}");
        let message = message_of(&body);
        let message = message.as_str().unwrap();
        assert!(
            message.contains("`odin-only-model`") && message.contains("odin (0d3f-odi)"),
            "{path}: {message}"
        );
    }
    // Refused at routing: the gone peer was never dialed.
    assert_eq!(dialer.dials.load(Ordering::SeqCst), 1);
    assert_eq!(h.router_state.in_flight(&remote_bid), 0);

    shutdown.cancel();
}

#[tokio::test]
async fn remote_mid_buffer_death_is_the_same_502_never_a_retry() {
    let h = Harness::new().await;
    let remote_bid = bid(5);
    let fleet = remote_fleet(
        ODIN_UUID,
        "odin",
        remote_bid,
        &[(pid(5), "odin-only-model", (0.0, 0.0))],
    );
    let dialer = Arc::new(FakeDialer {
        // The response BEGAN (InfRespHeader equivalent) then died mid-body.
        behavior: DialBehavior::Ok(vec![Ok(b"{\"par"), Err("mesh stream truncated")]),
        recorded: Mutex::new(None),
        router_state: h.router_state.clone(),
        remote_backend: remote_bid,
        dials: AtomicU32::new(0),
    });
    let mut state = h.state(PolicyPreset::PreferLocal);
    state.fleet_view = Some(fleet);
    state = state.with_mesh_dialer(dialer.clone());

    let (base, shutdown, _h1) = serve(state).await;
    let resp = reqwest::Client::new()
        .post(format!("{base}/v1/chat/completions"))
        .body(body_bytes("odin-only-model", false))
        .send()
        .await
        .unwrap();
    // The buffered remote arm mirrors the local one: the began-response
    // death is a 502, never a second dial.
    assert_eq!(resp.status().as_u16(), 502);
    assert_eq!(dialer.dials.load(Ordering::SeqCst), 1);
    assert_eq!(h.router_state.in_flight(&remote_bid), 0);

    shutdown.cancel();
}

// =============================================================================
// /v1/models — the flag-gated fleet union (ADR 0018)
// =============================================================================

#[tokio::test]
async fn models_union_is_flag_gated_and_dedups_by_exact_string() {
    let h = Harness::new().await;
    h.register_backend(
        "http://127.0.0.1:1/v1",
        BackendKind::LmStudio,
        "shared-model",
        (1.0, 1.0),
    )
    .await;

    // Flag off (fleet_view None): local only — and byte-identical to a
    // present-but-empty fleet view.
    let (base_off, shutdown_off, _h1) = serve(h.state(PolicyPreset::PreferLocal)).await;
    let off = reqwest::get(format!("{base_off}/v1/models"))
        .await
        .unwrap()
        .bytes()
        .await
        .unwrap();
    shutdown_off.cancel();

    let mut empty_state = h.state(PolicyPreset::PreferLocal);
    empty_state.fleet_view = Some(Arc::new(FleetView::new(Duration::from_secs(30))));
    let (base_empty, shutdown_empty, _h2) = serve(empty_state).await;
    let empty = reqwest::get(format!("{base_empty}/v1/models"))
        .await
        .unwrap()
        .bytes()
        .await
        .unwrap();
    shutdown_empty.cancel();
    assert_eq!(off, empty, "an empty fleet view is byte-identical to none");

    // Flag on with a peer serving one shared + one exclusive model: the
    // union dedups the shared id (exact string) and appends the exclusive.
    let fleet = remote_fleet(
        ODIN_UUID,
        "odin",
        bid(6),
        &[
            (pid(6), "shared-model", (0.0, 0.0)),
            (pid(7), "odin-only-model", (0.0, 0.0)),
        ],
    );
    let mut on_state = h.state(PolicyPreset::PreferLocal);
    on_state.fleet_view = Some(fleet);
    let (base_on, shutdown_on, _h3) = serve(on_state).await;
    let on: serde_json::Value = reqwest::get(format!("{base_on}/v1/models"))
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    shutdown_on.cancel();
    let ids: Vec<&str> = on["data"]
        .as_array()
        .unwrap()
        .iter()
        .map(|m| m["id"].as_str().unwrap())
        .collect();
    assert_eq!(
        ids.iter().filter(|id| **id == "shared-model").count(),
        1,
        "exact-string dedup"
    );
    assert!(
        ids.contains(&"odin-only-model"),
        "the union lists the peer's exclusive model"
    );
}

// =============================================================================
// The hosted-egress grant gate (gortyn/1.1, ADR 0029)
// =============================================================================

/// An [`EgressAuthorizer`] with a fixed verdict that records what it was
/// asked. The endpoint crate must never need a signed grant set to test this
/// seam — if one is ever wanted here, the trait design is wrong.
struct FixedAuthorizer {
    verdict: EgressVerdict,
    seen: Mutex<Vec<EgressOp>>,
}

impl FixedAuthorizer {
    fn deny(reason: &str) -> Arc<Self> {
        Arc::new(Self {
            verdict: EgressVerdict::Deny {
                reason: reason.to_string(),
            },
            seen: Mutex::new(Vec::new()),
        })
    }

    fn allow() -> Arc<Self> {
        Arc::new(Self {
            verdict: EgressVerdict::Allow,
            seen: Mutex::new(Vec::new()),
        })
    }

    fn seen(&self) -> Vec<EgressOp> {
        self.seen.lock().unwrap().clone()
    }
}

#[async_trait::async_trait]
impl EgressAuthorizer for FixedAuthorizer {
    async fn authorize_egress(&self, op: &EgressOp) -> EgressVerdict {
        self.seen.lock().unwrap().push(op.clone());
        self.verdict.clone()
    }
}

/// One hosted backend serving `model` behind `hosted-alias`, the only widening
/// surface for a hosted candidate, for a request over the real axum path.
async fn register_hosted(
    h: &Harness,
    url: &str,
    model: &str,
    credential: Option<proxenos_types::CredentialId>,
) -> BackendInstanceId {
    let backend = h
        .register_backend_custom(
            url,
            BackendKind::Anthropic,
            model,
            (1.0, 1.0),
            Residency::Resident,
            4,
            SovereigntyClass::HostedTrusted,
            credential,
        )
        .await;
    h.set_model_alias_with_hosted("hosted-alias", model, true)
        .await;
    backend
}

/// POST one request naming `model` to `path` on the host listener: the path
/// production's endpoint arm takes. Returns the status and the body.
async fn post_once(state: EndpointState, path: &str, model: &str) -> (u16, String) {
    let (base, shutdown, handle) = serve(state).await;
    let resp = reqwest::Client::new()
        .post(format!("{base}{path}"))
        .json(&json!({"model": model, "messages": []}))
        .send()
        .await
        .unwrap();
    let status = resp.status().as_u16();
    let body = resp.text().await.unwrap();
    shutdown.cancel();
    let _ = handle.await;
    (status, body)
}

/// A hosted `ServeTarget` over `url` serving `model`, built by hand: the gate
/// lives in `serve_resolved`, and `resolve_serve_target` fast-rejects a hosted
/// pool `hosted_excluded` before it could ever get there.
async fn hosted_target(
    h: &Harness,
    url: &str,
    model: &str,
    credential: Option<proxenos_types::CredentialId>,
) -> proxenos_endpoint::ServeTarget {
    let backend = register_hosted(h, url, model, credential).await;
    let pool_id = pool_id_of(h, &backend).await;
    proxenos_endpoint::ServeTarget {
        pool: h.pools.get_pool(&pool_id).await.unwrap().unwrap(),
        backend: h.pools.get_backend(&backend).await.unwrap().unwrap(),
    }
}

/// The `[grants]`-absent line of the acceptance shape: with NO authorizer
/// installed, a hosted dispatch is handled exactly as it was before the plane
/// existed. The gate is dead by construction, not by a posture check.
#[tokio::test]
async fn hosted_dispatch_is_unchanged_without_an_egress_authorizer() {
    let h = Harness::new().await;
    let server = mock_backend().await;
    register_hosted(&h, &format!("{}/v1", server.uri()), "m-hosted", None).await;
    let state = h.state(PolicyPreset::PreferLocal);
    assert!(state.egress_authorizer.is_none());

    let (status, _) = post_once(state, "/v1/messages", "hosted-alias").await;
    assert_eq!(
        status, 200,
        "hosted dispatch serves with no authorizer installed"
    );
    assert_eq!(server.received_requests().await.unwrap().len(), 1);
}

/// The gate's POSITION: it refuses ahead of everything the attempt would
/// consume. The backend carries a real enrolled credential, so a gate placed
/// even one step lower — after the bind-time resolve — would produce a
/// `credential.resolved` audit row and a `CredentialUnavailable`-shaped
/// pipeline instead of a clean refusal.
#[tokio::test]
async fn an_egress_denial_refuses_before_the_credential_resolve() {
    let h = Harness::new().await;
    let server = mock_backend().await;
    let cred = h.enroll_test_credential(b"sk-hosted-secret").await;
    let backend = register_hosted(&h, &format!("{}/v1", server.uri()), "m-keyed", Some(cred)).await;
    let authorizer = FixedAuthorizer::deny("no_grant_set");
    let state = h
        .state(PolicyPreset::PreferLocal)
        .with_egress_authorizer(authorizer.clone() as Arc<dyn EgressAuthorizer>);

    let (status, body) = post_once(state, "/v1/messages", "hosted-alias").await;
    assert_eq!(
        status, 403,
        "the denying authorizer must refuse the attempt"
    );
    assert!(body.contains("no_grant_set"), "got {body}");

    assert_eq!(
        server.received_requests().await.unwrap().len(),
        0,
        "nothing was forwarded"
    );
    assert_eq!(
        h.router_state.in_flight(&backend),
        0,
        "the in-flight counter was never raised"
    );
    let resolved = h
        .audit
        .query(proxenos_audit::AuditQuery {
            event_kind: Some("credential.resolved".to_string()),
            ..Default::default()
        })
        .await
        .unwrap();
    assert!(
        resolved.is_empty(),
        "the gate must refuse ABOVE the bind-time credential resolve; saw {} \
         credential.resolved rows",
        resolved.len()
    );
}

/// The `EndpointDispatch` conjunct: a `MeshDispatch` serve is a PEER's
/// request, gated by the peer's own seat. Serving it under this seat's grants
/// would enforce one seat's authorization against another's spending.
#[tokio::test]
async fn the_egress_gate_is_endpoint_dispatch_only() {
    let h = Harness::new().await;
    let server = mock_backend().await;
    let target = hosted_target(&h, &format!("{}/v1", server.uri()), "m-mesh", None).await;
    let authorizer = FixedAuthorizer::deny("no_grant_set");
    let state = h
        .state(PolicyPreset::PreferLocal)
        .with_egress_authorizer(authorizer.clone() as Arc<dyn EgressAuthorizer>);

    let reply = serve_target(
        &state,
        &target,
        ApiFlavor::Anthropic,
        false,
        &HeaderMap::new(),
        body_bytes("m-mesh", false),
        &ParseGate::default(),
    )
    .await
    .expect("the mesh consumer is not gated by this seat's egress grants");
    assert_eq!(reply.status, 200);
    assert!(
        authorizer.seen().is_empty(),
        "the authorizer must not even be CONSULTED on the mesh path"
    );
}

/// The sovereignty conjunct: `inference-egress` is about OFF-BOX spending. A
/// seat armed with no egress grant must still serve from its own GPU.
#[tokio::test]
async fn the_egress_gate_skips_local_sovereignty() {
    let h = Harness::new().await;
    let server = mock_backend().await;
    h.register_backend(
        &format!("{}/v1", server.uri()),
        BackendKind::Mlx,
        "m-local",
        (0.0, 0.0),
    )
    .await;
    let authorizer = FixedAuthorizer::deny("no_grant_set");
    let state = h
        .state(PolicyPreset::PreferLocal)
        .with_egress_authorizer(authorizer.clone() as Arc<dyn EgressAuthorizer>);

    let (status, _) = post_once(state, "/v1/chat/completions", "m-local").await;
    assert_eq!(status, 200, "a local pool is not egress");
    assert!(
        authorizer.seen().is_empty(),
        "a Local-sovereignty candidate must not reach the authorizer"
    );
}

/// What the seam actually carries: the backend-kind discriminant, the
/// `endpoint_url` VERBATIM (the host derivation is the daemon's), the
/// RESOLVED pool model rather than the client's string, and the live-read
/// class label.
#[tokio::test]
async fn the_egress_op_describes_the_resolved_candidate() {
    let h = Harness::new().await;
    let server = mock_backend().await;
    let url = format!("{}/v1", server.uri());
    let backend = register_hosted(&h, &url, "claude-real-variant", None).await;
    // A class OVERRIDE (the live read the gate performs) — the fixture's
    // 8B `total_params` would otherwise derive `mid`.
    h.pools
        .set_class_override(
            "claude-real-variant",
            Some(proxenos_pools::CapabilityClass::Frontier),
            h.actor,
        )
        .await
        .unwrap();
    let authorizer = FixedAuthorizer::allow();
    let state = h
        .state(PolicyPreset::PreferLocal)
        .with_egress_authorizer(authorizer.clone() as Arc<dyn EgressAuthorizer>);

    // The CLIENT's model string is an alias name the rewrite replaces — the op
    // must describe the resolved pool, not this.
    let (status, _) = post_once(state, "/v1/messages", "hosted-alias").await;
    assert_eq!(
        status, 200,
        "the allowing authorizer lets the attempt through"
    );

    let seen = authorizer.seen();
    assert_eq!(seen.len(), 1, "one ask per attempt");
    let registered = h.pools.get_backend(&backend).await.unwrap().unwrap();
    assert_eq!(
        seen[0],
        EgressOp {
            requester: None,
            provider: "anthropic".to_string(),
            // Normalized at registration, then carried through untouched —
            // never a host, never a re-derived string.
            endpoint_url: registered.endpoint_url,
            model: "claude-real-variant".to_string(),
            request_class: Some("frontier".to_string()),
        }
    );
    assert!(
        seen[0].endpoint_url.contains(&url),
        "the seam carries the registered endpoint_url, not a derivation of it"
    );
}

/// An unclassified model yields `request_class: None` — which a
/// class-constrained grant refuses, fail-closed, daemon-side.
#[tokio::test]
async fn an_unclassified_model_carries_no_request_class() {
    let h = Harness::new().await;
    let server = mock_backend().await;
    let backend = register_hosted(&h, &format!("{}/v1", server.uri()), "m-unknown", None).await;
    // No override, no params — the "never upgraded from absent information"
    // arm of `derive_class`.
    let pool = h
        .pools
        .get_pool(&pool_id_of(&h, &backend).await)
        .await
        .unwrap()
        .unwrap();
    h.pools
        .upsert_pool_from_probe(ProbedPool {
            backend_instance: backend,
            model_variant_id: pool.model_variant_id,
            serving_variant: pool.serving_variant,
            model_facts: ModelFacts {
                total_params: None,
                ..pool.model_facts
            },
            acceleration: pool.acceleration,
            cost_vector: pool.cost_vector,
            residency: pool.residency,
            effective_throughput: pool.effective_throughput,
        })
        .await
        .unwrap();
    let authorizer = FixedAuthorizer::allow();
    let state = h
        .state(PolicyPreset::PreferLocal)
        .with_egress_authorizer(authorizer.clone() as Arc<dyn EgressAuthorizer>);

    let (status, _) = post_once(state, "/v1/messages", "hosted-alias").await;
    assert_eq!(status, 200);
    assert_eq!(authorizer.seen()[0].request_class, None);
}

/// A chain that exhausts on NOTHING BUT grant denials answers 403 naming the
/// reason — never the 502 "all candidate backends were unreachable" text,
/// which would send an operator to debug a network their seat never touched.
#[tokio::test]
async fn a_grant_denied_chain_exhausts_as_a_403_naming_the_reason() {
    let h = Harness::new().await;
    let server = mock_backend().await;
    h.register_backend_custom(
        &format!("{}/v1", server.uri()),
        BackendKind::Anthropic,
        "hosted-only-model",
        (1.0, 1.0),
        Residency::Resident,
        4,
        SovereigntyClass::HostedTrusted,
        None,
    )
    .await;
    // The alias is the ONLY widening surface for a hosted candidate.
    h.set_model_alias_with_hosted("hosted-alias", "hosted-only-model", true)
        .await;
    let state = h
        .state(PolicyPreset::PreferLocal)
        .with_egress_authorizer(
            FixedAuthorizer::deny("budget_exhausted") as Arc<dyn EgressAuthorizer>
        );
    let (base, shutdown, handle) = serve(state).await;

    let resp = reqwest::Client::new()
        .post(format!("{base}/v1/messages"))
        .json(&json!({"model": "hosted-alias", "messages": []}))
        .send()
        .await
        .unwrap();
    assert_eq!(resp.status().as_u16(), 403);
    let body: serde_json::Value = resp.json().await.unwrap();
    assert_eq!(body["error"]["type"], "permission_error");
    let message = body["error"]["message"].as_str().unwrap();
    assert!(
        message.contains("budget_exhausted"),
        "the 403 names the append-only denial reason; got {message:?}"
    );
    assert!(
        !message.contains("unreachable"),
        "a policy refusal must never render as a connectivity failure; got {message:?}"
    );
    assert_eq!(server.received_requests().await.unwrap().len(), 0);

    shutdown.cancel();
    let _ = handle.await;
}

/// The requester the axum path hands the authorizer is the INGRESS's: the
/// per-sandbox channel's sandbox, and none from the host listener, which
/// authenticates no caller BY DESIGN (future/0021). The daemon stamps it as the
/// verdict row's `actor_sandbox` (future/0150).
#[tokio::test]
async fn the_egress_op_carries_the_ingress_sandbox() {
    let h = Harness::new().await;
    let server = mock_backend().await;
    h.register_backend_custom(
        &format!("{}/v1", server.uri()),
        BackendKind::Anthropic,
        "hosted-model",
        (1.0, 1.0),
        Residency::Resident,
        4,
        SovereigntyClass::HostedTrusted,
        None,
    )
    .await;
    h.set_model_alias_with_hosted("hosted-alias", "hosted-model", true)
        .await;
    // A real sandboxes row: `route.decided`'s `actor_sandbox` has an FK to it.
    let sandbox = h.seed_sandbox().await;

    for (attribution, want) in [
        (Attribution::Sandbox(sandbox), Some(sandbox)),
        (Attribution::HostLoopback, None),
    ] {
        let authorizer = FixedAuthorizer::allow();
        let state = h
            .state(PolicyPreset::PreferLocal)
            .with_egress_authorizer(authorizer.clone() as Arc<dyn EgressAuthorizer>);
        let (base, shutdown, handle) = serve_as(state, attribution.clone()).await;
        let resp = reqwest::Client::new()
            .post(format!("{base}/v1/messages"))
            .json(&json!({"model": "hosted-alias", "messages": []}))
            .send()
            .await
            .unwrap();
        assert_eq!(resp.status().as_u16(), 200, "{attribution:?}");
        let seen = authorizer.seen();
        assert_eq!(seen.len(), 1, "one ask per attempt: {attribution:?}");
        assert_eq!(seen[0].requester, want, "{attribution:?}");
        shutdown.cancel();
        let _ = handle.await;
    }
}

/// The failover half: a denied HOSTED candidate walks the chain on, so a seat
/// granted local inference and not hosted still serves — from the local pool
/// ranked BELOW the hosted one.
#[tokio::test]
async fn a_denied_hosted_candidate_fails_over_to_a_local_one() {
    let h = Harness::new().await;
    let hosted = mock_backend().await;
    let local = mock_backend().await;
    // PreferCheapest + the cheaper cost ranks the hosted candidate FIRST.
    h.register_backend_custom(
        &format!("{}/v1", hosted.uri()),
        BackendKind::Anthropic,
        "shared-model",
        (0.0, 0.0),
        Residency::Resident,
        4,
        SovereigntyClass::HostedTrusted,
        None,
    )
    .await;
    h.register_backend(
        &format!("{}/v1", local.uri()),
        BackendKind::Mlx,
        "shared-model",
        (5.0, 5.0),
    )
    .await;
    h.set_model_alias_with_hosted("shared-alias", "shared-model", true)
        .await;
    let state = h
        .state(PolicyPreset::PreferCheapest)
        .with_egress_authorizer(
            FixedAuthorizer::deny("no_matching_grant") as Arc<dyn EgressAuthorizer>
        );
    let (base, shutdown, handle) = serve(state).await;

    let resp = reqwest::Client::new()
        .post(format!("{base}/v1/messages"))
        .json(&json!({"model": "shared-alias", "messages": []}))
        .send()
        .await
        .unwrap();
    assert_eq!(resp.status().as_u16(), 200, "served from the local pool");
    assert_eq!(
        hosted.received_requests().await.unwrap().len(),
        0,
        "the denied hosted candidate was never forwarded to"
    );
    assert_eq!(local.received_requests().await.unwrap().len(), 1);

    shutdown.cancel();
    let _ = handle.await;
}
