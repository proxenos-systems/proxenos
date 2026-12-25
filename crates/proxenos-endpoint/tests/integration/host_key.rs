// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! The key of the host listener (`future/0179`), over the live serve path:
//! every route but `/healthz` asks for it, behind the Origin/Host guard and
//! before anything else, and it goes no further than the port.

use std::time::Duration;

use proxenos_audit::AuditQuery;
use proxenos_endpoint::{Attribution, EndpointState, HostAccess, serve_connections};
use proxenos_pools::BackendKind;
use proxenos_routing::PolicyPreset;
use reqwest::header::{HOST, ORIGIN};
use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
use tokio_util::sync::CancellationToken;
use wiremock::{Mock, MockServer, ResponseTemplate, matchers::method};

use crate::common::Harness;

const KEY: &str = "pxk_0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";

/// Serve `state` on a loopback port as the host listener does.
async fn serve(state: EndpointState, attribution: Attribution) -> (String, impl Drop) {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let shutdown = CancellationToken::new();
    tokio::spawn(serve_connections(
        listener,
        attribution,
        state,
        shutdown.clone(),
    ));
    (addr.to_string(), shutdown.drop_guard())
}

/// A backend that answers everything with `200`, behind the alias `m`.
async fn backend(h: &Harness) -> MockServer {
    let mock = MockServer::start().await;
    Mock::given(method("POST"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({ "ok": true })))
        .mount(&mock)
        .await;
    h.register_backend(
        &format!("{}/v1", mock.uri()),
        BackendKind::Mlx,
        "backend-model",
        (0.0, 0.0),
    )
    .await;
    h.set_model_alias("m", "backend-model").await;
    mock
}

fn bearer(key: &str) -> (&'static str, String) {
    ("authorization", format!("Bearer {key}"))
}

fn bare(key: &str) -> (&'static str, String) {
    ("x-api-key", key.to_string())
}

