// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! What proxd's startup log says about the Linux sandbox tiers, through the
//! real binary: the container-tier line follows `[sandbox] allow_container`,
//! so an operator with the key off never reads the tier as on
//! (owed/release-readiness/t7/10), and a state directory too long for a
//! sandbox's sockets is named on both tiers (t7/07). Linux-only: no other
//! proxd has these tiers.

use std::path::Path;
use std::process::{Child, Stdio};
use std::time::{Duration, Instant};

use anyhow::{Context, Result, ensure};

use crate::common::{link_shared_images, write_container_opt_in};
use crate::isolated::{isolated_proxd, state_tempdir};

/// A running proxd, killed and reaped on drop.
struct Proxd(Child);

impl Drop for Proxd {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

/// Start proxd at `info` on `state_dir`, with no session bus to reach, and
/// return the first log line that holds each of `needles`, in their order, once
/// all have appeared.
fn startup_lines(state_dir: &Path, needles: &[&str]) -> Result<Vec<String>> {
    link_shared_images(state_dir)?;
    let scratch = tempfile::TempDir::new()?;
    let log = scratch.path().join("proxd.log");
    let mut proxd = Proxd(
        isolated_proxd(state_dir, scratch.path())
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
        let found: Option<Vec<String>> = needles
            .iter()
            .map(|needle| {
                text.split_inclusive('\n')
                    .find(|l| l.ends_with('\n') && l.contains(needle))
                    .map(str::to_owned)
            })
            .collect();
        if let Some(lines) = found {
            return Ok(lines);
        }
        ensure!(
            exited.is_none() && Instant::now() < deadline,
            "not every one of {needles:?} was logged (proxd's exit: {exited:?}):\n{text}"
        );
        std::thread::sleep(Duration::from_millis(50));
    }
}

/// The line's level too: INFO with the tier off, unless proxd runs as root,
/// and WARN with it on, since without a session bus the posture is degraded on
/// any host.
#[test]
fn the_startup_line_says_whether_the_container_tier_is_on() -> Result<()> {
    for (opt_in, field) in [
        (false, "container_tier=\"off (opt-in)\""),
        (true, "container_tier=\"on\""),
    ] {
        let (_parent, state_dir) = state_tempdir()?;
        if opt_in {
            write_container_opt_in(state_dir.path())?;
        }
        let line = startup_lines(state_dir.path(), &["container_tier="])?.remove(0);
        let warns = opt_in || line.contains("this daemon runs as root");
        let level = if warns { " WARN " } else { " INFO " };
        ensure!(
            line.contains(field) && line.contains(level),
            "allow_container {opt_in}: {line}"
        );
    }
    Ok(())
}

/// The state directory is 60 bytes: over both tiers' limits (39 for a
/// container with the inference channel, 54 for a micro-VM), and short enough
/// for the sockets proxd itself binds.
#[test]
fn a_state_dir_too_long_for_sandbox_sockets_is_named_at_startup() -> Result<()> {
    let (parent, _unused) = state_tempdir()?;
    let taken = parent.path().as_os_str().len() + 1;
    ensure!(taken < 60, "TMPDIR is too long for this test: {taken}");
    let state_dir = parent.path().join("s".repeat(60 - taken));
    std::fs::create_dir(&state_dir)?;
    write_container_opt_in(&state_dir)?;
    let lines = startup_lines(
        &state_dir,
        &[
            "native-Linux container tier: a sandbox that needs this socket is refused",
            "firecracker (micro-VM) tier ABSENT",
        ],
    )?;
    for (line, socket) in lines.iter().zip(["inference.sock", "v.sock_52007"]) {
        ensure!(
            line.contains(" WARN ")
                && line.contains(&format!("/{socket} is "))
                && line.contains("Fix: start proxd with a shorter --state-dir."),
            "{line}"
        );
    }
    Ok(())
}
