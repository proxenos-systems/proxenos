| Id | Date | Decision |
|---|---|---|
| rr-signing-split-2 | 2026-12-22 | Operator: the two release jobs that compile the desktop app are split into a job that builds and a job that signs before the first version tag, no longer after 1.0 (owed t9/161). [§](#rr-signing-split-2--the-build-and-the-signing-become-separate-jobs-before-the-first-version-tag) |

### rr-signing-split-2 — the build and the signing become separate jobs before the first version tag

- **Date:** 2026-12-22
- **Decided by:** operator
- **Status:** in force
- **Question:** rr-signing-split-1 put the small step (the signing leaves the build steps) before the first version tag and the full split after 1.0. A fact was not stated then: GitHub gives a job's secrets to the runner when the job starts, so a build script that becomes root there can read them, also after the small step. Does the full split still wait until after 1.0?
- **Decision:** No. The full split comes before the first version tag: one job builds with no secret, and a second one signs. The small step stays, as its first half.
- **Why:** The operator accepted the recommendation and gave no further reason. The reasons shown with it: a build script that becomes root can read those secrets, and while the build and the signing share one machine, bad code in the build can also change the signing step itself. The small step stops neither.
- **Supersedes:** rr-signing-split-1 (in part: that the full split comes after 1.0)
