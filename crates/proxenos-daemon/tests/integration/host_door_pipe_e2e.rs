// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! gortyn/8.3 (P8-17, P8-18): the Windows host agent door through a REAL
//! `proxd` — `host_door_e2e`'s Windows twin, hermetic, on every push of the
//! `windows` lane.
//!
//! The daemon's pipe name is machine-global and fixed (`\\.\pipe\proxenos`),
//! and the lane's self-hosted runner is also a resident test-mesh seat whose
//! proxd holds that name — so this proxd serves a test-only name instead,
//! through `proxenos_ipc::host_pipe_name`'s dev-only seam
//! (`PROXENOS_TEST_PIPE_NAME`, compiled only into the test build by
//! `proxenos-ipc`'s `test-seams` feature; operator ruling 2026-10-14: a
//! test-only name, never a stopped seat). The test checks that seam itself:
//! the ready line must name ITS pipe.
//!
//! Configuration is `host_door_e2e`'s: a memory-backend `proxd` with a
//! relay-less, discovery-less `[mesh]` table and no snapshot (a deny-all
//! boot, so the LOCAL seat is unresolvable and the door starts), and one
//! client of the owner's account. It pins what only the daemon's own wiring
//! can show: the door is bound as the twin of the pipe the daemon serves; the
//! `proxenos*` pipes the daemon leaves are exactly the listeners
//! `runtime_dir_listeners` names (F-35's one list, the Windows arm); the
//! startup WARN names the door; and an unarmed door answers the owner's
//! client `SSH_AGENT_FAILURE` and writes its row.
//!
//! A real `proxd` runs the mesh here on Windows, so this test also holds the check
//! that `proxd` still gets an answer from WMI while it takes DLLs from the system
//! folder only (owed release-readiness/t9/168): the mesh asks WMI for the default
//! route, and WMI loads DLLs of its own.
//!
//! Windows has no SIGTERM, so the daemon ends by `kill`: the graceful drain is
//! not exercised here. The request row is committed before the door writes
//! its reply (`forward.rs`), so a kill after the reply cannot lose it.

use crate::isolated::ReapOnDrop;
use anyhow::{Context as _, Result, ensure};
use prost::Message as _;
use proxenos_audit::{AuditLog as _, AuditQuery, SqliteAuditLog};
use proxenos_mesh_cert::MeshRoot;
use proxenos_proto::audit as audit_proto;
use proxenos_store::Store;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::{Duration, Instant};
use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};

/// A canonical device uuid that is no seat's: the door binds, and every
/// request refuses, which is still an answer.
const FORWARD_SEAT: &str = "7d9c2a54-3b1e-4f6a-9c0d-2e8b1f4a6c35";
/// `SSH_AGENTC_REQUEST_IDENTITIES`, framed.
const REQUEST_IDENTITIES: [u8; 5] = [0, 0, 0, 1, 11];
/// `SSH_AGENT_FAILURE`, framed: an unarmed door's answer.
const AGENT_FAILURE: [u8; 5] = [0, 0, 0, 1, 5];

/// proxd's log with ANSI colour sequences removed. `NO_COLOR` is set, but a
/// Windows seat's log carries them even when written to a file (read on
/// mjolnir, 2026-10-14), so the match never depends on it.
fn plain(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\u{1b}' && chars.peek() == Some(&'[') {
            for c in chars.by_ref() {
                if c.is_ascii_alphabetic() {
                    break;
                }
            }
        } else {
            out.push(c);
        }
    }
    out
}

/// Every `\\.\pipe\` name that starts with `stem`, as full pipe paths —
/// listed, never opened (`proxenos_ipc::pipe_exists`'s method).
fn pipes_starting_with(stem: &str) -> Result<Vec<PathBuf>> {
    let mut found = Vec::new();
    for entry in std::fs::read_dir(r"\\.\pipe\").context("list the pipe namespace")? {
        let name = entry?.file_name();
        if let Some(name) = name.to_str()
            && name
                .to_ascii_lowercase()
                .starts_with(&stem.to_ascii_lowercase())
        {
            found.push(PathBuf::from(format!(r"\\.\pipe\{name}")));
        }
    }
    found.sort();
    Ok(found)
}

