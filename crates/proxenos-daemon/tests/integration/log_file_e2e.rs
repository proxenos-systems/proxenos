// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! The daemon's log file (`--log-file` / `PROXENOS_LOG_FILE`, owed
//! release-readiness/t13/208) through a real `proxd`, on every platform: the
//! limit, the error that ends the daemon, and who writes neither.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::{Duration, Instant};

use anyhow::{Context, Result, bail, ensure};
use proxenos_store::EarlyLock;

use crate::isolated::{ReapOnDrop, isolated_daemon, isolated_proxd, new_state_dir, state_tempdir};

/// The limit of one file, as the user page and the changelog state it.
const LIMIT: u64 = 25 * 1024 * 1024;

const LOG_FILE: &str = "PROXENOS_LOG_FILE";

fn text(path: &Path) -> String {
    fs::read_to_string(path).unwrap_or_default()
}

fn names(folder: &Path) -> Vec<String> {
    let mut names: Vec<String> = fs::read_dir(folder)
        .into_iter()
        .flatten()
        .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    names
}

/// Start a daemon, with its log at `log` if given, and stop it once its
/// "ready" line is in `ready_in`. Returns what it wrote to stdout.
async fn run_until_ready(
    state_dir: &Path,
    scratch: &Path,
    log: Option<&Path>,
    ready_in: Option<&Path>,
) -> Result<String> {
    let stdout_path = scratch.join("stdout");
    let stderr_path = scratch.join("stderr");
    let mut cmd = isolated_daemon(state_dir, scratch)?;
    cmd.args(["--backend", "memory"])
        .env("PROXENOS_POOL_PROBE_INTERVAL", "86400")
        .stdin(Stdio::null())
        .stdout(fs::File::create(&stdout_path)?)
        .stderr(fs::File::create(&stderr_path)?);
    if let Some(log) = log {
        cmd.env(LOG_FILE, log);
    }
    if ready_in.is_some() {
        // Colours stay out of a file even where the environment allows them.
        cmd.env_remove("NO_COLOR");
    }
    let mut daemon = ReapOnDrop(tokio::process::Command::from(cmd).spawn()?);
    let ready_in = ready_in.unwrap_or(&stdout_path);
    let deadline = Instant::now() + Duration::from_secs(120);
    while !text(ready_in).contains(" ready ") {
        if let Some(status) = daemon.try_wait()? {
            bail!("the daemon exited ({status}): {}", text(&stderr_path));
        }
        ensure!(
            Instant::now() < deadline,
            "no ready line in 120 s: {}",
            text(ready_in)
        );
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    drop(daemon);
    Ok(text(&stdout_path))
}

/// The pin for the limit: a log one byte short of it is moved aside whole,
/// and the daemon's first lines begin a new one.
#[tokio::test]
async fn a_full_log_is_moved_aside_and_the_daemon_goes_on_in_a_new_one() -> Result<()> {
    let (_parent, state_dir) = state_tempdir()?;
    let scratch = tempfile::TempDir::new()?;
    let folder = scratch.path().join("logs");
    let log = folder.join("proxd.log");
    fs::create_dir(&folder)?;
    fs::File::create(&log)?.set_len(LIMIT - 1)?;

    let stdout = run_until_ready(state_dir.path(), scratch.path(), Some(&log), Some(&log)).await?;

    assert_eq!(names(&folder), ["proxd.log", "proxd.log.1"]);
    let older = folder.join("proxd.log.1");
    assert_eq!(fs::metadata(&older)?.len(), LIMIT - 1, "the full one");
    assert!(fs::metadata(&log)?.len() < LIMIT);
    assert!(
        !text(&log).contains('\u{1b}'),
        "no colour codes in the file"
    );
    assert_eq!(stdout, "", "the log is in the file only");
    Ok(())
}

/// Without the setting nothing changes: the log is on stdout. So it is, with
/// a warning, when the file cannot be opened; the reason is then kept beside
/// it too, because under launchd nobody sees stdout.
#[tokio::test]
async fn without_a_log_file_the_log_is_on_stdout() -> Result<()> {
    let (_parent, state_dir) = state_tempdir()?;
    let scratch = tempfile::TempDir::new()?;
    let warning = "the log file can't be opened";
    let stdout = run_until_ready(state_dir.path(), scratch.path(), None, None).await?;
    assert!(!stdout.contains(warning), "{stdout}");

    // A file where the folder should be.
    let blocker = scratch.path().join("blocker");
    fs::write(&blocker, "")?;
    let log = blocker.join("proxd.log");
    let stdout = run_until_ready(state_dir.path(), scratch.path(), Some(&log), None).await?;
    assert!(stdout.contains(warning), "{stdout}");

    // A folder where the file should be.
    let folder = scratch.path().join("logs");
    let log = folder.join("proxd.log");
    fs::create_dir_all(&log)?;
    let stdout = run_until_ready(state_dir.path(), scratch.path(), Some(&log), None).await?;
    assert!(stdout.contains(warning), "{stdout}");
    let kept = text(&folder.join("proxd.last-error.log"));
    assert!(kept.contains(warning), "{kept}");
    assert!(kept.contains("it is not a plain file"), "{kept}");
    Ok(())
}

/// The file cannot be opened, and stdout and stderr cannot be written either:
/// each line is dropped, and the daemon goes on. Its store is opened after the
/// first line, the warning about the file.
#[tokio::test]
async fn a_log_that_nothing_can_take_does_not_stop_the_daemon() -> Result<()> {
    let (_parent, state_dir) = state_tempdir()?;
    let scratch = tempfile::TempDir::new()?;
    let folder = scratch.path().join("logs");
    let log = folder.join("proxd.log");
    fs::create_dir_all(&log)?;
    let (reader, writer) = std::io::pipe()?;
    drop(reader);
    let mut cmd = isolated_daemon(state_dir.path(), scratch.path())?;
    cmd.args(["--backend", "memory"])
        .env("PROXENOS_POOL_PROBE_INTERVAL", "86400")
        .env(LOG_FILE, &log)
        .stdin(Stdio::null())
        .stdout(writer.try_clone()?)
        .stderr(writer);
    let mut daemon = ReapOnDrop(tokio::process::Command::from(cmd).spawn()?);
    let store = state_dir.path().join("state.db");
    let deadline = Instant::now() + Duration::from_secs(120);
    while !store.exists() {
        if let Some(status) = daemon.try_wait()? {
            bail!("the daemon ended ({status}): {:?}", names(&folder));
        }
        ensure!(Instant::now() < deadline, "no store in 120 s");
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    let kept = text(&folder.join("proxd.last-error.log"));
    assert!(kept.contains("the log file can't be opened"), "{kept}");
    Ok(())
}

/// What a tester meets first: a daemon that does not start. The error is
/// kept, one at a time however often launchd tries again.
#[test]
fn an_error_that_ends_the_start_is_kept_over_the_last_one() -> Result<()> {
    let parent = tempfile::TempDir::new()?;
    let state_dir = new_state_dir(parent.path());
    let scratch = tempfile::TempDir::new()?;
    let folder = scratch.path().join("logs");
    let start = |config: &str| -> Result<String> {
        fs::write(state_dir.join("config.toml"), config)?;
        let out = isolated_proxd(&state_dir, scratch.path())
            .args(["--backend", "memory", "--log-file"])
            .arg(folder.join("proxd.log"))
            .output()
            .context("run proxd")?;
        ensure!(!out.status.success(), "a broken config must stop the start");
        assert_eq!(names(&folder), ["proxd.last-error.log"]);
        Ok(text(&folder.join("proxd.last-error.log")))
    };
    let first = start("first = = broken\n")?;
    ensure!(first.contains("parse daemon config"), "{first}");
    ensure!(first.contains("line 1: "), "{first}");
    ensure!(!first.contains("broken"), "it shows the line: {first}");
    let second = start("\nsecond = = broken\n")?;
    ensure!(second.contains("line 2: "), "{second}");
    ensure!(!second.contains("line 1: "), "it was appended: {second}");
    Ok(())
}

/// The join ceremony's steps speak to a terminal: with the setting in their
/// environment, a failing one writes neither file. The daemon itself, refused
/// by the same held lock, is the control.
#[test]
fn a_failing_ceremony_step_writes_no_log_and_no_last_error() -> Result<()> {
    let (_parent, state_dir) = state_tempdir()?;
    let scratch = tempfile::TempDir::new()?;
    let folder: PathBuf = scratch.path().join("logs");
    let run = |args: &[&str]| -> Result<()> {
        let out = isolated_proxd(state_dir.path(), scratch.path())
            .args(["--backend", "memory"])
            .args(args)
            .env(LOG_FILE, folder.join("proxd.log"))
            .stdin(Stdio::null())
            .output()
            .context("run proxd")?;
        ensure!(!out.status.success(), "{args:?} must fail here");
        Ok(())
    };
    let _held = EarlyLock::acquire(state_dir.path())?;
    for step in [&["identity"][..], &["join", "no-such-file"], &["leave"]] {
        run(step)?;
        assert!(!folder.exists(), "{step:?}: {:?}", names(&folder));
    }
    run(&[])?;
    assert_eq!(names(&folder), ["proxd.last-error.log"], "the control");
    Ok(())
}
