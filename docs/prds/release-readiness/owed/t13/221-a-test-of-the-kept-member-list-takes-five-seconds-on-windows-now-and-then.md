# owed/release-readiness/t13/221 — a test of the kept member list takes five seconds on Windows now and then

> **Status:** Owed
> **Kind:** defect
> **Severity:** low
> **Owed-because:** later-phase
> **Blocking:** None
> **Filed:** 2026-12-27 — read in the CI logs of #1113's round; number assigned by the orchestrator
> **Related:** [future/0137](../../../../future/0137-a-mesh-configured-proxd-spends-its-whole-shutdown-drain.md)

## The gap

`a_list_from_a_coordinator_survives_a_restart` (`crates/proxenos-daemon/src/kept_list_tests.rs`) passed in all of 29
Windows CI runs of 2026-12-26 and 27. It took 5.205, 5.286, 5.334 and 5.404 s in four of them, and below 1.5 s in the
others. On Linux and macOS it took at most 0.114 s.

Likely, not shown: a stopping seat waits up to 5 s for its tasks (`STOP_DRAIN_BOUND`,
`crates/proxenos-mesh/src/supervisor.rs`), and a presence dial watches the stop neither while it waits for its turn nor
while it dials. The test stops one seat and then the coordinator, which may be dialing it.

What would show it: the log of a slow run, or a run with that dial held.

## Candidate fix

Unverified: future/0137 names the same wait for `proxd`. A cure there cures this one. No limit is raised for the test.
