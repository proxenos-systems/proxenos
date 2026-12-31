| Id | Date | Decision |
|---|---|---|
| rr-operator-3651 | 2026-12-30 | Operator: owed `release-readiness/t9/181` closes as fixed when the pull request with the advisory check is merged, `t9/180` is accepted, and the release guide's sentence on what the first rc tag runs for the first time has no count any more. [§](#rr-operator-3651--the-advisory-check-closes-t9181-and-t9180-is-accepted) |
| rr-operator-advisory-words-1 | 2026-12-27 | Operator: approved the words of the advisory check before a release: the job in the release workflow, the steps by hand in the release guide, the security posture statement's row for owed `release-readiness/t9/180`, and a row in our own CI check that every job of the release workflow waits for the new one. The row for `t9/181` leaves the statement. [§](#rr-operator-advisory-words-1--the-words-of-the-advisory-check-before-a-release) |

### rr-operator-3651 — the advisory check closes t9/181 and t9/180 is accepted

- **Date:** 2026-12-30
- **Decided by:** operator
- **Status:** in force
- **Question:** The advisory check before a release stands in the words of rr-operator-advisory-words-1. May owed `release-readiness/t9/181` close as fixed when its pull request is merged? May `release-readiness/t9/180` become accepted: the daily check still does not report an advisory that has no number yet, the release guide has a step by hand for these before each release, and the row in the security posture statement stays? And may the release guide's sentence on what the first rc tag runs for the first time change, since its count of eight things was incomplete?
- **Decision:** Yes to all three. The sentence has no count any more and names the check of the tag and of the packages' age and the check of the locks for advisories, both of which it lacked.
- **Why:** The operator gave no reason. Shown with the question: a count goes wrong with each change; no release can be built on a day with an open finding until it is fixed or accepted in writing; the job itself has not run, since the release workflow runs on a tag only.
- **Supersedes:** none

### rr-operator-advisory-words-1 — the words of the advisory check before a release

- **Date:** 2026-12-27
- **Decided by:** operator
- **Status:** in force
- **Question:** rr-operator-advisory-release-1 and rr-279-answer-1 decided the check and left its words to be shown. Do the job, the steps by hand, the changed rows of the security posture statement and the row in the CI check stand as shown? Shown with the question: the daily check was red in 19 of its last 30 runs, and on such a day no release can be built until the finding is fixed or accepted in writing.
- **Decision:** Yes, as shown. Three of the texts changed after a local review and were shown again: yes, as shown.
- **Why:** The operator gave no reason.
- **Supersedes:** none
