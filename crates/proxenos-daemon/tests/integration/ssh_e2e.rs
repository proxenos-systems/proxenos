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

    #[tokio::test]
    async fn two_proxd_dial_pin_lifecycle_through_real_client() -> Result<()> {
        let _serial = serial_guard().await;
        let Some(client) = locate_proxenos_ssh_bin() else {
            eprintln!("skip: proxenos-ssh is not built beside proxd (narrow -p run)");
            return Ok(());
        };

        // ---- Rig: keys → snapshot → target ----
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

        let sshd_port = spawn_echo_then_close_sshd().await?;
        let host_keys = shared.path().join("hostkeys");
        std::fs::create_dir_all(&host_keys)?;
        let host_key_pub = host_keys.join("ssh_host_ed25519_key.pub");
        std::fs::write(&host_key_pub, format!("{HOST_KEY_ONE} root@target\n"))?;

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
        // The FIRST session latches the plane's subject user — the grant
        // record must name it.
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

        // ---- Dialer ----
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
        let pin_path = dialer_state.join("ssh").join("host-pins");
        let host = format!("{TARGET}.mesh");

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
        std::fs::write(&host_key_pub, format!("{HOST_KEY_TWO} root@target\n"))?;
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

        // (5) known-hosts: exactly the prefixed line, for both token forms.
        let run = run_client(&client, &dialer_state, &["known-hosts", &host], b"").await?;
        ensure!(run.code == 0, "{:?}", run.stderr);
        ensure!(
            run.stdout == format!("{host} {HOST_KEY_TWO}\n"),
            "{:?}",
            run.stdout
        );
        let bracketed = format!("[{host}]:2222");
        let run = run_client(&client, &dialer_state, &["known-hosts", &bracketed], b"").await?;
        ensure!(run.code == 0, "{:?}", run.stderr);
        ensure!(
            run.stdout == format!("{bracketed} {HOST_KEY_TWO}\n"),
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
        let (_dialer_store, dialer_audit) = dialer.shutdown_and_open_audit().await?;
        let (_target_store, target_audit) = target.shutdown_and_open_audit().await?;
        let dialed: Vec<_> = dialer_audit
            .query(AuditQuery::default())
            .await?
            .into_iter()
            .filter(|e| e.event_kind == "ssh.stream_closed")
            .map(|e| audit_proto::SshStreamClosedPayload::decode(e.payload.as_slice()).unwrap())
            .collect();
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
        let issued: Vec<_> = dialer_audit
            .query(AuditQuery::default())
            .await?
            .into_iter()
            .filter(|e| e.event_kind == "capability.issued")
            .map(|e| audit_proto::CapabilityIssuedPayload::decode(e.payload.as_slice()).unwrap())
            .filter(|p| p.grant_kind == "ssh_dial")
            .collect();
        ensure!(
            issued.len() == 5,
            "one SshDial mint per client dial that reached the daemon (4 to the target + the unknown seat): {issued:?}"
        );
        ensure!(
            issued
                .iter()
                .all(|p| p.label == "proxenos-ssh dial" && p.binding == "session")
        );
        let served: Vec<_> = target_audit
            .query(AuditQuery::default())
            .await?
            .into_iter()
            .filter(|e| e.event_kind == "ssh.stream_closed")
            .map(|e| audit_proto::SshStreamClosedPayload::decode(e.payload.as_slice()).unwrap())
            .collect();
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
}
