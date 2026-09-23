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
//! hook names; and a graceful shutdown unlinks the socket.

use crate::common::*;
use anyhow::{Context as _, Result, ensure};
use prost::Message as _;
use proxenos_audit::{AuditLog as _, AuditQuery};
use proxenos_mesh_cert::MeshRoot;
use proxenos_proto::audit as audit_proto;
use std::os::unix::fs::{FileTypeExt as _, PermissionsExt as _};
use std::path::PathBuf;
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
    let state = TempDir::new()?;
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
        state,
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
