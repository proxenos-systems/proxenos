// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! PID 1's reaper for adopted orphans (`future/0192`).
//!
//! The entrypoint is PID 1 on every Linux tier (the container's PID
//! namespace, the Firecracker guest, the AVF guest), so every process whose
//! parent dies is reparented to it: a double-forked daemon, the background
//! child of a killed process group. Collecting those is the one job an init
//! must do; without it each one stays a zombie for the sandbox's life,
//! holding a PID slot and answering `kill(pid, 0)`.
//!
//! The care point is ownership. The exec and PTY paths collect their own
//! children with `Child::wait` to report the exit status; a reaper that got
//! there first would turn that status into `ECHILD`. So the reaper looks
//! before it collects (`waitid(.., WNOWAIT)` leaves the zombie in place) and
//! collects only pids no exec path owns. A child that exits before
//! [`spawn_owned`] has registered it looks exactly like an orphan, so the
//! reaper also defers while any spawn is in flight; the spawn itself runs
//! without the lock, so one exec stuck before `execve` (a stalled share, a
//! slow page-in) holds up no other exec, only the reaper's next collect.
//! Claims are counted per pid: an owner releases its claim only after its
//! `wait` has freed the pid, so a recycled pid can be claimed again before
//! the old claim goes, and the newer claim must survive the older release.
//!
//! Never SIG_IGN for SIGCHLD: that makes the kernel auto-reap every child,
//! exec children included, which is the `ECHILD` failure by another road.

use std::collections::BTreeMap;
use std::io;
use std::process::{Child, Command};
use std::sync::{Condvar, Mutex, MutexGuard};
use std::time::Duration;

struct Ownership {
    /// Claims per pid an exec path has spawned and not yet released: their
    /// status belongs to that path's `Child::wait`.
    owned: BTreeMap<libc::pid_t, u32>,
    /// Spawns in flight: forked or forking, pid not yet registered.
    spawning: u32,
}

static OWNERSHIP: Mutex<Ownership> = Mutex::new(Ownership {
    owned: BTreeMap::new(),
    spawning: 0,
});

/// Signalled whenever a claim is released or a spawn finishes registering,
/// so a reaper waiting behind either looks again at once.
static CHANGED: Condvar = Condvar::new();

/// How long the reaper sleeps when PID 1 has no children at all (`ECHILD`):
/// a process reparented after that returns within this bound. The blocking
/// `waitid` covers every other case.
const IDLE_POLL: Duration = Duration::from_millis(500);

/// The longest the reaper waits for an owner or a spawn before it looks
/// again. A release or a registration normally comes first; the bound only
/// keeps a missed notify from stalling the loop.
const OWNER_WAIT: Duration = Duration::from_millis(100);

fn ownership() -> MutexGuard<'static, Ownership> {
    // Every critical section leaves the state consistent (a counter step, a
    // map update, or a spawn's decrement together with its claim), and a
    // spawn that unwinds between its increment and that decrement is undone
    // by its `InFlight` guard, so poison is ignored.
    OWNERSHIP.lock().unwrap_or_else(|p| p.into_inner())
}

fn claim(owned: &mut BTreeMap<libc::pid_t, u32>, pid: libc::pid_t) {
    *owned.entry(pid).or_insert(0) += 1;
}

fn release(owned: &mut BTreeMap<libc::pid_t, u32>, pid: libc::pid_t) {
    if let std::collections::btree_map::Entry::Occupied(mut e) = owned.entry(pid) {
        *e.get_mut() -= 1;
        if *e.get() == 0 {
            e.remove();
        }
    }
}

/// An exec path's claim on its child's status. Dropped once the child has
/// been waited for, or on any early return that leaves the child unwaited,
/// which hands the zombie to the reaper.
pub(crate) struct OwnedPid(libc::pid_t);

impl Drop for OwnedPid {
    fn drop(&mut self) {
        release(&mut ownership().owned, self.0);
        CHANGED.notify_all();
    }
}

