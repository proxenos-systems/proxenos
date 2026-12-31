// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC
//! proxd-mesh-probe — the scenario runner + evidence generator.
//!
//! Each subcommand runs one hypothesis in-process (deterministic, one command,
//! writes results/<H>.jsonl):
//!   h1  — cert admission over the after_handshake gate (the one-way door)
//!   h5  — proxd frames ride iroh (added next)
//!   h8  — lifecycle / kill-mid-stream (added next)
//!   h9  — provisioning + revocation via coord-cache (added next)
//!   h3a — local relay, zero-n0 (added next)
//!   h3b — n0 public relay wiring (added next)
//!
//! byzantion/1.1 (the mesh-phase entry gate; scenarios live in `m11.rs` and
//! drive the GRADUATED proxenos-ipc/mesh-cert seam, not the spike copies):
//!   m11-serve — the echo peer (long-running)
//!   m11-dial  — the M1.1 evidence run (writes results/M1.1.jsonl)
//!   m11-load  — H3c synthetic load (writes results/H3c.jsonl)

use std::collections::HashMap;
use std::sync::{Arc, Mutex, RwLock};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use futures_util::{SinkExt, StreamExt};
use iroh::endpoint::Connection;
use iroh::{Endpoint, SecretKey};
use rand_core::{OsRng, RngCore};
use tokio_util::codec::Framed;

use proxenos_proto::ipc::{
    ClientFrame, PingRequest, PingResponse, ServerFrame, client_frame, server_frame,
};

use iroh_mesh_spike::admission::AdmissionHook;
use iroh_mesh_spike::cert::{AuthorizedSet, MeshRoot};
use iroh_mesh_spike::coord::CoordCache;
use iroh_mesh_spike::results::Results;
use iroh_mesh_spike::transport::{IrohTransport, MeshConn, MeshTransport};
use iroh_mesh_spike::wire::{EchoFrame, FramedConn, MAX_FRAME_BYTES, build_codec};

const MESH_ALPN: &[u8] = b"proxenos-mesh/0";
const H5_ALPN: &[u8] = b"proxenos-h5/0";

#[tokio::main]
async fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let cmd = args.first().cloned().unwrap_or_default();
    let ok = match cmd.as_str() {
        "h1" => scenario_h1().await,
        "h5" => scenario_h5().await,
        "h8" => scenario_h8().await,
        "h9" => scenario_h9().await,
        "h4" => scenario_h4().await,
        "h3a" => scenario_h3a().await,
        "h3b" => scenario_h3b().await,
        "m11-serve" | "m11-dial" | "m11-load" => {
            let flags = match iroh_mesh_spike::m11::Flags::parse(&args[1..]) {
                Ok(f) => f,
                Err(e) => {
                    eprintln!("{cmd}: {e}");
                    std::process::exit(2);
                }
            };
            let result = match cmd.as_str() {
                "m11-serve" => iroh_mesh_spike::m11::serve(&flags).await.map(|()| true),
                "m11-dial" => iroh_mesh_spike::m11::dial(&flags).await,
                _ => iroh_mesh_spike::m11::load(&flags).await,
            };
            match result {
                Ok(ok) => ok,
                Err(e) => {
                    eprintln!("{cmd} failed: {e:#}");
                    false
                }
            }
        }
        other => {
            eprintln!(
                "unknown scenario {other:?}; try: h1 | h5 | h8 | h9 | h4 | h3a | h3b | \
                 m11-serve | m11-dial | m11-load"
            );
            false
        }
    };
    std::process::exit(if ok { 0 } else { 1 });
}

fn now_unix() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

fn random_secret() -> SecretKey {
    let mut seed = [0u8; 32];
    OsRng.fill_bytes(&mut seed);
    SecretKey::from_bytes(&seed)
}

fn id_of(sk: &SecretKey) -> [u8; 32] {
    *sk.public().as_bytes()
}

