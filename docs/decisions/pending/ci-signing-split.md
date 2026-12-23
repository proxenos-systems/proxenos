| Id | Date | Decision |
|---|---|---|
| rr-posture-rows-11 | 2026-12-23 | Spent. Operator: with the release build and the signing in separate jobs, the row of owed `release-readiness/t9/161` leaves the security posture statement, and the row of `future/0226` says that at a release a separate job makes the attestation and builds nothing. |
| rr-1039-tagrule-2 | 2026-12-23 | Operator: the `desktop-release` environment admits only tags of version 0.32 and later, no longer every `v*` tag. [§](#rr-1039-tagrule-2--no-tag-older-than-v032-can-sign-a-desktop-release) |

### rr-1039-tagrule-2 — no tag older than v0.32 can sign a desktop release

- **Date:** 2026-12-23
- **Decided by:** operator
- **Status:** in force
- **Question:** A tag runs the workflow of its own commit, so a tag on a commit from before the split of building and signing would build the app in the jobs that hold the signing secrets. Only the check before the approval stood against that. Is there a guard that nobody can skip?
- **Decision:** Yes: the environment's tag rule becomes narrower. The operator chose this over a new environment with the nine secrets entered again. The arbiter accepted the patterns.
  1. Four tag rules take the place of `v*`: `v0.3[2-9].*`, `v0.[4-9][0-9].*`, `v0.[1-9][0-9][0-9].*` and `v[1-9]*`. Pre-release tags of those versions match too.
  2. The rule reads the tag's name and not its commit, so the check before the approval stays.
  3. Arbiter: the rules are set before the split merges, and `main` stays at 0.31.x until it has merged.
  4. The operator changes the setting; no session does.
  5. The first signed build, a rehearsal included, so needs version 0.32.0 or a pre-release of it. The operator accepted that, and that the patterns are not tried in another repository first.
- **Why:** The operator gave no reason. Facts at the time: no version tag had been pushed, and `main` was at version 0.31.1.
- **Supersedes:** rr-w1-2 (in part: that every `v*` tag may deploy to the environment)
