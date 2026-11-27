# owed/release-readiness/t9/72 — eight owed Blocking lines say both "not an operator ruling" and "kept by" one

> **Status:** Owed
> **Kind:** defect
> **Severity:** low
> **Owed-because:** cost
> **Blocking:** None (the arbiter's default; not an operator ruling, and the operator may set it):
> the values are docs text read by the close triage, and no code or gate reads them.
> **Filed:** 2026-11-18 — rr-owed-verify, from #865's second delta review (run 44425950723, a
> summary finding at `owed/release-readiness/t9/40:7`, on text #863 landed), on the arbiter's terms;
> number assigned by proxenos-cf

*Severity low is the filer's proposal; the severity is the operator's call, pending.*

## The gap

#863's owed triage appended "(kept by rr-owed-bulk-1117-1)" to eight Blocking lines that still say
"(the arbiter's default; not an operator ruling, and the operator may set it)" (seven verbatim;
t9/38 in other words: "the arbiter's default, set after the investigator's report,
rr-t9-38-report-1; not an operator ruling, and the operator may set it"):

- `None`, with both clauses: t9/40, t9/45, t9/47.
- `No`, with both clauses: t9/38, t11/11, t13/91, t13/96, t13/97.

Each of these lines says two things at once: that its value is not an operator ruling, and that an
operator ruling kept it. #863's own review found the same pair on t9/37, and rr-863-triage-1 dropped
the suffix there, because t9/37 was not among the bulk approval's proposals.

Five of the eight also read `No`. rr-owed-values-1117-1 keeps two Blocking values, "None" and
"after 1.0", and `No` is neither.

## Bounds

- Docs only. No code, CI job or gate reads a Blocking value.
- The close triage cannot tell from these lines whether each value is settled. If it trusts the
  suffix, it may skip an item the operator never ruled on. If it trusts the clause, it may re-ask
  one the operator already approved.
- UNVERIFIED: whether each of the eight was among rr-owed-bulk-1117-1's proposals. That decides
  which half of each line is wrong.

## Candidate fix

- For each item, read whether the bulk approval's proposal list named it:
  - if it did, drop the "not an operator ruling" clause;
  - if it did not, drop the suffix, as rr-863-triage-1 did for t9/37.
- Make `No` read `None` where the meaning is the same, or put the line to the operator.
- A lint rule could refuse a Blocking line that carries both the default clause and a "kept by"
  suffix.
