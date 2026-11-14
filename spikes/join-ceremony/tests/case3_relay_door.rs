// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! Case 3: how a snapshot could be submitted to the hosted relay by a
//! machine that is not yet in the relay's copy (the relay rule, the PRD's D3).
//!
//! Read first (RESULTS.md has the anchors): the embedded `iroh-relay` 1.4.1
//! server's route table is fixed at `Server::spawn` and its route builder is
//! `pub(super)`, so agora cannot add a route to it. Two runs here:
//!
//! - **3a, the route probe.** The live loopback relay answers its fixed routes
//!   and nothing else: `GET /healthz` is served, while `GET` and `POST` on a
//!   would-be door path, and `POST` on a served path, are 404.
//! - **3b, the door as its OWN listener.** The smallest door that shows the
//!   mechanism: a separate iroh endpoint (its own key, loopback only, one
//!   spike ALPN) whose admission admits any handshake, and whose one request
//!   is `{voucher token, snapshot bytes}`. It verifies the voucher against the
//!   pinned issuer, resolves the voucher's root to an EXISTING slot (never
//!   creating one), and hands the bytes to that slot's standing install gate
//!   through its public `CoordInstallSink::publish`, with the submitter's
//!   TLS-verified endpoint id as the publisher (so H3's self-inclusion clause
//!   still applies). Then the joining machine connects to the relay in the
//!   ordinary way and is admitted: the admission rule is untouched. The
//!   refusals the PRD's milestone 4 names (another root, an older snapshot,
//!   an oversized one) and the door's own bounds (no slot, a publisher outside
//!   the snapshot, the per-root rate) are each run beside the accepted
//!   submission.
//!
//! The door's wire and its numbers (the cap, the rate) are the spike's, not
//! a proposal: they show that bounds are needed and where they sit. The
//! numbers are marked unmeasured in RESULTS.md.

mod common;

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use common::hosted::*;
use common::*;
use prost::Message as _;
use proxenos_ipc::{MembershipView, MeshId, MeshTransport as _};
use proxenos_mesh::coord_server::{CoordInstallSink as _, InstallDisposition};
use proxenos_mesh::endpoint::bind_endpoint_view;
use proxenos_mesh::load_or_create_transport_key;
use proxenos_mesh_cert::{MeshRoot, decode_token, verify_voucher};
use tempfile::TempDir;
use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};

const COORD: &str = "00000000-0000-4000-8000-0000000000c1";
const FIRST: &str = "00000000-0000-4000-8000-0000000000a1";
const JOINER: &str = "00000000-0000-4000-8000-0000000000f1";

const DOOR_ALPN: &[u8] = b"spike/join-submit/0";
/// The spike's size cap (UNMEASURED as a policy; a 5-member snapshot is
/// 1,581 bytes, measured by the PRD).
const DOOR_MAX_SNAPSHOT: usize = 16 * 1024;
/// The spike's per-root rate on door B: submissions per root over the rig's
/// life, charged once a submission names an existing slot (UNMEASURED; small
/// so the run reaches it: door B's third charged submission is refused).
/// Door A's is loose so its arms reach the gate.
const DOOR_B_PER_ROOT: u32 = 2;
const DOOR_A_PER_ROOT: u32 = 8;

// ---- 3a ---------------------------------------------------------------------

async fn http(addr: std::net::SocketAddr, method: &str, path: &str) -> String {
    let mut s = tokio::net::TcpStream::connect(addr).await.expect("connect");
    let body = if method == "POST" { "x" } else { "" };
    let req = format!(
        "{method} {path} HTTP/1.1\r\nHost: {addr}\r\nConnection: close\r\nContent-Length: {}\r\n\r\n{body}",
        body.len()
    );
    s.write_all(req.as_bytes()).await.expect("write");
    let mut out = Vec::new();
    let _ = tokio::time::timeout(PATIENCE, s.read_to_end(&mut out)).await;
    String::from_utf8_lossy(&out)
        .lines()
        .next()
        .unwrap_or("")
        .to_string()
}

