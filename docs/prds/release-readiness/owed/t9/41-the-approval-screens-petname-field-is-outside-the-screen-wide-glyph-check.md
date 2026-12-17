# owed/release-readiness/t9/41 — the approval screen's petname field is outside the screen-wide glyph check
> **Status:** Fixed
> **Kind:** limitation
> **Owed-because:** cost
> **Blocking:** none (the operator did not make it a gate)
> **Filed:** 2026-11-15 — rr-phone-compose-s2 (phone-side compose S2, PR 1), on the operator's ruling rr-petname-field-1 (the field stays as it is in PR 1, the gap is owed); number assigned by proxenos-cf
> **Fixed:** PR #958 (2026-12-16) — shipped: the review repeats the name whole, as "Local name: …",
> under its one-line field, inside the screen-wide glyph check; deviation: the fixture holds the
> 64-byte name in the field, which import fills from the proposal, not in a request; the field
> itself stays one line (rr-petname-field-1); pin, record T9f, at 72d953ea: splice d
> (`1c94440e64e07315`), the repeated name limited to one line: `20261217-050246Z-84491-000000` MET,
> 1 run / 1 failed; control `20261217-045556Z-51460-000000` VIOLATED, 1 run / 1 passed

## The gap

LLM Root's approval screen holds one rule for every row a person approves from: no glyph that
is not in the value (no added hyphen, no cut), pinned by `ApprovalScreenGlyphs` in
`ios/ProxenosRoot/ProxenosRootTests/ApprovalScreenGlyphs.swift`. One request-supplied value on
that screen is outside it: a new member's proposed petname, shown in an editable one-line
`TextField` in the new-member row (`ApprovalRows.newMemberRow`,
`ios/ProxenosRoot/ProxenosRoot/ApprovalRows.swift`). The field is UIKit-backed, so the glyph
count, which reads SwiftUI's text layout, cannot see it, and the source check reads only its
placeholder. A one-line field never wraps, so it adds no hyphen; but a proposal longer than the
field scrolls, and its tail can be out of view while the person approves.

## Bounds

- The value is bounded at approval: at most 64 UTF-8 bytes and the safe-character rule
  (`DeviceIdentity.petnameError`, checked at decode, `CeremonyRequest.swift`, and again at sign,
  `CeremonyEngine.swift`).
- The petname is the person's local name for the member, never signed or distributed; the
  member is identified on the same row by its allocated identity and confirmation words, which
  are under the rule.
- How many characters of a 64-byte proposal show in the field at 320 pt, at the default size
  and the largest text sizes, was not measured.

## Candidate fix

Show the proposal as text above the field (verbatim, so under the rule and its checks) and keep
the field for the person's edit; or a field that grows to several lines. Either is a change to
the new-member row's form, for the operator.

## Close

Closes when the proposal is shown whole under the screen-wide rule, pinned by a fixture with a
64-byte proposal in `ApprovalScreenGlyphs`, and proved through a splice that cuts it.
