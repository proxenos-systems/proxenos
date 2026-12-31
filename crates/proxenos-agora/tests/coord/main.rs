// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! The coordinator-half hermetic matrix (byzantion/2.1): real iroh endpoint
//! pairs over loopback (`bind_endpoint_local` — no relay, no discovery, no
//! n0 contact), driving `proxenos/coord/1` end-to-end against a served
//! [`AgoraState`], plus the install-gate table + proptest pair.
//!
//! ONE consolidated binary (the macOS test-binary budget; the matklad
//! consolidation direction) — the table/proptest siblings live as modules
//! here rather than as separate `tests/*_table.rs`/`*_proptest.rs` binaries.

#![cfg(feature = "mesh")]

use std::collections::BTreeMap;
use std::path::Path;
use std::sync::{Arc, RwLock};
use std::time::Duration;

use prost::Message;
use proxenos_agora::coord::serve;
use proxenos_agora::store::{AgoraState, IngestSource, InstallOutcome};
use proxenos_ipc::{AdmissionHook, CloseCause, IrohTransport, MeshConn, MeshTransport};
use proxenos_mesh::COORD_ALPN;
use proxenos_mesh::coord::{
    CoordRequest, CoordResponse, DirectoryPublish, DirectoryQuery, FetchRequest, NodeAddr, Notify,
    PublishRequest, coord_request, coord_response, read_frame, write_frame,
};
use proxenos_mesh_cert::{AuthorizedSet, CertPayload, MeshRoot, SignedSnapshot, VerifierPolicy};
use tokio_util::sync::CancellationToken;

mod arrivals_proptest;
mod arrivals_table;
mod clock;
/// The byzantion/10.5a local twin — a REAL entitlement-gated relay. Rides this
/// binary rather than its own (the consolidation direction above) and reuses
/// the helpers below.
mod door;
mod door_measure;
mod door_run;
mod door_slots_measure;
mod local_twin;
mod mesh_ceiling;
mod nonmember_candidates;
mod path_open_spin;
mod relay_liveness;
mod relay_pages;
mod relay_shares;
mod replace;
mod replace_proptest;
mod replace_table;
mod seat_slots;
mod session_bounds;
mod starvation_measure;
mod stranger_memory_measure;

/// Everything the production log subscriber writes, for the journal tests
/// (`future/0188`).
#[derive(Clone, Default)]
struct Captured(Arc<std::sync::Mutex<Vec<u8>>>);

