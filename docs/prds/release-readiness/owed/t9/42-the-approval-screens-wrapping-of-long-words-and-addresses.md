# owed/release-readiness/t9/42 — the approval screen's wrapping of long words and addresses
> **Status:** Owed
> **Kind:** limitation
> **Owed-because:** cost
> **Blocking:** none
> **Note:** checked on a real phone, beside the VoiceOver check, before a build reaches an outside tester (a note, not a gate)
> **Filed:** 2026-11-15 — rr-phone-compose-s2 (phone-side compose S2, PR 1), on the operator's direction that the hyphen and wrap work is tracked here rather than taken further in PR 1 (rr-s2-hyphen-time-2); number assigned by proxenos-cf

## The gap

PR 1 gave LLM Root's approval screen one rule: no row a person approves from shows a glyph that
is not in its value. The rows are set in the typesetting language "zxx", which has no
hyphenation rules, every text on them is built from a String, and nothing is cut
(`ApprovalRows`, `ios/ProxenosRoot/ProxenosRoot/ApprovalRows.swift`; pinned by
`ApprovalScreenGlyphs`). How the rows then wrap long words and addresses, most of all at large
text sizes on narrow phones, is tracked here, one line per finding, and not taken further in
PR 1:

1. **A word longer than the space left on its line splits with no mark.** It splits between
   characters, with nothing added. At .accessibility5 on a 320 pt screen the confirmation words
   "massachusetts-coffee-maryland-pennsylvania" read "massach" / "usetts-coffee-marylan" /
   "d-pennsyl" / "vania"; a relay address splits already at the default size on 320 pt
   ("usw1-1.relay.beta.proxenos.s" / "ystems"). Every character is the value's own, but a reader
   sees a split without a hyphen. (Measured on the iOS 26.5 Simulator, renders in the PR's
   records.)
2. **Whether the cut check closes owed t9/39 is not measured.** PR 1's glyph check also
   requires that no text is truncated. A limit of two or more lines on a new member's endpoint
   or key line (t9/39's gap) may now fail it, since those lines run to several lines at
   .accessibility5; no splice has shown it.
   Closed by PR #992 (2026-12-21). The cut check does fail for a two-line limit on each line: endpoint, run 20261222-023542Z-70788-000000 MET 0/1; key, run 20261222-023626Z-74060-000000 MET 0/1; control, run 20261222-023704Z-84482-000000 VIOLATED 1/0. That closes t9/39.

## Bounds

- The splits grow with the text size and shrink with the width: of the relay renders measured,
  the three at 393 pt and the default size split no segment.
- Nothing here adds or drops a character: the screen-wide rule holds, and a glyph that is not
  in the value remains a stop.
- What VoiceOver receives under the "zxx" setting is unknown: it could not be read in a test.

## Close

Each line closes on its own: line 1 by a decision on the look (keep, mark the split, or another
layout), checked on a real phone; line 2 by a splice of a two-line limit on each line, run
through panoptest `discriminate-ios`, which either closes t9/39 or confirms its gap.
