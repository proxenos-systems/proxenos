// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! The kept member list through the daemon's own writer: real seats over
//! loopback (no relay, no discovery), stopped and started again on one state
//! directory. What a start makes of the two files is the mesh crate's table.

use super::*;

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, RwLock};

use prost::Message as _;
use proxenos_mesh::coord::{
    CoordRequest, CoordResponse, PublishRequest, coord_request, coord_response, read_frame,
    write_frame,
};
use proxenos_mesh::{AuthorizedSet, COORD_ALPN, CoordinatorPeer, MeshSupervisor};
use proxenos_mesh_cert::{CapabilityKey, CertPayload, MeshRoot};
use tokio_util::sync::CancellationToken;

/// Generous outer bound for every await.
const PATIENCE: Duration = Duration::from_secs(15);

/// The seat under test, the machine removed, and the other member.
const SEAT: &str = "00000000-0000-4000-8000-0000000000a1";
const REMOVED: &str = "00000000-0000-4000-8000-0000000000a2";
const OTHER: &str = "00000000-0000-4000-8000-0000000000a3";

fn now_unix() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs()
}

fn list(root: &MeshRoot, epoch: u64, members: &[([u8; 32], &str)], revoked: &[&str]) -> Vec<u8> {
    let certs: Vec<_> = members
        .iter()
        .map(|(id, device)| {
            root.mint(CertPayload {
                endpoint_id: id.to_vec(),
                device_uuid: (*device).to_string(),
                user_id: "u".to_string(),
                role: "member".to_string(),
                chain_depth: 1,
                allowed_routes: vec![],
                not_after_unix: now_unix() + 30 * 86_400,
                format_version: 0, // stamped by mint
                capability_pubkey: CapabilityKey::generate().public_bytes().to_vec(),
                transport_key_kind: 0, // stamped by mint
                not_before_unix: 0,
                key_provenance: 0,       // stamped by mint
                issuer_key_sec1: vec![], // stamped by mint
            })
            .unwrap()
        })
        .collect();
    root.sign_snapshot(epoch, &certs, revoked)
        .unwrap()
        .encode_to_vec()
}

/// A state directory with a root, and its machine's endpoint id.
fn state(root: &MeshRoot) -> (tempfile::TempDir, [u8; 32]) {
    let dir = tempfile::tempdir().unwrap();
    crate::custody_dir(dir.path());
    let mesh = dir.path().join("mesh");
    let id = proxenos_mesh::load_or_create_transport_key(&mesh.join("transport.key"))
        .unwrap()
        .endpoint_id();
    std::fs::write(mesh.join("root-pub.sec1"), root.root_public_sec1()).unwrap();
    (dir, id)
}

fn kept(dir: &Path) -> PathBuf {
    dir.join("mesh").join(KEPT_LIST_FILE)
}

/// One running seat, wired as main wires it: the `[mesh]` table's config and
/// [`keep_member_list`]'s writer.
struct Seat {
    authorized: Arc<RwLock<AuthorizedSet>>,
    peer: CoordinatorPeer,
    token: CancellationToken,
    run: tokio::task::JoinHandle<()>,
    writer: tokio::task::JoinHandle<()>,
}

impl Seat {
    async fn start(dir: &Path, table: &str, coordinators: Vec<CoordinatorPeer>) -> Self {
        let table =
            format!("lan_discovery = false\nverifier_policy = \"allow-dev-software\"\n{table}");
        let mut cfg =
            crate::mesh::config_from_file(toml::from_str(&table).expect("mesh table"), dir)
                .unwrap();
        cfg.loopback_only = true;
        cfg.poll_interval = Duration::from_millis(50);
        cfg.coordinators = coordinators;
        let authorized = Arc::new(RwLock::new(AuthorizedSet::default()));
        cfg.authorized = Some(authorized.clone());
        let writer = tokio::spawn(keep_member_list(&mut cfg, &dir.join("mesh")));
        let sup = MeshSupervisor::start(cfg).await.unwrap();
        let peer = CoordinatorPeer {
            id: sup.local_id(),
            relay_url: None,
            hints: sup.bound_sockets(),
        };
        let token = CancellationToken::new();
        let run = tokio::spawn(sup.run(token.clone()));
        Self {
            authorized,
            peer,
            token,
            run,
            writer,
        }
    }

