// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! The start-up check of the box clock (owed release-readiness/t8/05).
//!
//! Agora judges every member certificate at this box's clock, and a clock far
//! ahead at the start drops every member as expired, which does not heal
//! (README, "The box clock must be synced"). So on Linux `main` waits here,
//! before the boot snapshot is read and before anything binds, until the
//! kernel says that a time service has synchronised the clock. It waits 5
//! minutes at most and then starts anyway, with a loud warning: a box whose
//! clock is right but whose time service is down must not lose its relay.
//! While it waits, agora serves nobody.
//!
//! A box where the question cannot be answered starts at once, with a warning.
//! That is judged until the first "no": a box that has said so can tell, and a
//! later probe that fails (a busy box, the short last one) does not end the wait.
//! It is a check at the start only: a clock that steps later is not seen here.
//!
//! **A reload during the wait must not end agora.** A reload is a SIGHUP, whose
//! default action ends the process, and systemd takes that for a clean end:
//! `Restart=on-failure` does not bring the relay back. So the wait starts with
//! a SIGHUP listener registered ([`Reloads`]). The reload itself needs no
//! more, since the boot snapshot is read after the wait. The other signals
//! keep their default action: a stop ends agora at once, and a SIGUSR1 ends it
//! uncleanly, so systemd starts it again and it reads its new config.
//!
//! **The question is asked by a child process.** The system call behind it can
//! kill its caller, under a service unit whose system-call filter leaves the
//! call out ([`proxenos_ipc::clock_sync`]). So agora runs its own binary with
//! [`PROBE_ARG`], and the child answers by its exit code. A child that is
//! killed, or that does not end, is "cannot tell".

use std::process::{Command, Stdio};
use std::time::Duration;

use proxenos_ipc::ClockSync;
use tokio::time::Instant;

/// The one argument that makes this binary the probe child.
pub const PROBE_ARG: &str = "--clock-probe";

/// How long a start waits for the clock (the operator's choice; the length is
/// not measured).
const WAIT: Duration = Duration::from_secs(5 * 60);
/// The pause between two probes.
const PROBE_EVERY: Duration = Duration::from_secs(5);
/// How long one probe child may take, within what is left of [`WAIT`].
const CHILD_LIMIT: Duration = Duration::from_secs(5);
/// How often the wait says that it is still waiting.
const WARN_EVERY: Duration = Duration::from_secs(60);

/// The child's exit codes. No success code, and none that a panic, a usage
/// error or a shell gives, so nothing but the child's own answer reads as one.
const EXIT_SYNCED: i32 = 10;
const EXIT_UNSYNCED: i32 = 11;
const EXIT_UNKNOWN: i32 = 12;

/// The probe child's whole work: ask the kernel, and return the exit code.
pub fn probe_exit_code() -> i32 {
    match proxenos_ipc::clock_sync() {
        ClockSync::Synced => EXIT_SYNCED,
        ClockSync::Unsynced => EXIT_UNSYNCED,
        ClockSync::Unknown => EXIT_UNKNOWN,
    }
}

/// How the wait ended. Agora starts after each of them.
#[derive(Debug, PartialEq, Eq)]
enum Ended {
    Synced,
    CannotTell,
    GaveUp,
}

/// While it is held, a reload does not end agora (module docs). `main` holds it
/// until `run`, which registers a listener of its own, has ended.
pub struct Reloads {
    #[cfg(unix)]
    _listener: tokio::signal::unix::Signal,
}

impl Reloads {
    fn hold() -> std::io::Result<Self> {
        Ok(Self {
            #[cfg(unix)]
            _listener: tokio::signal::unix::signal(tokio::signal::unix::SignalKind::hangup())?,
        })
    }
}

/// Waits, on Linux, until the box clock is synchronised, for 5 minutes at most.
/// No other platform has the question, so agora starts there at once.
///
/// # Errors
/// The SIGHUP listener cannot be registered.
pub async fn wait_until_synchronised() -> std::io::Result<Reloads> {
    if !cfg!(target_os = "linux") {
        tracing::info!("the box clock is not checked on this platform");
        return Reloads::hold();
    }
    hold_reloads_and_wait(|limit| {
        // Not `current_exe`: its path is gone once an install replaces the file.
        let mut command = Command::new("/proc/self/exe");
        command
            .arg(PROBE_ARG)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        ask(command, limit)
    })
    .await
}