/// Accept loop that records, per remote peer, the number of application payload
/// bytes actually delivered to the mesh handler, and echoes frames back (H5).
fn spawn_echo_server(
    endpoint: Endpoint,
    bytes_by_peer: Arc<Mutex<HashMap<[u8; 32], usize>>>,
) -> tokio::task::JoinHandle<()> {
    tokio::spawn(async move {
        while let Some(incoming) = endpoint.accept().await {
            let map = bytes_by_peer.clone();
            tokio::spawn(async move {
                // A peer rejected at `after_handshake` never yields a Connection
                // here (the handshake future errors) — so its handler never runs
                // and it can deliver no application bytes.
                let conn = match incoming.await {
                    Ok(c) => c,
                    Err(_) => return,
                };
                let peer = *conn.remote_id().as_bytes();
                if let Ok((send, recv)) = conn.accept_bi().await {
                    let mut framed = FramedConn::from_stream(tokio::io::join(recv, send));
                    while let Ok(Some(frame)) = framed.recv::<EchoFrame>().await {
                        *map.lock().unwrap().entry(peer).or_insert(0) += frame.payload.len();
                        let _ = framed.send(&frame).await; // echo (H5)
                    }
                }
            });
        }
    })
}

async fn dial_timeout(
    t: &IrohTransport,
    addr: iroh::EndpointAddr,
    alpn: &[u8],
) -> anyhow::Result<Box<dyn MeshConn>> {
    tokio::time::timeout(Duration::from_secs(10), t.dial(addr, alpn))
        .await
        .map_err(|_| anyhow::anyhow!("dial timed out"))?
}