    /// The epoch in use, and whether `id` is a member of it.
    fn sees(&self, id: &[u8; 32]) -> (u64, bool) {
        let set = self.authorized.read().unwrap();
        (set.epoch(), set.contains(id))
    }

    /// Stop it as a shutdown does; the writer ends by itself.
    async fn stop(self) {
        self.token.cancel();
        self.run.await.unwrap();
        tokio::time::timeout(PATIENCE, self.writer)
            .await
            .expect("the writer ends with the supervisor")
            .unwrap();
    }
}

/// Until the kept file holds exactly `list`: the daemon's write has happened,
/// and the rename makes it all or nothing.
async fn await_kept(dir: &Path, list: &[u8]) {
    let kept = kept(dir);
    tokio::time::timeout(PATIENCE, async {
        while std::fs::read(&kept).ok().as_deref() != Some(list) {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .expect("INSTRUMENT: the daemon wrote the list it installed");
}

fn endpoint(seed: u8) -> (iroh::SecretKey, [u8; 32]) {
    let key = iroh::SecretKey::from_bytes(&[seed; 32]);
    let id = *key.public().as_bytes();
    (key, id)
}

/// The gap (release-readiness t13/215): a list from a coordinator removes a
/// machine; the seat restarts with no coordinator. `snapshot.bin` still names
/// the machine and proxd never writes that file.
#[tokio::test]
async fn a_list_from_a_coordinator_survives_a_restart() {
    let root = MeshRoot::generate();
    let (coordinator_dir, coordinator_id) = state(&root);
    let (dir, id) = state(&root);
    let (_, removed) = endpoint(0x52);
    let one = list(
        &root,
        1,
        &[(id, SEAT), (removed, REMOVED), (coordinator_id, OTHER)],
        &[],
    );
    let two = list(&root, 2, &[(id, SEAT), (coordinator_id, OTHER)], &[REMOVED]);
    std::fs::write(coordinator_dir.path().join("mesh/snapshot.bin"), &two).unwrap();
    std::fs::write(dir.path().join("mesh/snapshot.bin"), &one).unwrap();

    let coordinator = Seat::start(coordinator_dir.path(), "serve_coordinator = true", vec![]).await;
    let seat = Seat::start(dir.path(), "", vec![coordinator.peer.clone()]).await;
    await_kept(dir.path(), &two).await;
    assert_eq!(
        seat.sees(&removed),
        (2, false),
        "INSTRUMENT: it was removed"
    );
    seat.stop().await;
    coordinator.stop().await;
    assert_eq!(
        std::fs::read(dir.path().join("mesh/snapshot.bin")).unwrap(),
        one,
        "the operator's file is not proxd's to write"
    );

    let seat = Seat::start(dir.path(), "", vec![]).await;
    assert_eq!(
        seat.sees(&removed),
        (2, false),
        "(epoch, the removed machine is a member) after the restart"
    );
    seat.stop().await;
}

/// The same for a seat that serves the coordinator and is handed the list by a
/// member's publish.
#[tokio::test]
async fn a_published_list_survives_a_restart() {
    let root = MeshRoot::generate();
    let (dir, id) = state(&root);
    let (_, removed) = endpoint(0x52);
    let (publisher_key, publisher) = endpoint(0x53);
    let one = list(
        &root,
        1,
        &[(id, SEAT), (removed, REMOVED), (publisher, OTHER)],
        &[],
    );
    let two = list(&root, 2, &[(id, SEAT), (publisher, OTHER)], &[REMOVED]);
    std::fs::write(dir.path().join("mesh/snapshot.bin"), &one).unwrap();

    let seat = Seat::start(dir.path(), "serve_coordinator = true", vec![]).await;
    let members = AuthorizedSet::from_snapshot(
        &proxenos_mesh_cert::SignedSnapshot::decode(&*two).unwrap(),
        &root.root_public_sec1(),
        now_unix(),
        proxenos_mesh::VerifierPolicy::AllowDevSoftware,
    )
    .unwrap();
    let (transport, _) = proxenos_ipc::IrohTransport::bind_local(
        publisher_key,
        vec![],
        proxenos_ipc::AdmissionHook::new(Arc::new(RwLock::new(members))),
    )
    .await
    .unwrap();
    let answer: CoordResponse = tokio::time::timeout(PATIENCE, async {
        let conn = transport
            .dial_for_test(id, &seat.peer.hints, COORD_ALPN)
            .await
            .unwrap();
        let mut stream = conn.open_stream().await.unwrap();
        write_frame(
            &mut stream,
            &CoordRequest {
                body: Some(coord_request::Body::Publish(PublishRequest {
                    snapshot: two.clone(),
                })),
            },
        )
        .await
        .unwrap();
        read_frame(&mut stream).await.unwrap()
    })
    .await
    .expect("INSTRUMENT: the publish was answered");
    assert!(
        matches!(answer.body, Some(coord_response::Body::Installed(_))),
        "INSTRUMENT: {answer:?}"
    );
    await_kept(dir.path(), &two).await;
    seat.stop().await;

    let seat = Seat::start(dir.path(), "", vec![]).await;
    assert_eq!(
        seat.sees(&removed),
        (2, false),
        "(epoch, the removed machine is a member) after the restart"
    );
    seat.stop().await;
}

/// With every trust path configured elsewhere there may be no mesh folder
/// yet: the writer makes it, closed to others, and the next start reads it.
#[tokio::test]
async fn the_writer_makes_a_missing_mesh_folder_and_the_reader_accepts_what_it_wrote() {
    let dir = tempfile::tempdir().unwrap();
    crate::custody_dir(dir.path());
    let path = kept(dir.path());
    assert!(
        !path.parent().unwrap().exists(),
        "INSTRUMENT: no folder yet"
    );
    for list in [&b"one"[..], b"two, longer"] {
        write_kept(&path, KEPT_LIST_TEMP, list).unwrap();
        // The start's own reader: on Windows it judges the file and its folder.
        let read = proxenos_ipc::read_trusted_file_and_dir_at_boot(&path).await;
        assert_eq!(read.unwrap(), list);
    }
    assert!(!path.with_file_name(KEPT_LIST_TEMP).exists());
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        let mode = |p: &Path| std::fs::metadata(p).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode(&path), 0o600, "the file");
        assert_eq!(mode(path.parent().unwrap()), 0o700, "the folder");
    }
}

/// What a cut-off write left behind does not stop the next one.
#[test]
fn a_stale_temporary_file_is_replaced() {
    let dir = tempfile::tempdir().unwrap();
    crate::custody_dir(dir.path());
    let path = kept(dir.path());
    proxenos_mesh::create_mesh_dir(path.parent().unwrap()).unwrap();
    std::fs::write(path.with_file_name(KEPT_LIST_TEMP), b"half").unwrap();
    write_kept(&path, KEPT_LIST_TEMP, b"whole").unwrap();
    assert_eq!(std::fs::read(&path).unwrap(), b"whole");
}

/// A failed write is said once per cause and tried again until it lands,
/// without another install. (The install is not the writer's to undo: it has
/// no way back to the supervisor.)
#[tokio::test]
async fn a_failed_write_warns_once_and_is_tried_again() {
    let log = tempfile::NamedTempFile::new().unwrap();
    // Thread-local, never global (F-51); the writer runs on this thread.
    let _subscriber = tracing::subscriber::set_default(
        tracing_subscriber::fmt()
            .without_time()
            .with_ansi(false)
            .with_writer(log.reopen().unwrap())
            .finish(),
    );
    let tries = Arc::new(AtomicUsize::new(0));
    let (landed_tx, mut landed) = tokio::sync::mpsc::unbounded_channel();
    let (installs, installed) = watch::channel(None);
    let writer = tokio::spawn(write_installs(
        PathBuf::from("kept"),
        installed,
        Duration::from_millis(1),
        {
            let tries = tries.clone();
            move |_: &Path, list: &[u8]| {
                if tries.fetch_add(1, Ordering::SeqCst) < 3 {
                    return Err(std::io::Error::other("the disk is full"));
                }
                landed_tx.send(list.to_vec()).unwrap();
                Ok(())
            }
        },
        list_not_saved,
    ));
    installs.send_replace(Some(b"a list".to_vec()));
    let list = tokio::time::timeout(PATIENCE, landed.recv())
        .await
        .expect("a later try lands");
    assert_eq!(list.as_deref(), Some(&b"a list"[..]));
    drop(installs);
    writer.await.unwrap();
    assert_eq!(tries.load(Ordering::SeqCst), 4, "none after it landed");
    let said = std::fs::read_to_string(log.path()).unwrap();
    assert_eq!(said.matches("was not saved").count(), 1, "{said}");
    assert!(said.contains("the disk is full"), "{said}");
}

/// A list installed as the daemon stops is still written, and of two quick
/// ones the newer is what stays.
#[tokio::test]
async fn a_list_that_waits_when_the_supervisor_ends_is_still_written() {
    let dir = tempfile::tempdir().unwrap();
    crate::custody_dir(dir.path());
    let path = kept(dir.path());
    let (installs, installed) = watch::channel(None);
    installs.send_replace(Some(b"older".to_vec()));
    installs.send_replace(Some(b"newer".to_vec()));
    // The supervisor is gone before the writer first runs.
    drop(installs);
    tokio::time::timeout(
        PATIENCE,
        write_installs(
            path.clone(),
            installed,
            RETRY,
            |to, list| write_kept(to, KEPT_LIST_TEMP, list),
            list_not_saved,
        ),
    )
    .await
    .expect("the writer ends when the sender is gone");
    assert_eq!(std::fs::read(&path).unwrap(), b"newer");
}

/// A list whose write fails as proxd stops is tried again for a moment, not
/// for ever; given up, that is said on its own, because the next start may be
/// on an older list.
#[tokio::test]
async fn the_last_write_is_tried_again_and_given_up_aloud() {
    for (failures, tried, given_up) in [(4, 5, 0), (usize::MAX, 11, 1)] {
        let log = tempfile::NamedTempFile::new().unwrap();
        // Thread-local, never global (F-51); the writer runs on this thread.
        let _subscriber = tracing::subscriber::set_default(
            tracing_subscriber::fmt()
                .without_time()
                .with_ansi(false)
                .with_writer(log.reopen().unwrap())
                .finish(),
        );
        let tries = Arc::new(AtomicUsize::new(0));
        let (installs, installed) = watch::channel(None);
        installs.send_replace(Some(b"a list".to_vec()));
        drop(installs);
        let write = {
            let tries = tries.clone();
            move |_: &Path, _: &[u8]| {
                if tries.fetch_add(1, Ordering::SeqCst) < failures {
                    return Err(std::io::Error::other("held"));
                }
                Ok(())
            }
        };
        tokio::time::timeout(
            PATIENCE,
            write_installs(
                PathBuf::from("kept"),
                installed,
                RETRY,
                write,
                list_not_saved,
            ),
        )
        .await
        .expect("the writer ends");
        assert_eq!(tries.load(Ordering::SeqCst), tried, "{failures} failures");
        let said = std::fs::read_to_string(log.path()).unwrap();
        assert_eq!(
            said.matches("the next start may use an older one").count(),
            given_up,
            "{failures} failures: {said}"
        );
    }
}

/// The files these keys name are the operator's; proxd must never be told to
/// write over one.
#[test]
fn a_config_path_that_names_the_kept_list_is_refused() {
    // Each of the three keys that name a file of the operator's.
    let snapshot = |named: &Path, dir: &Path| {
        let mut table: crate::config::MeshFileConfig = toml::from_str("").unwrap();
        table.snapshot_path = Some(named.to_path_buf());
        crate::mesh::config_from_file(table, dir).map(drop)
    };
    let root = |named: &Path, dir: &Path| {
        let mut table: crate::config::MeshFileConfig = toml::from_str("").unwrap();
        table.root_pub_path = Some(named.to_path_buf());
        crate::mesh::config_from_file(table, dir).map(drop)
    };
    let grants = |named: &Path, dir: &Path| {
        let mut table: crate::config::GrantsFileConfig = toml::from_str("").unwrap();
        table.set_path = Some(named.to_path_buf());
        crate::grants::Settings::resolve(Some(&table), dir, true).map(drop)
    };
    type Resolve<'a> = &'a dyn Fn(&Path, &Path) -> anyhow::Result<()>;
    let keys: [(&str, Resolve<'_>); 3] = [
        ("[mesh] snapshot_path", &snapshot),
        ("[mesh] root_pub_path", &root),
        ("[grants] set_path", &grants),
    ];
    let refused = |named: &Path, dir: &Path| {
        for (key, resolve) in keys {
            let Err(refused) = resolve(named, dir) else {
                panic!("{key} accepted: {}", named.display());
            };
            let said = refused.to_string();
            assert!(said.starts_with(key), "{said}");
            assert!(said.contains(KEPT_LIST_FILE), "{said}");
        }
    };
    let accepted = |named: &Path, dir: &Path| {
        for (key, resolve) in keys {
            resolve(named, dir).unwrap_or_else(|e| panic!("{key}: {e}"));
        }
    };
    // By name alone, before either file is there.
    let dir = Path::new("/s");
    refused(&kept(dir), dir);
    refused(&kept(dir).with_file_name(KEPT_LIST_TEMP), dir);
    accepted(&dir.join("mesh/snapshot.bin"), dir);
    accepted(&dir.join(KEPT_LIST_FILE), dir);
    // The kept grant set and its temporary file, on the same terms.
    for own in [KEPT_SET_FILE, KEPT_SET_TEMP] {
        for (key, resolve) in keys {
            let said = resolve(&dir.join("mesh").join(own), dir)
                .expect_err(key)
                .to_string();
            assert!(said.starts_with(key), "{said}");
            assert!(said.contains(own) && said.contains("grant set"), "{said}");
        }
    }
    accepted(&dir.join("mesh/grant-set.bin"), dir);
    accepted(&dir.join(KEPT_SET_FILE), dir);

    let dir = tempfile::tempdir().unwrap();
    let dir = dir.path();
    std::fs::create_dir(dir.join("mesh")).unwrap();
    // By another spelling, still before the kept file is there.
    refused(&dir.join("mesh/../mesh").join(KEPT_LIST_FILE), dir);
    refused(&dir.join("mesh/Snapshot.Kept.bin"), dir);

    // Once it is there, by any other path to it.
    std::fs::write(kept(dir), b"kept").unwrap();
    std::fs::write(dir.join("mesh/snapshot.bin"), b"the operator's").unwrap();
    refused(&dir.join("mesh/../mesh").join(KEPT_LIST_FILE), dir);
    #[cfg(unix)]
    {
        let link = dir.join("list.bin");
        std::os::unix::fs::symlink(kept(dir), &link).unwrap();
        refused(&link, dir);
    }
    accepted(&dir.join("mesh/snapshot.bin"), dir);
}