impl std::io::Write for Captured {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        self.0
            .lock()
            .expect("capture lock")
            .extend_from_slice(bytes);
        Ok(bytes.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

impl Captured {
    /// Install the shipped subscriber at its DEFAULT filter, writing here.
    /// The thread-local `set_default` guard (F-51: never a global install in
    /// tests), so the test's runtime must be current-thread.
    fn install(&self) -> tracing::subscriber::DefaultGuard {
        let sink = self.clone();
        tracing::subscriber::set_default(proxenos_agora::logging::subscriber(None, move || {
            sink.clone()
        }))
    }
}

/// The captured journal, every line of it, after checking the allow-list's
/// shape: below `error`, only agora's own targets (`agora`, `proxenos_agora*`).
/// The in-process seats' lines are judged too; under the shipped subscriber
/// they reach the capture only at `error`, as any foreign crate's would.
fn relay_journal(captured: &Captured) -> Vec<String> {
    let journal = String::from_utf8(captured.0.lock().expect("capture lock").clone())
        .expect("the formatter writes UTF-8");
    let lines: Vec<String> = journal.lines().map(str::to_owned).collect();
    // An event's FIRST line starts with its timestamp; a multi-line value (an
    // error chain's "Caused by:", a panic payload) continues on lines that do
    // not, and those belong to the event above. The shape is judged per event;
    // every line, continuations included, is still judged for VALUES.
    let event_heads = lines
        .iter()
        .filter(|line| line.starts_with(|c: char| c.is_ascii_digit()));
    for line in event_heads {
        // `<time> <LEVEL> <target>: …` (logging::SpanlessFormat).
        let mut columns = line.split_whitespace().skip(1);
        let (level, target) = (columns.next().unwrap_or(""), columns.next().unwrap_or(""));
        assert!(
            level == "ERROR" || target == "agora:" || target.starts_with("proxenos_agora"),
            "a foreign target reached the journal below error: {line}"
        );
    }
    lines
}

/// The values a journal line must not carry for a client: the loopback
/// address, and each of `ids` as a hex prefix (iroh's short form included)
/// and as a `[u8]` debug array. The fixture VALUES, never field names.
pub(crate) fn client_values(ids: &[&[u8]]) -> Vec<String> {
    let mut forbidden = vec!["127.0.0.1".to_string()];
    for value in ids {
        forbidden.push(proxenos_types::hex(value)[..10].to_string());
        forbidden.push(format!("{value:?}"));
    }
    forbidden
}

/// No line names the loopback client address or any of `ids`
/// ([`client_values`]).
fn assert_names_none(lines: &[String], ids: &[&[u8]]) {
    let forbidden = client_values(ids);
    for line in lines {
        for value in &forbidden {
            assert!(
                !line.contains(value.as_str()),
                "the relay journal names a client ({value}): {line}"
            );
        }
    }
}

/// Generous outer bound for every await (the ~20x multiplier discipline).
const PATIENCE: Duration = Duration::from_secs(15);

/// Take a seat's temporary directory into the daemon's custody on Windows
/// (Astra review A8-02): the supervisor reads the root and snapshot, and the
/// directory holding them, in custody, and a bare temporary directory
/// carries the profile's entries (the CI lane's grant
/// `BUILTIN\Administrators`). Nothing elsewhere.
fn custody_dir(dir: &std::path::Path) {
    #[cfg(windows)]
    proxenos_ipc::adopt_owner_only_dir(dir, &proxenos_ipc::current_process_user_sid().unwrap())
        .unwrap();
    #[cfg(not(windows))]
    let _ = dir;
}

fn payload(id: [u8; 32], device: &str) -> CertPayload {
    CertPayload {
        endpoint_id: id.to_vec(),
        device_uuid: device.to_string(),
        user_id: "u".to_string(),
        role: "member".to_string(),
        chain_depth: 1,
        allowed_routes: vec![],
        not_after_unix: proxenos_agora::boot::now_unix() + 30 * 86_400,
        format_version: 0, // stamped by mint
        // Keyed: the keyless rule (coordinator-roles part 1) refuses a member
        // with an empty slot at a seat on every protocol but coordination.
        // Agora's own endpoints are exempt; `snapshot_bytes_keyless` mints
        // the members a test wants keyless.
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

/// As [`snapshot_bytes`], with `keyless` members' capability slots empty.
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

fn set_from(bytes: &[u8], root_pub: &[u8]) -> AuthorizedSet {
    AuthorizedSet::from_snapshot(
        &SignedSnapshot::decode(bytes).unwrap(),
        root_pub,
        proxenos_agora::boot::now_unix(),
        VerifierPolicy::AllowDevSoftware,
    )
    .unwrap()
}

pub(crate) fn secret(seed: u8) -> iroh::SecretKey {
    iroh::SecretKey::from_bytes(&[seed; 32])
}

/// Agora's own membership entry — agora is an ORDINARY MEMBER (its id is in
/// every snapshot, exactly like the join-packet design), and symmetric
/// admission means a dialing member's own hook must admit AGORA's id too.
/// The id matches the `TestAgora` provisioned seed (0xaa × 32).
fn agora_member() -> ([u8; 32], &'static str) {
    (
        *iroh::SecretKey::from_bytes(&[0xaa; 32]).public().as_bytes(),
        "00000000-0000-4000-8000-00000000a90a",
    )
}

/// Agora's transport key at `dir/transport.key` (the injected-key path),
/// provisioned there when absent.
fn agora_key(dir: &Path) -> proxenos_mesh::TransportKey {
    let key_path = dir.join("transport.key");
    if !key_path.exists() {
        // Provision (inject) a fixed identity: hex seed, owner-only
        // custody (0600 / owner-only DACL — what load_transport_key
        // demands).
        std::fs::write(&key_path, "aa".repeat(32)).unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&key_path, std::fs::Permissions::from_mode(0o600)).unwrap();
        }
        #[cfg(windows)]
        proxenos_ipc::set_owner_only_acl(&key_path).unwrap();
    }
    proxenos_mesh::load_transport_key(&key_path).unwrap()
}

/// A served agora over loopback: state + endpoint + the serve task.
struct TestAgora {
    state: Arc<AgoraState>,
    id: [u8; 32],
    hints: Vec<std::net::SocketAddr>,
    transport: Arc<IrohTransport>,
    token: CancellationToken,
    task: tokio::task::JoinHandle<()>,
}

impl TestAgora {
    /// Boot an agora on `boot` bytes in `dir` (transport key provisioned at
    /// `dir/transport.key` — the injected-key path).
    async fn start(dir: &Path, root: &MeshRoot, boot: &[u8]) -> Self {
        let key = agora_key(dir);
        let id = key.endpoint_id();
        let shared = Arc::new(RwLock::new(AuthorizedSet::default()));
        let state = Arc::new(AgoraState::new(
            root.root_public_sec1(),
            VerifierPolicy::AllowDevSoftware,
            shared.clone(),
        ));
        assert!(matches!(
            state.install(boot, IngestSource::Boot),
            InstallOutcome::Installed { .. }
        ));
        let transport = proxenos_agora::coord::bind_single_mesh(&key, &[], shared, true, false)
            .await
            .unwrap();
        let hints = transport.transport().bound_sockets();
        let kept = transport.transport().clone();
        let token = CancellationToken::new();
        let task = tokio::spawn(serve(state.clone(), transport, token.child_token()));
        Self {
            state,
            id,
            hints,
            transport: kept,
            token,
            task,
        }
    }

    async fn stop(self) {
        self.token.cancel();
        let _ = self.task.await;
    }
}

/// A member endpoint dialing the coord service.
async fn member_conn(
    seed: u8,
    member_set: AuthorizedSet,
    agora: &TestAgora,
) -> (Arc<IrohTransport>, Arc<dyn MeshConn>) {
    let transport = Arc::new(
        IrohTransport::bind_local(
            secret(seed),
            vec![COORD_ALPN.to_vec()],
            AdmissionHook::new(Arc::new(RwLock::new(member_set))),
        )
        .await
        .unwrap()
        .0,
    );
    let conn: Arc<dyn MeshConn> = transport
        .dial_for_test(agora.id, &agora.hints, COORD_ALPN)
        .await
        .unwrap();
    (transport, conn)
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

/// Await the server-initiated Notify on a member's dialed connection.
async fn await_notify(conn: &Arc<dyn MeshConn>) -> Notify {
    tokio::time::timeout(PATIENCE, async {
        let mut stream = conn.accept_stream().await.unwrap();
        read_frame::<_, Notify>(&mut stream).await.unwrap()
    })
    .await
    .expect("notify timed out")
}

#[tokio::test]
async fn fetch_arms_over_the_wire() {
    let dir = tempfile::tempdir().unwrap();
    let root = MeshRoot::generate();
    let id_a = *secret(1).public().as_bytes();
    let members = [
        (id_a, "00000000-0000-4000-8000-0000000000da"),
        agora_member(),
    ];
    let snap1 = snapshot_bytes(&root, 1, &members, &[]);
    let agora = TestAgora::start(dir.path(), &root, &snap1).await;
    let authority = root.root_public_sec1();

    let member_set = set_from(&snap1, &authority);
    let (_t, conn) = member_conn(1, member_set, &agora).await;

    // Behind (deny-all boot claim 0) → the stored bytes verbatim.
    match request(&conn, fetch(&authority, 0)).await.body {
        Some(coord_response::Body::Newer(n)) => assert_eq!(n.snapshot, snap1),
        other => panic!("expected newer, got {other:?}"),
    }
    // Current → not-newer.
    assert!(matches!(
        request(&conn, fetch(&authority, 1)).await.body,
        Some(coord_response::Body::NotNewer(_))
    ));
    // Ahead → the reconciliation arm.
    assert!(matches!(
        request(&conn, fetch(&authority, 7)).await.body,
        Some(coord_response::Body::SendMeYours(_))
    ));
    // Unknown authority → refused.
    assert!(matches!(
        request(&conn, fetch(b"someone-else", 0)).await.body,
        Some(coord_response::Body::FetchRefused(_))
    ));

    agora.stop().await;
}

/// coordinator-roles part 1, pin 5 (single-mesh half): agora's single-mesh
/// coordinator admits a member with no capability key and serves it, as
/// before the rule. Its endpoint names the rule's exemption; the rule is the
/// seat's.
#[tokio::test]
async fn the_single_mesh_coordinator_admits_a_keyless_member() {
    let dir = tempfile::tempdir().unwrap();
    let root = MeshRoot::generate();
    let id_k = *secret(1).public().as_bytes();
    let members = [
        (id_k, "00000000-0000-4000-8000-0000000000da"),
        agora_member(),
    ];
    let snap1 = snapshot_bytes_keyless(&root, 1, &members, &[id_k]);
    let agora = TestAgora::start(dir.path(), &root, &snap1).await;
    let authority = root.root_public_sec1();
    let member_set = set_from(&snap1, &authority);
    assert!(
        member_set.is_keyless(&id_k),
        "the fixture's member has an empty slot"
    );

    let (_t, conn) = member_conn(1, member_set, &agora).await;
    match request(&conn, fetch(&authority, 0)).await.body {
        Some(coord_response::Body::Newer(n)) => assert_eq!(n.snapshot, snap1),
        other => panic!("expected newer, got {other:?}"),
    }
    agora.stop().await;
}

/// owed/release-readiness/t13/85: agora coordinates when its OWN certificate
/// holds no capability key. A control, not a pin: agora reads no capability
/// slot, so it has no check of its own that this holds in place. It stands
/// against a later change that would make the coordinator need a key.
#[tokio::test]
async fn the_single_mesh_coordinator_serves_with_no_capability_key_of_its_own() {
    let dir = tempfile::tempdir().unwrap();
    let root = MeshRoot::generate();
    let (id_a, id_b) = (
        *secret(1).public().as_bytes(),
        *secret(2).public().as_bytes(),
    );
    let members = [
        (id_a, "00000000-0000-4000-8000-0000000000da"),
        (id_b, "00000000-0000-4000-8000-0000000000db"),
        agora_member(),
    ];
    let keyless = [agora_member().0];
    let snap1 = snapshot_bytes_keyless(&root, 1, &members, &keyless);
    let snap2 = snapshot_bytes_keyless(&root, 2, &members, &keyless);
    let agora = TestAgora::start(dir.path(), &root, &snap1).await;
    let authority = root.root_public_sec1();
    let set = set_from(&snap1, &authority);
    assert!(
        set.is_keyless(&agora.id) && !set.is_keyless(&id_a) && !set.is_keyless(&id_b),
        "the fixture's coordinator, and no other member, has an empty slot"
    );

    // Each member's own hook carries the seat's rule, and lets it dial a
    // keyless member for coordination.
    let (_ta, conn_a) = member_conn(1, set.clone(), &agora).await;
    let (_tb, conn_b) = member_conn(2, set, &agora).await;
    match request(&conn_a, fetch(&authority, 0)).await.body {
        Some(coord_response::Body::Newer(n)) => assert_eq!(n.snapshot, snap1),
        other => panic!("expected newer, got {other:?}"),
    }
    match request(&conn_a, publish(&snap2)).await.body {
        Some(coord_response::Body::Installed(i)) => assert_eq!(i.epoch, 2),
        other => panic!("expected installed, got {other:?}"),
    }
    assert_eq!(await_notify(&conn_b).await.epoch, 2);
    agora.stop().await;
}

/// Owed t9/109: the loop closes its endpoint before it returns. Left to its
/// last handle's drop, the endpoint is aborted, and the shutdown closes just
/// queued can be lost. The test's own handle keeps the endpoint alive, so that
/// loss itself is not observed here; the hosted twin is
/// `hosted_multitenant::the_hosted_coordinator_closes_its_endpoint_when_it_stops`.
#[tokio::test]
async fn the_single_mesh_coordinator_closes_its_endpoint_when_it_stops() {
    let dir = tempfile::tempdir().unwrap();
    let root = MeshRoot::generate();
    let id_m = *secret(1).public().as_bytes();
    let members = [
        (id_m, "00000000-0000-4000-8000-0000000000da"),
        agora_member(),
    ];
    let snap1 = snapshot_bytes(&root, 1, &members, &[]);
    let agora = TestAgora::start(dir.path(), &root, &snap1).await;
    let authority = root.root_public_sec1();
    let (_t, conn) = member_conn(1, set_from(&snap1, &authority), &agora).await;
    request(&conn, fetch(&authority, 0)).await;

    let transport = agora.transport.clone();
    assert!(!transport.is_closed(), "the control");
    tokio::time::timeout(PATIENCE, agora.stop())
        .await
        .expect("the loop ends");
    assert!(transport.is_closed(), "the endpoint was left open");
    let cause = tokio::time::timeout(PATIENCE, conn.closed())
        .await
        .expect("the member sees a close");
    assert!(
        matches!(&cause, CloseCause::Peer { code: 0, reason } if reason == b"shutdown"),
        "the member reads the loop's own close, not the endpoint's: {cause:?}"
    );
}

#[tokio::test]
async fn reconciliation_refeeds_a_stale_coordinator() {
    // The ZDR stale-restart shape, hermetic: agora boots on STALE epoch-1
    // state; a member that already installed epoch 2 polls, is told
    // send-me-yours, publishes — agora installs and then serves epoch 2.
    let dir = tempfile::tempdir().unwrap();
    let root = MeshRoot::generate();
    let id_a = *secret(1).public().as_bytes();
    let members = [
        (id_a, "00000000-0000-4000-8000-0000000000da"),
        agora_member(),
    ];
    let snap1 = snapshot_bytes(&root, 1, &members, &[]);
    let snap2 = snapshot_bytes(&root, 2, &members, &[]);
    let agora = TestAgora::start(dir.path(), &root, &snap1).await;
    let authority = root.root_public_sec1();

    let (_t, conn) = member_conn(1, set_from(&snap2, &authority), &agora).await;

    // The member's poll: its claim (2) is AHEAD of stale agora (1).
    assert!(matches!(
        request(&conn, fetch(&authority, 2)).await.body,
        Some(coord_response::Body::SendMeYours(_))
    ));
    // The member re-feeds (every member is a re-feeder).
    match request(&conn, publish(&snap2)).await.body {
        Some(coord_response::Body::Installed(i)) => assert_eq!(i.epoch, 2),
        other => panic!("expected installed, got {other:?}"),
    }
    assert_eq!(agora.state.epoch(), 2);
    // A probe fetch behind the new state gets epoch 2's bytes.
    match request(&conn, fetch(&authority, 1)).await.body {
        Some(coord_response::Body::Newer(n)) => assert_eq!(n.snapshot, snap2),
        other => panic!("expected newer, got {other:?}"),
    }
    // Idempotent re-publish is not an error; rollback is refused.
    assert!(matches!(
        request(&conn, publish(&snap2)).await.body,
        Some(coord_response::Body::Installed(_))
    ));
    assert!(matches!(
        request(&conn, publish(&snap1)).await.body,
        Some(coord_response::Body::PublishRefused(_))
    ));

    agora.stop().await;
}

/// Also `future/0188`'s coordinator half: the open, notify, revoke and close
/// lines this test drives name no member at the default filter.
#[tokio::test]
async fn publish_pushes_notify_and_tears_down_the_revoked_member() {
    let captured = Captured::default();
    let _guard = captured.install();
    let dir = tempfile::tempdir().unwrap();
    let root = MeshRoot::generate();
    let (id_a, id_b) = (
        *secret(1).public().as_bytes(),
        *secret(2).public().as_bytes(),
    );
    let members = [
        (id_a, "00000000-0000-4000-8000-0000000000da"),
        (id_b, "00000000-0000-4000-8000-0000000000db"),
        agora_member(),
    ];
    let snap1 = snapshot_bytes(&root, 1, &members, &[]);
    let snap2 = snapshot_bytes(
        &root,
        2,
        &members,
        &["00000000-0000-4000-8000-0000000000db"],
    );
    let agora = TestAgora::start(dir.path(), &root, &snap1).await;
    let authority = root.root_public_sec1();

    let (_ta, conn_a) = member_conn(1, set_from(&snap1, &authority), &agora).await;
    let (_tb, conn_b) = member_conn(2, set_from(&snap1, &authority), &agora).await;

    // a publishes the revocation of b.
    match request(&conn_a, publish(&snap2)).await.body {
        Some(coord_response::Body::Installed(i)) => assert_eq!(i.epoch, 2),
        other => panic!("expected installed, got {other:?}"),
    }

    // The surviving member gets the push (fetches on the same path it polls
    // on); the revoked member observes the lockstep teardown, not a notify.
    let notify = await_notify(&conn_a).await;
    assert_eq!(notify.epoch, 2);
    assert_eq!(notify.authority_key_sec1, authority);
    let cause = tokio::time::timeout(PATIENCE, conn_b.closed())
        .await
        .expect("revoked member's coord conn must close");
    assert_eq!(
        cause,
        CloseCause::Peer {
            code: 2,
            reason: b"revoked".to_vec(),
        }
    );

    // The revoked member's redial is refused at admission (its own stale
    // hook still allows; the refusal is agora's).
    let redial = IrohTransport::bind_local(
        secret(2),
        vec![COORD_ALPN.to_vec()],
        AdmissionHook::new(Arc::new(RwLock::new(set_from(&snap1, &authority)))),
    )
    .await
    .unwrap()
    .0;
    match redial
        .dial_for_test(agora.id, &agora.hints, COORD_ALPN)
        .await
    {
        Err(_) => {}
        Ok(conn) => {
            let cause = tokio::time::timeout(PATIENCE, conn.closed())
                .await
                .expect("refused redial must die");
            assert!(
                matches!(cause, CloseCause::Peer { code: 1, .. }),
                "the refusal is agora's admission reject: {cause:?}"
            );
        }
    }

    let journal = relay_journal(&captured);
    assert!(
        ["coord_conn_opened", "notify_pushed", "coord_conn_revoked"]
            .iter()
            .all(|event| journal.iter().any(|line| line.contains(event))),
        "the capture must see the coordinator's lifecycle lines; got {journal:?}"
    );
    assert_names_none(&journal, &[&id_a, &id_b]);

    agora.stop().await;
}

#[tokio::test]
async fn stranger_is_refused_at_admission_before_any_coord_byte() {
    let dir = tempfile::tempdir().unwrap();
    let root = MeshRoot::generate();
    let id_a = *secret(1).public().as_bytes();
    let snap1 = snapshot_bytes(
        &root,
        1,
        &[
            (id_a, "00000000-0000-4000-8000-0000000000da"),
            agora_member(),
        ],
        &[],
    );
    let agora = TestAgora::start(dir.path(), &root, &snap1).await;

    // seed 9 is NOT in the membership.
    let stranger = IrohTransport::bind_local(
        secret(9),
        vec![COORD_ALPN.to_vec()],
        AdmissionHook::new(Arc::new(RwLock::new(set_from(
            &snap1,
            &root.root_public_sec1(),
        )))),
    )
    .await
    .unwrap()
    .0;
    match stranger
        .dial_for_test(agora.id, &agora.hints, COORD_ALPN)
        .await
    {
        Err(_) => {}
        Ok(conn) => {
            let cause = tokio::time::timeout(PATIENCE, conn.closed())
                .await
                .expect("stranger conn must die");
            assert!(matches!(cause, CloseCause::Peer { code: 1, .. }));
        }
    }

    agora.stop().await;
}

/// future/0120 on agora's own bind: [`bind_single_mesh`]'s view judges
/// membership at the wall clock, as a seat's does, so a member whose cert
/// lapsed since the install is refused at admission. The set is built two days
/// back, when the cert was still in its window, so plain membership still
/// answers yes; the live member, admitted by the same set, is the control.
///
/// [`bind_single_mesh`]: proxenos_agora::coord::bind_single_mesh
#[tokio::test]
async fn the_single_mesh_coordinator_refuses_a_member_whose_cert_lapsed_after_the_install() {
    let root = MeshRoot::generate();
    let (id_lapsed, id_live) = (
        *secret(1).public().as_bytes(),
        *secret(2).public().as_bytes(),
    );
    let now = proxenos_agora::boot::now_unix();
    let mut lapsed = payload(id_lapsed, "00000000-0000-4000-8000-0000000000da");
    lapsed.not_after_unix = now - 86_400;
    let (id_agora, agora_device) = agora_member();
    let certs = [
        root.mint(lapsed).unwrap(),
        root.mint(payload(id_live, "00000000-0000-4000-8000-0000000000db"))
            .unwrap(),
        root.mint(payload(id_agora, agora_device)).unwrap(),
    ];
    let snapshot = root.sign_snapshot(1, &certs, &[]).expect("sign snapshot");
    let installed = || {
        Arc::new(RwLock::new(
            AuthorizedSet::from_snapshot(
                &snapshot,
                &root.root_public_sec1(),
                now - 2 * 86_400,
                VerifierPolicy::AllowDevSoftware,
            )
            .unwrap(),
        ))
    };
    assert!(
        installed().read().unwrap().contains(&id_lapsed),
        "the rig: the install admitted it"
    );
    let view = proxenos_agora::coord::SingleMeshAdmission(installed());
    let view: &dyn proxenos_ipc::MembershipView = &view;
    assert!(view.is_member(&id_live) && !view.is_member(&id_lapsed));

    let dir = tempfile::tempdir().unwrap();
    let key = agora_key(dir.path());
    let coordinator = proxenos_agora::coord::bind_single_mesh(&key, &[], installed(), true, false)
        .await
        .unwrap();
    let hints = coordinator.transport().bound_sockets();
    let (yielded_tx, mut yielded) = tokio::sync::mpsc::unbounded_channel();
    let accepting = tokio::spawn(async move {
        while let Ok(conn) = coordinator.accept().await {
            // The connection is sent whole, so it stays open until judged.
            if yielded_tx.send(conn).is_err() {
                return;
            }
        }
    });

    let member = async |seed| {
        IrohTransport::bind_local(
            secret(seed),
            vec![COORD_ALPN.to_vec()],
            AdmissionHook::new(installed()),
        )
        .await
        .unwrap()
        .0
    };
    let lapsed = member(1).await;
    match lapsed.dial_for_test(id_agora, &hints, COORD_ALPN).await {
        // A refusal that surfaces as the dial's own error must still be the
        // membership one: a refusal for another reason does not pass.
        Err(e) => {
            let text = format!("{e:?}");
            assert!(
                text.contains("endpoint not in mesh membership"),
                "refused otherwise: {text}"
            );
        }
        Ok(conn) => {
            let cause = tokio::time::timeout(PATIENCE, conn.closed())
                .await
                .expect("the coordinator admitted a lapsed member");
            assert_eq!(
                cause,
                CloseCause::Peer {
                    code: 1,
                    reason: b"unauthorized: endpoint not in mesh membership".to_vec(),
                }
            );
        }
    }

    let live = member(2).await;
    let _live_conn = live
        .dial_for_test(id_agora, &hints, COORD_ALPN)
        .await
        .unwrap();
    let first = tokio::time::timeout(PATIENCE, yielded.recv())
        .await
        .expect("the live member is yielded")
        .unwrap();
    assert_eq!(
        first.peer_id(),
        id_live,
        "the first connection yielded is the live member's"
    );
    accepting.abort();
}

#[tokio::test]
async fn directory_publish_query_about_self_and_prune() {
    let dir = tempfile::tempdir().unwrap();
    let root = MeshRoot::generate();
    let (id_a, id_b) = (
        *secret(1).public().as_bytes(),
        *secret(2).public().as_bytes(),
    );
    let members = [
        (id_a, "00000000-0000-4000-8000-0000000000da"),
        (id_b, "00000000-0000-4000-8000-0000000000db"),
        agora_member(),
    ];
    let snap1 = snapshot_bytes(&root, 1, &members, &[]);
    let snap2 = snapshot_bytes(
        &root,
        2,
        &members,
        &["00000000-0000-4000-8000-0000000000db"],
    );
    let agora = TestAgora::start(dir.path(), &root, &snap1).await;
    let authority = root.root_public_sec1();

    let (_ta, conn_a) = member_conn(1, set_from(&snap1, &authority), &agora).await;
    let (_tb, conn_b) = member_conn(2, set_from(&snap1, &authority), &agora).await;

    let entry = |id: [u8; 32], service: &str| NodeAddr {
        endpoint_id: id.to_vec(),
        services: vec![service.to_string()],
        relay_url: None,
        published_at_unix: 1_800_000_000,
    };
    let dir_publish = |e: NodeAddr| CoordRequest {
        body: Some(coord_request::Body::DirPublish(DirectoryPublish {
            entry: Some(e),
        })),
    };
    let dir_query = CoordRequest {
        body: Some(coord_request::Body::DirQuery(DirectoryQuery {})),
    };

    // About-self holds over the wire: a publishing b's entry is refused.
    assert!(matches!(
        request(&conn_a, dir_publish(entry(id_b, "presence")))
            .await
            .body,
        Some(coord_response::Body::DirRefused(_))
    ));
    assert!(matches!(
        request(&conn_a, dir_publish(entry(id_a, "presence")))
            .await
            .body,
        Some(coord_response::Body::DirAck(_))
    ));
    assert!(matches!(
        request(&conn_b, dir_publish(entry(id_b, "presence")))
            .await
            .body,
        Some(coord_response::Body::DirAck(_))
    ));
    match request(&conn_a, dir_query.clone()).await.body {
        Some(coord_response::Body::Listing(l)) => {
            let mut ids: Vec<_> = l.entries.iter().map(|e| e.endpoint_id.clone()).collect();
            ids.sort();
            let mut expect = vec![id_a.to_vec(), id_b.to_vec()];
            expect.sort();
            assert_eq!(ids, expect);
        }
        other => panic!("expected listing, got {other:?}"),
    }

    // The epoch-2 revocation prunes b's entry.
    request(&conn_a, publish(&snap2)).await;
    let _ = await_notify(&conn_a).await;
    match request(&conn_a, dir_query).await.body {
        Some(coord_response::Body::Listing(l)) => {
            assert_eq!(l.entries.len(), 1);
            assert_eq!(l.entries[0].endpoint_id, id_a.to_vec());
        }
        other => panic!("expected listing, got {other:?}"),
    }

    agora.stop().await;
}

/// The ZDR assertion: after ingest traffic (publish, directory writes,
/// notify), every file under agora's state directory is byte-identical and
/// no new file appeared — received membership/directory state never touches
/// durable storage.
#[tokio::test]
async fn state_dir_is_byte_unchanged_after_ingest_traffic() {
    let dir = tempfile::tempdir().unwrap();
    let root = MeshRoot::generate();
    let id_a = *secret(1).public().as_bytes();
    let members = [
        (id_a, "00000000-0000-4000-8000-0000000000da"),
        agora_member(),
    ];
    let snap1 = snapshot_bytes(&root, 1, &members, &[]);
    let snap2 = snapshot_bytes(&root, 2, &members, &[]);

    // The full deploy layout: root-pub, boot snapshot, injected key.
    std::fs::write(dir.path().join("root-pub.sec1"), root.root_public_sec1()).unwrap();
    std::fs::write(dir.path().join("snapshot.bin"), &snap1).unwrap();
    let agora = TestAgora::start(dir.path(), &root, &snap1).await;
    let authority = root.root_public_sec1();

    let before = dir_contents(dir.path());
    let (_t, conn) = member_conn(1, set_from(&snap2, &authority), &agora).await;
    request(&conn, publish(&snap2)).await;
    let _ = await_notify(&conn).await;
    request(
        &conn,
        CoordRequest {
            body: Some(coord_request::Body::DirPublish(DirectoryPublish {
                entry: Some(NodeAddr {
                    endpoint_id: id_a.to_vec(),
                    services: vec!["presence".into()],
                    relay_url: None,
                    published_at_unix: 1,
                }),
            })),
        },
    )
    .await;
    assert_eq!(agora.state.epoch(), 2, "the ingest traffic really landed");

    let after = dir_contents(dir.path());
    assert_eq!(before, after, "agora must never persist received state");

    agora.stop().await;
}

/// Every file under `dir` (recursively) → its bytes.
fn dir_contents(dir: &Path) -> BTreeMap<std::path::PathBuf, Vec<u8>> {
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

/// The install-gate invariant, deterministic table (the proptest sibling is
/// below in `install_gate_proptest`).
mod install_gate_table {
    use super::*;

    #[test]
    fn epoch_sequences_resolve_to_the_highest_valid_epoch() {
        let root = MeshRoot::generate();
        let id = [1u8; 32];
        let members = [(id, "00000000-0000-4000-8000-0000000000da")];
        // (sequence of (epoch, revoke) installs, expected final epoch)
        let cases: &[(&[(u64, bool)], u64)] = &[
            (&[(1, false), (2, false), (3, false)], 3), // ascending
            (&[(3, false), (1, false), (2, false)], 3), // stale replays refused
            (&[(2, false), (2, true)], 2),              // equal-epoch change refused
            (&[(5, false), (4, true), (5, true)], 5),   // nothing un-revokes 5
            (&[(1, false), (10, false), (2, false)], 10),
        ];
        for (seq, expected) in cases {
            let state = AgoraState::new(
                root.root_public_sec1(),
                VerifierPolicy::AllowDevSoftware,
                Arc::new(RwLock::new(AuthorizedSet::default())),
            );
            for (epoch, revoke) in seq.iter() {
                let revoked: &[&str] = if *revoke {
                    &["00000000-0000-4000-8000-0000000000da"]
                } else {
                    &[]
                };
                let bytes = snapshot_bytes(&root, *epoch, &members, revoked);
                state.install(&bytes, IngestSource::Publish);
            }
            assert_eq!(state.epoch(), *expected, "sequence {seq:?}");
        }
    }
}

/// The proptest sibling: for ANY install sequence, the gate resolves to the
/// running maximum epoch, classifies every outcome against the reference
/// model, and never regresses.
mod install_gate_proptest {
    use super::*;
    use proptest::prelude::*;
    use std::collections::HashMap;
    use std::sync::OnceLock;

    /// The pinned root (SEC1) + the pre-signed snapshot per (epoch, revoke).
    type Corpus = (Vec<u8>, HashMap<(u64, bool), Vec<u8>>);

    /// One signing pass for the whole run (RFC 6979 signing is deterministic
    /// but expensive; per-case minting made the test bind on ECDSA signing,
    /// not on the gate under test).
    fn corpus() -> &'static Corpus {
        static CORPUS: OnceLock<Corpus> = OnceLock::new();
        CORPUS.get_or_init(|| {
            let root = MeshRoot::generate();
            let members = [([1u8; 32], "00000000-0000-4000-8000-0000000000da")];
            let mut snaps = HashMap::new();
            for epoch in 1..12u64 {
                for revoke in [false, true] {
                    let revoked: &[&str] = if revoke {
                        &["00000000-0000-4000-8000-0000000000da"]
                    } else {
                        &[]
                    };
                    snaps.insert(
                        (epoch, revoke),
                        snapshot_bytes(&root, epoch, &members, revoked),
                    );
                }
            }
            (root.root_public_sec1(), snaps)
        })
    }

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(1024))]
        #[test]
        fn install_gate_is_monotone_and_classifies_exactly(
            seq in proptest::collection::vec((1u64..12, any::<bool>()), 1..24)
        ) {
            let (root_pub, snaps) = corpus();
            let state = AgoraState::new(
                root_pub.clone(),
                VerifierPolicy::AllowDevSoftware,
                Arc::new(RwLock::new(AuthorizedSet::default())),
            );
            // Snapshot bytes are deterministic (RFC 6979 software signing),
            // so equal (epoch, revoke) pairs are byte-identical.
            let mut installed: Option<Vec<u8>> = None;
            let mut max_epoch = 0u64;
            for (epoch, revoke) in seq {
                let bytes = snaps[&(epoch, revoke)].clone();
                let outcome = state.install(&bytes, IngestSource::Publish);
                match outcome {
                    InstallOutcome::Installed { epoch: e, .. } => {
                        prop_assert!(epoch > max_epoch, "installed a non-greater epoch");
                        prop_assert_eq!(e, epoch);
                        max_epoch = epoch;
                        installed = Some(bytes);
                    }
                    InstallOutcome::AlreadyCurrent { epoch: e } => {
                        prop_assert_eq!(e, max_epoch);
                        prop_assert_eq!(Some(&bytes), installed.as_ref());
                    }
                    InstallOutcome::RollbackRefused { current, candidate } => {
                        prop_assert_eq!(current, max_epoch);
                        prop_assert_eq!(candidate, epoch);
                        prop_assert!(epoch <= max_epoch);
                    }
                    InstallOutcome::Invalid { reason } => {
                        return Err(TestCaseError::fail(format!(
                            "honest snapshot rejected: {reason}"
                        )));
                    }
                }
                prop_assert_eq!(state.epoch(), max_epoch);
            }
        }
    }
}