/// H1 — the one-way door. A phone-root P-256 DeviceCert admits a peer to the mesh
/// iff its EndpointId is in the validated, unrevoked membership set, and an
/// unauthorized / foreign-root peer is rejected at `after_handshake` BEFORE any
/// application data flows.
async fn scenario_h1() -> bool {
    let mut r = Results::new("H1");
    let now = now_unix();
    let far_future = now + 3600;

    // The phone root (software P-256 stand-in) and a distinct FOREIGN root.
    let root = MeshRoot::generate();
    let root_pub = root.root_public_sec1();
    let foreign_root = MeshRoot::generate();

    // Three endpoints: A authorized, B server/authorized, C unauthorized.
    let a_secret = random_secret();
    let b_secret = random_secret();
    let c_secret = random_secret();
    let (a_id, b_id, c_id) = (id_of(&a_secret), id_of(&b_secret), id_of(&c_secret));

    // The distinct future/0022 capability key slot (never the transport key).
    let cap = random_secret();
    let cap_pub_key = cap.public();
    let cap_pub = cap_pub_key.as_bytes();

    // A, B: valid certs from the real root. C: a cert from the FOREIGN root.
    let a_cert = root.mint(
        &a_id,
        "device-A",
        "user-1",
        "member",
        1,
        vec![],
        far_future,
        cap_pub,
    );
    let b_cert = root.mint(
        &b_id,
        "device-B",
        "user-1",
        "member",
        1,
        vec![],
        far_future,
        cap_pub,
    );
    let c_cert_foreign = foreign_root.mint(
        &c_id,
        "device-C",
        "attacker",
        "member",
        1,
        vec![],
        far_future,
        cap_pub,
    );

    // The membership set B enforces = certs validated against the REAL root.
    // C's foreign-root cert fails validation, so C never enters the set.
    let members = vec![a_cert, b_cert, c_cert_foreign];
    let auth = AuthorizedSet::from_state(&members, None, &root_pub, now);
    r.assert("H1.validated_member_count", 2u64, auth.len() as u64);
    r.assert_true("H1.authorized_a_in_set", auth.contains(&a_id));
    r.assert_true("H1.authorized_b_in_set", auth.contains(&b_id));
    r.assert("H1.foreign_root_cert_excluded", false, auth.contains(&c_id));

    // Server B, enforcing the set at after_handshake.
    let shared = Arc::new(RwLock::new(auth));
    let b_hook = AdmissionHook::new(shared.clone());
    let b =
        match IrohTransport::bind_local(b_secret, vec![MESH_ALPN.to_vec()], Some(b_hook.clone()))
            .await
        {
            Ok(b) => b,
            Err(e) => {
                r.note(format!("bind B failed: {e}"));
                return r.finish();
            }
        };
    let b_addr = b.dialable_addr().expect("b addr");
    let bytes_by_peer = Arc::new(Mutex::new(HashMap::<[u8; 32], usize>::new()));
    let server = spawn_echo_server(b.endpoint().clone(), bytes_by_peer.clone());

    // A (authorized, no hook) dials B, opens a mesh stream, and does a full
    // round-trip. Holding the connection + stream alive past the exchange (and
    // awaiting the echo) ensures B received the frame before close-on-drop.
    let a = IrohTransport::bind_local(a_secret, vec![MESH_ALPN.to_vec()], None)
        .await
        .expect("bind A");
    let mut a_hold: Option<(Box<dyn MeshConn>, FramedConn)> = None;
    let a_admitted = match dial_timeout(&a, b_addr.clone(), MESH_ALPN).await {
        Ok(conn) => {
            match conn.open_stream().await {
                Ok(stream) => {
                    let mut framed = FramedConn::from_stream(stream);
                    let _ = framed
                        .send(&EchoFrame {
                            kind: 0,
                            seq: 1,
                            payload: b"ping".to_vec(),
                        })
                        .await;
                    let echoed = matches!(
                        tokio::time::timeout(Duration::from_secs(3), framed.recv::<EchoFrame>())
                            .await,
                        Ok(Ok(Some(_)))
                    );
                    r.assert_true("H1.authorized_roundtrip_echo", echoed);
                    a_hold = Some((conn, framed));
                }
                Err(e) => r.note(format!("A open_stream: {e}")),
            }
            true
        }
        Err(e) => {
            r.note(format!("A dial error: {e}"));
            false
        }
    };
    r.assert_true("H1.authorized_admitted", a_admitted);

    // C (unauthorized, permissive/no hook) dials B and tries to intrude.
    let c = IrohTransport::bind_local(c_secret, vec![MESH_ALPN.to_vec()], None)
        .await
        .expect("bind C");
    // A dial that is refused during the handshake is the expected happy path;
    // if it does connect, C still must deliver no application bytes to B.
    if let Ok(conn) = dial_timeout(&c, b_addr.clone(), MESH_ALPN).await
        && let Ok(stream) = conn.open_stream().await
    {
        let mut framed = FramedConn::from_stream(stream);
        let _ = framed
            .send(&EchoFrame {
                kind: 0,
                seq: 99,
                payload: b"intrude".to_vec(),
            })
            .await;
    }

    // Let the server drain.
    tokio::time::sleep(Duration::from_millis(500)).await;

    let rejected = b_hook.rejected();
    let admitted = b_hook.admitted();
    r.assert_true("H1.unauthorized_refused_preauth", rejected.contains(&c_id));
    r.record("H1.reject_stage", "after_handshake");
    r.assert_true("H1.authorized_reached_server", admitted.contains(&a_id));

    let c_bytes = bytes_by_peer
        .lock()
        .unwrap()
        .get(&c_id)
        .copied()
        .unwrap_or(0);
    let a_bytes = bytes_by_peer
        .lock()
        .unwrap()
        .get(&a_id)
        .copied()
        .unwrap_or(0);
    r.assert("H1.app_bytes_from_unauthorized", 0u64, c_bytes as u64);
    r.assert_true("H1.app_bytes_from_authorized_gt0", a_bytes > 0);

    r.defer("H6.enclave_root_admits", "ios-secure-enclave-device");
    r.note("software P-256 root; iOS Secure-Enclave root deferred to M-ios");

    drop(a_hold); // held open through the byte-count checks above
    server.abort();
    r.finish()
}

/// A byte-transparent frame echo: reads each length-delimited frame body and
/// writes it back verbatim, so it works for ANY prost message (EchoFrame or the
/// real proxenos-proto ClientFrame/ServerFrame). This is the vendored codec
/// running on the server side too.
fn spawn_frame_echo_server(endpoint: Endpoint) -> tokio::task::JoinHandle<()> {
    tokio::spawn(async move {
        while let Some(incoming) = endpoint.accept().await {
            tokio::spawn(async move {
                let conn = match incoming.await {
                    Ok(c) => c,
                    Err(_) => return,
                };
                while let Ok((send, recv)) = conn.accept_bi().await {
                    tokio::spawn(async move {
                        let mut framed = Framed::new(tokio::io::join(recv, send), build_codec());
                        while let Some(Ok(bytes)) = framed.next().await {
                            if framed.send(bytes.freeze()).await.is_err() {
                                break;
                            }
                        }
                    });
                }
            });
        }
    })
}

