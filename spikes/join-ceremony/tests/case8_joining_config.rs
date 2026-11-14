// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! Case 8 (a wrong coordinator id; a wrong entitlement address in a joining
//! machine's config), and case 1's REAL-proxd arm, which shares the rig.
//!
//! The rig: the in-process hosted relay and coordinator on 127.0.0.1
//! (`common::hosted`), a tenant slot filled with a snapshot that names the
//! coordinator, one in-process member, and the proxd seats under test; a
//! recording HTTP stub as the entitlement service (right or wrong). Each proxd
//! is a joining machine as the PRD's interim leaves it: a root key, the
//! relay's coordinates typed into `config.toml`, and NO snapshot. Each proxd
//! binds its mesh UDP socket on ALL interfaces (no config key for it), gated
//! only by admission, for the run's duration; every set it holds names
//! throwaway keys only. The relay and the stub listen on 127.0.0.1 only.
//!
//! Arm 8c runs in-process (`loopback_only = true`): a recording endpoint at
//! the wrong id, reachable by dial hints, says what a wrong coordinator id
//! discloses to the host that holds it.
//!
//! Demonstrations, run and cited as run.

mod common;

use std::os::unix::fs::PermissionsExt as _;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use common::hosted::*;
use common::stub::{self, Reply};
use common::*;
use proxenos_ipc::{MembershipView, MeshId, MeshTransport as _};
use proxenos_mesh::endpoint::bind_endpoint_view;
use proxenos_mesh::{COORD_ALPN, CoordinatorPeer, MeshEvent, load_or_create_transport_key};
use proxenos_mesh_cert::MeshRoot;
use tempfile::TempDir;
use tokio::io::AsyncReadExt as _;

const COORD: &str = "00000000-0000-4000-8000-0000000000c1";
const MEMBER: &str = "00000000-0000-4000-8000-0000000000a1";
const JOINER: &str = "00000000-0000-4000-8000-0000000000f1";

/// How long each proxd joining machine is watched.
const WATCH: Duration = Duration::from_secs(30);
/// 8b's watch: past one coordinator dial bound (`DIAL_BOUND`, 30 s,
/// `supervisor.rs` :4597), so a dial that never resolves shows its timeout.
const WATCH_PAST_DIAL_BOUND: Duration = Duration::from_secs(50);

/// A fresh state dir with a transport key (so its id can be minted into the
/// slot's snapshot) and the root key; no snapshot.
fn joining_state(root: &MeshRoot) -> (tempfile::TempDir, [u8; 32]) {
    let state = private_dir();
    let id = key_id(state.path());
    std::fs::set_permissions(
        state.path().join("mesh"),
        std::fs::Permissions::from_mode(0o700),
    )
    .unwrap();
    std::fs::write(
        state.path().join("mesh/root-pub.sec1"),
        root.root_public_sec1(),
    )
    .unwrap();
    (state, id)
}

fn joining_config(relay: &str, coordinator_hex: &str, entitlement: &str) -> String {
    format!(
        "{MESH_HEAD}relay_urls = [\"{relay}\"]\n\n\
         [[mesh.coordinators]]\nendpoint_id = \"{coordinator_hex}\"\nrelay_url = \"{relay}\"\n\n\
         [mesh.entitlement]\nurl = \"{entitlement}\"\nmanaged_suffixes = [\"127.0.0.1\"]\n"
    )
}

const MESH_HEAD: &str = "[mesh]\nverifier_policy = \"allow-dev-software\"\nlan_discovery = false\n";

