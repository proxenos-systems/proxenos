// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! The snapshot door's three measurements (join-ceremony plan 2's first run;
//! the operator's Q2 rulings rate-1 and mem-1, and P1's item 5 bounds).
//! Observation, not pins: every test is `#[ignore]`d and prints
//! `R2MEASURE|what|figure` rows. Run on demand, one at a time:
//!
//! ```text
//! cargo nextest run -p proxenos-agora --test coord door_measure::<name> --run-ignored only --no-capture
//! ```
//!
//! The flood and RSS figures come from a CHILD process (this test binary
//! re-run as [`door_box_child`]) holding the relay, its coordinator and the
//! door, so the parent's flooding endpoints are not in the figures. Loopback
//! only; nothing leaves the host.

use std::io::{BufRead as _, Write as _};
use std::net::SocketAddr;
use std::path::PathBuf;
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use iroh::endpoint::presets::Minimal;
use proxenos_agora::door::{DoorBounds, DoorRefusal};
use proxenos_ipc::{IrohTransport, MeshConn, MeshTransport};
use proxenos_mesh_cert::{CertPayload, MeshRoot, RelayEntry};

use crate::door::*;
use crate::{PATIENCE, secret};

fn out(what: &str, figure: impl std::fmt::Display) {
    println!("R2MEASURE|{what}|{figure}");
}

fn unhex(s: &str) -> Vec<u8> {
    (0..s.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&s[i..i + 2], 16).unwrap())
        .collect()
}

/// A member's certificate as the mesh mints one: a capability key present.
fn real_payload(seed: u32, with_capability: bool) -> CertPayload {
    let mut s = [0u8; 32];
    s[..4].copy_from_slice(&seed.to_be_bytes());
    s[4] = 0x5e;
    let endpoint = *iroh::SecretKey::from_bytes(&s).public().as_bytes();
    s[5] = 0xca;
    let capability = *iroh::SecretKey::from_bytes(&s).public().as_bytes();
    CertPayload {
        endpoint_id: endpoint.to_vec(),
        device_uuid: format!("00000000-0000-4000-8000-{seed:012x}"),
        user_id: "u".to_string(),
        role: "member".to_string(),
        chain_depth: 1,
        allowed_routes: vec![],
        not_after_unix: proxenos_agora::boot::now_unix() + 30 * 86_400,
        format_version: 0,
        capability_pubkey: if with_capability {
            capability.to_vec()
        } else {
            vec![]
        },
        transport_key_kind: 0,
        not_before_unix: 0,
        key_provenance: 0,
        issuer_key_sec1: vec![],
    }
}

fn relays() -> Vec<RelayEntry> {
    ["fsn1", "usw1-1"]
        .iter()
        .map(|n| RelayEntry {
            name: format!("{n}.relay.example.org"),
            url: format!("https://{n}.relay.example.org"),
            roles: 1,
            region: "eu".to_string(),
        })
        .collect()
}

/// A snapshot naming the right authority whose root signature fails: the
/// signature step is reached, and refuses.
fn bad_signature(root: &MeshRoot, epoch: u64, n: u32) -> Vec<u8> {
    use prost::Message as _;
    let mut snap = proxenos_mesh_cert::SignedSnapshot::decode(
        snapshot_of(root, epoch, n, true, true).as_slice(),
    )
    .unwrap();
    let last = snap.root_sig.len() - 1;
    snap.root_sig[last] ^= 0x01;
    snap.encode_to_vec()
}

fn snapshot_of(
    root: &MeshRoot,
    epoch: u64,
    n: u32,
    with_capability: bool,
    with_relays: bool,
) -> Vec<u8> {
    use prost::Message as _;
    let certs: Vec<_> = (1..=n)
        .map(|i| root.mint(real_payload(i, with_capability)).unwrap())
        .collect();
    let relays = if with_relays { relays() } else { vec![] };
    root.sign_snapshot_with_relays(epoch, &certs, &[], &relays)
        .expect("sign")
        .encode_to_vec()
}

// ---- bound 1: the request cap ------------------------------------------------

/// Bytes per member, the voucher's size, and so the mesh size a request cap
/// supports.
#[test]
#[ignore = "R2 measurement, run on demand"]
fn request_cap_by_mesh_size() {
    let root = MeshRoot::generate();
    let token = token_for(&root);
    out("voucher token bytes (base64url)", token.len());
    for (label, cap_key, relays) in [
        ("certs without a capability key, no relays", false, false),
        ("certs with a capability key, no relays", true, false),
        ("certs with a capability key, two relays", true, true),
    ] {
        let sizes: Vec<(u32, usize)> = [1u32, 2, 5, 10, 20, 50, 100]
            .iter()
            .map(|n| (*n, snapshot_of(&root, 1, *n, cap_key, relays).len()))
            .collect();
        let per_member = (sizes[6].1 - sizes[5].1) as f64 / 50.0;
        out(
            &format!("snapshot bytes by member count ({label})"),
            format!("{sizes:?}"),
        );
        out(
            &format!("bytes per member ({label})"),
            format!("{per_member:.1}"),
        );
        for cap in [16 * 1024usize, 32 * 1024, 64 * 1024] {
            let mut n = 1u32;
            while 2 + token.len() + snapshot_of(&root, 1, n + 1, cap_key, relays).len() <= cap {
                n += 1;
            }
            out(
                &format!("largest mesh under a {cap}-byte request ({label})"),
                n,
            );
        }
    }
}

// ---- bound 2 and 3: decision cost and the loopback submission time ------------

/// What each refusal (and each answer) costs the door's decision, CPU-bound
/// in-process (no transport), and the loopback submission's wall time.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "R2 measurement, run on demand"]
async fn decision_cost_and_loopback_submission_time() {
    let mut rig = Rig::start().await;
    let (door_t, door) = rig.door(Form::OwnKey, Posture::default(), bounds()).await;
    let token = rig.token.clone();
    let other = MeshRoot::generate();
    let stranger = id(0x99);
    let big_unnamed = snapshot_of(&rig.root, 9, 45, true, true);
    out(
        "big unnamed snapshot bytes (45 members, two relays)",
        big_unnamed.len(),
    );
    let cases: Vec<(&str, Vec<u8>)> = vec![
        ("malformed (step 2)", vec![0xff]),
        ("bad voucher (step 3)", encode_request("x", &rig.snap1)),
        (
            "no slot (step 4, after a voucher verify)",
            encode_request(&token_for(&other), &rig.snap1),
        ),
        (
            "older genuine snapshot (step 7)",
            encode_request(&token, &snapshot_of(&rig.root, 0, 2, true, false)),
        ),
        (
            "another root's newer snapshot (step 8, authority claim, before the signature)",
            encode_request(&token, &snapshot_of(&other, 9, 45, true, true)),
        ),
        (
            "this root's newer snapshot, signature fails (step 8, signature)",
            encode_request(&token, &bad_signature(&rig.root, 9, 45)),
        ),
        (
            "genuine newer, 45 members, sender not named (step 8, full pass)",
            encode_request(&token, &big_unnamed),
        ),
    ];
    const ROUNDS: u32 = 200;
    for (label, body) in &cases {
        let start = Instant::now();
        for _ in 0..ROUNDS {
            assert!(door.decide(stranger, body).is_err());
        }
        let each = start.elapsed() / ROUNDS;
        out(
            &format!("decision time per submission: {label}"),
            format!("{each:?}"),
        );
    }

    // The loopback submission, accept to answer, of a request at the cap.
    let seat = rig.seat(0x77, SeatHook::Any, Posture::default()).await;
    let hints = door_t.bound_sockets();
    let near_cap = encode_request(&token, &vec![0u8; bounds().request_cap - 2 - token.len()]);
    let mut times = Vec::new();
    for _ in 0..50 {
        let start = Instant::now();
        let r = submit(&seat, door_t.local_id(), &hints, &near_cap).await;
        assert_eq!(r, the_refusal());
        times.push(start.elapsed());
    }
    times.sort();
    out(
        "loopback submission at the cap, dial to refusal (p50, p95, max of 50)",
        format!("{:?} {:?} {:?}", times[25], times[47], times[49]),
    );
    rig.stop().await;
}