/// H5 — proxd's exact frame model (vendored codec) rides an iroh bi-stream:
/// byte-identical echo, the same 16 MiB `FrameTooLarge` semantics, and a REAL
/// proxenos-proto ClientFrame/ServerFrame round-trip.
async fn scenario_h5() -> bool {
    match h5_run().await {
        Ok(passed) => passed,
        Err(e) => {
            eprintln!("H5 setup error: {e}");
            false
        }
    }
}

async fn h5_run() -> anyhow::Result<bool> {
    let mut r = Results::new("H5");

    let b = IrohTransport::bind_local(random_secret(), vec![H5_ALPN.to_vec()], None).await?;
    let b_addr = b.dialable_addr()?;
    let server = spawn_frame_echo_server(b.endpoint().clone());

    let a = IrohTransport::bind_local(random_secret(), vec![H5_ALPN.to_vec()], None).await?;
    let conn = dial_timeout(&a, b_addr, H5_ALPN).await?;

    // 1. Byte-identical echo of a spike EchoFrame.
    {
        let mut framed = FramedConn::from_stream(conn.open_stream().await?);
        let sent = EchoFrame {
            kind: 1,
            seq: 7,
            payload: b"hello proxenos frames".to_vec(),
        };
        framed.send(&sent).await?;
        let got: Option<EchoFrame> =
            tokio::time::timeout(Duration::from_secs(3), framed.recv()).await??;
        r.assert_true("H5.echo_byte_identical", got.as_ref() == Some(&sent));
    }

    // 2. Oversize (>16 MiB) rejected with the same MAX_FRAME_BYTES semantics proxd
    //    enforces — a send-side check, no bytes hit the wire.
    {
        let mut framed = FramedConn::from_stream(conn.open_stream().await?);
        let huge = EchoFrame {
            kind: 2,
            seq: 0,
            payload: vec![0u8; MAX_FRAME_BYTES + 1],
        };
        let rejected = framed
            .send(&huge)
            .await
            .err()
            .map(|e| e.is_frame_too_large())
            .unwrap_or(false);
        r.assert_true("H5.oversize_rejected", rejected);
    }

    // 3. A REAL proxenos-proto ClientFrame round-trips byte-identically over iroh.
    {
        let mut framed = FramedConn::from_stream(conn.open_stream().await?);
        let cf = ClientFrame {
            request_id: 42,
            body: Some(client_frame::Body::Ping(PingRequest {})),
        };
        framed.send(&cf).await?;
        let got: Option<ClientFrame> =
            tokio::time::timeout(Duration::from_secs(3), framed.recv()).await??;
        let ok = got
            .map(|g| g.request_id == 42 && matches!(g.body, Some(client_frame::Body::Ping(_))))
            .unwrap_or(false);
        r.assert_true("H5.real_clientframe_roundtrip", ok);
    }

    // 4. And a real ServerFrame (with a populated field) too.
    {
        let mut framed = FramedConn::from_stream(conn.open_stream().await?);
        let sf = ServerFrame {
            request_id: 42,
            body: Some(server_frame::Body::Ping(PingResponse {
                daemon_version: "spike-0.0.1".to_string(),
                sandbox_unavailable_reason: None,
            })),
        };
        framed.send(&sf).await?;
        let got: Option<ServerFrame> =
            tokio::time::timeout(Duration::from_secs(3), framed.recv()).await??;
        let ok = matches!(
            got.and_then(|g| g.body),
            Some(server_frame::Body::Ping(p)) if p.daemon_version == "spike-0.0.1"
        );
        r.assert_true("H5.real_serverframe_roundtrip", ok);
    }

    // 5. Throughput (round-trip-paced; informational). 32 x 1 MiB frames.
    {
        let mut framed = FramedConn::from_stream(conn.open_stream().await?);
        let chunk = vec![0xabu8; 1024 * 1024];
        let n: u64 = 32;
        let start = Instant::now();
        for i in 0..n {
            framed
                .send(&EchoFrame {
                    kind: 2,
                    seq: i,
                    payload: chunk.clone(),
                })
                .await?;
            let _: Option<EchoFrame> = framed.recv().await?;
        }
        let elapsed = start.elapsed().as_secs_f64();
        let mbps = if elapsed > 0.0 {
            (n as f64) / elapsed
        } else {
            0.0
        };
        r.record("H5.throughput_mbps_roundtrip_paced", format!("{mbps:.1}"));
    }

    drop(conn);
    server.abort();
    Ok(r.finish())
}

