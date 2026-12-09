| Id | Date | Decision |
|---|---|---|
| rr-910-record-5 | 2026-12-08 | Spent. Arbiter: the record-text diff is accepted by hash after the verifier's recount. |
| rr-910-record-4 | 2026-12-08 | Spent. Operator, in the arbiter's tab: the release-engineering-followups bullet takes the reworded line, and t9/131's title and file name stay, with the rename left to a follow-up docs PR. |
| rr-910-record-3 | 2026-12-08 | Spent. Arbiter, on #910's record check: seven wording fixes to the census record texts before the merge clear. The texts count only an accepted `Re-verified:` trailer as a re-check, and say that 9 rows carry one the census refused in form. |
| rr-910-step6-sheet-1 | 2026-12-08 | Spent. Arbiter, on #910's freeze sheet: the self-test splices are proved in the generic-parser form (exit code plus a named error row), three more claims get their own splices, and the grouping suite's description in panoptest.toml is rewritten to the seven rows the self-test decides, in its order. |
| rr-910-delta-triage-1 | 2026-12-08 | Spent. Arbiter, on #910's delta review: the census summary names its instrument by the commit that regenerated the record as well as by its sha256, because the merge of main changed the file in the tree; the review's findings on code merged in from main are routed out of this PR. |
| rr-pins-9-waiver-4 | 2026-12-08 | Arbiter, extending rr-pins-9-waiver-1 on its own basis: the regenerated census record adds one line of the local checks' private class, a test name tracked at main 3ee931d6, kept as printed; the waived set is now 68 stops, one uuid line and 67 of the private class, with no answered-stop line for the new one. [§](#rr-pins-9-waiver-4--the-census-records-waiver-after-the-regeneration) |
| rr-910-review1-triage-2 | 2026-12-08 | Operator, on the arbiter's triage of #910's first review: the census reads the four closed docs its corpus left out and the record is regenerated at the same head; a change after the doc's close is grouped before a later citation, so 31 rows move to the t9/131 re-splice; the review's other non-fixed findings are declined with a reason on each thread. [§](#rr-910-review1-triage-2--the-census-corpus-widened-and-a-change-after-the-close-grouped-first) |
| rr-pins-census-dispo-1 | 2026-12-08 | Operator, on the arbiter's recommended split: the t9/75 census's 409 rows take one disposition per group. The 132 changed after their doc's close or with no derived close are owed one re-splice batch (t9/131), pending until it closes and not blocking the repository going public; the 114 whose test moved or is gone are owed a re-point or annotation (t9/132); the other 163 are recorded as known, not re-checked. [§](#rr-pins-census-dispo-1--the-t975-census-dispositions-by-group) |
| rr-pins-9-waiver-3 | 2026-12-08 | Spent. Arbiter: the census commit's local checks read FAIL on exactly the 67 waived lines, the same set the first staged report listed, because their detached trial clone reads no answered file; the repository's own staged checks on the branch read the waiver and pass. |
| rr-pins-9-waiver-2 | 2026-12-08 | Arbiter, amending rr-pins-9-waiver-1 at its true size: the waived stops are 67, one uuid line and 66 lines of the local checks' private class; the answered-stop file holds only the uuid line's key, since no report printed a key for the other 66, which stay listed in the staged report the ruling names. [§](#rr-pins-9-waiver-2--the-census-records-waiver-at-its-true-size) |
| rr-pins-9-waiver-1 | 2026-12-08 | Operator: the disclosure scan's stops on the t9/75 census record are waived, not fixed: every match copies text tracked at main 3ee931d6 (product doc paths, test names, and one splice id from a tracked `Re-verified:` trailer), and the record stays the whole census output. [§](#rr-pins-9-waiver-1--the-census-records-disclosure-stops-are-waived) |

### rr-pins-9-waiver-4 — the census record's waiver after the regeneration

- **Date:** 2026-12-08
- **Decided by:** arbiter
- **Status:** in force
- **Question:** Regenerating the census record with the four closed docs its corpus left out (rr-910-review1-triage-2) adds one census line that the local checks' private class stops on: a `not_a_test` row whose name is a test tracked at main 3ee931d6. Does the waiver cover it?
- **Decision:** Yes, on rr-pins-9-waiver-1's own basis. The row is kept as the census printed it. The waived set is now 68 stops: one uuid line and 67 lines of the private class. As in rr-pins-9-waiver-2, the answered-stop file gains no line, because no report printed a key for it.
- **Why:** The line copies text already tracked at main. Cutting or redacting it would make the record differ from what the census printed.
- **Supersedes:** none (amends rr-pins-9-waiver-2's count)

### rr-910-review1-triage-2 — the census corpus widened, and a change after the close grouped first

- **Date:** 2026-12-08
- **Decided by:** operator
- **Status:** in force
- **Question:** #910's first review found that the census corpus leaves out closed docs (byzantion's two phase-10 files, `byzantion/vllm-backend.md` and `repo-correctness-hardening.md`), and that a row whose test changed after its doc's close is grouped as unchanged since a later citation when the doc wrote its name again. Measured at the census head: the four docs add 244 rows, 17 of them changed and uncovered; 31 of the 60 rows in that group changed after the close. Widen and regenerate, or name the gap? And move the 31?
- **Decision:** Widen the corpus to the four docs and regenerate the census record at the same head: phase-10 takes the minor-bump close rule, and the two other docs have no close rule, so their rows group as `unknown-close`. Test a change after the close before a later citation, so the 31 rows go to `changed-after-close` and the t9/131 re-splice, and 29 stay recorded. Decline the review's findings 2, 4, 8, 9 and 10, each with a reason on its thread.
- **Why:** The record says it covers the closed docs, and it did not. A later citation writes a name again but does not re-check its test, so it cannot excuse a change made after the close.
- **Supersedes:** none (the group counts in rr-pins-census-dispo-1 stand as decided; the record now holds 177 rows for t9/131, 117 for t9/132 and 132 recorded)

### rr-pins-census-dispo-1 — the t9/75 census dispositions, by group

- **Date:** 2026-12-08
- **Decided by:** operator
- **Status:** in force
- **Question:** The t9/75 census found 409 citations (of 348 distinct tests) whose test changed with no `Re-verified:` trailer, in five groups by cause. How is each disposed of before the repository goes public?
- **Decision:** One disposition per group, the arbiter's recommended split. `changed-after-close` (126) and `unknown-close` (6) are owed as one re-splice batch, `owed/release-readiness/t9/131`, run on the fleet's Linux and Windows hosts under the fleet lock; it does not block going public, and the census record marks those 132 citations pending until it closes. `moved-renamed-or-deleted` (114) is owed as a docs item, `owed/release-readiness/t9/132`, to re-point or annotate each cite. `same-phase-before-close` (103) and `unchanged-since-a-later-citation` (60) are recorded as known, not re-checked.
- **Why:** A group says how a test came to change, not whether it still discriminates, so none of these dispositions is written as a re-check. The re-splices need fleet runs and are a batch of their own, beyond the census PR.
- **Supersedes:** none

### rr-pins-9-waiver-2 — the census record's waiver at its true size

- **Date:** 2026-12-08
- **Decided by:** arbiter
- **Status:** in force
- **Question:** The waiver was first counted at 134 stops, but each stop had been counted twice. Only the uuid line has a key that a report printed; the local checks print none for their private class and do not read answered stops. What does the waiver cover, and what goes in the answered-stop file?
- **Decision:** It covers the same set at its true size: 67 stops, one uuid line and 66 lines of the private class. The answered-stop file holds exactly the uuid line's key. The 66 are waived as the staged report lists them, so the local checks' disclosure row still reads FAIL with exactly those lines.
- **Why:** An answered-stop line names a key that a report printed. The local checks cannot read a waiver, and owed t9/129 carries the fixes: narrowing the class, or teaching the local checks to read answered stops.
- **Supersedes:** none (amends rr-pins-9-waiver-1)

### rr-pins-9-waiver-1 — the census record's disclosure stops are waived

- **Date:** 2026-12-08
- **Decided by:** operator
- **Status:** in force, as amended by rr-pins-9-waiver-2
- **Question:** The disclosure scan stops the t9/75 census record on one uuid line and on many lines matching a contributor-local private class. Should those lines be waived, or should the committed data be cut down or redacted?
- **Decision:** All of them are waived. The record is committed whole.
- **Why:** Every match copies text already tracked at main 3ee931d6: product doc paths, test names, and one splice id quoted from a tracked `Re-verified:` trailer. Cutting rows or redacting text would make the record differ from what the census printed.
- **Supersedes:** none