/// Whether WMI gives this account the default route, asked by a program without
/// `proxd`'s DLL setting: the same question as `proxd`'s. It is refused in an ssh
/// session without administrator rights, and there is no answer without a route.
fn wmi_knows_the_default_route() -> Result<bool> {
    let asked = std::process::Command::new(
        proxenos_ipc::system_dir()?.join(r"WindowsPowerShell\v1.0\powershell.exe"),
    )
    .args(["-NoProfile", "-NonInteractive", "-Command"])
    .arg(
        "$ErrorActionPreference = 'Stop'; \
         $r = @(Get-WmiObject -Class Win32_IP4RouteTable -Filter 'Destination=''0.0.0.0'''); \
         if ($r.Count -eq 0) { throw 'no default route' }",
    )
    .stdin(Stdio::null())
    .output()
    .context("start PowerShell")?;
    if !asked.status.success() {
        eprintln!(
            "WMI gives this account no default route: {}",
            String::from_utf8_lossy(&asked.stderr)
        );
    }
    Ok(asked.status.success())
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_pipe_door_binds_as_the_daemon_pipes_twin_and_refuses_unarmed() -> Result<()> {
    let (_state_parent, state) = crate::isolated::state_tempdir()?;
    let state_path = state.path().to_path_buf();
    let stem = format!("proxenos-e2e-door-{}", std::process::id());
    let pipe = PathBuf::from(format!(r"\\.\pipe\{stem}"));
    let door = proxenos_ipc::agent_door_pipe_name(&pipe).context("the pipe has a door twin")?;
    ensure!(
        pipes_starting_with(&stem)?.is_empty(),
        "a pipe named {stem}* already exists before the daemon starts"
    );

    // The state directory is taken into custody (owner + SYSTEM, gortyn/phase-8
    // review W44) BEFORE the seat's files are written, as an operator's first
    // proxd start would: a directory written into first refuses at the open.
    proxenos_store::Store::open(&state_path)
        .await
        .context("open the store")?
        .close()
        .await;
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
    let log_path = state_path.join("proxd-e2e.log");
    let log = std::fs::File::create(&log_path)?;
    let child = tokio::process::Command::new(env!("CARGO_BIN_EXE_proxd"))
        .arg("--state-dir")
        .arg(&state_path)
        .arg("--log-level")
        .arg("info,wmi=trace")
        .arg("--backend")
        .arg("memory")
        .env("PROXENOS_SKIP_BACKEND_DOCTOR", "1")
        .env("PROXENOS_POOL_PROBE_INTERVAL", "86400")
        .env(proxenos_ipc::TEST_PIPE_NAME_ENV, &pipe)
        .env("PROXENOS_SSH_AGENT_FORWARD_SEAT", FORWARD_SEAT)
        .env("NO_COLOR", "1")
        .stdout(Stdio::from(log.try_clone()?))
        .stderr(Stdio::from(log))
        .spawn()
        .context("spawn proxd")?;
    let mut child = ReapOnDrop(child);
    let read_log = |path: &Path| plain(&std::fs::read_to_string(path).unwrap_or_default());

    // The door binds late — after the mesh supervisor starts, before
    // "ready" — so the wait is for the ready line, then for the twin.
    let deadline = Instant::now() + Duration::from_secs(60);
    loop {
        if let Some(status) = child.try_wait()? {
            anyhow::bail!(
                "proxd exited ({status}) before it was ready; its log:\n{}",
                read_log(&log_path)
            );
        }
        let ready = read_log(&log_path)
            .lines()
            .any(|line| line.contains(" ready ") && line.contains("socket="));
        if ready && proxenos_ipc::pipe_exists(&door)? {
            break;
        }
        ensure!(
            Instant::now() < deadline,
            "no ready line and door pipe {} within 60 s; proxd's log:\n{}",
            door.display(),
            read_log(&log_path)
        );
        tokio::time::sleep(Duration::from_millis(200)).await;
    }
    let started = read_log(&log_path);
    // The seam is real: this daemon serves the test's pipe, not the seat's.
    ensure!(
        started.contains(&format!("socket={}", pipe.display())),
        "the ready line does not name the test pipe {} — is the test-seams \
         seam compiled into this proxd?\n{started}",
        pipe.display()
    );
    // P4-48's startup WARN, naming the seat and the door's pipe.
    let open = started
        .lines()
        .find(|line| line.contains("the host agent door is OPEN"))
        .with_context(|| format!("no door-OPEN line in proxd's log:\n{started}"))?;
    ensure!(
        open.contains(FORWARD_SEAT) && open.contains(&door.display().to_string()),
        "the door-OPEN line names neither the seat nor the pipe: {open}"
    );

    // F-35's one list, the Windows arm (P8-17): the daemon's `proxenos*`
    // pipes under this stem are exactly the listeners the list names.
    let mut listed = proxenos_ipc::runtime_dir_listeners(&pipe);
    listed.sort();
    assert_eq!(
        pipes_starting_with(&stem)?,
        listed,
        "the daemon's pipes are not exactly the owner-authority listeners the list names"
    );

    // The owner's client is admitted, and an unarmed door answers FAILURE.
    let answer = tokio::time::timeout(Duration::from_secs(10), async {
        let mut client = tokio::net::windows::named_pipe::ClientOptions::new().open(&door)?;
        client.write_all(&REQUEST_IDENTITIES).await?;
        let mut reply = [0u8; 5];
        client.read_exact(&mut reply).await?;
        std::io::Result::Ok(reply)
    })
    .await
    .context("the door did not answer within 10 s")??;
    assert_eq!(answer, AGENT_FAILURE, "an unarmed door refuses");

    // The `wmi` crate writes this line once WMI has handed it a row, and in `proxd`
    // only the question for the default route uses that crate.
    const WMI_ANSWERED: &str = "Got enumerator";
    let wmi_knows = wmi_knows_the_default_route();
    if matches!(wmi_knows, Ok(true)) {
        let deadline = Instant::now() + Duration::from_secs(60);
        while !read_log(&log_path).contains(WMI_ANSWERED) && Instant::now() < deadline {
            tokio::time::sleep(Duration::from_millis(200)).await;
        }
        // `proxd` reads the row after that line, and logs only a failure to. One
        // that takes longer than this is missed.
        tokio::time::sleep(Duration::from_secs(2)).await;
    }

    child.kill().await.context("stop proxd")?;
    let _ = child.wait().await;
    let store = Store::open(&state_path)
        .await
        .context("re-open the store")?;
    let audit = SqliteAuditLog::open(store.pool().clone())
        .await
        .context("open the audit log")?;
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

    // Last: a machine on which WMI does not answer must hide nothing of the door.
    if wmi_knows? {
        let log = read_log(&log_path);
        ensure!(
            log.contains(WMI_ANSWERED),
            "WMI gave proxd no answer within 60 s; proxd's log:\n{log}"
        );
        ensure!(
            !log.contains("failed to retrieve default route"),
            "proxd could not read WMI's answer; its log:\n{log}"
        );
    } else {
        // In CI the check must not vanish unseen.
        ensure!(
            std::env::var_os("CI").is_none(),
            "INSTRUMENT: WMI gives this account no default route"
        );
        eprintln!("skipping the check of proxd's own question to WMI");
    }
    Ok(())
}
