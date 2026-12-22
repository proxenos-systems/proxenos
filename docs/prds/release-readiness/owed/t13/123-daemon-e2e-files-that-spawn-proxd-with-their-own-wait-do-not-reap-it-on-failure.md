# owed/release-readiness/t13/123 — Daemon e2e files that spawn proxd with their own wait do not reap it on failure

> **Status:** Fixed
> **Kind:** defect
> **Severity:** minor
> **Owed-because:** cost
> **Filed:** 2026-12-08 — the rig-determinism lane, from its plan's read-back; number assigned by the orchestrator
> **Fixed:** PR #994 (2026-12-21) — shipped crates/proxenos-daemon/tests/integration/isolated.rs::ReapOnDrop; deviation serve_ssh_agent_e2e keeps its own wait because it waits for a log line, a child not reaped within 10 s is printed and does not fail the test, and windows_daemon_e2e was not run on Windows (t7/12); pin crates/proxenos-daemon/tests/integration/rig_discovery.rs::a_panicking_body_leaves_no_live_child; run 20261222-025036Z-75278-000000 MET 0/1; applies when always

## The gap

Two groups of files under `crates/proxenos-daemon/tests/integration/` spawn proxd themselves and wait with
their own code, so a failure skips the shared rig's kill-and-reap (owed/release-readiness/t13/122):
- `e2e.rs`, `capabilities_e2e.rs`, `credentials_e2e.rs` and `sandbox_e2e.rs` spawn without `kill_on_drop` and
  wait with their own copy of `wait_for_discovery_file` and a `?`. On an `Err` each sends `kill -KILL <pid>`
  and returns without a reap; a panicking assertion skips that kill, and proxd runs on; and a proxd that
  exits at once costs the whole 30 s.
- `host_door_e2e.rs` (:254-278), `serve_ssh_agent_e2e.rs` (:66-91, macOS) and `host_door_pipe_e2e.rs`
  (:120-135, Windows) spawn with `kill_on_drop(true)`: a failed wait or a panic drops the child, which kills
  it without waiting for it to exit. `windows_daemon_e2e.rs` (:148-167, Windows, opt-in) sets no
  `kill_on_drop` and kills proxd only after its test body returns, so a panic leaves proxd running.
In each case proxd can still be running, or unreaped, as the test's `TempDir`s are deleted.

## Bounds

- Test code only; no product path. In run 48046750099's first attempt (gna-1, beside a base-image unpack
  failure), six tests in these files failed a first try and passed the retry: one each in `e2e.rs`,
  `capabilities_e2e.rs`, `credentials_e2e.rs` and `sandbox_e2e.rs`, and two in `host_door_e2e.rs`. No leak
  was read from that run.
- Not read: the callers of `isolated.rs`'s `isolated_proxd` (std `Command`, run to completion).
- The shared rig's `LiveDaemon` is not affected (t13/122).

## Candidate fix

Have the six unix files (`e2e.rs`, `capabilities_e2e.rs`, `credentials_e2e.rs`, `sandbox_e2e.rs`,
`host_door_e2e.rs` and `serve_ssh_agent_e2e.rs`) call the shared rig's `attach_spawned` after
their spawn, and drop the first four's local copies of `wait_for_discovery_file`. The two Windows
files (`host_door_pipe_e2e.rs` and `windows_daemon_e2e.rs`) cannot: the rig is `cfg(unix)`
(`tests/integration/main.rs` :30-31), and proxd writes no discovery file on Windows
(`src/main.rs` :1631-1643), which `attach_spawned` waits for. Their kill-and-reap on a failed
start is open: a Windows-side equivalent, not designed here.
