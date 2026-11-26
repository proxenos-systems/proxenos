# owed/release-readiness/t9/45 — The evidence check cannot see a proof a later change voids

> **Status:** Owed
> **Kind:** hardening
> **Owed-because:** cost
> **Blocking:** None (the arbiter's default; not an operator ruling, and the operator may set it). (kept by rr-owed-bulk-1117-1)
> **Filed:** 2026-11-16 — rr-join-r2, from #857's review (finding 1), on the arbiter's ruling; number assigned by proxenos-cf

## The gap

`evidence.mjs touched` watches only the test functions named in registered
results records, and only the diff hunks inside them. So it cannot see:

- a proof cited by an owed item's close text, when no results record names
  its pins (t8/03's Fixed text cites the T8-D2b splices);
- a later change OUTSIDE a pinned test that makes a recorded mutant
  equivalent, or makes a recorded splice stop applying.

#857 shows both. Commit A's slot fence made t8/03's L1 an equivalent mutant
for the pins its transcript names, and changed the code so that the recorded
L1 splice no longer applies. `evidence.mjs touched` reported 0 of 793 pins
touched. The review found it; no check did.

Counted at main on 2026-11-16: of the 14 owed items marked Fixed, the check
watches every pin for 2; 11 cite a proof it sees only in part or not at all;
1 claims no proof.
Of 417 recorded splices that carry their own edit text (79 transcript edits
and 338 patch files), 59 no longer apply to main (5 and 54). A splice that
no longer applies is not itself a defect: a record's proof is of the code at
its own head. Whether any of those 59 mutants has become equivalent is not
established; that takes a reading or a re-run of each.

## What is owed

A mechanical check, as a candidate: for each recorded splice (a results
transcript's `edit_before`, and the patches its close text cites), the text
still occurs in its file at the head. One that does not is reported against
the record that cites it, to be answered with a re-cut and a fresh run, or a
dated note on the record. Close with the check proved to discriminate: a
splice whose `edit_before` no longer occurs reads as a finding, and the
unchanged control does not. The check, when built, starts with those 59 to
answer.

## Related

- owed/release-readiness/t8/03, its dated note (#857).
- #857's review, finding 1.
- `tools/evidence/evidence.mjs` (`touched`).
- owed/release-readiness/t9/74, whose Bounds say this item's first bullet is
  its owed-item case; the two close together.
