// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! What becomes of a `proxenos-ssh dial` when its ssh goes away (owed
//! release-readiness/t13/81), end to end: stock OpenSSH, a real sshd, the
//! real client and two real `proxd`s over loopback iroh.
//!
//! `crates/proxenos-ssh/tests/dial_exit.rs` pins the dial process against a
//! stub daemon and a pipe the test closes. Here the pipe is the one OpenSSH
//! makes and closes, so the tests also hold who has its read end: ssh, or
//! under `ControlPersist` the master that outlives the dial's parent.
//!
//! DEFAULT-GATE, self-skipping (`host_tools_skip_reason`), never opt-in: CI's
//! `linux` job sets `PROXENOS_REQUIRE_SSH_TOOLS`, which fails a skip.
//!
//! No test searches for its dial. ssh runs a ProxyCommand that records its
//! own pid and then `exec`s the client, which keeps the pid and the pipes.

use super::g1::host_tools_skip_reason;
use super::rig::*;
use crate::common::{locate_proxenos_ssh_bin, serial_guard};
use anyhow::{Context as _, Result, anyhow, ensure};
use rustix::process::{Pid, Signal, kill_process, test_kill_process};
use std::path::PathBuf;
use std::process::Stdio;
use std::time::{Duration, Instant};
use tempfile::TempDir;
use tokio::io::{AsyncBufReadExt as _, BufReader};

/// How long a dial or an sshd session may outlive its ssh. A bound for a
/// loaded runner: without the watch the dial stays as long as the target is
/// silent, so a wide bound blurs nothing.
const GONE_WITHIN: Duration = Duration::from_secs(10);
/// How long a persisted master's dial must outlive its parent.
const PERSIST_HOLD: Duration = Duration::from_secs(3);
const BULK_BYTES: usize = 100_000_000;

/// The booted pair, a real sshd behind the target, and an ssh config whose
/// ProxyCommand records each dial's pid.
struct Rig {
    // Declared first, so dropped first: with the daemons gone every dial
    // ends, and with it a master that a failed test left behind.
    _pair: Pair,
    _sshd: LiveSshd,
    config: PathBuf,
    pids: PathBuf,
    dir: TempDir,
}

impl Rig {
    /// `None` where the host cannot stand the rig up (never in CI's `linux`
    /// job, where that fails instead).
    async fn boot() -> Result<Option<Self>> {
        if let Some(reason) = host_tools_skip_reason() {
            eprintln!("skip: {reason}");
            return Ok(None);
        }
        let Some(client) = locate_proxenos_ssh_bin() else {
            ensure!(
                std::env::var_os("PROXENOS_REQUIRE_SSH_TOOLS").is_none(),
                "PROXENOS_REQUIRE_SSH_TOOLS is set, but proxenos-ssh is not built beside proxd"
            );
            eprintln!("skip: proxenos-ssh is not built beside proxd (narrow -p run)");
            return Ok(None);
        };
        let user = std::env::var("USER").context("USER is unset")?;
        // Under /tmp: a control socket's path has about 100 bytes to live in,
        // and macOS's own temporary directory uses half of them.
        let dir = tempfile::Builder::new().prefix("pxks").tempdir_in("/tmp")?;
        let sshd = spawn_live_sshd(dir.path(), "").await?;
        let pair = boot_pair(client, sshd.port, &sshd.host_key_pub_contents).await?;
        let base = enable_derived_ssh_config(&pair, dir.path(), &sshd.client_key, &user).await?;

        let pids = dir.path().join("dial-pids");
        std::fs::write(&pids, "")?;
        // HOME as in `run_client`: `dial` reads the ssh include under it for
        // one warning line, and this machine's own include must not add one.
        let script = dir.path().join("dial.sh");
        std::fs::write(
            &script,
            format!(
                "echo $$ >> '{pids}'\nHOME='{state}'\nexport HOME\n\
                 exec '{client}' --state-dir '{state}' dial -- \"$1\"\n",
                pids = pids.display(),
                state = pair.dialer_state.display(),
                client = pair.client.display(),
            ),
        )?;
        // ssh keeps the first value it reads, so this ProxyCommand replaces
        // the one in the include, and everything else in there stands.
        let config = dir.path().join("recording_config");
        std::fs::write(
            &config,
            format!(
                "ProxyCommand /bin/sh '{}' %h\nInclude \"{}\"\n",
                script.display(),
                base.display()
            ),
        )?;
        Ok(Some(Self {
            _pair: pair,
            _sshd: sshd,
            config,
            pids,
            dir,
        }))
    }

