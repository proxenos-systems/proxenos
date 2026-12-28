// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! v1.0/7.4 per-sandbox channel ingress, hermetically: HTTP/1.1 driven over
//! in-memory duplex streams pushed through a [`ChannelListener`] — the exact
//! daemon-side serve path the sandbox backends feed — with
//! [`Attribution::Sandbox`] asserted end-to-end (`route.decided`
//! `requestor_context` = `sandbox:<id>`), and the sender-drop → graceful
//! drain shutdown contract pinned. The transport halves (UDS accept loop,
//! AVF vsock listener, the in-guest pump) are live-suite territory; this
//! pins everything daemon-side of the byte stream.

use crate::common::Harness;
use prost::Message;
use proxenos_audit::AuditQuery;
use proxenos_endpoint::{Attribution, ChannelListener, serve_connections};
use proxenos_pools::BackendKind;
use proxenos_routing::PolicyPreset;
use proxenos_types::SandboxId;
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncWriteExt, DuplexStream};
use tokio::sync::mpsc;
use tokio_util::sync::CancellationToken;
use uuid::Uuid;
use wiremock::matchers::{method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

/// Write one `Connection: close` HTTP/1.1 request over a raw duplex stream and
/// read the response to EOF. Returns (status line, body after the blank line).
async fn raw_http_roundtrip(
    mut stream: DuplexStream,
    request_line: &str,
    body: Option<&serde_json::Value>,
) -> (String, String) {
    let mut req = format!("{request_line}\r\nHost: proxenos-channel\r\nConnection: close\r\n");
    if let Some(b) = body {
        let bytes = serde_json::to_vec(b).unwrap();
        req.push_str(&format!(
            "Content-Type: application/json\r\nContent-Length: {}\r\n\r\n",
            bytes.len()
        ));
        let mut out = req.into_bytes();
        out.extend_from_slice(&bytes);
        stream.write_all(&out).await.unwrap();
    } else {
        req.push_str("\r\n");
        stream.write_all(req.as_bytes()).await.unwrap();
    }
    let mut raw = Vec::new();
    stream.read_to_end(&mut raw).await.unwrap();
    let text = String::from_utf8_lossy(&raw).into_owned();
    let status = text.lines().next().unwrap_or_default().to_string();
    let payload = text
        .split_once("\r\n\r\n")
        .map(|(_, b)| b.to_string())
        .unwrap_or_default();
    (status, payload)
}

/// Strip an HTTP/1.1 chunked-transfer body back to its payload bytes. axum
/// responds chunked when `Connection: close` suppresses content-length reuse.
fn dechunk(body: &str) -> String {
    // Tolerant: if it doesn't look chunked, pass through.
    if !body.contains("\r\n") {
        return body.to_string();
    }
    let mut out = String::new();
    let mut rest = body;
    while let Some((size_line, after)) = rest.split_once("\r\n") {
        let Ok(n) = usize::from_str_radix(size_line.trim(), 16) else {
            // Not chunked after all.
            return body.to_string();
        };
        if n == 0 {
            break;
        }
        out.push_str(&after[..n]);
        rest = &after[n + 2..]; // skip chunk + trailing CRLF
    }
    out
}

#[tokio::test]
async fn channel_request_dispatches_with_sandbox_attribution() {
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

    // A real sandboxes row: the route.decided envelope sets `actor_sandbox`,
    // which carries an FK to sandboxes(id) — guaranteed live by construction
    // (the channel only exists for a created sandbox).
    let sandbox = h.seed_sandbox().await;
    let (tx, rx) = mpsc::channel::<DuplexStream>(8);
    let shutdown = CancellationToken::new();
    let server = tokio::spawn(serve_connections(
        ChannelListener::new(rx, shutdown.clone()),
        Attribution::Sandbox(sandbox),
        h.state(PolicyPreset::PreferLocal),
        shutdown.clone(),
    ));

    // One in-guest connection: the backend pump pushes the daemon-side half.
    let (guest, daemon_side) = tokio::io::duplex(64 * 1024);
    tx.send(daemon_side).await.unwrap();
    let (status, body) = raw_http_roundtrip(
        guest,
        "POST /v1/messages HTTP/1.1",
        Some(&serde_json::json!({
            "model": "test-alias",
            "messages": [{"role": "user", "content": "hi"}]
        })),
    )
    .await;
    assert!(status.contains("200"), "got: {status}");
    let parsed: serde_json::Value = serde_json::from_str(&dechunk(&body)).unwrap();
    assert_eq!(parsed["type"], "message", "backend body passed through");

    // The mock saw the rewrite — the channel path runs the same dispatch.
    let reqs = mock.received_requests().await.unwrap();
    assert_eq!(reqs.len(), 1);
    let got: serde_json::Value = serde_json::from_slice(&reqs[0].body).unwrap();
    assert_eq!(got["model"], "backend-model");

    // Structural attribution: route.decided carries sandbox:<id>, in the
    // payload and on the envelope (through the store's FK to sandboxes(id)).
    let decided: Vec<_> = h
        .audit
        .query(AuditQuery::default())
        .await
        .unwrap()
        .into_iter()
        .filter(|e| e.event_kind == "route.decided")
        .collect();
    assert_eq!(decided.len(), 1);
    assert_eq!(decided[0].actor_sandbox, Some(sandbox));
    let payload =
        proxenos_proto::audit::RouteDecidedPayload::decode(decided[0].payload.as_slice()).unwrap();
    assert_eq!(
        payload.requestor_context,
        format!("sandbox:{}", sandbox.0),
        "the channel binds identity structurally"
    );

    // Sender drop ⇒ graceful exit (the ChannelListener shutdown contract).
    drop(tx);
    server.await.unwrap().unwrap();
}

/// The limit on a model name holds for a sandbox: no row in the audit log is as long as
/// a sandbox likes.
#[tokio::test]
async fn a_sandbox_s_model_name_over_the_limit_leaves_no_row() {
    let h = Harness::new().await;
    let sandbox = h.seed_sandbox().await;
    let (tx, rx) = mpsc::channel::<DuplexStream>(8);
    let shutdown = CancellationToken::new();
    let server = tokio::spawn(serve_connections(
        ChannelListener::new(rx, shutdown.clone()),
        Attribution::Sandbox(sandbox),
        h.state(PolicyPreset::PreferLocal),
        shutdown.clone(),
    ));

    for (length, status, rows) in [(4096, "404", 1), (4097, "400", 1)] {
        let (guest, daemon_side) = tokio::io::duplex(64 * 1024);
        tx.send(daemon_side).await.unwrap();
        let body = serde_json::json!({"model": "m".repeat(length), "messages": []});
        let request = raw_http_roundtrip(guest, "POST /v1/messages HTTP/1.1", Some(&body));
        let (said, _) = request.await;
        assert!(said.contains(status), "{length}: {said}");
        let query = AuditQuery {
            event_kind: Some("route.decided".into()),
            ..Default::default()
        };
        assert_eq!(h.audit.query(query).await.unwrap().len(), rows, "{length}");
    }

    drop(tx);
    server.await.unwrap().unwrap();
}

/// Repo-correctness hardening R7, the SECOND attribution. Both ingresses go
/// through `serve_connections -> router`, so both inherited axum's 2 MiB
/// `DefaultBodyLimit` — a sandboxed harness sending a modest vision payload got
/// a plain-text 413 from the extractor while the same request served fine over
/// the mesh. A fix verified only on the host listener would be half a fix.
#[tokio::test]
async fn a_three_mib_body_serves_over_the_sandbox_channel() {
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
    let sandbox = h.seed_sandbox().await;

    let (tx, rx) = mpsc::channel::<DuplexStream>(8);
    let shutdown = CancellationToken::new();
    let server = tokio::spawn(serve_connections(
        ChannelListener::new(rx, shutdown.clone()),
        Attribution::Sandbox(sandbox),
        h.state(PolicyPreset::PreferLocal),
        shutdown.clone(),
    ));

    let (guest, daemon_side) = tokio::io::duplex(64 * 1024);
    tx.send(daemon_side).await.unwrap();
    let filler = "x".repeat(3 * 1024 * 1024);
    let (status, _) = raw_http_roundtrip(
        guest,
        "POST /v1/messages HTTP/1.1",
        Some(&serde_json::json!({
            "model": "test-alias",
            "messages": [{"role": "user", "content": filler}]
        })),
    )
    .await;
    assert!(
        status.contains("200"),
        "a 3 MiB body must serve over the sandbox channel too; got: {status}"
    );
    assert_eq!(mock.received_requests().await.unwrap().len(), 1);

    drop(tx);
    server.await.unwrap().unwrap();
}

#[tokio::test]
async fn health_serves_over_the_channel() {
    let h = Harness::new().await;
    let (tx, rx) = mpsc::channel::<DuplexStream>(8);
    let shutdown = CancellationToken::new();
    let server = tokio::spawn(serve_connections(
        ChannelListener::new(rx, shutdown.clone()),
        Attribution::Sandbox(SandboxId(Uuid::from_u128(1))),
        h.state(PolicyPreset::PreferLocal),
        shutdown.clone(),
    ));

    let (guest, daemon_side) = tokio::io::duplex(16 * 1024);
    tx.send(daemon_side).await.unwrap();
    let (status, body) = raw_http_roundtrip(guest, "GET /healthz HTTP/1.1", None).await;
    // (health never audits, so the unseeded sandbox id above is fine.)
    assert!(status.contains("200"), "got: {status}");
    assert!(dechunk(&body).contains("ok"));

    drop(tx);
    server.await.unwrap().unwrap();
}

/// A client that sends one request and ends its sending half while it runs is
/// taken for gone, and the request is dropped. It is this door's behaviour, so
/// every sandbox tier whose relay delivers the client's end has it. (hyper does
/// not look for the end while bytes after the request wait unread.)
#[tokio::test]
async fn a_client_that_ends_its_sending_half_mid_request_ends_the_request() {
    let mock = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/v1/messages"))
        .respond_with(ResponseTemplate::new(200).set_delay(Duration::from_secs(60)))
        .mount(&mock)
        .await;
    let h = Harness::new().await;
    let backend = h
        .register_backend(
            &format!("{}/v1", mock.uri()),
            BackendKind::Mlx,
            "m",
            (0.0, 0.0),
        )
        .await;
    let sandbox = h.seed_sandbox().await;
    let (tx, rx) = mpsc::channel::<DuplexStream>(8);
    let shutdown = CancellationToken::new();
    let server = tokio::spawn(serve_connections(
        ChannelListener::new(rx, shutdown.clone()),
        Attribution::Sandbox(sandbox),
        h.state(PolicyPreset::PreferLocal),
        shutdown.clone(),
    ));
    let in_flight = async |want: u32| {
        for _ in 0..500 {
            if h.router_state.in_flight(&backend) == want {
                return;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        panic!("the backend's in-flight count never reached {want}");
    };

    let (mut guest, daemon_side) = tokio::io::duplex(16 * 1024);
    tx.send(daemon_side).await.unwrap();
    let body = r#"{"model":"m","messages":[]}"#;
    let request = format!(
        "POST /v1/messages HTTP/1.1\r\nHost: proxenos-channel\r\n\
         Content-Type: application/json\r\nContent-Length: {}\r\n\r\n{body}",
        body.len()
    );
    guest.write_all(request.as_bytes()).await.unwrap();
    in_flight(1).await;

    guest.shutdown().await.unwrap();
    let mut answer = Vec::new();
    tokio::time::timeout(Duration::from_secs(5), guest.read_to_end(&mut answer))
        .await
        .expect("the door closes the connection at once")
        .unwrap();
    assert!(answer.is_empty(), "{:?}", String::from_utf8_lossy(&answer));
    in_flight(0).await;

    drop(tx);
    server.await.unwrap().unwrap();
}

/// The client half of HTTP/2 up to its first answer: the preface and an empty
/// SETTINGS frame. Returns what the server sends back, up to 64 bytes.
async fn http2_greeting<S: AsyncReadExt + AsyncWriteExt + Unpin>(mut stream: S) -> Vec<u8> {
    let greeting = b"PRI * HTTP/2.0\r\n\r\nSM\r\n\r\n\x00\x00\x00\x04\x00\x00\x00\x00\x00";
    stream.write_all(greeting).await.unwrap();
    let mut answer = vec![0u8; 64];
    let read = tokio::time::timeout(Duration::from_secs(20), stream.read(&mut answer))
        .await
        .expect("the server answers or closes")
        .unwrap_or(0);
    answer.truncate(read);
    answer
}

/// One connection of a sandbox carries one request at a time: its channel does not
/// speak HTTP/2, which carries 200. The host listener does, as before.
#[tokio::test]
async fn a_sandbox_channel_speaks_http_1_only() {
    /// Byte 3 of an HTTP/2 frame is its type; 4 is SETTINGS, a server's first.
    fn speaks_http2(answer: &[u8]) -> bool {
        answer.get(3) == Some(&4)
    }
    let h = Harness::new().await;
    let (tx, rx) = mpsc::channel::<DuplexStream>(8);
    let shutdown = CancellationToken::new();
    let server = tokio::spawn(serve_connections(
        ChannelListener::new(rx, shutdown.clone()),
        Attribution::Sandbox(SandboxId(Uuid::from_u128(1))),
        h.state(PolicyPreset::PreferLocal),
        shutdown.clone(),
    ));
    let (guest, daemon_side) = tokio::io::duplex(16 * 1024);
    tx.send(daemon_side).await.unwrap();
    let answer = http2_greeting(guest).await;
    assert!(!speaks_http2(&answer), "the sandbox channel: {answer:?}");
    drop(tx);
    server.await.unwrap().unwrap();

    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let shutdown = CancellationToken::new();
    let server = tokio::spawn(serve_connections(
        listener,
        Attribution::HostLoopback,
        h.state(PolicyPreset::PreferLocal),
        shutdown.clone(),
    ));
    let answer = http2_greeting(tokio::net::TcpStream::connect(addr).await.unwrap()).await;
    assert!(speaks_http2(&answer), "the host listener: {answer:?}");
    shutdown.cancel();
    server.await.unwrap().unwrap();
}

/// When the channel ends, a request that runs gets its answer first, and a
/// connection that is kept open without one is closed.
#[tokio::test]
async fn a_channel_that_ends_answers_what_runs_and_closes_what_idles() {
    // A backend that answers when the test says so, and not after a time.
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}/v1", listener.local_addr().unwrap());
    let h = Harness::new().await;
    h.register_backend(&url, BackendKind::Mlx, "m", (0.0, 0.0))
        .await;
    let sandbox = h.seed_sandbox().await;
    let (tx, rx) = mpsc::channel::<DuplexStream>(8);
    let shutdown = CancellationToken::new();
    let server = tokio::spawn(serve_connections(
        ChannelListener::new(rx, shutdown.clone()),
        Attribution::Sandbox(sandbox),
        h.state(PolicyPreset::PreferLocal),
        shutdown.clone(),
    ));

    let (mut idle, daemon_side) = tokio::io::duplex(16 * 1024);
    tx.send(daemon_side).await.unwrap();
    idle.write_all(b"GET /healthz HTTP/1.1\r\nHost: proxenos-channel\r\n\r\n")
        .await
        .unwrap();
    let mut first = [0u8; 12];
    idle.read_exact(&mut first).await.unwrap();
    assert_eq!(&first, b"HTTP/1.1 200");

    let (running, daemon_side) = tokio::io::duplex(16 * 1024);
    tx.send(daemon_side).await.unwrap();
    let running = tokio::spawn(async move {
        let body = serde_json::json!({"model": "m", "messages": []});
        raw_http_roundtrip(running, "POST /v1/messages HTTP/1.1", Some(&body)).await
    });
    let (mut backend, _) = listener.accept().await.unwrap();
    let mut asked = [0u8; 1024];
    assert_ne!(backend.read(&mut asked).await.unwrap(), 0);

    drop(tx);
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert!(!server.is_finished(), "the server waits for what runs");
    backend
        .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\n{}")
        .await
        .unwrap();
    let limit = Duration::from_secs(20);
    let (status, _) = tokio::time::timeout(limit, running).await.unwrap().unwrap();
    assert!(status.contains("200"), "got: {status}");
    tokio::time::timeout(limit, server)
        .await
        .expect("the idle connection does not hold the server")
        .unwrap()
        .unwrap();
    let mut rest = Vec::new();
    idle.read_to_end(&mut rest).await.unwrap();
}