// ---- the child: a relay box in its own process ---------------------------------

const CHILD_ENV: &str = "R2_DOOR_BOX_CHILD";
const CHILD_DIR_ENV: &str = "R2_DOOR_BOX_DIR";
const CHILD_BOUND_ENV: &str = "R2_DOOR_BOX_MAX_CONNS";
/// The child's tokio worker count; unset = the runtime's default (one per
/// CPU, what agora's `#[tokio::main]` gets).
const CHILD_WORKERS_ENV: &str = "R2_DOOR_BOX_WORKERS";
/// The child's stated end, whatever the parent does.
const CHILD_DEADLINE: Duration = Duration::from_secs(15 * 60);

/// The child half: a relay, its coordinator and the door (own key) in this
/// process, until stdin closes or [`CHILD_DEADLINE`]. Writes the material the
/// parent needs to `R2_DOOR_BOX_DIR`, prints `READY`, and answers `counts`
/// on stdin with one `COUNTS` line. Does nothing unless spawned by a parent.
/// Its runtime is built by hand so the parent sets its worker count (a small
/// relay box's shape, or agora's default): a fixed count would cap the
/// child's CPU and read as the door's cost.
#[test]
#[ignore = "R2 measurement child, spawned by the parent tests"]
fn door_box_child() {
    if std::env::var_os(CHILD_ENV).is_none() {
        return;
    }
    let mut builder = tokio::runtime::Builder::new_multi_thread();
    builder.enable_all();
    if let Some(n) = std::env::var(CHILD_WORKERS_ENV)
        .ok()
        .and_then(|v| v.parse().ok())
    {
        builder.worker_threads(n);
    }
    builder.build().unwrap().block_on(door_box_child_body());
}

async fn door_box_child_body() {
    let dir = PathBuf::from(std::env::var(CHILD_DIR_ENV).unwrap());
    let max_conns: usize = std::env::var(CHILD_BOUND_ENV)
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(16);
    let mut rig = Rig::start().await;
    let coord = rig.coordinator(Posture::default()).await;
    let mut generation = DoorGen::bind(&rig, max_conns).await;
    let door_t = generation.transport.clone();
    std::fs::write(dir.join("token"), &rig.token).unwrap();
    std::fs::write(dir.join("authority"), rig.root.root_public_sec1()).unwrap();
    std::fs::write(dir.join("current"), &rig.snap1).unwrap();
    std::fs::write(dir.join("older"), snapshot_of(&rig.root, 0, 2, true, false)).unwrap();
    std::fs::write(dir.join("bad-signature"), bad_signature(&rig.root, 9, 45)).unwrap();
    std::fs::write(
        dir.join("big-unnamed"),
        snapshot_of(&rig.root, 9, 45, true, true),
    )
    .unwrap();
    println!(
        "READY {} {} {} {}",
        proxenos_types::hex(&door_t.local_id()),
        door_t.bound_sockets()[0],
        coord.bound_sockets()[0],
        std::process::id()
    );
    drop(door_t);
    let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel::<String>();
    std::thread::spawn(move || {
        for line in std::io::stdin().lock().lines() {
            let Ok(line) = line else { break };
            if tx.send(line).is_err() {
                break;
            }
        }
    });
    let deadline = tokio::time::sleep(CHILD_DEADLINE);
    tokio::pin!(deadline);
    loop {
        tokio::select! {
            _ = &mut deadline => break,
            line = rx.recv() => match line.as_deref() {
                Some("counts") => {
                    let door = generation.door.clone();
                    let c = door.counters();
                    let refused: Vec<String> = DoorRefusal::ALL
                        .iter()
                        .map(|s| format!("{s:?}={}", c.refused(*s)))
                        .collect();
                    println!(
                        "COUNTS permits_free={} installed={} current={} {}",
                        door.available_permits(),
                        c.installed(),
                        c.already_current(),
                        refused.join(" ")
                    );
                }
                Some("rebuild") => {
                    let started = Instant::now();
                    let refs = generation.retire().await;
                    let closed = started.elapsed();
                    generation = DoorGen::bind(&rig, max_conns).await;
                    println!(
                        "REBUILT {} old_transport_refs_at_drop={refs} close_took={closed:?}",
                        generation.transport.bound_sockets()[0]
                    );
                }
                Some(_) => {}
                None => break,
            },
        }
    }
    let _ = generation.retire().await;
    rig.stop().await;
}

/// One generation of the child's door: its own endpoint and serve task, so
/// a rebuild can end both and drop every clone of the old endpoint.
struct DoorGen {
    transport: Arc<IrohTransport>,
    door: Arc<proxenos_agora::door::SnapshotDoor>,
    token: tokio_util::sync::CancellationToken,
    task: tokio::task::JoinHandle<()>,
}

impl DoorGen {
    async fn bind(rig: &Rig, max_conns: usize) -> Self {
        let exempt = IrohTransport::bind_exempt(
            proxenos_ipc::RegistrationExemption::SnapshotDoor,
            secret(DOOR_SEED),
            iroh::RelayMode::Disabled,
            Arc::new(proxenos_agora::door::AdmitAny),
            proxenos_ipc::BindAddr::LoopbackOnly,
            None,
            proxenos_ipc::SourceCap::off(),
        )
        .await
        .unwrap();
        let transport = exempt.transport().clone();
        let door = proxenos_agora::door::SnapshotDoor::new(
            rig.registry.clone(),
            vec![issuer().public_sec1()],
            DoorBounds {
                max_conns,
                ..bounds()
            },
            Arc::new(proxenos_agora::boot::now_unix),
        );
        let token = tokio_util::sync::CancellationToken::new();
        let task = tokio::spawn(door.clone().serve(exempt, token.child_token()));
        Self {
            transport,
            door,
            token,
            task,
        }
    }

