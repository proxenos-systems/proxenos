# owed/release-readiness/t9/39 — a two-or-more-line limit on a new member's endpoint and key lines is unpinned
> **Status:** Fixed
> **Kind:** limitation
> **Owed-because:** later-phase
> **Blocking:** none
> **Filed:** 2026-11-15 — rr-phone-compose-s2 (phone-side compose S2, PR 1), on the operator's ruling rr-keyless-row-pin-1 (an owed item, not a refactor in PR 1); number assigned by proxenos-cf
> **Fixed:** PR #992 (2026-12-21) — shipped ios/ProxenosRoot/ProxenosRootTests/MembershipRowSnapshots.swift::eachNewMemberLineWrapsRatherThanCuts; deviation no refactor of the new-member row, because an existing check already fails for a two-line limit on either line, and only this test's comment changed (rr-ios-tests-1); pin ios/ProxenosRoot/ProxenosRootTests/ApprovalScreenGlyphs.swift::noRowShowsAGlyphItsValueDoesNotHold; run 20261222-023542Z-70788-000000 MET 0/1; applies when a line is cut at a width and text size the check draws (320 and 393 pt, at the default, accessibility1 and accessibility5 sizes)

## The gap

LLM Root's approval screen shows a new member's row (`NewMemberSummary`,
`ios/ProxenosRoot/ProxenosRoot/MembershipRows.swift`) with its endpoint and its capability key's
short form, each 16 hex characters (`NewMemberCopy.endpointLine`, `capabilityLine`). The test
`MembershipRowLayout.eachNewMemberLineWrapsRatherThanCuts()` pins that each wraps rather than
being held to ONE line (and that the enrolment line is never cut at all, by a doubled-value
case). It does NOT pin a limit of TWO OR MORE lines on the endpoint or key line: their text is
fixed at 16 characters by the copy functions, so no input can make the line longer to expose
such a limit. At 320 pt and .accessibility1 each runs to at most three lines, so a two-line
limit would hide the tail of the 16-character value at large text sizes while every test stays
green. These are approval rows: a cut fails toward a person approving what they cannot see.

Today neither line carries a line limit: `NewMemberSummary` sets none, and the approval rows'
only line limit sits on a grant card's fingerprint chunk, which is fixed to its own size and
never cuts. The rows sit in the approval screen's `Form`, Ceremony section, through
`ApprovalRows`.

PR 1's screen-wide check (`ApprovalScreenGlyphs`) also requires that no text on the approval
rows is truncated, at 320 pt and the largest text sizes. A two-line limit on these lines may now
fail it, since they run to several lines at .accessibility5. That was not measured in PR 1; it is
line 2 of owed t9/42, and this item stands until a splice shows it.

## The way to a full pin

Make the rows take the already-formatted line (the endpoint and key lines as strings, the way
`MemberRow` takes its detail), so a test can hand a row a line longer than any limit and require
it to grow, as the enrolment-line case does. A refactor of `NewMemberSummary`'s inputs plus that
test; no guarded file.

## Close

Closes when that pin lands and is proved through panoptest `discriminate-ios` (a two-line limit
spliced onto each line, beside the control), cited by run id and counts.

The same limit on the key line is run 20261222-023626Z-74060-000000 MET 0/1, and the control is run 20261222-023704Z-84482-000000 VIOLATED 1/0.