    /// The pids of the dials started so far, oldest first.
    fn dials(&self) -> Result<Vec<Pid>> {
        std::fs::read_to_string(&self.pids)?
            .lines()
            .map(parse_pid)
            .collect()
    }

    fn only_dial(&self) -> Result<Pid> {
        let dials = self.dials()?;
        ensure!(dials.len() == 1, "one session, one dial: {dials:?}");
        Ok(dials[0])
    }

    fn ssh(&self, args: &[&str]) -> Result<tokio::process::Command> {
        let mut command = tokio::process::Command::new("ssh");
        command
            .arg("-F")
            .arg(&self.config)
            .args(args)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            // A file, not a pipe: the dial inherits it (under `ControlPersist`
            // ssh gives it /dev/null), and nobody reads while a session runs.
            .stderr(std::fs::File::create(self.dir.path().join("ssh.err"))?)
            .kill_on_drop(true);
        Ok(command)
    }

    fn ssh_stderr(&self) -> String {
        std::fs::read_to_string(self.dir.path().join("ssh.err")).unwrap_or_default()
    }

    /// A session whose target says one line, the pid of the sshd process
    /// serving it, and then nothing: `cat` waits on an input this test holds
    /// open, and ends with the session.
    async fn hold_silent_session(&self) -> Result<SilentSession> {
        let mut ssh = self
            .ssh(&["target", "exec /bin/sh -c 'echo $PPID; exec cat'"])?
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .context("spawn ssh")?;
        let mut stdout = BufReader::new(ssh.stdout.take().expect("piped stdout"));
        let mut line = String::new();
        tokio::time::timeout(PATIENCE, stdout.read_line(&mut line))
            .await
            .map_err(|_| anyhow!("the session did not start: {}", self.ssh_stderr()))??;
        let sshd = parse_pid(line.trim())
            .with_context(|| format!("the session's first line; ssh said {}", self.ssh_stderr()))?;
        Ok(SilentSession {
            ssh,
            sshd,
            dial: self.only_dial()?,
            _stdout: stdout,
        })
    }
}

struct SilentSession {
    /// Its stdin stays in here, open.
    ssh: tokio::process::Child,
    sshd: Pid,
    dial: Pid,
    _stdout: BufReader<tokio::process::ChildStdout>,
}

fn parse_pid(s: &str) -> Result<Pid> {
    s.parse()
        .ok()
        .and_then(Pid::from_raw)
        .ok_or_else(|| anyhow!("not a pid: {s:?}"))
}

/// Whether `pid` names a process. An ended process that nobody has reaped yet
/// reads as alive, and so does a pid that was freed and taken again. Either
/// can fail a test here that waits for "gone". Neither can pass one that
/// should fail: where a dial must be up, its session's own bytes say so too.
fn alive(pid: Pid) -> bool {
    test_kill_process(pid) != Err(rustix::io::Errno::SRCH)
}

