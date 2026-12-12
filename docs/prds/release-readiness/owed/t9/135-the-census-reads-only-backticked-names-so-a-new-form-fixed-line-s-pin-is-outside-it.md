# owed/release-readiness/t9/135 — The census reads only backticked names, so a new-form Fixed line's pin is outside it

> **Status:** Owed
> **Kind:** limitation
> **Owed-because:** cost
> **Blocking:** None (rr-src1-census-close-1)
> **Filed:** 2026-12-12 — src1-census (release-readiness/src1-census-close), from the t9/75 delta census

## The gap

`evidence.mjs census` (owed/release-readiness/t9/75) reads only backticked `lower_snake` names in a closed doc. An
owed item filed from 2026-12-06 names its pin in its Fixed line's `pin <path>::<test>` field, unbackticked, as the
close-line grammar writes it (`tools/tracker/README.md`, "The close line"). A pin its item backticks nowhere else is
outside the census as that item's citation: no reading of its body, no check for a `Re-verified:` trailer. At
`9f12269152ee809a17cb9c8d7a8fcf4ba1b1923e` that is every new-form Fixed item with a `pin` field, 8 of them (t13/122,
139, 140, 142, 144, 147, 150 and 151), continuation lines read (two of the 8 names are census rows through other
docs). Three of those pins are shell test cases in `.sh` files (t13/140, 142, 150), which the census would not read
as tests even if backticked (its escape (h)). The delta record
(`docs/prds/release-readiness/results/t9-75-census-delta-9f122691/`) checked the 8 by hand from each item's last
Fixed write: none changed in its span (7 pins' files are unchanged; t13/147's changed in doc comments only).

## Bounds

- Measured: 8 items at `9f122691`; the 47 older Fixed lines carry no `pin` field, and a test their prose names
  unbackticked is the census's escape (a).
- A judgment: each later new-form Fixed item adds a pin the census cannot see, so the gap grows with every close.
- t9/74's fix for later PRs inherits it if it takes names the census's way.

## Candidate fix

The census also reads each Fixed field's `pin` value as a citation, dated by the commit that wrote that field,
and lists a pin it cannot read as a test (a `.sh` case) by name rather than dropping it. A cheaper option is for
the close-line grammar to add the pin's bare test name, backticked, beside its `pin <path>::<test>` value: the
census's name pattern (`IDENT` in `tools/evidence/evidence.mjs`) takes only a bare or `module::`-qualified
`lower_snake` name, so the path form backticked whole would still not match. A `.sh` case's name matches neither way
(escape (h)), and the 8 already written stay outside until they are re-read.