async fn hold_reloads_and_wait<F>(probe: impl FnMut(Duration) -> F) -> std::io::Result<Reloads>
where
    F: Future<Output = ClockSync>,
{
    let reloads = Reloads::hold()?;
    wait(probe).await;
    Ok(reloads)
}

/// The wait itself. `probe` gets the time it may take: never more than what is
/// left, so a slow probe does not lengthen the wait.
async fn wait<F>(mut probe: impl FnMut(Duration) -> F) -> Ended
where
    F: Future<Output = ClockSync>,
{
    let started = Instant::now();
    let deadline = started + WAIT;
    let mut warn_at = started;
    let mut said_no = false;
    loop {
        let left = deadline.saturating_duration_since(Instant::now());
        if left.is_zero() {
            tracing::warn!(
                "THE BOX CLOCK IS STILL NOT SYNCHRONISED after {} s: agora starts anyway. If the \
                 clock is far ahead, every member is refused as expired until agora is restarted \
                 at the right time. Repair this box's time service, then restart agora",
                WAIT.as_secs()
            );
            return Ended::GaveUp;
        }
        match probe(left.min(CHILD_LIMIT)).await {
            ClockSync::Synced => {
                tracing::info!("the box clock is synchronised");
                return Ended::Synced;
            }
            ClockSync::Unknown if !said_no => {
                tracing::warn!(
                    "the box clock was NOT CHECKED: this box refused the question, or did not \
                     answer it (a service unit's system-call filter can do that). If the clock is \
                     far ahead, every member is refused as expired until agora is restarted at the \
                     right time"
                );
                return Ended::CannotTell;
            }
            ClockSync::Unsynced => said_no = true,
            // The last answer was "no": a failed probe is no reason to start.
            ClockSync::Unknown => {}
        }
        let now = Instant::now();
        if now >= warn_at {
            tracing::warn!(
                "the box clock is not synchronised: agora serves nobody until it is, or for {} s \
                 more at most",
                deadline.saturating_duration_since(now).as_secs()
            );
            warn_at = now + WARN_EVERY;
        }
        tokio::time::sleep_until(deadline.min(now + PROBE_EVERY)).await;
    }
}

