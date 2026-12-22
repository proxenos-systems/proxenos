# owed/release-readiness/t9/154 — Agora's run-loop tests read the source's text, because no test runs the loops

> **Status:** Owed
> **Kind:** hardening
> **Owed-because:** cost
> **Blocking:** None (operator, 2026-12-21).
> **Filed:** 2026-12-21 — the relay-server lane (owed wave 1), while fixing `owed/release-readiness/t9/102`

## The gap

Agora's two modes, `run` and `run_hosted` in `crates/proxenos-agora/src/lib.rs`, each end in a loop that
serves signals, installs and a periodic tick. No test runs either loop. Eleven tests in that file read its
text instead (`include_str!("lib.rs")`) and look for lines, or for the order of lines.

The one that matters most is `both_tick_arms_reevaluate_before_they_sweep`. On each tick the relay first
drops certificates that went over the lifetime ceiling, then sweeps the connections of members it no longer
has. The test finds both calls in the text, in that order. It does not show that a tick disconnects anyone.

## Bounds

- The parts are tested by running them: the re-evaluation in `store` and `slots`, the sweep, the prune, and
  the choice between a due tick and a waiting install (`a_due_tick_is_served_before_a_waiting_install`).
  What only the text tests hold is how the loops put the parts together.
- A text test can fail on a harmless rewrite and pass on a wrong one. The fix for t9/102 moved the hosted
  loop's tick and had to change the search words of two of these tests, though what they assert did not change.
- No fault in the loops is known from this.

## Candidate fix

Move each loop's tick work into its own function, which takes the time as an argument, and have the loop's tick arm call it. Test what the function does: with a member whose certificate the re-evaluation drops, one call disconnects that member. `both_tick_arms_reevaluate_before_they_sweep` then goes. That each loop calls its function with the real clock stays unobserved, and the new tests' doc says so.

That covers the tick only. The other ten read these, and each would need a step of its own:

- the hosted loop's SIGUSR1 arm: `sigusr1_re_reads_the_cap_and_nothing_else`;
- the start-up: `run_hosted_gives_each_endpoint_its_own_count`, `run_hosted_starts_its_signals_and_the_door_before_anything_serves`, `run_registers_its_signals_before_anything_serves`, `run_hosted_shuts_the_relay_down_when_the_coordinator_bind_fails`, `both_run_loops_start_the_certificate_check`;
- the stop: `both_run_loops_stop_on_sigterm_as_on_an_interrupt`, `run_hosted_stops_the_door_then_the_coordinator_then_the_relay`, `run_stops_the_coordinator_then_the_relay`, `a_relay_that_ended_is_not_shut_down_again`.

Reading the file with a Rust parser instead was considered and not chosen: it would still test the text.

**What the fix must carry.** T8-D2b's record names the tick test as a pin, so the change that removes it re-proves what that record cites. The SIGUSR1 test is named by T9d's record; the tick fix leaves it alone unless its search words move.

Related:

- `owed/release-readiness/t9/102` (the tick's turn in the hosted loop).
- `crates/proxenos-agora/tests/coord/local_twin.rs`, its header: why a test does not run `run_hosted`.
