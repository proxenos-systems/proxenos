# future/0192 — a sandbox's PID 1 never reaps adopted orphans

> **Status:** Open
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
