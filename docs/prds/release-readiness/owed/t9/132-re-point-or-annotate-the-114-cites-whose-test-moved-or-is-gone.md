# owed/release-readiness/t9/132 — Re-point or annotate the 114 cites whose test moved or is gone

> **Status:** Owed
> **Kind:** limitation
> **Owed-because:** cost
> **Blocking:** No: a stale cite is recorded in the t9/75 census record and does not change what was shipped
> (rr-pins-census-dispo-1).
> **Filed:** 2026-12-08 — the t9/75 census's dispositions; number assigned by the orchestrator

## The gap

The t9/75 census at `3ee931d6092be07a671947201777ae47d85cfddb`
(`docs/prds/release-readiness/results/t9-75-census/`) puts 114 rows in the `moved-renamed-or-deleted` group:
at that head, an open pin's file or its test fn is gone from where the doc's citation found it. The rows name
88 distinct tests across 34 closed docs, and a reader who follows one of these cites finds no test at the place
it names. The rows are the lines of the record's `groups.jsonl` whose `group` is `moved-renamed-or-deleted`;
each carries the doc, the test name, the citing commit and the files the citation found.

## Bounds

- A stale cite misleads a reader; it does not change what shipped.
- A re-point moves a citation and does not re-check its test. A moved test that also changed after its doc's
  close is owed a re-splice too, in `owed/release-readiness/t9/131`'s batch or in an owed item of its own.

## Candidate fix

For each row, in the citing doc: if the test moved, re-point the cite to where it is now, after checking that
it is the same test (a same-named fn elsewhere is not proof by itself); if it is gone, annotate the cite with
the commit that removed it, and what replaced it, if anything.