    /// End the serve task, close the endpoint, and drop this generation;
    /// returns the endpoint transport's strong count just before the drop
    /// (1 = ours alone).
    async fn retire(self) -> usize {
        self.token.cancel();
        let _ = self.task.await;
        self.transport.close().await;
        drop(self.door);
        let refs = Arc::strong_count(&self.transport);
        drop(self.transport);
        refs
    }
}

struct Child_ {
    child: Child,
    stdin: ChildStdin,
    lines: std::sync::mpsc::Receiver<String>,
    door_id: [u8; 32],
    door_addr: SocketAddr,
    coord_addr: SocketAddr,
    pid: u32,
    dir: tempfile::TempDir,
}

impl Child_ {
    fn spawn(max_conns: usize, workers: Option<usize>) -> Self {
        let dir = tempfile::tempdir().unwrap();
        let mut child = Command::new(std::env::current_exe().unwrap())
            .args([
                "door_measure::door_box_child",
                "--exact",
                "--ignored",
                "--nocapture",
                "--test-threads=1",
            ])
            .env(CHILD_ENV, "1")
            .env(CHILD_DIR_ENV, dir.path())
            .env(CHILD_BOUND_ENV, max_conns.to_string())
            .env(
                CHILD_WORKERS_ENV,
                workers.map(|n| n.to_string()).unwrap_or_default(),
            )
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        let stdin = child.stdin.take().unwrap();
        let stdout = child.stdout.take().unwrap();
        let (tx, lines) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            for line in std::io::BufReader::new(stdout).lines() {
                let Ok(line) = line else { break };
                if tx.send(line).is_err() {
                    break;
                }
            }
        });
        let ready = loop {
            let line = lines
                .recv_timeout(Duration::from_secs(60))
                .expect("child READY");
            // libtest prints `test <name> ... ` on the same line first.
            if let Some(at) = line.find("READY ") {
                break line[at + "READY ".len()..].to_string();
            }
        };
        let f: Vec<&str> = ready.split(' ').collect();
        let door_id: [u8; 32] = unhex(f[0]).try_into().unwrap();
        Self {
            door_id,
            door_addr: f[1].parse().unwrap(),
            coord_addr: f[2].parse().unwrap(),
            pid: f[3].parse().unwrap(),
            child,
            stdin,
            lines,
            dir,
        }
    }

    fn file(&self, name: &str) -> Vec<u8> {
        std::fs::read(self.dir.path().join(name)).unwrap()
    }

    fn token(&self) -> String {
        String::from_utf8(self.file("token")).unwrap()
    }

    fn command(&mut self, cmd: &str, reply: &str) -> String {
        writeln!(self.stdin, "{cmd}").unwrap();
        loop {
            let line = self
                .lines
                .recv_timeout(Duration::from_secs(30))
                .expect("child reply");
            if let Some(at) = line.find(reply) {
                return line[at..].to_string();
            }
        }
    }

    /// RSS in KiB and CPU seconds, from `ps`.
    fn sample(&self) -> (u64, f64) {
        sample_pid(self.pid)
    }

    fn stop(mut self) {
        drop(self.stdin);
        let _ = self.child.wait();
    }
}

/// These instruments read macOS's `sysctl` keys and `ps time=` format, or
/// on Linux `/proc` (R2b's Linux leg, in a container); on another OS they
/// would record blanks with nothing flagging it, so they refuse to run there.
fn macos_only() {
    assert_eq!(
        std::env::consts::OS,
        "macos",
        "this instrument reads macOS sysctl and ps; port it before running it elsewhere"
    );
}

pub(crate) fn sample_pid(pid: u32) -> (u64, f64) {
    if std::env::consts::OS == "linux" {
        return linux::sample_pid(pid);
    }
    macos_only();
    let o = Command::new("ps")
        .args(["-o", "rss=,time=", "-p", &pid.to_string()])
        .output()
        .unwrap();
    let s = String::from_utf8_lossy(&o.stdout);
    let mut it = s.split_whitespace();
    let rss: u64 = it.next().unwrap_or("0").parse().unwrap_or(0);
    let t = it.next().unwrap_or("0:0");
    // [[hh:]mm:]ss.ss
    let secs = t.split(':').fold(0.0, |acc, part| {
        acc * 60.0 + part.parse::<f64>().unwrap_or(0.0)
    });
    (rss, secs)
}

/// The host and its load at the time (for the report).
fn host_line() {
    if std::env::consts::OS == "linux" {
        return linux::host_line();
    }
    macos_only();
    let uname = Command::new("uname").arg("-a").output().unwrap();
    let load = Command::new("sysctl")
        .args(["-n", "vm.loadavg"])
        .output()
        .unwrap();
    let cpus = Command::new("sysctl")
        .args(["-n", "hw.ncpu"])
        .output()
        .unwrap();
    out(
        "host",
        format!(
            "{} | ncpu {} | loadavg {}",
            String::from_utf8_lossy(&uname.stdout).trim(),
            String::from_utf8_lossy(&cpus.stdout).trim(),
            String::from_utf8_lossy(&load.stdout).trim()
        ),
    );
}

async fn client_pool(n: usize) -> Vec<Arc<IrohTransport>> {
    let mut v = Vec::with_capacity(n);
    for i in 0..n {
        let t = IrohTransport::bind(
            key_from(i as u64),
            vec![b"x".to_vec()],
            iroh::RelayMode::Disabled,
            proxenos_ipc::AdmissionHook::with_view(Arc::new(proxenos_agora::door::AdmitAny)),
            true,
            None,
        )
        .await
        .unwrap()
        .0;
        v.push(Arc::new(t));
    }
    v
}

/// A distinct throwaway client key per `i` (splitmix64 over the pid; never
/// a real key).
fn key_from(i: u64) -> iroh::SecretKey {
    let mut state = i.wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ u64::from(std::process::id());
    let mut bytes = [0u8; 32];
    for chunk in bytes.chunks_mut(8) {
        state = state.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = state;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        chunk.copy_from_slice(&(z ^ (z >> 31)).to_le_bytes());
    }
    iroh::SecretKey::from_bytes(&bytes)
}

// ---- rate-1: the refused-submission flood -------------------------------------

/// The member's coordinator round trips while `secs` pass: (count ok, p50,
/// p95, max, failures).
async fn coordinator_service(
    member: Arc<IrohTransport>,
    coord: SocketAddr,
    authority: Vec<u8>,
    secs: u64,
) -> String {
    let mut times = Vec::new();
    let mut failures = 0;
    let end = Instant::now() + Duration::from_secs(secs);
    while Instant::now() < end {
        let start = Instant::now();
        match tokio::time::timeout(
            Duration::from_secs(10),
            member_fetch_epoch(&member, &[coord], &authority),
        )
        .await
        {
            Ok(Ok(_)) => times.push(start.elapsed()),
            _ => failures += 1,
        }
        tokio::time::sleep(Duration::from_millis(200)).await;
    }
    times.sort();
    if times.is_empty() {
        return format!("0 ok, {failures} failed");
    }
    let n = times.len();
    format!(
        "{n} ok, {failures} failed; p50 {:?} p95 {:?} max {:?}",
        times[n / 2],
        times[(n * 95 / 100).min(n - 1)],
        times[n - 1]
    )
}

