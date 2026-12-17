// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! Cross-version iroh interop probe (tools/iroh-interop/README.md; first
//! run for record T13n). Built twice from this one file, once per pinned
//! lock (cargo cannot hold two semver-compatible iroh in one graph); run.sh
//! pairs a relay, an acceptor and a dialer of either build.
//!
//!   peer version                              prints the built iroh/noq/iroh-relay
//!   peer relay  <bind>                        plain-HTTP relay; prints READY <url> <versions>
//!   peer accept <relay_url> <addr_file> <mode> echoes bi streams + datagrams; logs ACCEPT <versions>,
//!                                             then KX <versions> kx=<group> per connection
//!   peer dial   <relay_url> <addr_file> <mode> prints RESULT ...; exit 0 iff the cell passes
//!
//! mode = relay-only (both ends clear their IP transports, so the relay
//! carries every byte) | direct (IP transports on, the acceptor's address
//! carries its IP addrs; the dialer must end on a selected IP path, which
//! exercises the cross-version path / NAT-traversal frames).

use std::time::{Duration, Instant};

use anyhow::{Context, Result, bail, ensure};
use iroh::endpoint::{Connection, RelayMode};
use iroh::{Endpoint, EndpointAddr, EndpointId, RelayMap, RelayUrl, SecretKey};
use iroh_relay::server::{RelayConfig, Server, ServerConfig};

const ALPN: &[u8] = b"proxenos-interop/1";
const STREAM_BYTES: usize = 256 * 1024;
const DATAGRAMS: usize = 20;
/// The dialer's exit status when no connection establishes within the 20 s
/// connect bound: what a dial to an endpoint id nobody holds does (the
/// negative control accepts this status alone).
const CONNECT_TIMED_OUT: i32 = 3;
/// The dialer's exit status when connect fails at once (an ALPN, relay,
/// handshake or crypto error): a broken dial, never a valid control failure.
const CONNECT_ERROR: i32 = 4;

fn versions() -> String {
    format!(
        "iroh={} noq={} iroh-relay={}",
        env!("PEER_IROH"),
        env!("PEER_NOQ"),
        env!("PEER_IROH_RELAY")
    )
}

fn pattern(n: usize, salt: u8) -> Vec<u8> {
    (0..n).map(|i| (i as u8).wrapping_mul(31).wrapping_add(salt)).collect()
}

async fn endpoint(url: &RelayUrl, relay_only: bool) -> Result<Endpoint> {
    let mut b = Endpoint::builder(iroh::endpoint::presets::Minimal)
        .secret_key(SecretKey::generate())
        .alpns(vec![ALPN.to_vec()])
        .relay_mode(RelayMode::Custom(RelayMap::from_iter([url.clone()])));
    if relay_only {
        b = b.clear_ip_transports();
    }
    Ok(b.bind().await?)
}

fn mode(arg: &str) -> Result<bool> {
    match arg {
        "relay-only" => Ok(true),
        "direct" => Ok(false),
        other => bail!("mode must be relay-only|direct, got {other}"),
    }
}

async fn echo(conn: Connection) {
    let dg = conn.clone();
    tokio::spawn(async move {
        while let Ok(d) = dg.read_datagram().await {
            let _ = dg.send_datagram(d);
        }
    });
    while let Ok((mut send, mut recv)) = conn.accept_bi().await {
        tokio::spawn(async move {
            if let Ok(buf) = recv.read_to_end(4 * STREAM_BYTES).await {
                let _ = send.write_all(&buf).await;
                let _ = send.finish();
                let _ = send.stopped().await;
            }
        });
    }
}

async fn round_trip(conn: &Connection, salt: u8) -> Result<()> {
    let (mut send, mut recv) = conn.open_bi().await?;
    let out = pattern(STREAM_BYTES, salt);
    send.write_all(&out).await?;
    send.finish()?;
    let back = tokio::time::timeout(Duration::from_secs(20), recv.read_to_end(4 * STREAM_BYTES))
        .await
        .context("echo timed out")??;
    ensure!(back == out, "echo mismatch ({} bytes back)", back.len());
    Ok(())
}

async fn datagrams(conn: &Connection) -> Result<usize> {
    for i in 0..DATAGRAMS {
        conn.send_datagram(bytes::Bytes::from(pattern(100, i as u8)))?;
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    let mut got = 0;
    let deadline = Instant::now() + Duration::from_secs(3);
    while got < DATAGRAMS {
        let left = deadline.saturating_duration_since(Instant::now());
        match tokio::time::timeout(left, conn.read_datagram()).await {
            Ok(Ok(_)) => got += 1,
            _ => break,
        }
    }
    Ok(got)
}

/// The key exchange group this end's handshake agreed (rustls's name for
/// it), read from noq's handshake data, which iroh does not re-export. A
/// failed downcast reports `undowncastable` and an absent group `none`,
/// never a group (run.sh reads either as an instrument fault).
fn kx(conn: &Connection) -> String {
    match conn
        .handshake_data()
        .map(|d| d.downcast::<noq::crypto::rustls::HandshakeData>())
    {
        Some(Ok(d)) => d
            .negotiated_key_exchange_group
            .map_or_else(|| "none".to_string(), |g| format!("{g:?}")),
        Some(Err(_)) => "undowncastable".to_string(),
        None => "none".to_string(),
    }
}

fn selected(conn: &Connection) -> &'static str {
    let paths = conn.paths();
    match paths.iter().find(|p| p.is_selected()) {
        Some(p) if p.is_ip() => "ip",
        Some(p) if p.is_relay() => "relay",
        Some(_) => "other",
        None => "none",
    }
}

