# owed/release-readiness/t13/161 — the daemon tests' puppet approval helpers outlive a killed test run

> **Status:** Fixed
> **Kind:** defect
> **Severity:** minor
> **Owed-because:** cost
> **Filed:** 2026-12-14 — orchestrator, from the orphans the 2026-12-14 overnight mutation sweep left
> **Fixed:** PR #977 (2026-12-21) — shipped crates/proxenos-daemon/src/agent/approval_tests.rs::PUPPET_DEADLINE; deviation the ask puppet's two `exec sleep 30` modes stay unwatched, each bounded by 30 s, and on a host without `ps` only the 600 s deadline ends a puppet (Bounds gives the runs and what they do not show); pin proxenos-daemon::a_puppet_exits_when_its_test_process_dies_or_its_deadline_passes; run 20261221-202943Z-13455-000000 MET 0/1; applies when always

## The gap

The daemon's approval tests start a puppet `proxenos-approval` helper, a `/bin/sh` script written
into the test's temporary directory (`puppet` in `proxenos-daemon/src/agent/approval_tests.rs` and
`src/grants/signing/ask_tests.rs`; `ask_factor_tests.rs` writes the same `puppet` script, at `:171` into a
`yk/` subdirectory and at `:584`). After it reads the request, it waits in
`while [ ! -f "$D/answer.$$" ]; do [ -d "$D" ] || exit 0; sleep 0.02; done` (now, with the
added check, at `approval_tests.rs:117` and `ask_tests.rs:849`). It exits only when the answer arrives or
the directory is gone. A test process killed outright never drops its `TempDir`, so the directory stays and the helper waits forever,
starting about 50 `sleep` processes a second.

Seen on mac-dev on 2026-12-14: 28 such helpers, each re-parented to `launchd` (parent 1), started
between 01:48 and 02:33 PST, during the overnight mutation sweep (01:15–04:34), each one's directory
still present. Together they started about 1,400 `sleep` processes a second until they were stopped
by process id at about 17:58. The one read in full is the `approval_tests.rs` puppet.

## Bounds

- The hold loop at `ask_tests.rs:838` (`while [ -f "$D/hold-ready" ] ...`, set also by `ask_factor_tests.rs:119`) exits once the directory is removed, as the answer loop does, and leaks the same way when the directory survives; a fix covers both loops.
- Not measured: which test each of the 28 came from (`ask_factor_tests.rs` included), and what killed its test process; a mutation tool's timeout kill is the likely one, not proved.
- `approval/runner_tests.rs`'s inline helpers are bounded by time, not by stdin: after their reads they `exec sleep 30` (`:199`, `:215`, `:404`, `:461`), and one backgrounds `sleep 60 &` (`:460`). Each outlives a killed test by at most that sleep; not unbounded.
- The fix's pin is one table of the same name in each of the two files. Six splices at deeaa22f each turned their table red, 0 passed and 1 failed: S1 20261221-202943Z-13455-000000 and S2 20261221-202955Z-15102-000000 (approval's parent check, its deadline), S3 20261221-203007Z-19040-000000 and S4 20261221-203017Z-22034-000000 (the ask puppet's), S5 20261221-203028Z-25340-000000 and S6 20261221-203039Z-27761-000000 (the check taken out of its hold loop, its answer loop). The unspliced controls passed: 20261221-203051Z-32655-000000 and 20261221-203059Z-34948-000000.
- A table stops at its first red row, so no run shows the ask table's `answer/deadline` row red by itself: S4 shows the deadline clause and S6 shows that loop's call.
- Unspliced, in CI at deeaa22f, both tables passed: on Linux in 1.077 s (approval) and 2.629 s (ask), job 157079098624; on macOS in 2.291 s and 3.803 s, job 157076258083. The splices ran on a Mac only.
- The full filter, 5 iterations on each side, showed 3 leak flags with the change and 2 at origin/main, on five different tests, one of which starts no puppet; so the flag is not attributed to this change and its cause is not named.

## Candidate fix

Each wait loop also exits when the test process that spawned it is gone, armed the way the real
helpers arm their parent watch (`approval/runner.rs`'s `PARENT_PID_ENV`): from
`$PROXENOS_APPROVAL_PARENT_PID`, which the runner sets on every spawn, compared numerically with the
shell's current parent (`ps -o ppid= -p $$`), never from the shell's own first read of `$PPID`. A
bare `kill -0` is defeated by pid reuse, and a first read taken after the parent already died records
the reaper. A deadline well past the slowest test is the fallback. Both loops (`:838` and `:849`) and
every file that writes the puppet take it. A table row kills a test process mid-wait and checks that
the puppet exits within a few seconds, proved to discriminate (a panoptest run cited by run id and
counts).
