// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! gortyn/4.4 host agent door, through a REAL `proxd` (gortyn/4.6 review
//! F-70): hermetic, and on every Unix lane.
//!
//! The door's unit pins drive `bind_door_socket` and the driver in-process.
//! Nothing started a real daemon with `ssh_agent_forward_seat` configured on
//! macOS, and on Linux the one leg that does (`sandbox_live_e2e::host_door`)
//! skips its host-side positive control along with the kernel pre-check. This
//! suite needs no kernel feature, no sandbox, no network and no fleet: a
//! memory-backend `proxd` with a relay-less, discovery-less `[mesh]` table and
//! no snapshot (a deny-all boot, so the LOCAL seat is unresolvable and the
//! door starts), a separate private 0700 runtime directory as every real seat
//! has, and one same-uid client on the host.
//!
//! It pins what only the daemon's own wiring can show: the door binds, at the
//! IPC socket's sibling path, as a socket at 0600 outside the state dir; an
//! unarmed door refuses a same-uid host peer with `SSH_AGENT_FAILURE` and
//! writes its row; the runtime directory holds exactly the listeners the N12
//! hook names; and a graceful shutdown unlinks the socket. Through
//! [`DoorDaemon`], which captures proxd's output and restarts it in place, it
//! also pins the startup WARN naming the seat and the path (P4-48), and that
//! the door's authority is the owner's STORED pair across a restart (P4-49).

use crate::common::*;
use crate::isolated::ReapOnDrop;
use anyhow::{Context as _, Result, ensure};
use prost::Message as _;
use proxenos_audit::{AuditLog as _, AuditQuery};
use proxenos_mesh_cert::MeshRoot;
use proxenos_proto::audit as audit_proto;
use std::os::unix::fs::{FileTypeExt as _, PermissionsExt as _};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::{Duration, Instant};
use tempfile::TempDir;
use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};

