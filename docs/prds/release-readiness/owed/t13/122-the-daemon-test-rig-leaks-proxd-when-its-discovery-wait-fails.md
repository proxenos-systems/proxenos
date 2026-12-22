# owed/release-readiness/t13/122 — The daemon test rig leaks proxd when its discovery wait fails

> **Status:** Fixed
> **Kind:** defect
> **Severity:** minor
> **Owed-because:** cost
> **Filed:** 2026-12-08 — the arbiter's rule-24 finding on nightly-cache-refresh run 48025285219 (eir); number assigned by the orchestrator
> **Fixed:** PR #908 (2026-12-08) — shipped crates/proxenos-daemon/tests/integration/common/mod.rs::attach_spawned; deviation the kill-and-reap is bounded at 10 s, restart's wait for the old proxd stays unbounded, and Drop still sends SIGKILL with no wait (Bounds); pin crates/proxenos-daemon/tests/integration/rig_discovery.rs::a_timed_out_attach_kills_and_reaps_the_child; run 20261208-193252Z-63569-000000 MET 0/1; applies when always

## The gap

`LiveDaemon::spawn_on` and `LiveDaemon::restart` (`crates/proxenos-daemon/tests/integration/common/mod.rs`)
spawn proxd, then wait up to 30 s for its discovery file and connect, each with `?`, before the
`LiveDaemon` whose `Drop` kills proxd exists, and the spawn sets no `kill_on_drop`. A wait that
times out, or a connect that fails, returns with proxd still running, and the test's `TempDir`s
are deleted under it. The wait also never looks at the child, so a proxd that exits at once costs
the whole 30 s and reports only that the file did not appear.

## Bounds

- Test rig only; no product path. Seen twice on eir, 2026-12-08, each time with the eight `base_image::` unpack
  tests running beside it: host_door's discovery wait (run 48025285219), and
  `recipes_live_e2e::live_recipe_launch_provisions_sandbox` (run 48032956146), which nextest marked `FAIL + LEAK`.
- `Drop for LiveDaemon` still sends SIGKILL without a wait (a `Drop` cannot await): after a test fails on a running
  daemon, a syscall proxd has in flight can finish as its `TempDir`s drop. (2026-12-21, PR #994: no longer so. `LiveDaemon` holds proxd in the guard `ReapOnDrop` (`tests/integration/isolated.rs`), which kills it and waits for it, at most 10 s, before the `TempDir`s drop; pin `rig_discovery.rs::a_panicking_body_leaves_no_live_child`.)
- The fix's kill-and-reap is itself bounded (10 s): a proxd SIGKILL cannot end within it is left unreaped, and the
  error says so, as its `TempDir`s drop.
- restart still waits for the old proxd after its SIGKILL with no bound, as before this fix: a proxd that SIGKILL
  cannot end (uninterruptible sleep) holds the restart until nextest's slow-timeout fails the test visibly. Not the
  failed-attach leak this item fixes; no pin can drive it.
- Other e2e files keep their own spawn and wait and do not reap proxd on a failure: owed/release-readiness/t13/123.
- The close's run discriminates its first pin only; the second has none (owed/release-readiness/t13/138). (2026-12-21, PR #994: the second pin has its run, 20261222-025112Z-17915-000000, MET 0/1, with the check for an exited child removed.)

## Candidate fix

On any failure of the wait or the connect, kill and reap the child before the error returns, and
fail at once when the child exits during the wait.
