# owed/release-readiness/t9/75 — A census, before the public release, of pins cited in closed docs and edited since

> **Status:** Owed
> **Kind:** hardening
> **Owed-because:** cost
> **Blocking:** **The source gate**, under PRD SRC-1 (rr-source-gate-split-1, which moved it there from
> Gate RELEASE, rr-t974-scope-2): done before the repository goes public.
> **Filed:** 2026-11-25 — join-j2, from the arbiter's ruling rr-t974-scope-1 on #856's certified review (its finding 7); number assigned by proxenos-cf

## The gap

t9/74 is the check for later PRs: `evidence.mjs touched` does not read
tests that only docs cite. Work merged before it is fixed may already have
edited such a test without a `Re-verified:` trailer, and nothing has looked.
#856 found five in its own diff (t9/74).

## What closing it would take

A one-time census before the public release, mechanical (a script, or the
verifier):

- every test or pin name cited in closed docs: closed PRDs, close texts,
  and the tables of gortyn/phase-8's code-security review;
- for each, its body at the citing commit against the release head;
- a list of each that changed with no `Re-verified:` trailer in between,
  each then re-verified or recorded.

The census at `3ee931d6092be07a671947201777ae47d85cfddb` is in
`docs/prds/release-readiness/results/t9-75-census/`: 426 citations (of 362
distinct tests by name and file; 360 distinct names) whose test changed with
no accepted `Re-verified:` trailer (9 of them carry one the census refused in
form), grouped by cause. Its
dispositions are by group (rr-pins-census-dispo-1, rr-910-review1-triage-2):
177 rows are owed a re-splice (`owed/release-readiness/t9/131`), 117 cites are
owed a re-point or an annotation (`owed/release-readiness/t9/132`), and 132 are
recorded as known, not re-checked.
