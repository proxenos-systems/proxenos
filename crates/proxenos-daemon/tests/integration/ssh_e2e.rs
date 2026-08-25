// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! The fleet-SSH doors (IPC tags 102–103, gortyn/2.2) against a REAL
//! `proxd`. The mesh-less case proves the production wiring the kernel
//! rig cannot: `main.rs` sets the pin store on EVERY daemon (tag 103
//! answers EMPTY, never `unavailable`) while the dial seam stays unset
//! without `[mesh]` (tag 102 answers `unavailable`). Runs identically in
//! the `--no-default-features` opt-out lane.

#![cfg(unix)]

use crate::common::{LiveDaemon, open_session, round_trip, serial_guard};
use anyhow::{Result, bail};
use proxenos_proto::ipc as proto;

const SEAT: &str = "6f2a1c3e-9b4d-4e8f-8a1b-2c3d4e5f6a7b";

#[tokio::test]
async fn ssh_doors_on_a_mesh_less_daemon_answer_empty_pins_and_unavailable_dial() -> Result<()> {
    let _serial = serial_guard().await;
    let mut d = LiveDaemon::spawn().await?;
    open_session(&mut d).await?;

    let id = d.req_id();
    let body = round_trip(
        &mut d.conn,
        id,
        proto::client_frame::Body::SshKnownHosts(proto::SshKnownHostsRequest {
            host: format!("{SEAT}.mesh"),
        }),
    )
    .await?;
    match body {
        proto::server_frame::Body::SshKnownHosts(r) => {
            assert!(r.lines.is_empty(), "an unpinned seat is an EMPTY answer");
        }
        proto::server_frame::Body::Error(e) => bail!(
            "tag 103 must answer on every daemon (the pin store is set at startup); got {}: {}",
            e.code,
            e.message
        ),
        other => bail!("unexpected body: {other:?}"),
    }

    let id = d.req_id();
    let body = round_trip(
        &mut d.conn,
        id,
        proto::client_frame::Body::SshDial(proto::SshDialRequest {
            target_device_uuid: SEAT.into(),
            target_service: String::new(),
            dial_capability_id: "not-consulted".into(),
        }),
    )
    .await?;
    match body {
        proto::server_frame::Body::Error(e) => {
            assert_eq!(e.code, "unavailable");
            assert!(e.message.contains("not configured"), "{}", e.message);
        }
        other => bail!("a mesh-less daemon must refuse the dial unavailable; got {other:?}"),
    }

    // Still in RPC mode: the session closes cleanly.
    let id = d.req_id();
    let body = round_trip(
        &mut d.conn,
        id,
        proto::client_frame::Body::Ping(proto::PingRequest {}),
    )
    .await?;
    assert!(matches!(body, proto::server_frame::Body::Ping(_)));
    Ok(())
}

