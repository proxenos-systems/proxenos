# owed/release-readiness/t7/05 — the per-exec wall time is not enforced
> **Status:** Fixed
> **Kind:** defect
> **Severity:** medium
> **Owed-because:** cost
> **Filed:** 2026-10-19 — release-readiness coordinator (a side finding of the NativeVm harness-home measurement, measured on odin 2026-10-18)
> **Fixed:** 437f1f5f (2026-10-20) — the #690 merge, whose PR head `3cebd635` is the measured code head `cad77539` plus the T7g docs only; `ControlHost::exec_in`, the one exec site on every backend, races the exit frame against `ExecCommand.wall_time` (zero disables it); at the deadline it stops that exec with SIGTERM then SIGKILL, waiting up to `EXEC_STOP_GRACE` (5 s) after each, releases the caller with `TerminationReason::WallClockExceeded` and no exit code, and emits one `sandbox.exec_failed{reason: "wall_clock"}`; the entrypoint now signals a per-exec process group, and the sandbox-wide arm is `kill(-1)` plus the entrypoint; deviations: the T7g kickoff's `exec_id = 0` signal path was dropped for the per-exec stop (operator ruling, design A, 2026-10-19); the sandbox-wide arm also reaches attach sessions and `setsid`'d processes, and the per-exec group's entry lives until its pipes close, reaching a backgrounded member (both operator rulings in review); the test-client's 30 s default wall time is now enforced; an undelivered request is a wall-clock report, not an error; pinned by the live arm `exec_wall_clock::assert_per_exec_wall_clock` on each tier, red with the host deadline spliced out (non-author verifiers, AVF and odin's container and Firecracker arms), measured at cad77539 on AVF, container, Firecracker and HCS (T7g, `results/T7g.jsonl`); residuals (each releases the caller with an honest row): a stop that beats the exec's registration is dropped (owed release-readiness/t7/08); an entrypoint older than per-exec signals cannot confirm the stop (only the fleet gate's cached image can pair one with this daemon, owed release-readiness/t7/04); a process that left its exec's group (`setsid`) is out of the per-exec stop's reach, though the sandbox-wide signal reaches it.

## The gap

`ExecCommand.wall_time_ms` is documented as the per-exec wall-clock timeout
(`proto/sandbox_control.proto:79`: "`wall_time_ms = 0` disables the per-exec
wall-clock timeout"), and `sandbox.exec_started` audits it
(`proto/audit_events.proto:217`). Nothing enforces it:

- `ControlHost::exec_in` (`crates/proxenos-sandbox/src/backend/control_host.rs`,
  from ~:489) copies the value into the `ExecRequest` frame and awaits the exit
  frame with no host-side deadline.
- `proxenos-agent-entrypoint` never reads `ExecRequest.wall_time_ms` (its only
  uses are `0` in test fixtures, `src/linux.rs:3854,4458`).

Measured on odin (release proxd and test-client from `main` 78ea6c3e,
2026-10-18): `recipe launch --exec-wall-ms 3000 --exec 'sleep 12'` exits `0`
after 12,004 ms on Firecracker (a VM with no host share) and 12,001 ms on the
container tier, with no termination reason. So `recipe_launch`'s
`SETUP_COMMAND_WALL_TIME` (600 s, `crates/proxenos-kernel/src/recipe_launch.rs:86,633`)
does nothing: a hung setup command holds the launch until the sandbox's own
lifetime limit.

## Bounds

- Every backend: Firecracker, the native-Linux container, AVF and HCS all
  delegate exec to `ControlHost::exec_in`. Measured on the first two; AVF and
  HCS by code read only.
- The sandbox-lifetime wall clock (`limits.wall_time`) is enforced separately
  (e.g. `fc_supervisor_task.rs:229`), so nothing outlives its sandbox.
- **The audit trail implies a bound that was never applied.**
  `sandbox.exec_started` records `wall_time_ms` ("per-exec timeout from
  ExecCommand", `proto/audit_events.proto:217`), and `sandbox.exec_failed`
  declares a `'wall_clock'` reason (`:234`) that no exec path emits: the only
  reasons passed are `entrypoint_disconnected` and `child_spawn`
  (`control_host.rs` ~:574-666, `control_channel.rs` ~:220-276). No row is
  false (`sandbox.exec_completed` records the true `wall_time_elapsed_ms` and
  exit code), but a reader who trusts the declared limit and the declared
  timeout row would conclude the command was bounded. The fix must make the
  timeout emit `sandbox.exec_failed` with `wall_clock`, so the two rows agree.

## Candidate fixes (unverified)

- A host-side deadline in `ControlHost::exec_in` (one site, every backend): on
  expiry, signal the exec through the existing signal path, await the exit
  frame for a bounded grace, and report a timed-out termination. Pin it with a
  live test per tier (`sleep` past a short wall, red with the deadline spliced
  out).
- Or enforce it in the entrypoint as well, as defence in depth; the host-side
  deadline is the one that cannot be bypassed by a stuck guest.
