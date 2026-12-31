// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! The embedded-coordinator integration spine (byzantion/5.4, ADR 0020):
//! real `MeshSupervisor` seats over loopback iroh endpoints (no relay, no
//! discovery, no n0 contact), one serving `proxenos/coord/1` behind
//! `serve_coordinator` — fetch/reconciliation/publish/notify end-to-end,
//! the immediate publish sweep, the ZDR state-dir assertion (the agora
//! ZDR-test port), the zero-MeshEvents served-traffic posture, derived
//! coordinator promotion, and the fail-closed non-serving arm.
//!
//! ONE consolidated binary (the macOS test-binary budget).

#![cfg(feature = "mesh")]

use std::collections::BTreeMap;
use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, RwLock};
use std::time::Duration;

use prost::Message;
use proxenos_ipc::{AdmissionHook, CloseCause, IrohTransport, MeshConn, MeshTransport};
use proxenos_mesh::coord::{
    CoordRequest, CoordResponse, DirectoryAck, DirectoryListing, DirectoryPublish, DirectoryQuery,
    FetchNotNewer, FetchRequest, NodeAddr, PublishInstalled, PublishRequest, coord_request,
    coord_response, read_frame, write_frame,
};
use proxenos_mesh::{
    COORD_ALPN, CoordinatorPeer, KeepaliveConfig, MeshConfig, MeshEvent, MeshSupervisor,
    PRESENCE_ALPN, StaticPeer, VerifierPolicy, load_or_create_transport_key,
};
use proxenos_mesh_cert::{AuthorizedSet, CertPayload, MeshRoot, SignedSnapshot};
use tokio::sync::mpsc;
use tokio_util::sync::CancellationToken;

/// Generous outer bound for every await (the ~20x multiplier discipline).
const PATIENCE: Duration = Duration::from_secs(15);
/// A poll far past PATIENCE: whatever lands within the test window can only
/// have arrived over the coordination channels (publish/notify), never the
/// tick (the agora full-loop idiom).
const NEVER_POLLS: Duration = Duration::from_secs(300);

fn payload(id: [u8; 32], device: &str) -> CertPayload {
    CertPayload {
        endpoint_id: id.to_vec(),
        device_uuid: device.to_string(),
        user_id: "u".to_string(),
        role: "member".to_string(),
        chain_depth: 1,
        allowed_routes: vec![],
        not_after_unix: now_unix() + 30 * 86_400,
        format_version: 0, // stamped by mint
        // Keyed: the keyless rule (coordinator-roles part 1) refuses a member
        // with an empty slot on every protocol but coordination.
        capability_pubkey: proxenos_mesh_cert::CapabilityKey::generate()
            .public_bytes()
            .to_vec(),
        transport_key_kind: 0, // stamped by mint
        not_before_unix: 0,
        key_provenance: 0,       // stamped by mint
        issuer_key_sec1: vec![], // stamped by mint
    }
}

fn snapshot_bytes(
    root: &MeshRoot,
    epoch: u64,
    members: &[([u8; 32], &str)],
    revoked: &[&str],
) -> Vec<u8> {
    let certs: Vec<_> = members
        .iter()
        .map(|(id, dev)| root.mint(payload(*id, dev)).unwrap())
        .collect();
    root.sign_snapshot(epoch, &certs, revoked)
        .expect("sign snapshot")
        .encode_to_vec()
}

/// As [`snapshot_bytes`], with `keyless` members' capability slots empty
/// (coordinator-roles part 1).
fn snapshot_bytes_keyless(
    root: &MeshRoot,
    epoch: u64,
    members: &[([u8; 32], &str)],
    keyless: &[[u8; 32]],
) -> Vec<u8> {
    let certs: Vec<_> = members
        .iter()
        .map(|(id, dev)| {
            let mut p = payload(*id, dev);
            if keyless.contains(id) {
                p.capability_pubkey = vec![];
            }
            root.mint(p).unwrap()
        })
        .collect();
    root.sign_snapshot(epoch, &certs, &[])
        .expect("sign snapshot")
        .encode_to_vec()
}

/// A member endpoint whose admission names the keyless rule's exemption, as
/// agora's does: membership alone. An outside publisher that no hook-side
/// splice of the rule can stop.
#[derive(Debug)]
struct MembershipOnly(AuthorizedSet);

impl proxenos_ipc::MembershipView for MembershipOnly {
    fn admits(&self, id: &proxenos_ipc::MeshId) -> bool {
        self.0.contains(id)
    }

    fn is_member(&self, id: &proxenos_ipc::MeshId) -> bool {
        self.admits(id)
    }

    fn relayed_meshes(&self, _: &proxenos_ipc::MeshId) -> Vec<[u8; 32]> {
        Vec::new()
    }

    fn has_room(&self, _: Option<&proxenos_ipc::MeshId>) -> bool {
        true
    }

    fn keyless_answer(
        &self,
        _: &proxenos_ipc::MeshId,
        _: &[u8],
        _: proxenos_ipc::ConnSide,
        _: &proxenos_ipc::MeshId,
    ) -> proxenos_ipc::KeylessAnswer {
        proxenos_ipc::KeylessAnswer::Exempt
    }
}

fn now_unix() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs()
}

fn set_from(bytes: &[u8], root_pub: &[u8]) -> AuthorizedSet {
    AuthorizedSet::from_snapshot(
        &SignedSnapshot::decode(bytes).unwrap(),
        root_pub,
        now_unix(),
        VerifierPolicy::AllowDevSoftware,
    )
    .unwrap()
}

fn secret(seed: u8) -> iroh::SecretKey {
    iroh::SecretKey::from_bytes(&[seed; 32])
}

/// The seat's transport identity, created (0600) before the snapshot is
/// minted so its id can be a member (the stoa-test idiom).
fn seat_id(dir: &Path) -> [u8; 32] {
    load_or_create_transport_key(&dir.join("mesh/transport.key"))
        .unwrap()
        .endpoint_id()
}

/// How to boot one supervisor seat.
struct SeatSpec {
    serve_coordinator: bool,
    coordinators: Vec<CoordinatorPeer>,
    static_peers: Vec<StaticPeer>,
    poll: Duration,
}

/// One running supervisor seat: identity, dial hints, the MeshEvent feed,
/// and the run-loop handle.
struct Seat {
    local_id: [u8; 32],
    hints: Vec<SocketAddr>,
    events: mpsc::UnboundedReceiver<MeshEvent>,
    snapshot_path: PathBuf,
    token: CancellationToken,
    run: tokio::task::JoinHandle<()>,
}

