// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! The two-real-`proxd` ssh rig (gortyn/2.2 C7/C8, lifted verbatim in
//! gortyn/2.3 C3 so the baseline rigs can share it): the loopback-iroh pair,
//! the real `proxenos-ssh` subprocess driver, the stand-in sshds, the
//! opt-in live-OpenSSH helpers, and the both-ends audit read. Test bodies
//! live beside it in `ssh_e2e.rs` (`two_proxd`) and `baselines.rs`; this
//! module holds no tests.

use crate::common::{LiveDaemon, open_session, round_trip, state_tempdir};
use anyhow::{Context as _, Result, anyhow, bail, ensure};
use prost::Message as _;
use proxenos_audit::{AuditEntry, AuditLog, AuditQuery};
use proxenos_grants::binding::{SshAdmissionBindingV1, SshSigningBindingV1};
use proxenos_grants::{Binding, GrantClass, encode_binding};
use proxenos_mesh::{load_or_create_capability_key, load_or_create_transport_key};
use proxenos_mesh_cert::{
    CertPayload, GRANT_SET_PROFILE_V1, GRANT_SSH_ADMISSION_PROFILE_V1,
    GRANT_SSH_SIGNING_PROFILE_V1, GrantRecordPayload, MeshRoot,
};
use proxenos_proto::audit as audit_proto;
use proxenos_proto::ipc as proto;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};
use std::path::Path;
use std::process::Stdio;
use std::time::{Duration, Instant};
use tempfile::TempDir;
use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};

pub(super) const TARGET: &str = "00000000-0000-4000-8000-000000005ea7";
pub(super) const DIALER: &str = "00000000-0000-4000-8000-00000000bee2";
pub(super) const UNKNOWN: &str = "00000000-0000-4000-8000-0000000000ff";
pub(super) const HOST_KEY_ONE: &str = "ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIE2eHostKeyOne";
pub(super) const HOST_KEY_TWO: &str = "ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIE2eHostKeyTwo";
/// Every await's outer bound (the supervisor matrix's discipline).
pub(super) const PATIENCE: Duration = Duration::from_secs(30);
/// One client invocation's bound.
pub(super) const CLIENT_PATIENCE: Duration = Duration::from_secs(15);
/// Both daemons' `snapshot_poll_secs` — the ONE knob behind the grant-set
/// file poller AND the sweep tick (daemon `mesh.rs`); the G4 delivery
/// sample is bounded by it.
pub(super) const SNAPSHOT_POLL_SECS: u64 = 1;

pub(super) fn now_unix() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .expect("after the epoch")
        .as_secs()
}

/// The two-member snapshot over the LIVE endpoint ids (spike.rs's
/// fixture, wall-clock windows).
pub(super) fn snapshot_bytes(root: &MeshRoot, target_ep: [u8; 32], dialer_ep: [u8; 32]) -> Vec<u8> {
    snapshot_bytes_for(root, &[(target_ep, TARGET), (dialer_ep, DIALER)])
}

/// A snapshot at epoch 1 over `members` (`(endpoint id, device uuid)`), each
/// bound by a fresh dev_software cert — the pair rig's two seats, or the
/// armed G3 rig's one (gortyn/3.4: a seat names itself by SOLE binding, so
/// one member is exactly the shape a single armed daemon needs).
pub(super) fn snapshot_bytes_for(root: &MeshRoot, members: &[([u8; 32], &str)]) -> Vec<u8> {
    let key = || {
        let key = proxenos_mesh_cert::CapabilityKey::generate();
        key.public_bytes().to_vec()
    };
    let members: Vec<_> = members.iter().map(|(ep, dev)| (*ep, *dev, key())).collect();
    snapshot_bytes_with_keys(root, &members)
}

/// [`snapshot_bytes_for`] with each member's capability key.
pub(super) fn snapshot_bytes_with_keys(
    root: &MeshRoot,
    members: &[([u8; 32], &str, Vec<u8>)],
) -> Vec<u8> {
    snapshot_bytes_at(root, 1, members)
}

/// The same as list `epoch`.
pub(super) fn snapshot_bytes_at(
    root: &MeshRoot,
    epoch: u64,
    members: &[([u8; 32], &str, Vec<u8>)],
) -> Vec<u8> {
    let certs: Vec<_> = members
        .iter()
        .map(|(ep, dev, key)| {
            root.mint(CertPayload {
                format_version: 0,
                endpoint_id: ep.to_vec(),
                device_uuid: (*dev).to_owned(),
                role: String::new(),
                allowed_routes: vec![],
                chain_depth: 1,
                not_after_unix: now_unix() + 86_400,
                // Keyed: the keyless rule (coordinator-roles part 1) refuses a member
                // with an empty slot on every protocol but coordination.
                capability_pubkey: key.clone(),
                transport_key_kind: 0,
                not_before_unix: now_unix().saturating_sub(86_400),
                key_provenance: 0,
                issuer_key_sec1: vec![],
                user_id: String::new(),
            })
            .expect("mint cert")
        })
        .collect();
    root.sign_snapshot(epoch, &certs, &[])
        .expect("sign snapshot")
        .encode_to_vec()
}

