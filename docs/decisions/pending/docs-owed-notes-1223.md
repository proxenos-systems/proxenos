| Id | Date | Decision |
|---|---|---|
| rr-posture-rows-10 | 2026-12-23 | Operator: the rows of owed `t11/15` and `t13/10` in the security posture statement also name what the fix of owed `t11/06` left open. No gate changes. [§](#rr-posture-rows-10--two-rows-name-what-the-late-destroy-fix-left-open) |
| rr-container-tier-1 | 2026-12-23 | Operator: no more work on the Linux container tier before the release, beyond the pull request that is open for it. [§](#rr-container-tier-1--the-linux-container-tier-waits-until-after-10) |

### rr-posture-rows-10 — two rows name what the late-destroy fix left open

- **Date:** 2026-12-23
- **Decided by:** operator (the new words of the two rows and of the text above their table); arbiter (that the limits go into items that are already open, and not into new ones)
- **Status:** partly superseded by rr-operator-posture-binds-1
- **Question:** The fix of owed release-readiness/t11/06 left three limits, all read from the code and none tried in a run. Do they get items of their own, and what does the security posture statement say of them?
- **Decision:** No new item. Each limit is a further case of an open one: owed t13/40, t11/15 and t13/10. The first changes no row. The row of t11/15 also names a stop that macOS left unanswered and then refused: the sandbox runs on, and a later exit can be recorded as that destroy's kill. The row of t13/10 also names a destroy that is not finished when proxd stops, and on Windows one that proxd could not confirm: either can leave no record that a person asked for it. The text above the table names the same cases. The number of rows and the gates stay.
- **Why:** The statement says that it names every known open item of its kind, so its rows should cover the cases that are known. The operator approved the words as put to them and gave no reasons of their own.
- **Supersedes:** rr-posture-rows-5 (in part: the words of the row for owed t11/15)

### rr-container-tier-1 — the Linux container tier waits until after 1.0

- **Date:** 2026-12-23
- **Decided by:** operator
- **Status:** partly superseded by rr-t7-29-upgrade-1; rr-container-tier-removed-1; rr-failed-create-names-1
- **Question:** The Linux container tier is off by default. How much more work goes into it before the release?
- **Decision:** None beyond finishing #1041.
  1. Owed `t7/28` to `t7/31` and `t13/148` move to after 1.0.
  2. A new fault of that tier is filed and left. The exceptions: one that lets a sandbox escape its limits, and one that also reaches a VM tier.
- **Why:** The operator asked whether the tier takes too much time. The work goes to the default tiers.
- **Supersedes:** none