impl Seat {
    async fn stop(self) {
        self.token.cancel();
        let _ = self.run.await;
    }
}

async fn seat(dir: &Path, root: &MeshRoot, boot: &[u8], spec: SeatSpec) -> Seat {
    std::fs::create_dir_all(dir).unwrap();
    // Astra review A8-02: on Windows the root and snapshot, and the directory
    // holding them, are read in custody; a bare temporary directory carries
    // the profile's entries (the CI lane's grant BUILTIN\Administrators).
    #[cfg(windows)]
    proxenos_ipc::adopt_owner_only_dir(dir, &proxenos_ipc::current_process_user_sid().unwrap())
        .unwrap();
    let root_pub_path = dir.join("root-pub.sec1");
    let snapshot_path = dir.join("snapshot.bin");
    std::fs::write(&root_pub_path, root.root_public_sec1()).unwrap();
    std::fs::write(&snapshot_path, boot).unwrap();
    let (ev_tx, events) = mpsc::unbounded_channel();
    let sup = MeshSupervisor::start(MeshConfig {
        root_pub_path,
        snapshot_path: snapshot_path.clone(),
        kept_list: None,
        root_sha256: None,
        transport_key_path: dir.join("mesh/transport.key"),
        capability_key_path: dir.join("mesh/capability.key"),
        policy: VerifierPolicy::AllowDevSoftware,
        relay_urls: vec![],
        relay_selection: None,
        relay_auth_token: None,
        managed_relay_suffixes: vec![],
        entitlement_refresh: None,
        keepalive: KeepaliveConfig {
            interval: Duration::from_secs(600),
            degraded_misses: 2,
            gone_misses: 4,
        },
        poll_interval: spec.poll,
        static_peers: spec.static_peers,
        coordinators: spec.coordinators,
        lan_discovery: false,
        loopback_only: true,
        events: Some(ev_tx),
        stoa_handler: None,
        inference_handler: None,
        ssh_handler: None,
        // gortyn/4.1: `None` IS the inertness claim — no daemon
        // handler exists, so no configuration here can serve.
        ssh_agent_handler: None,
        keryx_handler: None,
        advertise_inference: false,
        serve_coordinator: spec.serve_coordinator,
        authorized: None,
    })
    .await
    .unwrap();
    let local_id = sup.local_id();
    let hints = sup.bound_sockets();
    let token = CancellationToken::new();
    let run = tokio::spawn(sup.run(token.clone()));
    Seat {
        local_id,
        hints,
        events,
        snapshot_path,
        token,
        run,
    }
}

/// A raw member endpoint (the external-publisher/observer persona).
async fn member_transport(seed: u8, set: AuthorizedSet, alpns: Vec<Vec<u8>>) -> Arc<IrohTransport> {
    Arc::new(
        IrohTransport::bind_local(
            secret(seed),
            alpns,
            AdmissionHook::new(Arc::new(RwLock::new(set))),
        )
        .await
        .unwrap()
        .0,
    )
}

async fn dial_coord(
    t: &Arc<IrohTransport>,
    id: [u8; 32],
    hints: &[SocketAddr],
) -> Arc<dyn MeshConn> {
    tokio::time::timeout(PATIENCE, t.dial_for_test(id, hints, COORD_ALPN))
        .await
        .expect("coord dial timed out")
        .expect("coord dial failed")
}

/// One request/response round-trip on a fresh stream.
async fn request(conn: &Arc<dyn MeshConn>, req: CoordRequest) -> CoordResponse {
    tokio::time::timeout(PATIENCE, async {
        let mut stream = conn.open_stream().await.unwrap();
        write_frame(&mut stream, &req).await.unwrap();
        read_frame(&mut stream).await.unwrap()
    })
    .await
    .expect("coord round-trip timed out")
}

fn fetch(authority: &[u8], installed_epoch: u64) -> CoordRequest {
    CoordRequest {
        body: Some(coord_request::Body::Fetch(FetchRequest {
            authority_key_sec1: authority.to_vec(),
            installed_epoch,
        })),
    }
}

fn publish(snapshot: &[u8]) -> CoordRequest {
    CoordRequest {
        body: Some(coord_request::Body::Publish(PublishRequest {
            snapshot: snapshot.to_vec(),
        })),
    }
}

fn dir_publish(entry: NodeAddr) -> CoordRequest {
    CoordRequest {
        body: Some(coord_request::Body::DirPublish(DirectoryPublish {
            entry: Some(entry),
        })),
    }
}

fn dir_query() -> CoordRequest {
    CoordRequest {
        body: Some(coord_request::Body::DirQuery(DirectoryQuery {})),
    }
}

/// Await a matching event on a seat's MeshEvent feed (skipping the rest —
/// boot installs etc. arrive first).
async fn await_event(
    rx: &mut mpsc::UnboundedReceiver<MeshEvent>,
    what: &str,
    mut pred: impl FnMut(&MeshEvent) -> bool,
) -> MeshEvent {
    tokio::time::timeout(PATIENCE, async {
        loop {
            let ev = rx.recv().await.expect("event feed closed");
            if pred(&ev) {
                return ev;
            }
        }
    })
    .await
    .unwrap_or_else(|_| panic!("timeout waiting for MeshEvent: {what}"))
}

/// Poll the serving directory until `id` appears (the session-established /
/// derived-promotion observation).
async fn await_directory_contains(conn: &Arc<dyn MeshConn>, id: [u8; 32]) -> Vec<NodeAddr> {
    tokio::time::timeout(PATIENCE, async {
        loop {
            if let Some(coord_response::Body::Listing(l)) = request(conn, dir_query()).await.body
                && l.entries.iter().any(|e| e.endpoint_id == id.to_vec())
            {
                return l.entries;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    })
    .await
    .expect("directory entry timed out")
}

/// Every file under `dir` (recursively) → its bytes (the ZDR helper).
fn dir_contents(dir: &Path) -> BTreeMap<PathBuf, Vec<u8>> {
    let mut out = BTreeMap::new();
    let mut stack = vec![dir.to_path_buf()];
    while let Some(d) = stack.pop() {
        for entry in std::fs::read_dir(&d).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                stack.push(path);
            } else {
                let bytes = std::fs::read(&path).unwrap();
                out.insert(path, bytes);
            }
        }
    }
    out
}

