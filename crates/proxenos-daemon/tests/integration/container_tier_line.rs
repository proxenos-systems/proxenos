// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! What proxd's startup log says about Linux sandboxes, through the real
//! binary: a state directory too long for a micro-VM's sockets is named
//! (t7/07), and a proxd that runs as root says that this is not supported.
//! Linux-only: no other proxd has these lines.

use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use anyhow::{Context, Result, ensure};

use crate::common::{link_shared_images, require_live_sandbox};
use crate::isolated::{isolated_proxd, state_tempdir};

/// A running proxd, killed and reaped on drop.
struct Proxd(Child);

impl Drop for Proxd {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

/// Start proxd at `info` on `state_dir`, with no session bus to reach, as the
/// command that `how` makes of it, and return its log so far once each of
/// `needles` has appeared.
fn startup_log(
    state_dir: &Path,
    needles: &[&str],
    how: impl FnOnce(Command) -> Command,
) -> Result<String> {
    link_shared_images(state_dir)?;
    let scratch = tempfile::TempDir::new()?;
    let log = scratch.path().join("proxd.log");
    let mut proxd = Proxd(
        how(isolated_proxd(state_dir, scratch.path()))
            .args(["--log-level", "info", "--backend", "memory"])
            .env_remove("DBUS_SESSION_BUS_ADDRESS")
            .stdin(Stdio::null())
            // proxd logs to stdout.
            .stdout(std::fs::File::create(&log)?)
            .spawn()
            .context("spawn proxd")?,
    );
    let deadline = Instant::now() + Duration::from_secs(60);
    loop {
        let exited = proxd.0.try_wait()?;
        let text = std::fs::read_to_string(&log)?;
        // Whole lines only: the last one may still be being written.
        let whole = &text[..text.rfind('\n').map_or(0, |end| end + 1)];
        if needles.iter().all(|needle| whole.contains(needle)) {
            return Ok(whole.to_owned());
        }
        ensure!(
            exited.is_none() && Instant::now() < deadline,
            "not every one of {needles:?} was logged (proxd's exit: {exited:?}):\n{text}"
        );
        std::thread::sleep(Duration::from_millis(50));
    }
}

/// The state directory is 60 bytes: over a micro-VM's limit (54), and short
/// enough for the sockets proxd itself binds.
#[test]
fn a_state_dir_too_long_for_sandbox_sockets_is_named_at_startup() -> Result<()> {
    let (parent, _unused) = state_tempdir()?;
    let taken = parent.path().as_os_str().len() + 1;
    ensure!(taken < 60, "TMPDIR is too long for this test: {taken}");
    let state_dir = parent.path().join("s".repeat(60 - taken));
    std::fs::create_dir(&state_dir)?;
    const ABSENT: &str = "firecracker (micro-VM) tier ABSENT";
    let log = startup_log(&state_dir, &[ABSENT], |proxd| proxd)?;
    let line = log
        .lines()
        .find(|l| l.contains(ABSENT))
        .context("no line")?;
    ensure!(
        line.contains(" WARN ")
            && line.contains("/v.sock_52007 is ")
            && line.contains("Fix: start proxd with a shorter --state-dir."),
        "{line}"
    );
    Ok(())
}

/// `command` as root of a user namespace of its own, which maps this user to root.
fn as_root(command: Command) -> Command {
    let mut root = Command::new("unshare");
    root.args(["--user", "--map-root-user"])
        .arg(command.get_program())
        .args(command.get_args());
    for (name, value) in command.get_envs() {
        match value {
            Some(value) => root.env(name, value),
            None => root.env_remove(name),
        };
    }
    root
}

/// Root is not supported, and the start says so in a line of its own. A
/// start as an ordinary user does not.
#[test]
fn a_start_as_root_says_that_this_is_not_supported() -> Result<()> {
    let test_name = "a_start_as_root_says_that_this_is_not_supported";
    // The host itself is asked: on some, AppArmor refuses a user root in a
    // namespace of their own.
    let tried = as_root(Command::new("true")).output().context("unshare")?;
    let cannot = if rustix::process::geteuid().is_root() {
        Some("this test needs a user who is not root".to_owned())
    } else if !tried.status.success() {
        Some(format!("{tried:?}"))
    } else {
        None
    };
    if let Some(why) = cannot {
        require_live_sandbox(test_name, &why);
        eprintln!("skipping {test_name}: {why}");
        return Ok(());
    }
    const WARNING: &str = "proxd runs as root, which is not supported: only root could use it, \
                           and its micro-VMs would run without a memory limit on the host. Run \
                           it as your own user (the systemd --user unit that ships with it).";
    // The tier's line comes after the warning.
    let tier = ["firecracker (micro-VM) tier "];
    let warns = |text: String| {
        text.lines()
            .any(|l| l.contains(" WARN ") && l.contains(WARNING))
    };
    let (_parent, state_dir) = state_tempdir()?;
    ensure!(
        warns(startup_log(state_dir.path(), &tier, as_root)?),
        "root"
    );
    let (_parent, state_dir) = state_tempdir()?;
    ensure!(
        !warns(startup_log(state_dir.path(), &tier, |proxd| proxd)?),
        "an ordinary user"
    );
    Ok(())
}