/// [`coordinator_service`] on a thread and runtime of its own, with its own
/// member endpoint, so the parent's flooding tasks do not share its workers.
fn service_probe(
    coord: SocketAddr,
    authority: Vec<u8>,
    current: Vec<u8>,
    warm_secs: u64,
    secs: u64,
) -> std::thread::JoinHandle<String> {
    std::thread::spawn(move || {
        tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap()
            .block_on(async move {
                let set = proxenos_mesh_cert::AuthorizedSet::from_snapshot(
                    &prost::Message::decode(current.as_slice()).unwrap(),
                    &authority,
                    proxenos_agora::boot::now_unix(),
                    proxenos_mesh_cert::VerifierPolicy::AllowDevSoftware,
                )
                .unwrap();
                let member = Arc::new(
                    IrohTransport::bind(
                        secret(MEMBER_SEED),
                        vec![b"x".to_vec()],
                        iroh::RelayMode::Disabled,
                        proxenos_ipc::AdmissionHook::new(Arc::new(std::sync::RwLock::new(set))),
                        true,
                        None,
                    )
                    .await
                    .unwrap()
                    .0,
                );
                if warm_secs > 0 {
                    let _ =
                        coordinator_service(member.clone(), coord, authority.clone(), warm_secs)
                            .await;
                }
                let r = coordinator_service(member.clone(), coord, authority, secs).await;
                member.close().await;
                r
            })
    })
}

#[derive(Clone, Copy, Debug)]
enum Flood {
    /// (i) connections that send nothing, held to the read deadline.
    Silent,
    /// (ii) a request refused before the voucher check (bad voucher bytes).
    PreVoucher,
    /// (iii) a valid voucher, refused at the epoch step (an older genuine
    /// snapshot).
    ValidVoucherEpoch,
    /// (iii) a valid voucher, refused at the root's signature (this root's
    /// newer snapshot, its signature corrupted).
    ValidVoucherSignature,
    /// (iv) a valid voucher and a genuine newer 45-member snapshot that does
    /// not name the sender: the full certificate pass.
    ValidVoucherFullPass,
}

/// One flood against a fresh child box (its runtime at `child_workers`):
/// `workers` concurrent clients for `secs`, with a member's coordinator
/// service measured before and during, and at mid-flood the door's free
/// connection slots and what a legitimate machine's submission gets.
async fn flood_once(
    kind: Flood,
    workers: usize,
    secs: u64,
    max_conns: usize,
    child_workers: Option<usize>,
) {
    let mut child = Child_::spawn(max_conns, child_workers);
    let token = child.token();
    let body = match kind {
        Flood::Silent => vec![],
        Flood::PreVoucher => encode_request("not-a-voucher", &child.file("current")),
        Flood::ValidVoucherEpoch => encode_request(&token, &child.file("older")),
        Flood::ValidVoucherSignature => encode_request(&token, &child.file("bad-signature")),
        Flood::ValidVoucherFullPass => encode_request(&token, &child.file("big-unnamed")),
    };
    let authority = child.file("authority");
    let current = child.file("current");
    // Warm the path first, then a baseline as long as the flood's window.
    let baseline = service_probe(
        child.coord_addr,
        authority.clone(),
        current.clone(),
        3,
        secs.saturating_sub(2),
    )
    .join()
    .unwrap();
    // The legitimate machine: the member, submitting the current bytes
    // (answer: already current), from an endpoint that admits the door.
    let legit = IrohTransport::bind(
        secret(MEMBER_SEED),
        vec![b"x".to_vec()],
        iroh::RelayMode::Disabled,
        proxenos_ipc::AdmissionHook::with_view(Arc::new(proxenos_agora::door::AdmitAny)),
        true,
        None,
    )
    .await
    .unwrap()
    .0;
    let legit_body = encode_request(&token, &current);
    let (rss0, cpu0) = child.sample();

    let pool = client_pool(workers).await;
    let done = Arc::new(AtomicU64::new(0));
    let failed = Arc::new(AtomicU64::new(0));
    let stop = Instant::now() + Duration::from_secs(secs);
    let mut tasks = Vec::new();
    for client in pool {
        let (body, done, failed) = (body.clone(), done.clone(), failed.clone());
        let (door_id, door_addr) = (child.door_id, child.door_addr);
        tasks.push(tokio::spawn(async move {
            while Instant::now() < stop {
                match client
                    .dial(door_id, &[door_addr], proxenos_mesh::SUBMIT_ALPN)
                    .await
                {
                    Ok(conn) => {
                        let conn: Arc<dyn MeshConn> = Arc::from(conn);
                        match kind {
                            Flood::Silent => {
                                let _ = conn.closed().await;
                            }
                            _ => {
                                let _ = submit_on(conn, &body).await;
                            }
                        }
                        done.fetch_add(1, Ordering::Relaxed);
                    }
                    Err(_) => {
                        failed.fetch_add(1, Ordering::Relaxed);
                    }
                }
            }
        }));
    }
    let service = service_probe(
        child.coord_addr,
        authority.clone(),
        current.clone(),
        0,
        secs.saturating_sub(2),
    );
    let mut peak_rss = rss0;
    let started = Instant::now();
    let sampler_end = started + Duration::from_secs(secs);
    let mut mid = None;
    while Instant::now() < sampler_end {
        tokio::time::sleep(Duration::from_millis(500)).await;
        peak_rss = peak_rss.max(child.sample().0);
        if mid.is_none() && started.elapsed() >= Duration::from_secs(secs / 2) {
            let counts = child.command("counts", "COUNTS");
            let t = Instant::now();
            let reply = tokio::time::timeout(
                Duration::from_secs(15),
                submit(&legit, child.door_id, &[child.door_addr], &legit_body),
            )
            .await;
            mid = Some((counts, reply, t.elapsed()));
        }
    }
    let during = service.join().unwrap();
    for t in tasks {
        let _ = t.await;
    }
    let (rss1, cpu1) = child.sample();
    let counts = child.command("counts", "COUNTS");
    let n = done.load(Ordering::Relaxed);
    let label = format!(
        "{kind:?} x{workers} for {secs}s, bound {max_conns}, child workers {}",
        child_workers.map_or("default".to_string(), |n| n.to_string())
    );
    if let Some((counts, reply, took)) = mid {
        let slots = counts
            .split_whitespace()
            .find(|f| f.starts_with("permits_free="))
            .unwrap_or("?")
            .to_string();
        out(
            &format!("flood {label}: mid-flood free connection slots"),
            slots,
        );
        out(
            &format!("flood {label}: mid-flood legitimate submission (current bytes)"),
            format!("{reply:?} in {took:?}"),
        );
    }
    out(
        &format!("flood {label}: connections completed / dial failures"),
        format!("{n} / {}", failed.load(Ordering::Relaxed)),
    );
    out(
        &format!("flood {label}: child CPU"),
        format!(
            "{:.2} s over {secs} s = {:.0}% of one core; {:.0} us per completed connection",
            cpu1 - cpu0,
            (cpu1 - cpu0) / secs as f64 * 100.0,
            if n > 0 {
                (cpu1 - cpu0) * 1e6 / n as f64
            } else {
                0.0
            }
        ),
    );
    out(
        &format!("flood {label}: child RSS KiB before / peak / after"),
        format!("{rss0} / {peak_rss} / {rss1}"),
    );
    out(
        &format!("flood {label}: coordinator service baseline"),
        baseline,
    );
    out(
        &format!("flood {label}: coordinator service during"),
        during,
    );
    out(&format!("flood {label}: door counters"), counts);
    child.stop();
}

