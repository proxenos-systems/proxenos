// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! The join ceremony's base part through the real binary, on every platform:
//! `proxd identity`, then `proxd join` with the block on standard input, then
//! a REAL daemon start that loads what the join installed (on Windows this
//! proves the trust files and the mesh directory pass the daemon's own
//! custody reader), whose `capability key loaded` line carries the words
//! `identity` printed. While that daemon runs, `join` and `leave` refuse with
//! every file unchanged; after it stops, `leave` removes the trust files and
//! the next start refuses for the missing root, as `leave` says it will.
//!
//! The daemon started here binds its mesh UDP socket on all interfaces (a
//! real proxd has no loopback-only mode for it; J1's finding): no relay and
//! no peer is configured, so it dials nothing.
#![cfg(feature = "mesh")]

use std::io::Write as _;
use std::path::Path;
use std::process::Stdio;
use std::time::{Duration, Instant};

use anyhow::{Context, Result, bail, ensure};
use base64::Engine as _;
use prost::Message as _;
use proxenos_mesh_cert::{CertPayload, MeshRoot};
use sha2::Digest as _;

use crate::isolated::{isolated_daemon, isolated_proxd, state_tempdir};

/// Kills the daemon when the test ends, however it ends.
pub struct Daemon(pub std::process::Child);

impl Drop for Daemon {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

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

fn hex32(text: &str) -> Result<[u8; 32]> {
    let bytes: Vec<u8> = (0..text.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&text[i..i + 2], 16))
        .collect::<Result<_, _>>()?;
    bytes
        .try_into()
        .map_err(|_| anyhow::anyhow!("not 32 bytes: {text}"))
}

fn now_unix() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs()
}

/// A snapshot under `root` naming this machine and one other.
fn snapshot(root: &MeshRoot, endpoint_id: [u8; 32], capability_pubkey: [u8; 32]) -> Vec<u8> {
    let cert = |uuid: &str, endpoint: [u8; 32], cap: [u8; 32]| {
        root.mint(CertPayload {
            endpoint_id: endpoint.to_vec(),
            device_uuid: uuid.into(),
            user_id: "u".into(),
            role: "member".into(),
            chain_depth: 1,
            allowed_routes: vec![],
            not_after_unix: now_unix() + 30 * 24 * 3600,
            format_version: 0,
            capability_pubkey: cap.to_vec(),
            transport_key_kind: 0,
            not_before_unix: 0,
            key_provenance: 0,
            issuer_key_sec1: vec![],
        })
        .unwrap()
    };
    let other = |seed: u8| proxenos_mesh_cert::CapabilityKey::from_seed(&[seed; 32]).public_bytes();
    let certs = [
        cert(
            "00000000-0000-4000-8000-00000000aaaa",
            endpoint_id,
            capability_pubkey,
        ),
        cert("00000000-0000-4000-8000-000000000001", other(1), other(2)),
    ];
    root.sign_snapshot(1, &certs, &[]).unwrap().encode_to_vec()
}

/// Run a ceremony step to its exit, with `stdin` written to it.
fn step(
    state_dir: &Path,
    scratch: &Path,
    args: &[&str],
    stdin: &str,
) -> Result<std::process::Output> {
    let mut cmd = isolated_proxd(state_dir, scratch);
    cmd.args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut child = cmd.spawn().context("spawn proxd")?;
    let written = child
        .stdin
        .take()
        .context("piped stdin")?
        .write_all(stdin.as_bytes());
    // A step that refuses can end before it has read its input. Its answer is what
    // counts, not our broken pipe.
    if let Err(e) = written
        && e.kind() != std::io::ErrorKind::BrokenPipe
    {
        return Err(e.into());
    }
    child.wait_with_output().context("wait for proxd")
}

