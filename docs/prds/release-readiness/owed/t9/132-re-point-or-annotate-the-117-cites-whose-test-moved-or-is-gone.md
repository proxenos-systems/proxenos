# owed/release-readiness/t9/132 — Re-point or annotate the 117 cites whose test moved or is gone

> **Status:** Owed
> **Kind:** limitation
> **Owed-because:** cost
> **Blocking:** No: a stale cite is recorded in the t9/75 census record and does not change what was shipped.
> **Filed:** 2026-12-08 — the t9/75 census's dispositions (rr-pins-census-dispo-1); number assigned by the
> orchestrator (rr-pins-q4-1)

## The gap

The t9/75 census at `3ee931d6092be07a671947201777ae47d85cfddb`
(`docs/prds/release-readiness/results/t9-75-census/`) puts 117 rows in the `moved-renamed-or-deleted` group:
at that head, an open pin's file or its test fn is gone from where the doc's citation found it. The rows name
91 distinct tests across 36 closed docs. A reader who follows one of these cites at that head does not find
the test where the citation found it: its file is gone, or the file holds no `fn` of that name. The rows are
the lines of the record's `groups.jsonl` whose `group` is `moved-renamed-or-deleted`; each carries the doc,
the test name, the citing commit and the files the citation found.

## Bounds

- A judgment, not a measurement: a stale cite can mislead a reader; a doc cite is not shipped code.
- A re-point moves a citation and does not re-check its test. When this item re-points a moved test's cite, it
  reads that test's history since the doc's close, and a test that changed joins
  `owed/release-readiness/t9/131`'s batch. How many will is not measured: `group.mjs` tests `moved` first, so
  none of the 117 was tested for a change after its close, and t9/131's 177 hold no moved row.

## Candidate fix

For each row, in the citing doc: if the test moved, re-point the cite to where it is now, after checking that
it is the same test (a same-named fn elsewhere is not proof by itself); if it is gone, annotate the cite with
the commit that removed it, and what replaced it, if anything.