/// Fill the tenant's slot with `members` + the coordinator + one in-process
/// member (case 2's path); keep the member's connection for the rig's life.
async fn fill_slot(
    dir: &std::path::Path,
    hosted: &Hosted,
    root: &MeshRoot,
    token: &str,
    extra: &[([u8; 32], &str)],
) -> (proxenos_ipc::IrohTransport, Box<dyn proxenos_ipc::MeshConn>) {
    let member_id = key_id(&dir.join("member"));
    let mut members = vec![(hosted.coord_id, COORD), (member_id, MEMBER)];
    members.extend_from_slice(extra);
    let snap = snapshot_bytes(root, 1, &members);
    let member = hosted
        .seat(
            &dir.join("member"),
            Some(token),
            set_from(&snap, &root.root_public_sec1()),
        )
        .await;
    assert!(
        relay_connected(&member).await,
        "the member is admitted (warming)"
    );
    let conn = dial_coord_via_relay(&member, hosted).await.unwrap();
    request(conn.as_ref(), fetch(&root.root_public_sec1(), 1))
        .await
        .unwrap();
    let r = request(conn.as_ref(), publish(&snap)).await.unwrap();
    assert!(
        format!("{:?}", r.body).contains("Installed"),
        "the slot fills"
    );
    (member, conn)
}

fn proxd_lines(p: &Proxd, keys: &[&str]) -> String {
    p.printed()
        .lines()
        .filter(|l| keys.iter().any(|k| l.contains(k)))
        .map(|l| l.chars().take(400).collect::<String>())
        .collect::<Vec<_>>()
        .join("\n")
}

fn event_kinds(hosted: &Hosted, id: &[u8; 32]) -> Vec<String> {
    hosted
        .events_for(id)
        .iter()
        .map(|e| {
            format!(
                "{}{}",
                e["event"].as_str().unwrap_or("?"),
                e["detail"]
                    .as_str()
                    .map(|d| format!(" ({d})"))
                    .unwrap_or_default()
            )
        })
        .collect()
}

/// Case 1, real proxd: a joining machine with the RIGHT coordinates and a
/// working entitlement service reaches the relay (admitted: it is a member of
/// the relay's copy) and still installs nothing; the reject is its own.
#[tokio::test(flavor = "multi_thread")]
async fn case1_real_proxd_joining_machine_is_admitted_by_the_relay_and_still_fetches_nothing() {
    capture_logs();
    let dir = TempDir::new().unwrap();
    let hosted = Hosted::start(dir.path()).await;
    let root = MeshRoot::generate();
    let token = hosted.token(&root);
    let (state, joiner_id) = joining_state(&root);
    let _slot = fill_slot(dir.path(), &hosted, &root, &token, &[(joiner_id, JOINER)]).await;

    let ent = stub::start(Reply::Voucher(token.clone())).await;
    std::fs::write(
        state.path().join("config.toml"),
        joining_config(
            &hosted.url,
            &hex(&hosted.coord_id),
            &format!("http://{}", ent.addr),
        ),
    )
    .unwrap();
    let mut p = spawn_proxd(state, &[]);
    assert!(
        p.wait_for("mesh_started", Duration::from_secs(60))
            .await
            .unwrap()
    );
    let port = p.udp_port().ok();
    tokio::time::sleep(WATCH).await;
    let running = p.child.try_wait().unwrap().is_none();
    let snapshot_written = p.state.join("mesh/snapshot.bin").exists();
    let voucher_cached = p.state.join("mesh/voucher.b64").exists();
    let requests = ent.requests.lock().unwrap().clone();
    let coord_hex = hex(&hosted.coord_id);
    let coord_side: Vec<String> = logs()
        .lines()
        .filter(|l| l.contains(&hex(&joiner_id)))
        .map(|l| l.chars().take(300).collect())
        .collect();
    show(
        "case 1 real proxd",
        &format!(
            "joiner={}\ncoordinator={coord_hex}\nwildcard UDP port={port:?}\nrunning after {WATCH:?}={running}\n\
             snapshot.bin written={snapshot_written}\nvoucher cached={voucher_cached}\n\
             entitlement requests={}\nrelay events for joiner={:?}\n--- proxd lines ---\n{}\n\
             --- in-process lines naming the joiner ---\n{}",
            hex(&joiner_id),
            requests.len(),
            event_kinds(&hosted, &joiner_id),
            proxd_lines(
                &p,
                &[
                    "coordinator",
                    "voucher",
                    "entitlement",
                    "relay",
                    "mesh_started",
                    "snapshot"
                ]
            ),
            coord_side.join("\n")
        ),
    );
    assert!(running, "the joining proxd stays up");
    assert!(
        voucher_cached && !requests.is_empty(),
        "it fetched a voucher"
    );
    assert!(
        event_kinds(&hosted, &joiner_id)
            .iter()
            .any(|e| e == "allow"),
        "the relay admitted it (control: the path to the coordinator is open)"
    );
    assert!(!snapshot_written, "and it never installed a snapshot");
    assert!(
        p.printed().contains("rejected locally"),
        "its own hook rejected the coordinator"
    );
    p.stop().await;
    hosted.stop();
}