/// Runs one probe child for at most `limit` and reads its answer. A child that
/// cannot be started, or that has not ended by then, is `Unknown`; the latter
/// is killed.
async fn ask(mut command: Command, limit: Duration) -> ClockSync {
    let deadline = Instant::now() + limit;
    let Ok(mut child) = command.spawn() else {
        return ClockSync::Unknown;
    };
    loop {
        match child.try_wait() {
            Ok(Some(status)) => {
                return match status.code() {
                    Some(EXIT_SYNCED) => ClockSync::Synced,
                    Some(EXIT_UNSYNCED) => ClockSync::Unsynced,
                    // A child killed by a signal has no exit code.
                    _ => ClockSync::Unknown,
                };
            }
            Ok(None) if Instant::now() < deadline => {
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
            Ok(None) | Err(_) => {
                let _ = child.kill();
                // Reaped on a thread of its own: a child the kernel cannot end
                // yet must not hold the start.
                let _ = std::thread::Builder::new().spawn(move || child.wait());
                return ClockSync::Unknown;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;
    use std::sync::{Arc, Mutex};

    use super::*;

    #[derive(Clone, Default)]
    struct Journal(Arc<Mutex<Vec<u8>>>);

    impl std::io::Write for Journal {
        fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
            self.0.lock().expect("lock").extend_from_slice(bytes);
            Ok(bytes.len())
        }

        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }

    /// Runs the wait on paused time, under the shipped subscriber. The probe
    /// takes `takes` (no more than it is given) and answers from `script`,
    /// whose last answer repeats. Returns the end, the time it took, the
    /// number of probes and the journal's WARN lines.
    async fn run(takes: Duration, script: &[ClockSync]) -> (Ended, Duration, usize, Vec<String>) {
        let journal = Journal::default();
        let sink = journal.clone();
        let _guard =
            tracing::subscriber::set_default(crate::logging::subscriber(None, move || {
                sink.clone()
            }));
        let asked = RefCell::new(0);
        let started = Instant::now();
        let ended = wait(|limit| {
            let n = *asked.borrow();
            *asked.borrow_mut() += 1;
            async move {
                tokio::time::sleep(takes.min(limit)).await;
                script[n.min(script.len() - 1)]
            }
        })
        .await;
        let took = started.elapsed();
        let text = String::from_utf8(journal.0.lock().expect("lock").clone()).expect("UTF-8");
        let warned = text
            .lines()
            .filter(|line| line.contains(" WARN "))
            .map(str::to_owned)
            .collect();
        (ended, took, asked.into_inner(), warned)
    }

    #[tokio::test(start_paused = true)]
    async fn a_synchronised_clock_starts_agora_at_once() {
        let (ended, took, asked, warned) = run(Duration::ZERO, &[ClockSync::Synced]).await;
        assert_eq!((ended, took, asked), (Ended::Synced, Duration::ZERO, 1));
        assert!(warned.is_empty(), "{warned:?}");
    }

    #[tokio::test(start_paused = true)]
    async fn agora_starts_at_the_probe_that_finds_the_clock_synchronised() {
        let mut script = [ClockSync::Unsynced; 5];
        script[4] = ClockSync::Synced;
        let (ended, took, asked, warned) = run(Duration::ZERO, &script).await;
        assert_eq!((ended, took, asked), (Ended::Synced, PROBE_EVERY * 4, 5));
        assert_eq!(warned.len(), 1, "{warned:?}");
        assert!(warned[0].contains("serves nobody"), "{warned:?}");
    }

    /// The operator's choice: at the bound agora starts all the same, and says
    /// so loudly. A probe that uses all its time does not move the bound.
    #[tokio::test(start_paused = true)]
    async fn a_clock_that_never_synchronises_starts_agora_at_the_bound_with_a_warning() {
        for takes in [Duration::ZERO, Duration::from_secs(4), CHILD_LIMIT * 2] {
            let (ended, took, _, warned) = run(takes, &[ClockSync::Unsynced]).await;
            assert_eq!((ended, took), (Ended::GaveUp, WAIT), "a probe of {takes:?}");
            let (last, waiting) = warned.split_last().expect("a warning");
            assert!(last.contains("STILL NOT SYNCHRONISED"), "{last}");
            assert!((4..=5).contains(&waiting.len()), "{waiting:?}");
        }
    }

    #[tokio::test(start_paused = true)]
    async fn agora_starts_at_once_with_a_warning_when_the_box_cannot_tell() {
        let (ended, took, asked, warned) = run(Duration::ZERO, &[ClockSync::Unknown]).await;
        assert_eq!((ended, took, asked), (Ended::CannotTell, Duration::ZERO, 1));
        assert_eq!(warned.len(), 1, "{warned:?}");
        assert!(warned[0].contains("NOT CHECKED"), "{warned:?}");
    }

    /// A box that has said "no" can tell: a probe that fails after that neither
    /// starts agora early nor changes what it says at the bound.
    #[tokio::test(start_paused = true)]
    async fn a_failed_probe_after_a_no_does_not_end_the_wait() {
        use ClockSync::{Synced, Unknown, Unsynced};

        let (ended, took, asked, _) = run(Duration::ZERO, &[Unsynced, Unknown, Synced]).await;
        assert_eq!((ended, took, asked), (Ended::Synced, PROBE_EVERY * 2, 3));
        let (ended, took, _, warned) = run(Duration::ZERO, &[Unsynced, Unknown]).await;
        assert_eq!((ended, took), (Ended::GaveUp, WAIT));
        let last = warned.last().expect("a warning");
        assert!(last.contains("STILL NOT SYNCHRONISED"), "{last}");
    }

    #[cfg(unix)]
    fn shell(script: &str) -> Command {
        let mut command = Command::new("/bin/sh");
        command.args(["-c", script]);
        command
    }

    /// Real children, real time. SIGSYS is how a service unit's system-call
    /// filter kills one.
    #[cfg(unix)]
    #[tokio::test]
    async fn only_the_childs_own_codes_are_an_answer() {
        for (script, want) in [
            ("exit 10", ClockSync::Synced),
            ("exit 11", ClockSync::Unsynced),
            ("exit 12", ClockSync::Unknown),
            ("exit 0", ClockSync::Unknown),
            ("exit 1", ClockSync::Unknown),
            ("kill -s SYS $$", ClockSync::Unknown),
        ] {
            let got = ask(shell(script), Duration::from_secs(30)).await;
            assert_eq!(got, want, "{script}");
        }
        let absent = Command::new("/nonexistent/proxenos-agora");
        assert_eq!(
            ask(absent, Duration::from_secs(30)).await,
            ClockSync::Unknown
        );
    }

    /// The child holds the only writing end of a pipe, so the pipe's end is the
    /// child's end.
    #[cfg(unix)]
    #[tokio::test]
    async fn a_child_that_does_not_end_is_killed_and_cannot_tell() {
        use std::io::Read as _;

        let (mut reader, writer) = std::io::pipe().expect("pipe");
        let mut command = shell("exec sleep 60");
        command.stdout(writer);
        let started = std::time::Instant::now();
        let got = ask(command, Duration::from_millis(300)).await;
        assert_eq!(got, ClockSync::Unknown);
        let took = started.elapsed();
        assert!(
            (Duration::from_millis(300)..Duration::from_secs(20)).contains(&took),
            "{took:?}"
        );
        let gone = tokio::task::spawn_blocking(move || reader.read_to_end(&mut Vec::new()));
        tokio::time::timeout(Duration::from_secs(30), gone)
            .await
            .expect("the child is gone")
            .expect("the reader's task")
            .expect("the pipe");
    }

    /// Real signals to a real process: this test runs itself once more, as the
    /// one that waits. After the reload it is asked for a sign of life, which it
    /// gives a second later, and only then is the stop sent: of two signals sent
    /// back to back, macOS can report the second as the one that ended it.
    #[cfg(unix)]
    #[tokio::test]
    async fn a_reload_during_the_wait_does_not_end_agora_and_a_stop_does() {
        use std::io::{BufRead as _, Write as _};
        use std::os::unix::process::ExitStatusExt as _;

        const WAITS: &str = "PROXENOS_AGORA_TEST_WAITS_FOR_THE_CLOCK";
        if std::env::var_os(WAITS).is_some() {
            let _reloads = hold_reloads_and_wait(|_| async {
                eprintln!("waiting");
                let asked = || std::io::stdin().read_line(&mut String::new());
                let asked = tokio::task::spawn_blocking(asked).await;
                asked.expect("the reader's task").expect("stdin");
                tokio::time::sleep(Duration::from_secs(1)).await;
                eprintln!("still waiting");
                // Its own end, should no signal end it.
                tokio::time::sleep(Duration::from_secs(30)).await;
                ClockSync::Synced
            })
            .await;
            return;
        }
        let mut waits = Command::new(std::env::current_exe().expect("this test binary"))
            .args(["--exact", "--nocapture"])
            .arg("clock::tests::a_reload_during_the_wait_does_not_end_agora_and_a_stop_does")
            .env(WAITS, "1")
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .spawn()
            .expect("the process that waits");
        let stderr = waits.stderr.take().expect("piped");
        let mut lines = std::io::BufReader::new(stderr).lines();
        let mut says = |what: &str| lines.any(|line| line.expect("UTF-8") == what);
        assert!(says("waiting"), "it ended early: {:?}", waits.wait());
        let pid = waits.id();
        let send = |signal: &str| {
            let sent = shell(&format!("kill -s {signal} {pid}")).status();
            assert!(sent.expect("sh").success());
        };
        send("HUP");
        // Fails if the reload has ended it; then no sign of life comes either.
        let _ = waits.stdin.take().expect("piped").write_all(b"\n");
        let lives = says("still waiting");
        assert!(lives, "the reload ended it: {:?}", waits.wait());
        send("TERM");
        let ended = waits.wait().expect("its end");
        assert_eq!(ended.signal(), Some(15), "SIGTERM's number: {ended:?}");
    }
}