/// A grant set at `seq` holding ONE uncounted `SshSigningV1` record for the
/// seat `TARGET`: self-requester, the one key `key_fingerprint`, `sshsig`
/// only under the `git` namespace — exactly what the armed G3 leg's
/// signatures need and nothing a userauth sign could match (gortyn/3.4).
pub(super) fn signing_grant_set_bytes(
    root: &MeshRoot,
    subject_user: &str,
    seq: u64,
    key_fingerprint: &str,
) -> Vec<u8> {
    let binding = encode_binding(&Binding::SshSigningV1(SshSigningBindingV1 {
        allow_self_requester: true,
        key_fingerprints: vec![key_fingerprint.to_owned()],
        kinds: vec!["sshsig".into()],
        sshsig_namespaces: vec!["git".into()],
        ..Default::default()
    }))
    .expect("fixture signing binding");
    let record = root
        .mint_grant_record(
            GRANT_SSH_SIGNING_PROFILE_V1,
            GrantRecordPayload {
                format_version: GRANT_SSH_SIGNING_PROFILE_V1.format_version(),
                grant_id: G3_SIGNING_GRANT_ID.to_owned(),
                subject_user: subject_user.to_owned(),
                seat_device_uuid: TARGET.into(),
                class: GRANT_SSH_SIGNING_PROFILE_V1.class(),
                binding,
                not_before_unix: now_unix() - 60,
                expires_at_unix: now_unix() + 3600,
                use_count: None,
                human_in_loop: false,
            },
        )
        .expect("mint signing record");
    root.sign_grant_set(
        GRANT_SET_PROFILE_V1,
        seq,
        now_unix(),
        None,
        None,
        vec![record],
    )
    .expect("sign set")
    .encode_to_vec()
}

/// The armed G3 rig's one signing grant — the `grant_id` its served rows
/// and `grant.allowed` rows must both name.
pub(super) const G3_SIGNING_GRANT_ID: &str = "g-e2e-g3-signing";

/// A grant set at `seq`: with the ONE uncounted `SshAdmissionV1 {
/// [DIALER] → "ssh" }` record for the target (subject = the target plane's
/// latched user), or EMPTY — the revocation by omission.
pub(super) fn grant_set_bytes(
    root: &MeshRoot,
    subject_user: &str,
    seq: u64,
    with_grant: bool,
) -> Vec<u8> {
    let binding = encode_binding(&Binding::SshAdmissionV1(SshAdmissionBindingV1 {
        dialer_device_uuids: vec![DIALER.into()],
        target_services: vec!["ssh".into()],
    }))
    .expect("fixture binding");
    let record = root
        .mint_grant_record(
            GRANT_SSH_ADMISSION_PROFILE_V1,
            GrantRecordPayload {
                format_version: GRANT_SSH_ADMISSION_PROFILE_V1.format_version(),
                grant_id: "g-e2e-ssh".to_owned(),
                subject_user: subject_user.to_owned(),
                seat_device_uuid: TARGET.into(),
                class: GrantClass::SshAdmission.discriminant(),
                binding,
                not_before_unix: now_unix() - 60,
                expires_at_unix: now_unix() + 3600,
                use_count: None,
                human_in_loop: false,
            },
        )
        .expect("mint record");
    root.sign_grant_set(
        GRANT_SET_PROFILE_V1,
        seq,
        now_unix(),
        None,
        None,
        if with_grant { vec![record] } else { vec![] },
    )
    .expect("sign set")
    .encode_to_vec()
}

/// The banner the banner-first stand-in writes on accept — what a real
/// sshd sends first, so a client's time-to-first-byte is dial-complete
/// plus one target→dialer leg, never gated on the client's own first write.
pub(super) const STUB_BANNER: &[u8] = b"SSH-2.0-stub\r\n";

/// The stand-in sshd: reads until the first `\n`, echoes what it read,
/// closes — so a client that writes one line sees its echo and then a
/// clean `closed{eof}`.
pub(super) async fn spawn_echo_then_close_sshd() -> Result<u16> {
    spawn_stub_sshd(b"").await
}

/// The banner-first stand-in (gortyn/2.3 C4): `STUB_BANNER` on accept,
/// then the echo-and-close above — the client sees the banner, its echo,
/// then `closed{eof}`.
pub(super) async fn spawn_banner_echo_close_sshd() -> Result<u16> {
    spawn_stub_sshd(STUB_BANNER).await
}

async fn spawn_stub_sshd(banner: &'static [u8]) -> Result<u16> {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .context("bind the stand-in sshd")?;
    let port = listener.local_addr()?.port();
    tokio::spawn(async move {
        while let Ok((mut sock, _)) = listener.accept().await {
            tokio::spawn(async move {
                if sock.write_all(banner).await.is_err() {
                    return;
                }
                let mut buf = Vec::new();
                let mut chunk = [0u8; 1024];
                loop {
                    match sock.read(&mut chunk).await {
                        Ok(0) | Err(_) => break,
                        Ok(n) => {
                            buf.extend_from_slice(&chunk[..n]);
                            if buf.contains(&b'\n') {
                                break;
                            }
                        }
                    }
                }
                let _ = sock.write_all(&buf).await;
                let _ = sock.shutdown().await;
            });
        }
    });
    Ok(port)
}

