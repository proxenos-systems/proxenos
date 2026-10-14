// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! The helper dies with proxd (#647's review, F4; its delta review, D5/D6).
//! proxd runs `sign` as the leader of its own process group
//! (`approval/runner.rs`, `process_group(0)`) and kills that group at its
//! deadline, so the PIN prompt the helper started goes too. A proxd that dies
//! ABRUPTLY (SIGKILL, a crash, an abort) runs no kill, and a group signal to
//! proxd's own group no longer reaches the helper: the prompt would stay on
//! the desktop collecting a PIN for nobody.
//!
//! So proxd passes its pid ([`PARENT_PID_ENV`], the same name as
//! `runner.rs`'s), and `sign` checks its parent against it: already
//! different at startup — proxd died before the helper looked — and the
//! helper exits before any prompt; different later, and it kills its whole
//! group, itself and the prompt, which inherits the group. Without the pid (a
//! hand run from a shell, whose job group is the shell's) nothing is armed.
//! Polled, not `PR_SET_PDEATHSIG`: the death signal would end only the helper
//! (the prompt is its child, not proxd's), and reaching the prompt needs
//! `unsafe` in a `pre_exec`; this crate has none.

use std::time::Duration;

/// proxd's pid, as `runner.rs` passes it.
pub(crate) const PARENT_PID_ENV: &str = "PROXENOS_APPROVAL_PARENT_PID";

/// How often the parent is checked: a prompt outlives proxd by at most this.
pub(crate) const POLL: Duration = Duration::from_millis(100);

/// What [`arm`] did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Watch {
    /// No pid was passed: a hand run, never watched.
    Off,
    /// The parent is already not proxd: exit before anything.
    ParentGone,
    /// Watching: `end` runs the first time the parent differs.
    Armed,
}

/// Compare `parent()` with `expected` now; if they agree, keep comparing
/// every `poll` on a thread and run `end` the first time they do not.
pub(crate) fn arm<P>(
    expected: Option<P>,
    poll: Duration,
    parent: impl Fn() -> P + Send + 'static,
    end: impl FnOnce() + Send + 'static,
) -> Watch
where
    P: PartialEq + Send + 'static,
{
    let Some(expected) = expected else {
        return Watch::Off;
    };
    if parent() != expected {
        return Watch::ParentGone;
    }
    std::thread::spawn(move || {
        loop {
            std::thread::sleep(poll);
            if parent() != expected {
                end();
                return;
            }
        }
    });
    Watch::Armed
}