/// The hermetic m22 core, cross-crate: a REAL `MeshSupervisor` consuming a
/// REAL agora. The daemon boots on the epoch-1 join file; an external member
/// publishes the epoch-2 revocation to agora; the daemon's supervised
/// presence connection to the revoked peer tears down with ZERO consumer
/// file touches (the file still holds epoch 1 — the update could only have
/// arrived via the coordinator source).
#[tokio::test]
async fn daemon_supervisor_full_loop_via_real_agora() {
    use proxenos_mesh::{
        CoordinatorPeer, KeepaliveConfig, MeshConfig, MeshSupervisor, PRESENCE_ALPN, StaticPeer,
    };

    let dir = tempfile::tempdir().unwrap();
    custody_dir(dir.path());
    let root = MeshRoot::generate();

    // The daemon's identity comes from its (pre-created) transport key.
    let sup_key_path = dir.path().join("sup/transport.key");
    let id_sup = proxenos_mesh::load_or_create_transport_key(&sup_key_path)
        .unwrap()
        .endpoint_id();
    let (id_b, id_ext) = (
        *secret(2).public().as_bytes(),
        *secret(3).public().as_bytes(),
    );
    let members = [
        (id_sup, "00000000-0000-4000-8000-00000000d5b2"),
        (id_b, "00000000-0000-4000-8000-0000000000db"),
        (id_ext, "00000000-0000-4000-8000-657874000000"),
        agora_member(),
    ];
    let snap1 = snapshot_bytes(&root, 1, &members, &[]);
    let snap2 = snapshot_bytes(
        &root,
        2,
        &members,
        &["00000000-0000-4000-8000-0000000000db"],
    );
    let authority = root.root_public_sec1();

    let agora_dir = dir.path().join("agora");
    std::fs::create_dir_all(&agora_dir).unwrap();
    let agora = TestAgora::start(&agora_dir, &root, &snap1).await;

    // b: a raw presence peer the daemon static-dials.
    let (b, b_registrar) = IrohTransport::bind_local(
        secret(2),
        vec![PRESENCE_ALPN.to_vec()],
        AdmissionHook::new(Arc::new(RwLock::new(set_from(&snap1, &authority)))),
    )
    .await
    .unwrap();
    let b = Arc::new(b);
    let (b_conn_tx, mut b_conn_rx) = tokio::sync::mpsc::unbounded_channel();
    {
        let b = b.clone();
        tokio::spawn(async move {
            while let Ok(conn) = b.accept().await {
                let conn = b_registrar.promote(&conn).expect("b's own candidate");
                let _ = b_conn_tx.send(conn);
            }
        });
    }

    // The daemon: join file at epoch 1; poll far past PATIENCE so only the
    // coordinator PUSH can deliver the revocation in time.
    let root_pub_path = dir.path().join("sup/root-pub.sec1");
    let snapshot_path = dir.path().join("sup/snapshot.bin");
    std::fs::write(&root_pub_path, &authority).unwrap();
    std::fs::write(&snapshot_path, &snap1).unwrap();
    let sup = MeshSupervisor::start(MeshConfig {
        root_pub_path,
        snapshot_path: snapshot_path.clone(),
        kept_list: None,
        root_sha256: None,
        transport_key_path: sup_key_path,
        capability_key_path: dir.path().join("sup/capability.key"),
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
        poll_interval: Duration::from_secs(300),
        static_peers: vec![StaticPeer {
            id: id_b,
            relay_url: None,
            hints: b.bound_sockets(),
        }],
        coordinators: vec![CoordinatorPeer {
            id: agora.id,
            relay_url: None,
            hints: agora.hints.clone(),
        }],
        lan_discovery: false,
        loopback_only: true,
        events: None,
        // Agora's supervisor half never serves stoa (fail-closed: no handler,
        // no ALPN — the byzantion/3.2 binding rule), and never fleet
        // inference either.
        stoa_handler: None,
        inference_handler: None,
        ssh_handler: None,
        // gortyn/4.1: `None` IS the inertness claim — no daemon
        // handler exists, so no configuration here can serve.
        ssh_agent_handler: None,
        keryx_handler: None,
        advertise_inference: false,
        serve_coordinator: false,
        authorized: None,
    })
    .await
    .unwrap();
    let token = CancellationToken::new();
    let run = tokio::spawn(sup.run(token.clone()));

    // The daemon dialed b (presence up).
    let b_conn = tokio::time::timeout(PATIENCE, b_conn_rx.recv())
        .await
        .expect("daemon dials b")
        .unwrap();

    // The external member publishes the revocation to agora — ONE publish,
    // zero per-consumer file operations.
    let (_t_ext, ext_conn) = member_conn(3, set_from(&snap1, &authority), &agora).await;
    match request(&ext_conn, publish(&snap2)).await.body {
        Some(coord_response::Body::Installed(i)) => assert_eq!(i.epoch, 2),
        other => panic!("expected installed, got {other:?}"),
    }

    // agora → push-notify → the daemon fetches, installs (coordinator
    // source), sweeps: b observes (2, "revoked").
    let cause = tokio::time::timeout(PATIENCE, b_conn.closed())
        .await
        .expect("the revoked peer's presence conn must close");
    assert_eq!(
        cause,
        CloseCause::Peer {
            code: 2,
            reason: b"revoked".to_vec(),
        }
    );

    // Zero consumer file touches: the daemon's snapshot file still holds
    // epoch 1 — the epoch-2 install could only have come via agora.
    assert_eq!(std::fs::read(&snapshot_path).unwrap(), snap1);
    assert_eq!(agora.state.epoch(), 2);

    token.cancel();
    run.await.unwrap();
    agora.stop().await;
}