/// The held stand-in (gortyn/2.3 C6): echoes everything, never closes —
/// a session against it ends only when the TARGET tears it down (or the
/// client is killed): the "not a netcat" client keeps relaying after
/// stdin EOF.
pub(super) async fn spawn_echo_held_sshd() -> Result<u16> {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .context("bind the held stand-in sshd")?;
    let port = listener.local_addr()?.port();
    tokio::spawn(async move {
        while let Ok((mut sock, _)) = listener.accept().await {
            tokio::spawn(async move {
                let (mut r, mut w) = sock.split();
                let _ = tokio::io::copy(&mut r, &mut w).await;
            });
        }
    });
    Ok(port)
}

/// A `proxenos-ssh dial` still running: stdin OPEN (the session is held),
/// the pipes in the caller's hands. `kill_on_drop`.
pub(super) struct HeldClient {
    pub(super) child: tokio::process::Child,
    pub(super) stdin: tokio::process::ChildStdin,
    pub(super) stdout: tokio::process::ChildStdout,
    pub(super) stderr: tokio::process::ChildStderr,
}

pub(super) fn spawn_client_held(bin: &Path, state_dir: &Path, host: &str) -> Result<HeldClient> {
    let mut child = tokio::process::Command::new(bin)
        .arg("--state-dir")
        .arg(state_dir)
        // HOME is the dialer's state dir, which holds no `.ssh`: `dial` reads
        // `~/.ssh/config.d/proxenos` for its stale-include warning, and this
        // machine's own include must not add a line to a stderr assertion.
        .env("HOME", state_dir)
        .args(["dial", host])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true)
        .spawn()
        .context("spawn proxenos-ssh (held)")?;
    Ok(HeldClient {
        stdin: child.stdin.take().expect("piped stdin"),
        stdout: child.stdout.take().expect("piped stdout"),
        stderr: child.stderr.take().expect("piped stderr"),
        child,
    })
}

/// Write a measurement transcript iff `PROXENOS_SPIKE_EVIDENCE_DIR` is
/// set — the spike's collection seam (`grants/spike.rs` keeps its own
/// copy; the two test trees stay independent). The default run is silent.
pub(super) fn emit_evidence(name: &str, value: &serde_json::Value) {
    let Ok(dir) = std::env::var("PROXENOS_SPIKE_EVIDENCE_DIR") else {
        return;
    };
    let path = Path::new(&dir).join(name);
    match std::fs::write(&path, format!("{value:#}\n")) {
        Ok(()) => eprintln!("evidence: {}", path.display()),
        Err(e) => eprintln!("evidence write failed at {}: {e}", path.display()),
    }
}

pub(super) fn write_config(state_dir: &Path, body: &str) -> Result<()> {
    std::fs::write(state_dir.join("config.toml"), body)
        .with_context(|| format!("write {}", state_dir.join("config.toml").display()))
}

pub(super) async fn mesh_status(d: &mut LiveDaemon) -> Result<proto::QueryMeshStatusResponse> {
    let id = d.req_id();
    match round_trip(
        &mut d.conn,
        id,
        proto::client_frame::Body::QueryMeshStatus(proto::QueryMeshStatusRequest {}),
    )
    .await?
    {
        proto::server_frame::Body::QueryMeshStatus(r) => Ok(r),
        other => bail!("unexpected tag-98 answer: {other:?}"),
    }
}