/// The headline (the agora full-loop twin with the coordinator EMBEDDED):
/// a member seat learns a revocation published to a serving SEAT — the
/// standing relay's agora nowhere in the loop. One publish → the serving
/// seat installs (`source="publish"`) and sweeps IMMEDIATELY (its presence
/// conn to the revoked peer dies without a tick), push-notify rides the
/// live coord session, the member installs (`source="coordinator"`), and
/// ZERO consumer file operations happen (both seats' snapshot files still
/// hold epoch 1).
#[tokio::test]
async fn embedded_coordinator_distributes_a_revocation_end_to_end() {
    let dir = tempfile::tempdir().unwrap();
    let root = MeshRoot::generate();
    let id_s = seat_id(&dir.path().join("s"));
    let id_m = seat_id(&dir.path().join("m"));
    let (id_d, id_e) = (
        *secret(2).public().as_bytes(),
        *secret(3).public().as_bytes(),
    );
    let members = [
        (id_s, "00000000-0000-4000-8000-0000000000d4"),
        (id_m, "00000000-0000-4000-8000-0000000000d2"),
        (id_d, "00000000-0000-4000-8000-0000000000dd"),
        (id_e, "00000000-0000-4000-8000-0000000000de"),
    ];
    let snap1 = snapshot_bytes(&root, 1, &members, &[]);
    let snap2 = snapshot_bytes(
        &root,
        2,
        &members,
        &["00000000-0000-4000-8000-0000000000dd"],
    );
    let authority = root.root_public_sec1();

    // D: a raw presence peer the serving seat static-dials.
    let d = member_transport(
        2,
        set_from(&snap1, &authority),
        vec![PRESENCE_ALPN.to_vec()],
    )
    .await;
    let (d_conn_tx, mut d_conn_rx) = mpsc::unbounded_channel();
    {
        let d = d.clone();
        tokio::spawn(async move {
            while let Ok(conn) = d.accept().await {
                let _ = d_conn_tx.send(conn.into_conn_for_test());
            }
        });
    }

    let mut s = seat(
        &dir.path().join("s"),
        &root,
        &snap1,
        SeatSpec {
            serve_coordinator: true,
            coordinators: vec![],
            static_peers: vec![StaticPeer {
                id: id_d,
                relay_url: None,
                hints: d.bound_sockets(),
            }],
            poll: NEVER_POLLS,
        },
    )
    .await;
    let mut m = seat(
        &dir.path().join("m"),
        &root,
        &snap1,
        SeatSpec {
            serve_coordinator: false,
            coordinators: vec![CoordinatorPeer {
                id: s.local_id,
                relay_url: None,
                hints: s.hints.clone(),
            }],
            static_peers: vec![],
            poll: NEVER_POLLS,
        },
    )
    .await;

    // The serving seat dialed D (the conn the revocation must kill).
    let d_conn = tokio::time::timeout(PATIENCE, d_conn_rx.recv())
        .await
        .expect("the serving seat dials D")
        .unwrap();

    // E observes M's session-established self-publish in S's serving
    // directory (the publish must not race M's connect) — and S's OWN
    // seeded entry advertising `coord` (the published half of discovery).
    let e = member_transport(3, set_from(&snap1, &authority), vec![COORD_ALPN.to_vec()]).await;
    let e_conn = dial_coord(&e, s.local_id, &s.hints).await;
    let entries = await_directory_contains(&e_conn, id_m).await;
    let s_entry = entries
        .iter()
        .find(|en| en.endpoint_id == id_s.to_vec())
        .expect("the serving seat seeds its own entry");
    assert!(
        s_entry.services.iter().any(|sv| sv == "coord")
            && s_entry.services.iter().any(|sv| sv == "presence"),
        "the self-seed advertises coord beside presence: {:?}",
        s_entry.services
    );

    // ONE publish to the SEAT — zero per-consumer file operations.
    match request(&e_conn, publish(&snap2)).await.body {
        Some(coord_response::Body::Installed(i)) => assert_eq!(i.epoch, 2),
        other => panic!("expected installed, got {other:?}"),
    }

    // The serving seat's own trust transition, attributed `publish`.
    await_event(&mut s.events, "S installs via publish", |ev| {
        matches!(
            ev,
            MeshEvent::SnapshotInstalled {
                epoch: 2,
                source: "publish",
                ..
            }
        )
    })
    .await;
    // The IMMEDIATE sweep: D's presence conn dies without a tick (the poll
    // is far past PATIENCE).
    let cause = tokio::time::timeout(PATIENCE, d_conn.closed())
        .await
        .expect("the revoked peer's presence conn must close");
    assert_eq!(
        cause,
        CloseCause::Peer {
            code: 2,
            reason: b"revoked".to_vec(),
        }
    );
    // Push-notify → the member fetches → installs, attributed
    // `coordinator` (only push explains it inside the window).
    await_event(&mut m.events, "M installs via the coordinator", |ev| {
        matches!(
            ev,
            MeshEvent::SnapshotInstalled {
                epoch: 2,
                source: "coordinator",
                ..
            }
        )
    })
    .await;
    // Zero consumer file touches: both snapshot files still hold epoch 1.
    assert_eq!(std::fs::read(&s.snapshot_path).unwrap(), snap1);
    assert_eq!(std::fs::read(&m.snapshot_path).unwrap(), snap1);

    m.stop().await;
    s.stop().await;
}