const FLOODS: [Flood; 5] = [
    Flood::Silent,
    Flood::PreVoucher,
    Flood::ValidVoucherEpoch,
    Flood::ValidVoucherSignature,
    Flood::ValidVoucherFullPass,
];

/// rate-1: what a flood of refused submissions costs the relay box (CPU,
/// memory, connection slots, the coordinator's own service while it runs),
/// by the refusal it floods, with the child's runtime at TWO workers (a small
/// relay box's shape; the host's other cores still serve the flooders).
#[tokio::test(flavor = "multi_thread", worker_threads = 8)]
#[ignore = "R2 measurement, run on demand"]
async fn refused_submission_flood_two_workers() {
    host_line();
    for kind in FLOODS {
        flood_once(kind, 64, 20, 16, Some(2)).await;
    }
    host_line();
}

/// [`refused_submission_flood_two_workers`] with the child's runtime at its
/// default (one worker per CPU), plus one flood past the transport's 64
/// in-flight handshakes.
#[tokio::test(flavor = "multi_thread", worker_threads = 8)]
#[ignore = "R2 measurement, run on demand"]
async fn refused_submission_flood_default_workers() {
    host_line();
    for kind in FLOODS {
        flood_once(kind, 64, 20, 16, None).await;
    }
    flood_once(Flood::PreVoucher, 128, 20, 16, None).await;
    host_line();
}

// ---- mem-1: the transport record and its growth -------------------------------

/// `n` fresh-key handshakes, each refused, against the child's current door.
async fn fresh_key_handshakes(child: &Child_, n: u64, salt: u64) {
    let body = encode_request("not-a-voucher", &[]);
    let counter = Arc::new(AtomicUsize::new(0));
    let mut tasks = Vec::new();
    // Key i of the batch is `key_from(salt + i)`, i from the shared counter:
    // the same salt gives the same set of ids, whichever worker takes which.
    for _ in 0..8 {
        let (counter, body) = (counter.clone(), body.clone());
        let (door_id, door_addr) = (child.door_id, child.door_addr);
        tasks.push(tokio::spawn(async move {
            loop {
                let i = counter.fetch_add(1, Ordering::Relaxed) as u64;
                if i >= n {
                    break;
                }
                let t = IrohTransport::bind(
                    key_from(salt + i),
                    vec![b"x".to_vec()],
                    iroh::RelayMode::Disabled,
                    proxenos_ipc::AdmissionHook::with_view(Arc::new(
                        proxenos_agora::door::AdmitAny,
                    )),
                    true,
                    None,
                )
                .await
                .unwrap()
                .0;
                if let Ok(conn) = t
                    .dial(door_id, &[door_addr], proxenos_mesh::SUBMIT_ALPN)
                    .await
                {
                    let _ = submit_on(Arc::from(conn), &body).await;
                }
                t.close().await;
            }
        }));
    }
    for t in tasks {
        let _ = t.await;
    }
}

/// mem-1: the child's RSS under fresh-key refused handshakes, in three
/// phases that separate retained state from allocator reuse: A grows a
/// fresh process; B repeats A after the transport's per-id records have
/// expired (flat B = A's memory was freed and reused; a slope like A's = it
/// is still held); B2 repeats B at once (C's control); C repeats after a
/// rebuild that drops every clone of the old endpoint.
#[tokio::test(flavor = "multi_thread", worker_threads = 8)]
#[ignore = "R2 measurement, run on demand"]
async fn transport_record_growth() {
    host_line();
    let mut child = Child_::spawn(16, None);
    let mut last = child.sample().0;
    out("child RSS KiB at start", last);
    let mut salt = 0u64;
    // B2 is C's control: the same schedule as C, with no rebuild before it.
    for (name, idle_before) in [("A", 0u64), ("B", 90), ("B2", 0), ("C", 0)] {
        if name == "C" {
            let rebuilt = child.command("rebuild", "REBUILT");
            out("rebuild in the child", &rebuilt);
            let addr = rebuilt.split(' ').nth(1).unwrap();
            child.door_addr = addr.parse().unwrap();
            tokio::time::sleep(Duration::from_secs(3)).await;
            let now = child.sample().0;
            out("child RSS KiB after the rebuild", now);
            last = now;
        }
        if idle_before > 0 {
            tokio::time::sleep(Duration::from_secs(idle_before)).await;
            let now = child.sample().0;
            out(
                &format!("child RSS KiB after {idle_before} s idle (records expired)"),
                now,
            );
            last = now;
        }
        for _ in 0..4 {
            salt += 1_000_000_000;
            fresh_key_handshakes(&child, 1000, salt).await;
            tokio::time::sleep(Duration::from_secs(2)).await;
            let now = child.sample().0;
            out(
                &format!(
                    "phase {name}: child RSS KiB after 1000 more fresh-key refused handshakes"
                ),
                format!(
                    "{now} ({:.0} bytes per handshake)",
                    (now as f64 - last as f64) * 1024.0 / 1000.0
                ),
            );
            last = now;
        }
    }
    out(
        "child counters (current generation)",
        child.command("counts", "COUNTS"),
    );
    child.stop();
}

