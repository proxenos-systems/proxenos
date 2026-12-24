// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! The SSH bridge against the REAL sshd service of a Windows machine
//! (`docs/future/0284`): what no CI machine can show, because it needs that
//! service on port 22.
//!
//! Two real `proxd`s on this machine make a mesh of their own. The target admits
//! the dialer under a grant with ONE use:
//!
//! 1. A stranger (this test) also listens on `127.0.0.1:22`, for at most
//!    [`STRANGER_HOLDS`]. The dial is refused with the reason and its sentence,
//!    and the stranger gets no connection.
//! 2. The stranger is gone. The same grant, so its use was not spent, takes
//!    Windows' own `ssh.exe` through a whole key exchange with sshd. It offers no
//!    way to log in, so sshd turns it down there.
//! 3. The next dial finds the use spent.
//!
//! Off unless [`SWITCH`] is `1`: it takes a port that belongs to the machine's
//! sshd, so mesh SSH into a seat of this machine fails for those seconds. Run it
//! from a window of a signed-in user (Windows lets no other unelevated account ask
//! about that service), with `proxenos-ssh` built beside `proxd`. The host keys'
//! `.pub` files must be readable for that user (`docs/future/0271`).

#![cfg(all(windows, feature = "mesh"))]

use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;

use anyhow::{Context, Result, bail, ensure};
use prost::Message as _;
use proxenos_grants::binding::SshAdmissionBindingV1;
use proxenos_grants::{Binding, encode_binding};
use proxenos_ipc::Connection;
use proxenos_mesh::load_or_create_transport_key;
use proxenos_mesh_cert::{
    CapabilityKey, CertPayload, GRANT_SET_PROFILE_V1, GRANT_SSH_ADMISSION_PROFILE_V1,
    GrantRecordPayload, MeshRoot,
};
use proxenos_proto::audit as audit_proto;
use proxenos_proto::ipc as proto;
use tokio::sync::oneshot;
use tokio::time::Instant;

use crate::isolated::{ReapOnDrop, isolated_proxd, new_state_dir, test_pipe_name};
use crate::windows_daemon_e2e::{
    connect_with_retry, round_trip, send_open_session, send_query_audit,
};

const SWITCH: &str = "PROXENOS_LIVE_SSHD_TEST";
const TARGET: &str = "00000000-0000-4000-8000-000000005ea7";
const DIALER: &str = "00000000-0000-4000-8000-00000000bee2";
const GRANT: &str = "g-live-sshd";
const SSH_PORT: u16 = 22;
/// The longest that this test holds the machine's SSH port.
const STRANGER_HOLDS: Duration = Duration::from_secs(10);
/// The bound of one client, below [`STRANGER_HOLDS`]: a dial that hangs must not
/// outlive the stranger that it is about.
const CLIENT_PATIENCE: Duration = Duration::from_secs(8);
const PATIENCE: Duration = Duration::from_secs(30);

fn now_unix() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs()
}

/// A running `proxd` and the pipe it serves.
struct Seat {
    _proxd: ReapOnDrop,
    pipe: String,
    conn: Connection,
    /// The user that the first session made the owner.
    user_id: String,
}

impl Seat {
    /// The program's own folders all lie in `scratch`. `LOCALAPPDATA` above all: at
    /// its start proxd goes over the access rules of the harness images it finds
    /// there, and those of an installed seat are not this test's to touch.
    async fn start(state_dir: &Path, scratch: &Path) -> Result<Self> {
        let pipe = test_pipe_name();
        let mut command = tokio::process::Command::from(isolated_proxd(state_dir, scratch));
        let proxd = command
            .args(["--backend", "memory", "--log-level", "info"])
            .env("LOCALAPPDATA", scratch)
            .env("APPDATA", scratch)
            .env("USERPROFILE", scratch)
            .env(proxenos_ipc::TEST_PIPE_NAME_ENV, &pipe)
            .stdin(Stdio::null())
            .spawn()
            .context("start proxd")?;
        let proxd = ReapOnDrop(proxd);
        let mut conn = connect_with_retry(&pipe, PATIENCE).await?;
        let user_id = send_open_session(&mut conn).await?.user_id;
        Ok(Self {
            _proxd: proxd,
            pipe,
            conn,
            user_id,
        })
    }

