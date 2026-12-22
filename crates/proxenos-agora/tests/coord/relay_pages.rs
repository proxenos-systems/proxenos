// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! What a relay answers without authentication: iroh-relay's fixed pages,
//! and the access control on the relay protocol (rulings
//! rr-iroh-bump-relay-pages-2 and -3).
//!
//! `docs/architecture/invariants.md`'s mesh transport bullet says the relay's
//! access control gates the relay protocol only (iroh-relay's `/relay`
//! upgrade), and that the HTTP(S) listener serves iroh-relay's fixed pages
//! to anyone: `/`, `/index.html`, `/ping`, `/robots.txt` and `/healthz`, and
//! `/generate_204` on the plain-HTTP port. The list is stamped
//! with the iroh-relay version it was read at. If a test here fails after an
//! iroh move, that sentence is what needs re-reading, and so does this file.
//!
//! Three arms:
//! - **plain HTTP:** agora's own `relay::spawn` with no TLS (the shipped
//!   config minus `[relay.tls]`). Each listed page answers 200,
//!   `/generate_204` answers 204, and an unlisted path answers 404.
//! - **TLS:** iroh-relay's `testing::tls_config` (a self-signed
//!   certificate, `CertConfig::Manual`) with agora's gate. After the TLS
//!   handshake, each listed page answers 200 and the unlisted path 404. The
//!   plain-HTTP port answers `/generate_204` with 204 and the listed pages
//!   and the unlisted path with 404.
//! - **access:** on the plain-HTTP relay, a relay client whose key is
//!   outside the authorized set fails to connect, and a member's client
//!   connects (the control, so a refusal means the gate refused). iroh-relay
//!   runs the access check after the WebSocket upgrade and the client-key
//!   handshake, so a raw request cannot reach it; this arm uses iroh-relay's
//!   own client.
//!
//! Limits:
//! - It catches a listed page or `/generate_204` dropped or changed, and
//!   an unlisted path that stops answering 404. It cannot catch a page an
//!   iroh-relay release ADDS, because it asks only for the listed pages and
//!   one unlisted path. Added pages are found by re-reading iroh-relay's
//!   route table (`server.rs`, the `request_handler` calls) at every move.
//! - The TLS arm pins iroh-relay's route table under a config this test
//!   builds, not agora's shipped `[relay.tls]` config: that config gets its
//!   certificate from Let's Encrypt, which a test cannot reach.
//!   `relay::server_config` stays private (no product code for a test). For
//!   the same reason this file does not exercise the ACME TLS-ALPN-01
//!   answer.

use std::io::{Read as _, Write as _};
use std::net::SocketAddr;
use std::sync::{Arc, RwLock};

use iroh_relay::server::{Server, ServerConfig, testing};
use iroh_relay::tls::CaTlsConfig;
use proxenos_agora::access::MeshAccessControl;
use proxenos_agora::config::RelaySection;
use proxenos_mesh_cert::MeshRoot;
use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};

use crate::{PATIENCE, secret, set_from, snapshot_bytes};

/// The pages every relay listener serves to anyone (see the module docs).
const PAGES: [&str; 5] = ["/", "/index.html", "/ping", "/robots.txt", "/healthz"];
/// A path no listener registers.
const UNLISTED: &str = "/not-a-relay-page";
/// Served on the plain-HTTP port, with TLS on or off.
const CAPTIVE_PORTAL: &str = "/generate_204";

const MEMBER_SEED: u8 = 0x51;
const STRANGER_SEED: u8 = 0x52;

/// Agora's single-mesh gate over a set holding one member.
fn gate() -> Arc<MeshAccessControl> {
    let root = MeshRoot::generate();
    let member = *secret(MEMBER_SEED).public().as_bytes();
    let bytes = snapshot_bytes(
        &root,
        1,
        &[(member, "00000000-0000-4000-8000-000000000051")],
        &[],
    );
    let set = set_from(&bytes, &root.root_public_sec1());
    Arc::new(MeshAccessControl::new(Arc::new(RwLock::new(set)), None))
}

fn request(path: &str) -> String {
    format!("GET {path} HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n")
}

/// The status code on the first line of an HTTP/1.1 response.
fn status_of(response: &[u8]) -> u16 {
    let text = String::from_utf8_lossy(response);
    let line = text.lines().next().unwrap_or_default();
    line.split(' ')
        .nth(1)
        .and_then(|code| code.parse().ok())
        .unwrap_or_else(|| panic!("no status line in {line:?}"))
}

async fn get(addr: SocketAddr, path: &str) -> u16 {
    tokio::time::timeout(PATIENCE, async {
        let mut tcp = tokio::net::TcpStream::connect(addr).await.expect("connect");
        tcp.write_all(request(path).as_bytes()).await.expect("send");
        let mut response = Vec::new();
        tcp.read_to_end(&mut response).await.expect("read");
        status_of(&response)
    })
    .await
    .expect("an answer in time")
}