/// 8a. A WRONG entitlement address: the joining machine POSTs to whatever
/// host is typed, and gets no voucher; the relay then refuses it.
#[tokio::test(flavor = "multi_thread")]
async fn case8a_a_wrong_entitlement_address_receives_the_root_key_and_the_relay_refuses_the_seat() {
    capture_logs();
    let dir = TempDir::new().unwrap();
    let hosted = Hosted::start(dir.path()).await;
    let root = MeshRoot::generate();
    let token = hosted.token(&root);
    let (state, joiner_id) = joining_state(&root);
    let _slot = fill_slot(dir.path(), &hosted, &root, &token, &[(joiner_id, JOINER)]).await;

    let wrong = stub::start(Reply::NotHere).await;
    std::fs::write(
        state.path().join("config.toml"),
        joining_config(
            &hosted.url,
            &hex(&hosted.coord_id),
            &format!("http://{}", wrong.addr),
        ),
    )
    .unwrap();
    let mut p = spawn_proxd(state, &[]);
    assert!(
        p.wait_for("mesh_started", Duration::from_secs(60))
            .await
            .unwrap()
    );
    tokio::time::sleep(WATCH).await;
    let running = p.child.try_wait().unwrap().is_none();
    let requests = wrong.requests.lock().unwrap().clone();
    let root_hex = hex(&root.root_public_sec1());
    let disclosed_root = requests.iter().any(|r| r.contains(&root_hex));
    show(
        "8a wrong entitlement address",
        &format!(
            "running={running}\nrequests to the wrong host={}\nfirst request, verbatim:\n{}\n\
             carries the full root public key={disclosed_root}\nvoucher cached={}\n\
             relay events for joiner={:?}\n--- proxd lines ---\n{}",
            requests.len(),
            requests.first().cloned().unwrap_or_default(),
            p.state.join("mesh/voucher.b64").exists(),
            event_kinds(&hosted, &joiner_id),
            proxd_lines(
                &p,
                &["voucher", "entitlement", "relay", "denied", "unauthorized"]
            ),
        ),
    );
    assert!(running);
    assert!(
        disclosed_root,
        "the wrong host received the root public key"
    );
    assert!(!p.state.join("mesh/voucher.b64").exists(), "no voucher");
    assert!(
        !event_kinds(&hosted, &joiner_id)
            .iter()
            .any(|e| e == "allow"),
        "without a voucher the relay never admits the seat"
    );
    p.stop().await;
    hosted.stop();
}

