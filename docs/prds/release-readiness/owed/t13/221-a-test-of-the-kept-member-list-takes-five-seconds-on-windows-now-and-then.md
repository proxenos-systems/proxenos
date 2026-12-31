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
others. On Linux and macOS it took at most 0.114 s in the runs read first; on macOS 1.273 and 5.156 s in CI runs of #1123 (2026-12-27).

Likely, not shown: a stopping seat waits up to 5 s for its tasks (`STOP_DRAIN_BOUND`,
`crates/proxenos-mesh/src/supervisor.rs`), and a presence dial watches the stop neither while it waits for its turn nor
while it dials. The test stops one seat and then the coordinator, which may be dialing it.

What would show it: the log of a slow run, or a run with that dial held.

**Five more tests (2026-12-28, read, not run)** took just over 5 s now and then, on Linux or macOS, and the one above once
on Linux. The same wait fits: `g5_a_self_targeted_door_never_dials`, `a2a_two_seat_end_to_end`,
`two_supervisors_sustain_up_and_graceful_shutdown_carries_the_cause`, and two whose seats also exchange lists,
`two_seats_that_dial_each_other_at_once_both_finish` and `one_exchange_brings_the_newer_list_whichever_side_dialed`.
One run of the test above, 6.290 s on Windows, fits less well and is not explained.

## Candidate fix

Unverified: future/0137 names the same wait for `proxd`. A cure there cures this one. No limit is raised for the test.
