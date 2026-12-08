# owed/release-readiness/t9/87 — the approval runner's cap pin can lose its race with the deadline under load

> **Status:** Owed
> **Kind:** defect
> **Severity:** low
> **Owed-because:** cost
> **Blocking:** None (the arbiter's default; not an operator ruling, and the operator may set it)
> **Filed:** 2026-11-26 — the tooling lane, from join-j2's first fast gate of 2026-11-25, on the
> arbiter's ruling rr-gate-flake-1; number assigned by the orchestrator

## The gap

`approval::runner::tests::an_endless_line_is_refused_at_the_cap_not_at_the_deadline`
(`crates/proxenos-daemon/src/approval/runner_tests.rs:195-211`) runs a helper that writes
1,000,000 bytes with no newline, against a 3 s deadline. It expects the line cap to refuse it
(`HelperUnavailable`) and asserts that took under 2 s.

**The one observation (2026-11-25, join-j2's first fast gate on mac-dev):** the test failed with
`DeadlinePassed` where `HelperUnavailable` was expected, and each approval-runner test in that run
took near 3 s, with the load average near 7. Five runs of the test alone and a second full gate then
passed. The committed suites logs that hold it show it passing in 0.004 s to 0.115 s (for example
`results/transcripts/EmudhraGuest/odin/suites.log`).

**Cause: inferred, not measured.** Under that load, the helper's spawn and the pipe may pass the
deadline before the runner reads as far as the cap.

The test is a named pin of a closed record: gortyn/6.1
(`docs/prds/gortyn/phase-6-touch-approval.md:2074`; `docs/prds/gortyn/results/M6.1.jsonl`). A
change to it is a record question with a `Re-verified:` proof, not a test edit; no one edits the pin
outside a ruling.

## Candidate fixes (not chosen)

- A wider deadline, so the cap is reached first under load.
- The cap reached by a smaller line, so less must be piped before the cap refuses it.

Until one is ruled, a red from this test in a local gate is re-run once and both runs are stated; a
red in CI goes to the arbiter (rr-gate-flake-1).
