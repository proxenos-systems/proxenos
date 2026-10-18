# future/0314 — `evidence.mjs touched` stops guarding a pin after its rename

> **Status:** Open
> **Kind:** hardening
> **Blocking:** Not blocking. Revisit when a cited test is first renamed under a closed record, or before the `1.0.0` cut, whichever comes first.

`touched` resolves a record's pins by the names its close texts cite, read at
the record's own rev. A close text is history and never changes, so once a
cited test is renamed (re-verified once, by the trailer the rename's own diff
requires), the cited name matches no fn at any later merge-base, and later
edits to the renamed test are never flagged. Found by the #678 review
(2026-10-17); the operator ruled it a documented blind spot plus this note,
not a mechanism inside that review's fix round (review-fix rule B).

**Bounds.** It needs a rename of a test a registered record cites. None of the
34 flags `touched` raised on the gortyn/phase-7 and phase-8 branches against
`main` on 2026-10-17 was a rename.

**Candidate fixes.**
- A rename trailer that names the new name (`Re-verified: <record> <old> —
  mechanical: renamed to <new>`), with `touched` reading every such trailer on
  the base's history to map old names to new ones.
- Refuse a pin's deletion or rename except under an operator ruling, so every
  rename reaches the operator, who re-pins the record.
- Re-pin the record (a new `criteria_source.rev` and close-text line) as part of
  the rename, so the record itself names the new test.

**The same class, also open (the #678 delta review, 2026-10-17):** a pin
switched off from outside its own attribute block — a `#[cfg]` on its
enclosing `mod`, a file-level `#![cfg]`, a Cargo `[[test]]` or
`required-features` edit — passes `touched`. A fix walks the pin's enclosing
scopes and its target's manifest entry the same way the attribute block is
walked; until then the on-demand review's closed-phase question covers it.
