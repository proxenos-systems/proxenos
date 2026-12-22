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

**The first observation (2026-11-25, join-j2's first fast gate on mac-dev):** the test failed with
`DeadlinePassed` where `HelperUnavailable` was expected, and each approval-runner test in that run
took near 3 s, with the load average near 7. Five runs of the test alone and a second full gate then
passed. The committed suites logs that hold it show it passing in 0.004 s to 0.115 s (for example
`results/transcripts/EmudhraGuest/odin/suites.log`). A second failure, on 2026-11-28, is t13/112,
the duplicate of this item.

**Cause: inferred, not measured, and still open.** Under that load, the helper's spawn and the pipe
may pass the deadline before the runner reads as far as the cap. The measurement below tested one
explanation for such a delay, and it failed.

The test is a named pin of a closed record: gortyn/6.1
(`docs/prds/gortyn/phase-6-touch-approval.md:2074`; `docs/prds/gortyn/results/M6.1.jsonl`). A
change to it is a record question with a `Re-verified:` proof, not a test edit; no one edits the pin
outside a ruling.

## What was measured (2026-12-21, one run on one Mac)

**The idea:** the test writes a new script and runs it, and macOS checks a program file the first
time it runs. If that check is busy with another gate's new test binaries, the wait could use up the
3 s. **It is not supported.** Beside eight loops that kept copying, signing and running a binary, the
slowest of 96 new-script starts reached the cap in 0.256 s, and the real test passed 64 of 64 times,
the slowest in 0.821 s. The failure was not reproduced.

- **A new script does start slower, by tenths of a second.** With 32 at once and nothing beside them,
  the slowest start took 0.264 s, against 0.057 s for a script already run once and 0.059 s for one
  run as `/bin/sh script`. The gap was not at least 3 times in every repeat: in one of three it was
  about 2 times.
- **CPU load alone was not enough.** Beside 32 busy processes the slowest start took 0.139 s.
- **One slow repeat is unexplained.** Scripts run as `/bin/sh script` beside the same loops took 1.08
  to 1.16 s in one repeat of three, all 32 of them, and under 0.1 s in the other two. The wait came
  after the spawn returned and before the script's first line. No new program file is run that way, so
  the first-run check of the script does not explain it.
- **Limit:** the loops copied a 16.6 MB binary. The test binaries a gate builds are larger, and
  whether size matters was not measured.

## Candidate fixes (not chosen)

- A wider deadline, so the cap is reached first under load. With no cause named, this would hide the
  failure, not fix it.
- The cap reached by a smaller line, so less must be piped before the cap refuses it.

A second measurement needs a new idea first. Until a fix is ruled, a red from this test in a local
gate is re-run once and both runs are stated; a red in CI goes to the arbiter (rr-gate-flake-1).
