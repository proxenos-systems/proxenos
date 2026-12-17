# owed/release-readiness/t9/131 — Re-splice the 177 cited pins that changed with no accepted Re-verified trailer since

> **Status:** Owed
> **Kind:** hardening
> **Owed-because:** cost
> **Blocking:** No: the repository goes public with these 177 citations, and any moved test t9/132 adds, marked
> pending in the census record
> (rr-pins-census-dispo-1, rr-910-review1-triage-2).
> **Filed:** 2026-12-08 — the t9/75 census's dispositions; number assigned by the orchestrator
> (rr-pins-q4-1)

## The gap

The t9/75 census at `3ee931d6092be07a671947201777ae47d85cfddb`
(`docs/prds/release-readiness/results/t9-75-census/`) found 426 citations (of 362 distinct tests by name and
file; 360 distinct names) whose test changed with no accepted `Re-verified:` trailer after the citation. 177
of its rows are in two groups:
`changed-after-close` (169: an open pin changed after the doc's close, whether or not the doc wrote its name
again later) and `unknown-close` (8: no close is derived for the doc). They name 153 distinct tests across 54
docs. None has an accepted `Re-verified:` trailer since it changed; 9 (8 `changed-after-close`, 1
`unknown-close`) carry a `Re-verified:` line the census refused in form, listed in the pin's `refused` field in
`census.jsonl`, and the census reads only accepted trailers. So whether each still fails when what it guards breaks is not known. The rows are the lines of the record's
`groups.jsonl` whose `group` is one of the two; each carries the doc, the test name, the citing commit, the close
and the open pins' files.

## Bounds

- **Pending.** Until this item closes, these 177 citations, and any moved test t9/132 adds, are pending: each names a test that changed after
  its doc's close, or whose doc has no derived close, with no accepted `Re-verified:` trailer since (9 carry one
  refused in form). The census record
  says so under "Dispositions".
- The 177 are a floor: the census does not count some kinds of change (its escape table).
- The census's other 249 rows are not here: 117 are `owed/release-readiness/t9/132`, and 132 are recorded as
  known, not re-checked.
- The batch may grow: when t9/132 re-points a moved test's cite and the test changed since its doc's close, it
  joins this batch. How many will is not measured: `group.mjs` tests `moved` first, so none of the 177 is a
  moved row.

## Candidate fix

One batch over the 177 rows, and any moved test t9/132 adds (Bounds). For each distinct test, a splice that
breaks what it guards, run through panoptest; the row closes on the run id, or on `mechanical:` with the
reason when the change cannot have weakened the test. A splice that reads MET (no red) is a finding, filed as
its own owed item; a row the batch
cannot re-splice is recorded with the reason. A Linux-only or Windows-only test is re-spliced on the
fleet's Linux or Windows host, under the fleet lock. The results go beside the census record, on a commit whose `Re-verified:`
trailers name each run.
The census record's `status-line` rule dates an owed or future item's close by the first commit that writes its `Fixed`
or `Resolved` Status line (`results/t9-75-census/census-summary.md`, line 144), so a row whose item was closed again
later, citing a fresh run, may already be re-proved.
