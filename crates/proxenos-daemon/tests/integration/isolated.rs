// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! A `proxd` run to its exit, isolated, for the tests that need one on EVERY
//! platform (the join ceremony's startup-lock and identity e2e), and the
//! nested state dir every proxd-starting test uses (`state_tempdir`). Not in
//! `common`, which is unix-only; `common` re-exports `state_tempdir`.

use std::io::Write as _;
use std::path::Path;
use std::time::{Duration, Instant};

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
    cmd.env(proxenos_ipc::TEST_PIPE_NAME_ENV, test_pipe_name());
    cmd
}

/// [`isolated_proxd`] for a daemon that is to run, or that ends only after it
/// has unpacked its images. On unix it finds the images that the test daemons
/// share, and does not unpack a guest and a base image of its own into `/tmp`.
pub fn isolated_daemon(state_dir: &Path, scratch: &Path) -> Result<std::process::Command> {
    #[cfg(unix)]
    crate::common::link_shared_images(state_dir)?;
    Ok(isolated_proxd(state_dir, scratch))
}

/// A daemon pipe name of the caller's own, for `TEST_PIPE_NAME_ENV`: no other
/// test's daemon and no live seat serves it.
#[cfg(windows)]
pub fn test_pipe_name() -> String {
    use std::sync::atomic::{AtomicU64, Ordering};
    static NEXT: AtomicU64 = AtomicU64::new(0);
    format!(
        r"\\.\pipe\proxenos-test-{}-{}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    )
}

/// A spawned child that is killed AND reaped when this drops, a panicking
/// test's unwind included. `kill_on_drop` kills without waiting, so proxd
/// could still be running as the test's `TempDir`s are deleted
/// (owed/release-readiness/t13/123, t9/40). Wrap the child at its spawn, and
/// let it drop before the dirs it writes into: declared after them as a
/// local, before them as a struct's field.
pub struct ReapOnDrop(pub tokio::process::Child);

impl std::ops::Deref for ReapOnDrop {
    type Target = tokio::process::Child;
    fn deref(&self) -> &Self::Target {
        &self.0
    }
}

impl std::ops::DerefMut for ReapOnDrop {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.0
    }
}

impl Drop for ReapOnDrop {
    fn drop(&mut self) {
        // Bounded, as `attach_spawned`'s kill; and it never panics, which
        // during a test's own panic would abort the process: `eprintln!`
        // panics when stderr cannot be written, so the words go by `writeln!`.
        const BOUND: Duration = Duration::from_secs(10);
        // Printed only beside a wait that failed: a child that is reaped needs no
        // word about its kill.
        let killed = self.0.start_kill();
        let deadline = Instant::now() + BOUND;
        loop {
            match self.0.try_wait() {
                Ok(Some(_)) => return,
                Ok(None) if Instant::now() < deadline => {
                    std::thread::sleep(Duration::from_millis(20));
                }
                Ok(None) => {
                    let _ = writeln!(
                        std::io::stderr(),
                        "a spawned child was not reaped within {BOUND:?} (kill: {killed:?})"
                    );
                    return;
                }
                Err(e) => {
                    let _ = writeln!(
                        std::io::stderr(),
                        "a spawned child may still run: wait: {e} (kill: {killed:?})"
                    );
                    return;
                }
            }
        }
    }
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

/// A state directory in custody inside `tmp`, for a test that puts a file in
/// it before the run: on Windows the file inherits the owner-only DACL, without
/// which proxd refuses to read a `config.toml` there. A state directory that
/// already holds a file is accepted only in custody, too.
pub fn new_state_dir(tmp: &Path) -> std::path::PathBuf {
    let state_dir = tmp.join("state");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::create_dir(&state_dir).unwrap();
        std::fs::set_permissions(&state_dir, std::fs::Permissions::from_mode(0o700)).unwrap();
    }
    #[cfg(windows)]
    {
        let account = proxenos_ipc::current_process_user_sid().unwrap();
        proxenos_ipc::create_owner_only_dir(&state_dir, &account).unwrap();
    }
    state_dir
}
