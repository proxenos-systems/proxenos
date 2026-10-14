// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! The helper dies with proxd (#647's review, F4). proxd runs `sign` as the
//! leader of its own process group (`approval/runner.rs`, `process_group(0)`)
//! and kills that group at its deadline, so the PIN prompt the helper started
//! goes too. A proxd that dies ABRUPTLY (SIGKILL, a crash, an abort) runs no
//! kill, and a group signal to proxd's own group no longer reaches the helper:
//! the prompt would stay on the desktop collecting a PIN for nobody.
//!
//! So `sign`, when it leads its group, watches its parent: when the parent
//! pid changes (proxd is gone and the helper was re-parented to a reaper),
//! it kills its whole group — itself and the prompt, which inherits the group.
//! Polled, not `PR_SET_PDEATHSIG`: the death signal would end only the helper
//! (the prompt is its child, not proxd's) and needs `unsafe` in a
//! `pre_exec` to reach the prompt; this crate has none. The one blind spot
//! is a proxd that dies between the helper's exec and its first read of the
//! parent pid — a few milliseconds.

use std::time::Duration;

/// How often the parent is checked: a prompt outlives proxd by at most this.
pub(crate) const POLL: Duration = Duration::from_millis(100);

/// Read `parent()` now, then every `poll` on a thread; the first time it
/// differs, run `end` and stop.
pub(crate) fn watch<P>(
    poll: Duration,
    parent: impl Fn() -> P + Send + 'static,
    end: impl FnOnce() + Send + 'static,
) where
    P: PartialEq + Send + 'static,
{
    let first = parent();
    std::thread::spawn(move || {
        loop {
            std::thread::sleep(poll);
            if parent() != first {
                end();
                return;
            }
        }
    });
}

/// The production watch: only when this process leads its group (proxd's
/// spawn) — run by hand, from a shell, the group is the shell's job and is
/// not this helper's to kill.
#[cfg(target_os = "linux")]
pub(crate) fn die_with_parent() {
    use rustix::process::{Signal, getpgrp, getpid, getppid, kill_process_group};

    if getpgrp() != getpid() {
        return;
    }
    watch(POLL, getppid, || {
        let _ = kill_process_group(getpgrp(), Signal::KILL);
    });
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};

    use super::*;

    #[test]
    fn the_end_runs_once_the_parent_changes_and_not_before() {
        let parent = Arc::new(AtomicU32::new(4242));
        let ended = Arc::new(AtomicBool::new(false));
        let (p, e) = (Arc::clone(&parent), Arc::clone(&ended));
        watch(
            Duration::from_millis(5),
            move || p.load(Ordering::SeqCst),
            move || e.store(true, Ordering::SeqCst),
        );
        std::thread::sleep(Duration::from_millis(60));
        assert!(!ended.load(Ordering::SeqCst), "the parent is still there");

        // Re-parented to a reaper.
        parent.store(1, Ordering::SeqCst);
        let deadline = std::time::Instant::now() + Duration::from_secs(5);
        while !ended.load(Ordering::SeqCst) && std::time::Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(5));
        }
        assert!(ended.load(Ordering::SeqCst), "the group is ended");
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
                die_with_parent();
                let mut prompt = Command::new("sleep").arg("60").spawn().unwrap();
                println!("PIDS {} {}", std::process::id(), prompt.id());
                let _ = prompt.wait();
                return;
            }
            Ok("proxd") => {
                let mut helper = rerun("helper").process_group(0).spawn().unwrap();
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
