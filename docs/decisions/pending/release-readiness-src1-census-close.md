| Id | Date | Decision |
|---|---|---|
| rr-932-review1-triage-1 | 2026-12-12 | Arbiter, with the run-verdict file the operator's pick: #932's first review is triaged: the hand check of the pins their items name only in a Fixed line dates each from its item's last Fixed write, so t13/142's pin, re-proved after its edits, joins no batch; #910's 14 cited run verdicts are committed beside the delta record; three findings are declined. [§](#rr-932-review1-triage-1--932s-first-review-the-hand-checks-anchor-and-the-cited-run-verdicts) |
| rr-src1-census-round1-triage-1 | 2026-12-12 | Arbiter: the local round's findings on the t9/75 delta: the record's account of t13/142's change is corrected and named a candidate weakening, the close texts say where #910's run ids are recorded, and two smaller record fixes go in; two nits are declined. [§](#rr-src1-census-round1-triage-1--the-local-rounds-findings-on-the-t975-delta) |
| rr-src1-census-waiver-1 | 2026-12-12 | Arbiter, under the operator's earlier waiver for #910: the disclosure scan's 60 stops on the t9/75 delta census's output are waived, not fixed: every stopped line copies a line of the census record already tracked on main, and the record stays the census's whole output. [§](#rr-src1-census-waiver-1--the-delta-census-outputs-disclosure-stops-are-waived) |
| rr-src1-census-close-1 | 2026-12-12 | Arbiter, with the new owed item's Blocking the operator's pick: t9/75 closes Fixed on the census and its delta at 9f122691, with t9/131 and t9/132 open as deviations; the census's unreadable Fixed-line pins are checked by hand, and the gap is a new owed item, Blocking None. [§](#rr-src1-census-close-1--t975-closes-fixed-on-the-census-and-its-delta-at-9f122691) |

### rr-src1-census-close-1 — t9/75 closes Fixed on the census and its delta at 9f122691

- **Date:** 2026-12-12
- **Decided by:** arbiter; the new owed item's Blocking value is the operator's pick
- **Status:** partly superseded by rr-932-review1-triage-1
- **Question:** The t9/75 census ran at 3ee931d6, and work merged after it was not covered (t9/74 is open). What does closing t9/75 for the source gate's SRC-1 take, and how is it recorded?
- **Decision:** The census is re-run at 9f122691 and recorded as one summary file, with the full census output it cites by hash committed beside it. t9/75 closes Fixed, and its close cites #910's cited batch by run id and counts. t9/131 and t9/132 stay open, Blocking: No, and are named as deviations. The census reads only backticked names, so the 8 new-form Fixed-line pins it cannot read are checked by hand at 9f122691; the one that changed with no trailer joins t9/131's batch. The instrument gap is a new owed item, with Blocking None.
- **Why:** The delta is the one part of t9/75's ask the census record did not cover. The census's dispositions already decide each changed row's fate, and a hand check closes the unreadable pins at this head without a tool change.
- **Supersedes:** none

### rr-src1-census-waiver-1 — the delta census output's disclosure stops are waived

- **Date:** 2026-12-12
- **Decided by:** arbiter, under the operator's earlier waiver of the same lines for #910 (rr-pins-9-waiver-1)
- **Status:** in force
- **Question:** The disclosure scan stops on 60 lines of the t9/75 delta census's committed output (59 of the private class and one uuid line), and the commit-msg hook refuses the uuid line. Are they fixed or waived?
- **Decision:** Waived. Each stopped line is byte for byte a line of the census record at 3ee931d6 already tracked on main, which rr-pins-9-waiver-1, -2 and -4 waived there; the record stays the census's whole output. The uuid line's answer, under the same key main already answers at the old path, goes in this branch's answered-stop file.
- **Why:** Cutting or redacting a line would make the record differ from what the census printed, and the text is already tracked on main.
- **Supersedes:** none

### rr-src1-census-round1-triage-1 — the local round's findings on the t9/75 delta

- **Date:** 2026-12-12
- **Decided by:** arbiter
- **Status:** partly superseded by rr-932-review1-triage-1
- **Question:** The local round over the delta record and the close texts found two major and two minor findings and three nits. Which are fixed, and how?
- **Decision:** One docs-only fix commit. The record's account of t13/142's change is corrected: its asserted lines and its setup are unchanged, the string its check matches was shortened, and that is named a candidate weakening for t9/131's re-splice. The close texts say that #910's 14 run ids and their verdicts are recorded in its pull-request description, not in a committed file, rather than registering a record for them. t13/147's row names its two comment edits exactly, t9/75's Fixed line separates #910's census from this close's delta, and the comparison table counts the changed-covered rows that read differently. The nits on t9/131's title and on the Filed line's source are declined.
- **Why:** A record must say exactly what changed and where its proof lives. Registering a record only to commit run verdicts already accepted at #910's merge costs more than stating where they are; the arbiter reads the runs themselves at the record check.
- **Supersedes:** none

### rr-932-review1-triage-1 — #932's first review: the hand check's anchor and the cited run verdicts

- **Date:** 2026-12-12
- **Decided by:** arbiter; committing the run verdicts is the operator's pick
- **Status:** in force
- **Question:** #932's first review found that the delta record's hand check dated each pin its item names only in a Fixed line from the item's first Fixed write, so t13/142's pin read as changed although its item was closed again later citing a run made after the edits; it also asked for the cited runs' verdicts in a committed file, and raised three more points. Which are fixed, and how?
- **Decision:** One docs-only fix commit. The hand check dates each pin from the last commit that writes its item's Fixed field. t13/142's pin was re-proved by the run its Fixed field now cites, at a head holding all three edits, so it joins no batch, and every clause sending it to t9/131 goes. t9/75's Fixed line names both PRs. t9/131 states that the census record's status-line rule takes an item's first Fixed write, so a row whose item was closed again later may already be re-proved. The 14 runs of #910's cited batch are committed beside the delta record, one line each with run id, suite, head, dirty flag and verdict, written by a stated command from each run's meta.json, and the close texts point at that file. The points on SRC-1's scope and on committing the full census output are declined with a reply each.
- **Why:** A pin's proof is the newest one its item cites, the anchor owed t9/135's candidate fix also uses. A committed verdict file outlives the run store and the pull-request description.
- **Supersedes:** rr-src1-census-close-1 (in part: the sentence that the changed pin joins t9/131's batch), rr-src1-census-round1-triage-1 (in part: the text-only form for #910's run ids and verdicts, and the candidate-weakening disposition for t9/131)