/// Both fetch reconciliation arms against the embedded coordinator: a
/// member ahead of a stale serving seat re-feeds it (`SendMeYours` →
/// publish, `source="publish"`); a behind claim gets the newer bytes
/// VERBATIM; a current claim gets not-newer.
#[tokio::test]
async fn fetch_serves_newer_and_send_me_yours_refeeds_a_stale_seat() {
    let dir = tempfile::tempdir().unwrap();
    let root = MeshRoot::generate();
    let id_s = seat_id(&dir.path().join("s"));
    let id_m = seat_id(&dir.path().join("m"));
    let id_e = *secret(3).public().as_bytes();
    let members = [
        (id_s, "00000000-0000-4000-8000-0000000000d4"),
        (id_m, "00000000-0000-4000-8000-0000000000d2"),
        (id_e, "00000000-0000-4000-8000-0000000000de"),
    ];
    let snap1 = snapshot_bytes(&root, 1, &members, &[]);
    let snap2 = snapshot_bytes(&root, 2, &members, &[]);
    let authority = root.root_public_sec1();

    // The serving seat boots STALE (epoch 1); the member boots epoch 2.
    let mut s = seat(
        &dir.path().join("s"),
        &root,
        &snap1,
        SeatSpec {
            serve_coordinator: true,
            coordinators: vec![],
            static_peers: vec![],
            poll: NEVER_POLLS,
        },
    )
    .await;
    let m = seat(
        &dir.path().join("m"),
        &root,
        &snap2,
        SeatSpec {
            serve_coordinator: false,
            coordinators: vec![CoordinatorPeer {
                id: s.local_id,
                relay_url: None,
                hints: s.hints.clone(),
            }],
            static_peers: vec![],
            poll: NEVER_POLLS,
        },
    )
    .await;

    // M's startup fetch claims 2 > S's 1 → SendMeYours → M re-feeds
    // (every member is a re-feeder; the ZDR stale-restart recovery).
    await_event(&mut s.events, "the stale seat is re-fed", |ev| {
        matches!(
            ev,
            MeshEvent::SnapshotInstalled {
                epoch: 2,
                source: "publish",
                ..
            }
        )
    })
    .await;

    // A behind claim now gets the exact bytes; a current claim not-newer.
    let e = member_transport(3, set_from(&snap1, &authority), vec![COORD_ALPN.to_vec()]).await;
    let e_conn = dial_coord(&e, s.local_id, &s.hints).await;
    match request(&e_conn, fetch(&authority, 1)).await.body {
        Some(coord_response::Body::Newer(n)) => assert_eq!(n.snapshot, snap2),
        other => panic!("expected newer, got {other:?}"),
    }
    assert!(matches!(
        request(&e_conn, fetch(&authority, 2)).await.body,
        Some(coord_response::Body::NotNewer(_))
    ));
    // An unknown authority claim is refused, never served, never guessed.
    assert!(matches!(
        request(&e_conn, fetch(b"someone else", 1)).await.body,
        Some(coord_response::Body::FetchRefused(_))
    ));

    m.stop().await;
    s.stop().await;
}

/// The ZDR posture over the wire (ADR 0020 layer 3): served traffic emits
/// ZERO MeshEvents (fetch/dirpublish/dirquery drain nothing), a
/// byte-identical re-publish emits nothing (the silent AlreadyCurrent arm,
/// answered `Installed{epoch}` on the wire), and gate refusals stay
/// attributed (`publish`) — the seat's own trust-channel discipline.
#[tokio::test]
async fn served_traffic_emits_no_events_and_byte_identical_republish_is_silent() {
    let dir = tempfile::tempdir().unwrap();
    let root = MeshRoot::generate();
    let id_s = seat_id(&dir.path().join("s"));
    let id_e = *secret(3).public().as_bytes();
    let members = [
        (id_s, "00000000-0000-4000-8000-0000000000d4"),
        (id_e, "00000000-0000-4000-8000-0000000000de"),
    ];
    let snap1 = snapshot_bytes(&root, 1, &members, &[]);
    let authority = root.root_public_sec1();

    let mut s = seat(
        &dir.path().join("s"),
        &root,
        &snap1,
        SeatSpec {
            serve_coordinator: true,
            coordinators: vec![],
            static_peers: vec![],
            poll: NEVER_POLLS,
        },
    )
    .await;
    // Drain the boot install's events.
    await_event(&mut s.events, "the boot install", |ev| {
        matches!(
            ev,
            MeshEvent::SnapshotInstalled {
                epoch: 1,
                source: "file",
                ..
            }
        )
    })
    .await;
    while s.events.try_recv().is_ok() {}

    let e = member_transport(3, set_from(&snap1, &authority), vec![COORD_ALPN.to_vec()]).await;
    let e_conn = dial_coord(&e, s.local_id, &s.hints).await;
    assert!(matches!(
        request(&e_conn, fetch(&authority, 1)).await.body,
        Some(coord_response::Body::NotNewer(_))
    ));
    assert!(matches!(
        request(
            &e_conn,
            dir_publish(NodeAddr {
                endpoint_id: id_e.to_vec(),
                services: vec!["presence".into()],
                relay_url: None,
                published_at_unix: 1,
            })
        )
        .await
        .body,
        Some(coord_response::Body::DirAck(_))
    ));
    assert!(matches!(
        request(&e_conn, dir_query()).await.body,
        Some(coord_response::Body::Listing(_))
    ));
    // Byte-identical re-publish: Installed{1} on the wire, nothing on the
    // feed.
    match request(&e_conn, publish(&snap1)).await.body {
        Some(coord_response::Body::Installed(i)) => assert_eq!(i.epoch, 1),
        other => panic!("expected installed, got {other:?}"),
    }
    assert!(
        s.events.try_recv().is_err(),
        "served traffic + the idempotent re-publish emit ZERO MeshEvents"
    );

    // A garbage publish is a GATE refusal — attributed like every source.
    assert!(matches!(
        request(&e_conn, publish(b"garbage")).await.body,
        Some(coord_response::Body::PublishRefused(_))
    ));
    await_event(&mut s.events, "the rejected publish", |ev| {
        matches!(
            ev,
            MeshEvent::SnapshotRejected {
                source: "publish",
                ..
            }
        )
    })
    .await;

    s.stop().await;
}

