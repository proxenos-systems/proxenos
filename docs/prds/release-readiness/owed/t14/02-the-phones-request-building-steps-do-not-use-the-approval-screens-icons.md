# owed/release-readiness/t14/02 — The phone's request-building steps do not use the approval screen's icons

> **Status:** Fixed
> **Kind:** deferred-feature
> **Owed-because:** later-phase
> **Blocking:** The phone's first request-building screen: it takes its icons from the shared list when it ships.
> **Filed:** 2026-12-16 — the review re-shape (`docs/prds/phone-ux/composer-and-review-plan.md`, B1), from owed/release-readiness/t9/50's third scope line
> **Fixed:** 9d0732655 (2026-12-28) — shipped ios/ProxenosRoot/ProxenosRoot/ApprovalGlyph.swift::renew; deviation Renew is one button and not a screen of steps, so it shows one icon, and a later request-building screen brings its own check; pin ios/ProxenosRoot/ProxenosRootTests/RenewalTests.swift::theButtonSaysWhatItSignsWithTheListsIcon; run 20261228-191851Z-30306-000000 MET 0/1; applies when LLM Root offers to prepare a renewal

## The gap

owed/release-readiness/t9/50 asks for the same icons where a person builds a request and where they
approve it, so one mark means one thing in both places. LLM Root has no request-building steps yet:
every request it reviews is imported from a file. The review re-shape could therefore prepare the
icons but not show them in a second place.

What exists is the one list: `ApprovalGlyph` and `ApprovalMarker` in
`ios/ProxenosRoot/ProxenosRoot/ApprovalGlyph.swift`. The review's rows take their icons from it, and
the icon guide draws every entry on it.

## Candidate fix

The plan's B2 (Renew) adds the first request-building screen. That screen, and each later one, takes
every icon it shows from the list. An icon the list lacks is added to the list, with its meaning and
an example, so the guide shows it too.

Closes when the first request-building screen ships, and a check proved to discriminate by a splice
shows that its icons come from the list.
