# owed/release-readiness/t9/144 — Daemon tests on a Mac sometimes time out waiting for proxd to start

> **Status:** Owed
> **Kind:** defect
> **Severity:** low
> **Owed-because:** later-phase
> **Blocking:** None: nothing a user meets. A local gate on a Mac can go red with no fault in the
> change, and a second run is the workaround.
> **Filed:** 2026-12-16 — three red local gates in two worktrees within ten minutes

## The gap

Three local gates on one Mac failed between 23:15 and 23:24 PST on 2026-12-15, in
`proxenos-daemon::integration` tests that start a real proxd. Each failure read "discovery file did
not appear in 30s": proxd had not finished starting within the tests' 30-second wait.

- Worktree 1, a change to three JSON files under `docs/`: 17 tests in each of two runs, the same 17.
  A third run on the same files passed at 23:27.
- Worktree 2, a change to the app's JavaScript dependencies: 6 tests in one run. That run failed
  later with "No space left on device", so the disk was nearly full at some point in it.

The cause is not known.

## Bounds

Nextest stops after the first failure, so the number of failures is the number of daemon tests
running at that moment, not a measure of how many are affected. The load average was about 15 in the
red runs; it was 15 at the start and 20 at the end of the green one, so load alone does not explain it.

Just before the green run, one of the 17 tests had been run by itself and passed in 6.9 seconds, 4.5
of them spent unpacking the macOS guest image. Every fresh state directory unpacks that image again.
Most of these tests run proxd at log level `warn`, so an empty proxd log does not show where the start
stopped.

## Candidate fix

Measure first: start 17 proxds at once, each with a fresh state directory, at log level `info`, once
right after a rebuild and once again after that, and record where the time goes (macOS's first-run
check of a newly signed binary, the image unpack, the disk). Then fix what the measurement names. A
longer wait is the last choice, because it would also hide a proxd that really does not start.