/// The install-gate parity table across the TWO personas (byzantion/5.4,
/// ADR 0020): the SAME minted case sequence drives `AgoraState::install`
/// directly AND the embedded gate over the wire (a serving `MeshSupervisor`
/// + one publish per case) — equivalent dispositions. The embedded side's
/// Installed-vs-AlreadyCurrent split is observed on the MeshEvent feed (the
/// wire response deliberately answers both `Installed{epoch}`; the silent
/// arm emits nothing). The case family mirrors the mesh-side disposition
/// table (`supervisor.rs`,
/// `install_gate_classifies_the_disposition_table`).
#[tokio::test]
async fn install_gate_parity_across_personas() {
    use proxenos_mesh::{KeepaliveConfig, MeshConfig, MeshEvent, MeshSupervisor};

    #[derive(Debug, PartialEq)]
    enum Class {
        Installed(u64),
        AlreadyCurrent(u64),
        Rollback { current: u64, candidate: u64 },
        Invalid,
    }

    let dir = tempfile::tempdir().unwrap();
    custody_dir(dir.path());
    let root = MeshRoot::generate();
    let sup_key = dir.path().join("sup/transport.key");
    let id_sup = proxenos_mesh::load_or_create_transport_key(&sup_key)
        .unwrap()
        .endpoint_id();
    let id_e = *secret(3).public().as_bytes();
    let members = [
        (id_sup, "00000000-0000-4000-8000-0000000000d4"),
        (id_e, "00000000-0000-4000-8000-0000000000de"),
        ([0x77; 32], "00000000-0000-4000-8000-0000000000d5"),
    ];
    let snap = |e: u64, revoke_x: bool| {
        let revoked: &[&str] = if revoke_x {
            &["00000000-0000-4000-8000-0000000000d5"]
        } else {
            &[]
        };
        snapshot_bytes(&root, e, &members, revoked)
    };
    let authority = root.root_public_sec1();
    let snap1 = snap(1, false);

    let mut tampered = snap(2, false);
    let last = tampered.len() - 1;
    tampered[last] ^= 0xff;
    let foreign = {
        let other = MeshRoot::generate();
        let certs: Vec<_> = members
            .iter()
            .map(|(id, dev)| other.mint(payload(*id, dev)).unwrap())
            .collect();
        other
            .sign_snapshot(2, &certs, &[])
            .expect("sign snapshot")
            .encode_to_vec()
    };
    // The shared sequence, from an installed epoch-1 base:
    // garbage/tampered/foreign-authority → Invalid; strictly-greater →
    // Installed; rollback and equal-epoch-different-bytes → refused;
    // byte-identical → the silent idempotent arm; greater again → Installed.
    // `snap2` is minted once: the byte-identical case must replay these bytes,
    // and a mint stamps `now_unix()` into `not_after`.
    let snap2 = snap(2, false);
    let cases: Vec<(Vec<u8>, Class)> = vec![
        (b"not a snapshot".to_vec(), Class::Invalid),
        (tampered, Class::Invalid),
        (foreign, Class::Invalid),
        (snap2.clone(), Class::Installed(2)),
        (
            snap(1, false),
            Class::Rollback {
                current: 2,
                candidate: 1,
            },
        ),
        (
            snap(2, true),
            Class::Rollback {
                current: 2,
                candidate: 2,
            },
        ),
        (snap2, Class::AlreadyCurrent(2)),
        (snap(3, false), Class::Installed(3)),
    ];

    // Persona 1: the standalone gate, driven directly.
    let state = AgoraState::new(
        authority.clone(),
        VerifierPolicy::AllowDevSoftware,
        Arc::new(RwLock::new(AuthorizedSet::default())),
    );
    assert!(matches!(
        state.install(&snap1, IngestSource::Boot),
        InstallOutcome::Installed { .. }
    ));
    for (i, (bytes, expected)) in cases.iter().enumerate() {
        let got = match state.install(bytes, IngestSource::Publish) {
            InstallOutcome::Installed { epoch, .. } => Class::Installed(epoch),
            InstallOutcome::AlreadyCurrent { epoch } => Class::AlreadyCurrent(epoch),
            InstallOutcome::RollbackRefused { current, candidate } => {
                Class::Rollback { current, candidate }
            }
            InstallOutcome::Invalid { .. } => Class::Invalid,
        };
        assert_eq!(&got, expected, "standalone case {i}");
    }

    // Persona 2: the embedded gate, over the wire.
    let (ev_tx, mut ev_rx) = tokio::sync::mpsc::unbounded_channel();
    let root_pub_path = dir.path().join("sup/root-pub.sec1");
    let snapshot_path = dir.path().join("sup/snapshot.bin");
    std::fs::write(&root_pub_path, &authority).unwrap();
    std::fs::write(&snapshot_path, &snap1).unwrap();
    let sup = MeshSupervisor::start(MeshConfig {
        root_pub_path,
        snapshot_path,
        kept_list: None,
        root_sha256: None,
        transport_key_path: sup_key,
        capability_key_path: dir.path().join("sup/capability.key"),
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
        poll_interval: Duration::from_secs(300),
        static_peers: vec![],
        coordinators: vec![],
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
        serve_coordinator: true,
        authorized: None,
    })
    .await
    .unwrap();
    let sup_hints = sup.bound_sockets();
    let token = CancellationToken::new();
    let run = tokio::spawn(sup.run(token.clone()));

    let t = IrohTransport::bind_local(
        secret(3),
        vec![COORD_ALPN.to_vec()],
        AdmissionHook::new(Arc::new(RwLock::new(set_from(&snap1, &authority)))),
    )
    .await
    .unwrap()
    .0;
    let conn: Arc<dyn MeshConn> =
        tokio::time::timeout(PATIENCE, t.dial_for_test(id_sup, &sup_hints, COORD_ALPN))
            .await
            .expect("coord dial timed out")
            .unwrap();
    while ev_rx.try_recv().is_ok() {} // drain the boot install

    // Refusal attribution is asserted in aggregate, not per case: since
    // M8/R27 the gate BOUNDS `mesh.snapshot_rejected` emission per source
    // (a fingerprint memo plus a budget that refills on the supervisor poll
    // tick), and this whole sequence runs inside one 300 s poll interval, so
    // no refill intervenes. Disposition parity stays exact per case — the
    // bound is on what reaches the durable chain, never on what the gate
    // decides or answers.
    let mut refusals = 0usize;
    let mut chained_refusals = 0usize;
    for (i, (bytes, expected)) in cases.iter().enumerate() {
        let resp = request(&conn, publish(bytes)).await;
        // The loop emits BEFORE it replies, so this case's feed slice is
        // fully drainable once the response is in hand.
        let mut installed_event_epoch = None;
        while let Ok(ev) = ev_rx.try_recv() {
            match ev {
                MeshEvent::SnapshotInstalled {
                    epoch,
                    source: "publish",
                    ..
                } => installed_event_epoch = Some(epoch),
                MeshEvent::SnapshotRejected {
                    source: "publish", ..
                } => chained_refusals += 1,
                _ => {}
            }
        }
        let got = match resp.body {
            Some(coord_response::Body::Installed(p)) => match installed_event_epoch {
                Some(e) => {
                    assert_eq!(e, p.epoch, "case {i}: event/response epoch skew");
                    Class::Installed(p.epoch)
                }
                None => Class::AlreadyCurrent(p.epoch),
            },
            Some(coord_response::Body::PublishRefused(r)) => {
                refusals += 1;
                if let Some(rest) = r.reason.strip_prefix("rollback_refused: current=") {
                    let (cur, cand) = rest.split_once(" candidate=").unwrap();
                    Class::Rollback {
                        current: cur.parse().unwrap(),
                        candidate: cand.parse().unwrap(),
                    }
                } else {
                    Class::Invalid
                }
            }
            other => panic!("case {i}: unexpected response {other:?}"),
        };
        assert_eq!(
            &got, expected,
            "embedded case {i} diverged from the standalone gate"
        );
    }
    assert!(refusals > 0, "the case table must exercise refusals");
    assert_eq!(
        chained_refusals,
        refusals.min(proxenos_mesh::REJECTION_ROWS_PER_SOURCE_PER_TICK as usize),
        "every refusal is gate-attributed on the MeshEvent feed up to the \
         M8/R27 per-source emission bound, and NOT one row beyond it"
    );

    token.cancel();
    run.await.unwrap();
}

