// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! Pins for the shared rig's [`attach_spawned`] (owed/release-readiness/t13/122):
//! a failed attach kills and reaps its child before the error returns, and a
//! child that exits during the wait fails the attach at once. A stand-in child
//! (`sleep`, `sh`) takes proxd's place, so the timing is the test's own and no
//! daemon start is involved.

use crate::common::attach_spawned;
use anyhow::{Context, Result, anyhow};
use std::process::Stdio;
use std::time::Duration;
use tempfile::TempDir;
use tokio::process::Command;
use tokio::time::Instant;

/// Far under the 30 s the rig gives proxd, far over a loaded runner's
/// scheduling noise.
const PROMPT: Duration = Duration::from_secs(10);

#[tokio::test]
async fn a_timed_out_attach_kills_and_reaps_the_child() -> Result<()> {
    let dir = TempDir::new()?;
    // No `kill_on_drop`, as the rig's proxd spawn: only the attach may end it.
    let mut child = Command::new("sleep")
        .arg("60")
        .stdin(Stdio::null())
        .spawn()?;
    let pid = child.id().context("the child has no pid")?.to_string();
    let started = Instant::now();
    let err = match attach_spawned(
        &mut child,
        &dir.path().join("socket-path"),
        Duration::from_millis(300),
    )
    .await
    {
        Ok(_) => return Err(anyhow!("attached to a child that wrote no discovery file")),
        Err(e) => e,
    };
    let elapsed = started.elapsed();
    // Asked BEFORE this test's own `try_wait`, which would reap a child that
    // was killed but not waited for: `kill -0` still finds an unreaped
    // zombie, so only a reap inside the attach reads as gone.
    let still_there = std::process::Command::new("kill")
        .args(["-0", &pid])
        .stderr(Stdio::null())
        .status()?
        .success();
    if child.try_wait()?.is_none() {
        // Leave nothing behind whatever the verdict.
        let _ = child.kill().await;
    }
    anyhow::ensure!(
        format!("{err:#}").contains("discovery file did not appear"),
        "unexpected error: {err:#}"
    );
    anyhow::ensure!(
        !still_there,
        "the child was still running, or unreaped, after the failed attach returned"
    );
    anyhow::ensure!(elapsed < PROMPT, "the attach took {elapsed:?}");
    Ok(())
}

#[tokio::test]
async fn a_child_that_exits_fails_the_attach_at_once() -> Result<()> {
    let dir = TempDir::new()?;
    let mut child = Command::new("sh")
        .args(["-c", "exit 7"])
        .stdin(Stdio::null())
        .spawn()?;
    let started = Instant::now();
    let err = match attach_spawned(
        &mut child,
        &dir.path().join("socket-path"),
        Duration::from_secs(30),
    )
    .await
    {
        Ok(_) => return Err(anyhow!("attached to a child that wrote no discovery file")),
        Err(e) => e,
    };
    let elapsed = started.elapsed();
    let text = format!("{err:#}");
    anyhow::ensure!(
        text.contains("exited before its discovery file appeared")
            && text.contains("exit status: 7"),
        "unexpected error: {text}"
    );
    anyhow::ensure!(elapsed < PROMPT, "the attach took {elapsed:?}");
    Ok(())
}