/// The ZDR state-dir assertion, ported to the embedded persona (the agora
/// `state_dir_is_byte_unchanged_after_ingest_traffic` twin): after served
/// traffic INCLUDING an installing publish and a refused rollback, every
/// file under the seat's state dir is byte-identical and no file appeared —
/// received coordinator state never touches durable storage from here (the mesh
/// layer owns no store/audit and writes no file; the install is RAM + the event
/// channel). What the seat keeps of it, its own list, the daemon writes, through
/// `kept_list`, which is unset in this file's rig.
#[tokio::test]
async fn state_dir_is_byte_unchanged_after_served_traffic() {
    let dir = tempfile::tempdir().unwrap();
    let root = MeshRoot::generate();
    let seat_dir = dir.path().join("s");
    let id_s = seat_id(&seat_dir);
    let id_e = *secret(3).public().as_bytes();
    let members = [
        (id_s, "00000000-0000-4000-8000-0000000000d4"),
        (id_e, "00000000-0000-4000-8000-0000000000de"),
    ];
    let snap1 = snapshot_bytes(&root, 1, &members, &[]);
    let snap2 = snapshot_bytes(&root, 2, &members, &[]);
    let authority = root.root_public_sec1();

    let mut s = seat(
        &seat_dir,
        &root,
        &snap1,
        SeatSpec {
            serve_coordinator: true,
            coordinators: vec![],
            static_peers: vec![],
            poll: NEVER_POLLS,
        },
    )
    .await;
    let before = dir_contents(&seat_dir);

    let e = member_transport(3, set_from(&snap1, &authority), vec![COORD_ALPN.to_vec()]).await;
    let e_conn = dial_coord(&e, s.local_id, &s.hints).await;
    let _ = request(&e_conn, fetch(&authority, 0)).await;
    let _ = request(
        &e_conn,
        dir_publish(NodeAddr {
            endpoint_id: id_e.to_vec(),
            services: vec!["presence".into()],
            relay_url: None,
            published_at_unix: 1,
        }),
    )
    .await;
    let _ = request(&e_conn, dir_query()).await;
    // The INSTALLING publish — the seat's trust state advances in RAM only.
    match request(&e_conn, publish(&snap2)).await.body {
        Some(coord_response::Body::Installed(i)) => assert_eq!(i.epoch, 2),
        other => panic!("expected installed, got {other:?}"),
    }
    await_event(&mut s.events, "the publish landed", |ev| {
        matches!(
            ev,
            MeshEvent::SnapshotInstalled {
                epoch: 2,
                source: "publish",
                ..
            }
        )
    })
    .await;
    // A refused rollback.
    assert!(matches!(
        request(&e_conn, publish(&snap1)).await.body,
        Some(coord_response::Body::PublishRefused(_))
    ));

    let after = dir_contents(&seat_dir);
    assert_eq!(
        before, after,
        "the serving seat must never persist received state"
    );

    s.stop().await;
}

/// Symmetric admission refuses a stranger before any coord byte (the
/// embedded twin of agora's arm).
#[tokio::test]
async fn stranger_is_refused_at_admission_before_any_coord_byte() {
    let dir = tempfile::tempdir().unwrap();
    let root = MeshRoot::generate();
    let id_s = seat_id(&dir.path().join("s"));
    let snap1 = snapshot_bytes(
        &root,
        1,
        &[(id_s, "00000000-0000-4000-8000-0000000000d4")],
        &[],
    );
    let s = seat(
        &dir.path().join("s"),
        &root,
        &snap1,
        SeatSpec {
            serve_coordinator: true,
            coordinators: vec![],
            static_peers: vec![],
            poll: NEVER_POLLS,
        },
    )
    .await;

    // seed 9 is NOT in the membership.
    let stranger = member_transport(
        9,
        set_from(&snap1, &root.root_public_sec1()),
        vec![COORD_ALPN.to_vec()],
    )
    .await;
    match tokio::time::timeout(
        PATIENCE,
        stranger.dial_for_test(s.local_id, &s.hints, COORD_ALPN),
    )
    .await
    .expect("dial timed out")
    {
        Err(_) => {}
        Ok(conn) => {
            let cause = tokio::time::timeout(PATIENCE, conn.closed())
                .await
                .expect("stranger conn must die");
            assert!(matches!(cause, CloseCause::Peer { code: 1, .. }));
        }
    }

    s.stop().await;
}

/// The fail-closed binding: a seat with `serve_coordinator` off never
/// offers the coord ALPN — the dial cannot even negotiate.
#[tokio::test]
async fn coord_dial_is_refused_when_not_serving() {
    let dir = tempfile::tempdir().unwrap();
    let root = MeshRoot::generate();
    let id_s = seat_id(&dir.path().join("s"));
    let id_e = *secret(3).public().as_bytes();
    let snap1 = snapshot_bytes(
        &root,
        1,
        &[
            (id_s, "00000000-0000-4000-8000-0000000000d4"),
            (id_e, "00000000-0000-4000-8000-0000000000de"),
        ],
        &[],
    );
    let s = seat(
        &dir.path().join("s"),
        &root,
        &snap1,
        SeatSpec {
            serve_coordinator: false,
            coordinators: vec![],
            static_peers: vec![],
            poll: NEVER_POLLS,
        },
    )
    .await;

    let e = member_transport(
        3,
        set_from(&snap1, &root.root_public_sec1()),
        vec![COORD_ALPN.to_vec()],
    )
    .await;
    let refused =
        tokio::time::timeout(PATIENCE, e.dial_for_test(s.local_id, &s.hints, COORD_ALPN)).await;
    assert!(
        matches!(refused, Ok(Err(_))),
        "a coord dial to a non-serving seat must be refused (ALPN not offered)"
    );

    s.stop().await;
}

/// Derived coordinator promotion (the consumption half of discovery): a
/// seat that reaches ONE coordinator learns a second serving seat from the
/// directory (`coord` flag) and starts polling it with ZERO config — its
/// derived client's self-publish lands in the second seat's serving
/// directory. (The presence static-dial to S2 teaches M's endpoint S2's
/// address; the derived coord dial is by EndpointId — the directory carries
/// no addresses.)
#[tokio::test]
async fn a_seat_learns_a_second_coordinator_from_the_directory() {
    let dir = tempfile::tempdir().unwrap();
    let root = MeshRoot::generate();
    let id_s1 = seat_id(&dir.path().join("s1"));
    let id_s2 = seat_id(&dir.path().join("s2"));
    let id_m = seat_id(&dir.path().join("m"));
    let id_e = *secret(3).public().as_bytes();
    let members = [
        (id_s1, "00000000-0000-4000-8000-733100000000"),
        (id_s2, "00000000-0000-4000-8000-0000000000d6"),
        (id_m, "00000000-0000-4000-8000-0000000000d2"),
        (id_e, "00000000-0000-4000-8000-0000000000de"),
    ];
    let snap1 = snapshot_bytes(&root, 1, &members, &[]);
    let authority = root.root_public_sec1();

    let s1 = seat(
        &dir.path().join("s1"),
        &root,
        &snap1,
        SeatSpec {
            serve_coordinator: true,
            coordinators: vec![],
            static_peers: vec![],
            poll: NEVER_POLLS,
        },
    )
    .await;
    // S2 serves too and polls S1 — its client self-publishes S2's
    // coord-flagged entry into S1's directory (how M learns of it).
    let s2 = seat(
        &dir.path().join("s2"),
        &root,
        &snap1,
        SeatSpec {
            serve_coordinator: true,
            coordinators: vec![CoordinatorPeer {
                id: s1.local_id,
                relay_url: None,
                hints: s1.hints.clone(),
            }],
            static_peers: vec![],
            poll: NEVER_POLLS,
        },
    )
    .await;
    // M: static coordinator = S1 ONLY; S2 is a static PRESENCE peer (the
    // address-learning path), never a configured coordinator. A short poll
    // drives the directory ride-along + the derived reconcile.
    let m = seat(
        &dir.path().join("m"),
        &root,
        &snap1,
        SeatSpec {
            serve_coordinator: false,
            coordinators: vec![CoordinatorPeer {
                id: s1.local_id,
                relay_url: None,
                hints: s1.hints.clone(),
            }],
            static_peers: vec![StaticPeer {
                id: id_s2,
                relay_url: None,
                hints: s2.hints.clone(),
            }],
            poll: Duration::from_millis(200),
        },
    )
    .await;

    // M's derived client reaches S2 and self-publishes: M appears in S2's
    // serving directory — learned entirely from S1's directory.
    let e = member_transport(3, set_from(&snap1, &authority), vec![COORD_ALPN.to_vec()]).await;
    let e_conn = dial_coord(&e, s2.local_id, &s2.hints).await;
    await_directory_contains(&e_conn, id_m).await;

    m.stop().await;
    s2.stop().await;
    s1.stop().await;
}