/// A canonical device uuid that is no seat's: the door binds, and every
/// request refuses, which is still an answer.
const FORWARD_SEAT: &str = "7d9c2a54-3b1e-4f6a-9c0d-2e8b1f4a6c35";
/// `SSH_AGENTC_REQUEST_IDENTITIES`, framed.
const REQUEST_IDENTITIES: [u8; 5] = [0, 0, 0, 1, 11];
/// `SSH_AGENT_FAILURE`, framed: an unarmed door's answer.
const AGENT_FAILURE: [u8; 5] = [0, 0, 0, 1, 5];

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_configured_host_door_binds_beside_the_ipc_socket_refuses_unarmed_and_unlinks()
-> Result<()> {
    let (state_parent, state) = state_tempdir()?;
    // 0700, as `/run/user/<uid>` and the macOS per-user TMPDIR are: tempfile
    // creates at the umask's mode, which the door refuses.
    let runtime = TempDir::new()?;
    std::fs::set_permissions(runtime.path(), std::fs::Permissions::from_mode(0o700))?;
    let state_path = state.path().to_path_buf();
    let runtime_str = runtime.path().to_string_lossy().into_owned();

    let root_pub = state_path.join("mesh").join("root-pub.sec1");
    std::fs::create_dir_all(root_pub.parent().expect("has a parent"))?;
    std::fs::write(&root_pub, MeshRoot::generate().root_public_sec1())?;
    std::fs::write(
        state_path.join("config.toml"),
        format!(
            "[mesh]\nroot_pub_path = {root_pub:?}\nverifier_policy = \"allow-dev-software\"\n\
             relay_urls = []\nlan_discovery = false\n"
        ),
    )?;

    let mut d = LiveDaemon::spawn_prepared(
        (state_parent, state),
        &[
            ("XDG_RUNTIME_DIR", &runtime_str),
            ("TMPDIR", &runtime_str),
            ("PROXENOS_SSH_AGENT_FORWARD_SEAT", FORWARD_SEAT),
        ],
    )
    .await?;

    let ipc_socket = PathBuf::from(
        std::fs::read_to_string(state_path.join("socket-path"))
            .context("read the discovery file")?
            .trim(),
    );
    let door = proxenos_ipc::agent_door_socket_path(&ipc_socket).context("a door path")?;
    ensure!(
        ipc_socket.parent() == Some(runtime.path()),
        "the IPC socket {} is not in the runtime dir",
        ipc_socket.display()
    );

    // The door binds late, after the mesh supervisor starts, well after the
    // discovery file this rig waited for. It is bound at the umask's mode and
    // THEN chmodded to 0600 (P4-51: the 0700 parent is what makes that window
    // safe), so the wait is for the finished door, not merely for the path; a
    // door that never reaches 0600 times out naming the mode it was left at.
    let deadline = Instant::now() + Duration::from_secs(20);
    let meta = loop {
        let meta = std::fs::symlink_metadata(&door).ok();
        if let Some(meta) = &meta
            && meta.permissions().mode() & 0o777 == 0o600
        {
            break meta.clone();
        }
        ensure!(
            Instant::now() < deadline,
            "no host agent door at mode 0600 at {} within 20 s (last seen: {:?}); \
             proxd's log above says why",
            door.display(),
            meta.map(|meta| format!("{:o}", meta.permissions().mode() & 0o777))
        );
        tokio::time::sleep(Duration::from_millis(100)).await;
    };
    ensure!(meta.file_type().is_socket(), "the door is not a socket");
    ensure!(
        !door.starts_with(&state_path),
        "the door is under the state dir"
    );

    // F-35's one list: every socket this daemon leaves in its runtime
    // directory is one the N12 runtime-dir hook names. A listener added there
    // without joining `runtime_dir_listeners` fails here instead of escaping
    // the hook, whose descendant binds no longer warn.
    let mut bound: Vec<PathBuf> = std::fs::read_dir(runtime.path())?
        .filter_map(Result::ok)
        .filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_socket()))
        .map(|entry| entry.path())
        .collect();
    bound.sort();
    let mut listed = proxenos_ipc::runtime_dir_listeners(&ipc_socket);
    listed.sort();
    assert_eq!(
        bound, listed,
        "the runtime directory's sockets are not exactly the listeners the N12 hook names"
    );

    // A same-uid HOST peer is admitted, and an unarmed door answers FAILURE.
    let answer = tokio::time::timeout(Duration::from_secs(5), async {
        let mut stream = tokio::net::UnixStream::connect(&door).await?;
        stream.write_all(&REQUEST_IDENTITIES).await?;
        let mut reply = [0u8; 5];
        stream.read_exact(&mut reply).await?;
        std::io::Result::Ok(reply)
    })
    .await
    .context("the door did not answer within 5 s")??;
    assert_eq!(answer, AGENT_FAILURE, "an unarmed door refuses");

    // A mesh-configured proxd currently spends its whole 30 s drain on
    // SIGTERM ("drain timeout; aborting remaining tasks") whether or not the
    // door is configured — measured on this rig both ways — so this waits
    // past the drain rather than the rig's usual 10 s.
    let (_store, audit) = d
        .shutdown_and_open_audit_within(Duration::from_secs(45))
        .await?;
    assert!(
        std::fs::symlink_metadata(&door).is_err(),
        "a graceful shutdown leaves the door's socket at {}",
        door.display()
    );
    let rows: Vec<audit_proto::AgentRequestPayload> = audit
        .query(AuditQuery {
            event_kind: Some("agent.request".into()),
            ..Default::default()
        })
        .await?
        .into_iter()
        .map(|entry| audit_proto::AgentRequestPayload::decode(entry.payload.as_slice()))
        .collect::<Result<_, _>>()?;
    assert_eq!(rows.len(), 1, "one request, one row: {rows:?}");
    assert_eq!(rows[0].reason, "capability_denied");
    assert_eq!(rows[0].direction, "dialed");
    assert_eq!(rows[0].sandbox_id, "", "a host-side row names no sandbox");
    assert_eq!(rows[0].peer_device_uuid, FORWARD_SEAT);
    assert!(
        audit.verify_chain(false).await?.valid,
        "audit chain invalid"
    );
    drop(runtime);
    Ok(())
}

// ---- a captured, restartable proxd (P4-48, P4-49) -------------------------------

/// The startup line a configured door logs (`main.rs`), matched by its fixed
/// prefix: the rest of the message is prose an edit may reword.
const OPEN_LINE: &str = "the host agent door is OPEN";
/// `ForwardSeatSource::Explicit.describe()`: this rig sets the seat through
/// the environment, and the line must say so.
const EXPLICIT_SOURCE: &str =
    "configured (--ssh-agent-forward-seat / PROXENOS_SSH_AGENT_FORWARD_SEAT)";