/// 8b. A WRONG coordinator id (well-formed, not the coordinator, not on the
/// relay), real proxd: what the machine does.
#[tokio::test(flavor = "multi_thread")]
async fn case8b_a_wrong_coordinator_id_dials_nowhere_useful_and_the_seat_stays_up() {
    capture_logs();
    let dir = TempDir::new().unwrap();
    let hosted = Hosted::start(dir.path()).await;
    let root = MeshRoot::generate();
    let token = hosted.token(&root);
    let (state, joiner_id) = joining_state(&root);
    let _slot = fill_slot(dir.path(), &hosted, &root, &token, &[(joiner_id, JOINER)]).await;
    let wrong_id = key_id(&dir.path().join("wrong"));

    let ent = stub::start(Reply::Voucher(token.clone())).await;
    std::fs::write(
        state.path().join("config.toml"),
        joining_config(
            &hosted.url,
            &hex(&wrong_id),
            &format!("http://{}", ent.addr),
        ),
    )
    .unwrap();
    let mut p = spawn_proxd(state, &[]);
    assert!(
        p.wait_for("mesh_started", Duration::from_secs(60))
            .await
            .unwrap()
    );
    tokio::time::sleep(WATCH_PAST_DIAL_BOUND).await;
    let running = p.child.try_wait().unwrap().is_none();
    show(
        "8b wrong coordinator id (real proxd)",
        &format!(
            "wrong id={}\nrunning={running}\nrelay events for joiner={:?}\n--- proxd lines ---\n{}",
            hex(&wrong_id),
            event_kinds(&hosted, &joiner_id),
            proxd_lines(&p, &["coordinator", "relay"]),
        ),
    );
    assert!(
        p.printed().contains("coordinator dial timed out"),
        "a dial to an id the relay cannot reach runs to the dial bound"
    );
    assert!(running, "a wrong coordinator id does not stop the seat");
    assert!(!p.state.join("mesh/snapshot.bin").exists());
    p.stop().await;
    hosted.stop();

    // A malformed id (63 hex characters) is a startup refusal instead.
    let (state, _) = joining_state(&root);
    std::fs::write(
        state.path().join("config.toml"),
        joining_config("http://127.0.0.1:9", &"a".repeat(63), "http://127.0.0.1:9"),
    )
    .unwrap();
    let mut bad = spawn_proxd(state, &[]);
    let status = bad.wait_exit(Duration::from_secs(60)).await.unwrap();
    show(
        "8b malformed coordinator id",
        &format!(
            "{status:?}\n{}",
            proxd_lines(&bad, &["Error", "coordinator", "endpoint_id"])
        ),
    );
    assert!(!status.success(), "a malformed id refuses start");
}

/// What a recording endpoint at the wrong id sees: its own admission admits
/// every handshake and it records each connection's peer, ALPN and bytes.
#[derive(Debug)]
struct AdmitAny;
impl MembershipView for AdmitAny {
    fn admits(&self, _id: &MeshId) -> bool {
        true
    }
}

async fn recorder(
    dir: &std::path::Path,
) -> (Arc<proxenos_ipc::IrohTransport>, Arc<Mutex<Vec<String>>>) {
    let key = load_or_create_transport_key(&dir.join("wrong/mesh/transport.key")).unwrap();
    let t = Arc::new(
        bind_endpoint_view(
            &key,
            vec![COORD_ALPN.to_vec()],
            &[],
            Arc::new(AdmitAny),
            true,
            false,
        )
        .await
        .unwrap(),
    );
    let seen = Arc::new(Mutex::new(Vec::new()));
    {
        let t = t.clone();
        let seen = seen.clone();
        tokio::spawn(async move {
            while let Ok(conn) = t.accept().await {
                let seen = seen.clone();
                tokio::spawn(async move {
                    let peer = hex(&conn.peer_id());
                    let alpn = String::from_utf8_lossy(&conn.alpn()).into_owned();
                    let mut bytes = Vec::new();
                    if let Ok(Ok(mut s)) =
                        tokio::time::timeout(Duration::from_secs(5), conn.accept_stream()).await
                    {
                        let _ =
                            tokio::time::timeout(Duration::from_secs(2), s.read_to_end(&mut bytes))
                                .await;
                    }
                    let cause = format!(
                        "{:?}",
                        tokio::time::timeout(Duration::from_secs(5), conn.closed()).await
                    );
                    seen.lock().unwrap().push(format!(
                        "peer={peer} alpn={alpn} stream_bytes={} close={cause}",
                        bytes.len()
                    ));
                });
            }
        });
    }
    (t, seen)
}

