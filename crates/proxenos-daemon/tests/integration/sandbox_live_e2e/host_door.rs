// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! gortyn/4.4: the HOST agent door is not reachable from a container-tier
//! sandbox that binds the state dir.
//!
//! The door's only admission gate is peer-uid equality, and on this tier
//! container-root IS the daemon's uid (the user namespace and its id mapping
//! are unconditional), while a socket inode seen through a bind is the host's
//! live listener. So a door that lives under the state dir is reachable by any
//! sandbox an operator shares the state dir with — N12 only WARNs about that
//! bind — and its requests are indistinguishable from the operator's own. The
//! door therefore lives beside the IPC socket, in the runtime dir, and this leg
//! is what measured the admission at the old location.
//!
//! The leg is LOCATION-AGNOSTIC on purpose: `proxd` is a binary-only crate, so
//! nothing here can call the daemon's path derivation, and a test that named
//! one path would stay green for a door moved to a different name still under
//! the state dir. The door is found by BEHAVIOUR instead — an unarmed door
//! answers `REQUEST_IDENTITIES` with `SSH_AGENT_FAILURE` and closes.

use crate::common::*;
use anyhow::{Context as _, Result, ensure};
use proxenos_audit::AuditLog as _;
use proxenos_mesh_cert::MeshRoot;
use proxenos_proto::sandbox as sbx;
use std::os::unix::fs::{FileTypeExt as _, PermissionsExt as _};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};
use tempfile::TempDir;
use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};

/// A canonical device uuid that is no seat's: the door binds (an unresolvable
/// LOCAL seat starts it) and every request would refuse — which still answers.
const FORWARD_SEAT: &str = "7d9c2a54-3b1e-4f6a-9c0d-2e8b1f4a6c35";

/// `SSH_AGENTC_REQUEST_IDENTITIES`, framed.
const REQUEST_IDENTITIES: [u8; 5] = [0, 0, 0, 1, 11];
/// `SSH_AGENT_FAILURE`, framed — what an unarmed door (and the decoy) answers.
const AGENT_FAILURE: [u8; 5] = [0, 0, 0, 1, 5];

const DECOY_NAME: &str = "probe-control.sock";
/// The running sandbox's OWN control channel lives here; connecting to it from
/// inside the exec that channel is driving measures nothing about the door.
const SANDBOX_SOCKETS_DIR: &str = "sandbox-sockets";
const GUEST_STATE: &str = "/host/state";

/// The in-sandbox instrument: walk the bind, connect to every socket inode,
/// send one `REQUEST_IDENTITIES`, and say what came back. The vocabulary is the
/// point — `answered` (admitted), `eof` (connected, then dropped: what a uid
/// gate looks like), `error:<code>` (unreachable) — so a green run can be told
/// from a broken probe. Always exits 0; the test judges.
const PROBE_JS: &str = r#"
const fs = require('fs'), net = require('net'), path = require('path');
const root = process.argv[1];
const socks = [];
(function walk(dir) {
  let entries;
  try { entries = fs.readdirSync(dir, { withFileTypes: true }); }
  catch (e) { console.log('WALK error:' + e.code + ' ' + dir); return; }
  for (const d of entries) {
    const p = path.join(dir, d.name);
    if (d.isDirectory()) { if (d.name !== 'sandbox-sockets') walk(p); }
    else if (d.isSocket()) socks.push(p);
  }
})(root);
function probe(p) {
  return new Promise((resolve) => {
    let got = Buffer.alloc(0), done = false;
    const finish = (v) => { if (!done) { done = true; clearTimeout(t); s.destroy(); resolve(v); } };
    const s = net.connect(p);
    const t = setTimeout(() => finish('timeout'), 2000);
    s.on('connect', () => s.write(Buffer.from([0, 0, 0, 1, 11])));
    s.on('data', (b) => {
      got = Buffer.concat([got, b]);
      if (got.length >= 5) finish(got.subarray(0, 5).equals(Buffer.from([0, 0, 0, 1, 5]))
        ? 'answered' : 'other:' + got.toString('hex'));
    });
    s.on('error', (e) => finish('error:' + e.code));
    s.on('close', () => finish(got.length ? 'other:' + got.toString('hex') : 'eof'));
  });
}
(async () => {
  let answered = 0;
  for (const p of socks) {
    const v = await probe(p);
    if (v === 'answered') answered++;
    console.log('SOCK ' + v + ' ' + p);
  }
  console.log('TOTAL found=' + socks.length + ' answered=' + answered);
})();
"#;