/// A server that registers each admitted connection by peer id and holds it open
/// (so the scenario can tear a revoked peer's connection down).
fn spawn_registering_server(
    endpoint: Endpoint,
    live: Arc<Mutex<HashMap<[u8; 32], Connection>>>,
) -> tokio::task::JoinHandle<()> {
    tokio::spawn(async move {
        while let Some(incoming) = endpoint.accept().await {
            let live = live.clone();
            tokio::spawn(async move {
                let conn = match incoming.await {
                    Ok(c) => c,
                    Err(_) => return, // rejected at after_handshake
                };
                let peer = *conn.remote_id().as_bytes();
                live.lock().unwrap().insert(peer, conn.clone());
                let _ = conn.closed().await;
                live.lock().unwrap().remove(&peer);
            });
        }
    })
}

/// Monotonic rebuild: build the candidate `AuthorizedSet` from the cache snapshot
/// and apply it only if its revocation seq does not regress (the consumer refuses
/// a rollback — the untrusted cache cannot replay stale state to un-revoke a peer).
fn rebuild(shared: &Arc<RwLock<AuthorizedSet>>, coord: &CoordCache, root_pub: &[u8], now: u64) {
    let candidate = AuthorizedSet::from_state(coord.certs(), coord.revocation(), root_pub, now);
    let mut cur = shared.write().unwrap();
    if candidate.revocation_seq() >= cur.revocation_seq() {
        *cur = candidate;
    }
}

/// H9 — provisioning + revocation distributed through the untrusted coord-cache.
/// Distinct from H1 (enforcement at connection time): H9 proves the *distribution*
/// of who is authorized — provision -> dial -> admit, and revoke -> refuse + tear
/// down — plus tamper detection and rollback (monotonicity) resistance.
async fn scenario_h9() -> bool {
    match h9_run().await {
        Ok(passed) => passed,
        Err(e) => {
            eprintln!("H9 setup error: {e}");
            false
        }
    }
}