#[tokio::test(flavor = "multi_thread")]
async fn the_embedded_relay_serves_its_fixed_routes_and_404s_a_door_path() {
    capture_logs();
    let dir = TempDir::new().unwrap();
    let hosted = Hosted::start(dir.path()).await;
    let addr = hosted.server.http_addr().unwrap();
    let rows = [
        ("GET", "/healthz"),
        ("GET", "/generate_204"),
        ("POST", "/healthz"),
        ("GET", "/v1/submit"),
        ("POST", "/v1/submit"),
        ("POST", "/relay"),
    ];
    let mut table = String::new();
    let mut lines = HashMap::new();
    for (m, p) in rows {
        let line = http(addr, m, p).await;
        table.push_str(&format!("{m} {p} -> {line}\n"));
        lines.insert((m, p), line);
    }
    show("3a relay routes", &table);
    assert!(
        lines[&("GET", "/healthz")].contains("200"),
        "a fixed route is served (control)"
    );
    assert!(lines[&("GET", "/v1/submit")].contains("404"));
    assert!(lines[&("POST", "/v1/submit")].contains("404"));
    assert!(
        lines[&("POST", "/healthz")].contains("404"),
        "routes are keyed by method too"
    );
    hosted.stop();
}

// ---- 3b ---------------------------------------------------------------------

fn row(table: &mut String, label: &str, reply: &str) {
    table.push_str(&format!("{label:<44} -> {reply}\n"));
}

/// The door's admission: any handshake. The door is reachable by a machine
/// that is not yet a member BY DESIGN; its security is the voucher, the
/// root's signature and the bounds below, never who connected.
#[derive(Debug)]
struct AdmitAny;
impl MembershipView for AdmitAny {
    fn admits(&self, _id: &MeshId) -> bool {
        true
    }
}

struct DoorBook {
    limit: u32,
    per_root: HashMap<[u8; 32], u32>,
    /// The bounded refusal record (the last 32 reasons).
    refusals: Vec<String>,
}

impl DoorBook {
    fn refuse(&mut self, reason: String) -> String {
        if self.refusals.len() == 32 {
            self.refusals.remove(0);
        }
        self.refusals.push(reason.clone());
        format!("refused: {reason}")
    }
}