#[tokio::main(flavor = "multi_thread", worker_threads = 2)]
async fn main() -> Result<()> {
    let args: Vec<String> = std::env::args().collect();
    match args.get(1).map(String::as_str) {
        Some("version") => {
            println!("{}", versions());
            Ok(())
        }
        Some("relay") => {
            let mut config = ServerConfig::default();
            config.relay = Some(RelayConfig::new(args[2].parse::<std::net::SocketAddr>()?));
            let server = Server::spawn(config).await?;
            let addr = server.http_addr().context("http listener")?;
            println!("READY http://{addr} {}", versions());
            std::future::pending::<()>().await;
            Ok(())
        }
        Some("accept") => {
            let url: RelayUrl = args[2].parse()?;
            let relay_only = mode(&args[4])?;
            let ep = endpoint(&url, relay_only).await?;
            tokio::time::timeout(Duration::from_secs(20), ep.online())
                .await
                .context("acceptor never came online (relay)")?;
            let mut lines = vec![ep.id().to_string(), url.to_string()];
            if !relay_only {
                lines.extend(ep.addr().ip_addrs().map(|a| a.to_string()));
            }
            // ACCEPT first, then the address file by rename: run.sh reads the
            // log as soon as the file appears, and must never see half a file.
            eprintln!("ACCEPT {} id={} mode={}", versions(), ep.id(), args[4]);
            let tmp = format!("{}.tmp", args[3]);
            std::fs::write(&tmp, lines.join("\n") + "\n")?;
            std::fs::rename(&tmp, &args[3])?;
            while let Some(incoming) = ep.accept().await {
                tokio::spawn(async move {
                    if let Ok(conn) = incoming.await {
                        eprintln!("KX {} kx={}", versions(), kx(&conn));
                        echo(conn).await;
                    }
                });
            }
            Ok(())
        }
        Some("dial") => {
            let url: RelayUrl = args[2].parse()?;
            let relay_only = mode(&args[4])?;
            let text = std::fs::read_to_string(&args[3])?;
            let mut lines = text.lines();
            let id: EndpointId = lines.next().context("id line")?.parse()?;
            let peer_url: RelayUrl = lines.next().context("relay line")?.parse()?;
            let mut addr = EndpointAddr::new(id).with_relay_url(peer_url);
            for l in lines {
                addr = addr.with_ip_addr(l.parse()?);
            }
            let ep = endpoint(&url, relay_only).await?;
            let t0 = Instant::now();
            let conn = match tokio::time::timeout(Duration::from_secs(20), ep.connect(addr, ALPN)).await {
                Ok(Ok(conn)) => conn,
                Ok(Err(e)) => {
                    eprintln!("CONNECT_ERROR {}: {e}", versions());
                    std::process::exit(CONNECT_ERROR);
                }
                Err(_) => {
                    eprintln!("CONNECT_TIMED_OUT {}: no connection in 20 s", versions());
                    std::process::exit(CONNECT_TIMED_OUT);
                }
            };
            let connect_ms = t0.elapsed().as_millis();
            // Each echo returns early on failure (no RESULT line, exit 1), so
            // the RESULT line's streams=2/2 is printed only after both passed.
            round_trip(&conn, 1).await.context("first round trip")?;
            let dgrams = datagrams(&conn).await?;
            // Give path selection time to settle (holepunch on loopback is fast).
            let want = if relay_only { "relay" } else { "ip" };
            let settle = Instant::now() + Duration::from_secs(15);
            while selected(&conn) != want && Instant::now() < settle {
                tokio::time::sleep(Duration::from_millis(200)).await;
            }
            let path = selected(&conn);
            round_trip(&conn, 2).await.context("second round trip (after settle)")?;
            // Every datagram must come back: on loopback all 20 did in each of
            // the 80 cells of the five recorded runs (2026-11-05/06, record
            // T13n's transcripts), and a loss reads as a failed cell, never as a
            // pass.
            let ok = path == want && dgrams == DATAGRAMS;
            println!(
                "RESULT {} mode={} connect_ms={connect_ms} streams=2/2 datagrams={dgrams}/{DATAGRAMS} selected={path} want={want} ok={ok} kx={}",
                versions(),
                args[4],
                kx(&conn)
            );
            conn.close(0u32.into(), b"done");
            ep.close().await;
            ensure!(ok, "path {path} (want {want}) or {dgrams}/{DATAGRAMS} datagrams");
            Ok(())
        }
        _ => bail!("usage: peer version | relay <bind> | accept <url> <file> <mode> | dial <url> <file> <mode>"),
    }
}