/// Poll tag 98 until the seat has installed epoch 1 under its own uuid.
pub(super) async fn wait_installed(
    d: &mut LiveDaemon,
    own: &str,
) -> Result<proto::QueryMeshStatusResponse> {
    let deadline = Instant::now() + PATIENCE;
    loop {
        let s = mesh_status(d).await?;
        if s.enabled && s.installed_epoch == 1 && s.device_uuid == own {
            return Ok(s);
        }
        ensure!(
            Instant::now() < deadline,
            "seat {own} did not install epoch 1 within {PATIENCE:?}: {s:?}"
        );
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
}

/// The tag-99 polling cadence behind `wait_grant_seq` — the phase anchor's
/// resolution. The install is observed at most one of these late; against
/// the 1 s file poll the delivery baseline aligns to, 10 ms is 1 % of the
/// phase space (the 100 ms it replaced was 10 %, undisclosed).
pub(super) const GRANT_SEQ_POLL: Duration = Duration::from_millis(10);

/// A tag-99 observation of an installed seq, and how stale it can be.
#[derive(Clone, Copy, Debug)]
pub(super) struct GrantSeqObservation {
    /// When the poll that first saw `seq` returned.
    pub(super) observed: Instant,
    /// The install happened after the start of the previous query that did
    /// NOT see the seq and before this one returned: the anchor is LATE by
    /// at most this. For a first query that already sees the seq, the lower
    /// endpoint is captured immediately before the caller delivers the file.
    pub(super) uncertainty: Duration,
}

/// Poll tag 99 every `GRANT_SEQ_POLL` until the target's plane holds the set
/// at `seq`, returning the observation as a phase anchor for the file-poller
/// baseline together with its own resolution. `delivery_started` is captured
/// immediately before the file write, so it also bounds a first-query hit.
pub(super) async fn wait_grant_seq(
    d: &mut LiveDaemon,
    seq: u64,
    delivery_started: Instant,
) -> Result<GrantSeqObservation> {
    let deadline = Instant::now() + PATIENCE;
    let mut last_absent_before = delivery_started;
    loop {
        // The daemon samples installed_set after this request starts. If the
        // response is negative, using the request start (not response end) as
        // the next lower endpoint conservatively includes the whole RPC tail.
        let poll_started = Instant::now();
        let id = d.req_id();
        let body = round_trip(
            &mut d.conn,
            id,
            proto::client_frame::Body::QueryInstalledGrants(proto::QueryInstalledGrantsRequest {}),
        )
        .await?;
        let r = match body {
            proto::server_frame::Body::QueryInstalledGrants(r) => r,
            other => bail!("unexpected tag-99 answer: {other:?}"),
        };
        if r.installed_set.as_ref().is_some_and(|s| s.seq == seq) {
            let observed = Instant::now();
            return Ok(GrantSeqObservation {
                observed,
                uncertainty: observed.duration_since(last_absent_before),
            });
        }
        last_absent_before = poll_started;
        ensure!(
            Instant::now() < deadline,
            "the seq-{seq} grant set did not install within {PATIENCE:?}: {r:?}"
        );
        tokio::time::sleep(GRANT_SEQ_POLL).await;
    }
}

/// tag-98 `bound_addrs` as dial hints: a wildcard bind is reported as
/// bound (`0.0.0.0:P` / `[::]:P`); the same-host peer dials loopback.
pub(super) fn dial_hints(bound: &[String]) -> Vec<String> {
    bound
        .iter()
        .filter_map(|s| s.parse::<SocketAddr>().ok())
        .map(|mut a| {
            match a.ip() {
                IpAddr::V4(ip) if ip.is_unspecified() => a.set_ip(IpAddr::V4(Ipv4Addr::LOCALHOST)),
                IpAddr::V6(ip) if ip.is_unspecified() => a.set_ip(IpAddr::V6(Ipv6Addr::LOCALHOST)),
                _ => {}
            }
            a.to_string()
        })
        .collect()
}

pub(super) struct ClientRun {
    pub(super) code: i32,
    pub(super) stdout: String,
    pub(super) stderr: String,
}

/// One `proxenos-ssh --state-dir <dialer> <args>` with `stdin` written
/// then closed, bounded by `CLIENT_PATIENCE`.
pub(super) async fn run_client(
    bin: &Path,
    state_dir: &Path,
    args: &[&str],
    stdin: &[u8],
) -> Result<ClientRun> {
    let mut child = tokio::process::Command::new(bin)
        .arg("--state-dir")
        .arg(state_dir)
        // HOME is the dialer's state dir, which holds no `.ssh`: `dial` reads
        // `~/.ssh/config.d/proxenos` for its stale-include warning, and this
        // machine's own include must not add a line to a stderr assertion.
        .env("HOME", state_dir)
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true)
        .spawn()
        .context("spawn proxenos-ssh")?;
    let mut child_stdin = child.stdin.take().expect("piped stdin");
    let input = stdin.to_vec();
    let feed = tokio::spawn(async move {
        let _ = child_stdin.write_all(&input).await;
        drop(child_stdin);
    });
    let out = tokio::time::timeout(CLIENT_PATIENCE, child.wait_with_output())
        .await
        .map_err(|_| anyhow!("proxenos-ssh {args:?} did not exit within {CLIENT_PATIENCE:?}"))??;
    let _ = feed.await;
    Ok(ClientRun {
        code: out.status.code().unwrap_or(-1),
        stdout: String::from_utf8_lossy(&out.stdout).into_owned(),
        stderr: String::from_utf8_lossy(&out.stderr).into_owned(),
    })
}

pub(super) fn pin_key(pins: &str) -> Option<String> {
    pins.lines()
        .find(|l| l.starts_with(&format!("{TARGET}.mesh ")))
        .and_then(|l| l.split_once(' '))
        .map(|(_, key)| key.to_string())
}

