# owed/release-readiness/t9/126 — evidence touched: the capture check's trailer parse, git calls, merge-writer rule and report fields

> **Status:** Owed
> **Kind:** deferred-refinement
> **Owed-because:** cost
> **Blocking:** None (the arbiter's default; the operator may set it)
> **Filed:** 2026-12-08 — #905's first delta review (findings 3, 5, 6 and 7), held out of its fix
> commit by the arbiter's triage; number assigned by the orchestrator

## The gap

`touched`'s capture check in `tools/evidence/evidence.mjs`, as #905 leaves it:
- `keptBy` reads `Capture-kept: <path> — <id>` in that exact case, one space after the colon, no
  trailing blank and no folded value, where the `Ruling:` trailer beside it is read as git parses
  trailers (any case, blanks before the colon, a value on the continuation line). A `capture-kept:`
  line, a trailing space or a folded path keeps nothing, and CI says to add the line that is there.
- The merge-writer check runs one `git ls-tree` per capture per merge and per parent, plus one
  `rev-list --parents` per merge, and sorts the writers with `indexOf` over the range's commits.
- That check rebuilds by hand git's combined-diff rule (a merge whose result differs from every
  parent), beside the `git log` walk that lists the plain writers: two definitions that can drift.
- Each capture's entry stores `ruled`, which is `kept ? by : null`, beside `by` and `kept`;
  `mediaLine`, `touchedPasses` and the self-test read `ruled`.

## Bounds

None of the four passes a capture that should fail: the first fails a kept capture (fail-closed),
the second costs time on a range with many merges and captures, the last two are upkeep.

## Candidate fix

- Read `Capture-kept` as `Ruling` is read, with a self-test row per spelling.
- One `rev-list --merges --parents` for the merges and their parents, one `ls-tree -r -z` per commit
  read, and a Map from commit to topological index.
- Try `git log --cc` (or `-m`) with the same pathspec for the merge writers, keeping the rules that
  the merge's bytes reach the tip and the first in topological order writes; the self-test's merge
  cases are the pins.
- Drop `ruled`; its readers read `kept` and `by`.
