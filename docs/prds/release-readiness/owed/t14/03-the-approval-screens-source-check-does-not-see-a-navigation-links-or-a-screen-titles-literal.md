# owed/release-readiness/t14/03 — The approval screen's source check does not see a navigation link's or a screen title's literal

> **Status:** Owed
> **Kind:** hardening
> **Owed-because:** cost
> **Blocking:** None: every such title in the approval screen's files is written in a form that is not localized.
> **Filed:** 2026-12-16 — the review re-shape (`docs/prds/phone-ux/composer-and-review-plan.md`, B1), found in its plan check

## The gap

`ApprovalRowSources/theRowFilesBuildNoLocalizedText()` reads the approval screen's source files and
fails on text built from a string literal that the system could localize. Such text carries the app's
language, so a wrapped line may gain a hyphen that is not in the value a person approves.

The check looks only at the view names on its own list. `NavigationLink` and the `.navigationTitle`
modifier are not on it, so `NavigationLink("Icon guide") { … }` or `.navigationTitle("Icon guide")`
would pass. The re-shaped review uses both, for its guide and its list of unchanged members.

## Bounds

The review's own code uses the forms that are safe: a link whose label is
`Text(verbatim: …)`, and `.navigationTitle(Text(verbatim: …))`. Only review of a later edit catches a
literal there. A literal that slips through affects the look of a link or a title, not the signed
bytes.

## Candidate fix

The check is a hand-written reader of Swift source, so widening it needs the operator's approval
first. The off-the-shelf alternative is SwiftSyntax, which would replace the reader rather than add
names to it.