/// Whether the door's transport still holds a record for each refused,
/// fresh id after the connection closed, and for how long (in-process,
/// `remote_info`).
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "R2 measurement, run on demand"]
async fn transport_record_retention_over_time() {
    let mut rig = Rig::start().await;
    let (door_t, _door) = rig.door(Form::OwnKey, Posture::default(), bounds()).await;
    let hints = door_t.bound_sockets();
    let body = encode_request("not-a-voucher", &[]);
    let mut ids = Vec::new();
    for i in 0..50u64 {
        let key = key_from(10_000 + i);
        ids.push(key.public());
        let t = IrohTransport::bind(
            key,
            vec![b"x".to_vec()],
            iroh::RelayMode::Disabled,
            proxenos_ipc::AdmissionHook::with_view(Arc::new(proxenos_agora::door::AdmitAny)),
            true,
            None,
        )
        .await
        .unwrap()
        .0;
        assert_eq!(
            submit(&t, door_t.local_id(), &hints, &body).await,
            the_refusal()
        );
        t.close().await;
    }
    let start = Instant::now();
    for at in [0u64, 10, 30, 60, 120, 240] {
        while start.elapsed() < Duration::from_secs(at) {
            tokio::time::sleep(Duration::from_millis(200)).await;
        }
        let mut held = 0;
        let mut sample = None;
        for id in &ids {
            if let Some(info) = door_t.remote_info(*id.as_bytes()).await {
                held += 1;
                sample.get_or_insert_with(|| format!("{:?}", info.addrs().collect::<Vec<_>>()));
            }
        }
        out(
            &format!("records held for 50 refused fresh ids, {at} s after the last"),
            format!("{held}/50; e.g. {}", sample.unwrap_or_default()),
        );
    }
    rig.stop().await;
}

// ---- mem-1: close and rebuild -------------------------------------------------

/// The close-and-rebuild candidate, on raw endpoints at a FIXED loopback
/// port: what closing does to a connection in flight; whether the port
/// rebinds while a clone of the old endpoint lives, and after every clone is
/// dropped; whether the new generation holds any old record.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "R2 measurement, run on demand"]
async fn close_and_rebuild_at_a_fixed_port() {
    let alpn = proxenos_mesh::SUBMIT_ALPN.to_vec();
    let build = |port: u16| {
        let alpn = alpn.clone();
        async move {
            iroh::Endpoint::builder(Minimal)
                .secret_key(secret(DOOR_SEED))
                .alpns(vec![alpn])
                .relay_mode(iroh::RelayMode::Disabled)
                .bind_addr((std::net::Ipv4Addr::LOCALHOST, port))
                .unwrap()
                .bind()
                .await
        }
    };
    let gen1 = build(0).await.expect("first bind");
    let port = gen1.bound_sockets()[0].port();
    out("fixed port chosen for the run", port);
    // A server task accepting and holding connections.
    let server = gen1.clone();
    let held = Arc::new(std::sync::Mutex::new(Vec::new()));
    let h = held.clone();
    let accept = tokio::spawn(async move {
        while let Some(incoming) = server.accept().await {
            if let Ok(conn) = incoming.await {
                h.lock().unwrap().push(conn);
            }
        }
    });
    // Fresh-key clients, each connecting once.
    let mut ids = Vec::new();
    let mut clients = Vec::new();
    for i in 0..20u64 {
        let key = key_from(20_000 + i);
        ids.push(key.public());
        let c = iroh::Endpoint::builder(Minimal)
            .secret_key(key)
            .relay_mode(iroh::RelayMode::Disabled)
            .bind_addr((std::net::Ipv4Addr::LOCALHOST, 0))
            .unwrap()
            .bind()
            .await
            .unwrap();
        let addr = iroh::EndpointAddr::new(secret(DOOR_SEED).public())
            .with_ip_addr(SocketAddr::from(([127, 0, 0, 1], port)));
        let conn = c.connect(addr, &alpn).await.expect("client connects");
        clients.push((c, conn));
    }
    tokio::time::sleep(Duration::from_millis(300)).await;
    let held_count = gen1.remote_info(ids[0]).await.is_some();
    out("gen1 holds a record for a connected client", held_count);

    // Close with connections in flight.
    let started = Instant::now();
    gen1.close().await;
    out(
        "gen1 close() took (20 connections in flight)",
        format!("{:?}", started.elapsed()),
    );
    let cause = tokio::time::timeout(Duration::from_secs(5), clients[0].1.closed()).await;
    out(
        "an in-flight client's view of the close",
        format!("{cause:?}"),
    );

    // Rebind while clones of gen1 (the accept task's, the held connections)
    // still live.
    let early = build(port).await;
    out(
        "rebind at the same port while gen1's clones live",
        match &early {
            Ok(_) => "ok".to_string(),
            Err(e) => format!("err: {e}"),
        },
    );
    drop(early);
    // Drop every clone: the accept task ended at close; the held connections
    // and our handle.
    let _ = accept.await;
    held.lock().unwrap().clear();
    drop(gen1);
    tokio::time::sleep(Duration::from_millis(200)).await;
    let gen2 = build(port).await;
    out(
        "rebind at the same port after every gen1 clone dropped",
        match &gen2 {
            Ok(_) => "ok".to_string(),
            Err(e) => format!("err: {e}"),
        },
    );
    if let Ok(gen2) = gen2 {
        let mut old = 0;
        for id in &ids {
            if gen2.remote_info(*id).await.is_some() {
                old += 1;
            }
        }
        out("gen2 records for gen1's 20 client ids", old);
        // A client of gen1 reconnects to gen2 at the same address.
        let (c, _) = &clients[1];
        let addr = iroh::EndpointAddr::new(secret(DOOR_SEED).public())
            .with_ip_addr(SocketAddr::from(([127, 0, 0, 1], port)));
        let server = gen2.clone();
        tokio::spawn(async move {
            if let Some(i) = server.accept().await {
                let _ = i.await;
            }
        });
        let again = tokio::time::timeout(Duration::from_secs(10), c.connect(addr, &alpn)).await;
        out(
            "a gen1 client reconnects to gen2 at the same address",
            match again {
                Ok(Ok(_)) => "ok".to_string(),
                Ok(Err(e)) => format!("err: {e}"),
                Err(_) => "timeout".to_string(),
            },
        );
        gen2.close().await;
    }
    for (c, _) in clients {
        c.close().await;
    }
}

/// mem-1, the persistence question: repeated cycles of 4000 refused
/// handshakes, each followed by 90 s idle (past the per-id records' expiry),
/// the child's RSS read after each idle. With FRESH ids every cycle, a
/// per-id residual shows as a rise of about (residual x 4000) per cycle.
/// With the SAME 4000 ids every cycle (the control), a rise cannot be kept
/// per id: a plateau there beside a rise with fresh ids means the state is
/// kept per id; a rise in both means it is not (address state, or the
/// allocator). Seven cycles take about 13 minutes, past nextest's 360 s cap
/// here: run the test binary directly (`<binary> <test name> --exact
/// --ignored --nocapture`).
async fn growth_cycles(same_ids: bool) {
    host_line();
    let child = Child_::spawn(16, None);
    out("child RSS KiB at start", child.sample().0);
    let mut salt = 5_000_000_000u64;
    let mut after_idle = Vec::new();
    let label = if same_ids { "same ids" } else { "fresh ids" };
    for cycle in 1..=7 {
        if !same_ids {
            salt += 1_000_000_000;
        }
        fresh_key_handshakes(&child, 4000, salt).await;
        let peak = child.sample().0;
        tokio::time::sleep(Duration::from_secs(90)).await;
        let idle = child.sample().0;
        after_idle.push(idle);
        out(
            &format!(
                "{label}, cycle {cycle}: child RSS KiB after 4000 handshakes / after 90 s idle"
            ),
            format!("{peak} / {idle}"),
        );
    }
    let rises: Vec<i64> = after_idle
        .windows(2)
        .map(|w| w[1] as i64 - w[0] as i64)
        .collect();
    out(
        &format!("{label}: rise in post-idle RSS KiB, cycle to cycle"),
        format!("{rises:?}"),
    );
    child.stop();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 8)]
