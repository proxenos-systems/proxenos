| Id | Date | Decision |
|---|---|---|
| rr-bun-lock-age-1 | 2026-12-15 | Operator: the 3-day package-age check on a person's `app/bun.lock` change exempts exactly the versions `bun audit fix --dry-run` names over the base lock, and there is no exceptions file. [§](#rr-bun-lock-age-1--the-bunlock-age-check-exempts-exactly-buns-own-fix-targets) |

### rr-bun-lock-age-1 — the bun.lock age check exempts exactly bun's own fix targets

- **Date:** 2026-12-15
- **Decided by:** operator
- **Status:** in force
- **Question:** A CI check that refuses a `bun.lock` release younger than 3 days would also refuse an advisory's fixed release on the day it comes out. What is exempt, and who says so?
- **Decision:** Exactly the name and version pairs that `bun audit fix --dry-run` names over the base lock, recomputed by the check on every pull request that changes the lock. The exceptions file first proposed is not built. A fix bun does not pick itself, such as a major bump, waits out the 3 days.
- **Why:** The exemption then comes from the advisory data and the base lock, so no change to the lock alone can exempt a release. A pull request that edits the check itself is for its reviewers to catch.
- **Supersedes:** none