/// The hosted multi-tenant coordinator (byzantion/10.2): TWO phone-rooted meshes
/// over ONE agora, each filling its OWN isolated slot via `serve_hosted`'s
/// fetch-first routing, and the cross-slot / publish-before-fetch refusals. The
/// relay-side token→voucher→slot admission is unit-tested in `access.rs`; here a
/// slot is created by `get_or_create` (the exact call `on_connect` makes on a
/// verified voucher) and filled over a REAL coord connection.
mod hosted_multitenant {
    use super::*;
    use proxenos_agora::coord::serve_hosted;
    use proxenos_agora::events::EventLog;
    use proxenos_agora::slots::SlotRegistry;
    use proxenos_ipc::MembershipView;

    pub(crate) fn now_unix() -> u64 {
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_secs()
    }

    /// A served HOSTED agora over loopback: the slot registry + a
    /// `bind_endpoint_view` coordinator endpoint + the `serve_hosted` task.
    pub(crate) struct HostedAgora {
        pub(crate) registry: Arc<SlotRegistry>,
        pub(crate) id: [u8; 32],
        hints: Vec<std::net::SocketAddr>,
        transport: Arc<IrohTransport>,
        token: CancellationToken,
        task: tokio::task::JoinHandle<()>,
    }

    impl HostedAgora {
        pub(crate) async fn start(dir: &Path) -> Self {
            let key_path = dir.join("transport.key");
            std::fs::write(&key_path, "aa".repeat(32)).unwrap();
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                std::fs::set_permissions(&key_path, std::fs::Permissions::from_mode(0o600))
                    .unwrap();
            }
            #[cfg(windows)]
            proxenos_ipc::set_owner_only_acl(&key_path).unwrap();
            let key = proxenos_mesh::load_transport_key(&key_path).unwrap();
            let id = key.endpoint_id();
            let events = Arc::new(EventLog::new(None));
            let registry = Arc::new(SlotRegistry::new(
                VerifierPolicy::AllowDevSoftware,
                120,
                86_400,
                events,
            ));
            let view: Arc<dyn MembershipView> = registry.clone();
            let transport = proxenos_mesh::endpoint::bind_endpoint_view(
                proxenos_ipc::RegistrationExemption::HostedCoordinator,
                &key,
                &[],
                view,
                true,
                false,
                proxenos_ipc::SourceCap::off(),
            )
            .await
            .unwrap();
            let hints = transport.transport().bound_sockets();
            let kept = transport.transport().clone();
            let token = CancellationToken::new();
            let task = tokio::spawn(serve_hosted(
                registry.clone(),
                transport,
                token.child_token(),
            ));
            Self {
                registry,
                id,
                hints,
                transport: kept,
                token,
                task,
            }
        }

