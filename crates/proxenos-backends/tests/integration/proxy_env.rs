// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! A proxy in proxd's environment is for hosted providers alone: a model server
//! on this computer is asked directly.
//!
//! A client reads the variables when it is built, and the tests of a binary share
//! one environment. So each test runs itself again as a process of its own, whose
//! environment names a stand-in proxy, and counts the connections that reach it.

use std::io::{Read, Write};
use std::net::TcpListener;
use std::process::Command;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use proxenos_backends::{
    AnthropicAdapter, BackendAdapter, LlamaCppAdapter, LmStudioAdapter, MlxAdapter,
    OpenAiCompatibleAdapter, VllmAdapter,
};
use proxenos_credentials::Secret;
use wiremock::matchers::{method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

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

fn is_second() -> bool {
    std::env::var_os(SECOND).is_some()
}

/// Runs the test `name` of this file again with `variable` naming a stand-in
/// proxy, which must get `want` connections. Then the second process must have
/// passed too.
fn assert_connections_to_the_proxy(name: &str, variable: &str, want: usize) {
    let proxy = TcpListener::bind("127.0.0.1:0").unwrap();
    let at = proxy.local_addr().unwrap();
    let seen = Arc::new(AtomicUsize::new(0));
    let count = seen.clone();
    // Ends with the test's process.
    std::thread::spawn(move || {
        for stream in proxy.incoming() {
            count.fetch_add(1, Ordering::SeqCst);
            let mut stream = stream.unwrap();
            let _ = stream.read(&mut [0; 4096]);
            let _ = stream.write_all(
                b"HTTP/1.1 302 Found\r\nlocation: http://other.invalid/\r\ncontent-length: 0\r\nconnection: close\r\n\r\n",
            );
        }
    });
    let mut second = Command::new(std::env::current_exe().unwrap());
    second.args([&format!("proxy_env::{name}"), "--exact", "--nocapture"]);
    for var in PROXY_VARS {
        second.env_remove(var);
    }
    let out = second
        .env(variable, format!("http://{at}"))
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

/// No connection reaches the proxy, whichever variable names it.
fn assert_direct(name: &str) {
    for variable in ["HTTP_PROXY", "ALL_PROXY"] {
        assert_connections_to_the_proxy(name, variable, 0);
    }
}

/// A model server on this computer that knows no path gets the probe's request.
async fn assert_probe_arrives(adapter: &dyn BackendAdapter, credential: Option<&Secret>) {
    let server = MockServer::start().await;
    let _ = adapter
        .probe(&format!("{}/v1", server.uri()), credential)
        .await;
    let got = server.received_requests().await.unwrap();
    assert!(!got.is_empty(), "{:?}: no request arrived", adapter.kind());
}

#[tokio::test]
async fn a_local_servers_probe_is_direct() {
    if !is_second() {
        return assert_direct("a_local_servers_probe_is_direct");
    }
    let adapters: [Box<dyn BackendAdapter>; 4] = [
        Box::new(MlxAdapter::new().unwrap()),
        Box::new(LmStudioAdapter::new().unwrap()),
        Box::new(VllmAdapter::new().unwrap()),
        Box::new(LlamaCppAdapter::new().unwrap()),
    ];
    for adapter in &adapters {
        assert_probe_arrives(adapter.as_ref(), None).await;
    }
}

/// LM Studio loads with a second client, which waits longer.
#[tokio::test]
async fn lm_studios_load_is_direct() {
    if !is_second() {
        return assert_direct("lm_studios_load_is_direct");
    }
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/api/v1/models"))
        .respond_with(ResponseTemplate::new(200).set_body_string(r#"{"models":[]}"#))
        .mount(&server)
        .await;
    Mock::given(method("POST"))
        .and(path("/api/v1/models/load"))
        .respond_with(ResponseTemplate::new(200))
        .mount(&server)
        .await;
    LmStudioAdapter::new()
        .unwrap()
        .ensure_loaded(&format!("{}/v1", server.uri()), None, "a/model")
        .await
        .unwrap();
}

#[tokio::test]
async fn omlxs_benchmark_is_direct() {
    if !is_second() {
        return assert_direct("omlxs_benchmark_is_direct");
    }
    let server = MockServer::start().await;
    let _ = MlxAdapter::new()
        .unwrap()
        .trigger_bench(&format!("{}/v1", server.uri()), None, "a-model")
        .await;
    assert_eq!(server.received_requests().await.unwrap().len(), 1);
}

/// The two hosted kinds may be registered with an address on this computer, that
/// of a gateway for example.
#[tokio::test]
async fn a_hosted_kind_at_an_address_on_this_computer_is_probed_directly() {
    if !is_second() {
        return assert_direct("a_hosted_kind_at_an_address_on_this_computer_is_probed_directly");
    }
    let key = Secret::new(b"test-key".to_vec());
    let adapters: [Box<dyn BackendAdapter>; 2] = [
        Box::new(OpenAiCompatibleAdapter::new().unwrap()),
        Box::new(AnthropicAdapter::new().unwrap()),
    ];
    for adapter in &adapters {
        assert_probe_arrives(adapter.as_ref(), Some(&key)).await;
    }
}

/// The other half: a hosted provider is still reached through the proxy, and the
/// redirect it answers is not followed. The host has a reserved name, which no
/// resolver knows, so only the proxy can answer.
#[tokio::test]
async fn a_hosted_providers_probe_goes_through_the_proxy() {
    if !is_second() {
        for variable in ["HTTP_PROXY", "ALL_PROXY"] {
            let name = "a_hosted_providers_probe_goes_through_the_proxy";
            assert_connections_to_the_proxy(name, variable, 2);
        }
        return;
    }
    let key = Secret::new(b"test-key".to_vec());
    let hosted = "http://models.invalid/v1";
    let openai = OpenAiCompatibleAdapter::new().unwrap();
    assert!(openai.probe(hosted, Some(&key)).await.is_err());
    let anthropic = AnthropicAdapter::new().unwrap();
    assert!(anthropic.probe(hosted, Some(&key)).await.is_err());
}