async fn h9_run() -> anyhow::Result<bool> {
    let mut r = Results::new("H9");
    let now = now_unix();
    let ff = now + 3600;
    let root = MeshRoot::generate();
    let root_pub = root.root_public_sec1();
    let cap = random_secret();
    let cap_pub_key = cap.public();
    let cap_pub = cap_pub_key.as_bytes();

    let mut coord = CoordCache::new();
    let shared = Arc::new(RwLock::new(AuthorizedSet::default()));
    let hook = AdmissionHook::new(shared.clone());
    let b = IrohTransport::bind_local(
        random_secret(),
        vec![MESH_ALPN.to_vec()],
        Some(hook.clone()),
    )
    .await?;
    let b_addr = b.dialable_addr()?;
    let live: Arc<Mutex<HashMap<[u8; 32], Connection>>> = Arc::new(Mutex::new(HashMap::new()));
    let server = spawn_registering_server(b.endpoint().clone(), live.clone());

    // --- Provision device D ---
    let d_secret = random_secret();
    let d_id = id_of(&d_secret);
    let d_cert = root.mint(
        &d_id,
        "device-D",
        "user-1",
        "member",
        1,
        vec![],
        ff,
        cap_pub,
    );
    coord.ingest_cert(d_cert);
    rebuild(&shared, &coord, &root_pub, now);
    r.assert_true(
        "H9.provisioned_in_set",
        shared.read().unwrap().contains(&d_id),
    );

    // D dials B -> admitted (registered on B).
    let d = IrohTransport::bind_local(d_secret, vec![MESH_ALPN.to_vec()], None).await?;
    let d_conn = dial_timeout(&d, b_addr.clone(), MESH_ALPN).await?;
    tokio::time::sleep(Duration::from_millis(300)).await;
    r.assert_true(
        "H9.admit_after_provision",
        live.lock().unwrap().contains_key(&d_id),
    );

    // --- Revoke D (seq 1) ---
    coord.set_revocation(root.sign_revocation(1, &[d_id]));
    rebuild(&shared, &coord, &root_pub, now);
    r.assert(
        "H9.revoked_removed_from_set",
        false,
        shared.read().unwrap().contains(&d_id),
    );

    // Daemon tears down revoked peers' live connections.
    {
        let set = shared.read().unwrap();
        for (peer, c) in live.lock().unwrap().iter() {
            if !set.contains(peer) {
                c.close(2u32.into(), b"revoked");
            }
        }
    }
    let closed = tokio::time::timeout(Duration::from_secs(3), d_conn.closed())
        .await
        .is_ok();
    r.assert_true("H9.existing_conn_closed_on_revoke", closed);

    // D re-dials -> refused at after_handshake (new dial after revoke).
    let _ = dial_timeout(&d, b_addr.clone(), MESH_ALPN).await;
    tokio::time::sleep(Duration::from_millis(300)).await;
    r.assert_true("H9.refuse_after_revoke", hook.rejected().contains(&d_id));

    // --- Tamper: device E, cert corrupted in the cache -> never admitted ---
    let e_secret = random_secret();
    let e_id = id_of(&e_secret);
    let e_cert = root.mint(
        &e_id,
        "device-E",
        "user-1",
        "member",
        1,
        vec![],
        ff,
        cap_pub,
    );
    coord.ingest_cert(e_cert);
    coord.tamper_last_cert();
    rebuild(&shared, &coord, &root_pub, now);
    r.assert(
        "H9.tamper_detected",
        false,
        shared.read().unwrap().contains(&e_id),
    );

    // --- Monotonicity: an older revocation (seq 0) must not roll back the revoke ---
    coord.set_revocation(root.sign_revocation(0, &[]));
    rebuild(&shared, &coord, &root_pub, now);
    r.assert(
        "H9.revocation_seq_monotonic",
        false,
        shared.read().unwrap().contains(&d_id),
    );
    r.record(
        "H9.current_revocation_seq",
        shared.read().unwrap().revocation_seq(),
    );

    server.abort();
    Ok(r.finish())
}

// ---------------------------------------------------------------------------
// H8 — lifecycle mechanics (runnable now); real-network kill/idle staged.
// ---------------------------------------------------------------------------

type CloseMap = Arc<Mutex<HashMap<[u8; 32], (String, Instant)>>>;

fn spawn_close_capturing_server(
    endpoint: Endpoint,
    closes: CloseMap,
) -> tokio::task::JoinHandle<()> {
    tokio::spawn(async move {
        while let Some(incoming) = endpoint.accept().await {
            let closes = closes.clone();
            tokio::spawn(async move {
                let conn = match incoming.await {
                    Ok(c) => c,
                    Err(_) => return,
                };
                let peer = *conn.remote_id().as_bytes();
                let cause = conn.closed().await;
                closes
                    .lock()
                    .unwrap()
                    .insert(peer, (cause.to_string(), Instant::now()));
            });
        }
    })
}

