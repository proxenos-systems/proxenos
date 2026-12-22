// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! Pins for the shared rig's [`attach_spawned`] (owed/release-readiness/t13/122):
//! a failed attach kills and reaps its child before the error returns, and a
//! child that exits during the wait fails the attach at once. A wait that times
//! out says what it found (owed/release-readiness/t9/144), and a test body that
//! panics leaves no child behind ([`ReapOnDrop`], t13/123). A stand-in child
//! (`sleep`, `sh`) takes proxd's place, so the timing is the test's own and no
//! daemon start is involved. And pins for the rig's one macOS guest unpack
//! ([`clone_shared_macos_guest`](crate::common::clone_shared_macos_guest)):
//! each state dir gets its own whole copy, and a damaged shared unpack is made
//! again.

use crate::common::attach_spawned;
use crate::isolated::ReapOnDrop;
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
async fn a_timed_out_wait_says_what_it_found() -> Result<()> {
    let dir = TempDir::new()?;
    // One image unpacked to the end, one that was not.
    std::fs::create_dir(dir.path().join("macos-guest"))?;
    std::fs::write(dir.path().join("macos-guest").join(".hash"), "00")?;
    std::fs::create_dir(dir.path().join("base-image"))?;
    let mut child = Command::new("sleep")
        .arg("60")
        .stdin(Stdio::null())
        .spawn()?;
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
    let text = format!("{err:#}");
    for part in [
        "discovery file did not appear in 300ms (waited ",
        "; free space: ",
        " MiB; images in place: [\"macos-guest\"])",
    ] {
        anyhow::ensure!(text.contains(part), "no {part:?} in: {text}");
    }
    Ok(())
}

#[test]
fn a_panicking_body_leaves_no_live_child() -> Result<()> {
    // Entered, never driven: a running tokio runtime reaps the children that
    // were dropped unreaped, which would hide a guard that does not wait.
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()?;
    let _entered = runtime.enter();
    let child = Command::new("sleep")
        .arg("60")
        .stdin(Stdio::null())
        .spawn()?;
    let child = ReapOnDrop(child);
    let pid = child.id().context("the child has no pid")?.to_string();
    let body = std::panic::catch_unwind(std::panic::AssertUnwindSafe(move || {
        let _child = child;
        panic!("a test body's failed assertion");
    }));
    // As above: an unreaped zombie still answers `kill -0`.
    let signal = |signal: &str| {
        std::process::Command::new("kill")
            .args([signal, &pid])
            .stderr(Stdio::null())
            .status()
    };
    let still_there = signal("-0")?.success();
    if still_there {
        // Leave nothing behind whatever the verdict.
        let _ = signal("-KILL");
    }
    anyhow::ensure!(body.is_err(), "the body did not panic");
    anyhow::ensure!(
        !still_there,
        "the child was still running, or unreaped, after the body's panic"
    );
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
    // The child ended by itself: the kill that follows must not be blamed.
    anyhow::ensure!(
        !text.contains("killing or reaping proxd failed"),
        "a failed kill that never happened: {text}"
    );
    anyhow::ensure!(elapsed < PROMPT, "the attach took {elapsed:?}");
    Ok(())
}

/// A macOS build with an empty embedded guest image (CI's) has nothing to
/// share: the pins below say so and stop.
#[cfg(target_os = "macos")]
fn no_macos_guest_embedded(test: &str) -> bool {
    let empty = proxenos_sandbox::macos_guest_image::MACOS_GUEST_IMAGE_TARBALL.is_empty();
    if empty {
        eprintln!("skipping {test}: this build embeds no macOS guest image");
    }
    empty
}

#[cfg(target_os = "macos")]
#[test]
fn a_state_dir_gets_its_own_copy_of_the_shared_macos_guest() -> Result<()> {
    use proxenos_sandbox::macos_guest_image as guest;
    use std::os::unix::fs::MetadataExt as _;
    if no_macos_guest_embedded("a_state_dir_gets_its_own_copy_of_the_shared_macos_guest") {
        return Ok(());
    }
    let state = TempDir::new()?;
    crate::common::link_shared_images(state.path())?;
    let paths = guest::guest_image_paths(state.path());
    for path in [&paths.kernel, &paths.initrd, &paths.rootdisk] {
        let meta = std::fs::symlink_metadata(path)
            .with_context(|| format!("the rig left no {}", path.display()))?;
        // One link: a hard link into the shared unpack would pass as a file,
        // and a write through it would reach every other test's copy.
        anyhow::ensure!(
            meta.is_file() && meta.len() > 0 && meta.nlink() == 1,
            "{} is not the state dir's own file",
            path.display()
        );
    }
    // What proxd asks at startup: with the rig's copy there it unpacks nothing.
    let outcome = guest::unpack_if_needed(state.path())?;
    anyhow::ensure!(
        matches!(outcome, proxenos_sandbox::UnpackOutcome::AlreadyCurrent),
        "proxd would unpack its own copy: {outcome:?}"
    );
    Ok(())
}

#[cfg(target_os = "macos")]
#[test]
fn a_shared_macos_guest_missing_a_file_is_unpacked_again() -> Result<()> {
    use crate::common::clone_shared_macos_guest_from;
    use proxenos_sandbox::macos_guest_image as guest;
    if no_macos_guest_embedded("a_shared_macos_guest_missing_a_file_is_unpacked_again") {
        return Ok(());
    }
    // A base of this test's own: it damages the shared unpack.
    let base = TempDir::new_in(env!("CARGO_TARGET_TMPDIR"))?;
    let copy_len = || -> Result<u64> {
        let state = TempDir::new()?;
        clone_shared_macos_guest_from(base.path().to_path_buf(), state.path())?;
        let rootdisk = guest::guest_image_paths(state.path()).rootdisk;
        Ok(std::fs::metadata(&rootdisk)
            .with_context(|| format!("no {}", rootdisk.display()))?
            .len())
    };
    let whole = copy_len()?;
    let hash = proxenos_types::hex(&guest::embedded_hash());
    let private = std::fs::read_dir(base.path())?
        .next()
        .context("the rig made no private directory in the base")??
        .path();
    let shared = guest::guest_image_paths(&private.join(hash)).rootdisk;

    std::fs::remove_file(&shared).with_context(|| format!("remove {}", shared.display()))?;
    anyhow::ensure!(copy_len()? == whole, "after a removed file");

    std::fs::File::options()
        .write(true)
        .open(&shared)?
        .set_len(whole / 2)?;
    anyhow::ensure!(copy_len()? == whole, "after a file cut short");
    Ok(())
}
