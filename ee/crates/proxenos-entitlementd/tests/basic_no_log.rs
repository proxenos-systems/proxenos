// SPDX-License-Identifier: LicenseRef-Proxenos-Commercial
// Copyright 2026 Proxenos Systems PBC

//! Nothing on `/v1/basic/*` reaches a log (ADR 0028 rule 10). Alone in its file:
//! the collector is the process's one subscriber, because the database driver
//! logs from a thread of its own.

mod support;

use std::io::Write;
use std::net::SocketAddr;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use axum::body::Body;
use axum::http::StatusCode;
use support::{ACTIONS, Root, Service, serve_one};
use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};

#[derive(Clone, Default)]
struct Lines(Arc<Mutex<Vec<u8>>>);

impl Write for Lines {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        self.0.lock().expect("lines").extend_from_slice(bytes);
        Ok(bytes.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

#[tokio::test]
async fn the_free_routes_log_nothing_at_any_level() {
    let lines = Lines::default();
    let writer = lines.clone();
    tracing_subscriber::fmt()
        .with_max_level(tracing::Level::TRACE)
        .with_ansi(false)
        .with_writer(move || writer.clone())
        .init();

    let service = Service::start().await;
    let root = Root::new(0x21);
    let peer = service.fresh_peer();
    // What opening the store logged is no caller's. And the collector sees a
    // line of another thread, at the lowest level.
    std::thread::spawn(|| tracing::trace!("instrument"))
        .join()
        .expect("join");
    let before = std::mem::take(&mut *lines.0.lock().expect("lines"));
    let before = String::from_utf8(before).expect("utf-8");
    assert!(before.contains("instrument"), "{before}");

    let mut secrets = vec![root.pub_hex(), root.hash(), peer.to_string()];
    // Every action, then a voucher, a refused proof, a full allowance.
    for (path, action) in ACTIONS {
        let nonce = service.nonce().await;
        let answer = service
            .post_from(peer, path, root.request(action, &nonce))
            .await;
        secrets.extend([root.sign(action, &nonce), nonce]);
        // The last one deletes, so the renewal finds a row.
        assert_eq!(answer.status, StatusCode::OK, "{path}: {answer:?}");
    }
    let nonce = service.nonce().await;
    let refused = root.request(ACTIONS[0].1, &nonce);
    let refused = service.post_from(peer, ACTIONS[1].0, refused).await;
    assert_eq!(refused.status, StatusCode::UNAUTHORIZED);
    secrets.push(nonce);
    let unknown = service.voucher("/v1/basic/voucher", &root).await;
    assert_eq!(unknown.status, StatusCode::NOT_FOUND);
    service.act(&root, ACTIONS[0]).await;
    let voucher = service.voucher("/v1/basic/voucher", &root).await;
    assert_eq!(voucher.status, StatusCode::OK);
    loop {
        let answer = service
            .post_from(peer, "/v1/basic/nonce", Body::empty())
            .await;
        if answer.status == StatusCode::TOO_MANY_REQUESTS {
            break;
        }
    }

    // A paid mesh, a renewal without a row, a full table, then no table: the
    // answers of a fault. `busy` is in the unit tests of `basic_routes`.
    let (paid, absent) = (Root::new(0x22), Root::new(0x23));
    secrets.extend([paid.pub_hex(), paid.hash(), absent.pub_hex(), absent.hash()]);
    let comp = service.repo.insert_comp(&paid.hash(), None, 1_000).await;
    comp.expect("comp");
    let already = service.act(&paid, ACTIONS[0]).await;
    assert_eq!(already.json()["outcome"], "already_paid");
    let renewal = service.act(&absent, ACTIONS[1]).await;
    assert_eq!(renewal.error(), "not_registered");
    service.fill_table(4_000_000_000).await;
    let refused = service.act(&absent, ACTIONS[0]).await;
    assert_eq!(refused.error(), "registrations_full");
    sqlx::query("DROP TABLE basic_registrations")
        .execute(service.repo.pool())
        .await
        .expect("drop");
    for action in ACTIONS {
        assert_eq!(service.act(&root, action).await.error(), "internal");
    }
    let voucher = service.voucher("/v1/basic/voucher", &root).await;
    assert_eq!(voucher.error(), "internal");

    // Both memories full. On the paid routes each of these refusals logs a line.
    let full = async |path: &str, body: &str, sources: u32, error: &str| {
        for n in 0..200_000 {
            let peer = std::net::Ipv4Addr::from(0x0b00_0000 + n % sources);
            let answer = service.post_from(peer.into(), path, body.to_owned()).await;
            if answer.error() == error {
                return;
            }
        }
        panic!("{path} never answered {error}");
    };
    full("/v1/basic/nonce", "", 40_000, "nonce_capacity").await;
    full("/v1/basic/voucher", "junk", 100_000, "rate_limited").await;

    // Content that stops, on a paused clock: nothing here waits for the database.
    tokio::time::pause();
    for path in ACTIONS
        .map(|(path, _)| path)
        .into_iter()
        .chain(["/v1/basic/voucher"])
    {
        let (mut client, serving) = serve_one(&service.router, SocketAddr::new(peer, 40_000));
        let begun =
            format!("POST {path} HTTP/1.1\r\nhost: localhost\r\ncontent-length: 9\r\n\r\n{{");
        client.write_all(begun.as_bytes()).await.expect("write");
        let mut answer = String::new();
        tokio::time::timeout(
            Duration::from_secs(3600),
            client.read_to_string(&mut answer),
        )
        .await
        .expect("the connection is closed within the hour")
        .expect("read");
        assert!(answer.starts_with("HTTP/1.1 408 "), "{path}: {answer}");
        serving.abort();
    }

    let logged = String::from_utf8(lines.0.lock().expect("lines").clone()).expect("utf-8");
    for secret in &secrets {
        assert!(
            !logged.to_lowercase().contains(&secret.to_lowercase()),
            "{secret} is in the log: {logged}"
        );
    }
    assert_eq!(logged, "", "a line is a time beside a request");
}