/// The booted pair: target (serving, admitting DIALER at seq 1) and
/// dialer (static-hinted at the target's tag-98 bound socket), plus the
/// paths the lifecycle steps touch.
pub(super) struct Pair {
    pub(super) target: LiveDaemon,
    pub(super) dialer: LiveDaemon,
    pub(super) client: std::path::PathBuf,
    pub(super) dialer_state: std::path::PathBuf,
    pub(super) pin_path: std::path::PathBuf,
    pub(super) host_key_pub: std::path::PathBuf,
    pub(super) host: String,
    /// The target's grant-set file — the real poller's input (C6 writes
    /// later seqs to it).
    pub(super) grant_set_path: std::path::PathBuf,
    /// Tag-99 observation immediately after the seq-1 file poll installed
    /// (with its resolution); delivery sampling folds later setup modulo
    /// this cadence anchor.
    pub(super) grant_poll_anchor: GrantSeqObservation,
    /// The dev_software root that signed the snapshot and the seq-1 set;
    /// later sets must come from the same signer.
    pub(super) root: MeshRoot,
    /// The target plane's latched subject user (the seq-1 set's subject).
    pub(super) subject_user: String,
    // Held for their lifetimes: the shared root/snapshot dir.
    _shared: TempDir,
}

/// Rig order: keys → snapshot → target → open_session + GetIdentity
/// (the FIRST session latches the plane's subject user) → tag 98 until
/// installed (+ `bound_addrs`) → sign the seq-1 grant set → tag 99 →
/// dialer (static hints) → tag 98 until installed. `sshd_port` is the
/// target's splice destination; `host_key_pub_contents` is the served
/// `ssh_host_ed25519_key.pub`.
pub(super) async fn boot_pair(
    client: std::path::PathBuf,
    sshd_port: u16,
    host_key_pub_contents: &str,
) -> Result<Pair> {
    boot_pair_with(client, sshd_port, host_key_pub_contents, false).await
}

/// [`boot_pair`]. With `own_keys` the certificates name the capability keys that the two
/// seats hold, so that they can prove them and hand each other what they have.
pub(super) async fn boot_pair_with(
    client: std::path::PathBuf,
    sshd_port: u16,
    host_key_pub_contents: &str,
    own_keys: bool,
) -> Result<Pair> {
    let (target_parent, target_dir) = state_tempdir()?;
    let (dialer_parent, dialer_dir) = state_tempdir()?;
    let shared = TempDir::new()?;
    let target_ep =
        load_or_create_transport_key(&target_dir.path().join("mesh/transport.key"))?.endpoint_id();
    let dialer_ep =
        load_or_create_transport_key(&dialer_dir.path().join("mesh/transport.key"))?.endpoint_id();
    let root = MeshRoot::generate();
    let root_pub = shared.path().join("root-pub.sec1");
    let snapshot = shared.path().join("snapshot.bin");
    std::fs::write(&root_pub, root.root_public_sec1())?;
    let list = if own_keys {
        let key = |dir: &TempDir| -> Result<Vec<u8>> {
            let key = load_or_create_capability_key(&dir.path().join("mesh/capability.key"))?;
            Ok(key.public_bytes().to_vec())
        };
        let target = (target_ep, TARGET, key(&target_dir)?);
        let dialer = (dialer_ep, DIALER, key(&dialer_dir)?);
        snapshot_bytes_with_keys(&root, &[target, dialer])
    } else {
        snapshot_bytes(&root, target_ep, dialer_ep)
    };
    std::fs::write(&snapshot, list)?;

    let host_keys = shared.path().join("hostkeys");
    std::fs::create_dir_all(&host_keys)?;
    let host_key_pub = host_keys.join("ssh_host_ed25519_key.pub");
    std::fs::write(&host_key_pub, host_key_pub_contents)?;

    let shared_mesh = format!(
        "root_pub_path = {:?}\nsnapshot_path = {:?}\nsnapshot_poll_secs = {SNAPSHOT_POLL_SECS}\n\
         verifier_policy = \"allow-dev-software\"\nrelay_urls = []\nlan_discovery = false\n",
        root_pub, snapshot
    );
    write_config(
        target_dir.path(),
        &format!(
            "[mesh]\n{shared_mesh}serve_ssh = true\nssh_host_keys_dir = {:?}\nssh_target_port = {sshd_port}\n",
            host_keys
        ),
    )?;
    let mut target = LiveDaemon::spawn_prepared((target_parent, target_dir), &[]).await?;
    let session = open_session(&mut target).await?;
    let id = target.req_id();
    let identity = match round_trip(
        &mut target.conn,
        id,
        proto::client_frame::Body::GetIdentity(proto::GetIdentityRequest {}),
    )
    .await?
    {
        proto::server_frame::Body::GetIdentity(g) => g,
        other => bail!("unexpected GetIdentity answer: {other:?}"),
    };
    ensure!(identity.user_id == session.user_id);
    let target_status = wait_installed(&mut target, TARGET).await?;
    let hints = dial_hints(&target_status.bound_addrs);
    ensure!(
        !hints.is_empty(),
        "tag 98 carries the target's bound sockets (C5): {:?}",
        target_status.bound_addrs
    );

    let grant_set_path = target.state_dir.path().join("mesh/grant-set.bin");
    let grant_set = grant_set_bytes(&root, &session.user_id, 1, true);
    let grant_delivery_started = Instant::now();
    std::fs::write(&grant_set_path, grant_set)?;
    let grant_poll_anchor = wait_grant_seq(&mut target, 1, grant_delivery_started).await?;

    let hints_toml: Vec<String> = hints.iter().map(|h| format!("{h:?}")).collect();
    write_config(
        dialer_dir.path(),
        &format!(
            "[mesh]\n{shared_mesh}\n[[mesh.peers]]\nendpoint_id = \"{}\"\ndirect_hints = [{}]\n",
            proxenos_types::hex(&target_ep),
            hints_toml.join(", ")
        ),
    )?;
    let mut dialer = LiveDaemon::spawn_prepared((dialer_parent, dialer_dir), &[]).await?;
    open_session(&mut dialer).await?;
    wait_installed(&mut dialer, DIALER).await?;
    let dialer_state = dialer.state_dir.path().to_path_buf();
    Ok(Pair {
        target,
        dialer,
        client,
        pin_path: dialer_state.join("ssh").join("host-pins"),
        dialer_state,
        host_key_pub,
        host: format!("{TARGET}.mesh"),
        grant_set_path,
        grant_poll_anchor,
        root,
        subject_user: session.user_id,
        _shared: shared,
    })
}

