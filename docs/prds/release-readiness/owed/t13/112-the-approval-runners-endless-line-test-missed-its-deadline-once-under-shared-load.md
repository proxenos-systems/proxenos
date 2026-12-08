# owed/release-readiness/t13/112 — the approval runner's endless-line test missed its deadline once under shared load

> **Status:** Owed
> **Kind:** limitation
> **Owed-because:** later-phase
> **Blocking:** A goal, not a gate on any release (rr-k2-tracker-texts-1).
> **Filed:** 2026-11-29 — the grant-plane-live lane, from the operator's pick after its first `scripts/gate.sh fast` run; number assigned by the orchestrator

## What was seen

`proxenos-daemon`'s `approval::runner::tests::an_endless_line_is_refused_at_the_cap_not_at_the_deadline`
(`crates/proxenos-daemon/src/approval/runner_tests.rs`) failed once in a `scripts/gate.sh fast`
run on mac-dev on 2026-11-28, at commit `4d8186495883a35b8b84ad789b9f6ca537f81271`, a commit that
does not touch `proxenos-daemon`. Other gate runs could share the box at the time; how many did
was not recorded. The test failed after 3.019 s against its 3 s deadline: the assertion at
`runner_tests.rs:208` read `left: None` (the start ended `DeadlinePassed`) where
`Some(HelperUnavailable)` was expected. nextest cancelled the rest of the run on that failure
(1,020 passed, 1 failed).

The same `scripts/gate.sh fast` command, re-run once at the same commit with no other gate or
cargo run on the box, passed.

## Bounds

- One failure in two runs of the gate, both on mac-dev. No other box or run has been examined.
- The test's helper streams 1,000,000 bytes through `head` and `tr` and must be refused at the
  line cap within 2 s, under a 3 s deadline.
- No cause has been established.

## Candidate fixes (unverified)

- Measure the test's elapsed time under the gate's shared load before choosing a margin or a
  smaller input.