fn text(out: &std::process::Output) -> String {
    format!(
        "{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    )
}

fn files(dir: &Path) -> Vec<(String, Vec<u8>)> {
    let mut out: Vec<_> = std::fs::read_dir(dir)
        .unwrap()
        .map(|e| {
            let e = e.unwrap();
            (
                e.file_name().to_string_lossy().into_owned(),
                std::fs::read(e.path()).unwrap_or_default(),
            )
        })
        .collect();
    out.sort();
    out
}

#[test]
fn a_joined_machine_starts_on_what_the_join_installed() -> Result<()> {
    let (_state_parent, state) = state_tempdir()?;
    let state_dir = state.path();
    let scratch = tempfile::TempDir::new()?;
    let mesh = state_dir.join("mesh");

    // 1. The identity: the keys, and the words the daemon must later print.
    let out = step(state_dir, scratch.path(), &["identity"], "")?;
    ensure!(out.status.success(), "identity: {}", text(&out));
    let shown = String::from_utf8_lossy(&out.stdout).into_owned();
    let entry: serde_json::Value = serde_json::from_str(
        shown
            .lines()
            .find(|l| l.starts_with('{'))
            .context("the identity line")?,
    )?;
    let words = shown
        .lines()
        .skip_while(|l| !l.contains("eight words"))
        .map(str::trim)
        .find(|l| !l.is_empty() && !l.contains("eight words"))
        .context("the words line")?
        .to_string();
    let endpoint_id = hex32(entry["endpoint_id"].as_str().context("endpoint_id")?)?;
    let capability = hex32(
        entry["capability_pubkey"]
            .as_str()
            .context("capability_pubkey")?,
    )?;

    // 2. The phone's side: a root and a snapshot naming this machine.
    let root = MeshRoot::generate();
    let root_pub = root.root_public_sec1();
    let snapshot = snapshot(&root, endpoint_id, capability);
    let fingerprint = proxenos_types::hex(&sha2::Sha256::digest(&root_pub)[..8]);
    let b64 = |b: &[u8]| base64::engine::general_purpose::STANDARD.encode(b);
    let block = format!(
        "proxenos-join v1\nroot-pub {}\nsnapshot {}\n",
        b64(&root_pub),
        b64(&snapshot)
    );
    std::fs::write(
        state_dir.join("config.toml"),
        "[mesh]\nverifier_policy = \"allow-dev-software\"\nrelay_urls = []\nlan_discovery = false\n",
    )?;

    // 3. The join, unattended.
    let out = step(
        state_dir,
        scratch.path(),
        &["join", "-", "--root-fingerprint", &fingerprint],
        &block,
    )?;
    ensure!(out.status.success(), "join: {}", text(&out));
    ensure!(
        text(&out).contains("Joined."),
        "join's report: {}",
        text(&out)
    );

    // 4. A real daemon loads it.
    let log_path = scratch.path().join("proxd.log");
    let log = std::fs::File::create(&log_path)?;
    let mut cmd = isolated_daemon(state_dir, scratch.path())?;
    cmd.args(["--log-level", "info", "--backend", "memory"])
        .env("PROXENOS_POOL_PROBE_INTERVAL", "86400")
        .stdin(Stdio::null())
        .stdout(Stdio::from(log.try_clone()?))
        .stderr(Stdio::from(log));
    let mut daemon = Daemon(cmd.spawn().context("spawn the daemon")?);
    let read_log = || plain(&std::fs::read_to_string(&log_path).unwrap_or_default());
    let deadline = Instant::now() + Duration::from_secs(120);
    let started = loop {
        let log = read_log();
        if let Some(line) = log.lines().find(|l| l.contains("mesh_started")) {
            break line.to_string();
        }
        if let Some(status) = daemon.0.try_wait()? {
            bail!("the daemon exited ({status}) before the mesh started:\n{log}");
        }
        ensure!(
            Instant::now() < deadline,
            "no mesh_started line in 120 s:\n{log}"
        );
        std::thread::sleep(Duration::from_millis(200));
    };
    ensure!(
        started.contains("epoch=1") && started.contains("members=2"),
        "the daemon did not install the join's snapshot: {started}"
    );
    let log = read_log();
    let loaded = log
        .lines()
        .find(|l| l.contains("capability key loaded"))
        .context("the capability key line")?;
    ensure!(
        loaded.contains(&format!("key_binding_words={words}")),
        "the daemon's words differ from identity's ({words}): {loaded}"
    );
    // The bytes, after the daemon judged them (a file it cannot read fails
    // above, not here).
    ensure!(std::fs::read(mesh.join("root-pub.sec1"))? == root_pub);
    ensure!(std::fs::read(mesh.join("snapshot.bin"))? == snapshot);

    // proxd saves its own copy of the list just after the start.
    let kept = mesh.join("snapshot.kept.bin");
    let deadline = Instant::now() + Duration::from_secs(120);
    while std::fs::read(&kept).ok().as_deref() != Some(snapshot.as_slice()) {
        ensure!(Instant::now() < deadline, "no {} in 120 s", kept.display());
        std::thread::sleep(Duration::from_millis(50));
    }

    // 5. While it runs, join and leave refuse and change nothing.
    let before = files(&mesh);
    for (args, input) in [
        (
            vec!["join", "-", "--root-fingerprint", fingerprint.as_str()],
            block.as_str(),
        ),
        (vec!["leave"], ""),
    ] {
        let out = step(state_dir, scratch.path(), &args, input)?;
        ensure!(
            !out.status.success() && text(&out).contains("is in use"),
            "{args:?} against a running daemon: {}",
            text(&out)
        );
        ensure!(
            files(&mesh) == before,
            "{args:?} changed the mesh directory"
        );
    }
    drop(daemon);

    // 6. Stopped, leave removes the join's files, and the next start refuses
    //    for the missing root, as leave's report says.
    let out = step(state_dir, scratch.path(), &["leave"], "")?;
    ensure!(out.status.success(), "leave: {}", text(&out));
    ensure!(
        text(&out).contains("still has a [mesh] table"),
        "{}",
        text(&out)
    );
    for name in [
        "root-pub.sec1",
        "snapshot.bin",
        "snapshot.kept.bin",
        "join-install.json",
    ] {
        ensure!(!mesh.join(name).exists(), "{name} survived leave");
    }
    ensure!(mesh.join("transport.key").exists() && mesh.join("capability.key").exists());
    let mut cmd = isolated_daemon(state_dir, scratch.path())?;
    cmd.args(["--backend", "memory"])
        .env("PROXENOS_POOL_PROBE_INTERVAL", "86400")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    let mut child = Daemon(cmd.spawn()?);
    let deadline = Instant::now() + Duration::from_secs(120);
    let status = loop {
        if let Some(status) = child.0.try_wait()? {
            break status;
        }
        ensure!(
            Instant::now() < deadline,
            "a daemon with [mesh] and no root kept running"
        );
        std::thread::sleep(Duration::from_millis(200));
    };
    ensure!(
        !status.success(),
        "a daemon with [mesh] and no root started"
    );
    Ok(())
}