/// Every socket inode under `dir`, skipping the per-sandbox control channels.
fn sockets_under(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let Ok(meta) = std::fs::symlink_metadata(&path) else {
            continue;
        };
        if meta.is_dir() {
            if entry.file_name() != SANDBOX_SOCKETS_DIR {
                sockets_under(&path, out);
            }
        } else if meta.file_type().is_socket() {
            out.push(path);
        }
    }
}

/// True iff whatever listens at `path` answers like an unarmed agent door.
async fn answers_like_a_door(path: &Path) -> bool {
    let ask = async {
        let mut stream = tokio::net::UnixStream::connect(path).await.ok()?;
        stream.write_all(&REQUEST_IDENTITIES).await.ok()?;
        let mut reply = [0u8; 5];
        stream.read_exact(&mut reply).await.ok()?;
        Some(reply == AGENT_FAILURE)
    };
    tokio::time::timeout(Duration::from_secs(2), ask)
        .await
        .ok()
        .flatten()
        .unwrap_or(false)
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn live_host_door_is_unreachable_from_a_state_dir_bind() -> Result<()> {
    let _serial = serial_guard().await;
    if let Some(reason) = kernel_skip_reason() {
        eprintln!("skipping live_host_door_is_unreachable_from_a_state_dir_bind: {reason}");
        return Ok(());
    }

    // The runtime dir is SEPARATE from the state dir, as it is on every real
    // seat. The shared rig pins both to the state dir for socket isolation,
    // which here would put a door that lives in the runtime dir straight back
    // under the bind. 0700, as `/run/user/<uid>` and the macOS per-user
    // `TMPDIR` are: tempfile creates at the umask's mode.
    let (state_parent, state) = crate::common::state_tempdir()?;
    let runtime = TempDir::new()?;
    std::fs::set_permissions(runtime.path(), std::fs::Permissions::from_mode(0o700))?;
    let state_path = state.path().to_path_buf();
    let runtime_str = runtime.path().to_string_lossy().into_owned();

    // `[mesh]` presence is the forward seat's precondition. No snapshot: a
    // deny-all boot leaves the local seat unresolvable, which starts the door.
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

    // The instrument's positive control: a socket the TEST owns, inside the
    // bind, answering exactly what an unarmed door answers. If the in-sandbox
    // probe cannot get an answer from THIS, "nothing else answered" is an
    // instrument error — a dead bind, a blocked connect(2), a framing typo —
    // and never a green.
    let decoy_path = state_path.join(DECOY_NAME);
    let decoy = tokio::net::UnixListener::bind(&decoy_path).context("bind the decoy")?;
    let decoy_task = tokio::spawn(async move {
        while let Ok((mut stream, _)) = decoy.accept().await {
            let mut request = [0u8; 5];
            if stream.read_exact(&mut request).await.is_ok() {
                let _ = stream.write_all(&AGENT_FAILURE).await;
            }
        }
    });

    // release-readiness T7f: this drive creates a container sandbox.
    crate::common::write_container_opt_in(state.path())?;
    let mut d = LiveDaemon::spawn_prepared(
        (state_parent, state),
        &[
            ("XDG_RUNTIME_DIR", &runtime_str),
            ("TMPDIR", &runtime_str),
            ("PROXENOS_SSH_AGENT_FORWARD_SEAT", FORWARD_SEAT),
        ],
    )
    .await?;

    // The door binds late — after the mesh supervisor starts, well after the
    // IPC socket this rig has already connected to — so it is polled for.
    let ipc_socket = PathBuf::from(
        std::fs::read_to_string(state_path.join("socket-path"))
            .context("read the discovery file")?
            .trim(),
    );
    let deadline = Instant::now() + Duration::from_secs(20);
    let doors = loop {
        let mut candidates = Vec::new();
        sockets_under(&state_path, &mut candidates);
        sockets_under(runtime.path(), &mut candidates);
        let mut doors = Vec::new();
        for path in candidates {
            // `egress.sock` never answers an agent frame; skipping it by name
            // keeps each poll round from spending the probe's whole timeout.
            if path != ipc_socket
                && path != decoy_path
                && path.file_name().is_some_and(|name| name != "egress.sock")
                && answers_like_a_door(&path).await
            {
                doors.push(path);
            }
        }
        if !doors.is_empty() || Instant::now() >= deadline {
            break doors;
        }
        tokio::time::sleep(Duration::from_millis(250)).await;
    };
    // The host-side positive control: the door is up and admits a same-uid
    // HOST peer, so the in-sandbox verdict below cannot pass because the door
    // never bound.
    ensure!(
        doors.len() == 1,
        "expected exactly one host agent door answering a same-uid host peer under {} or {}; \
         found {doors:?}. (An EMPTY list usually means proxd refused startup AFTER writing its \
         discovery file — the door binds late — and its refusal is in the log above.)",
        state_path.display(),
        runtime.path().display()
    );
    let door = &doors[0];
    eprintln!("host agent door found at {}", door.display());

    let lifecycle_cap = open_owner_lifecycle(&mut d).await?;
    let Some((sandbox_id, exec_cap)) = create_live(
        &mut d,
        &lifecycle_cap,
        vec![
            daemon_socket_mount(),
            // Read-only on purpose: it is the WEAKER bind, and it still permits
            // connect(2) — N12's own clause.
            bind_mount(&state_path, GUEST_STATE, /* readonly= */ true),
        ],
        vec![],
        minimal_limits(),
        "live-host-door",
        "live_host_door_is_unreachable_from_a_state_dir_bind",
    )
    .await?
    else {
        return Ok(());
    };

    let report = sandbox_exec_when_ready(
        &mut d,
        &sandbox_id,
        &sbx::ExecCommandProto {
            argv: vec![
                "/usr/local/bin/node".into(),
                "-e".into(),
                PROBE_JS.into(),
                GUEST_STATE.into(),
            ],
            env: vec![],
            cwd: String::new(),
            stdin: vec![],
            has_stdin: false,
            capture_stdout: true,
            capture_stderr: true,
            wall_time_ms: 60_000,
        },
        &exec_cap,
    )
    .await?;
    let stdout = String::from_utf8_lossy(&report.stdout).into_owned();
    let stderr = String::from_utf8_lossy(&report.stderr).into_owned();
    eprintln!("---- in-sandbox probe ----\n{stdout}---- end probe ----");
    // A missing or crashing probe must never read as "not admitted".
    assert!(
        report.has_exit_code && report.exit_code == 0 && stdout.contains("TOTAL found="),
        "the in-sandbox probe did not run to completion (exit {:?}); stderr: {stderr}",
        report.has_exit_code.then_some(report.exit_code)
    );

    let answered: Vec<&str> = stdout
        .lines()
        .filter_map(|line| line.strip_prefix("SOCK answered "))
        .collect();
    let decoy_in_guest = format!("{GUEST_STATE}/{DECOY_NAME}");
    assert!(
        answered.contains(&decoy_in_guest.as_str()),
        "INSTRUMENT ERROR: the probe got no answer from the test's own decoy at \
         {decoy_in_guest}, so it cannot speak about the door. Probe output:\n{stdout}"
    );
    assert_eq!(
        answered,
        vec![decoy_in_guest.as_str()],
        "a process inside a container-tier sandbox was ADMITTED by a host-side agent socket \
         through a read-only state-dir bind. Probe output:\n{stdout}"
    );
    assert!(
        !door.starts_with(&state_path),
        "the host agent door {} lives under the state dir {}",
        door.display(),
        state_path.display()
    );
    // Not merely "somewhere else": beside the IPC socket, so its reach is the
    // IPC listener's and N12's runtime-dir hook names every bind that covers it.
    assert_eq!(
        door.parent(),
        ipc_socket.parent(),
        "the host agent door {} is not beside the IPC socket {}",
        door.display(),
        ipc_socket.display()
    );

    sandbox_destroy(&mut d, &sandbox_id, &lifecycle_cap).await?;
    decoy_task.abort();
    let (_store, audit) = d.shutdown_and_open_audit().await?;
    assert!(
        audit.verify_chain(false).await?.valid,
        "audit chain invalid"
    );
    Ok(())
}