        pub(crate) async fn stop(self) {
            self.token.cancel();
            let _ = self.task.await;
        }
    }

    /// Dial the hosted coordinator as a member (its own hook admits agora's id).
    pub(crate) async fn dial(
        seed: u8,
        member_set: AuthorizedSet,
        agora: &HostedAgora,
    ) -> (Arc<IrohTransport>, Arc<dyn MeshConn>) {
        let transport = Arc::new(
            IrohTransport::bind_local(
                secret(seed),
                vec![COORD_ALPN.to_vec()],
                AdmissionHook::new(Arc::new(RwLock::new(member_set))),
            )
            .await
            .unwrap()
            .0,
        );
        let conn: Arc<dyn MeshConn> = transport
            .dial_for_test(agora.id, &agora.hints, COORD_ALPN)
            .await
            .unwrap();
        (transport, conn)
    }

    /// coordinator-roles part 1, pin 5 (hosted half): the hosted
    /// coordinator admits a member with no capability key once its slot is
    /// filled, by membership alone, and serves it. The slot registry names
    /// the rule's exemption; slot and entitlement conditions are unchanged.
    #[tokio::test]
    async fn the_hosted_coordinator_admits_a_keyless_member() {
        let dir = tempfile::tempdir().unwrap();
        let agora = HostedAgora::start(dir.path()).await;
        let root = MeshRoot::generate();
        let auth = root.root_public_sec1();
        let id_k = *secret(0xc1).public().as_bytes();
        agora.registry.get_or_create(&auth, now_unix());
        let snap = snapshot_bytes_keyless(
            &root,
            1,
            &[
                (agora.id, "00000000-0000-4000-8000-00000000a90a"),
                (id_k, "00000000-0000-4000-8000-0000000000dc"),
            ],
            &[id_k],
        );
        let set = set_from(&snap, &auth);
        assert!(
            set.is_keyless(&id_k),
            "the fixture's member has an empty slot"
        );

        // Fill the slot over the member's own connection.
        let (filler, conn) = dial(0xc1, set.clone(), &agora).await;
        assert!(matches!(
            request(&conn, fetch(&auth, 1)).await.body,
            Some(coord_response::Body::SendMeYours(_))
        ));
        assert!(matches!(
            request(&conn, publish(&snap)).await.body,
            Some(coord_response::Body::Installed(_))
        ));
        let slot = agora.registry.resolve_by_authority(&auth).unwrap();
        assert!(slot.is_member(&id_k));
        drop(conn);
        drop(filler);

        // A fresh connection from the keyless member, admitted and served.
        let (_t, conn) = dial(0xc1, set, &agora).await;
        assert!(matches!(
            request(&conn, fetch(&auth, 1)).await.body,
            Some(coord_response::Body::NotNewer(_))
        ));
        agora.stop().await;
    }

    /// owed/release-readiness/t13/85, the hosted half: the hosted coordinator
    /// takes a slot's first member list, and serves it, when that list gives
    /// agora's own certificate no capability key. A control, not a pin, as
    /// its single-mesh twin says.
    #[tokio::test]
    async fn the_hosted_coordinator_serves_with_no_capability_key_of_its_own() {
        let dir = tempfile::tempdir().unwrap();
        let agora = HostedAgora::start(dir.path()).await;
        let root = MeshRoot::generate();
        let auth = root.root_public_sec1();
        let id_m = *secret(0xc1).public().as_bytes();
        agora.registry.get_or_create(&auth, now_unix());
        let snap = snapshot_bytes_keyless(
            &root,
            1,
            &[
                (agora.id, "00000000-0000-4000-8000-00000000a90a"),
                (id_m, "00000000-0000-4000-8000-0000000000dc"),
            ],
            &[agora.id],
        );
        let set = set_from(&snap, &auth);
        assert!(
            set.is_keyless(&agora.id) && !set.is_keyless(&id_m),
            "the fixture's coordinator, and not its member, has an empty slot"
        );

        // The member fills the slot with the mesh's first list.
        let (filler, conn) = dial(0xc1, set.clone(), &agora).await;
        assert!(matches!(
            request(&conn, fetch(&auth, 1)).await.body,
            Some(coord_response::Body::SendMeYours(_))
        ));
        assert!(matches!(
            request(&conn, publish(&snap)).await.body,
            Some(coord_response::Body::Installed(_))
        ));
        let slot = agora.registry.resolve_by_authority(&auth).unwrap();
        assert!(slot.is_member(&id_m) && slot.is_member(&agora.id));
        drop(conn);
        drop(filler);

        // A fresh connection is admitted and served the list from the slot.
        let (_t, conn) = dial(0xc1, set, &agora).await;
        match request(&conn, fetch(&auth, 0)).await.body {
            Some(coord_response::Body::Newer(n)) => assert_eq!(n.snapshot, snap),
            other => panic!("expected newer, got {other:?}"),
        }
        agora.stop().await;
    }

    /// The hosted half of the single-mesh pin of the same name (owed t9/109).
    #[tokio::test]
    async fn the_hosted_coordinator_closes_its_endpoint_when_it_stops() {
        let dir = tempfile::tempdir().unwrap();
        let agora = HostedAgora::start(dir.path()).await;
        let transport = agora.transport.clone();
        assert!(!transport.is_closed(), "the control");
        tokio::time::timeout(PATIENCE, agora.stop())
            .await
            .expect("the loop ends");
        assert!(transport.is_closed(), "the endpoint was left open");
    }

    #[tokio::test]
    async fn two_meshes_fill_isolated_slots_and_cross_slot_is_refused() {
        let dir = tempfile::tempdir().unwrap();
        let agora = HostedAgora::start(dir.path()).await;
        let agora_id = agora.id;

        let root_a = MeshRoot::generate();
        let root_b = MeshRoot::generate();
        let member_a = *secret(0xa1).public().as_bytes();
        let member_b = *secret(0xb1).public().as_bytes();
        let now = now_unix();

        // The relay voucher path creates + warms each slot (get_or_create is the
        // exact call MeshAccessControl::on_connect makes on a verified voucher).
        agora
            .registry
            .get_or_create(&root_a.root_public_sec1(), now);
        agora
            .registry
            .get_or_create(&root_b.root_public_sec1(), now);

        // Each mesh's snapshot includes agora (the coordinator is an ordinary
        // member — symmetric admission means a member's own hook admits it).
        let snap_a = snapshot_bytes(
            &root_a,
            1,
            &[
                (agora_id, "00000000-0000-4000-8000-00000000a90a"),
                (member_a, "00000000-0000-4000-8000-0000000000da"),
            ],
            &[],
        );
        let snap_b = snapshot_bytes(
            &root_b,
            1,
            &[
                (agora_id, "00000000-0000-4000-8000-00000000a90a"),
                (member_b, "00000000-0000-4000-8000-0000000000db"),
            ],
            &[],
        );
        let auth_a = root_a.root_public_sec1();
        let auth_b = root_b.root_public_sec1();

        // Member A dials (slot A is warming ⇒ admitted).
        let (_ta, conn_a) = dial(0xa1, set_from(&snap_a, &auth_a), &agora).await;

        // On the UNBOUND session (phase 1): publish-before-fetch is refused, and
        // a fetch for an authority with no slot is refused (the resolver returns
        // None — never served, never guessed).
        assert!(
            matches!(
                request(&conn_a, publish(&snap_a)).await.body,
                Some(coord_response::Body::PublishRefused(_))
            ),
            "publish before fetch must be refused"
        );
        let root_c = MeshRoot::generate();
        assert!(
            matches!(
                request(&conn_a, fetch(&root_c.root_public_sec1(), 0))
                    .await
                    .body,
                Some(coord_response::Body::FetchRefused(_))
            ),
            "an unknown authority must be refused, never served"
        );
        // Fetch binds slot A. The seat holds its epoch-1 ceremony snapshot and
        // the fresh slot is at epoch 0, so the server asks to be re-fed
        // (send-me-yours); the publish then fills it.
        assert!(matches!(
            request(&conn_a, fetch(&auth_a, 1)).await.body,
            Some(coord_response::Body::SendMeYours(_))
        ));
        assert!(matches!(
            request(&conn_a, publish(&snap_a)).await.body,
            Some(coord_response::Body::Installed(_))
        ));

        // Member B fills slot B (slot B still warming when B dials).
        let (_tb, conn_b) = dial(0xb1, set_from(&snap_b, &auth_b), &agora).await;
        assert!(matches!(
            request(&conn_b, fetch(&auth_b, 1)).await.body,
            Some(coord_response::Body::SendMeYours(_))
        ));
        assert!(matches!(
            request(&conn_b, publish(&snap_b)).await.body,
            Some(coord_response::Body::Installed(_))
        ));

        // Isolation: each slot holds ONLY its own mesh's membership.
        let slot_a = agora.registry.resolve_by_authority(&auth_a).unwrap();
        let slot_b = agora.registry.resolve_by_authority(&auth_b).unwrap();
        assert!(slot_a.is_member(&member_a) && !slot_a.is_member(&member_b));
        assert!(slot_b.is_member(&member_b) && !slot_b.is_member(&member_a));

        // Cross-slot publish is refused structurally: conn_a is bound to slot A;
        // publishing B's (root-B-signed) snapshot fails A's verify-on-ingest.
        assert!(
            matches!(
                request(&conn_a, publish(&snap_b)).await.body,
                Some(coord_response::Body::PublishRefused(_))
            ),
            "a root-B snapshot must never install into slot A"
        );
        // A fetch for a DIFFERENT authority on a bound session is refused
        // (a session serves exactly one authority — cross-slot fetch scoping).
        assert!(matches!(
            request(&conn_a, fetch(&auth_b, 0)).await.body,
            Some(coord_response::Body::FetchRefused(_))
        ));

        agora.stop().await;
    }

    /// Hardening H1 — no paid-status enumeration oracle, AND its recorded
    /// limit (byzantion/10 audit P13).
    ///
    /// For a FILLED slot the property holds: a member of slot A fetching slot
    /// B (B exists, the peer ∉ B) on an UNBOUND session gets the SAME answer as
    /// fetching a nonexistent authority — same refusal frame, no connection
    /// close — so "root X has a slot" (= is a customer) stays an ADR 0012 §2
    /// operator-only concession rather than another customer's inference.
    ///
    /// While a slot is WARMING it does not hold, and cannot be made to. Warming
    /// means membership is empty, which is what admits any voucher-holder in
    /// the first place — the server holds no bit that distinguishes a
    /// bootstrapping member from a prober, so there is nothing to branch on.
    /// Withholding the warming fetch instead is not available: `coordinator.rs`
    /// sends `Publish` ONLY inside the `SendMeYours` response arm, so a seat
    /// that never receives a fetch answer never publishes — the slot stays
    /// empty, the window lapses, prune drops it, forever. Routing `Publish` in
    /// Phase 1 to compensate would itself create an oracle, since Phase 1
    /// currently refuses every publish identically regardless of slot state.
    ///
    /// So the residual is pinned here rather than papered over. It is bounded
    /// three ways: a filled slot — every working paying mesh — still answers
    /// the withheld frame; the exposure window is exactly H4's already-accepted
    /// warming window (now `warming_secs + PHASE2_ADMISSION_RECHECK`, and at
    /// most `PHASE1_BIND_DEADLINE` for a prober that never binds); and the bar
    /// is possession of `root_pub_sec1`, the same bar at which the entitlement
    /// service already splits 404-never-subscribed from 403-lapsed
    /// (`future/0046` §11 Q3, open and accepted).
    #[tokio::test]
    async fn foreign_slot_fetch_is_withheld_when_filled_and_leaks_while_warming() {
        use proxenos_mesh::coord_server::{CoordInstallSink, InstallDisposition};

        let dir = tempfile::tempdir().unwrap();
        let agora = HostedAgora::start(dir.path()).await;
        let agora_id = agora.id;

        let root_a = MeshRoot::generate();
        let root_b = MeshRoot::generate();
        let member_a = *secret(0xa2).public().as_bytes();
        let member_b = *secret(0xb2).public().as_bytes();
        let now = now_unix();
        let auth_a = root_a.root_public_sec1();
        let auth_b = root_b.root_public_sec1();
        let snap_a = snapshot_bytes(
            &root_a,
            1,
            &[
                (agora_id, "00000000-0000-4000-8000-00000000a90a"),
                (member_a, "00000000-0000-4000-8000-0000000000da"),
            ],
            &[],
        );
        let snap_b = snapshot_bytes(
            &root_b,
            1,
            &[
                (agora_id, "00000000-0000-4000-8000-00000000a90a"),
                (member_b, "00000000-0000-4000-8000-0000000000db"),
            ],
            &[],
        );

        // Both slots exist and are FILLED (a filled B makes member_a a real
        // non-member of a real slot), via the per-slot install sink.
        agora.registry.get_or_create(&auth_a, now);
        agora.registry.get_or_create(&auth_b, now);
        let slot_a = agora.registry.resolve_by_authority(&auth_a).unwrap();
        let slot_b = agora.registry.resolve_by_authority(&auth_b).unwrap();
        assert!(matches!(
            slot_a.publish(member_a, snap_a.clone()).await,
            InstallDisposition::Installed { epoch: 1 }
        ));
        assert!(matches!(
            slot_b.publish(member_b, snap_b.clone()).await,
            InstallDisposition::Installed { epoch: 1 }
        ));

        // Member A dials (transport admission: a member of slot A).
        let (_ta, conn) = dial(0xa2, set_from(&snap_a, &auth_a), &agora).await;

        // Phase-1 probes on the unbound session: the filled foreign slot vs a
        // nonexistent authority must answer byte-identically.
        let refused_reason = |body: Option<coord_response::Body>| match body {
            Some(coord_response::Body::FetchRefused(r)) => r.reason,
            other => panic!("expected a fetch refusal, got {other:?}"),
        };
        let foreign = refused_reason(request(&conn, fetch(&auth_b, 0)).await.body);
        let unknown = refused_reason(
            request(&conn, fetch(&MeshRoot::generate().root_public_sec1(), 0))
                .await
                .body,
        );
        assert_eq!(
            foreign, unknown,
            "slot existence must not be distinguishable to a non-member"
        );

        // The connection survived BOTH probes (the old CLOSE_REVOKED arm would
        // have killed it on the first) and still binds to its own slot.
        assert!(matches!(
            request(&conn, fetch(&auth_a, 1)).await.body,
            Some(coord_response::Body::NotNewer(_))
        ));

        // The recorded limit: a WARMING (empty) slot answers, so its existence
        // is distinguishable to anyone holding its root key. A fresh
        // connection, because the one above is now bound to slot A.
        let root_c = MeshRoot::generate();
        let auth_c = root_c.root_public_sec1();
        agora.registry.get_or_create(&auth_c, now_unix());
        let (_tw, warm_conn) = dial(0xa2, set_from(&snap_a, &auth_a), &agora).await;
        assert!(
            matches!(
                request(&warm_conn, fetch(&auth_c, 0)).await.body,
                Some(coord_response::Body::NotNewer(_))
            ),
            "a warming slot serves any voucher-holder — that IS the warming \
             relaxation, and its cost is that the slot's existence shows"
        );
        assert_eq!(
            refused_reason(
                request(
                    &warm_conn,
                    fetch(&MeshRoot::generate().root_public_sec1(), 0)
                )
                .await
                .body
            ),
            unknown,
            "while an unknown authority is still withheld — the leak is the \
             difference between these two answers, bounded by the window"
        );

        agora.stop().await;
    }

    /// P12: a coord session is entitlement-gated for its whole life, not only
    /// at bind. `verify_voucher` runs on the RELAY plane and the registry
    /// sweep's kill list comes from `slot.live`, which only relay admission
    /// writes — so a coord session on a direct path was untouched by
    /// `entitlement_disconnect`, and Phase 2's only teardown trigger was an
    /// epoch advance, which a lapse does not cause. A lapsed mesh kept
    /// fetching, publishing and receiving notifies indefinitely, for free.
    #[tokio::test]
    async fn a_bound_session_is_torn_down_when_its_entitlement_lapses() {
        use proxenos_mesh::coord_server::{CoordInstallSink, InstallDisposition};

        let dir = tempfile::tempdir().unwrap();
        let agora = HostedAgora::start(dir.path()).await;
        let agora_id = agora.id;

        let root = MeshRoot::generate();
        let member = *secret(0xc3).public().as_bytes();
        let now = now_unix();
        let auth = root.root_public_sec1();
        let snap = snapshot_bytes(
            &root,
            1,
            &[
                (agora_id, "00000000-0000-4000-8000-00000000a90a"),
                (member, "00000000-0000-4000-8000-0000000000dc"),
            ],
            &[],
        );

        agora.registry.get_or_create(&auth, now);
        let slot = agora.registry.resolve_by_authority(&auth).unwrap();
        assert!(matches!(
            slot.publish(member, snap.clone()).await,
            InstallDisposition::Installed { epoch: 1 }
        ));

        // Bind while entitled. The slot has no horizon yet, which is NOT
        // lapsed — a slot no voucher has been presented against.
        let (_t, conn) = dial(0xc3, set_from(&snap, &auth), &agora).await;
        assert!(matches!(
            request(&conn, fetch(&auth, 0)).await.body,
            Some(coord_response::Body::Newer(_))
        ));

        // Now the entitlement lapses. Ratcheting to a horizon far in the past
        // is how the test reaches the lapsed state without moving the clock;
        // the mechanism under test is `entitlement_lapsed`, which the ratchet
        // makes true (`now > 1 + sweep_slack`).
        slot.ratchet(1);
        assert!(!agora.registry.any_admits(&member, now));

        // The session is still open — nothing has swept it, which is exactly
        // the bug. Its next request tears it down instead of being served.
        let closed = tokio::time::timeout(PATIENCE, async {
            let _ = tokio::time::timeout(PATIENCE, async {
                let mut stream = conn.open_stream().await.ok()?;
                write_frame(&mut stream, &fetch(&auth, 0)).await.ok()?;
                read_frame::<_, CoordResponse>(&mut stream).await.ok()
            })
            .await;
            conn.closed().await
        })
        .await
        .expect("the lapsed session must be closed, not served");
        assert_eq!(
            closed,
            CloseCause::Peer {
                code: u64::from(proxenos_mesh::CLOSE_REVOKED),
                reason: b"revoked".to_vec(),
            },
            "torn down as revoked — a peer learns it is out, never why"
        );

        agora.stop().await;
    }

    /// The REAL seat client against the HOSTED router: its NodeAddr must reach
    /// the directory (byzantion/10.6b).
    ///
    /// Every other hosted test drives crafted requests, so none of them could
    /// observe the ORDER the real client uses. `coordinator::session` issued
    /// its self-publish once per session with no retry, and the hosted router
    /// refuses every directory op until a fetch binds the slot — so publishing
    /// first left the directory permanently empty on a hosted relay. That is
    /// not cosmetic: derived dial targets come from the directory, so a
    /// directory nobody is in means no seat ever redials another and
    /// seat-to-seat presence cannot re-form after any disruption. Observed
    /// live at the fsn1 flip, where the whole fleet went presence-dark.
    ///
    /// The client now publishes again after a refusal, so this test may pass with
    /// that order broken. What pins the order is
    /// `an_entry_is_published_after_the_first_fetch_that_is_taken` in
    /// `proxenos-mesh`.
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn the_real_client_publishes_its_node_addr_to_a_hosted_directory() {
        use proxenos_mesh::{CoordinatorPeer, KeepaliveConfig, MeshConfig, MeshSupervisor};

        let dir = tempfile::tempdir().unwrap();
        custody_dir(dir.path());
        let agora = HostedAgora::start(dir.path()).await;

        // The seat's identity is its provisioned transport key.
        let sup_key_path = dir.path().join("seat/transport.key");
        let id_seat = proxenos_mesh::load_or_create_transport_key(&sup_key_path)
            .unwrap()
            .endpoint_id();

        // The tenant mesh: the seat, an observer, and agora (the coordinator is
        // an ordinary member — symmetric admission means the seat's own hook
        // admits it). The observer must be a member too: once the seat's
        // publish fills the slot, warming ends and a non-member is correctly
        // refused.
        let root = MeshRoot::generate();
        let authority = root.root_public_sec1();
        let id_obs = *secret(0xc1).public().as_bytes();
        let snap1 = snapshot_bytes(
            &root,
            1,
            &[
                (agora.id, "00000000-0000-4000-8000-00000000a90a"),
                (id_seat, "00000000-0000-4000-8000-00000000d5ea"),
                (id_obs, "00000000-0000-4000-8000-00000000d0b5"),
            ],
            &[],
        );

        // The relay voucher path creates + warms the slot (what
        // MeshAccessControl::on_connect does on a verified voucher).
        agora.registry.get_or_create(&authority, now_unix());

        let root_pub_path = dir.path().join("seat/root-pub.sec1");
        let snapshot_path = dir.path().join("seat/snapshot.bin");
        std::fs::write(&root_pub_path, &authority).unwrap();
        std::fs::write(&snapshot_path, &snap1).unwrap();
        let sup = MeshSupervisor::start(MeshConfig {
            root_pub_path,
            snapshot_path,
            kept_list: None,
            root_sha256: None,
            transport_key_path: sup_key_path,
            capability_key_path: dir.path().join("seat/capability.key"),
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
            poll_interval: Duration::from_secs(300),
            static_peers: vec![],
            coordinators: vec![CoordinatorPeer {
                id: agora.id,
                relay_url: None,
                hints: agora.hints.clone(),
            }],
            lan_discovery: false,
            loopback_only: true,
            events: None,
            stoa_handler: None,
            inference_handler: None,
            ssh_handler: None,
            // gortyn/4.1: `None` IS the inertness claim.
            ssh_agent_handler: None,
            keryx_handler: None,
            advertise_inference: false,
            serve_coordinator: false,
            authorized: None,
        })
        .await
        .unwrap();
        let token = CancellationToken::new();
        let run = tokio::spawn(sup.run(token.clone()));

        // An independent observer: bind its own slot session (claiming epoch 0
        // so the answer binds whether or not the seat has filled the slot yet),
        // then read the directory the seat should have published into.
        let (_tobs, conn_obs) = dial(0xc1, set_from(&snap1, &authority), &agora).await;
        assert!(
            !matches!(
                request(&conn_obs, fetch(&authority, 0)).await.body,
                Some(coord_response::Body::FetchRefused(_))
            ),
            "the observer's fetch must bind its slot session"
        );

        let dir_query = CoordRequest {
            body: Some(coord_request::Body::DirQuery(DirectoryQuery {})),
        };
        let listed = tokio::time::timeout(PATIENCE, async {
            loop {
                if let Some(coord_response::Body::Listing(d)) =
                    request(&conn_obs, dir_query.clone()).await.body
                    && d.entries.iter().any(|e| e.endpoint_id == id_seat)
                {
                    return true;
                }
                tokio::time::sleep(Duration::from_millis(100)).await;
            }
        })
        .await
        .unwrap_or(false);
        assert!(
            listed,
            "the real client's NodeAddr never reached the hosted directory — \
             derived dialing is blind and presence cannot re-form"
        );

        token.cancel();
        let _ = run.await;
        agora.stop().await;
    }

    /// The hosted relay's restart exposure (future/0056 item 5, hypothesis
    /// H5b; release-readiness grant-plane Part B(i)). MEASURED, not fixed: this
    /// pins the residual as it stands so a later change has to move it on
    /// purpose. Already recorded at the gate (`store.rs` `install_gated`, "after
    /// a relay restart the floors reset and an old validly-signed snapshot
    /// installs"), at `slots.rs` `clear_epoch_floors` (audit P32), and in
    /// `future/0058`, which reads a restart as the RECOVERY. Here the restart is
    /// the trigger.
    ///
    /// A restart drops every slot and every epoch floor. R was revoked at E2,
    /// but R kept its own validly signed E1, which includes R. R needs no member
    /// voucher of its own: a relay voucher names the ROOT, not an endpoint
    /// (`slots.rs` `WARMING_MAX_CONCURRENT`'s doc), so `get_or_create` here
    /// stands for any voucher-holder's admission. Whoever fetches first after
    /// the restart fills the slot. R-first is the ordering an attacker
    /// chooses, so it is the arm pinned here; a both-epoch member reaching the
    /// relay first is the benign ordering and refutes nothing.
    ///
    /// What the pin shows, in order:
    /// - R fills the slot with E1. H3's self-inclusion clause passes, because
    ///   R is in E1, and the floor is 0.
    /// - R is admitted again, and N, added only at E2, is NOT: stranded.
    /// - A seat claiming an older epoch is served E1, a set containing R.
    /// - The window closes only when B, in both E1 and E2, fetches: its claim is
    ///   ahead, so the slot asks B to send its own, and B re-feeds E2.
    /// - R's E1 can no longer reinstall (install-iff-greater).
    ///
    /// The window in the field is how long B takes to come back after the
    /// restart: its coordinator client's redial backoff (`supervisor.rs`
    /// `backoff_delay`, 1 s doubling to 60 s, plus up to 25% jitter) plus one
    /// fetch and publish. The fetch and publish are measured here; the backoff
    /// depends on the downtime and is tabulated in the evidence record, not
    /// measured by a wall clock. If no member of E1 ∩ E2 is online, the window
    /// does not close.
    ///
    /// Remove B's re-feed and this fails at R's post-window admission check.
    #[tokio::test]
    async fn a_restarted_hosted_slot_readmits_a_revoked_member_until_a_both_epoch_member_refeeds() {
        let dir = tempfile::tempdir().unwrap();
        let root = MeshRoot::generate();
        let auth = root.root_public_sec1();
        let agora = agora_member();
        let r = *secret(0x71).public().as_bytes();
        let b = *secret(0x72).public().as_bytes();
        let n = *secret(0x73).public().as_bytes();
        let s = *secret(0x74).public().as_bytes();
        let r_uuid = "00000000-0000-4000-8000-000000000071";
        let b_uuid = "00000000-0000-4000-8000-000000000072";
        let n_uuid = "00000000-0000-4000-8000-000000000073";
        let s_uuid = "00000000-0000-4000-8000-000000000074";
        // E1: R is a member. E2: R revoked, N added.
        let e1 = snapshot_bytes(
            &root,
            1,
            &[agora, (r, r_uuid), (b, b_uuid), (s, s_uuid)],
            &[],
        );
        let e2 = snapshot_bytes(
            &root,
            2,
            &[agora, (b, b_uuid), (s, s_uuid), (n, n_uuid)],
            &[r_uuid],
        );

        // The restart: a fresh registry, no slots and no floors. The tenant's
        // slot comes back through the voucher path.
        let hosted = HostedAgora::start(dir.path()).await;
        let now = now_unix();
        hosted.registry.get_or_create(&auth, now);

        // R first: its claim (1) is ahead of the empty slot, so the slot asks
        // R to send its own, and R's E1 fills it.
        let (_tr, conn_r) = dial(0x71, set_from(&e1, &auth), &hosted).await;
        assert!(matches!(
            request(&conn_r, fetch(&auth, 1)).await.body,
            Some(coord_response::Body::SendMeYours(_))
        ));
        assert!(
            matches!(
                request(&conn_r, publish(&e1)).await.body,
                Some(coord_response::Body::Installed(_))
            ),
            "the revoked member's retained self-including E1 fills the restarted slot"
        );
        assert!(
            hosted.registry.any_admits(&r, now),
            "R, revoked at E2, is admitted again after the restart"
        );
        assert!(
            !hosted.registry.any_admits(&n, now),
            "N, added at E2, is stranded while the slot holds E1"
        );

        // A seat claiming an older epoch is served E1, which names R.
        let (_ts, conn_s) = dial(0x74, set_from(&e1, &auth), &hosted).await;
        match request(&conn_s, fetch(&auth, 0)).await.body {
            Some(coord_response::Body::Newer(fresh)) => {
                assert_eq!(fresh.snapshot, e1, "a seat behind E1 is moved onto E1");
            }
            other => panic!("expected Newer(E1), got {other:?}"),
        }

        // B, a member of both epochs, comes back: its claim (2) is ahead, so
        // the slot asks for B's own, and B re-feeds E2.
        let (_tb, conn_b) = dial(0x72, set_from(&e2, &auth), &hosted).await;
        let refeed = std::time::Instant::now();
        assert!(matches!(
            request(&conn_b, fetch(&auth, 2)).await.body,
            Some(coord_response::Body::SendMeYours(_))
        ));
        assert!(matches!(
            request(&conn_b, publish(&e2)).await.body,
            Some(coord_response::Body::Installed(_))
        ));
        let refeed_us = refeed.elapsed().as_micros();
        eprintln!("MEASURE h5b refeed_fetch_publish_us={refeed_us}");

        assert!(
            !hosted.registry.any_admits(&r, now),
            "once B re-feeds E2, R is out again"
        );
        assert!(
            hosted.registry.any_admits(&n, now),
            "and N, stranded behind E1, is admitted"
        );
        // R's bound session is torn down by the epoch advance, so it cannot
        // re-publish E1 on it; a fresh dial would be refused at admission.
        let cause = tokio::time::timeout(PATIENCE, conn_r.closed())
            .await
            .expect("R's coord session must close once E2 installs");
        assert_eq!(
            cause,
            CloseCause::Peer {
                code: u64::from(proxenos_mesh::CLOSE_REVOKED),
                reason: b"revoked".to_vec(),
            },
            "R is torn down as revoked once the window closes"
        );
        // And E1 cannot reinstall over E2 without another restart, whoever
        // carries it (install-iff-greater, on B's still-bound session).
        assert!(
            matches!(
                request(&conn_b, publish(&e1)).await.body,
                Some(coord_response::Body::PublishRefused(_))
            ),
            "E1 cannot reinstall over E2 without another restart"
        );

        hosted.stop().await;
    }
}

