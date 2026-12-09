# owed/release-readiness/t9/133 — evidence touched: keptBy takes a Ruling: line from anywhere in the body, not git's trailer block

> **Status:** Owed
> **Kind:** defect
> **Severity:** minor
> **Owed-because:** cost
> **Filed:** 2026-12-09 — #910's delta review (findings 1 and 6), on code merged from main by #905; routed by
> the arbiter's triage (rr-910-delta-triage-1); number assigned by the orchestrator

## The gap

`keptBy` in `tools/evidence/evidence.mjs` (:828) collects a ruling id from every body line that
matches `ruling:` at column 0, wherever it sits, not only from git's trailer block. CI's `ruling
trailers` step reads git's parsed trailers, so a `Ruling:` line in an earlier paragraph reaches
`keptBy` and is never checked against the ledger: a `Capture-kept:` line can keep a screenshot by an
id with no ledger row. `tools/evidence/README.md` (:399-403) and the comment above `keptBy` both say
the id is the commit's `Ruling:` trailer, read as git parses it, so the stated contract and the code
differ.

## Bounds

- Tooling only (`touched`'s capture check); no product path.
- The local commit-msg hook (`tracker.mjs ruling-message`) refuses a `Ruling:` line outside the
  trailer block, but only where the hook runs; CI does not rely on it.

## Candidate fix

Read the `Ruling:` ids the way git does (`git interpret-trailers --parse`, or the commit's
`%(trailers:key=Ruling)`), with a self-test row for a `Ruling:` line outside the trailer block and
its splice.