async fn wait_for_close(
    closes: &CloseMap,
    id: &[u8; 32],
    timeout: Duration,
) -> Option<(String, Instant)> {
    let start = Instant::now();
    loop {
        if let Some(v) = closes.lock().unwrap().get(id).cloned() {
            return Some(v);
        }
        if start.elapsed() > timeout {
            return None;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
}

async fn scenario_h8() -> bool {
    match h8_run().await {
        Ok(p) => p,
        Err(e) => {
            eprintln!("H8 setup error: {e}");
            false
        }
    }
}

async fn h8_run() -> anyhow::Result<bool> {
    let mut r = Results::new("H8");
    let b = IrohTransport::bind_local(random_secret(), vec![MESH_ALPN.to_vec()], None).await?;
    let b_addr = b.dialable_addr()?;
    let closes: CloseMap = Arc::new(Mutex::new(HashMap::new()));
    let server = spawn_close_capturing_server(b.endpoint().clone(), closes.clone());

    // Case 1 — clean application close (distinct code + reason). This is the one
    // presence signal that IS fast + informative: proxd can drive graceful
    // shutdown / handoff off it.
    let a1 = IrohTransport::bind_local(random_secret(), vec![MESH_ALPN.to_vec()], None).await?;
    let a1_id = a1.id();
    let c1 = dial_timeout(&a1, b_addr.clone(), MESH_ALPN).await?;
    let _s1 = c1.open_stream().await?;
    tokio::time::sleep(Duration::from_millis(200)).await;
    let t_close = Instant::now();
    c1.close(7, b"app-bye");
    let clean = wait_for_close(&closes, &a1_id, Duration::from_secs(5)).await;
    r.assert_true("H8.clean_close_detected_fast", clean.is_some());
    if let Some((cause1, obs1)) = &clean {
        r.record("H8.clean_close_cause", cause1.clone());
        r.record(
            "H8.clean_close_detect_ms",
            obs1.duration_since(t_close).as_millis() as u64,
        );
    }
    drop(c1);

    // Case 2 — abrupt endpoint loss (≈ process crash: drop the whole endpoint
    // with no graceful close). THE finding: iroh does no liveness detection, so
    // B does NOT learn the peer vanished within a short window — presence must be
    // built ABOVE iroh (keepalive/idle-timeout). Recorded, not asserted-against.
    let a2 = IrohTransport::bind_local(random_secret(), vec![MESH_ALPN.to_vec()], None).await?;
    let a2_id = a2.id();
    let c2 = dial_timeout(&a2, b_addr.clone(), MESH_ALPN).await?;
    let s2 = c2.open_stream().await?;
    tokio::time::sleep(Duration::from_millis(200)).await;
    drop(s2);
    drop(c2);
    drop(a2);
    let crashed_detected = wait_for_close(&closes, &a2_id, Duration::from_secs(3)).await;
    r.record(
        "H8.abrupt_loss_detected_within_3s",
        crashed_detected.is_some(),
    );
    r.assert_true(
        "H8.abrupt_loss_needs_presence_layer",
        crashed_detected.is_none(),
    );

    r.note("finding: a graceful close is fast + carries an informative cause (code/reason); an abrupt endpoint loss is NOT surfaced quickly — iroh does no liveness detection (its documented non-goal), so proxd owns presence/keepalive above it");
    r.defer(
        "H8.idle_timeout_eventual_detection_ms",
        "fleet-real-network",
    );
    r.defer(
        "H8.true_kill_peer_gone_vs_network_pull",
        "fleet-real-network",
    );

    server.abort();
    Ok(r.finish())
}

// ---------------------------------------------------------------------------
// H4 — metadata/observability plumbing (present now); measured values staged.
// ---------------------------------------------------------------------------

async fn scenario_h4() -> bool {
    match h4_run().await {
        Ok(p) => p,
        Err(e) => {
            eprintln!("H4 setup error: {e}");
            false
        }
    }
}

async fn h4_run() -> anyhow::Result<bool> {
    let mut r = Results::new("H4");
    let b = IrohTransport::bind_local(random_secret(), vec![MESH_ALPN.to_vec()], None).await?;
    let b_addr = b.dialable_addr()?;
    let server = spawn_frame_echo_server(b.endpoint().clone());
    let a = IrohTransport::bind_local(random_secret(), vec![MESH_ALPN.to_vec()], None).await?;
    let conn = dial_timeout(&a, b_addr, MESH_ALPN).await?;

    let path = conn.path();
    r.record("H4.path_kind", path.path_kind.clone());
    r.assert_true(
        "H4.path_metrics_plumbing_present",
        serde_json::to_string(&path).is_ok(),
    );

    // The zero-knowledge audit surface, enumerated (design facts recorded now;
    // measured under real NAT/relay at the fleet milestone).
    let meta = iroh_mesh_spike::metrics::MetadataExposure {
        setup_touches_relay: Some(true),
        direct_reveals_peer_ip: Some(true),
        discovery_kind: "static/direct (offline)".to_string(),
        contacted_n0_defaults: Some(false),
    };
    r.assert_true(
        "H4.metadata_exposure_plumbing_present",
        serde_json::to_string(&meta).is_ok(),
    );
    r.record("H4.discovery_kind", meta.discovery_kind.clone());
    r.record(
        "H4.contacted_n0_defaults_this_run",
        meta.contacted_n0_defaults.unwrap(),
    );
    r.note("audit: a relay sees the connection graph + node ids (not data); a direct connection reveals peer IPs; setup metadata touches the home relay even for eventually-direct connections");
    r.defer("H4.measured_rtt_ms", "fleet-real-network");
    r.defer(
        "H4.measured_first_byte_vs_direct_upgrade",
        "fleet-real-network",
    );
    r.defer("H4.measured_direct_ratio", "fleet-real-network");

    drop(conn);
    server.abort();
    Ok(r.finish())
}

// ---------------------------------------------------------------------------
// H3a — zero-n0 connectivity (now); self-hosted relay + pcap staged.
// ---------------------------------------------------------------------------

async fn scenario_h3a() -> bool {
    match h3a_run().await {
        Ok(p) => p,
        Err(e) => {
            eprintln!("H3a setup error: {e}");
            false
        }
    }
}

async fn h3a_run() -> anyhow::Result<bool> {
    let mut r = Results::new("H3a");
    // Zero-n0 by construction: the Minimal preset adds no n0 discovery,
    // RelayMode::Disabled adds no n0 relay, addressing is direct.
    let b = IrohTransport::bind_local(random_secret(), vec![MESH_ALPN.to_vec()], None).await?;
    let b_addr = b.dialable_addr()?;
    let server = spawn_frame_echo_server(b.endpoint().clone());
    let a = IrohTransport::bind_local(random_secret(), vec![MESH_ALPN.to_vec()], None).await?;
    let conn = dial_timeout(&a, b_addr, MESH_ALPN).await?;
    let mut framed = FramedConn::from_stream(conn.open_stream().await?);
    framed
        .send(&EchoFrame {
            kind: 0,
            seq: 1,
            payload: b"zero-n0".to_vec(),
        })
        .await?;
    let got: Option<EchoFrame> =
        tokio::time::timeout(Duration::from_secs(3), framed.recv()).await??;
    r.assert_true("H3a.connected_zero_n0", got.is_some());
    r.record("H3a.relay_mode", "Disabled");
    r.record("H3a.discovery", "none (static/direct)");
    r.record("H3a.preset", "Minimal (no n0 services)");
    r.note(
        "all local scenarios already run zero-n0: no n0 relay, no n0 discovery, direct addressing",
    );
    r.defer(
        "H3a.self_hosted_iroh_relay_custom_pcap",
        "graduation-relay-process",
    );

    drop(conn);
    server.abort();
    Ok(r.finish())
}

// ---------------------------------------------------------------------------
// H3b — n0 relay/discovery wiring (bind now); NAT fallback numbers staged.
// ---------------------------------------------------------------------------

async fn scenario_h3b() -> bool {
    match h3b_run().await {
        Ok(p) => p,
        Err(e) => {
            eprintln!("H3b setup error: {e}");
            false
        }
    }
}

async fn h3b_run() -> anyhow::Result<bool> {
    let mut r = Results::new("H3b");
    let bind = tokio::time::timeout(
        Duration::from_secs(10),
        IrohTransport::bind_n0(random_secret(), vec![MESH_ALPN.to_vec()]),
    )
    .await;
    let bind_ok = matches!(bind, Ok(Ok(_)));
    r.record("H3b.n0_preset_bind_ok", bind_ok);
    r.note("N0 preset = n0 relays + n0 DNS discovery; bind returns promptly (relay ping is background). Real relay-fallback-over-NAT numbers are fleet-gated.");
    r.defer("H3b.relay_fallback_over_nat", "fleet-real-network");
    r.defer("H3b.direct_upgrade_after_relay", "fleet-real-network");
    Ok(r.finish())
}