async fn ask(
    addr: &str,
    (verb, path): (&str, &str),
    headers: &[(&'static str, String)],
) -> reqwest::Response {
    let mut request = reqwest::Client::new().request(
        verb.parse().unwrap(),
        // As written: `reqwest` would tidy a path that it parses from a base.
        format!("http://{addr}{path}"),
    );
    for (name, value) in headers {
        request = request.header(*name, value);
    }
    if verb == "POST" {
        request = request.json(&serde_json::json!({ "model": "m" }));
    }
    request.send().await.unwrap()
}

/// The router's routes, and paths that are no route: the layer is around the
/// whole router, so a route added later is asked like an unknown path.
const ROUTES: [(&str, &str); 13] = [
    ("POST", "/v1/messages"),
    ("POST", "/v1/chat/completions"),
    ("GET", "/v1/models"),
    ("POST", "/v1/embeddings"),
    ("GET", "/"),
    ("GET", "/v1/messages"),
    ("OPTIONS", "/v1/chat/completions"),
    ("POST", "/v1/messages/count_tokens"),
    ("GET", "/no/such/route"),
    ("GET", "/healthz/"),
    ("GET", "//healthz"),
    ("GET", "/healthz/v1/models"),
    ("GET", "/%68ealthz"),
];

#[tokio::test]
async fn every_route_but_the_health_check_asks_for_the_key() {
    let h = Harness::new().await;
    let mock = backend(&h).await;
    let state = h
        .state(PolicyPreset::PreferLocal)
        .with_host_access(HostAccess::with_key(KEY));
    let (addr, _stop) = serve(state, Attribution::HostLoopback).await;
    let rows = async || h.audit.query(AuditQuery::default()).await.unwrap().len();
    let before = rows().await;

    let mut other = KEY.to_string();
    other.replace_range(KEY.len() - 1.., "0");
    let refused: [(&str, Vec<(&'static str, String)>); 17] = [
        ("no key", vec![]),
        ("another key", vec![bearer(&other)]),
        ("another key, bare", vec![bare(&other)]),
        ("a beginning of it", vec![bare(&KEY[..KEY.len() - 1])]),
        ("more than it", vec![bare(&format!("{KEY}0"))]),
        ("an empty one", vec![bare(""), bearer("")]),
        (
            "the bare form in the bearer header",
            vec![("authorization", KEY.into())],
        ),
        (
            "the bearer form in the bare header",
            vec![("x-api-key", format!("Bearer {KEY}"))],
        ),
        (
            "another scheme",
            vec![("authorization", format!("Basic {KEY}"))],
        ),
        (
            "another scheme of the same length",
            vec![("authorization", format!("Digest {KEY}"))],
        ),
        (
            "the scheme in small letters, another key",
            vec![("authorization", format!("bearer {other}"))],
        ),
        (
            "two spaces after the scheme",
            vec![("authorization", format!("bearer  {KEY}"))],
        ),
        (
            "shorter than the scheme",
            vec![("authorization", "Bear".into())],
        ),
        ("the scheme alone", vec![("authorization", "bearer".into())]),
        (
            "not ASCII where the scheme ends",
            vec![("authorization", format!("Beareré{KEY}"))],
        ),
        ("another header", vec![("api-key", KEY.into())]),
        (
            "two that are wrong",
            vec![bearer(&other), bearer("x"), bare(&other)],
        ),
    ];
    for route in ROUTES {
        for (row, headers) in &refused {
            let answer = ask(&addr, route, headers).await;
            assert_eq!(answer.status(), 401, "{route:?}, {row}");
            assert_eq!(answer.headers()["www-authenticate"], "Bearer");
            let text = answer.text().await.unwrap();
            assert!(!text.contains("pxk_"), "{route:?}, {row}: {text}");
        }
    }
    assert_eq!(mock.received_requests().await.unwrap().len(), 0);
    assert_eq!(rows().await, before, "a refusal wrote an audit row");

    let admitted: [(&str, Vec<(&'static str, String)>); 7] = [
        ("bearer", vec![bearer(KEY)]),
        (
            "the scheme in small letters",
            vec![("authorization", format!("bearer {KEY}"))],
        ),
        (
            "the scheme in capitals",
            vec![("authorization", format!("BEARER {KEY}"))],
        ),
        ("bare", vec![bare(KEY)]),
        ("both, one right", vec![bearer("sk-other"), bare(KEY)]),
        ("both, the other right", vec![bearer(KEY), bare("sk-other")]),
        (
            "two of one header, the second right",
            vec![bearer("x"), bearer(KEY)],
        ),
    ];
    for route in ROUTES {
        for (row, headers) in &admitted {
            let status = ask(&addr, route, headers).await.status();
            assert_ne!(status, 401, "{route:?}, {row}");
        }
    }

    // It ended at the port: no header and no body of what the backend got has
    // it, and no audit row.
    let got = mock.received_requests().await.unwrap();
    assert_eq!(
        got.len(),
        2 * admitted.len(),
        "both chat routes were served"
    );
    for request in &got {
        assert!(!format!("{request:?}").contains("pxk_"), "{request:?}");
        assert!(request.headers.get("authorization").is_none());
        assert!(request.headers.get("x-api-key").is_none());
    }
    for row in h.audit.query(AuditQuery::default()).await.unwrap() {
        assert!(!row.payload.windows(4).any(|w| w == b"pxk_"), "{row:?}");
    }

    // The health check needs no key and says nothing.
    let health = ask(&addr, ("GET", "/healthz"), &[]).await;
    assert_eq!(health.status(), 200);
    assert_eq!(health.text().await.unwrap(), "ok");
}

/// The refusal has the error form of the API that was called, says what to do
/// and names no file.
#[tokio::test]
async fn the_refusal_is_in_the_form_of_the_api_that_was_called() {
    let h = Harness::new().await;
    let state = h
        .state(PolicyPreset::PreferLocal)
        .with_host_access(HostAccess::with_key(KEY));
    let (addr, _stop) = serve(state, Attribution::HostLoopback).await;
    let says = "This endpoint needs its key. Copy it in Proxenos Settings, or run \
                `proxd http-key`.";
    for (route, anthropic) in [
        (("POST", "/v1/messages"), true),
        (("POST", "/v1/messages/count_tokens"), true),
        (("POST", "/v1/chat/completions"), false),
        (("GET", "/v1/models"), false),
        (("GET", "/v1/messagesque"), false),
    ] {
        let body: serde_json::Value = ask(&addr, route, &[]).await.json().await.unwrap();
        assert_eq!(body["error"]["type"], "authentication_error", "{route:?}");
        assert_eq!(body["error"]["message"], says, "{route:?}");
        let top = body.get("type").and_then(|t| t.as_str());
        assert_eq!(top, anthropic.then_some("error"), "{route:?}");
    }
}

/// A client that sends its whole request before it reads gets the refusal and
/// its words, and no reset, however large the body is.
#[tokio::test]
async fn a_refusal_reaches_a_client_that_sends_a_large_body_first() {
    let h = Harness::new().await;
    let state = h
        .state(PolicyPreset::PreferLocal)
        .with_host_access(HostAccess::with_key(KEY));
    let (addr, _stop) = serve(state, Attribution::HostLoopback).await;
    for bytes in [1_000, 1_000_000, 8_000_000] {
        for _ in 0..5 {
            let mut stream = tokio::net::TcpStream::connect(&addr).await.unwrap();
            let head = format!(
                "POST /v1/messages HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\
                 x-api-key: another\r\nContent-Length: {bytes}\r\n\r\n"
            );
            stream.write_all(head.as_bytes()).await.unwrap();
            let sent = stream.write_all(&vec![b'x'; bytes]).await;
            assert!(sent.is_ok(), "{bytes} bytes: {sent:?}");
            let mut answer = String::new();
            let read = stream.read_to_string(&mut answer).await;
            assert!(read.is_ok(), "{bytes} bytes: {read:?}, {answer:?}");
            assert!(answer.starts_with("HTTP/1.1 401"), "{bytes}: {answer:?}");
            assert!(answer.contains("needs its key"), "{bytes}: {answer:?}");
        }
    }
}

/// A caller without the key does not hold the port up: one that announces a
/// body and sends none is answered, and one that asks before it sends (`Expect`)
/// is refused at once. And one that goes away in the middle of its body leaves
/// nothing that a shutdown waits for.
#[tokio::test]
async fn a_request_without_the_key_is_refused_without_its_body() {
    let h = Harness::new().await;
    let state = h
        .state(PolicyPreset::PreferLocal)
        .with_host_access(HostAccess::with_key(KEY));
    let (addr, _stop) = serve(state, Attribution::HostLoopback).await;
    let mut stream = tokio::net::TcpStream::connect(&addr).await.unwrap();
    let head = "POST /v1/chat/completions HTTP/1.1\r\nHost: localhost\r\n\
                Content-Length: 1000000\r\n\r\n";
    stream.write_all(head.as_bytes()).await.unwrap();
    let mut start = [0u8; 12];
    tokio::time::timeout(Duration::from_secs(20), stream.read_exact(&mut start))
        .await
        .expect("it waited for the body")
        .unwrap();
    assert_eq!(&start, b"HTTP/1.1 401");

    // One that asks first is not told to send its body: the first line it gets
    // is the refusal, at once.
    let mut stream = tokio::net::TcpStream::connect(&addr).await.unwrap();
    let head = head.replace("\r\n\r\n", "\r\nExpect: 100-continue\r\n\r\n");
    stream.write_all(head.as_bytes()).await.unwrap();
    tokio::time::timeout(Duration::from_secs(3), stream.read_exact(&mut start))
        .await
        .expect("it waited for the body")
        .unwrap();
    assert_eq!(&start, b"HTTP/1.1 401");

    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let shutdown = CancellationToken::new();
    let state = h
        .state(PolicyPreset::PreferLocal)
        .with_host_access(HostAccess::with_key(KEY));
    let served = tokio::spawn(serve_connections(
        listener,
        Attribution::HostLoopback,
        state,
        shutdown.clone(),
    ));
    let mut stream = tokio::net::TcpStream::connect(addr).await.unwrap();
    let head = "POST /v1/chat/completions HTTP/1.1\r\nHost: localhost\r\n\
                Content-Length: 40000000\r\n\r\n";
    stream.write_all(head.as_bytes()).await.unwrap();
    // Far more than a socket usually holds unread: once it is written, the body
    // is being read. In small parts, for Windows can take one large write whole
    // with nobody reading.
    let part = vec![b'x'; 64_000];
    let send = async {
        for _ in 0..500 {
            stream.write_all(&part).await?;
        }
        std::io::Result::Ok(())
    };
    tokio::time::timeout(Duration::from_secs(20), send)
        .await
        .expect("the body is not read")
        .unwrap();
    drop(stream);
    shutdown.cancel();
    // Under the 5 s that a refusal waits for the rest of a body.
    tokio::time::timeout(Duration::from_secs(3), served)
        .await
        .expect("the connection was held")
        .unwrap()
        .unwrap();
}

/// The key opens nothing to a browser, and a browser is not told about it: the
/// Origin/Host guard answers first, with the key, without it, and with it
/// turned off.
#[tokio::test]
async fn the_browser_guard_comes_before_the_key() {
    let h = Harness::new().await;
    for access in [HostAccess::with_key(KEY), HostAccess::without_key()] {
        let state = h.state(PolicyPreset::PreferLocal).with_host_access(access);
        let (addr, _stop) = serve(state, Attribution::HostLoopback).await;
        for path in ["/v1/models", "/healthz"] {
            for (name, value) in [(ORIGIN, "https://evil.example"), (HOST, "evil.example")] {
                for headers in [vec![bearer(KEY)], vec![]] {
                    let mut request = reqwest::Client::new()
                        .get(format!("http://{addr}{path}"))
                        .header(&name, value);
                    for (header, key) in &headers {
                        request = request.header(*header, key);
                    }
                    let status = request.send().await.unwrap().status();
                    assert_eq!(status, 403, "{path}, {name}, {headers:?}");
                }
            }
        }
    }
}

/// Turned off, it serves without a key and with any; never told, it serves
/// nobody, whatever they send.
#[tokio::test]
async fn without_a_word_on_the_key_the_port_serves_nobody() {
    let h = Harness::new().await;
    let off = h
        .state(PolicyPreset::PreferLocal)
        .with_host_access(HostAccess::without_key());
    let untold = h
        .state(PolicyPreset::PreferLocal)
        .with_host_access(HostAccess::default());
    for (state, models) in [(off, 200), (untold, 401)] {
        let (addr, _stop) = serve(state, Attribution::HostLoopback).await;
        for headers in [vec![], vec![bearer(KEY)], vec![bare("")]] {
            let answer = ask(&addr, ("GET", "/v1/models"), &headers).await;
            assert_eq!(answer.status(), models, "{headers:?}");
            let health = ask(&addr, ("GET", "/healthz"), &headers).await;
            assert_eq!(health.status(), 200);
        }
    }
}

/// A sandbox's channel has no key: it is served without one, whatever the host
/// listener asks for.
#[tokio::test]
async fn a_sandbox_channel_does_not_ask_for_the_key() {
    let h = Harness::new().await;
    let mock = backend(&h).await;
    for access in [HostAccess::with_key(KEY), HostAccess::default()] {
        let sandbox = Attribution::Sandbox(h.seed_sandbox().await);
        let state = h.state(PolicyPreset::PreferLocal).with_host_access(access);
        let (addr, _stop) = serve(state, sandbox).await;
        let answer = ask(&addr, ("POST", "/v1/chat/completions"), &[]).await;
        assert_eq!(answer.status(), 200);
    }
    assert_eq!(mock.received_requests().await.unwrap().len(), 2);
}
