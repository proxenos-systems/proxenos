// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! A proxy in proxd's environment is for hosted providers alone: a request for a
//! model server on this computer goes there directly.
//!
//! A client reads the variables when it is built, and the tests of a binary share
//! one environment. So each test runs itself again as a process of its own, whose
//! environment names a stand-in proxy, and counts the connections that reach it.

use std::io::{Read, Write};
use std::net::{SocketAddr, TcpListener};
use std::process::Command;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use proxenos_endpoint::{Attribution, serve_connections};
use proxenos_pools::{BackendKind, Residency, SovereigntyClass};
use proxenos_routing::PolicyPreset;
use tokio_util::sync::CancellationToken;
use wiremock::MockServer;

use crate::common::*;

/// Set in the second process.
const SECOND: &str = "PROXENOS_TEST_PROXY_ENV";

/// Every variable that the HTTP library reads for a proxy.
const PROXY_VARS: [&str; 9] = [
    "HTTP_PROXY",
    "http_proxy",
    "HTTPS_PROXY",
    "https_proxy",
    "ALL_PROXY",
    "all_proxy",
    "NO_PROXY",
    "no_proxy",
    "REQUEST_METHOD",
];

/// A provider's address with a reserved name, which no resolver knows: only a
/// proxy can answer for it.
const ELSEWHERE: &str = "http://models.invalid/v1";

fn is_second() -> bool {
    std::env::var_os(SECOND).is_some()
}

/// A server that answers every connection with a redirect, and the number it got.
/// It ends with the test's process.
fn stand_in() -> (SocketAddr, Arc<AtomicUsize>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let at = listener.local_addr().unwrap();
    let seen = Arc::new(AtomicUsize::new(0));
    let count = seen.clone();
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            count.fetch_add(1, Ordering::SeqCst);
            let mut stream = stream.unwrap();
            let _ = stream.read(&mut [0; 4096]);
            let _ = stream.write_all(
                b"HTTP/1.1 302 Found\r\nlocation: http://other.invalid/\r\ncontent-length: 0\r\nconnection: close\r\n\r\n",
            );
        }
    });
    (at, seen)
}

/// Runs the test `name` of this file again with `variable` naming a stand-in proxy
/// of `scheme`, which must get `want` connections. Then the second process must
/// have passed too.
fn assert_connections_to_the_proxy(name: &str, variable: &str, scheme: &str, want: usize) {
    let (at, seen) = stand_in();
    let mut second = Command::new(std::env::current_exe().unwrap());
    second.args([&format!("proxy_env::{name}"), "--exact", "--nocapture"]);
    for var in PROXY_VARS {
        second.env_remove(var);
    }
    let out = second
        .env(variable, format!("{scheme}://{at}"))
        .env(SECOND, "1")
        .output()
        .unwrap();
    let said = String::from_utf8_lossy(&out.stdout);
    let seen = seen.load(Ordering::SeqCst);
    assert_eq!(seen, want, "connections to the proxy in {variable}: {said}");
    assert!(
        out.status.success() && said.contains("1 passed"),
        "the second process, {variable}: {said}{}",
        String::from_utf8_lossy(&out.stderr)
    );
}

/// [`assert_connections_to_the_proxy`] for each variable that covers `http`.
fn assert_each_variable(name: &str, want: usize) {
    for variable in ["HTTP_PROXY", "ALL_PROXY"] {
        assert_connections_to_the_proxy(name, variable, "http", want);
    }
}

