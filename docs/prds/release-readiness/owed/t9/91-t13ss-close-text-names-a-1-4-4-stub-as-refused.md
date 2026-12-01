# owed/release-readiness/t9/91 — T13s's close text names a 1.4.4 stub as refused

> **Status:** Owed
> **Kind:** limitation
> **Owed-because:** cost
> **Blocking:** None (the arbiter's default; not an operator ruling, and the operator may set it)
> **Filed:** 2026-11-26 — the tooling lane, from #856's delta review (run 45715353894), on the
> arbiter's ruling rr-856-delta-routing-1; number assigned by the orchestrator

## The gap

T13s's close text for owed t13/99 (`docs/prds/release-readiness/README.md` Close texts, T13s's t13/99 entry; line 5504 at 495bba09) reads "a stub bun
printing 1.4.4 refused, exit 1". When it was written the pinned bun was 1.4.2, so a stub printing
another version was refused. Since #869, `.bun-version` reads `1.4.4`: a stub printing 1.4.4 now
matches the pin, and the sentence no longer describes what the check would do.

The close text is indexed by its evidence record (`results/transcripts/T13s/t13-99/`), so a note in
it would be a record revision. It is not edited.

## What is owed

A dated statement, findable from T13s's close text, that the refused stub's version is the pin's
own since #869, with what the check refuses now (a stub printing any version other than
`.bun-version`'s). Its form is the next record pass's or a ruling's.

## What closes it

That statement exists, or a later record re-proves the version refusal at the 1.4.4 pin and its
close text is the one a reader finds.