/// coordinator-roles part 1, pin 1 (the serving half): a seat serving the
/// coordinator refuses a keyless member's `proxenos/coord/1` connection at
/// admission (B1), with the keyless reason, and a keyed member's connection
/// is served a fetch: the positive control.
#[tokio::test]
async fn a_serving_seat_refuses_a_keyless_members_coordination_and_serves_a_keyed_one() {
    let dir = tempfile::tempdir().unwrap();
    let root = MeshRoot::generate();
    let id_s = seat_id(&dir.path().join("s"));
    let (id_k, id_e) = (
        *secret(4).public().as_bytes(),
        *secret(5).public().as_bytes(),
    );
    let members = [
        (id_s, "00000000-0000-4000-8000-0000000000a1"),
        (id_k, "00000000-0000-4000-8000-0000000000a2"),
        (id_e, "00000000-0000-4000-8000-0000000000a3"),
    ];
    let snap1 = snapshot_bytes_keyless(&root, 1, &members, &[id_k]);
    let authority = root.root_public_sec1();
    let s = seat(
        &dir.path().join("s"),
        &root,
        &snap1,
        SeatSpec {
            serve_coordinator: true,
            coordinators: vec![],
            static_peers: vec![],
            poll: NEVER_POLLS,
        },
    )
    .await;

    // K's own hook lets it dial for coordination; the seat refuses it.
    let k = member_transport(4, set_from(&snap1, &authority), vec![COORD_ALPN.to_vec()]).await;
    match tokio::time::timeout(PATIENCE, k.dial_for_test(s.local_id, &s.hints, COORD_ALPN))
        .await
        .expect("the keyless member's dial hung")
    {
        // A refusal that surfaces as the dial's own error must still be this
        // one: a refusal for another reason does not pass.
        Err(e) => {
            let text = format!("{e:?}");
            let reason = std::str::from_utf8(proxenos_ipc::KEYLESS_PEER_REASON).unwrap();
            assert!(text.contains(reason), "refused otherwise: {text}");
        }
        Ok(conn) => {
            let cause = tokio::time::timeout(PATIENCE, conn.closed())
                .await
                .expect("the seat admitted a keyless member's coordination");
            assert_eq!(
                cause,
                CloseCause::Peer {
                    code: 1,
                    reason: proxenos_ipc::KEYLESS_PEER_REASON.to_vec(),
                }
            );
        }
    }

    let e = member_transport(5, set_from(&snap1, &authority), vec![COORD_ALPN.to_vec()]).await;
    let e_conn = dial_coord(&e, s.local_id, &s.hints).await;
    match request(&e_conn, fetch(&authority, 0)).await.body {
        Some(coord_response::Body::Newer(n)) => assert_eq!(n.snapshot, snap1),
        other => panic!("a keyed member's fetch: {other:?}"),
    }
    s.stop().await;
}

/// coordinator-roles part 1, pin 4: a keyless coordinator's Notify still
/// reaches a seat over the connection the seat dialled, and the seat
/// re-fetches. The seat's hook dials a keyless member for coordination; the
/// stream the coordinator opens on that connection is not a connection to
/// the seat.
#[tokio::test]
async fn a_keyless_coordinators_notify_reaches_the_seat_that_dialled_it() {
    let dir = tempfile::tempdir().unwrap();
    let root = MeshRoot::generate();
    let id_c = seat_id(&dir.path().join("c"));
    let id_m = seat_id(&dir.path().join("m"));
    let id_e = *secret(6).public().as_bytes();
    let members = [
        (id_c, "00000000-0000-4000-8000-0000000000b1"),
        (id_m, "00000000-0000-4000-8000-0000000000b2"),
        (id_e, "00000000-0000-4000-8000-0000000000b3"),
    ];
    let snap1 = snapshot_bytes_keyless(&root, 1, &members, &[id_c]);
    let snap2 = snapshot_bytes_keyless(&root, 2, &members, &[id_c]);
    let authority = root.root_public_sec1();

    let c = seat(
        &dir.path().join("c"),
        &root,
        &snap1,
        SeatSpec {
            serve_coordinator: true,
            coordinators: vec![],
            static_peers: vec![],
            poll: NEVER_POLLS,
        },
    )
    .await;
    let mut m = seat(
        &dir.path().join("m"),
        &root,
        &snap1,
        SeatSpec {
            serve_coordinator: false,
            coordinators: vec![CoordinatorPeer {
                id: c.local_id,
                relay_url: None,
                hints: c.hints.clone(),
            }],
            static_peers: vec![],
            poll: NEVER_POLLS,
        },
    )
    .await;

    // The publisher's endpoint names its exemption, so only M's dial can
    // carry the rule here.
    let e = Arc::new(
        IrohTransport::bind_local(
            secret(6),
            vec![COORD_ALPN.to_vec()],
            AdmissionHook::with_view(Arc::new(MembershipOnly(set_from(&snap1, &authority)))),
        )
        .await
        .unwrap()
        .0,
    );
    let e_conn = dial_coord(&e, c.local_id, &c.hints).await;
    // M's session is established before the publish: its self-publish is in
    // C's directory.
    await_directory_contains(&e_conn, id_m).await;

    match request(&e_conn, publish(&snap2)).await.body {
        Some(coord_response::Body::Installed(i)) => assert_eq!(i.epoch, 2),
        other => panic!("expected installed, got {other:?}"),
    }
    await_event(
        &mut m.events,
        "M installs via the keyless coordinator",
        |ev| {
            matches!(
                ev,
                MeshEvent::SnapshotInstalled {
                    epoch: 2,
                    source: "coordinator",
                    ..
                }
            )
        },
    )
    .await;
    assert_eq!(std::fs::read(&m.snapshot_path).unwrap(), snap1);

    m.stop().await;
    c.stop().await;
}