/// The same request after a TLS handshake that skips certificate checks
/// (the certificate is self-signed). Blocking rustls on a plain socket, so
/// the test needs no async TLS crate.
async fn get_tls(addr: SocketAddr, path: &str) -> u16 {
    let path = path.to_owned();
    let task = tokio::task::spawn_blocking(move || {
        let config = CaTlsConfig::insecure_skip_verify()
            .client_config(Arc::new(rustls::crypto::ring::default_provider()))
            .expect("client config");
        let name = rustls::pki_types::ServerName::try_from("localhost").expect("name");
        let conn = rustls::ClientConnection::new(Arc::new(config), name).expect("client");
        let tcp = std::net::TcpStream::connect(addr).expect("connect");
        tcp.set_read_timeout(Some(PATIENCE)).expect("timeout");
        let mut tls = rustls::StreamOwned::new(conn, tcp);
        tls.write_all(request(&path).as_bytes()).expect("send");
        let mut response = Vec::new();
        // The server may close without close_notify; what arrived is enough.
        let _ = tls.read_to_end(&mut response);
        status_of(&response)
    });
    tokio::time::timeout(PATIENCE, task)
        .await
        .expect("an answer in time")
        .expect("the request task")
}

async fn plain_relay() -> Server {
    let section = RelaySection {
        http_bind: "127.0.0.1:0".parse().unwrap(),
        tls: None,
        entitlement: None,
    };
    proxenos_agora::relay::spawn(&section, gate())
        .await
        .expect("relay spawns")
}

#[tokio::test]
async fn the_plain_listener_serves_the_listed_pages_and_404s_the_rest() {
    let server = plain_relay().await;
    let addr = server.http_addr().expect("plain-HTTP listener");
    for page in PAGES {
        assert_eq!(get(addr, page).await, 200, "{page}");
    }
    assert_eq!(get(addr, CAPTIVE_PORTAL).await, 204, "{CAPTIVE_PORTAL}");
    assert_eq!(get(addr, UNLISTED).await, 404, "{UNLISTED}");
    server.shutdown().await.expect("relay stops");
}

/// Owed t9/104: a stranger's broken request is counted by iroh-relay as an
/// errored connection and leaves no line in the journal. The relay is the real
/// one, so an iroh-relay release that moves or renames the line turns this red.
#[tokio::test]
async fn a_strangers_broken_request_leaves_no_journal_line() {
    let captured = crate::Captured::default();
    let _guard = captured.install();
    let server = plain_relay().await;
    let addr = server.http_addr().expect("plain-HTTP listener");
    let errored = || server.metrics().server.http_connections_errored.get();
    assert_eq!(errored(), 0, "the control");

    let mut tcp = tokio::net::TcpStream::connect(addr).await.expect("connect");
    tcp.write_all(b"not a request\r\n\r\n").await.expect("send");
    let start = std::time::Instant::now();
    while errored() == 0 && start.elapsed() < PATIENCE {
        tokio::time::sleep(std::time::Duration::from_millis(10)).await;
    }
    assert_eq!(errored(), 1, "iroh-relay counts the broken request");
    server.shutdown().await.expect("relay stops");
    let journal = crate::relay_journal(&captured);
    let errors: Vec<_> = journal.iter().filter(|l| l.contains("ERROR")).collect();
    assert!(
        errors.is_empty(),
        "a stranger wrote to the journal: {errors:?}"
    );
}

#[tokio::test]
async fn the_tls_listener_serves_the_listed_pages_and_plain_http_only_the_portal_check() {
    let mut relay = testing::relay_config();
    relay.access = gate();
    let mut config = ServerConfig::default();
    config.relay = Some(relay);
    let server = Server::spawn(config).await.expect("relay spawns");
    let https = server.https_addr().expect("TLS listener");
    let http = server.http_addr().expect("plain-HTTP listener");

    for page in PAGES {
        assert_eq!(get_tls(https, page).await, 200, "{page} over TLS");
    }
    assert_eq!(get_tls(https, UNLISTED).await, 404, "{UNLISTED} over TLS");

    assert_eq!(get(http, CAPTIVE_PORTAL).await, 204, "{CAPTIVE_PORTAL}");
    for path in PAGES.into_iter().chain([UNLISTED]) {
        assert_eq!(get(http, path).await, 404, "{path} on plain HTTP");
    }
    server.shutdown().await.expect("relay stops");
}

#[tokio::test]
async fn the_relay_protocol_refuses_a_non_member_and_admits_a_member() {
    let server = plain_relay().await;
    let url: iroh::RelayUrl = format!("http://{}", server.http_addr().expect("listener"))
        .parse()
        .expect("relay url");
    let tls = CaTlsConfig::insecure_skip_verify()
        .client_config(Arc::new(rustls::crypto::ring::default_provider()))
        .expect("client config");
    let connect = |seed: u8| {
        let builder = iroh_relay::client::ClientBuilder::new(
            url.clone(),
            secret(seed),
            iroh::dns::DnsResolver::new(),
        )
        .tls_client_config(tls.clone());
        async move {
            tokio::time::timeout(PATIENCE, builder.connect())
                .await
                .expect("an answer in time")
        }
    };

    assert!(
        connect(STRANGER_SEED).await.is_err(),
        "a key outside the set must be refused"
    );
    let member = connect(MEMBER_SEED).await;
    assert!(member.is_ok(), "the member control: {:?}", member.err());
    drop(member);
    server.shutdown().await.expect("relay stops");
}