/// Both ends' whole audit trails `(dialer, target)`, sequence-ascending,
/// after a graceful shutdown of both daemons.
pub(super) async fn audit_entries(pair: &mut Pair) -> Result<(Vec<AuditEntry>, Vec<AuditEntry>)> {
    let (_dialer_store, dialer_audit) = pair.dialer.shutdown_and_open_audit().await?;
    let (_target_store, target_audit) = pair.target.shutdown_and_open_audit().await?;
    let dialer = dialer_audit.query(AuditQuery::default()).await?;
    let target = target_audit.query(AuditQuery::default()).await?;
    Ok((dialer, target))
}

/// Both ends' `ssh.stream_closed` rows, decoded, after a graceful
/// shutdown of both daemons.
pub(super) async fn closed_rows(
    pair: &mut Pair,
) -> Result<(
    Vec<audit_proto::SshStreamClosedPayload>,
    Vec<audit_proto::CapabilityIssuedPayload>,
    Vec<audit_proto::SshStreamClosedPayload>,
)> {
    let (dialer_entries, target_entries) = audit_entries(pair).await?;
    let dialed = dialer_entries
        .iter()
        .filter(|e| e.event_kind == "ssh.stream_closed")
        .map(|e| audit_proto::SshStreamClosedPayload::decode(e.payload.as_slice()).unwrap())
        .collect();
    let issued = dialer_entries
        .iter()
        .filter(|e| e.event_kind == "capability.issued")
        .map(|e| audit_proto::CapabilityIssuedPayload::decode(e.payload.as_slice()).unwrap())
        .filter(|p| p.grant_kind == "ssh_dial")
        .collect();
    let served = target_entries
        .iter()
        .filter(|e| e.event_kind == "ssh.stream_closed")
        .map(|e| audit_proto::SshStreamClosedPayload::decode(e.payload.as_slice()).unwrap())
        .collect();
    Ok((dialed, issued, served))
}

// =====================================================================
// C8 — opt-in live: stock `ssh` + `scp` through the real ProxyCommand
// =====================================================================

pub(super) fn which(name: &str) -> Option<std::path::PathBuf> {
    std::env::var_os("PATH").and_then(|paths| {
        std::env::split_paths(&paths)
            .map(|d| d.join(name))
            .find(|p| p.is_file())
    })
}

/// `sshd` lives outside the user PATH on most hosts.
pub(super) fn sshd_path() -> Option<std::path::PathBuf> {
    [
        "/usr/sbin/sshd",
        "/usr/local/sbin/sshd",
        "/opt/homebrew/sbin/sshd",
    ]
    .iter()
    .map(std::path::PathBuf::from)
    .find(|p| p.is_file())
    .or_else(|| which("sshd"))
}

/// OpenSSH ≥ 9 `scp` speaks SFTP by default, so the stand-in sshd needs
/// a `Subsystem sftp` line; the binary's home varies by distro.
pub(super) fn sftp_server_path() -> Option<std::path::PathBuf> {
    [
        "/usr/libexec/sftp-server",
        "/usr/lib/openssh/sftp-server",
        "/usr/libexec/openssh/sftp-server",
        "/usr/lib/ssh/sftp-server",
    ]
    .iter()
    .map(std::path::PathBuf::from)
    .find(|p| p.is_file())
}

/// `Some(reason)` unless `PROXENOS_LIVE_SSH_TESTS` is set non-empty AND
/// the OpenSSH tools resolve (the `live_pty_skip_reason` idiom; never
/// `#[ignore]`).
pub(super) fn live_ssh_skip_reason() -> Option<String> {
    match std::env::var_os("PROXENOS_LIVE_SSH_TESTS") {
        Some(v) if !v.is_empty() => {}
        _ => return Some("PROXENOS_LIVE_SSH_TESTS not set (opt-in live ssh test)".into()),
    }
    for tool in ["ssh", "scp", "ssh-keygen"] {
        if which(tool).is_none() {
            return Some(format!("{tool} not on PATH"));
        }
    }
    if sshd_path().is_none() {
        return Some(
            "sshd not found (/usr/sbin, /usr/local/sbin, /opt/homebrew/sbin, PATH)".into(),
        );
    }
    None
}

