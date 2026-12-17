| Id | Date | Decision |
|---|---|---|
| rr-dist13-relay-row-1 | 2026-12-16 | Operator: DIST-13's list of required fixes describes the row for a changed relay instead of quoting its name, which the reworked review changed; the condition is the same. [§](#rr-dist13-relay-row-1--dist-13-describes-the-changed-relay-row) |
| rr-phone-review-b1-1 | 2026-12-16 | Operator, with the arbiter's reversible picks: the reworked review's new strings are approved word for word; "Close without signing" leaves the review and keeps the request loaded; t9/50 closes with the review PR, the composer-steps line a stated deviation carried by a new owed item; the review's warning sits beside relay, removal and key changes in a file request; status glyphs and the text markers join the icon guide, and grant cards join the detail sequence. [§](#rr-phone-review-b1-1--the-reworked-approval-reviews-strings-and-shape) |

### rr-dist13-relay-row-1 — DIST-13 describes the changed-relay row

- **Date:** 2026-12-16
- **Decided by:** operator
- **Status:** in force
- **Question:** DIST-13's list of required fixes quotes a "Relay changed" row. The reworked review names that row by what changed, "Relay address changed" or "Relay region changed", so the quoted name is no longer on the screen. Change the words?
- **Decision:** Yes, in the list of required fixes only: it now says the row for a changed relay shows both the old and the new address. The condition is unchanged. The caveats keep the old name, because they describe builds without the fixes.
- **Why:** The reason the arbiter put to the operator: the quoted name is gone from the screen. The operator gave none of their own.
- **Supersedes:** rr-tester-rule-dist-2 (in part: the quoted row name)

### rr-phone-review-b1-1 — the reworked approval review's strings and shape

- **Date:** 2026-12-16
- **Decided by:** operator (the strings, "Close without signing", t9/50's close, and the ↻ guide line); arbiter, told to the operator for veto (where the warning sits, what the icon guide lists, and the detail sequence)
- **Status:** in force
- **Question:** The review session's plan pre-check asked:
  - whether its list of new short lines, headers, buttons, detail labels and icon-guide entries could ship as written;
  - whether "Close without signing" discards the request or only leaves the review;
  - whether t9/50 closes in this PR, given that the phone has no request-building steps yet to reuse the icons;
  - which rows of a file request carry the "check with the sender" warning;
  - whether the baseline status glyphs and the + − ~ text markers belong in the icon guide, and whether the ↻ marker of a reissued grant gets a guide line of its own;
  - whether grant cards join the detail view's Previous and Next sequence.
- **Decision:**
  - the strings are approved word for word, the two icons with two meanings kept;
  - "Close without signing" leaves the review and keeps the request loaded, with a row to reopen it; views only;
  - t9/50 closes in this PR, its composer-steps line stated as a deviation, and a new owed item carries "the composer takes its glyphs from the one list" to the renewal composer;
  - the warning sits beside every relay row, a removed member, an endpoint change and every capability-key event in a file request, and not beside a new member;
  - the status glyphs and the text markers join the guide, and grant cards join the detail sequence;
  - ↻ gets its own guide line, "Grant reissued".
- **Why:**
  - a true discard would add model behaviour, past the plan's views-and-strings scope;
  - the icon list ships now, and the composer that reuses it is the next session's;
  - adding a machine is a file request's usual purpose, while relay, removal and key changes are the unexpected ones;
  - the guide should explain every mark the review draws.
- **Supersedes:** none
