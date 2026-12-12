| Id | Date | Decision |
|---|---|---|
| rr-src1-census-waiver-1 | 2026-12-12 | Arbiter, under the operator's earlier waiver for #910: the disclosure scan's 60 stops on the t9/75 delta census's output are waived, not fixed: every stopped line copies a line of the census record already tracked on main, and the record stays the census's whole output. [§](#rr-src1-census-waiver-1--the-delta-census-outputs-disclosure-stops-are-waived) |
| rr-src1-census-close-1 | 2026-12-12 | Arbiter, with the new owed item's Blocking the operator's pick: t9/75 closes Fixed on the census and its delta at 9f122691, with t9/131 and t9/132 open as deviations; the census's unreadable Fixed-line pins are checked by hand, and the gap is a new owed item, Blocking None. [§](#rr-src1-census-close-1--t975-closes-fixed-on-the-census-and-its-delta-at-9f122691) |

### rr-src1-census-close-1 — t9/75 closes Fixed on the census and its delta at 9f122691

- **Date:** 2026-12-12
- **Decided by:** arbiter; the new owed item's Blocking value is the operator's pick
- **Status:** in force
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
