| Id | Date | Decision |
|---|---|---|
| rr-operator-check-names-1 | 2026-12-26 | Operator: the checks' other comparisons see files that were moved and files with a non-ASCII name too; a merge that git refuses for want of a merge base is named as that; a control character in a file name is printed escaped. [§](#rr-operator-check-names-1--which-file-names-the-checks-see) |

### rr-operator-check-names-1 — which file names the checks see

- **Date:** 2026-12-26
- **Decided by:** operator
- **Status:** in force
- **Question:** The last review of the range report's merge-base fix left six small points in `scripts/checks.py`. Fix them in one small PR of their own, or leave them? Four of them change what the checks match: the check of `Re-verified` trailers, the list of changed files at the staged stage and at the commit stage, and the check of added ledger rows. The other two change what a report prints.
- **Decision:** One small PR with exactly these six points. Anything further in the script is a new question. Asked again after the review of that PR, the operator added one point of the same kind (decided 2026-12-26): the check of added ledger rows also reads a file that is moved into `docs/decisions/pending/`.
- **Why:** The reasons shown: four older checks can miss a moved file or one with a non-ASCII name, one message names the wrong cause, and a file name with a line break prints badly.
- **Supersedes:** none
