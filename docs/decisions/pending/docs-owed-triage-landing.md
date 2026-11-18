| Id | Date | Decision |
|---|---|---|
| rr-863-delta-1 | 2026-11-17 | Arbiter, provisional pending its read of the fix commits: the rulings on #863's delta review: the gates row's Decision stays as the operator decided it, owed t9/15 and t9/18 say that the approval settled their conditional wording, the t4/09 inconsistency gets a dated note on each of the four items, and the tracker's citation gap is owed t9/63. [§](#rr-863-delta-1--the-arbiters-rulings-on-863s-delta-review) |
| rr-863-triage-1 | 2026-11-17 | Arbiter, provisional pending the delta round: the rulings on #863's review triage: t9/37's suffix is dropped, since t9/37 was not among the bulk approval's proposals and stays queued for the operator; t4/09 is kept at Gate RELEASE as its own conditional gate, with the inconsistency with t4/15 to t4/17 settled at the release-readiness close. [§](#rr-863-triage-1--the-arbiters-rulings-on-863s-review-triage) |
| rr-owed-dist-lines-1117-1 | 2026-11-17 | Operator: two lines are added to the release plan's outside-distribution list, DIST-14 for owed t13/85 and DIST-15 for owed t13/98, each recording the rule its item's Blocking line already states. [§](#rr-owed-dist-lines-1117-1--two-outside-distribution-lines-for-t1385-and-t1398) |
| rr-owed-groups-1117-1 | 2026-11-17 | Operator: grouping several owed items into one future waits for the release-readiness close, where it is decided (or reconsidered); the operator expects it to be possible. [§](#rr-owed-groups-1117-1--grouping-owed-items-into-futures-waits-for-the-close) |
| rr-owed-values-1117-1 | 2026-11-17 | Operator: "None" and "after 1.0" stay two separate Blocking values. [§](#rr-owed-values-1117-1--none-and-after-10-stay-two-values) |
| rr-owed-t13-27-1117-1 | 2026-11-17 | Operator: owed t13/27 keeps Gate RELEASE; its fix is an opt-in control in the app's recipe editor, and the editor shows a warning (an icon with hover text) when it is set, that it can let a sandbox reach the local network. [§](#rr-owed-t13-27-1117-1--t1327-keeps-gate-release-and-the-control-warns) |
| rr-owed-bulk-1117-1 | 2026-11-17 | Operator: the triage's "after 1.0" and "None" proposals are approved, with two changes: owed t9/43 becomes Gate RELEASE, closed by the per-source cap in the relay door's build; owed t13/99 is fixed before the next tester disk image. [§](#rr-owed-bulk-1117-1--the-after-10-and-none-proposals-are-approved-with-two-changes) |
| rr-owed-gates-1117-1 | 2026-11-17 | Operator: the 32 newly gating rows of the owed triage (28 Gate RELEASE, 4 before public launch) are approved as proposed. [§](#rr-owed-gates-1117-1--the-32-newly-gating-rows-are-approved) |

### rr-863-delta-1 — the arbiter's rulings on #863's delta review

- **Date:** 2026-11-17
- **Decided by:** arbiter
- **Status:** provisional pending the arbiter's read of the fix commits
- **Question:** The delta review of #863 found that the gates row's Decision had gained an implementation fact the operator did not decide, that the rewording of owed t9/15 and t9/18 removed or left stale the conditional wording the operator approved, that the t4/09 inconsistency with t4/15 to t4/17 sat only in ledger prose, and that nothing checks line-range citations into the release-readiness README. What follows?
- **Decision:** The gates row's Decision is restored to what the operator decided; the 32nd-row fact stays in the PR body. t9/15 and t9/18 end with the approval as what settled the old conditional: t9/18 "This reading goes past the item's text, which names `ci.yml`; the gate was approved on it", t9/15 "No gate criterion names it; the gate was approved as a judgment call", values unchanged. Owed t4/09, t4/15, t4/16 and t4/17 each gain a dated one-sentence note naming the inconsistency, settled with the values at the release-readiness close. The citation gap is filed as owed t9/63, Blocking None as the arbiter's default. The rewording of t11/09 and t11/10 stays, since it adds a cross-reference and removes nothing approved.
- **Why:** An approved line is not ours to tidy, but the approval is what settled the conditional it carried, and a reference to a private report is not a reference. The close triage walks items, not fragments.
- **Supersedes:** none

### rr-863-triage-1 — the arbiter's rulings on #863's review triage

- **Date:** 2026-11-17
- **Decided by:** arbiter
- **Status:** provisional pending the delta round
- **Question:** The review of #863 found that owed t9/37 carried a "kept by rr-owed-bulk-1117-1" suffix beside a sentence saying its line is not yet put to the operator, and that owed t4/09 is Gate RELEASE while owed t4/15 to t4/17, which hold the same trigger, are None. What do the two lines say?
- **Decision:** t9/37's suffix is dropped and its line left as filed: it was not among the bulk approval's proposals, and its Blocking line and severity stay queued for the operator, together with owed t8/08's. t4/09 stays at Gate RELEASE, its own conditional gate approved among the 32; the inconsistency with t4/15 to t4/17 is settled with the values at the release-readiness close.
- **Why:** The arbiter corrected its own earlier statement that the bulk approval had answered t9/37's Blocking value. A gate approved among the 32 is not moved in a review fix.
- **Supersedes:** none

### rr-owed-dist-lines-1117-1 — two outside-distribution lines for t13/85 and t13/98

- **Date:** 2026-11-17
- **Decided by:** operator, first-hand in the arbiter's tab
- **Status:** in force
- **Question:** Owed t13/85 and t13/98 keep gates on outside testers that no line of the release plan's "Before outside distribution" list names. Add a line for each to that list, or state in each item why it is not on it?
- **Decision:** Add the lines. DIST-14 records t13/85's rule (no outside tester's mesh is composed unless the coordinator's capability key is made and destroyed on the tester's own machine and never reaches a company machine) and DIST-15 records t13/98's (no outside tester gets a build before the root app's keychain service string is renamed). Each restates its item's Blocking line; nothing else in the list changes.
- **Why:** None given beyond the decision.
- **Supersedes:** none

### rr-owed-groups-1117-1 — grouping owed items into futures waits for the close

- **Date:** 2026-11-17
- **Decided by:** operator, first-hand in the arbiter's tab
- **Status:** in force
- **Question:** The triage proposed groups of "after 1.0" owed items that could each become one future. Decide the grouping with the Blocking lines?
- **Decision:** Later. The operator expects that collapsing several owed items into one future should be possible; it is decided, or reconsidered, at the release-readiness close. A grouped future needs a tracker change first (today one owed item promotes to one future), so nothing changes in this PR.
- **Why:** None given beyond the decision.
- **Supersedes:** none

### rr-owed-values-1117-1 — "None" and "after 1.0" stay two values

- **Date:** 2026-11-17
- **Decided by:** operator, first-hand in the arbiter's tab
- **Status:** in force
- **Question:** Should the Blocking values "None" and "after 1.0" be merged into one?
- **Decision:** No. They stay two values.
- **Why:** None given beyond the decision.
- **Supersedes:** none

### rr-owed-t13-27-1117-1 — t13/27 keeps Gate RELEASE, and the control warns

- **Date:** 2026-11-17
- **Decided by:** operator, first-hand in the arbiter's tab
- **Status:** in force
- **Question:** The triage proposed Gate RELEASE for owed t13/27, which has no recipe-editor control for a destination's private-address opt-in. Keep that value, and how should the control behave?
- **Decision:** t13/27 keeps Gate RELEASE. Its fix is an opt-in control in the app's recipe editor, and when it is set the editor shows a warning, an icon with hover text, that it can let a sandbox reach the local network. The item's text says so.
- **Why:** None given beyond the decision.
- **Supersedes:** none

### rr-owed-bulk-1117-1 — the "after 1.0" and "None" proposals are approved, with two changes

- **Date:** 2026-11-17
- **Decided by:** operator, first-hand in the arbiter's tab
- **Status:** in force
- **Question:** Approve the owed triage's "after 1.0" and "None" proposals, and the kept lines that already hold those values?
- **Decision:** Approved, with two changes. Owed t9/43 becomes Gate RELEASE, closed by the per-source connection cap in the relay door's build (rr-join-r2b). Owed t13/99 is fixed before the next tester disk image.
- **Why:** None given beyond the decision.
- **Supersedes:** none

### rr-owed-gates-1117-1 — the 32 newly gating rows are approved

- **Date:** 2026-11-17
- **Decided by:** operator, first-hand in the arbiter's tab
- **Status:** in force
- **Question:** Approve the owed items the triage newly gave a gating value: 28 at Gate RELEASE and 4 at before public launch?
- **Decision:** Approved as proposed. Owed t13/27 is settled by rr-owed-t13-27-1117-1.
- **Why:** None given beyond the decision.
- **Supersedes:** none