pub(super) fn keygen(path: &Path) -> Result<()> {
    let output = std::process::Command::new("ssh-keygen")
        .args(["-q", "-t", "ed25519", "-N", ""])
        .arg("-f")
        .arg(path)
        .output()
        .context("ssh-keygen")?;
    ensure!(
        output.status.success(),
        "ssh-keygen failed for {}: {}",
        path.display(),
        String::from_utf8_lossy(&output.stderr).trim()
    );
    Ok(())
}

pub(super) fn free_port() -> Result<u16> {
    Ok(std::net::TcpListener::bind("127.0.0.1:0")?
        .local_addr()?
        .port())
}

/// A real, unprivileged OpenSSH `sshd` on loopback (the 2.2 C8 live rig,
/// lifted in 2.3 C8): throwaway host + client keys under `dir`,
/// `authorized_keys` = the client key, no PAM / passwords, an `sftp`
/// subsystem when the binary resolves. `extra_config` is appended to the
/// generated `sshd_config` verbatim (gortyn/4.4's certificate leg needs a
/// `TrustedUserCAKeys` line, and sshd reads its config once at start).
/// Killed on drop.
pub(super) struct LiveSshd {
    pub(super) port: u16,
    /// The served `ssh_host_ed25519_key.pub` contents (the pin material).
    pub(super) host_key_pub_contents: String,
    pub(super) client_key: std::path::PathBuf,
    pub(super) sftp_server: Option<std::path::PathBuf>,
    pub(super) log_path: std::path::PathBuf,
    child: tokio::process::Child,
}

impl LiveSshd {
    /// End it, so that a test can put a server of its own on the port that the
    /// rig's egress policy allows.
    #[cfg_attr(not(target_os = "linux"), allow(dead_code))]
    pub(super) async fn stop(&mut self) -> Result<()> {
        self.child.kill().await.context("stop the rig's sshd")
    }
}

pub(super) async fn spawn_live_sshd(dir: &Path, extra_config: &str) -> Result<LiveSshd> {
    spawn_live_sshd_on(dir, extra_config, std::net::Ipv4Addr::LOCALHOST).await
}