#[ignore = "R2 measurement, run on demand (as the test binary: past nextest's cap)"]
async fn transport_record_growth_cycles() {
    growth_cycles(false).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 8)]
#[ignore = "R2 measurement, run on demand (as the test binary: past nextest's cap)"]
async fn transport_record_growth_cycles_same_ids() {
    growth_cycles(true).await;
}

// ---- R2b: rule 8's three measurements before the pick -------------------------
//
// The operator asked for these before picking a bound or the restart-cleared
// residual (join-ceremony PRD, rule 8). Each runs ~13 to 26 minutes, past
// nextest's cap: run the test binary directly, one at a time, inside the
// mac-dev lock (`<binary> door_measure::<name> --exact --ignored
// --nocapture`).

/// M1: does a rebuild of the door's endpoint free the residual? Seven cycles
/// of 4000 fresh-key refused handshakes; after each, 90 s idle (past the
/// per-id records' expiry) and an RSS read, THEN a rebuild that drops every
/// clone of the old endpoint and a second read. A post-rebuild reading that
/// still rises cycle to cycle means the rebuild does not free the residual.
/// #857's `transport_record_growth_cycles` (no rebuild) is the arm to run
/// beside it, in the same session.
#[tokio::test(flavor = "multi_thread", worker_threads = 8)]
#[ignore = "R2b measurement M1, run on demand (as the test binary: past nextest's cap)"]
async fn m1_growth_cycles_with_a_rebuild_each_cycle() {
    host_line();
    let mut child = Child_::spawn(16, None);
    out("M1 child RSS KiB at start", child.sample().0);
    let mut salt = 9_000_000_000u64;
    let mut after_idle = Vec::new();
    let mut after_rebuild = Vec::new();
    for cycle in 1..=7 {
        salt += 1_000_000_000;
        fresh_key_handshakes(&child, 4000, salt).await;
        let peak = child.sample().0;
        tokio::time::sleep(Duration::from_secs(90)).await;
        let idle = child.sample().0;
        let rebuilt = child.command("rebuild", "REBUILT");
        child.door_addr = rebuilt.split(' ').nth(1).unwrap().parse().unwrap();
        tokio::time::sleep(Duration::from_secs(3)).await;
        let rebuilt_rss = child.sample().0;
        after_idle.push(idle);
        after_rebuild.push(rebuilt_rss);
        out(
            &format!(
                "M1 cycle {cycle}: child RSS KiB after 4000 handshakes / after 90 s idle / 3 s after the rebuild"
            ),
            format!("{peak} / {idle} / {rebuilt_rss}; {rebuilt}"),
        );
    }
    let rises =
        |v: &[u64]| -> Vec<i64> { v.windows(2).map(|w| w[1] as i64 - w[0] as i64).collect() };
    out(
        "M1 rise in post-idle RSS KiB, cycle to cycle",
        format!("{:?}", rises(&after_idle)),
    );
    out(
        "M1 rise in post-rebuild RSS KiB, cycle to cycle",
        format!("{:?}", rises(&after_rebuild)),
    );
    host_line();
    child.stop();
}