/// What a scripted coordinator saw: one line per accepted connection and
/// per request, and each connection's close.
#[derive(Clone, Default)]
struct CoordLog {
    lines: Arc<Mutex<Vec<String>>>,
    closes: Arc<Mutex<Vec<CloseCause>>>,
}

impl CoordLog {
    fn note(&self, line: String) {
        self.lines.lock().unwrap().push(line);
    }
    fn lines(&self) -> Vec<String> {
        self.lines.lock().unwrap().clone()
    }
}

/// A raw `proxenos/coord/1` server whose OWN view never changes: it answers
/// every fetch `NotNewer`, every listing empty, and logs what it is sent.
/// It stands for a coordinator a snapshot has removed but that keeps
/// talking to whoever still talks to it.
async fn scripted_coordinator(
    seed: u8,
    own_view: AuthorizedSet,
    log: CoordLog,
) -> Arc<IrohTransport> {
    let t = member_transport(seed, own_view, vec![COORD_ALPN.to_vec()]).await;
    let acc = t.clone();
    tokio::spawn(async move {
        while let Ok(conn) = acc.accept().await {
            log.note("accepted".to_string());
            let conn = conn.into_conn_for_test();
            let log = log.clone();
            tokio::spawn(async move {
                loop {
                    let Ok(mut stream) = conn.accept_stream().await else {
                        let cause = conn.closed().await;
                        log.closes.lock().unwrap().push(cause);
                        return;
                    };
                    let Ok(req) = read_frame::<_, CoordRequest>(&mut stream).await else {
                        continue;
                    };
                    let body = match req.body {
                        Some(coord_request::Body::Fetch(f)) => {
                            log.note(format!("fetch epoch={}", f.installed_epoch));
                            coord_response::Body::NotNewer(FetchNotNewer {})
                        }
                        Some(coord_request::Body::Publish(_)) => {
                            log.note("publish".to_string());
                            coord_response::Body::Installed(PublishInstalled { epoch: 0 })
                        }
                        Some(coord_request::Body::DirPublish(_)) => {
                            log.note("dir_publish".to_string());
                            coord_response::Body::DirAck(DirectoryAck {})
                        }
                        Some(coord_request::Body::DirQuery(_)) => {
                            log.note("dir_query".to_string());
                            coord_response::Body::Listing(DirectoryListing { entries: vec![] })
                        }
                        None => continue,
                    };
                    let _ = write_frame(&mut stream, &CoordResponse { body: Some(body) }).await;
                }
            });
        }
    });
    t
}

/// owed t13/92: a seat's STATIC coordinator that an installed snapshot
/// removes gets no request after the install: the seat's client closes the
/// live connection revoked (2, the registry sweep's code) and parks, so it
/// neither fetches at the new epoch nor redials. Pre-fix the client kept
/// fetching every tick, re-fed the removed coordinator on request and kept
/// the connection open (the RUN in t13/92). The install sets the
/// membership before the epoch, so a fetch claiming epoch 2 could only
/// leave after the client had seen the removal.
#[tokio::test]
async fn a_static_coordinator_a_snapshot_removes_gets_no_request_and_is_closed_revoked() {
    const POLL: Duration = Duration::from_millis(200);
    let dir = tempfile::tempdir().unwrap();
    let root = MeshRoot::generate();
    let authority = root.root_public_sec1();
    let id_s = seat_id(&dir.path().join("s"));
    let id_c = *secret(0xc1).public().as_bytes();
    let id_d = *secret(0xd1).public().as_bytes();
    let snap1 = snapshot_bytes(
        &root,
        1,
        &[
            (id_s, "00000000-0000-4000-8000-0000000000a1"),
            (id_c, "00000000-0000-4000-8000-0000000000c1"),
        ],
        &[],
    );
    let snap2 = snapshot_bytes(
        &root,
        2,
        &[
            (id_s, "00000000-0000-4000-8000-0000000000a1"),
            (id_d, "00000000-0000-4000-8000-0000000000d1"),
        ],
        &[],
    );

    let log = CoordLog::default();
    let c = scripted_coordinator(0xc1, set_from(&snap1, &authority), log.clone()).await;
    let mut s = seat(
        &dir.path().join("s"),
        &root,
        &snap1,
        SeatSpec {
            serve_coordinator: false,
            coordinators: vec![CoordinatorPeer {
                id: id_c,
                relay_url: None,
                hints: c.bound_sockets(),
            }],
            static_peers: vec![],
            poll: POLL,
        },
    )
    .await;
    // The session is up once the self-publish (after the first fetch) lands.
    tokio::time::timeout(PATIENCE, async {
        while !log.lines().iter().any(|l| l == "dir_publish") {
            tokio::time::sleep(Duration::from_millis(25)).await;
        }
    })
    .await
    .expect("the seat's session with its coordinator");

    std::fs::write(&s.snapshot_path, &snap2).unwrap();
    await_event(&mut s.events, "epoch 2 installs", |e| {
        matches!(e, MeshEvent::SnapshotInstalled { epoch: 2, .. })
    })
    .await;

    let close = tokio::time::timeout(PATIENCE, async {
        loop {
            if let Some(c) = log.closes.lock().unwrap().first().cloned() {
                return c;
            }
            tokio::time::sleep(Duration::from_millis(25)).await;
        }
    })
    .await
    .unwrap_or_else(|_| {
        panic!(
            "the removed coordinator's connection stays open: {:?}",
            log.lines()
        )
    });
    assert!(
        matches!(&close, CloseCause::Peer { code: 2, reason } if reason == b"revoked"),
        "closed as a revocation: {close:?}"
    );

    // Ten ticks later: no request at the new epoch, no re-feed, no redial.
    tokio::time::sleep(POLL * 10).await;
    let lines = log.lines();
    assert!(
        !lines.iter().any(|l| l == "fetch epoch=2" || l == "publish"),
        "a removed coordinator is sent nothing after the install: {lines:?}"
    );
    assert_eq!(
        lines.iter().filter(|l| *l == "accepted").count(),
        1,
        "the parked client does not redial: {lines:?}"
    );

    s.stop().await;
}

