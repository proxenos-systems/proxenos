// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! A `proxd` run to its exit, isolated, for the tests that need one on EVERY
//! platform (the join ceremony's startup-lock and identity e2e), and the
//! nested state dir every proxd-starting test uses (`state_tempdir`). Not in
//! `common`, which is unix-only; `common` re-exports `state_tempdir`.

use std::path::Path;

use anyhow::{Context, Result};
use tempfile::TempDir;

/// A `proxd` command for a test that runs it to its exit (a startup refusal,
/// a join-ceremony step), isolated the way [`LiveDaemon`]'s spawns are: the
/// inherited environment stays (a cleared one can lose what the binary needs
/// to start at all, on Windows the system paths), but every inherited
/// `PROXENOS_*` variable is removed so nothing of the developer's or the
/// runner's leaks in; HOME, TMPDIR and XDG_RUNTIME_DIR point at `scratch`; the
/// backend doctor is skipped; and on Windows the daemon names a pipe of its
/// own (`TEST_PIPE_NAME_ENV`), so a daemon already on the runner's default
/// pipe cannot fail a run that reaches the early pipe check. The caller adds
/// its own arguments and environment after.
pub fn isolated_proxd(state_dir: &Path, scratch: &Path) -> std::process::Command {
    let mut cmd = std::process::Command::new(env!("CARGO_BIN_EXE_proxd"));
    for (key, _) in std::env::vars_os() {
        if key.to_string_lossy().starts_with("PROXENOS_") {
            cmd.env_remove(&key);
        }
    }
    cmd.arg("--state-dir")
        .arg(state_dir)
        .env("HOME", scratch)
        .env("TMPDIR", scratch)
        .env("XDG_RUNTIME_DIR", scratch)
        .env("PROXENOS_SKIP_BACKEND_DOCTOR", "1")
        .env("NO_COLOR", "1");
    #[cfg(windows)]
    {
        use std::sync::atomic::{AtomicU64, Ordering};
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let pipe = format!(
            r"\\.\pipe\proxenos-test-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        );
        cmd.env(proxenos_ipc::TEST_PIPE_NAME_ENV, pipe);
    }
    cmd
}

/// A state dir for a spawned daemon, made INSIDE its own temp dir (the pair
/// is returned parent first): the daemon's early lock sits beside its state
/// dir, so a bare temp dir as the state dir would leave the lock file behind
/// in `$TMPDIR` (rr-j2-rig-1, rr-j2-rig-5).
pub fn state_tempdir() -> Result<(TempDir, TempDir)> {
    let parent = TempDir::new().context("create the state dir's parent tempdir")?;
    let state_dir = TempDir::new_in(parent.path()).context("create the state tempdir")?;
    Ok((parent, state_dir))
}