/// gortyn/2.2 C7: two REAL `proxd` (a serving target and a dialing seat)
/// over real loopback iroh, driven by the REAL `proxenos-ssh` client as
/// a subprocess — the dial path, the relay, and the pin lifecycle proven
/// from OUTSIDE the daemon. Enforcement stays `off` on both (no
/// `[grants]`); admission is gated by the target's installed seq-1 grant
/// set regardless, which is the point.
#[cfg(feature = "mesh")]
mod two_proxd {
    use crate::common::{
        LiveDaemon, locate_proxenos_ssh_bin, open_session, round_trip, serial_guard,
    };
    use anyhow::{Context as _, Result, anyhow, bail, ensure};
    use prost::Message as _;
    use proxenos_audit::{AuditLog, AuditQuery};
    use proxenos_grants::binding::SshAdmissionBindingV1;
    use proxenos_grants::{Binding, GrantClass, encode_binding};
    use proxenos_mesh::load_or_create_transport_key;
    use proxenos_mesh_cert::{
        CertPayload, GRANT_SET_PROFILE_V1, GRANT_SSH_ADMISSION_PROFILE_V1, GrantRecordPayload,
        MeshRoot,
    };
    use proxenos_proto::audit as audit_proto;
    use proxenos_proto::ipc as proto;
    use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};
    use std::path::Path;
    use std::process::Stdio;
    use std::time::{Duration, Instant};
    use tempfile::TempDir;
    use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};

    const TARGET: &str = "00000000-0000-4000-8000-000000005ea7";
    const DIALER: &str = "00000000-0000-4000-8000-00000000bee2";
    const UNKNOWN: &str = "00000000-0000-4000-8000-0000000000ff";
    const HOST_KEY_ONE: &str = "ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIE2eHostKeyOne";
    const HOST_KEY_TWO: &str = "ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIE2eHostKeyTwo";
    /// Every await's outer bound (the supervisor matrix's discipline).
    const PATIENCE: Duration = Duration::from_secs(30);
    /// One client invocation's bound.
    const CLIENT_PATIENCE: Duration = Duration::from_secs(15);

    fn now_unix() -> u64 {
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .expect("after the epoch")
            .as_secs()
    }

    /// The two-member snapshot over the LIVE endpoint ids (spike.rs's
    /// fixture, wall-clock windows).
    fn snapshot_bytes(root: &MeshRoot, target_ep: [u8; 32], dialer_ep: [u8; 32]) -> Vec<u8> {
        let certs: Vec<_> = [(target_ep, TARGET), (dialer_ep, DIALER)]
            .iter()
            .map(|(ep, dev)| {
                root.mint(CertPayload {
                    format_version: 0,
                    endpoint_id: ep.to_vec(),
                    device_uuid: (*dev).to_owned(),
                    role: String::new(),
                    allowed_routes: vec![],
                    chain_depth: 1,
                    not_after_unix: now_unix() + 86_400,
                    capability_pubkey: vec![],
                    transport_key_kind: 0,
                    not_before_unix: now_unix().saturating_sub(86_400),
                    key_provenance: 0,
                    issuer_key_sec1: vec![],
                    user_id: String::new(),
                })
                .expect("mint cert")
            })
            .collect();
        root.sign_snapshot(1, &certs, &[])
            .expect("sign snapshot")
            .encode_to_vec()
    }

    /// The seq-1 grant set: ONE uncounted `SshAdmissionV1 { [DIALER] →
    /// "ssh" }` record for the target, subject = the target plane's latched
    /// user.
    fn grant_set_bytes(root: &MeshRoot, subject_user: &str) -> Vec<u8> {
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
            1,
            now_unix(),
            None,
            None,
            vec![record],
        )
        .expect("sign set")
        .encode_to_vec()
    }

    /// The stand-in sshd: reads until the first `\n`, echoes what it read,
    /// closes — so a client that writes one line sees its echo and then a
    /// clean `closed{eof}`.
    async fn spawn_echo_then_close_sshd() -> Result<u16> {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .context("bind the stand-in sshd")?;
        let port = listener.local_addr()?.port();
        tokio::spawn(async move {
            while let Ok((mut sock, _)) = listener.accept().await {
                tokio::spawn(async move {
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

    fn write_config(state_dir: &Path, body: &str) -> Result<()> {
        std::fs::write(state_dir.join("config.toml"), body)
            .with_context(|| format!("write {}", state_dir.join("config.toml").display()))
    }

    async fn mesh_status(d: &mut LiveDaemon) -> Result<proto::QueryMeshStatusResponse> {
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
    async fn wait_installed(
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

    /// Poll tag 99 until the target's plane holds the seq-1 set.
    async fn wait_grant_seq_1(d: &mut LiveDaemon) -> Result<()> {
        let deadline = Instant::now() + PATIENCE;
        loop {
            let id = d.req_id();
            let body = round_trip(
                &mut d.conn,
                id,
                proto::client_frame::Body::QueryInstalledGrants(
                    proto::QueryInstalledGrantsRequest {},
                ),
            )
            .await?;
            let r = match body {
                proto::server_frame::Body::QueryInstalledGrants(r) => r,
                other => bail!("unexpected tag-99 answer: {other:?}"),
            };
            if r.installed_set.as_ref().is_some_and(|s| s.seq == 1) {
                return Ok(());
            }
            ensure!(
                Instant::now() < deadline,
                "the seq-1 grant set did not install within {PATIENCE:?}: {r:?}"
            );
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
    }

    /// tag-98 `bound_addrs` as dial hints: a wildcard bind is reported as
    /// bound (`0.0.0.0:P` / `[::]:P`); the same-host peer dials loopback.
    fn dial_hints(bound: &[String]) -> Vec<String> {
        bound
            .iter()
            .filter_map(|s| s.parse::<SocketAddr>().ok())
            .map(|mut a| {
                match a.ip() {
                    IpAddr::V4(ip) if ip.is_unspecified() => {
                        a.set_ip(IpAddr::V4(Ipv4Addr::LOCALHOST))
                    }
                    IpAddr::V6(ip) if ip.is_unspecified() => {
                        a.set_ip(IpAddr::V6(Ipv6Addr::LOCALHOST))
                    }
                    _ => {}
                }
                a.to_string()
            })
            .collect()
    }

    struct ClientRun {
        code: i32,
        stdout: String,
        stderr: String,
    }

    /// One `proxenos-ssh --state-dir <dialer> <args>` with `stdin` written
    /// then closed, bounded by `CLIENT_PATIENCE`.
    async fn run_client(
        bin: &Path,
        state_dir: &Path,
        args: &[&str],
        stdin: &[u8],
    ) -> Result<ClientRun> {
        let mut child = tokio::process::Command::new(bin)
            .arg("--state-dir")
            .arg(state_dir)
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
            .map_err(|_| {
                anyhow!("proxenos-ssh {args:?} did not exit within {CLIENT_PATIENCE:?}")
            })??;
        let _ = feed.await;
        Ok(ClientRun {
            code: out.status.code().unwrap_or(-1),
            stdout: String::from_utf8_lossy(&out.stdout).into_owned(),
            stderr: String::from_utf8_lossy(&out.stderr).into_owned(),
        })
    }

    fn pin_key(pins: &str) -> Option<String> {
        pins.lines()
            .find(|l| l.starts_with(&format!("{TARGET}.mesh ")))
            .and_then(|l| l.split_once(' '))
            .map(|(_, key)| key.to_string())
    }

    /// The booted pair: target (serving, admitting DIALER at seq 1) and
    /// dialer (static-hinted at the target's tag-98 bound socket), plus the
    /// paths the lifecycle steps touch.
    struct Pair {
        target: LiveDaemon,
        dialer: LiveDaemon,
        client: std::path::PathBuf,
        dialer_state: std::path::PathBuf,
        pin_path: std::path::PathBuf,
        host_key_pub: std::path::PathBuf,
        host: String,
        // Held for their lifetimes: the shared root/snapshot dir.
        _shared: TempDir,
    }

    /// Rig order: keys → snapshot → target → open_session + GetIdentity
    /// (the FIRST session latches the plane's subject user) → tag 98 until
    /// installed (+ `bound_addrs`) → sign the seq-1 grant set → tag 99 →
    /// dialer (static hints) → tag 98 until installed. `sshd_port` is the
    /// target's splice destination; `host_key_pub_contents` is the served
    /// `ssh_host_ed25519_key.pub`.
    async fn boot_pair(
        client: std::path::PathBuf,
        sshd_port: u16,
        host_key_pub_contents: &str,
    ) -> Result<Pair> {
        let target_dir = TempDir::new()?;
        let dialer_dir = TempDir::new()?;
        let shared = TempDir::new()?;
        let target_ep =
            load_or_create_transport_key(&target_dir.path().join("mesh/transport.key"))?
                .endpoint_id();
        let dialer_ep =
            load_or_create_transport_key(&dialer_dir.path().join("mesh/transport.key"))?
                .endpoint_id();
        let root = MeshRoot::generate();
        let root_pub = shared.path().join("root-pub.sec1");
        let snapshot = shared.path().join("snapshot.bin");
        std::fs::write(&root_pub, root.root_public_sec1())?;
        std::fs::write(&snapshot, snapshot_bytes(&root, target_ep, dialer_ep))?;

        let host_keys = shared.path().join("hostkeys");
        std::fs::create_dir_all(&host_keys)?;
        let host_key_pub = host_keys.join("ssh_host_ed25519_key.pub");
        std::fs::write(&host_key_pub, host_key_pub_contents)?;

        let shared_mesh = format!(
            "root_pub_path = {:?}\nsnapshot_path = {:?}\nsnapshot_poll_secs = 1\n\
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
        let mut target = LiveDaemon::spawn_prepared(target_dir, &[]).await?;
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

        std::fs::write(
            target.state_dir.path().join("mesh/grant-set.bin"),
            grant_set_bytes(&root, &session.user_id),
        )?;
        wait_grant_seq_1(&mut target).await?;

        let hints_toml: Vec<String> = hints.iter().map(|h| format!("{h:?}")).collect();
        write_config(
            dialer_dir.path(),
            &format!(
                "[mesh]\n{shared_mesh}\n[[mesh.peers]]\nendpoint_id = \"{}\"\ndirect_hints = [{}]\n",
                proxenos_types::hex(&target_ep),
                hints_toml.join(", ")
            ),
        )?;
        let mut dialer = LiveDaemon::spawn_prepared(dialer_dir, &[]).await?;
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
            _shared: shared,
        })
    }

    /// Both ends' `ssh.stream_closed` rows, decoded, after a graceful
    /// shutdown of both daemons.
    async fn closed_rows(
        pair: &mut Pair,
    ) -> Result<(
        Vec<audit_proto::SshStreamClosedPayload>,
        Vec<audit_proto::CapabilityIssuedPayload>,
        Vec<audit_proto::SshStreamClosedPayload>,
    )> {
        let (_dialer_store, dialer_audit) = pair.dialer.shutdown_and_open_audit().await?;
        let (_target_store, target_audit) = pair.target.shutdown_and_open_audit().await?;
        let dialer_entries = dialer_audit.query(AuditQuery::default()).await?;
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
        let served = target_audit
            .query(AuditQuery::default())
            .await?
            .iter()
            .filter(|e| e.event_kind == "ssh.stream_closed")
            .map(|e| audit_proto::SshStreamClosedPayload::decode(e.payload.as_slice()).unwrap())
            .collect();
        Ok((dialed, issued, served))
    }

    #[tokio::test]
    async fn two_proxd_dial_pin_lifecycle_through_real_client() -> Result<()> {
        let _serial = serial_guard().await;
        let Some(client) = locate_proxenos_ssh_bin() else {
            eprintln!("skip: proxenos-ssh is not built beside proxd (narrow -p run)");
            return Ok(());
        };
        let sshd_port = spawn_echo_then_close_sshd().await?;
        let mut pair =
            boot_pair(client, sshd_port, &format!("{HOST_KEY_ONE} root@target\n")).await?;
        let (client, dialer_state, pin_path, host) = (
            pair.client.clone(),
            pair.dialer_state.clone(),
            pair.pin_path.clone(),
            pair.host.clone(),
        );

        // (1) First dial: echo round-trip, clean close, first-connect pin.
        let run = run_client(&client, &dialer_state, &["dial", &host], b"hello\n").await?;
        ensure!(
            run.code == 0,
            "first dial: code {} stderr {:?}",
            run.code,
            run.stderr
        );
        ensure!(run.stdout == "hello\n", "echo: {:?}", run.stdout);
        let pins =
            std::fs::read_to_string(&pin_path).context("the pin file after the first dial")?;
        ensure!(
            pins.lines().any(|l| l == format!("{host} {HOST_KEY_ONE}")),
            "first-connect pin `<uuid>.mesh <type> <b64>`: {pins:?}"
        );

        // (2) Second dial: same pin, byte-identical file.
        let run = run_client(&client, &dialer_state, &["dial", &host], b"hello\n").await?;
        ensure!(run.code == 0, "second dial: {:?}", run.stderr);
        ensure!(
            std::fs::read_to_string(&pin_path)? == pins,
            "a matching pin is not rewritten"
        );

        // (3) Rotate the target's host key (read per accept — no restart):
        // the dial is admitted target-side, then REFUSED dialer-side
        // pre-splice, naming the seat and the pin file.
        std::fs::write(&pair.host_key_pub, format!("{HOST_KEY_TWO} root@target\n"))?;
        let run = run_client(&client, &dialer_state, &["dial", &host], b"hello\n").await?;
        ensure!(
            run.code == 255,
            "mismatch: code {} stdout {:?}",
            run.code,
            run.stdout
        );
        ensure!(
            run.stdout.is_empty(),
            "no bytes cross on a mismatch: {:?}",
            run.stdout
        );
        for needle in ["permission_denied", TARGET, &pin_path.display().to_string()] {
            ensure!(
                run.stderr.contains(needle),
                "mismatch stderr lacks {needle:?}: {:?}",
                run.stderr
            );
        }
        ensure!(
            run.stderr.lines().count() == 1,
            "ONE stderr line: {:?}",
            run.stderr
        );
        ensure!(pin_key(&std::fs::read_to_string(&pin_path)?).as_deref() == Some(HOST_KEY_ONE));

        // (4) The remedy: remove the pin → the next dial re-pins the NEW key.
        std::fs::remove_file(&pin_path)?;
        let run = run_client(&client, &dialer_state, &["dial", &host], b"hello\n").await?;
        ensure!(run.code == 0, "re-pin dial: {:?}", run.stderr);
        ensure!(run.stdout == "hello\n");
        ensure!(pin_key(&std::fs::read_to_string(&pin_path)?).as_deref() == Some(HOST_KEY_TWO));

        // (5) known-hosts: the invocation-local wildcard works for both
        // accepted input forms. The hook takes `%h` (always the resolved
        // `<uuid>.mesh`) because `%H` is the lookup key — a HostKeyAlias or
        // `[host]:port` — the client cannot map to a uuid, so strict checking
        // failed; `*` is safe because OpenSSH feeds this stdout only into the
        // in-memory key list for the host being verified (and exec's the
        // hook directly — no shell is involved).
        let run = run_client(&client, &dialer_state, &["known-hosts", &host], b"").await?;
        ensure!(run.code == 0, "{:?}", run.stderr);
        ensure!(
            run.stdout == format!("* {HOST_KEY_TWO}\n"),
            "{:?}",
            run.stdout
        );
        let bracketed = format!("[{host}]:2222");
        let run = run_client(&client, &dialer_state, &["known-hosts", &bracketed], b"").await?;
        ensure!(run.code == 0, "{:?}", run.stderr);
        ensure!(
            run.stdout == format!("* {HOST_KEY_TWO}\n"),
            "{:?}",
            run.stdout
        );

        // (6) An unknown seat refuses not_found; a dead state dir is 255.
        let run = run_client(
            &client,
            &dialer_state,
            &["dial", &format!("{UNKNOWN}.mesh")],
            b"",
        )
        .await?;
        ensure!(
            run.code == 255 && run.stderr.contains("not_found"),
            "{:?}",
            run.stderr
        );
        let empty = TempDir::new()?;
        let run = run_client(&client, empty.path(), &["dial", &host], b"").await?;
        ensure!(
            run.code == 255 && run.stderr.starts_with("proxenos-ssh: "),
            "{:?}",
            run.stderr
        );

        // (7) The audit trails on BOTH ends.
        let (dialed, issued, served) = closed_rows(&mut pair).await?;
        ensure!(dialed.iter().all(|p| p.direction == "dialed"), "{dialed:?}");
        ensure!(
            dialed.len() >= 3,
            "three successful dials + the mismatch: {dialed:?}"
        );
        let clean: Vec<_> = dialed
            .iter()
            .filter(|p| p.bytes_up == 6 && p.bytes_down == 6)
            .collect();
        ensure!(
            clean.len() == 3,
            "hello\\n both ways on the three OK dials: {dialed:?}"
        );
        ensure!(clean.iter().all(|p| p.peer_device_uuid == TARGET));
        ensure!(
            issued.len() == 5,
            "one SshDial mint per client dial that reached the daemon (4 to the target + the unknown seat): {issued:?}"
        );
        ensure!(
            issued
                .iter()
                .all(|p| p.label == "proxenos-ssh dial" && p.binding == "session")
        );
        ensure!(
            served
                .iter()
                .all(|p| p.direction == "served" && p.peer_device_uuid == DIALER),
            "{served:?}"
        );
        ensure!(served.len() >= 3, "{served:?}");
        ensure!(
            served
                .iter()
                .filter(|p| p.bytes_up == 6 && p.bytes_down == 6)
                .count()
                == 3,
            "{served:?}"
        );
        Ok(())
    }

    // =====================================================================
    // C8 — opt-in live: stock `ssh` + `scp` through the real ProxyCommand
    // =====================================================================

    fn which(name: &str) -> Option<std::path::PathBuf> {
        std::env::var_os("PATH").and_then(|paths| {
            std::env::split_paths(&paths)
                .map(|d| d.join(name))
                .find(|p| p.is_file())
        })
    }

    /// `sshd` lives outside the user PATH on most hosts.
    fn sshd_path() -> Option<std::path::PathBuf> {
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
    fn sftp_server_path() -> Option<std::path::PathBuf> {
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
    fn live_ssh_skip_reason() -> Option<String> {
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

    fn keygen(path: &Path) -> Result<()> {
        let status = std::process::Command::new("ssh-keygen")
            .args(["-q", "-t", "ed25519", "-N", ""])
            .arg("-f")
            .arg(path)
            .status()
            .context("ssh-keygen")?;
        ensure!(status.success(), "ssh-keygen failed for {}", path.display());
        Ok(())
    }

    fn free_port() -> Result<u16> {
        Ok(std::net::TcpListener::bind("127.0.0.1:0")?
            .local_addr()?
            .port())
    }

    struct SshRun {
        args: Vec<String>,
        code: i32,
        stdout: Vec<u8>,
        stderr: String,
    }

    /// One stock `ssh`/`scp` invocation with the isolated `-F` config.
    async fn run_openssh(tool: &str, config: &Path, args: &[&str], stdin: &[u8]) -> Result<SshRun> {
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

    /// The live proof: what C7's echo stand-in cannot show — OpenSSH accepts
    /// the include the REAL `proxenos-ssh enable` writes (global Include
    /// before a later alias, the dialer's `--state-dir` spliced into both
    /// hook lines), wildcard `KnownHostsCommand` output satisfies
    /// `StrictHostKeyChecking yes` for a `HostKeyAlias` and a non-default
    /// port, and the splice is transparent under KEX, a 1 MiB `cat >`, and
    /// scp flow control. A transcript is written when
    /// `PROXENOS_LIVE_SSH_TRANSCRIPT_DIR` is set (the spike's evidence-dir
    /// idiom).
    #[tokio::test]
    async fn live_ssh_and_scp_through_the_real_proxy_command() -> Result<()> {
        let _serial = serial_guard().await;
        if let Some(reason) = live_ssh_skip_reason() {
            eprintln!("skip: {reason}");
            return Ok(());
        }
        let Some(client) = locate_proxenos_ssh_bin() else {
            eprintln!("skip: proxenos-ssh is not built beside proxd (narrow -p run)");
            return Ok(());
        };
        let sshd = sshd_path().expect("checked by the skip reason");
        let user = std::env::var("USER").context("USER is unset")?;

        // ---- A real, unprivileged sshd on loopback ----
        let live = TempDir::new()?;
        let host_key = live.path().join("hostkey");
        let client_key = live.path().join("clientkey");
        keygen(&host_key)?;
        keygen(&client_key)?;
        std::fs::copy(
            live.path().join("clientkey.pub"),
            live.path().join("authorized_keys"),
        )?;
        let sshd_port = free_port()?;
        let mut sshd_config = format!(
            "Port {sshd_port}\nListenAddress 127.0.0.1\nHostKey {}\nAuthorizedKeysFile {}\n\
             PidFile none\nStrictModes no\nUsePAM no\nPasswordAuthentication no\n\
             KbdInteractiveAuthentication no\n",
            host_key.display(),
            live.path().join("authorized_keys").display()
        );
        let sftp_server = sftp_server_path();
        if let Some(sftp) = &sftp_server {
            sshd_config.push_str(&format!("Subsystem sftp {}\n", sftp.display()));
        }
        let sshd_config_path = live.path().join("sshd_config");
        std::fs::write(&sshd_config_path, &sshd_config)?;
        let sshd_log = std::fs::File::create(live.path().join("sshd.log"))?;
        let _sshd = tokio::process::Command::new(&sshd)
            .args(["-D", "-e", "-f"])
            .arg(&sshd_config_path)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(sshd_log)
            .kill_on_drop(true)
            .spawn()
            .with_context(|| format!("spawn {}", sshd.display()))?;
        let deadline = Instant::now() + PATIENCE;
        while tokio::net::TcpStream::connect(("127.0.0.1", sshd_port))
            .await
            .is_err()
        {
            ensure!(
                Instant::now() < deadline,
                "sshd did not listen on {sshd_port} within {PATIENCE:?}"
            );
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
        let host_key_pub_contents = std::fs::read_to_string(live.path().join("hostkey.pub"))?;

        // ---- The pair, splicing to that sshd and serving its real .pub ----
        let mut pair = boot_pair(client, sshd_port, &host_key_pub_contents).await?;

        // ---- The include the REAL `enable` writes, never a hand copy ----
        // A hand-copied block drifted three times in one PR. HOME is a
        // directory under the test's temp dir (never the real one), so
        // `enable` lands `<home>/.ssh/config.d/proxenos`; the ONE rewrite is
        // the dialer's `--state-dir`, inserted after the quoted executable on
        // both hook lines, and that result is what `-F` includes.
        let home = live.path().join("home");
        std::fs::create_dir_all(&home)?;
        let enable = tokio::time::timeout(
            PATIENCE,
            tokio::process::Command::new(&pair.client)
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
        // `enable` names the canonical executable; the rewrite must too.
        let exe = pair.client.canonicalize()?;
        let mut rewritten = generated.clone();
        for hook in ["dial", "known-hosts"] {
            let from = format!("\"{}\" {hook} ", exe.display());
            let to = format!(
                "\"{}\" --state-dir \"{}\" {hook} ",
                exe.display(),
                pair.dialer_state.display()
            );
            ensure!(
                generated.matches(&from).count() == 2,
                "both blocks carry the {hook} hook: {generated}"
            );
            rewritten = rewritten.replace(&from, &to);
        }
        ensure!(
            rewritten.lines().any(|l| l.starts_with("Match host \""))
                && rewritten
                    .lines()
                    .any(|l| l.starts_with("Match final host \"")),
            "the rewritten include keeps both Match blocks: {rewritten}"
        );
        let include = live.path().join("proxenos-include");
        std::fs::write(&include, &rewritten)?;
        // The test's own lines — identity, the throwaway known_hosts files,
        // batch mode — live in the alias stanza; the include supplies the
        // hooks and the host-key policy.
        let config = live.path().join("ssh_config");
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

        let mut runs: Vec<SshRun> = Vec::new();
        // ssh target true — the first connect pins the real host key.
        let run = run_openssh("ssh", &config, &["target", "true"], b"").await?;
        ensure!(run.code == 0, "ssh target true: {}", run.stderr);
        let pins = std::fs::read_to_string(&pair.pin_path)?;
        let expected_pin = host_key_pub_contents
            .split_whitespace()
            .take(2)
            .collect::<Vec<_>>()
            .join(" ");
        ensure!(
            pins.lines()
                .any(|l| l == format!("{} {expected_pin}", pair.host)),
            "the REAL host key is pinned: {pins:?}"
        );
        runs.push(run);

        // 1 MiB up through `cat >`, byte-equal.
        let mut payload = vec![0u8; 1 << 20];
        for (i, b) in payload.iter_mut().enumerate() {
            *b = (i as u32).wrapping_mul(2_654_435_761).to_le_bytes()[i % 4] ^ (i as u8);
        }
        let out = live.path().join("out");
        let run = run_openssh(
            "ssh",
            &config,
            &["target", &format!("cat > {}", out.display())],
            &payload,
        )
        .await?;
        ensure!(run.code == 0, "ssh cat >: {}", run.stderr);
        ensure!(std::fs::read(&out)? == payload, "1 MiB round trip up");
        runs.push(run);

        // scp the same file, byte-equal (SFTP mode when the subsystem
        // exists, legacy `-O` otherwise).
        let input = live.path().join("in");
        std::fs::write(&input, &payload)?;
        let out2 = live.path().join("out2");
        let scp_target = format!("target:{}", out2.display());
        let mut scp_args = vec![input.to_str().unwrap(), scp_target.as_str()];
        if sftp_server.is_none() {
            scp_args.insert(0, "-O");
        }
        let run = run_openssh("scp", &config, &scp_args, b"").await?;
        ensure!(run.code == 0, "scp: {}", run.stderr);
        ensure!(std::fs::read(&out2)? == payload, "1 MiB scp round trip");
        runs.push(run);

        // The wildcard KnownHostsCommand row also covers a non-default port.
        let run = run_openssh("ssh", &config, &["-p", "2222", "target", "true"], b"").await?;
        ensure!(run.code == 0, "ssh -p 2222: {}", run.stderr);
        runs.push(run);

        // The -vvv transcript.
        let run = run_openssh("ssh", &config, &["-vvv", "target", "true"], b"").await?;
        ensure!(run.code == 0, "ssh -vvv: {}", run.stderr);
        ensure!(
            run.stderr.contains("Executing proxy command") || run.stderr.contains("proxy command"),
            "the -vvv transcript shows the ProxyCommand: {}",
            run.stderr
        );
        let transcript = run.stderr.clone();
        runs.push(run);

        // ---- Both audit trails ----
        let (dialed, issued, served) = closed_rows(&mut pair).await?;
        ensure!(dialed.len() >= 5, "five ssh sessions dialed: {dialed:?}");
        ensure!(
            dialed.iter().all(|p| p.direction == "dialed"
                && p.peer_device_uuid == TARGET
                && p.bytes_up > 0
                && p.bytes_down > 0),
            "{dialed:?}"
        );
        ensure!(issued.len() >= 5, "{issued:?}");
        ensure!(served.len() >= 5, "five ssh sessions served: {served:?}");
        ensure!(
            served.iter().all(|p| p.direction == "served"
                && p.peer_device_uuid == DIALER
                && p.bytes_up > 0
                && p.bytes_down > 0),
            "{served:?}"
        );
        let one_mib_rows = served.iter().filter(|p| p.bytes_up > (1 << 20)).count();
        ensure!(
            one_mib_rows >= 2,
            "the cat> and scp sessions carried ≥ 1 MiB up: {served:?}"
        );

        // ---- Evidence (opt-in) ----
        if let Some(dir) = std::env::var_os("PROXENOS_LIVE_SSH_TRANSCRIPT_DIR") {
            let hostname = std::process::Command::new("hostname")
                .output()
                .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
                .unwrap_or_else(|_| "unknown".into());
            let ssh_v = std::process::Command::new("ssh")
                .arg("-V")
                .output()
                .map(|o| String::from_utf8_lossy(&o.stderr).trim().to_string())
                .unwrap_or_default();
            let mut text = format!(
                "# gortyn/2.2 C8 — live ssh/scp through the real ProxyCommand\n\
                 host: {hostname}\nssh: {ssh_v}\nsshd: {}\nsftp-server: {}\n\
                 stand-in sshd port: {sshd_port}\ntarget: {TARGET}\ndialer: {DIALER}\n\n",
                sshd.display(),
                sftp_server
                    .as_ref()
                    .map(|p| p.display().to_string())
                    .unwrap_or_else(|| "none (scp -O)".into()),
            );
            for r in &runs {
                text.push_str(&format!(
                    "$ {} -F <cfg> {}\nexit={} stdout={} B stderr={} B\n\n",
                    if r.args.iter().any(|a| a.starts_with("target:")) {
                        "scp"
                    } else {
                        "ssh"
                    },
                    r.args.join(" "),
                    r.code,
                    r.stdout.len(),
                    r.stderr.len()
                ));
            }
            text.push_str("## audit: dialer ssh.stream_closed\n");
            for p in &dialed {
                text.push_str(&format!("{p:?}\n"));
            }
            text.push_str("## audit: target ssh.stream_closed\n");
            for p in &served {
                text.push_str(&format!("{p:?}\n"));
            }
            text.push_str("\n## ssh -vvv target true (stderr)\n");
            text.push_str(&transcript);
            text.push_str("\n## sshd -e log\n");
            text.push_str(
                &std::fs::read_to_string(live.path().join("sshd.log")).unwrap_or_default(),
            );
            let path = Path::new(&dir).join(format!("M2.2-live-ssh-{hostname}.txt"));
            std::fs::write(&path, text).with_context(|| format!("write {}", path.display()))?;
            eprintln!("transcript: {}", path.display());
        }
        Ok(())
    }
}