/// The production watch. `false`: proxd is already gone — say nothing, start
/// no prompt, exit.
#[cfg(target_os = "linux")]
pub(crate) fn die_with_proxd() -> bool {
    use rustix::process::{Pid, Signal, getpgrp, getpid, getppid, kill_process_group};

    let expected = std::env::var(PARENT_PID_ENV)
        .ok()
        .and_then(|pid| pid.parse::<i32>().ok());
    let watch = arm(
        expected,
        POLL,
        || Pid::as_raw(getppid()),
        || {
            // proxd's spawn makes the helper its group's leader; were it not,
            // the group would be someone else's to end, and only the helper
            // goes.
            if getpgrp() == getpid() {
                let _ = kill_process_group(getpgrp(), Signal::KILL);
            }
            std::process::exit(1);
        },
    );
    watch != Watch::ParentGone
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};

    use super::*;

    fn watched(expected: Option<u32>, parent: &Arc<AtomicU32>) -> (Watch, Arc<AtomicBool>) {
        let ended = Arc::new(AtomicBool::new(false));
        let (p, e) = (Arc::clone(parent), Arc::clone(&ended));
        let watch = arm(
            expected,
            Duration::from_millis(5),
            move || p.load(Ordering::SeqCst),
            move || e.store(true, Ordering::SeqCst),
        );
        (watch, ended)
    }

    #[test]
    fn the_end_runs_once_the_parent_changes_and_not_before() {
        let parent = Arc::new(AtomicU32::new(4242));
        let (watch, ended) = watched(Some(4242), &parent);
        assert_eq!(watch, Watch::Armed);
        std::thread::sleep(Duration::from_millis(60));
        assert!(!ended.load(Ordering::SeqCst), "proxd is still there");

        // Re-parented to a reaper.
        parent.store(1, Ordering::SeqCst);
        let deadline = std::time::Instant::now() + Duration::from_secs(5);
        while !ended.load(Ordering::SeqCst) && std::time::Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(5));
        }
        assert!(ended.load(Ordering::SeqCst), "the group is ended");
    }

    /// #647's delta review, D5/D6: proxd already gone when the helper looks
    /// is caught at once (no prompt follows), and a hand run — no pid passed
    /// — is never watched, whatever its parent does.
    #[test]
    fn a_parent_already_gone_stops_at_once_and_a_hand_run_is_never_watched() {
        let parent = Arc::new(AtomicU32::new(1));
        let (watch, ended) = watched(Some(4242), &parent);
        assert_eq!(watch, Watch::ParentGone);
        assert!(!ended.load(Ordering::SeqCst));

        let parent = Arc::new(AtomicU32::new(4242));
        let (watch, ended) = watched(None, &parent);
        assert_eq!(watch, Watch::Off);
        parent.store(1, Ordering::SeqCst);
        std::thread::sleep(Duration::from_millis(60));
        assert!(
            !ended.load(Ordering::SeqCst),
            "a shell's job is not ours to end"
        );
    }

    /// The real thing, with real processes: this test binary re-runs itself
    /// as a stand-in proxd, which spawns it again as the helper — leading its
    /// own group, exactly as `runner.rs` spawns — which starts a "prompt"
    /// (`sleep`). proxd is SIGKILLed: no drop, no group kill runs. The helper
    /// and its prompt must both be gone within a few polls.
    #[cfg(target_os = "linux")]
    #[test]
    fn a_killed_proxd_takes_the_helper_and_its_prompt_with_it() {
        use std::io::BufRead as _;
        use std::os::unix::process::CommandExt as _;
        use std::process::{Command, Stdio};

        const ROLE: &str = "PROXENOS_FACTOR_PARENT_WATCH_ROLE";
        const ME: &str =
            "parent_watch::tests::a_killed_proxd_takes_the_helper_and_its_prompt_with_it";
        let exe = std::env::current_exe().unwrap();
        let rerun = |role: &str| {
            let mut command = Command::new(&exe);
            command.args([ME, "--exact", "--nocapture"]).env(ROLE, role);
            command
        };
        match std::env::var(ROLE).as_deref() {
            Ok("helper") => {
                assert!(die_with_proxd(), "proxd is there at startup");
                let mut prompt = Command::new("sleep").arg("60").spawn().unwrap();
                println!("PIDS {} {}", std::process::id(), prompt.id());
                let _ = prompt.wait();
                return;
            }
            Ok("proxd") => {
                let mut helper = rerun("helper")
                    .env(PARENT_PID_ENV, std::process::id().to_string())
                    .process_group(0)
                    .spawn()
                    .unwrap();
                let _ = helper.wait();
                return;
            }
            _ => {}
        }

        let mut proxd = rerun("proxd").stdout(Stdio::piped()).spawn().unwrap();
        let out = std::io::BufReader::new(proxd.stdout.take().unwrap());
        let pids: Vec<u32> = out
            .lines()
            .map_while(Result::ok)
            .find_map(|line| line.strip_prefix("PIDS ").map(str::to_owned))
            .expect("the helper reports its pids")
            .split(' ')
            .map(|p| p.parse().unwrap())
            .collect();
        proxd.kill().unwrap();
        proxd.wait().unwrap();

        // Gone: no /proc entry, or a zombie awaiting a reaper.
        let gone = |pid: u32| {
            std::fs::read_to_string(format!("/proc/{pid}/stat")).map_or(true, |stat| {
                stat.rsplit(") ")
                    .next()
                    .is_some_and(|rest| rest.starts_with('Z'))
            })
        };
        let deadline = std::time::Instant::now() + Duration::from_secs(5);
        while !pids.iter().all(|p| gone(*p)) && std::time::Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(20));
        }
        assert!(
            pids.iter().all(|p| gone(*p)),
            "helper and prompt outlived proxd: {pids:?}"
        );
    }
}
