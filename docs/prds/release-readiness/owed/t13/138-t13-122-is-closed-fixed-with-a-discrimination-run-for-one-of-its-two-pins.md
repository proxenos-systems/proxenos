# owed/release-readiness/t13/138 — t13/122 is closed Fixed with a discrimination run for one of its two pins

> **Status:** Fixed
> **Kind:** defect
> **Severity:** minor
> **Owed-because:** cost
> **Filed:** 2026-12-09 — #910's delta review (finding 5), on text merged from main by #908; routed by the
> arbiter's triage (rr-910-delta-triage-1); number assigned by the orchestrator
> **Fixed:** PR #994 (2026-12-21) — shipped crates/proxenos-daemon/tests/integration/rig_discovery.rs::a_child_that_exits_fails_the_attach_at_once; deviation no code was needed, the item asked for this run, and its id is noted in t13/122's Bounds because a close line holds one pin and one run; pin crates/proxenos-daemon/tests/integration/rig_discovery.rs::a_child_that_exits_fails_the_attach_at_once; run 20261222-025112Z-17915-000000 MET 0/1; applies when always

## The gap

owed/release-readiness/t13/122 is closed Fixed for two behaviours of `attach_spawned`: a failed
attach kills and reaps proxd, and a proxd that exits during the wait fails the attach at once. Its
Fixed line cites a run for the first pin only
(`rig_discovery.rs::a_timed_out_attach_kills_and_reaps_the_child`, run
20261208-193252Z-63569-000000). The second,
`rig_discovery.rs::a_child_that_exits_fails_the_attach_at_once`, has no cited run, so nothing shown
proves it goes red when the `try_wait` arm is removed. CLAUDE.md requires each item's pin proved to
discriminate.

## Bounds

- A record gap on a test-rig item; no product path.

## Candidate fix

A panoptest `discriminate` run for `a_child_that_exits_fails_the_attach_at_once` with the `try_wait`
arm spliced out, its run id added to t13/122's Fixed line. If the pin does not discriminate, reopen
t13/122.