/// [`spawn_live_sshd`] listening on `listen`. The G1 rig's sshd is reached
/// THROUGH the egress proxy, which refuses a loopback upstream
/// (future/0158), so it listens on the host's non-loopback address
/// (`common::primary_dialable_ipv4`).
/// A non-loopback listener is reachable from the LAN for the test's length
/// (the #786 review's F9), so it admits only `$USER` connecting FROM `listen`
/// itself (`AllowUsers $USER@<listen>`): the proxy's host-side dial to this
/// host's own address arrives from that address, and a LAN peer is refused at
/// authentication even with the key. The port stays visible to a scan, and
/// sshd's pre-authentication code stays reachable.
pub(super) async fn spawn_live_sshd_on(
    dir: &Path,
    extra_config: &str,
    listen: std::net::Ipv4Addr,
) -> Result<LiveSshd> {
    let sshd = sshd_path().context("sshd not found (checked by the skip reason)")?;
    let host_key = dir.join("hostkey");
    let client_key = dir.join("clientkey");
    keygen(&host_key)?;
    keygen(&client_key)?;
    std::fs::copy(dir.join("clientkey.pub"), dir.join("authorized_keys"))?;
    let port = std::net::TcpListener::bind((listen, 0))?
        .local_addr()?
        .port();
    let mut sshd_config = format!(
        "Port {port}\nListenAddress {listen}\nHostKey {}\nAuthorizedKeysFile {}\n\
         PidFile none\nStrictModes no\nUsePAM no\nPasswordAuthentication no\n\
         KbdInteractiveAuthentication no\n",
        host_key.display(),
        dir.join("authorized_keys").display()
    );
    if !listen.is_loopback() {
        let user = std::env::var("USER").context("USER is unset")?;
        sshd_config.push_str(&format!("AllowUsers {user}@{listen}\n"));
    }
    let sftp_server = sftp_server_path();
    if let Some(sftp) = &sftp_server {
        sshd_config.push_str(&format!("Subsystem sftp {}\n", sftp.display()));
    }
    sshd_config.push_str(extra_config);
    let sshd_config_path = dir.join("sshd_config");
    std::fs::write(&sshd_config_path, &sshd_config)?;
    let log_path = dir.join("sshd.log");
    let sshd_log = std::fs::File::create(&log_path)?;
    let child = tokio::process::Command::new(&sshd)
        .args(["-D", "-e", "-f"])
        .arg(&sshd_config_path)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(sshd_log)
        .kill_on_drop(true)
        .spawn()
        .with_context(|| format!("spawn {}", sshd.display()))?;
    let deadline = Instant::now() + PATIENCE;
    while tokio::net::TcpStream::connect((listen, port))
        .await
        .is_err()
    {
        ensure!(
            Instant::now() < deadline,
            "sshd did not listen on {port} within {PATIENCE:?}"
        );
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    Ok(LiveSshd {
        port,
        host_key_pub_contents: std::fs::read_to_string(dir.join("hostkey.pub"))?,
        client_key,
        sftp_server,
        log_path,
        child,
    })
}

/// The include the REAL `proxenos-ssh enable` writes, never a hand copy
/// (a hand-copied block drifted three times in one PR): HOME is a
/// directory under `dir` (never the real one), so `enable` lands
/// `<home>/.ssh/config.d/proxenos`. `enable` is invoked with the dialer's
/// `--state-dir`, which it writes into both hook lines (gortyn/2.4 C2 —
/// what the 2.2 rig used to splice in by string rewrite), and that file
/// is what `-F` includes byte for byte. The caller's own lines —
/// identity, the throwaway known_hosts files, batch mode — live in the
/// `target` alias stanza; the include supplies the hooks and the host-key
/// policy. Returns the `-F` config path.
pub(super) async fn enable_derived_ssh_config(
    pair: &Pair,
    dir: &Path,
    client_key: &Path,
    user: &str,
) -> Result<std::path::PathBuf> {
    let home = dir.join("home");
    std::fs::create_dir_all(&home)?;
    let enable = tokio::time::timeout(
        PATIENCE,
        tokio::process::Command::new(&pair.client)
            .arg("--state-dir")
            .arg(&pair.dialer_state)
            .arg("enable")
            .env("HOME", &home)
            .stdin(Stdio::null())
            .output(),
    )
    .await
    .map_err(|_| anyhow!("proxenos-ssh enable did not exit within {PATIENCE:?}"))??;
    ensure!(
        enable.status.success(),
        "proxenos-ssh enable: {}",
        String::from_utf8_lossy(&enable.stderr)
    );
    let generated = std::fs::read_to_string(home.join(".ssh/config.d/proxenos"))?;
    // `enable` names the canonical executable and the dialer's state dir on
    // both hook lines, `%h` single-quoted after `--` (Unix) — that is the
    // contract this rig depends on.
    let exe = pair.client.canonicalize()?;
    for hook in ["dial", "known-hosts"] {
        let line = format!(
            "\"{}\" --state-dir \"{}\" {hook} -- '%h'",
            exe.display(),
            pair.dialer_state.display()
        );
        ensure!(
            generated.matches(&line).count() == 2,
            "both blocks carry the {hook} hook with the dialer's --state-dir: {generated}"
        );
    }
    ensure!(
        generated.lines().any(|l| l.starts_with("Match host \""))
            && generated
                .lines()
                .any(|l| l.starts_with("Match final host \"")),
        "the include keeps both Match blocks: {generated}"
    );
    let include = dir.join("proxenos-include");
    std::fs::write(&include, &generated)?;
    let config = dir.join("ssh_config");
    std::fs::write(
        &config,
        format!(
            "Include \"{}\"\n\
             Host target\n    HostName {host}\n    HostKeyAlias proxenos-e2e-alias\n\
             \x20   StrictHostKeyChecking yes\n    UserKnownHostsFile /dev/null\n\
             \x20   GlobalKnownHostsFile /dev/null\n    IdentitiesOnly yes\n\
             \x20   IdentityFile {key}\n    User {user}\n    BatchMode yes\n",
            include.display(),
            host = pair.host,
            key = client_key.display(),
        ),
    )?;
    Ok(config)
}

pub(super) struct SshRun {
    pub(super) args: Vec<String>,
    pub(super) code: i32,
    pub(super) stdout: Vec<u8>,
    pub(super) stderr: String,
}

/// One stock `ssh`/`scp` invocation with the isolated `-F` config.
pub(super) async fn run_openssh(
    tool: &str,
    config: &Path,
    args: &[&str],
    stdin: &[u8],
) -> Result<SshRun> {
    let mut child = tokio::process::Command::new(tool)
        .arg("-F")
        .arg(config)
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true)
        .spawn()
        .with_context(|| format!("spawn {tool}"))?;
    let mut child_stdin = child.stdin.take().expect("piped stdin");
    let input = stdin.to_vec();
    let feed = tokio::spawn(async move {
        let _ = child_stdin.write_all(&input).await;
        drop(child_stdin);
    });
    let out = tokio::time::timeout(PATIENCE, child.wait_with_output())
        .await
        .map_err(|_| anyhow!("{tool} {args:?} did not exit within {PATIENCE:?}"))??;
    let _ = feed.await;
    Ok(SshRun {
        args: args.iter().map(|s| s.to_string()).collect(),
        code: out.status.code().unwrap_or(-1),
        stdout: out.stdout,
        stderr: String::from_utf8_lossy(&out.stderr).into_owned(),
    })
}