/// The self-hosted twin of the hosted restart exposure (future/0056 item 5,
/// hypothesis H5a; release-readiness grant-plane Part B(i)). MEASURED, not
/// fixed. A single-mesh agora restarts on its boot file, the service never
/// writes it (`config.rs` `boot_snapshot`), and an operator who skipped the
/// refresh after a revocation restarts it onto the epoch that still names the
/// revoked device. No attacker action is needed: the restart alone admits R
/// again, until the first member that holds E2 fetches and re-feeds it.
///
/// The window in the field is that member's redial backoff after the restart
/// (`supervisor.rs` `backoff_delay`) plus the fetch and publish measured here;
/// unbounded if no E2 holder is online. Remove the re-feed and this fails at
/// the post-window check.
#[tokio::test]
async fn a_self_hosted_agora_restarted_on_a_stale_boot_file_readmits_until_a_member_refeeds() {
    let dir = tempfile::tempdir().unwrap();
    let root = MeshRoot::generate();
    let auth = root.root_public_sec1();
    let r = *secret(0x61).public().as_bytes();
    let m = *secret(0x62).public().as_bytes();
    let r_uuid = "00000000-0000-4000-8000-000000000061";
    let m_uuid = "00000000-0000-4000-8000-000000000062";
    let e1 = snapshot_bytes(&root, 1, &[agora_member(), (r, r_uuid), (m, m_uuid)], &[]);
    let e2 = snapshot_bytes(&root, 2, &[agora_member(), (m, m_uuid)], &[r_uuid]);

    // The restart on the boot file nobody refreshed after E2.
    let agora = TestAgora::start(dir.path(), &root, &e1).await;
    assert!(
        agora.state.is_member(&r),
        "the stale boot file admits R again at restart"
    );

    let (_tm, conn) = member_conn(0x62, set_from(&e2, &auth), &agora).await;
    let refeed = std::time::Instant::now();
    assert!(matches!(
        request(&conn, fetch(&auth, 2)).await.body,
        Some(coord_response::Body::SendMeYours(_))
    ));
    assert!(matches!(
        request(&conn, publish(&e2)).await.body,
        Some(coord_response::Body::Installed(_))
    ));
    let refeed_us = refeed.elapsed().as_micros();
    eprintln!("MEASURE h5a refeed_fetch_publish_us={refeed_us}");

    assert!(
        !agora.state.is_member(&r),
        "once a member re-feeds E2, R is out again"
    );
    agora.stop().await;
}

