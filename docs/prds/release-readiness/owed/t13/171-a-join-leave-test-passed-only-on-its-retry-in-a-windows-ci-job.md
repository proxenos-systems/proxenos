# owed/release-readiness/t13/171 — a join-leave test passed only on its retry in a Windows CI job

> **Status:** Owed
> **Kind:** defect
> **Severity:** low
> **Owed-because:** cost
> **Blocking:** None
> **Filed:** 2026-12-17 — tracker-pin-none, from CI run 50154878228 on #963; cause not looked at

## The gap

`join::install::tests::leave_refuses_a_record_that_is_not_this_machines` (`proxenos-daemon`,
`crates/proxenos-daemon/src/join/install_tests.rs`) read `FLAKY 2/2 [0.319s]` in CI run 50154878228's
windows job 154662149646: its first attempt failed and the CI profile's one retry passed. The job log
holds no output from the failed attempt, so what failed is not known. #963 changed only the dev
profile's opt-level for curve25519-dalek; whether that bears on this test is not read or measured.

## Bounds

- One sighting: one Windows job. The same run's linux job 154665442215 passed it on its first attempt
  (`PASS [0.011s]`).
- The retry hides it: the job passed. Nothing shipped depends on the test.
- Cause unknown. No retry setting, expected-flake mark, timeout or skip is added before a cause is named.

## Candidate fix

Unverified: a cause look first. Read what the test shares with the other tests in its binary (the
state dir, the join lock, the record), and run it repeatedly on Windows, alone and beside its
neighbours, so that a failing attempt is captured with its output. The fix follows the cause.
