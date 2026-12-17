# owed/release-readiness/t13/161 — the daemon tests' puppet approval helpers outlive a killed test run

> **Status:** Owed
> **Kind:** defect
> **Severity:** minor
> **Owed-because:** cost
> **Filed:** 2026-12-14 — orchestrator, from the orphans the 2026-12-14 overnight mutation sweep left

## The gap

The daemon's approval tests start a puppet `proxenos-approval` helper, a `/bin/sh` script written
into the test's temporary directory (`puppet` in `proxenos-daemon/src/agent/approval_tests.rs` and
`src/grants/signing/ask_tests.rs`; `ask_factor_tests.rs` writes the same `puppet` script, at `:171` into a
`yk/` subdirectory and at `:584`). After it reads the request, it waits in
`while [ ! -f "$D/answer.$$" ]; do [ -d "$D" ] || exit 0; sleep 0.02; done` (`approval_tests.rs:110`,
`ask_tests.rs:841`). It exits only when the answer arrives or the directory is gone. A test process
killed outright never drops its `TempDir`, so the directory stays and the helper waits forever,
starting about 50 `sleep` processes a second.

Seen on mac-dev on 2026-12-14: 28 such helpers, each re-parented to `launchd` (parent 1), started
between 01:48 and 02:33 PST, during the overnight mutation sweep (01:15–04:34), each one's directory
still present. Together they started about 1,400 `sleep` processes a second until they were stopped
by process id at about 17:58. The one read in full is the `approval_tests.rs` puppet.

## Bounds

- The hold loop at `ask_tests.rs:830` (`while [ -f "$D/hold-ready" ] ...`, set also by `ask_factor_tests.rs:119`) exits once the directory is removed, as the answer loop does, and leaks the same way when the directory survives; a fix covers both loops.
- Not measured: which test each of the 28 came from (`ask_factor_tests.rs` included), and what killed its test process; a mutation tool's timeout kill is the likely one, not proved.
- `approval/runner_tests.rs`'s inline helpers are bounded by time, not by stdin: after their reads they `exec sleep 30` (`:199`, `:215`, `:404`, `:461`), and one backgrounds `sleep 60 &` (`:460`). Each outlives a killed test by at most that sleep; not unbounded.

## Candidate fix

Each wait loop also exits when the test process that spawned it is gone, armed the way the real
helpers arm their parent watch (`approval/runner.rs`'s `PARENT_PID_ENV`): from
`$PROXENOS_APPROVAL_PARENT_PID`, which the runner sets on every spawn, compared numerically with the
shell's current parent (`ps -o ppid= -p $$`), never from the shell's own first read of `$PPID`. A
bare `kill -0` is defeated by pid reuse, and a first read taken after the parent already died records
the reaper. A deadline well past the slowest test is the fallback. Both loops (`:830` and `:841`) and
every file that writes the puppet take it. A table row kills a test process mid-wait and checks that
the puppet exits within a few seconds, proved to discriminate (a panoptest run cited by run id and
counts).
