# owed/release-readiness/t7/08 — a per-exec stop signal that beats the exec's registration is dropped
> **Status:** Owed
> **Kind:** defect
> **Severity:** low
> **Owed-because:** second-opinion
> **Blocking:** after 1.0: A per-exec stop that reaches the guest before the exec's spawn
> registered is dropped (`crates/proxenos-agent-entrypoint/src/linux.rs:2322-2333`, an unknown id
> is ignored): the command then runs until the SIGKILL one 5 s grace later, or, if both are lost
> on a stalled spawn, until the sandbox's own limit. The caller is released and the audit row is
> honest (rr-owed-bulk-1117-1).
> **Filed:** 2026-10-19 — release-readiness t7/05 builder, local review round 2 (the fixer's finding 1)

## The gap

The per-exec wall clock (`owed/release-readiness/t7/05`) stops a timed-out exec
with `SignalRequest{exec_id}`; the entrypoint signals the exec's process group
from its `ExecGroups` entry, inserted right after the child is spawned
(`crates/proxenos-agent-entrypoint/src/linux.rs`, `ExecGroupEntry::insert` in
`handle_exec_request`). A signal for an exec id with no entry is ignored by
design (it cannot tell "not yet spawned" from "already finished").

So if the host's SIGTERM and, one grace later, its SIGKILL both reach the
entrypoint before the exec's spawn has registered — the request queued behind
other frames, or a spawn stalled before `execve` (a stalled share in
`current_dir`) — both are dropped. The host still releases the caller after
two graces (`WallClockExceeded`, detail `exit not observed: no exit frame after
SIGTERM and SIGKILL; the exec may still be running`), but the exec then runs
unbounded until the sandbox's own lifetime limit.

## Bounds

- Needs the spawn to take longer than the wall time plus one 5 s grace; with
  the walls in use (recipe setup 600 s, the test-client's 30 s default) that is
  a stalled spawn, which already breaks that sandbox's exec path (the reaper
  WARNs on a spawn in flight past 10 s, `reaper.rs` `STALL_WARN_AFTER`).
- The audit row is honest (`exit not observed`); the caller is released.
- A second trigger since PR #699 (`owed/release-readiness/t13/03`,
  2026-10-20): a sync exec's caller that goes away, sends a request
  mid-exec, or meets daemon shutdown fires the same per-exec stop, and it
  can fire milliseconds after the request rather than at a wall time.
  Measured on odin's container tier, stops sent 0, 2, 5, 10, 15 and 20 ms
  after the exec request, three runs each, in two sweeps (36 runs, at
  `b9ab223e` and `50387a18`): 30 of 30 at 2–20 ms were caught by SIGTERM
  with the exit observed. At 0 ms, one run hit this race: its SIGTERM was
  dropped and the SIGKILL one 5 s grace later ended the command
  (`exit observed: exit_code=-1 signal=9`). Two runs never started, and
  three were caught by SIGTERM. None was dropped entirely. Severity stays
  low: the lost SIGTERM is bounded by the SIGKILL, and the caller's
  session never waits on the command; it closes one grace late.

Note (2026-12-27, ADR 0039): the Linux container, where this was measured, is gone. The gap is in
the guest's start program, which every VM runs, so it is still open there.

## Candidate fixes (unverified)

- Remember a per-exec signal for an id the entrypoint has not seen yet (a
  bounded set of pending ids, since a finished id looks the same) and apply it
  at registration.
- Or have the entrypoint enforce `ExecRequest.wall_time_ms` itself from the
  moment it reads the request (the defence in depth the t7/05 kickoff left
  optional), which needs no cross-frame state.
