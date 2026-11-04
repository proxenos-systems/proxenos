// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! `coord-publish publish` against agora's own HOSTED coordinator
//! (`serve_hosted` + `SlotRegistry`, the agora coord rig's shape; future/0056
//! item 5, release-readiness grant-plane Part B(ii)).
//!
//! Two things only the real binary against the real router can show:
//! - the publish lands. A hosted relay refuses a publish on a session no fetch
//!   has bound ("publish before fetch"), so the tool fetches first on the same
//!   connection. Remove that prefetch and this fails at exit 3.
//! - a publish that takes a member key away ends with exit 4 and names the
//!   durable step, until the operator passes `--durable-confirmed`.

use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::sync::Arc;

use prost::Message as _;
use proxenos_agora::coord::serve_hosted;
use proxenos_agora::events::EventLog;
use proxenos_agora::slots::SlotRegistry;
use proxenos_ipc::MembershipView;
use proxenos_mesh::COORD_ALPN;
use proxenos_mesh_cert::{CertPayload, MeshRoot, VerifierPolicy};
use tokio_util::sync::CancellationToken;

/// A scratch dir under the OS temp dir, removed on drop.
struct Scratch(PathBuf);

impl Scratch {
    fn new(tag: &str) -> Self {
        let path = std::env::temp_dir().join(format!(
            "coord-publish-{}-{tag}-{}",
            std::process::id(),
            now_unix_nanos()
        ));
        std::fs::create_dir_all(&path).unwrap();
        Self(path)
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn now_unix_nanos() -> u128 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos()
}

fn now_unix() -> u64 {
    (now_unix_nanos() / 1_000_000_000) as u64
}

fn id(seed: u8) -> [u8; 32] {
    *iroh::SecretKey::from_bytes(&[seed; 32]).public().as_bytes()
}

fn write_owner_only(path: &Path, bytes: &[u8]) {
    std::fs::write(path, bytes).unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600)).unwrap();
    }
    #[cfg(windows)]
    proxenos_ipc::set_owner_only_acl(path).unwrap();
}

fn snapshot(
    root: &MeshRoot,
    epoch: u64,
    members: &[([u8; 32], &str)],
    revoked: &[&str],
) -> Vec<u8> {
    let certs: Vec<_> = members
        .iter()
        .map(|(endpoint, device)| {
            root.mint(CertPayload {
                endpoint_id: endpoint.to_vec(),
                device_uuid: (*device).to_owned(),
                user_id: "u".to_owned(),
                role: "member".to_owned(),
                chain_depth: 1,
                allowed_routes: vec![],
                not_after_unix: now_unix() + 30 * 86_400,
                format_version: 0,
                capability_pubkey: vec![],
                transport_key_kind: 0,
                not_before_unix: 0,
                key_provenance: 0,
                issuer_key_sec1: vec![],
            })
            .unwrap()
        })
        .collect();
    root.sign_snapshot(epoch, &certs, revoked)
        .unwrap()
        .encode_to_vec()
}

fn coord_publish(args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_coord-publish"))
        .args(args)
        .output()
        .unwrap()
}

/// agora's own hosted coordinator, after a restart: an empty registry. A
/// tenant's slot comes back through the voucher path (`get_or_create`).
struct Hosted {
    registry: Arc<SlotRegistry>,
    agora_id: [u8; 32],
    hint: String,
    token: CancellationToken,
    task: tokio::task::JoinHandle<()>,
}

impl Hosted {
    async fn start(dir: &Path) -> Self {
        let key_path = dir.join("agora.key");
        write_owner_only(&key_path, "aa".repeat(32).as_bytes());
        let key = proxenos_mesh::load_transport_key(&key_path).unwrap();
        let registry = Arc::new(SlotRegistry::new(
            VerifierPolicy::AllowDevSoftware,
            120,
            86_400,
            Arc::new(EventLog::new(None)),
        ));
        let view: Arc<dyn MembershipView> = registry.clone();
        let transport = Arc::new(
            proxenos_mesh::endpoint::bind_endpoint_view(
                &key,
                vec![COORD_ALPN.to_vec()],
                &[],
                view,
                true,
                false,
            )
            .await
            .unwrap(),
        );
        let hint = transport.bound_sockets()[0].to_string();
        let token = CancellationToken::new();
        let task = tokio::spawn(serve_hosted(
            registry.clone(),
            transport,
            token.child_token(),
        ));
        Self {
            registry,
            agora_id: key.endpoint_id(),
            hint,
            token,
            task,
        }
    }