async fn wait_gone(pid: Pid, what: &str) -> Result<()> {
    let deadline = Instant::now() + GONE_WITHIN;
    while alive(pid) {
        ensure!(
            Instant::now() < deadline,
            "{what} (pid {pid:?}) is still running after {GONE_WITHIN:?}"
        );
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    Ok(())
}

/// Signals the session's ssh, and nothing else, then requires the dial and the
/// target's sshd session to end by themselves.
async fn signalled_ssh_ends_its_dial(signal: Signal) -> Result<()> {
    let _serial = serial_guard().await;
    let Some(rig) = Rig::boot().await? else {
        return Ok(());
    };
    let mut session = rig.hold_silent_session().await?;
    ensure!(alive(session.dial), "the dial is up before the signal");
    ensure!(
        alive(session.sshd),
        "the sshd session is up before the signal"
    );

    // Not reaped yet, so the pid is still this ssh's.
    let ssh = session
        .ssh
        .id()
        .and_then(|id| Pid::from_raw(id as i32))
        .context("ssh ended before the signal")?;
    kill_process(ssh, signal)?;
    tokio::time::timeout(PATIENCE, session.ssh.wait())
        .await
        .map_err(|_| anyhow!("ssh outlived {signal:?}"))??;

    wait_gone(session.dial, "the dial").await?;
    wait_gone(session.sshd, "the target's sshd session").await
}

/// The defect: a SIGKILLed ssh signals nothing, and a dial that waits for the
/// target's next byte waits for as long as the target is silent.
///
/// The target must be silent here, or a late byte would end the dial by the
/// old path (a failed write) and the test would pass without the watch. The
/// remote `cat` writes nothing, and neither end sets an alive interval. The
/// proof is the splice that makes the relay ignore the watch: this test must
/// then fail.
#[tokio::test]
async fn a_killed_ssh_ends_its_dial_and_frees_the_target() -> Result<()> {
    signalled_ssh_ends_its_dial(Signal::KILL).await
}

/// The control: on SIGTERM ssh signals its ProxyCommand itself, so this holds
/// with or without the watch.
#[tokio::test]
async fn a_terminated_ssh_ends_its_dial() -> Result<()> {
    signalled_ssh_ends_its_dial(Signal::TERM).await
}

/// Under `ControlPersist` the ssh that started the dial exits and a forked
/// master keeps the connection. The dial's parent is gone while its session
/// is in use, so a watch on the parent would cut it.
#[tokio::test]
async fn a_persisted_master_keeps_its_dial_until_it_exits() -> Result<()> {
    let _serial = serial_guard().await;
    let Some(rig) = Rig::boot().await? else {
        return Ok(());
    };
    let control = format!("ControlPath={}", rig.dir.path().join("cm").display());

    let first = tokio::time::timeout(
        PATIENCE,
        rig.ssh(&[
            "-o",
            &control,
            "-o",
            "ControlMaster=yes",
            "-o",
            "ControlPersist=600",
            "target",
            "true",
        ])?
        .status(),
    )
    .await
    .map_err(|_| anyhow!("the first ssh did not return: {}", rig.ssh_stderr()))??;
    ensure!(first.success(), "the first ssh: {}", rig.ssh_stderr());
    let dial = rig.only_dial()?;

    tokio::time::sleep(PERSIST_HOLD).await;
    ensure!(
        alive(dial),
        "the dial ended {PERSIST_HOLD:?} after its parent, with the master still up"
    );
    let second = tokio::time::timeout(
        PATIENCE,
        rig.ssh(&["-o", &control, "target", "echo over-the-master"])?
            .stdout(Stdio::piped())
            .output(),
    )
    .await
    .map_err(|_| anyhow!("the second ssh did not return: {}", rig.ssh_stderr()))??;
    ensure!(
        second.status.success() && second.stdout == b"over-the-master\n",
        "the second ssh: {:?}, {}",
        second.stdout,
        rig.ssh_stderr()
    );
    ensure!(
        rig.only_dial()? == dial,
        "the master carried the second ssh"
    );

    let exit = tokio::time::timeout(
        PATIENCE,
        rig.ssh(&["-o", &control, "-O", "exit", "target"])?.status(),
    )
    .await
    .map_err(|_| anyhow!("ssh -O exit did not return: {}", rig.ssh_stderr()))??;
    ensure!(exit.success(), "ssh -O exit: {}", rig.ssh_stderr());
    wait_gone(dial, "the dial of a master that exited").await
}

/// The watch shares the pipe that carries the session's bytes. Every 8 bytes
/// of the payload differ, so a lost, repeated or moved chunk shows.
#[tokio::test]
async fn a_hundred_megabytes_cross_whole_each_way() -> Result<()> {
    let _serial = serial_guard().await;
    let Some(rig) = Rig::boot().await? else {
        return Ok(());
    };
    let mut payload = Vec::with_capacity(BULK_BYTES);
    for n in 0..(BULK_BYTES / 8) as u64 {
        payload.extend_from_slice(&n.to_le_bytes());
    }
    let (source, sink) = (rig.dir.path().join("down"), rig.dir.path().join("up"));
    std::fs::write(&source, &payload)?;

    let started = Instant::now();
    let down = format!("cat {}", source.display());
    let run = run_openssh("ssh", &rig.config, &["target", &down], b"").await?;
    ensure!(run.code == 0, "down: {}", run.stderr);
    ensure!(run.stdout == payload, "down: {} bytes", run.stdout.len());
    let down_took = started.elapsed();

    let started = Instant::now();
    let up = format!("cat > {}", sink.display());
    let run = run_openssh("ssh", &rig.config, &["target", &up], &payload).await?;
    ensure!(run.code == 0, "up: {}", run.stderr);
    let arrived = std::fs::read(&sink)?;
    ensure!(arrived == payload, "up: {} bytes", arrived.len());
    eprintln!(
        "100 MB down in {down_took:?}, up in {:?}",
        started.elapsed()
    );
    Ok(())
}