/// The status that a client of the host door gets for a request whose only
/// candidate is this backend.
async fn status_for(kind: BackendKind, sovereignty: SovereigntyClass, url: &str) -> u16 {
    let h = Harness::new().await;
    h.register_backend_custom(
        url,
        kind,
        "backend-model",
        (0.0, 0.0),
        Residency::Resident,
        4,
        sovereignty,
        None,
    )
    .await;
    h.set_model_alias_with_hosted("test-alias", "backend-model", true)
        .await;
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let shutdown = CancellationToken::new();
    let served = tokio::spawn(serve_connections(
        listener,
        Attribution::HostLoopback,
        h.state(PolicyPreset::PreferLocal),
        shutdown.clone(),
    ));
    // The test's own client is no part of the question.
    let client = reqwest::Client::builder().no_proxy().build().unwrap();
    let resp = client
        .post(format!("{base}/v1/chat/completions"))
        .json(&serde_json::json!({"model": "test-alias", "messages": []}))
        .send()
        .await
        .unwrap();
    shutdown.cancel();
    served.await.unwrap().unwrap();
    resp.status().as_u16()
}

#[tokio::test]
async fn a_request_for_a_server_on_this_computer_is_direct() {
    if !is_second() {
        return assert_each_variable("a_request_for_a_server_on_this_computer_is_direct", 0);
    }
    use BackendKind::{Mlx, OpenAiCompatible};
    use SovereigntyClass::{HostedTrusted, Local};
    // The usual local server, and one that only its address makes local.
    for (kind, sovereignty) in [(Mlx, Local), (OpenAiCompatible, HostedTrusted)] {
        let server = MockServer::start().await;
        // A server that knows no path: its own 404 comes through.
        let status = status_for(kind, sovereignty, &format!("{}/v1", server.uri())).await;
        assert_eq!(status, 404, "{kind:?} / {sovereignty:?}");
        let got = server.received_requests().await.unwrap();
        assert_eq!(got.len(), 1, "{kind:?} / {sovereignty:?}");
    }
}

/// A backend that is local by its kind or by its sovereignty never uses the proxy,
/// also at an address elsewhere, which only the developer variable lets in.
#[tokio::test]
async fn a_request_for_a_local_backend_elsewhere_is_direct() {
    if !is_second() {
        return assert_each_variable("a_request_for_a_local_backend_elsewhere_is_direct", 0);
    }
    use BackendKind::{Mlx, OpenAiCompatible};
    use SovereigntyClass::{HostedTrusted, Local};
    for (kind, sovereignty) in [(Mlx, HostedTrusted), (OpenAiCompatible, Local)] {
        // The name is unknown, and nothing else answers for it.
        let status = status_for(kind, sovereignty, ELSEWHERE).await;
        assert_eq!(status, 502, "{kind:?} / {sovereignty:?}");
    }
}

/// The other half: a hosted provider is still reached through the proxy, and the
/// redirect it answers is not followed.
#[tokio::test]
async fn a_request_for_a_hosted_provider_goes_through_the_proxy() {
    if !is_second() {
        return assert_each_variable("a_request_for_a_hosted_provider_goes_through_the_proxy", 1);
    }
    let hosted = SovereigntyClass::HostedTrusted;
    let status = status_for(BackendKind::OpenAiCompatible, hosted, ELSEWHERE).await;
    assert_eq!(status, 302, "the proxy's own answer comes through");
}

/// The build has no SOCKS support. With a socks4, socks4a, socks5 or socks5h address
/// in the environment a hosted request fails before it connects: it does not go out
/// without the proxy. (The library ignores an address of any other scheme, `socks://`
/// too, and the request goes out directly.)
#[tokio::test]
async fn a_socks_address_fails_and_does_not_go_out_directly() {
    if !is_second() {
        let name = "a_socks_address_fails_and_does_not_go_out_directly";
        return assert_connections_to_the_proxy(name, "ALL_PROXY", "socks5", 0);
    }
    let (at, seen) = stand_in();
    let client = proxenos_endpoint::dispatch_clients().unwrap().hosted;
    for scheme in ["http", "https"] {
        let got = client
            .get(format!("{scheme}://{at}/v1/models"))
            .send()
            .await;
        assert!(got.is_err(), "{scheme}: {got:?}");
    }
    assert_eq!(seen.load(Ordering::SeqCst), 0, "went out directly");
}
