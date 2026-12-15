# owed/release-readiness/t13/161 — the daemon tests' puppet approval helpers outlive a killed test run

> **Status:** Owed
> **Kind:** defect
> **Severity:** minor
> **Owed-because:** cost
> **Filed:** 2026-12-14 — orchestrator, from the orphans the 2026-12-14 overnight mutation sweep left

## The gap

The daemon's approval tests start a puppet `proxenos-approval` helper, a `/bin/sh` script written
into the test's temporary directory (`puppet` in `proxenos-daemon/src/agent/approval_tests.rs` and
`src/grants/signing/ask_tests.rs`). After it reads the request, it waits in
`while [ ! -f "$D/answer.$$" ]; do [ -d "$D" ] || exit 0; sleep 0.02; done` (`approval_tests.rs:110`,
`ask_tests.rs:841`). It exits only when the answer arrives or the directory is gone. A test process
killed outright never drops its `TempDir`, so the directory stays and the helper waits forever,
starting about 50 `sleep` processes a second.

Seen on mac-dev on 2026-12-14: 28 such helpers, each re-parented to `launchd` (parent 1), started
between 01:48 and 02:33 PST, during the overnight mutation sweep (01:15–04:34), each one's directory
still present. Together they started about 1,400 `sleep` processes a second until they were stopped
by process id at about 17:58. The one read in full is the `approval_tests.rs` puppet.

## Bounds

- The hold loop at `ask_tests.rs:830` (`hold-ready`) has the same shape, and the directory check does not cover it either.
- Not measured: which test each of the 28 came from, and what killed its test process; a mutation tool's timeout kill is the likely one, not proved.
- `approval/runner_tests.rs`'s inline helpers read stdin, so they end when their parent's pipe closes; not affected.

## Candidate fix

Each wait loop also exits when the test process that started it is gone: record `$PPID` at the
script's start and leave the loop once `kill -0` on it fails, or bound the wait (a deadline well
past the slowest test). A table row kills a test process mid-wait and checks that the puppet exits
within a few seconds, proved to discriminate (a panoptest run cited by run id and counts).
