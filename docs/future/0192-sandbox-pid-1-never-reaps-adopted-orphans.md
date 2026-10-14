# future/0192 — a sandbox's PID 1 never reaps adopted orphans

> **Status:** Resolved
> **Kind:** defect
> **Severity:** minor
> **Blocking:** **Track linux-parity (T7)** of the release-readiness PRD
> (docs/prds/release-readiness/README.md, hoisted 2026-10-06). A zombie holds a
> PID-table slot and nothing else, and every zombie goes when the sandbox does.
> It bites a long-lived sandbox whose agent spawns and kills process groups all
> day (a daily Hermes sandbox, a multi-hour sweep), and any tool that reads "the
> pid still answers `kill(pid, 0)`" as "still running".
> **Trigger:** the next change to `proxenos-agent-entrypoint`'s init path, or a sandbox that runs for
> days.
> **Related:** `docs/prds/gortyn/results/hermes-daily.md` §S3 (where it surfaced);
> proxenos-systems/panoptest#9 (whose tests had to count a zombie as dead);
> [future/0195](0195-the-avf-guest-has-no-pids-limit.md) (the missing `pids` limit; fix together).
> **Resolved:** release-readiness/T7b (2026-10-13) — a reaper thread in the entrypoint collects
> every orphan PID 1 adopts, on all three Linux tiers; the exec and PTY paths keep their own
> children's status. See the close at the end.

## What was observed

hermes-daily S3, 2026-10-02, AVF tier on mac-dev (`proxd-a0fa773`). Hermes was fixing panoptest's
group-kill tests in the guest, which kill a tool's whole process group and then wait for its
background child to die. The child never "died": after the group kill it sat in state `Z` with
ppid 1, still answering `kill(pid, 0)`, and was still there seconds later. The guest's PID 1 was
`proxenos-agent-entrypoint` (`/sbin/proxenos-init` execs it, `assets/macos-guest/Containerfile:194`).

## Why

The entrypoint waits only on the children it spawned: the exec path
(`crates/proxenos-agent-entrypoint/src/linux.rs:1654`) and the PTY path (`:2015`) each call
`child.wait()` on their own `Child`. Nothing calls `waitpid(-1, …, WNOHANG)` or handles SIGCHLD for
processes reparented to PID 1, which is the one job an init must do. Any double-forked or daemonised
process, and any process group killed out from under its children, leaves its orphans unreaped for
the sandbox's life. The same binary is PID 1 in native-Linux sandboxes (`lib.rs:4`) and in the
Firecracker guest (`assets/firecracker-guest/Containerfile:160`), so this is not AVF-specific; the
termination handler's comment (`linux.rs:898-902`) covers shutdown, not this.

## The fix, sketched

A reap loop in the entrypoint: on SIGCHLD (or a periodic tick), `waitpid(-1, WNOHANG)` until it
returns 0, skipping (or routing the status of) the pids the exec and PTY paths own. The ownership
split is the care point: a reaper that collects an exec child's status before `child.wait()` does
turns a real exit code into `ECHILD`. Pinning tests: a double-forked orphan is gone within a bound;
an exec child's exit code still arrives intact while the reaper runs.

## Close (release-readiness T7b, 2026-10-13)

Shipped the sketched reaper: `crates/proxenos-agent-entrypoint/src/reaper.rs`,
as built after #625's review rounds. A thread loops on `waitid(P_ALL,
WEXITED | WNOWAIT)` to see a zombie without collecting it and collects
(`waitpid(pid, WNOHANG)`) only a pid no exec path owns:

- `spawn_owned` runs `cmd.spawn()` WITHOUT the ownership lock, recording
  the spawn in flight with its start time (an `InFlight` guard drops the
  record if the spawn unwinds), and registers the child's pid in the same
  critical section as dropping the record. A child that exits before
  registration looks exactly like an orphan, so the reaper never collects
  while any spawn is in flight: an exec's status and exit frame are never
  taken, by construction.
- Claims are counted per pid: an owner releases only after its `wait` has
  freed the pid, so a recycled pid's newer claim survives the older release.
- With no children the reaper sleeps 500 ms; it never sets SIGCHLD to
  SIG_IGN. `daemon_main` starts it after `start_relays`.

Deviation: while a spawn is stuck before `execve` (a stalled share in its
`current_dir`, a blocking `pre_exec`), adopted orphans are not collected until
it returns. That sandbox's exec is already broken; after 10 s of it, with an
orphan waiting, the reaper logs one WARN naming the spawn's age (the WARN's
threshold, `STALL_WARN_AFTER`, not a correctness bound). #625's review rounds
tried collecting anyway past a bound and each pre-check found a fresh MAJOR
in it (a stale clock, a healthy exec's status, a lost exit frame), so the
coordinator settled on the unbounded deferral. The reap is not routed to a
status table: an owned zombie is left to its owner.

Pinned by the unit tests in `reaper.rs` and the live arms on all three tiers
(an orphan's `/proc` entry gone within 4 s). Proved to discriminate by hand
splices on odin and thor, against the shipped design: the collect removed
(unit, and AVF live: "PRESENT Z"); the reaper ignoring in-flight spawns
(`an_exec_childs_status_survives_when_it_exits_before_registration` fails
with ECHILD); release without the per-pid count
(`a_recycled_pid_keeps_the_newer_claim` fails); the lock held across the
spawn (`a_stalled_spawn_does_not_hold_up_another_exec` fails, 2.0 s); the
unwind guard removed (`a_spawn_that_unwinds_leaves_no_spawn_in_flight`
fails); an early collect past the threshold
(`a_stuck_spawn_holds_orphans_until_it_returns_and_warns_once` fails: the
orphan is taken during the stall); the stall WARN removed (the same test
fails). `a_healthy_race_during_a_stall_keeps_its_status` pins the status an early
collect took in the review's drafts, and `each_stall_warns_once_even_back_to_back`
pins one WARN per stall.
