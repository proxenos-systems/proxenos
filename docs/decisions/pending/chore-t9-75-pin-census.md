| Id | Date | Decision |
|---|---|---|
| rr-pins-census-dispo-1 | 2026-12-08 | Operator, on the arbiter's recommended split: the t9/75 census's 409 rows take one disposition per group. The 132 changed after their doc's close or with no derived close are owed one re-splice batch (t9/131), pending until it closes and not blocking the repository going public; the 114 whose test moved or is gone are owed a re-point or annotation (t9/132); the other 163 are recorded as known, not re-checked. [§](#rr-pins-census-dispo-1--the-t975-census-dispositions-by-group) |
| rr-pins-9-waiver-3 | 2026-12-08 | Spent. Arbiter: the census commit's local checks read FAIL on exactly the 67 waived lines, the same set the first staged report listed, because their detached trial clone reads no answered file; the repository's own staged checks on the branch read the waiver and pass. |
| rr-pins-9-waiver-2 | 2026-12-08 | Arbiter, amending rr-pins-9-waiver-1 at its true size: the waived stops are 67, one uuid line and 66 lines of the local checks' private class; the answered-stop file holds only the uuid line's key, since no report printed a key for the other 66, which stay listed in the staged report the ruling names. [§](#rr-pins-9-waiver-2--the-census-records-waiver-at-its-true-size) |
| rr-pins-9-waiver-1 | 2026-12-08 | Operator: the disclosure scan's stops on the t9/75 census record are waived, not fixed: every match copies text tracked at main 3ee931d6 (product doc paths, test names, and one splice id from a tracked `Re-verified:` trailer), and the record stays the whole census output. [§](#rr-pins-9-waiver-1--the-census-records-disclosure-stops-are-waived) |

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