/// A spawn in flight. Undoes its `spawning` step if the spawn unwinds (std's
/// spawn has parent-side asserts); a spawn that returns disarms it and makes
/// the decrement itself, together with the claim. Without it one unwind
/// would leave the reaper deferring forever.
struct InFlight;

impl Drop for InFlight {
    fn drop(&mut self) {
        ownership().spawning -= 1;
        CHANGED.notify_all();
    }
}

/// Spawn `cmd` with its pid registered before the reaper may collect it.
/// The caller keeps the [`OwnedPid`] alive until its `Child::wait` returns.
pub(crate) fn spawn_owned(cmd: &mut Command) -> io::Result<(Child, OwnedPid)> {
    ownership().spawning += 1;
    let in_flight = InFlight;
    let spawned = cmd.spawn();
    #[cfg(test)]
    test_hooks::before_register();
    let mut state = ownership();
    let result = spawned.map(|child| {
        let pid = child.id() as libc::pid_t;
        claim(&mut state.owned, pid);
        (child, OwnedPid(pid))
    });
    state.spawning -= 1;
    std::mem::forget(in_flight);
    drop(state);
    CHANGED.notify_all();
    result
}

/// Start the reaper thread, once per process. Called from `daemon_main`
/// after the container tier's single-threaded capability drop.
pub(crate) fn start() {
    static STARTED: std::sync::Once = std::sync::Once::new();
    STARTED.call_once(|| {
        if let Err(e) = std::thread::Builder::new()
            .name("proxenos-reaper".into())
            .spawn(reap_loop)
        {
            eprintln!("proxenos-agent-entrypoint: reaper thread not started: {e}");
        }
    });
}

fn reap_loop() {
    loop {
        // SAFETY: an all-zero siginfo_t is a valid out-parameter.
        let mut info: libc::siginfo_t = unsafe { std::mem::zeroed() };
        // SAFETY: waitid writes only into `info`, which outlives the call.
        // WNOWAIT leaves the child waitable: this is a look, not a collect.
        let rc = unsafe { libc::waitid(libc::P_ALL, 0, &mut info, libc::WEXITED | libc::WNOWAIT) };
        if rc < 0 {
            if io::Error::last_os_error().raw_os_error() != Some(libc::EINTR) {
                // ECHILD: no children right now. Nothing else is expected
                // from these arguments; sleeping keeps any surprise from
                // becoming a spin.
                std::thread::sleep(IDLE_POLL);
            }
            continue;
        }
        // SAFETY: waitid succeeded with WEXITED, so `info` describes a child.
        let pid = unsafe { info.si_pid() };
        if pid <= 0 {
            continue;
        }
        let state = ownership();
        if state.owned.contains_key(&pid) || state.spawning > 0 {
            let _ = CHANGED.wait_timeout(state, OWNER_WAIT);
            continue;
        }
        // SAFETY: waitpid on one pid with a null status pointer. The pid is
        // a zombie no exec path owns and no spawn is in flight, and a
        // zombie's pid cannot be reused until it is collected, so this
        // collects exactly the process seen. Held under the lock so the
        // decision and the collect are one step against spawns. A 0 or
        // ECHILD result (std collected a child whose exec failed, inside
        // `spawn`) is harmless.
        unsafe { libc::waitpid(pid, std::ptr::null_mut(), libc::WNOHANG) };
        drop(state);
    }
}

#[cfg(test)]
pub(crate) mod test_hooks {
    use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

    /// A pause between `spawn` and the pid's registration (the spawn still
    /// counted in flight): lets a test make an exec child exit before it is
    /// registered.
    pub(crate) static REGISTER_DELAY_MS: AtomicU64 = AtomicU64::new(0);

    /// Makes the next registration unwind, as a std-internal panic in the
    /// spawn would.
    pub(crate) static PANIC_BEFORE_REGISTER: AtomicBool = AtomicBool::new(false);