    async fn stop(self) {
        self.token.cancel();
        let _ = self.task.await;
    }
}

/// Run `coord-publish` off the runtime's threads (the child blocks until it
/// exits).
async fn coord_publish_async(args: Vec<String>) -> Output {
    tokio::task::spawn_blocking(move || {
        let args: Vec<&str> = args.iter().map(String::as_str).collect();
        coord_publish(&args)
    })
    .await
    .unwrap()
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_revoking_publish_lands_on_a_hosted_relay_and_exits_4_until_confirmed() {
    let scratch = Scratch::new("hosted");
    let dir = &scratch.0;

    let hosted = Hosted::start(dir).await;
    let (registry, agora_id, hint) = (
        hosted.registry.clone(),
        hosted.agora_id,
        hosted.hint.clone(),
    );

    let root = MeshRoot::generate();
    let root_pub = root.root_public_sec1();
    registry.get_or_create(&root_pub, now_unix());

    // E2 revokes R and is published by B, a member of both.
    let agora = (agora_id, "00000000-0000-4000-8000-00000000a90a");
    let b = (id(0x72), "00000000-0000-4000-8000-000000000072");
    let r = (id(0x71), "00000000-0000-4000-8000-000000000071");
    let e1 = snapshot(&root, 1, &[agora, b, r], &[]);
    let e2 = snapshot(&root, 2, &[agora, b], &[r.1]);
    let paths = |name: &str| dir.join(name);
    std::fs::write(paths("e1.bin"), &e1).unwrap();
    std::fs::write(paths("e2.bin"), &e2).unwrap();
    std::fs::write(paths("root.sec1"), &root_pub).unwrap();
    write_owner_only(&paths("b.secret"), "72".repeat(32).as_bytes());

    let agora_hex: String = agora_id.iter().map(|x| format!("{x:02x}")).collect();
    let base: Vec<String> = vec![
        "publish".into(),
        "--snapshot".into(),
        paths("e2.bin").display().to_string(),
        "--secret".into(),
        paths("b.secret").display().to_string(),
        "--root-pub".into(),
        paths("root.sec1").display().to_string(),
        "--agora-id".into(),
        agora_hex,
        "--hint".into(),
        hint,
        "--previous".into(),
        paths("e1.bin").display().to_string(),
        "--policy".into(),
        "allow-dev-software".into(),
        "--target".into(),
        "self-hosted".into(),
    ];
    // Off the runtime's threads: the child blocks until it exits.
    let publish = |extra: &[&str]| {
        let mut args = base.clone();
        args.extend(extra.iter().map(|a| (*a).to_owned()));
        std::thread::spawn(move || {
            let args: Vec<&str> = args.iter().map(String::as_str).collect();
            coord_publish(&args)
        })
        .join()
        .unwrap()
    };

    let first = publish(&[]);
    let stdout = String::from_utf8_lossy(&first.stdout).into_owned();
    let stderr = String::from_utf8_lossy(&first.stderr).into_owned();
    assert!(
        stdout.contains("publish installed epoch=2"),
        "the publish must land on the hosted slot (a bound session):\n{stdout}\n{stderr}"
    );
    assert!(
        stdout.contains("REVOCATION dropped=1 newly_revoked=1 durable=unconfirmed"),
        "{stdout}"
    );
    assert_eq!(
        first.status.code(),
        Some(4),
        "a revoking publish ends at exit 4\n{stderr}"
    );
    // `--target self-hosted` here, so the self-hosted durable step; the hosted
    // text is `durable_step`'s own table.
    assert!(stderr.contains("boot_snapshot"), "{stderr}");

    let confirmed = publish(&["--durable-confirmed"]);
    let stdout = String::from_utf8_lossy(&confirmed.stdout).into_owned();
    assert!(stdout.contains("durable=confirmed"), "{stdout}");
    assert_eq!(confirmed.status.code(), Some(0));

    hosted.stop().await;
}

/// A revoking publish that does not STATE its coordinator refuses with usage
/// (exit 2) before any network step, so no durable-step advice is guessed. The
/// dial target is a port nothing listens on: reaching it would mean the refusal
/// came too late.
#[test]
fn a_revoking_publish_without_a_stated_target_refuses_before_dialing() {
    let scratch = Scratch::new("target");
    let dir = &scratch.0;
    let root = MeshRoot::generate();
    let agora = (id(0xaa), "00000000-0000-4000-8000-00000000a90a");
    let b = (id(0x72), "00000000-0000-4000-8000-000000000072");
    let r = (id(0x71), "00000000-0000-4000-8000-000000000071");
    std::fs::write(dir.join("e1.bin"), snapshot(&root, 1, &[agora, b, r], &[])).unwrap();
    std::fs::write(dir.join("e2.bin"), snapshot(&root, 2, &[agora, b], &[r.1])).unwrap();
    std::fs::write(dir.join("root.sec1"), root.root_public_sec1()).unwrap();
    write_owner_only(&dir.join("b.secret"), "72".repeat(32).as_bytes());
    let out = coord_publish(&[
        "publish",
        "--snapshot",
        dir.join("e2.bin").to_str().unwrap(),
        "--secret",
        dir.join("b.secret").to_str().unwrap(),
        "--root-pub",
        dir.join("root.sec1").to_str().unwrap(),
        "--agora-id",
        &"aa".repeat(32),
        "--hint",
        "127.0.0.1:9",
        "--previous",
        dir.join("e1.bin").to_str().unwrap(),
        "--policy",
        "allow-dev-software",
    ]);
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert_eq!(
        out.status.code(),
        Some(2),
        "usage, not a dial failure: {stderr}"
    );
    assert!(stderr.contains("--target hosted|self-hosted"), "{stderr}");
    assert!(!String::from_utf8_lossy(&out.stdout).contains("publish_sent"));
}

/// A shared publisher for the boot-file cases below: B publishes `snapshot`
/// against the boot-file baseline `previous`, to the self-hosted target.
fn boot_file_publish(dir: &Path, hosted: &Hosted, snapshot: &str, previous: &str) -> Vec<String> {
    let agora_hex: String = hosted.agora_id.iter().map(|v| format!("{v:02x}")).collect();
    [
        "publish",
        "--snapshot",
        dir.join(snapshot).to_str().unwrap(),
        "--secret",
        dir.join("b.secret").to_str().unwrap(),
        "--root-pub",
        dir.join("root.sec1").to_str().unwrap(),
        "--agora-id",
        &agora_hex,
        "--hint",
        &hosted.hint,
        "--previous",
        dir.join(previous).to_str().unwrap(),
        "--policy",
        "allow-dev-software",
        "--target",
        "self-hosted",
    ]
    .iter()
    .map(|a| (*a).to_owned())
    .collect()
}

/// `--previous` is the snapshot the boot file HOLDS, not the one the
/// coordinator serves (grant-plane-14). Here the boot file holds E1 {B, X};
/// E2 {B} revoked X and reached the coordinator (re-feed, standing in for an
/// unrecorded publish) but never the boot file; E3 {B, C} is published with
/// `--previous E1`. The diff against the boot file contains X, so the tool ends
/// at exit 4 naming X. An earlier heuristic refused this run and steered the
/// operator to pass E2, whose diff is empty: exit 0, and the next restart onto
/// E1 admits X again.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_publish_reports_what_it_takes_away_from_the_boot_file_past_a_served_epoch() {
    let scratch = Scratch::new("bootfile");
    let dir = &scratch.0;
    let hosted = Hosted::start(dir).await;
    let root = MeshRoot::generate();
    let root_pub = root.root_public_sec1();
    hosted.registry.get_or_create(&root_pub, now_unix());
    let agora = (hosted.agora_id, "00000000-0000-4000-8000-00000000a90a");
    let b = (id(0x72), "00000000-0000-4000-8000-000000000072");
    let x = (id(0x78), "00000000-0000-4000-8000-000000000078");
    let c = (id(0x7c), "00000000-0000-4000-8000-00000000007c");
    std::fs::write(dir.join("e1.bin"), snapshot(&root, 1, &[agora, b, x], &[])).unwrap();
    std::fs::write(dir.join("e2.bin"), snapshot(&root, 2, &[agora, b], &[x.1])).unwrap();
    std::fs::write(
        dir.join("e3.bin"),
        snapshot(&root, 3, &[agora, b, c], &[x.1]),
    )
    .unwrap();
    std::fs::write(dir.join("root.sec1"), &root_pub).unwrap();
    write_owner_only(&dir.join("b.secret"), "72".repeat(32).as_bytes());

    // E2 reaches the coordinator (a recorded, confirmed publish stands in for
    // the re-feed); the boot file stays at E1.
    let mut e2 = boot_file_publish(dir, &hosted, "e2.bin", "e1.bin");
    e2.push("--durable-confirmed".into());
    let e2 = coord_publish_async(e2).await;
    assert_eq!(
        e2.status.code(),
        Some(0),
        "{}",
        String::from_utf8_lossy(&e2.stderr)
    );

    // E3 against the boot file's E1: X is taken away from what agora restarts onto.
    let e3 = coord_publish_async(boot_file_publish(dir, &hosted, "e3.bin", "e1.bin")).await;
    let stdout = String::from_utf8_lossy(&e3.stdout);
    let stderr = String::from_utf8_lossy(&e3.stderr);
    assert!(
        stdout.contains("publish installed epoch=3"),
        "{stdout}\n{stderr}"
    );
    assert!(stdout.contains("REVOCATION dropped=1"), "{stdout}");
    assert!(
        stdout.contains(x.1),
        "the dropped member is named: {stdout}"
    );
    assert_eq!(e3.status.code(), Some(4), "{stderr}");

    hosted.stop().await;
}

