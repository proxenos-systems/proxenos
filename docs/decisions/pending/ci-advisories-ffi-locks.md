| Id | Date | Decision |
|---|---|---|
| rr-posture-rows-15 | 2026-12-23 | Operator: the security posture statement gets a row each for owed `release-readiness/t9/175` and `t9/176`, the two gaps of the daily advisory check that `future/0240` left open. [§](#rr-posture-rows-15--two-rows-for-what-the-daily-advisory-check-still-misses) |
| rr-posture-rows-14 | 2026-12-23 | Spent. Operator: with the daily advisory check reading the lockfiles of the iOS certificate library and the macOS factor library, the row of `future/0240` leaves the security posture statement. |

### rr-posture-rows-15 — two rows for what the daily advisory check still misses

- **Date:** 2026-12-23
- **Decided by:** operator
- **Status:** in force
- **Question:** `future/0240` had a row in the security posture statement and is now resolved. Two gaps of the same kind stay open as owed items: `release-readiness/t9/175`, unsound crates that the root and `ee/` checks do not report, and `release-readiness/t9/176`, the lockfile of `spikes/iroh-mesh`, which no check reads. Does the statement name them?
- **Decision:** Yes. The operator approved the text of both rows by name. The section on supply chain and release then has eight rows. The gates do not change: t9/175 before 1.0, t9/176 after 1.0.
- **Why:** The operator gave no reason. The reason shown with the question was that the statement says it names every open item of its kind, and `future/0240` had a row for the same kind of gap.
- **Supersedes:** none