    pub(super) fn before_register() {
        if PANIC_BEFORE_REGISTER.swap(false, Ordering::SeqCst) {
            panic!("test: a spawn unwinding before its registration");
        }
        let ms = REGISTER_DELAY_MS.load(Ordering::SeqCst);
        if ms > 0 {
            std::thread::sleep(std::time::Duration::from_millis(ms));
        }
    }
}

// Each test runs in its own process under nextest (the repo's runner), so
// the reaper thread and the subreaper flag stay inside that test.
#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Read;
    use std::process::Stdio;
    use std::sync::atomic::Ordering;
    use std::time::Instant;

    /// Make this test process the reaper of its orphaned descendants, as
    /// PID 1 is in a sandbox.
    fn become_subreaper() {
        // SAFETY: prctl with scalar arguments only.
        let rc = unsafe { libc::prctl(libc::PR_SET_CHILD_SUBREAPER, 1, 0, 0, 0) };
        assert_eq!(
            rc,
            0,
            "PR_SET_CHILD_SUBREAPER: {}",
            io::Error::last_os_error()
        );
    }

    fn proc_state(pid: libc::pid_t) -> Option<char> {
        let stat = std::fs::read_to_string(format!("/proc/{pid}/stat")).ok()?;
        // `pid (comm) S ...`: the state follows the last ')'.
        stat.rsplit_once(')')?.1.trim_start().chars().next()
    }

    #[test]
    fn an_adopted_orphan_is_reaped_within_the_bound() {
        become_subreaper();
        start();
        let mut cmd = Command::new("sh");
        cmd.args(["-c", "sleep 0.3 & echo $!"])
            .stdout(Stdio::piped());
        let (mut child, claim) = spawn_owned(&mut cmd).expect("spawn sh");
        let mut out = String::new();
        child
            .stdout
            .take()
            .unwrap()
            .read_to_string(&mut out)
            .unwrap();
        assert!(child.wait().expect("wait sh").success());
        drop(claim);
        let orphan: libc::pid_t = out.trim().parse().expect("the orphan's pid");

        // The orphan is ours now (subreaper). It exits after 0.3 s; the
        // reaper must collect it, so its /proc entry goes away entirely —
        // an uncollected zombie keeps it, in state Z.
        let deadline = Instant::now() + Duration::from_secs(5);
        let mut last = proc_state(orphan);
        while last.is_some() && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(50));
            last = proc_state(orphan);
        }
        assert_eq!(
            last, None,
            "orphan {orphan} still present (state {last:?}) after 5 s"
        );
    }

    /// An owned child that outlives the test body, so the reaper is parked
    /// in its blocking `waitid` (woken at once by any exit) rather than in
    /// the `ECHILD` idle sleep, which would let it sleep through the race
    /// under test and pass a broken ordering by luck.
    fn park_the_reaper() -> (Child, OwnedPid) {
        let parked = spawn_owned(Command::new("sleep").arg("30")).expect("spawn sleep");
        std::thread::sleep(IDLE_POLL + Duration::from_millis(100));
        parked
    }

    fn unpark((mut child, claim): (Child, OwnedPid)) {
        let _ = child.kill();
        let _ = child.wait();
        drop(claim);
    }

    #[test]
    fn an_exec_childs_status_survives_when_it_exits_before_registration() {
        start();
        let parked = park_the_reaper();
        // The child exits at once; registration waits 300 ms under the lock,
        // so the reaper sees the zombie while it is still unregistered.
        test_hooks::REGISTER_DELAY_MS.store(300, Ordering::SeqCst);
        let (mut child, claim) =
            spawn_owned(Command::new("sh").args(["-c", "exit 7"])).expect("spawn sh");
        test_hooks::REGISTER_DELAY_MS.store(0, Ordering::SeqCst);
        // Give the reaper every chance to steal it.
        std::thread::sleep(Duration::from_millis(300));
        let status = child
            .wait()
            .expect("the exec path's wait must not see ECHILD");
        drop(claim);
        unpark(parked);
        assert_eq!(status.code(), Some(7));
    }

    #[test]
    fn an_exec_childs_status_survives_when_it_exits_after_registration() {
        start();
        let parked = park_the_reaper();
        let (mut child, claim) =
            spawn_owned(Command::new("sh").args(["-c", "sleep 0.3; exit 9"])).expect("spawn sh");
        // Wait past the exit so the reaper sees the owned zombie first.
        std::thread::sleep(Duration::from_millis(700));
        let status = child
            .wait()
            .expect("the exec path's wait must not see ECHILD");
        drop(claim);
        unpark(parked);
        assert_eq!(status.code(), Some(9));
    }

    /// An owner releases its claim only after its `wait` freed the pid, so a
    /// fresh spawn can be handed the same pid and claim it first: the older
    /// release must not take the newer claim with it.
    #[test]
    fn a_recycled_pid_keeps_the_newer_claim() {
        const PID: libc::pid_t = 999_999;
        claim(&mut ownership().owned, PID);
        let older = OwnedPid(PID);
        claim(&mut ownership().owned, PID);
        let newer = OwnedPid(PID);
        drop(older);
        assert!(
            ownership().owned.contains_key(&PID),
            "the newer claim must survive the older release"
        );
        drop(newer);
        assert!(!ownership().owned.contains_key(&PID));
    }

    /// One exec stuck before `execve` (its `pre_exec` sleeps 2 s, standing in
    /// for a stalled share or a slow page-in) must not hold up another exec's
    /// spawn, wait or release.
    #[test]
    fn a_stalled_spawn_does_not_hold_up_another_exec() {
        start();
        let slow = std::thread::spawn(|| {
            let mut cmd = Command::new("true");
            // SAFETY (pre_exec): one async-signal-safe sleep(3) in the child.
            unsafe {
                use std::os::unix::process::CommandExt;
                cmd.pre_exec(|| {
                    libc::sleep(2);
                    Ok(())
                });
            }
            let (mut child, claim) = spawn_owned(&mut cmd).expect("spawn the slow exec");
            let _ = child.wait();
            drop(claim);
        });
        // Let the slow exec get into its spawn.
        std::thread::sleep(Duration::from_millis(300));
        let t = Instant::now();
        let (mut child, claim) = spawn_owned(&mut Command::new("true")).expect("spawn true");
        let status = child.wait().expect("the quick exec's wait");
        drop(claim);
        let took = t.elapsed();
        slow.join().unwrap();
        assert!(status.success());
        assert!(
            took < Duration::from_secs(1),
            "a stalled spawn held up another exec for {took:?}"
        );
    }

    /// A spawn that unwinds after its increment must not leave the reaper
    /// deferring forever.
    #[test]
    fn a_spawn_that_unwinds_leaves_no_spawn_in_flight() {
        test_hooks::PANIC_BEFORE_REGISTER.store(true, Ordering::SeqCst);
        let r = std::thread::spawn(|| spawn_owned(&mut Command::new("true")).map(|_| ())).join();
        assert!(r.is_err(), "the spawn must have unwound");
        assert_eq!(
            ownership().spawning,
            0,
            "an unwound spawn left a spawn in flight"
        );
    }

    #[test]
    fn an_unwaited_exec_child_goes_to_the_reaper_once_released() {
        become_subreaper();
        start();
        let (child, claim) =
            spawn_owned(Command::new("sh").args(["-c", "exit 0"])).expect("spawn sh");
        let pid = child.id() as libc::pid_t;
        // An early return that never waits: the claim drops, the reaper
        // takes the zombie.
        drop(claim);
        drop(child);
        let deadline = Instant::now() + Duration::from_secs(5);
        while proc_state(pid).is_some() && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(50));
        }
        assert_eq!(
            proc_state(pid),
            None,
            "released exec child {pid} was never reaped"
        );
    }
}