/// With `--previous`, a prefetch answered `send_me_yours` means the
/// coordinator is BELOW the stated boot-file baseline: its durable copy is
/// older than stated, so the publish is not durable even though it takes
/// nothing away from `--previous`. Here the coordinator holds E1, the operator
/// names E2 as the boot file's, and E3 adds a member: exit 4, `STALE`.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_coordinator_below_previous_makes_the_publish_not_durable() {
    let scratch = Scratch::new("stale");
    let dir = &scratch.0;
    let hosted = Hosted::start(dir).await;
    let root = MeshRoot::generate();
    let root_pub = root.root_public_sec1();
    hosted.registry.get_or_create(&root_pub, now_unix());
    let agora = (hosted.agora_id, "00000000-0000-4000-8000-00000000a90a");
    let b = (id(0x72), "00000000-0000-4000-8000-000000000072");
    let c = (id(0x7c), "00000000-0000-4000-8000-00000000007c");
    std::fs::write(dir.join("e1.bin"), snapshot(&root, 1, &[agora, b], &[])).unwrap();
    std::fs::write(dir.join("e2.bin"), snapshot(&root, 2, &[agora, b], &[])).unwrap();
    std::fs::write(dir.join("e3.bin"), snapshot(&root, 3, &[agora, b, c], &[])).unwrap();
    std::fs::write(dir.join("root.sec1"), &root_pub).unwrap();
    write_owner_only(&dir.join("b.secret"), "72".repeat(32).as_bytes());

    // The coordinator holds E1 only.
    let e1 = coord_publish_async(first_publish(dir, &hosted, "e1.bin")).await;
    assert_eq!(
        e1.status.code(),
        Some(0),
        "{}",
        String::from_utf8_lossy(&e1.stderr)
    );

    let e3 = coord_publish_async(boot_file_publish(dir, &hosted, "e3.bin", "e2.bin")).await;
    let stdout = String::from_utf8_lossy(&e3.stdout);
    let stderr = String::from_utf8_lossy(&e3.stderr);
    assert!(stdout.contains("answer=send_me_yours"), "{stdout}");
    assert!(
        stdout.contains("publish installed epoch=3"),
        "{stdout}\n{stderr}"
    );
    assert!(
        !stdout.contains("REVOCATION"),
        "nothing is taken away from E2: {stdout}"
    );
    assert!(
        stdout.contains("STALE coordinator_below_previous durable=unconfirmed"),
        "{stdout}"
    );
    assert!(
        stderr.contains("boot_snapshot"),
        "the stated target's step: {stderr}"
    );
    assert_eq!(e3.status.code(), Some(4), "{stderr}");

    hosted.stop().await;
}

