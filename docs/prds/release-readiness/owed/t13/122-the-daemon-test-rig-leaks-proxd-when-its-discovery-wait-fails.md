# owed/release-readiness/t13/122 — The daemon test rig leaks proxd when its discovery wait fails

> **Status:** Owed
> **Kind:** defect
> **Severity:** minor
> **Owed-because:** cost
> **Filed:** 2026-12-08 — the arbiter's rule-24 finding on nightly-cache-refresh run 48025285219 (eir); number assigned by the orchestrator

## The gap

`LiveDaemon::spawn_on` and `LiveDaemon::restart` (`crates/proxenos-daemon/tests/integration/common/mod.rs`)
spawn proxd, then wait up to 30 s for its discovery file and connect, each with `?`, before the
`LiveDaemon` whose `Drop` kills proxd exists, and the spawn sets no `kill_on_drop`. A wait that
times out, or a connect that fails, returns with proxd still running, and the test's `TempDir`s
are deleted under it. The wait also never looks at the child, so a proxd that exits at once costs
the whole 30 s and reports only that the file did not appear.

## Bounds

- Test rig only; no product path. Seen once: host_door's discovery wait on eir, 2026-12-08, while
  the eight `base_image::` unpack tests ran beside it.
- `Drop for LiveDaemon` still sends SIGKILL without a wait (a `Drop` cannot await): after a test
  fails on a running daemon, a syscall proxd has in flight can finish as its `TempDir`s drop.
- Four files keep their own spawn and wait with no kill: owed/release-readiness/t13/123.

## Candidate fix

On any failure of the wait or the connect, kill and reap the child before the error returns, and
fail at once when the child exits during the wait.
