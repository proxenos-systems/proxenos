# owed/release-readiness/t9/133 — evidence touched: keptBy takes a Ruling: line from anywhere in the body, not git's trailer block

> **Status:** Owed
> **Kind:** defect
> **Severity:** trivial
> **Owed-because:** cost
> **Blocking:** None (operator, 2026-12-22)
> **Filed:** 2026-12-09 — #910's delta review (findings 1 and 6), on code merged from main by #905; routed by
> the arbiter's triage (rr-910-delta-triage-1); number assigned by the orchestrator

## The gap

`keptBy` in `tools/evidence/evidence.mjs` (:829-839) collects a ruling id from every body line that
matches `ruling:` at column 0, wherever it sits, not only from git's trailer block.
`tools/evidence/README.md` (:402-404) and the comments at and in `keptBy` both say the id is the
commit's `Ruling:` trailer, read as git parses it, so the stated contract and the code differ. A
local `touched` run reads such a line as keeping a capture, with nothing to refuse it.

## Bounds

- Tooling only (`touched`'s capture check); no product path.
- In CI, the same job's `ruling trailers` step (`.github/workflows/ci.yml` :3105-3121,
  `tracker.mjs rulings`) refuses a column-0 `Ruling:` line git did not parse as a trailer, on the
  same events and base as `touched`. It runs after `touched` (:3092-3104), so a range carrying
  one fails the job there even when `touched` read the line as keeping a capture. The local
  commit-msg hook (`tracker.mjs ruling-message`) refuses it too, where the hook runs.

## Candidate fix

Read the `Ruling:` ids the way git does (`git interpret-trailers --parse`, or the commit's
`%(trailers:key=Ruling)`), with a self-test row for a `Ruling:` line outside the trailer block and
its splice.