/// B's first publish to an empty coordinator (`--no-previous`).
fn first_publish(dir: &Path, hosted: &Hosted, snapshot: &str) -> Vec<String> {
    let agora_hex: String = hosted.agora_id.iter().map(|v| format!("{v:02x}")).collect();
    [
        "publish",
        "--snapshot",
        dir.join(snapshot).to_str().unwrap(),
        "--secret",
        dir.join("b.secret").to_str().unwrap(),
        "--root-pub",
        dir.join("root.sec1").to_str().unwrap(),
        "--agora-id",
        &agora_hex,
        "--hint",
        &hosted.hint,
        "--no-previous",
        "--policy",
        "allow-dev-software",
    ]
    .iter()
    .map(|a| (*a).to_owned())
    .collect()
}

/// `--no-previous` claims a FIRST publish. Against a coordinator that already
/// serves an epoch the claim is false, and accepting it would let a revoking
/// publish skip the revocation check, so the tool refuses with usage before
/// publishing. Here E1 lands first; E2, which drops R, is then sent with
/// `--no-previous` and refused, and the slot stays at E1.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_no_previous_publish_to_a_coordinator_that_serves_an_epoch_refuses() {
    let scratch = Scratch::new("no-previous");
    let dir = &scratch.0;
    let hosted = Hosted::start(dir).await;
    let root = MeshRoot::generate();
    let root_pub = root.root_public_sec1();
    hosted.registry.get_or_create(&root_pub, now_unix());
    let agora = (hosted.agora_id, "00000000-0000-4000-8000-00000000a90a");
    let b = (id(0x72), "00000000-0000-4000-8000-000000000072");
    let r = (id(0x71), "00000000-0000-4000-8000-000000000071");
    std::fs::write(dir.join("e1.bin"), snapshot(&root, 1, &[agora, b, r], &[])).unwrap();
    std::fs::write(dir.join("e2.bin"), snapshot(&root, 2, &[agora, b], &[r.1])).unwrap();
    std::fs::write(dir.join("root.sec1"), &root_pub).unwrap();
    write_owner_only(&dir.join("b.secret"), "72".repeat(32).as_bytes());
    let agora_hex: String = hosted.agora_id.iter().map(|v| format!("{v:02x}")).collect();
    let publish = |snapshot: &str| -> Vec<String> {
        [
            "publish",
            "--snapshot",
            dir.join(snapshot).to_str().unwrap(),
            "--secret",
            dir.join("b.secret").to_str().unwrap(),
            "--root-pub",
            dir.join("root.sec1").to_str().unwrap(),
            "--agora-id",
            &agora_hex,
            "--hint",
            &hosted.hint,
            "--no-previous",
            "--policy",
            "allow-dev-software",
        ]
        .iter()
        .map(|a| (*a).to_owned())
        .collect()
    };

    // The genuine first publish: the slot holds nothing, so it lands.
    let first = coord_publish_async(publish("e1.bin")).await;
    assert_eq!(
        first.status.code(),
        Some(0),
        "{}",
        String::from_utf8_lossy(&first.stderr)
    );

    // E2 revokes R, but claims to be a first publish: refused, not published.
    let claimed_first = coord_publish_async(publish("e2.bin")).await;
    let stderr = String::from_utf8_lossy(&claimed_first.stderr);
    assert_eq!(claimed_first.status.code(), Some(2), "{stderr}");
    assert!(stderr.contains("already serves epoch 1"), "{stderr}");
    assert!(!String::from_utf8_lossy(&claimed_first.stdout).contains("publish_sent"));
    assert_eq!(
        hosted
            .registry
            .resolve_by_authority(&root_pub)
            .unwrap()
            .coord_state()
            .epoch(),
        1,
        "E2 was never published"
    );

    hosted.stop().await;
}