/// A door-configured `proxd` whose stdout and stderr are CAPTURED, one file per
/// boot, and which restarts on the SAME state and runtime directories.
///
/// `LiveDaemon` inherits the child's output, so no test could read a line the
/// daemon logged — which is how P4-48's startup WARN went asserted nowhere —
/// and its `restart` points the runtime directory back at the state dir, which
/// a configured door refuses at startup. The configuration is the first test's:
/// a relay-less, discovery-less `[mesh]` table with no snapshot, so the local
/// seat is unresolvable and the door starts.
struct DoorDaemon {
    /// First, so it drops, and proxd is gone, before the dirs below.
    child: Option<ReapOnDrop>,
    state: TempDir,
    /// The early lock sits beside the state dir, so `state` is made inside
    /// this temp dir and the parent is kept alive: the lock lands here and
    /// goes with it, not in the system temp dir (rr-j2-rig-4). Declared
    /// after `state`, so it drops after it.
    _state_parent: TempDir,
    runtime: TempDir,
    logs: TempDir,
    boots: usize,
}

impl DoorDaemon {
    fn prepare() -> Result<Self> {
        let (state_parent, state) = state_tempdir()?;
        let runtime = TempDir::new()?;
        std::fs::set_permissions(runtime.path(), std::fs::Permissions::from_mode(0o700))?;
        let root_pub = state.path().join("mesh").join("root-pub.sec1");
        std::fs::create_dir_all(root_pub.parent().expect("has a parent"))?;
        std::fs::write(&root_pub, MeshRoot::generate().root_public_sec1())?;
        std::fs::write(
            state.path().join("config.toml"),
            format!(
                "[mesh]\nroot_pub_path = {root_pub:?}\nverifier_policy = \"allow-dev-software\"\n\
                 relay_urls = []\nlan_discovery = false\n"
            ),
        )?;
        Ok(Self {
            state,
            _state_parent: state_parent,
            runtime,
            logs: TempDir::new()?,
            child: None,
            boots: 0,
        })
    }

    fn state(&self) -> &Path {
        self.state.path()
    }