/// coordinator-roles part 1, pin 3: an install that drops the coordinator's
/// capability key ends nothing on the session the seat dialled to it, the one
/// connection a keyless member keeps. The seat goes on fetching, at the new
/// epoch, on the connection it already had.
#[tokio::test]
async fn a_coordinator_that_loses_its_key_keeps_the_session_the_seat_dialled() {
    let dir = tempfile::tempdir().unwrap();
    let root = MeshRoot::generate();
    let authority = root.root_public_sec1();
    let id_s = seat_id(&dir.path().join("s"));
    let id_c = *secret(0xc2).public().as_bytes();
    let members = [
        (id_s, "00000000-0000-4000-8000-0000000000a1"),
        (id_c, "00000000-0000-4000-8000-0000000000c1"),
    ];
    let snap1 = snapshot_bytes(&root, 1, &members, &[]);
    let snap2 = snapshot_bytes_keyless(&root, 2, &members, &[id_c]);

    let log = CoordLog::default();
    let c = scripted_coordinator(0xc2, set_from(&snap1, &authority), log.clone()).await;
    let mut s = seat(
        &dir.path().join("s"),
        &root,
        &snap1,
        SeatSpec {
            serve_coordinator: false,
            coordinators: vec![CoordinatorPeer {
                id: id_c,
                relay_url: None,
                hints: c.bound_sockets(),
            }],
            static_peers: vec![],
            poll: Duration::from_millis(200),
        },
    )
    .await;
    let logged = async |line: &str| {
        tokio::time::timeout(PATIENCE, async {
            while !log.lines().iter().any(|l| l == line) {
                tokio::time::sleep(Duration::from_millis(25)).await;
            }
        })
        .await
        .unwrap_or_else(|_| panic!("no {line}: {:?}", log.lines()));
    };
    logged("dir_publish").await;

    std::fs::write(&s.snapshot_path, &snap2).unwrap();
    await_event(&mut s.events, "epoch 2 installs", |e| {
        matches!(e, MeshEvent::SnapshotInstalled { epoch: 2, .. })
    })
    .await;
    logged("fetch epoch=2").await;

    let lines = log.lines();
    assert_eq!(
        lines.iter().filter(|l| *l == "accepted").count(),
        1,
        "the seat did not dial again: {lines:?}"
    );
    assert!(
        log.closes.lock().unwrap().is_empty(),
        "the session's connection stays open"
    );
    s.stop().await;
}

/// Keeps the peer and the address of every line that has an address.
#[derive(Clone, Default)]
struct Addresses(Arc<Mutex<BTreeMap<String, String>>>);

impl tracing::Subscriber for Addresses {
    fn enabled(&self, _: &tracing::Metadata<'_>) -> bool {
        true
    }
    fn new_span(&self, _: &tracing::span::Attributes<'_>) -> tracing::span::Id {
        tracing::span::Id::from_u64(1)
    }
    fn record(&self, _: &tracing::span::Id, _: &tracing::span::Record<'_>) {}
    fn record_follows_from(&self, _: &tracing::span::Id, _: &tracing::span::Id) {}
    fn event(&self, event: &tracing::Event<'_>) {
        #[derive(Default)]
        struct Fields(BTreeMap<&'static str, String>);
        impl tracing::field::Visit for Fields {
            fn record_debug(&mut self, field: &tracing::field::Field, value: &dyn std::fmt::Debug) {
                self.0.insert(field.name(), format!("{value:?}"));
            }
        }
        let mut fields = Fields::default();
        event.record(&mut fields);
        if fields.0.get("message").map(String::as_str) == Some("relay_hint_stripped") {
            let mut take = |name| fields.0.remove(name).expect("the line names it");
            self.0.lock().unwrap().insert(take("peer"), take("url"));
        }
    }
    fn enter(&self, _: &tracing::span::Id) {}
    fn exit(&self, _: &tracing::span::Id) {}
}

/// A relay address that this seat leaves out can come from a coordinator's directory.
/// It reaches the log cut, and with nothing in it that a terminal or a log reader would
/// follow, whether it was a coordinator's address or another peer's.
#[tokio::test]
async fn a_relay_address_that_is_left_out_reaches_the_log_cut_and_escaped() {
    let log = Addresses::default();
    let _logged = tracing::subscriber::set_default(log.clone());
    let dir = tempfile::tempdir().unwrap();
    let root = MeshRoot::generate();
    let id_m = seat_id(&dir.path().join("m"));
    let (id_c, id_p) = (
        *secret(4).public().as_bytes(),
        *secret(5).public().as_bytes(),
    );
    // No relay is signed, so every relay address is left out.
    let members = [
        (id_m, "00000000-0000-4000-8000-0000000000a1"),
        (id_c, "00000000-0000-4000-8000-0000000000a2"),
        (id_p, "00000000-0000-4000-8000-0000000000a3"),
    ];
    let boot = snapshot_bytes(&root, 1, &members, &[]);
    let address = format!("https://x\n\u{1b}[31m{}", "y".repeat(200));
    let spec = SeatSpec {
        serve_coordinator: false,
        coordinators: vec![CoordinatorPeer {
            id: id_c,
            relay_url: Some(address.clone()),
            hints: vec![],
        }],
        static_peers: vec![StaticPeer {
            id: id_p,
            relay_url: Some(address),
            hints: vec![],
        }],
        poll: NEVER_POLLS,
    };
    let m = seat(&dir.path().join("m"), &root, &boot, spec).await;
    let both = async {
        while log.0.lock().unwrap().len() < 2 {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    };
    tokio::time::timeout(PATIENCE, both)
        .await
        .expect("a line for each of the two");
    m.stop().await;
    let hex = |id: [u8; 32]| id.iter().map(|b| format!("{b:02x}")).collect::<String>();
    let shown = format!(r"https://x\n\u{{1b}}[31m{}", "y".repeat(113));
    let want = BTreeMap::from([(hex(id_c), shown.clone()), (hex(id_p), shown)]);
    assert_eq!(*log.0.lock().unwrap(), want);
}