async fn read_chunk(
    s: &mut (dyn proxenos_ipc::MeshStream + '_),
    cap: usize,
) -> Result<Vec<u8>, String> {
    let n = s.read_u32().await.map_err(|e| format!("read: {e}"))? as usize;
    if n > cap {
        return Err(format!("oversized: {n} bytes > {cap}"));
    }
    let mut buf = vec![0u8; n];
    s.read_exact(&mut buf)
        .await
        .map_err(|e| format!("read: {e}"))?;
    Ok(buf)
}

/// One submission: the door's whole logic.
async fn door_handle(
    hosted: &Hosted,
    book: &Mutex<DoorBook>,
    submitter: [u8; 32],
    named_check: bool,
    stream: &mut (dyn proxenos_ipc::MeshStream + '_),
) -> String {
    // 1. The voucher (bounded), verified offline against the pinned issuer.
    let token = match read_chunk(stream, 4096).await {
        Ok(t) => t,
        Err(e) => return book.lock().unwrap().refuse(e),
    };
    // 2. The snapshot, size-capped BEFORE any verification work.
    let snapshot = match read_chunk(stream, DOOR_MAX_SNAPSHOT).await {
        Ok(s) => s,
        Err(e) => return book.lock().unwrap().refuse(e),
    };
    let voucher = match decode_token(&String::from_utf8_lossy(&token)) {
        Ok(v) => v,
        Err(e) => {
            return book
                .lock()
                .unwrap()
                .refuse(format!("voucher: {}", e.reason()));
        }
    };
    let issuer = hosted.issuer.public_sec1();
    let verified = match verify_voucher(&voucher, &[issuer.as_slice()], now_unix()) {
        Ok(v) => v,
        Err(e) => {
            return book
                .lock()
                .unwrap()
                .refuse(format!("voucher: {}", e.reason()));
        }
    };
    // 3. The root's EXISTING slot; the door never creates one.
    let Some(slot) = hosted
        .registry
        .resolve_by_authority(verified.root_pub_sec1())
    else {
        return book.lock().unwrap().refuse("no slot for this root".into());
    };
    // 4. The per-root rate, charged before the signature check.
    {
        let mut b = book.lock().unwrap();
        let limit = b.limit;
        let used = b.per_root.entry(slot.root_pub_hash()).or_insert(0);
        if *used >= limit {
            return b.refuse("per-root rate".into());
        }
        *used += 1;
    }
    // 4b. Policy B only: the submitter (TLS-verified) must be named by the
    //     snapshot it submits. The gate's own H3 clause runs only while a slot
    //     is EMPTY (`store.rs` :270-284), so on a filled slot a door that wants
    //     this must check it itself; it costs a second verification, bounded
    //     by the cap and the rate above.
    if named_check {
        let named = proxenos_mesh_cert::SignedSnapshot::decode(snapshot.as_slice())
            .ok()
            .and_then(|snap| {
                proxenos_mesh_cert::AuthorizedSet::from_snapshot(
                    &snap,
                    verified.root_pub_sec1(),
                    now_unix(),
                    proxenos_mesh_cert::VerifierPolicy::AllowDevSoftware,
                )
                .ok()
            })
            .is_some_and(|set| set.contains(&submitter));
        if !named {
            return book
                .lock()
                .unwrap()
                .refuse("submitter not named by the snapshot".into());
        }
    }
    // 5. The standing ingest: verify against the slot's root, install iff
    //    greater (H3's self-inclusion runs only on an EMPTY slot).
    match slot.publish(submitter, snapshot).await {
        InstallDisposition::Installed { epoch } => format!("installed epoch {epoch}"),
        other => book.lock().unwrap().refuse(format!("{other:?}")),
    }
}

/// Spawn the door's accept loop; it ends when the rig drops the transport.
async fn start_door(
    dir: &std::path::Path,
    hosted: Arc<Hosted>,
    name: &str,
    named_check: bool,
    limit: u32,
) -> (Arc<proxenos_ipc::IrohTransport>, Arc<Mutex<DoorBook>>) {
    let key = load_or_create_transport_key(&dir.join(name).join("transport.key")).unwrap();
    let door = Arc::new(
        bind_endpoint_view(
            &key,
            vec![DOOR_ALPN.to_vec()],
            &[],
            Arc::new(AdmitAny),
            true,
            false,
        )
        .await
        .unwrap(),
    );
    let book = Arc::new(Mutex::new(DoorBook {
        limit,
        per_root: HashMap::new(),
        refusals: Vec::new(),
    }));
    {
        let door = door.clone();
        let book = book.clone();
        tokio::spawn(async move {
            while let Ok(conn) = door.accept().await {
                let hosted = hosted.clone();
                let book = book.clone();
                tokio::spawn(async move {
                    let submitter = conn.peer_id();
                    if let Ok(mut s) = conn.accept_stream().await {
                        let reply =
                            door_handle(&hosted, &book, submitter, named_check, s.as_mut()).await;
                        let _ = s.write_u32(reply.len() as u32).await;
                        let _ = s.write_all(reply.as_bytes()).await;
                        let _ = s.shutdown().await;
                        let _ = conn.closed().await;
                    }
                });
            }
        });
    }
    (door, book)
}

/// A submitter: its own endpoint (no relay), dialing the door directly.
async fn submit(
    key_dir: &std::path::Path,
    door: &proxenos_ipc::IrohTransport,
    token: &str,
    snapshot: &[u8],
) -> String {
    let key = load_or_create_transport_key(&key_dir.join("mesh/transport.key")).unwrap();
    // The submitter's own hook must admit the door's endpoint.
    let t = bind_endpoint_view(
        &key,
        vec![DOOR_ALPN.to_vec()],
        &[],
        Arc::new(AdmitAny),
        true,
        false,
    )
    .await
    .unwrap();
    let conn = t
        .dial(door.local_id(), &door.bound_sockets(), DOOR_ALPN)
        .await
        .expect("door dial");
    let mut s = conn.open_stream().await.unwrap();
    s.write_u32(token.len() as u32).await.unwrap();
    s.write_all(token.as_bytes()).await.unwrap();
    s.write_u32(snapshot.len() as u32).await.unwrap();
    s.write_all(snapshot).await.unwrap();
    s.flush().await.unwrap();
    let mut out = String::new();
    match tokio::time::timeout(PATIENCE, async {
        let n = s.read_u32().await?;
        let mut buf = vec![0u8; n as usize];
        s.read_exact(&mut buf).await?;
        Ok::<_, std::io::Error>(String::from_utf8_lossy(&buf).into_owned())
    })
    .await
    {
        Ok(Ok(r)) => out.push_str(&r),
        Ok(Err(e)) => out.push_str(&format!("io: {e}")),
        Err(_) => out.push_str("timed out"),
    }
    conn.close(0, b"done");
    out
}

#[tokio::test(flavor = "multi_thread")]
async fn a_door_on_its_own_listener_installs_a_newer_snapshot_and_the_joiner_is_then_admitted() {
    capture_logs();
    let dir = TempDir::new().unwrap();
    let hosted = Arc::new(Hosted::start(dir.path()).await);
    let root = MeshRoot::generate();
    let other_root = MeshRoot::generate();
    let unslotted_root = MeshRoot::generate();
    let token = hosted.token(&root);

    let first_id = key_id(&dir.path().join("first"));
    let joiner_id = key_id(&dir.path().join("joiner"));
    let outsider_id = key_id(&dir.path().join("outsider"));
    let s1 = snapshot_bytes(&root, 1, &[(hosted.coord_id, COORD), (first_id, FIRST)]);
    let s2 = snapshot_bytes(
        &root,
        2,
        &[
            (hosted.coord_id, COORD),
            (first_id, FIRST),
            (joiner_id, JOINER),
        ],
    );
    let set1 = set_from(&s1, &root.root_public_sec1());
    let set2 = set_from(&s2, &root.root_public_sec1());

    // The slot exists and is filled at epoch 1 (case 2's path: warming
    // admit, fetch, publish).
    let first = hosted
        .seat(&dir.path().join("first"), Some(&token), set1)
        .await;
    assert!(relay_connected(&first).await);
    let conn = dial_coord_via_relay(&first, &hosted).await.unwrap();
    request(conn.as_ref(), fetch(&root.root_public_sec1(), 1))
        .await
        .unwrap();
    let r = request(conn.as_ref(), publish(&s1)).await.unwrap();
    assert!(format!("{:?}", r.body).contains("Installed"));
    let slot = hosted
        .registry
        .resolve_by_authority(&root.root_public_sec1())
        .unwrap();

    // The joiner is denied by the relay (case 2's finding, re-shown here).
    let joiner = hosted
        .seat(&dir.path().join("joiner"), Some(&token), set2.clone())
        .await;
    let before = relay_error(&joiner).await;
    assert!(
        before
            .as_deref()
            .is_some_and(|e| e.contains("not in mesh membership"))
    );
    drop(joiner);

    // Door B checks that the submitter is named; door A runs the gate only.
    let (door, book) =
        start_door(dir.path(), hosted.clone(), "door-b", true, DOOR_B_PER_ROOT).await;
    let (door_a, _book_a) =
        start_door(dir.path(), hosted.clone(), "door-a", false, DOOR_A_PER_ROOT).await;
    let jdir = dir.path().join("joiner");
    let mut table = String::new();

    // Refusals, each beside the accepted submission below.
    let oversized = vec![0u8; DOOR_MAX_SNAPSHOT + 1];
    let r_over = submit(&jdir, &door, &token, &oversized).await;
    row(&mut table, "oversized snapshot", &r_over);
    let r_badtok = submit(&jdir, &door, "not-a-voucher", &s2).await;
    row(&mut table, "undecodable voucher", &r_badtok);
    let r_noslot = submit(
        &jdir,
        &door,
        &hosted.token(&unslotted_root),
        &snapshot_bytes(&unslotted_root, 1, &[(joiner_id, JOINER)]),
    )
    .await;
    row(&mut table, "valid voucher, root with no slot", &r_noslot);
    // The gate's own refusals, through door A (door B's named check would
    // refuse these first).
    let r_other = submit(
        &jdir,
        &door_a,
        &token,
        &snapshot_bytes(
            &other_root,
            9,
            &[(hosted.coord_id, COORD), (joiner_id, JOINER)],
        ),
    )
    .await;
    row(
        &mut table,
        "door A: this root's voucher, another root's",
        &r_other,
    );
    let r_old = submit(&jdir, &door_a, &token, &s1).await;
    row(&mut table, "door A: older/equal snapshot (epoch 1)", &r_old);
    let r_outsider = submit(&dir.path().join("outsider"), &door, &token, &s2).await;
    row(
        &mut table,
        "door B: submitter not named by the snapshot",
        &r_outsider,
    );
    let moved_by_refusals = slot.is_member(&joiner_id);
    show(
        "3b after the refusal arms",
        &format!("{table}joiner is a slot member now={moved_by_refusals}"),
    );
    assert!(!moved_by_refusals, "no refusal moved the slot");

    // The accepted submission: the joiner hands in the snapshot naming it.
    let r_ok = submit(&jdir, &door, &token, &s2).await;
    row(&mut table, "joiner submits epoch 2 naming itself", &r_ok);
    // The rate: the next submission for this root is refused.
    let r_rate = submit(&jdir, &door, &token, &s2).await;
    row(&mut table, "one more for this root", &r_rate);
    assert_eq!(r_ok, "installed epoch 2");
    assert!(slot.is_member(&joiner_id));
    // The joiner now connects to the relay in the ordinary way: admitted.
    let joiner = hosted.seat(&jdir, Some(&token), set2).await;
    let admitted = relay_connected(&joiner).await;
    show(
        "3b joiner right after the door installed epoch 2 (before door A runs)",
        &format!(
            "connected={admitted}\nrelay events for joiner={:?}\noutsider id={}",
            hosted
                .events_for(&joiner_id)
                .iter()
                .map(|e| e["event"].as_str().unwrap_or("?").to_string())
                .collect::<Vec<_>>(),
            hex(&outsider_id)
        ),
    );
    assert!(
        admitted,
        "admission unchanged; the relay's copy now names the joiner"
    );
    // Door A (gate only): an outsider's valid, newer, root-signed snapshot
    // installs: on a filled slot the gate does not ask who handed it in.
    let s3 = snapshot_bytes(
        &root,
        3,
        &[
            (hosted.coord_id, COORD),
            (first_id, FIRST),
            (joiner_id, JOINER),
        ],
    );
    let r_a_outsider = submit(&dir.path().join("outsider"), &door_a, &token, &s3).await;
    row(
        &mut table,
        "door A: outsider submits epoch 3 (not named)",
        &r_a_outsider,
    );
    show("3b door submissions", &table);
    show(
        "3b refusal record (bounded)",
        &book.lock().unwrap().refusals.join("\n"),
    );

    assert!(r_over.contains("oversized"));
    assert!(r_badtok.starts_with("refused: voucher"));
    assert!(r_noslot.contains("no slot"));
    assert!(r_other.starts_with("refused: Invalid"));
    assert!(
        r_old.starts_with("refused:") && !r_old.contains("Invalid"),
        "the install gate's own no-op/rollback arm"
    );
    assert!(
        r_outsider.contains("submitter not named"),
        "door B refuses an unnamed submitter"
    );
    assert_eq!(
        r_a_outsider, "installed epoch 3",
        "door A (gate only) installs from anyone"
    );
    assert_eq!(r_ok, "installed epoch 2");
    assert!(r_rate.contains("per-root rate"));
    assert!(slot.is_member(&joiner_id));
}
