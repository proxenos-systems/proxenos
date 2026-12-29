// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! A real daemon's start with the join's own settings file, `join.toml`, and no
//! `[mesh]` table: the file alone turns the mesh on, and a file that cannot be used
//! refuses the start instead of being passed over.
//!
//! The daemon binds its mesh UDP socket on all interfaces, as in `join_e2e.rs`. The
//! file names no relay and no coordinator, so it dials nothing.
#![cfg(feature = "mesh")]

use std::path::Path;
use std::process::Stdio;
use std::time::{Duration, Instant};

use anyhow::{Context, Result, ensure};
use proxenos_mesh_cert::MeshRoot;
use sha2::Digest as _;

use crate::isolated::{isolated_daemon, isolated_proxd, state_tempdir};
use crate::join_e2e::Daemon;

/// What a start came to: the log, and whether the daemon ended by itself.
struct Start {
    log: String,
    refused: bool,
}

/// Start a daemon and wait until it refuses or is ready, which is after the mesh.
fn start(state_dir: &Path) -> Result<Start> {
    let scratch = tempfile::TempDir::new()?;
    let log_path = scratch.path().join("proxd.log");
    let log = std::fs::File::create(&log_path)?;
    let mut cmd = isolated_daemon(state_dir, scratch.path())?;
    cmd.args(["--log-level", "info", "--backend", "memory"])
        .env("PROXENOS_POOL_PROBE_INTERVAL", "86400")
        .env("NO_COLOR", "1")
        .stdin(Stdio::null())
        .stdout(Stdio::from(log.try_clone()?))
        .stderr(Stdio::from(log));
    let mut daemon = Daemon(cmd.spawn().context("spawn the daemon")?);
    let deadline = Instant::now() + Duration::from_secs(120);
    loop {
        let ended = daemon.0.try_wait()?;
        let log = std::fs::read_to_string(&log_path)?;
        if let Some(status) = ended {
            ensure!(
                !status.success(),
                "the daemon ended without an error:\n{log}"
            );
            return Ok(Start { log, refused: true });
        }
        if log.contains("ready state_dir=") {
            return Ok(Start {
                log,
                refused: false,
            });
        }
        ensure!(Instant::now() < deadline, "no answer in 120 s:\n{log}");
        std::thread::sleep(Duration::from_millis(100));
    }
}

#[test]
fn a_join_file_turns_the_mesh_on_or_refuses_the_start() -> Result<()> {
    let (_parent, state) = state_tempdir()?;
    let state_dir = state.path();
    let scratch = tempfile::TempDir::new()?;
    let made = isolated_proxd(state_dir, scratch.path())
        .arg("identity")
        .stdin(Stdio::null())
        .output()?;
    ensure!(
        made.status.success(),
        "INSTRUMENT: proxd identity: {made:?}"
    );

    let root = MeshRoot::generate().root_public_sec1();
    let hash = |bytes: &[u8]| proxenos_types::hex(&sha2::Sha256::digest(bytes));
    let join_file = state_dir.join("join.toml");
    let name = join_file.display().to_string();
    let ours = format!("root_sha256 = \"{}\"\n", hash(&root));

    // The mesh is on, so the root key is required, as with a [mesh] table.
    std::fs::write(&join_file, &ours)?;
    let start_1 = start(state_dir)?;
    ensure!(
        start_1.refused && start_1.log.contains("root-pub.sec1"),
        "no root key: {}",
        start_1.log
    );

    std::fs::write(state_dir.join("mesh").join("root-pub.sec1"), &root)?;
    for (what, text) in [
        (
            "another root",
            format!("root_sha256 = \"{}\"\n", hash(b"another")),
        ),
        ("an unknown key", format!("{ours}serve_ssh = true\n")),
    ] {
        std::fs::write(&join_file, text)?;
        let refused = start(state_dir)?;
        ensure!(
            refused.refused && refused.log.contains(&name) && refused.log.contains("proxd leave"),
            "{what}: {}",
            refused.log
        );
    }

    std::fs::write(&join_file, &ours)?;
    let up = start(state_dir)?;
    ensure!(
        !up.refused && up.log.contains("mesh_started"),
        "its own root: {}",
        up.log
    );
    ensure!(
        up.log.contains("coordinators_from=\"the default\"")
            && up.log.contains("entitlement_from=\"the default\""),
        "the line on the sources: {}",
        up.log
    );
    Ok(())
}