    /// Wait for the member list; gives the addresses this seat listens on.
    async fn installed(&mut self, own: &str) -> Result<Vec<String>> {
        let deadline = Instant::now() + PATIENCE;
        loop {
            let ask = proto::client_frame::Body::QueryMeshStatus(proto::QueryMeshStatusRequest {});
            match round_trip(&mut self.conn, ask).await? {
                proto::server_frame::Body::QueryMeshStatus(s)
                    if s.installed_epoch == 1 && s.device_uuid == own =>
                {
                    return Ok(s.bound_addrs);
                }
                proto::server_frame::Body::QueryMeshStatus(s) => {
                    ensure!(Instant::now() < deadline, "{own} has no member list: {s:?}")
                }
                other => bail!("unexpected answer: {other:?}"),
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
    }

    async fn grants_installed(&mut self) -> Result<()> {
        let deadline = Instant::now() + PATIENCE;
        loop {
            let ask = proto::client_frame::Body::QueryInstalledGrants(
                proto::QueryInstalledGrantsRequest {},
            );
            match round_trip(&mut self.conn, ask).await? {
                proto::server_frame::Body::QueryInstalledGrants(r) => {
                    if r.installed_set.as_ref().is_some_and(|set| set.seq == 1) {
                        return Ok(());
                    }
                    ensure!(Instant::now() < deadline, "no grant set: {r:?}");
                }
                other => bail!("unexpected answer: {other:?}"),
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
    }

    /// The rows of one kind, once there are `count` of them.
    async fn rows<P: prost::Message + Default>(
        &mut self,
        kind: &str,
        count: usize,
    ) -> Result<Vec<P>> {
        let deadline = Instant::now() + PATIENCE;
        loop {
            let entries = send_query_audit(&mut self.conn, kind).await?.entries;
            if entries.len() >= count {
                ensure!(entries.len() == count, "{kind}: {} rows", entries.len());
                return entries
                    .iter()
                    .map(|e| P::decode(e.payload.as_slice()).context("decode a row"))
                    .collect();
            }
            ensure!(Instant::now() < deadline, "{kind}: {} rows", entries.len());
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
    }
}

/// Somebody else's listener on the SSH port, beside sshd's. Windows allows it
/// because sshd shares its address too. The port is free again when this ends, and
/// Windows frees it if the test dies.
struct Stranger {
    leave: oneshot::Sender<()>,
    listens: tokio::task::JoinHandle<usize>,
}

impl Stranger {
    fn arrives() -> Result<Self> {
        let socket = tokio::net::TcpSocket::new_v4()?;
        socket.set_reuseaddr(true)?;
        socket.bind(([127, 0, 0, 1], SSH_PORT).into())?;
        let listener = socket.listen(8)?;
        let (leave, mut left) = oneshot::channel();
        let listens = tokio::spawn(async move {
            let until = tokio::time::sleep(STRANGER_HOLDS);
            tokio::pin!(until);
            let mut connections = 0;
            loop {
                tokio::select! {
                    // Closed at once: nothing is read from it.
                    accepted = listener.accept() => connections += usize::from(accepted.is_ok()),
                    _ = &mut left => return connections,
                    () = &mut until => return connections,
                }
            }
        });
        Ok(Self { leave, listens })
    }

    /// Gives the port back, and says how many connections came in.
    async fn leaves(self) -> Result<usize> {
        let _ = self.leave.send(());
        self.listens.await.context("the stranger's task")
    }
}

/// Who listens on the SSH port over IPv4, by process.
fn holders() -> Result<Vec<u32>> {
    let mut owners: Vec<u32> = proxenos_ipc::tcp_rows_v4()?
        .iter()
        .filter(|row| row.remote.is_none() && row.local.port() == SSH_PORT)
        .map(|row| row.owner_pid)
        .collect();
    owners.sort_unstable();
    owners.dedup();
    Ok(owners)
}

/// One client's exit code and what it wrote to stderr.
async fn run(mut command: tokio::process::Command, scratch: &Path) -> Result<(i32, String)> {
    let child = command
        .env("HOME", scratch)
        .env("USERPROFILE", scratch)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true)
        .spawn()
        .context("start the client")?;
    let out = tokio::time::timeout(CLIENT_PATIENCE, child.wait_with_output())
        .await
        .context("the client did not end in time")??;
    let stderr = String::from_utf8_lossy(&out.stderr).into_owned();
    println!("client exit {:?}: {stderr}", out.status.code());
    Ok((out.status.code().unwrap_or(-1), stderr))
}

/// Both seats' member list and the target's grant set, all from a root key that
/// lives only here.
struct Papers {
    root: MeshRoot,
}

impl Papers {
    fn member_list(&self, members: [([u8; 32], &str); 2]) -> Result<Vec<u8>> {
        let certs = members
            .into_iter()
            .map(|(endpoint, device)| {
                self.root.mint(CertPayload {
                    format_version: 0,
                    endpoint_id: endpoint.to_vec(),
                    device_uuid: device.to_owned(),
                    role: String::new(),
                    allowed_routes: vec![],
                    chain_depth: 1,
                    not_after_unix: now_unix() + 3600,
                    capability_pubkey: CapabilityKey::generate().public_bytes().to_vec(),
                    transport_key_kind: 0,
                    not_before_unix: now_unix().saturating_sub(3600),
                    key_provenance: 0,
                    issuer_key_sec1: vec![],
                    user_id: String::new(),
                })
            })
            .collect::<Result<Vec<_>, _>>()
            .context("mint the certificates")?;
        Ok(self
            .root
            .sign_snapshot(1, &certs, &[])
            .context("sign the member list")?
            .encode_to_vec())
    }

    fn one_use(&self, user_id: &str) -> Result<Vec<u8>> {
        let binding = encode_binding(&Binding::SshAdmissionV1(SshAdmissionBindingV1 {
            dialer_device_uuids: vec![DIALER.into()],
            target_services: vec!["ssh".into()],
        }))
        .context("encode the binding")?;
        let record = self
            .root
            .mint_grant_record(
                GRANT_SSH_ADMISSION_PROFILE_V1,
                GrantRecordPayload {
                    format_version: GRANT_SSH_ADMISSION_PROFILE_V1.format_version(),
                    grant_id: GRANT.to_owned(),
                    subject_user: user_id.to_owned(),
                    seat_device_uuid: TARGET.into(),
                    class: GRANT_SSH_ADMISSION_PROFILE_V1.class(),
                    binding,
                    not_before_unix: now_unix() - 60,
                    expires_at_unix: now_unix() + 3600,
                    use_count: Some(1),
                    human_in_loop: false,
                },
            )
            .context("mint the grant")?;
        Ok(self
            .root
            .sign_grant_set(
                GRANT_SET_PROFILE_V1,
                1,
                now_unix(),
                None,
                None,
                vec![record],
            )
            .context("sign the grant set")?
            .encode_to_vec())
    }
}

/// A state directory with this seat's transport key in it; gives the key's id.
fn seat_folder(parent: &Path) -> Result<(PathBuf, [u8; 32])> {
    std::fs::create_dir_all(parent)?;
    let state_dir = new_state_dir(parent);
    let key = load_or_create_transport_key(&state_dir.join("mesh/transport.key"))?;
    Ok((state_dir, key.endpoint_id()))
}

#[tokio::test]
async fn a_stranger_on_the_real_ssh_port_is_refused_and_sshd_is_reached() -> Result<()> {
    if std::env::var(SWITCH).as_deref() != Ok("1") {
        eprintln!(
            "skipping a_stranger_on_the_real_ssh_port_is_refused_and_sshd_is_reached: set \
             {SWITCH}=1 on a Windows machine with a running sshd service; it takes \
             127.0.0.1:{SSH_PORT} for up to {} s",
            STRANGER_HOLDS.as_secs()
        );
        return Ok(());
    }
    let client = Path::new(env!("CARGO_BIN_EXE_proxd")).with_file_name("proxenos-ssh.exe");
    ensure!(client.is_file(), "build proxenos-ssh first: {client:?}");
    let sshd = holders()?;
    ensure!(sshd.len() == 1, "one process must hold the port: {sshd:?}");

    let tmp = tempfile::TempDir::new()?;
    let scratch = tmp.path().join("scratch");
    std::fs::create_dir(&scratch)?;
    let (target_dir, target_id) = seat_folder(&tmp.path().join("target"))?;
    let (dialer_dir, dialer_id) = seat_folder(&tmp.path().join("dialer"))?;
    let papers = Papers {
        root: MeshRoot::generate(),
    };
    let members = papers.member_list([(target_id, TARGET), (dialer_id, DIALER)])?;
    for state_dir in [&target_dir, &dialer_dir] {
        std::fs::write(
            state_dir.join("mesh/root-pub.sec1"),
            papers.root.root_public_sec1(),
        )?;
        std::fs::write(state_dir.join("mesh/snapshot.bin"), &members)?;
    }
    let mesh = "[mesh]\nsnapshot_poll_secs = 1\nverifier_policy = \"allow-dev-software\"\n\
                relay_urls = []\nlan_discovery = false\n";

    // Port 22 and the machine's own host keys are the defaults.
    std::fs::write(
        target_dir.join("config.toml"),
        format!("{mesh}serve_ssh = true\n\n[grants]\nenforce = \"on\"\n"),
    )?;
    let mut target = Seat::start(&target_dir, &scratch).await?;
    let hints: Vec<String> = target
        .installed(TARGET)
        .await?
        .iter()
        .filter_map(|bound| bound.parse::<std::net::SocketAddr>().ok())
        .filter(std::net::SocketAddr::is_ipv4)
        .map(|bound| format!("\"127.0.0.1:{}\"", bound.port()))
        .collect();
    ensure!(!hints.is_empty(), "the target listens nowhere");
    std::fs::write(
        target_dir.join("mesh/grant-set.bin"),
        papers.one_use(&target.user_id)?,
    )?;
    target.grants_installed().await?;

    std::fs::write(
        dialer_dir.join("config.toml"),
        format!(
            "{mesh}\n[[mesh.peers]]\nendpoint_id = \"{}\"\ndirect_hints = [{}]\n",
            proxenos_types::hex(&target_id),
            hints.join(", ")
        ),
    )?;
    let mut dialer = Seat::start(&dialer_dir, &scratch).await?;
    dialer.installed(DIALER).await?;
    let host = format!("{TARGET}.mesh");
    let dial = || {
        let mut command = tokio::process::Command::new(&client);
        command.args(["--pipe", &dialer.pipe, "dial", &host]);
        run(command, &scratch)
    };

    // 1. A stranger beside sshd.
    let stranger = Stranger::arrives()?;
    let both = holders();
    let refused = dial().await;
    let connections = stranger.leaves().await?;
    ensure!(both?.len() == 2, "sshd and the stranger hold the port");
    let (code, stderr) = refused?;
    ensure!(code != 0, "the dial must fail");
    ensure!(
        stderr.contains("target_service_unverified: this seat could not confirm"),
        "the reason and its sentence: {stderr}"
    );
    ensure!(connections == 0, "the stranger got {connections}");
    ensure!(holders()? == sshd, "only sshd holds the port again");
    let denied: Vec<audit_proto::GrantDeniedPayload> = target.rows("grant.denied", 1).await?;
    ensure!(
        denied[0].reason == "target_service_unverified" && !denied[0].advisory,
        "{denied:?}"
    );

    // 2. sshd alone, and Windows' own client.
    let windows = std::env::var("SystemRoot").context("SystemRoot")?;
    let hook = |command: &str| {
        let pipe = dialer.pipe.replace('\\', "/");
        format!("\"{}\" --pipe {pipe} {command} -- \"%h\"", client.display())
    };
    let mut ssh =
        tokio::process::Command::new(Path::new(&windows).join("System32\\OpenSSH\\ssh.exe"));
    ssh.args(["-F", "none", "-T"]);
    for option in [
        format!("ProxyCommand={}", hook("dial")),
        format!("KnownHostsCommand={}", hook("known-hosts")),
        "StrictHostKeyChecking=yes".to_owned(),
        "UserKnownHostsFile=none".to_owned(),
        "GlobalKnownHostsFile=none".to_owned(),
        "PreferredAuthentications=none".to_owned(),
        "IdentityAgent=none".to_owned(),
        "IdentityFile=none".to_owned(),
        "BatchMode=yes".to_owned(),
    ] {
        ssh.arg("-o").arg(option);
    }
    ssh.arg(&host);
    let (code, stderr) = run(ssh, &scratch).await?;
    ensure!(
        code == 255 && stderr.contains("Permission denied"),
        "sshd itself must turn the login down: {stderr}"
    );
    let served: Vec<audit_proto::SshStreamClosedPayload> =
        target.rows("ssh.stream_closed", 1).await?;
    println!("the one served stream: {served:?}");
    ensure!(
        served[0].bytes_up > 0 && served[0].bytes_down > 0,
        "a key exchange goes both ways: {served:?}"
    );
    let allowed: Vec<audit_proto::GrantAllowedPayload> = target.rows("grant.allowed", 1).await?;
    ensure!(
        allowed[0].grant_id == GRANT && allowed[0].counted,
        "{allowed:?}"
    );

    // 3. The use is gone now, and it was not before.
    let (code, stderr) = dial().await?;
    ensure!(
        code != 0 && stderr.contains("budget_exhausted"),
        "the one use was spent by the good dial: {stderr}"
    );
    Ok(())
}
