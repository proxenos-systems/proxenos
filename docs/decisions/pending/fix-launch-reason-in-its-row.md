| Id | Date | Decision |
|---|---|---|
| rr-launch-next-app-scan-1 | 2026-12-29 | Arbiter, under the operator's standing word: the disclosure scan's stops on six test lines that use a public product's name for a made-up recipe are answered for this branch. [§](#rr-launch-next-app-scan-1--the-scans-stops-on-a-made-up-recipes-name) |

### rr-launch-next-app-scan-1 — the scan's stops on a made-up recipe's name

- **Date:** 2026-12-29
- **Decided by:** arbiter
- **Status:** in force
- **Question:** `app/tests/jobs.test.ts` and `app/tests/launchErrors.test.ts` use the name of a public product for a third made-up recipe. The disclosure scan stops at six such lines. May they stay?
- **Decision:** Yes, for this branch only: six lines, each by its hash. They are answered in the local checks' own file and not under `docs/decisions/answered/`, because the class that stops them is a private one (t9/129). Any other line, or a changed one, still stops. The scan itself is not changed.
- **Why:** The name is public, other tests on `main` use it already, and the recipe is made up. By the operator's standing word the arbiter settles stops of this kind after reading each line.
- **Supersedes:** none
