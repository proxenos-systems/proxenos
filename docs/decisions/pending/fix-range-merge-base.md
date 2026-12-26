| Id | Date | Decision |
|---|---|---|
| rr-operator-checks-range-base-1 | 2026-12-25 | Operator: the range report reads a branch's changes from its merge base with main; where there is none, or more than one, the report fails. [§](#rr-operator-checks-range-base-1--where-the-range-report-starts-to-read) |

### rr-operator-checks-range-base-1 — where the range report starts to read

- **Date:** 2026-12-25
- **Decided by:** operator
- **Status:** in force
- **Question:** `scripts/checks.sh range` compares a branch with the tip of main in four places: the changed files, the added lines for the address check, the added ledger rows and the added tests. While main is ahead, what main changed since the fork then reads as the branch's own change. Fix all four, or only the list of changed files? And where the two have more than one merge base, does the report fail as well?
- **Decision:** All four read the branch's changes from its merge base with main. Where there is no merge base, or more than one, the report fails and says so. Nothing else in the checks changes.
- **Why:** The reasons shown: all four comparisons have the same fault; read from one of several merge bases, a change that the branch makes can show as none.
- **Supersedes:** none