/// The single-mesh twin of the hosted directory arm: reordering the
/// self-publish behind the binding fetch must not cost the persona that always
/// accepted it (byzantion/10.6b).
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_real_client_still_publishes_to_a_single_mesh_directory() {
    use proxenos_mesh::{CoordinatorPeer, KeepaliveConfig, MeshConfig, MeshSupervisor};

    let dir = tempfile::tempdir().unwrap();
    custody_dir(dir.path());
    let root = MeshRoot::generate();

    let sup_key_path = dir.path().join("seat/transport.key");
    let id_seat = proxenos_mesh::load_or_create_transport_key(&sup_key_path)
        .unwrap()
        .endpoint_id();
    let id_obs = *secret(4).public().as_bytes();
    let snap1 = snapshot_bytes(
        &root,
        1,
        &[
            (id_seat, "00000000-0000-4000-8000-00000000d5ea"),
            (id_obs, "00000000-0000-4000-8000-00000000d0b5"),
            agora_member(),
        ],
        &[],
    );
    let authority = root.root_public_sec1();

    let agora_dir = dir.path().join("agora");
    std::fs::create_dir_all(&agora_dir).unwrap();
    let agora = TestAgora::start(&agora_dir, &root, &snap1).await;

    let root_pub_path = dir.path().join("seat/root-pub.sec1");
    let snapshot_path = dir.path().join("seat/snapshot.bin");
    std::fs::write(&root_pub_path, &authority).unwrap();
    std::fs::write(&snapshot_path, &snap1).unwrap();
    let sup = MeshSupervisor::start(MeshConfig {
        root_pub_path,
        snapshot_path,
        kept_list: None,
        root_sha256: None,
        transport_key_path: sup_key_path,
        capability_key_path: dir.path().join("seat/capability.key"),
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
        poll_interval: Duration::from_secs(300),
        static_peers: vec![],
        coordinators: vec![CoordinatorPeer {
            id: agora.id,
            relay_url: None,
            hints: agora.hints.clone(),
        }],
        lan_discovery: false,
        loopback_only: true,
        events: None,
        stoa_handler: None,
        inference_handler: None,
        ssh_handler: None,
        // gortyn/4.1: `None` IS the inertness claim — no daemon
        // handler exists, so no configuration here can serve.
        ssh_agent_handler: None,
        keryx_handler: None,
        advertise_inference: false,
        serve_coordinator: false,
        authorized: None,
    })
    .await
    .unwrap();
    let token = CancellationToken::new();
    let run = tokio::spawn(sup.run(token.clone()));

    let (_tobs, conn_obs) = member_conn(4, set_from(&snap1, &authority), &agora).await;
    let dir_query = CoordRequest {
        body: Some(coord_request::Body::DirQuery(DirectoryQuery {})),
    };
    let listed = tokio::time::timeout(PATIENCE, async {
        loop {
            if let Some(coord_response::Body::Listing(d)) =
                request(&conn_obs, dir_query.clone()).await.body
                && d.entries.iter().any(|e| e.endpoint_id == id_seat)
            {
                return true;
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
    })
    .await
    .unwrap_or(false);
    assert!(
        listed,
        "the single-mesh directory lost the real client's NodeAddr in the reorder"
    );

    token.cancel();
    let _ = run.await;
    agora.stop().await;
}