    /// Start `proxd` and wait for its door to be bound at 0600. Returns the
    /// door's path and this boot's log.
    async fn boot(&mut self) -> Result<(PathBuf, PathBuf)> {
        self.boots += 1;
        let log = self
            .logs
            .path()
            .join(format!("proxd-boot-{}.log", self.boots));
        let out = std::fs::File::create(&log)?;
        let runtime = self.runtime.path().to_string_lossy().into_owned();
        link_shared_images(self.state.path())?;
        let child = tokio::process::Command::new(env!("CARGO_BIN_EXE_proxd"))
            .arg("--state-dir")
            .arg(self.state.path())
            .args(["--log-level", "warn", "--backend", "memory"])
            .env("PROXENOS_SKIP_BACKEND_DOCTOR", "1")
            .env("PROXENOS_POOL_PROBE_INTERVAL", "86400")
            .env("TMPDIR", &runtime)
            .env("XDG_RUNTIME_DIR", &runtime)
            .env("PROXENOS_SSH_AGENT_FORWARD_SEAT", FORWARD_SEAT)
            // Plain text: the assertions read the line's fields, and an
            // escape sequence between a field's name and its value would
            // hide it from a substring match.
            .env("NO_COLOR", "1")
            .stdout(Stdio::from(out.try_clone()?))
            .stderr(Stdio::from(out))
            .spawn()
            .context("spawn proxd")?;
        let child = self.child.insert(ReapOnDrop(child));
        let discovery = self.state.path().join("socket-path");
        // The connection only proves proxd answers; each test makes its own.
        drop(
            attach_spawned(child, &discovery, Duration::from_secs(30))
                .await
                .with_context(|| format!("proxd's log:\n{}", read_log(&log)))?,
        );
        let ipc_socket = PathBuf::from(std::fs::read_to_string(&discovery)?.trim());
        let door = proxenos_ipc::agent_door_socket_path(&ipc_socket).context("a door path")?;
        let deadline = Instant::now() + Duration::from_secs(20);
        loop {
            if std::fs::symlink_metadata(&door).is_ok_and(|meta| {
                meta.file_type().is_socket() && meta.permissions().mode() & 0o777 == 0o600
            }) {
                return Ok((door, log));
            }
            ensure!(
                Instant::now() < deadline,
                "no host agent door at mode 0600 at {} within 20 s; proxd's log:\n{}",
                door.display(),
                read_log(&log)
            );
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
    }

    /// SIGKILL and reap, then remove the discovery file and the door's socket,
    /// as a graceful stop would have: the next boot's readiness waits must see
    /// ITS files, never this boot's leftovers. (A graceful stop of a
    /// mesh-configured proxd spends its whole 30 s drain; nothing asserted here
    /// depends on how the previous process ended — startup is the same code
    /// either way.)
    async fn kill(&mut self, door: &Path) -> Result<()> {
        if let Some(mut child) = self.child.take() {
            child.kill().await.context("kill proxd")?;
        }
        let _ = std::fs::remove_file(self.state.path().join("socket-path"));
        let _ = std::fs::remove_file(door);
        Ok(())
    }

    async fn restart(&mut self, door: &Path) -> Result<PathBuf> {
        self.kill(door).await?;
        Ok(self.boot().await?.0)
    }
}

fn read_log(log: &Path) -> String {
    std::fs::read_to_string(log).unwrap_or_else(|error| format!("<unreadable: {error}>"))
}

/// One `REQUEST_IDENTITIES` from a same-uid host peer, and its answer.
async fn ask(door: &Path) -> Result<[u8; 5]> {
    tokio::time::timeout(Duration::from_secs(15), async {
        let mut stream = tokio::net::UnixStream::connect(door).await?;
        stream.write_all(&REQUEST_IDENTITIES).await?;
        let mut reply = [0u8; 5];
        stream.read_exact(&mut reply).await?;
        std::io::Result::Ok(reply)
    })
    .await
    .context("the door did not answer within 15 s")?
    .context("ask the door")
}

/// Every `agent.request` row so far, in chain order, once there are exactly
/// `count` of them — each `ask` writes one.
async fn request_rows(state: &Path, count: usize) -> Result<Vec<audit_proto::AgentRequestPayload>> {
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        let audit = proxenos_audit::SqliteAuditLog::open(open_side_pool(state).await?).await?;
        let rows: Vec<audit_proto::AgentRequestPayload> = audit
            .query(AuditQuery {
                event_kind: Some("agent.request".into()),
                ..Default::default()
            })
            .await?
            .into_iter()
            .map(|entry| audit_proto::AgentRequestPayload::decode(entry.payload.as_slice()))
            .collect::<Result<_, _>>()?;
        ensure!(rows.len() <= count, "more rows than requests: {rows:?}");
        if rows.len() == count {
            return Ok(rows);
        }
        ensure!(
            Instant::now() < deadline,
            "{} agent.request rows within 10 s, not {count}",
            rows.len()
        );
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
}

/// P4-48: a configured door announces itself at startup, at WARN, naming the
/// seat it forwards to, the surface that set it, and the path it bound. The
/// line is the operator's one notice that every process at this uid can now
/// ask that seat to sign under the owner's capabilities; it was observed on
/// the fleet at 4.6 and asserted nowhere until this rig could read the log.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_configured_host_door_warns_at_startup_naming_its_seat_and_path() -> Result<()> {
    let mut d = DoorDaemon::prepare()?;
    let (door, log) = d.boot().await?;
    // The line follows the bind the rig waited for; poll for it rather than
    // race it.
    let deadline = Instant::now() + Duration::from_secs(10);
    while !read_log(&log).contains(OPEN_LINE) {
        ensure!(
            Instant::now() < deadline,
            "no startup line containing {OPEN_LINE:?} within 10 s; proxd's log:\n{}",
            read_log(&log)
        );
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    d.kill(&door).await?;

    let text = read_log(&log);
    let open: Vec<&str> = text.lines().filter(|l| l.contains(OPEN_LINE)).collect();
    assert_eq!(open.len(), 1, "one startup line per boot: {text}");
    let line = open[0];
    assert!(line.contains(" WARN "), "the line is not at WARN: {line}");
    assert!(
        line.contains(&format!("seat={FORWARD_SEAT}")),
        "the line does not name the seat: {line}"
    );
    assert!(
        line.contains(&format!("path={}", door.display())),
        "the line does not name the door's path {}: {line}",
        door.display()
    );
    assert!(
        line.contains(EXPLICIT_SOURCE),
        "the line does not name the surface that set the seat: {line}"
    );
    Ok(())
}

/// P4-49 across a restart: the door's authority is the owner's STORED pair,
/// found per request — never an in-memory arm. Armed, it still serves after a
/// restart with nothing re-issued; with a half revoked it refuses, and still
/// refuses after a restart, because nothing at startup re-arms it; the
/// owner's re-arm is what serves again.
///
/// "Served" is the capability site PASSING. The seat is no member's, so the
/// path then fails `peer_unreachable` naming the pair it was judged under — a
/// row only an armed door writes. An unarmed door's row is
/// `capability_denied`, naming nothing. The client reads FAILURE either way.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn an_armed_host_door_survives_a_restart_and_a_revoked_half_stays_refused_until_re_armed()
-> Result<()> {
    if locate_test_client_bin().is_none() {
        eprintln!("skipping: build proxenos-test-client before this integration test");
        return Ok(());
    }
    fn served(row: &audit_proto::AgentRequestPayload, pair: (&str, &str), leg: &str) {
        assert_eq!(
            row.reason, "peer_unreachable",
            "{leg}: the capability site must pass: {row:?}"
        );
        assert_eq!(
            (
                row.presence_capability.as_str(),
                row.forward_capability.as_str()
            ),
            pair,
            "{leg}: judged under the owner's pair"
        );
    }
    fn refused(row: &audit_proto::AgentRequestPayload, leg: &str) {
        assert_eq!(
            row.reason, "capability_denied",
            "{leg}: an unarmed door refuses: {row:?}"
        );
    }
    let half = |armed: &serde_json::Value, kind: &str| -> (String, String) {
        (
            armed[kind]["capability_id"]
                .as_str()
                .expect("a capability id")
                .to_owned(),
            armed[kind]["state"].as_str().expect("a state").to_owned(),
        )
    };

    let mut d = DoorDaemon::prepare()?;
    let (door, _) = d.boot().await?;
    let state = d.state().to_path_buf();
    let armed = cli_ok(&run_cli(
        &state,
        &["cap", "arm-agent-forward", FORWARD_SEAT],
    ));
    let (presence, _) = half(&armed, "agent_brokering");
    let (forward, _) = half(&armed, "agent_forward");

    assert_eq!(ask(&door).await?, AGENT_FAILURE);
    served(
        &request_rows(&state, 1).await?[0],
        (&presence, &forward),
        "armed",
    );

    // Nothing is re-issued: the stored pair is the whole authority.
    let door = d.restart(&door).await?;
    assert_eq!(ask(&door).await?, AGENT_FAILURE);
    served(
        &request_rows(&state, 2).await?[1],
        (&presence, &forward),
        "after a restart",
    );

    cli_ok(&run_cli(&state, &["cap", "revoke", &presence]));
    assert_eq!(ask(&door).await?, AGENT_FAILURE);
    refused(&request_rows(&state, 3).await?[2], "a half revoked");

    // Nothing at startup re-arms it.
    let door = d.restart(&door).await?;
    assert_eq!(ask(&door).await?, AGENT_FAILURE);
    refused(
        &request_rows(&state, 4).await?[3],
        "a half revoked, after a restart",
    );

    // The owner's re-arm issues the missing half and reuses the live one.
    let rearmed = cli_ok(&run_cli(
        &state,
        &["cap", "arm-agent-forward", FORWARD_SEAT],
    ));
    let (presence_2, issued) = half(&rearmed, "agent_brokering");
    assert_eq!(issued, "issued");
    assert_ne!(presence_2, presence, "a revoked half is never reused");
    assert_eq!(
        half(&rearmed, "agent_forward"),
        (forward.clone(), "reused".into())
    );
    assert_eq!(ask(&door).await?, AGENT_FAILURE);
    served(
        &request_rows(&state, 5).await?[4],
        (&presence_2, &forward),
        "re-armed",
    );

    d.kill(&door).await?;
    Ok(())
}
