// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! `docs/future/0020` with two real daemons of one user: each has a state
//! directory of its own, both have the same runtime directory, so both want the
//! same socket. The second one does not start, says why, and makes no state
//! directory.

use anyhow::{Context, Result};

use crate::common::LiveDaemon;
use crate::isolated::isolated_proxd;

/// How much a refused start may print. launchd starts it again about every 10 s
/// and `selfhost`'s log on a Mac has no limit: 1 KiB each time is about 9 MB a
/// day, and the words themselves are about half of that.
const REFUSAL_LIMIT: usize = 1024;

#[tokio::test]
async fn a_second_daemon_leaves_the_first_ones_socket() -> Result<()> {
    let first = LiveDaemon::spawn().await?;
    // The rig's daemon has its state directory as its runtime directory.
    let runtime_dir = first.state_dir.path().to_owned();
    let tmp = tempfile::TempDir::new()?;
    let second_state = tmp.path().join("second-state");

    // At `info`, so that the start's own lines would show.
    let out = isolated_proxd(&second_state, &runtime_dir)
        .args(["--backend", "memory", "--log-level", "info"])
        // A backtrace, where the developer's shell asks for one, is no part of the words.
        .env_remove("RUST_BACKTRACE")
        .env_remove("RUST_LIB_BACKTRACE")
        .output()
        .context("run the second proxd")?;

    let text = String::from_utf8_lossy(&out.stderr);
    assert!(
        !out.status.success(),
        "the second daemon ended well: {text}"
    );
    assert!(
        text.contains("another program listens on the daemon's socket")
            && text.contains(&second_state.display().to_string()),
        "{text}"
    );
    let printed = out.stdout.len() + out.stderr.len();
    eprintln!("a refused start printed {printed} bytes");
    assert!(printed < REFUSAL_LIMIT, "{printed} bytes: {text}");
    assert!(
        !second_state.exists(),
        "a refused start makes no state directory"
    );

    // The first one still takes new clients at the path in its discovery file.
    let socket = std::fs::read_to_string(runtime_dir.join("socket-path"))?;
    proxenos_ipc::Connection::connect(std::path::Path::new(socket.trim_end()))
        .await
        .context("the first daemon still answers")?;
    Ok(())
}
