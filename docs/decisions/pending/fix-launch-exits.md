| Id | Date | Decision |
|---|---|---|
| rr-core-plan-2 | 2026-12-21 | Operator: a recipe launch that returns an error before it holds a sandbox revokes every capability it had already minted, and an audit row says when a pre-issue was what failed. [§](#rr-core-plan-2--a-launch-that-fails-before-its-create-revokes-its-pre-issues) |

### rr-core-plan-2 — a launch that fails before its create revokes its pre-issues

- **Date:** 2026-12-21
- **Decided by:** operator
- **Status:** in force
- **Question:** The written rule had only a failed create revoke a recipe launch's pre-issued capabilities; a failure before the create left them live until the session closed (owed `t13/25`). Should the rule change so that the earlier failures revoke them too, and may `capability.revoked` rows carry a new reason text for that case?
- **Decision:** Yes to both. A launch that returns an error before it holds a sandbox (a pre-issue that fails, a caller gone before the create, or a failed create) first revokes every pre-issue it had made, best effort as before. The new reason text is `recipe_launch: a pre-issue failed`; the two existing reasons do not change. `invariants.md` and `harness-recipes.md` say so. A launch dropped at daemon shutdown returns no error and is not covered.
- **Why:** Such a launch leaves authority live with no sandbox to use it, and in a long-lived session it stays for as long as the session does. Neither existing reason is true of a failed pre-issue.
- **Supersedes:** none
