# owed/release-readiness/t9/74 — `evidence.mjs touched` does not read pins that only docs cite

> **Status:** Owed
> **Kind:** defect
> **Severity:** low
> **Owed-because:** cost
> **Blocking:** None (operator ruling rr-t974-scope-2, 2026-11-18)
> **Filed:** 2026-11-25 — join-j2, from #856's certified review (its finding 7) and its triage, accepted by the arbiter (rr-856-cert-triage-1); number assigned by proxenos-cf

## The gap

`node tools/evidence/evidence.mjs touched <base> [<head>]` (CI's
`docs-tracker` job on a PR) asks for a `Re-verified:` trailer when a diff
edits a pin. A pin, for it, is a test a REGISTERED record's close texts
name, read at the record's own rev (`touched`, from
tools/evidence/evidence.mjs:614). A test that is cited only in a doc
that is not a registered record (a review's tables, an owed item's Fixed
line) is not a pin there, so a diff that edits its body passes the check
with no trailer.

#856 showed the case: its early-lock commit (`98e38a70`) changed a store
needle in five tests that such docs cite as proofs, three in
gortyn/phase-8's code-security review (W3, W30, W45), its ordering pin for
A8-02, and the factors-directory pin of owed/gortyn/phase-7/01. `touched`
named none of them; the certified review named three (W3, W30, W45), and
its triage's measurement found the other two. #856 re-verifies the five
with fresh splices.

## Bounds

The check still reads the pins a registered record's close texts name,
within the limits its own header states (tools/evidence/evidence.mjs:635-638)
and a renamed pin (future/0314). This item's gap is the docs outside the
registry. t9/75 is the one-time census of what merged work already left
uncovered; this item is the check for later PRs. Owed t9/45's first
bullet (a proof cited by an owed item's close text, when no results
record names its pins) is the owed-item case of this gap; the two close
together.

## What closing it would take

- `touched` also collects test names from the docs that cite proofs (a
  declared list of files or folders), with the same span rule and the same
  three trailer forms; or
- the docs that cite proofs are moved into registered records.