/// 8c. In-process: a seat whose coordinator entry names a host that is not
/// in its set (epoch 0, and epoch 1 with a snapshot that does not name it),
/// and (control) one that names a MEMBER that is not the coordinator.
#[tokio::test(flavor = "multi_thread")]
async fn case8c_what_the_host_at_a_wrong_coordinator_id_learns() {
    capture_logs();
    let dir = TempDir::new().unwrap();
    let root = MeshRoot::generate();
    let (wrong, seen) = recorder(dir.path()).await;
    let wrong_peer = CoordinatorPeer {
        id: wrong.local_id(),
        relay_url: None,
        hints: wrong.bound_sockets(),
    };
    let mut table = String::new();

    // Epoch 0: no snapshot.
    let mut s0 = seat(
        &dir.path().join("s0"),
        &root.root_public_sec1(),
        SeatSpec {
            serve_coordinator: false,
            coordinators: vec![wrong_peer.clone()],
            static_peers: vec![],
            poll: Duration::from_secs(1),
            boot_snapshot: None,
        },
    )
    .await;
    tokio::time::sleep(Duration::from_secs(6)).await;
    table.push_str(&format!(
        "epoch 0, wrong id not in the (empty) set: seat={} recorder saw:\n  {}\n",
        hex(&s0.local_id),
        seen.lock().unwrap().join("\n  ")
    ));
    let epoch0 = seen.lock().unwrap().clone();
    while s0.events.try_recv().is_ok() {}
    s0.stop().await;
    seen.lock().unwrap().clear();

    // Epoch 1: a snapshot that names the seat but not the wrong host.
    let s1_id = key_id(&dir.path().join("s1"));
    let other = key_id(&dir.path().join("other-coord"));
    let snap = snapshot_bytes(&root, 1, &[(s1_id, JOINER), (other, COORD)]);
    let s1 = seat(
        &dir.path().join("s1"),
        &root.root_public_sec1(),
        SeatSpec {
            serve_coordinator: false,
            coordinators: vec![wrong_peer.clone()],
            static_peers: vec![],
            poll: Duration::from_secs(1),
            boot_snapshot: Some(snap),
        },
    )
    .await;
    tokio::time::sleep(Duration::from_secs(6)).await;
    table.push_str(&format!(
        "epoch 1, wrong id not a member: recorder saw:\n  {}\n",
        seen.lock().unwrap().join("\n  ")
    ));
    let epoch1 = seen.lock().unwrap().clone();
    s1.stop().await;
    seen.lock().unwrap().clear();

    // Control: the wrong id is a MEMBER (another machine of the mesh, not the
    // coordinator): the connection is admitted both ways and the seat speaks.
    let s2_id = key_id(&dir.path().join("s2"));
    let snap2 = snapshot_bytes(&root, 1, &[(s2_id, JOINER), (wrong.local_id(), MEMBER)]);
    let mut s2 = seat(
        &dir.path().join("s2"),
        &root.root_public_sec1(),
        SeatSpec {
            serve_coordinator: false,
            coordinators: vec![wrong_peer],
            static_peers: vec![],
            poll: Duration::from_secs(1),
            boot_snapshot: Some(snap2),
        },
    )
    .await;
    tokio::time::sleep(Duration::from_secs(8)).await;
    table.push_str(&format!(
        "control, wrong id is a member (not a coordinator): recorder saw:\n  {}\n",
        seen.lock().unwrap().join("\n  ")
    ));
    let member_case = seen.lock().unwrap().clone();
    let installed_from_wrong = std::iter::from_fn(|| s2.events.try_recv().ok()).any(|e| {
        matches!(
            e,
            MeshEvent::SnapshotInstalled {
                source: "coordinator",
                ..
            }
        )
    });
    s2.stop().await;

    let log = logs();
    table.push_str(&format!(
        "seat-side lines:\n  {}\n",
        log.lines()
            .filter(|l| l.contains("coordinator dial")
                || l.contains("coordinator_connected")
                || l.contains("fetch"))
            .take(12)
            .collect::<Vec<_>>()
            .join("\n  ")
    ));
    show("8c the host at a wrong coordinator id", &table);

    assert!(
        epoch0.iter().all(|r| r.contains("stream_bytes=0")) && !epoch0.is_empty(),
        "at epoch 0 the wrong host sees handshakes and no bytes"
    );
    assert!(
        epoch1.iter().all(|r| r.contains("stream_bytes=0")) && !epoch1.is_empty(),
        "at epoch 1 the same"
    );
    assert!(
        member_case.iter().any(|r| !r.contains("stream_bytes=0")),
        "control: a member at that id is sent the seat's request"
    );
    assert!(!installed_from_wrong);
}