/// One refused handshake from a raw client endpoint with a FRESH key, bound
/// at `port` on loopback (0 = an OS-chosen port each time). The endpoint is
/// closed and dropped before this returns, so a fixed port can be rebound by
/// the next call. Returns how many binds it needed (a fixed port can be
/// briefly busy).
async fn one_raw_refused(
    key: iroh::SecretKey,
    port: u16,
    door: (iroh::PublicKey, SocketAddr),
    body: &[u8],
) -> u32 {
    let mut tries = 0u32;
    let ep = loop {
        tries += 1;
        match iroh::Endpoint::builder(Minimal)
            .secret_key(key.clone())
            .relay_mode(iroh::RelayMode::Disabled)
            .bind_addr((std::net::Ipv4Addr::LOCALHOST, port))
            .unwrap()
            .bind()
            .await
        {
            Ok(ep) => break ep,
            Err(e) => {
                assert!(tries < 200, "client bind at port {port} kept failing: {e}");
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
        }
    };
    let addr = iroh::EndpointAddr::new(door.0).with_ip_addr(door.1);
    if let Ok(conn) = ep.connect(addr, proxenos_mesh::SUBMIT_ALPN).await {
        if let Ok((mut send, _recv)) = conn.open_bi().await {
            let _ = send.write_all(body).await;
            let _ = send.finish();
        }
        let _ = tokio::time::timeout(PATIENCE, conn.closed()).await;
    }
    ep.close().await;
    drop(ep);
    tries
}

/// M2: is the residual keyed by the client's address, or allocator growth?
/// Seven cycles of 4000 sequential refused handshakes, each with a FRESH key,
/// then 90 s idle and an RSS read, in two arms run one after the other
/// against fresh children: every handshake from ONE client address (the
/// same loopback IP and port), and every handshake from an OS-chosen port
/// (the comparison arm, the same sequential schedule). A residual that rises
/// in the fresh-port arm and stays flat in the one-address arm is keyed by
/// address; a rise in both is not.
#[tokio::test(flavor = "multi_thread", worker_threads = 8)]
#[ignore = "R2b measurement M2, run on demand (as the test binary: past nextest's cap)"]
async fn m2_one_client_address_control() {
    host_line();
    // Pick a fixed client port the OS says is free now.
    let fixed_port = std::net::UdpSocket::bind((std::net::Ipv4Addr::LOCALHOST, 0))
        .unwrap()
        .local_addr()
        .unwrap()
        .port();
    out("M2 fixed client port", fixed_port);
    let body = encode_request("not-a-voucher", &[]);
    for (arm, port) in [("one address", fixed_port), ("fresh ports", 0u16)] {
        let mut child = Child_::spawn(16, None);
        let door = (
            iroh::PublicKey::from_bytes(&child.door_id).unwrap(),
            child.door_addr,
        );
        out(
            &format!("M2 {arm}: child RSS KiB at start"),
            child.sample().0,
        );
        let mut salt = 20_000_000_000u64;
        let mut after_idle = Vec::new();
        for cycle in 1..=7 {
            salt += 1_000_000_000;
            let started = Instant::now();
            let mut rebinds = 0u32;
            for i in 0..4000u64 {
                rebinds += one_raw_refused(key_from(salt + i), port, door, &body).await - 1;
            }
            let took = started.elapsed();
            let peak = child.sample().0;
            tokio::time::sleep(Duration::from_secs(90)).await;
            let idle = child.sample().0;
            after_idle.push(idle);
            out(
                &format!(
                    "M2 {arm}, cycle {cycle}: child RSS KiB after 4000 handshakes / after 90 s idle"
                ),
                format!("{peak} / {idle}; handshakes took {took:?}; extra binds {rebinds}"),
            );
        }
        let rises: Vec<i64> = after_idle
            .windows(2)
            .map(|w| w[1] as i64 - w[0] as i64)
            .collect();
        out(
            &format!("M2 {arm}: rise in post-idle RSS KiB, cycle to cycle"),
            format!("{rises:?}"),
        );
        out(
            &format!("M2 {arm}: door counters"),
            child.command("counts", "COUNTS"),
        );
        child.stop();
    }
    host_line();
}

/// M3: does a flood's per-connection growth persist? A 120 s flood (64
/// workers, each its own key and port, reused per connection, as #857's
/// rate-1), then RSS read at the flood's end and 30, 60 and 90 s after it,
/// for the silent flood and the before-voucher refusal, each against a fresh
/// child.
#[tokio::test(flavor = "multi_thread", worker_threads = 8)]
#[ignore = "R2b measurement M3, run on demand (as the test binary: past nextest's cap)"]
async fn m3_long_flood_then_ninety_seconds() {
    host_line();
    for kind in [Flood::Silent, Flood::PreVoucher] {
        let mut child = Child_::spawn(16, None);
        let body = match kind {
            Flood::Silent => vec![],
            _ => encode_request("not-a-voucher", &child.file("current")),
        };
        tokio::time::sleep(Duration::from_secs(3)).await;
        let rss0 = child.sample().0;
        let pool = client_pool(64).await;
        let done = Arc::new(AtomicU64::new(0));
        let secs = 120u64;
        let stop = Instant::now() + Duration::from_secs(secs);
        let mut tasks = Vec::new();
        for client in pool {
            let (body, done) = (body.clone(), done.clone());
            let (door_id, door_addr) = (child.door_id, child.door_addr);
            tasks.push(tokio::spawn(async move {
                while Instant::now() < stop {
                    if let Ok(conn) = client
                        .dial(door_id, &[door_addr], proxenos_mesh::SUBMIT_ALPN)
                        .await
                    {
                        let conn: Arc<dyn MeshConn> = Arc::from(conn);
                        match kind {
                            Flood::Silent => {
                                let _ = conn.closed().await;
                            }
                            _ => {
                                let _ = submit_on(conn, &body).await;
                            }
                        }
                        done.fetch_add(1, Ordering::Relaxed);
                    }
                }
                client.close().await;
            }));
        }
        let mut peak = rss0;
        while Instant::now() < stop {
            tokio::time::sleep(Duration::from_secs(5)).await;
            peak = peak.max(child.sample().0);
        }
        for t in tasks {
            let _ = t.await;
        }
        let n = done.load(Ordering::Relaxed).max(1);
        let ended = Instant::now();
        let mut row = format!("before {rss0} / peak {peak}");
        for at in [0u64, 30, 60, 90] {
            while ended.elapsed() < Duration::from_secs(at) {
                tokio::time::sleep(Duration::from_millis(200)).await;
            }
            let rss = child.sample().0;
            row.push_str(&format!(
                " / +{at}s {rss} ({:.2} KiB per connection over before)",
                (rss as f64 - rss0 as f64) / n as f64
            ));
        }
        out(&format!("M3 {kind:?} x64 for {secs}s: child RSS KiB"), row);
        out(&format!("M3 {kind:?}: connections completed"), n);
        out(
            &format!("M3 {kind:?}: door counters"),
            child.command("counts", "COUNTS"),
        );
        child.stop();
    }
    host_line();
}

// ---- R2b: the Linux readers (the Linux leg, in a container) -------------------

mod linux {
    use super::out;
    use std::process::Command;

    fn read(path: &str) -> String {
        std::fs::read_to_string(path).unwrap_or_else(|e| panic!("read {path}: {e}"))
    }

    /// RSS in KiB (`VmRSS`) and CPU seconds (utime + stime over the clock
    /// tick), from `/proc/<pid>`.
    pub(super) fn sample_pid(pid: u32) -> (u64, f64) {
        let status = read(&format!("/proc/{pid}/status"));
        let rss = status
            .lines()
            .find_map(|l| l.strip_prefix("VmRSS:"))
            .and_then(|v| v.split_whitespace().next())
            .and_then(|v| v.parse().ok())
            .expect("VmRSS in /proc/<pid>/status");
        let stat = read(&format!("/proc/{pid}/stat"));
        // Fields after the parenthesised command name; utime and stime are
        // fields 14 and 15 of the whole line, 12 and 13 after the name.
        let after = &stat[stat.rfind(')').expect("stat comm") + 2..];
        let f: Vec<&str> = after.split_whitespace().collect();
        let ticks: f64 = f[11].parse::<f64>().unwrap() + f[12].parse::<f64>().unwrap();
        (rss, ticks / clock_ticks())
    }

    fn clock_ticks() -> f64 {
        let o = Command::new("getconf")
            .arg("CLK_TCK")
            .output()
            .expect("getconf");
        String::from_utf8_lossy(&o.stdout)
            .trim()
            .parse()
            .expect("CLK_TCK")
    }

    pub(super) fn host_line() {
        let uname = Command::new("uname").arg("-a").output().unwrap();
        let cpus = std::thread::available_parallelism().map_or(0, usize::from);
        let mem_max = std::fs::read_to_string("/sys/fs/cgroup/memory.max")
            .unwrap_or_else(|_| "unread".into());
        out(
            "host",
            format!(
                "{} | ncpu {cpus} | loadavg {} | cgroup memory.max {} | MemTotal {}",
                String::from_utf8_lossy(&uname.stdout).trim(),
                read("/proc/loadavg").trim(),
                mem_max.trim(),
                read("/proc/meminfo").lines().next().unwrap_or("").trim()
            ),
        );
    }
}

/// The RSS reader fires: a known allocation, every page touched, appears in
/// this process's own reading (the arbiter's ask for a new instrument; run
/// before the Linux leg's numbers count, and on the Mac for symmetry).
#[test]
#[ignore = "R2b instrument check, run on demand"]
fn rss_reader_sees_a_known_allocation() {
    host_line();
    let pid = std::process::id();
    let before = sample_pid(pid).0;
    const MIB: usize = 256;
    let mut held = vec![0u8; MIB << 20];
    for page in held.chunks_mut(4096) {
        page[0] = 1;
    }
    let after = sample_pid(pid).0;
    let seen_mib = (after as f64 - before as f64) / 1024.0;
    out(
        "RSS reader check: KiB before / after touching 256 MiB / MiB seen",
        format!("{before} / {after} / {seen_mib:.1}"),
    );
    assert!(
        (230.0..=290.0).contains(&seen_mib),
        "the reader saw {seen_mib:.1} MiB of a 256 MiB touched allocation"
    );
    std::hint::black_box(&held);
    drop(held);
}
