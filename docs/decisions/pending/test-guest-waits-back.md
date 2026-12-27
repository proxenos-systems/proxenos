| Id | Date | Decision |
|---|---|---|
| rr-t13-199-close-1 | 2026-12-25 | Operator: t13/199 is closed as Accepted, since its cause was on the CI machines and was cured there, and the live tests' waits for a Firecracker guest go back to 15 s and 10 s. [§](#rr-t13-199-close-1--the-slow-firecracker-guests-item-is-closed-and-the-waits-go-back) |

### rr-t13-199-close-1 — the slow Firecracker guests' item is closed, and the waits go back

- **Date:** 2026-12-25
- **Decided by:** operator
- **Status:** in force
- **Question:** The cause of the slow Firecracker guests in CI (owed `release-readiness/t13/199`) was found on the CI machines and cured there,
  outside this repository. Is the item closed as Accepted, and do the live tests' waits go back to what they were?
- **Decision:** Yes to both. The daemon's live tests wait up to 15 s for a sandbox's first answer, and those of `proxenos-sandbox` up to 10 s for
  a guest's handshake. The printed time of the first answer stays, and CI still shows it for the notice test. The retry does not change.
  t13/201 and t13/217 stay open.
- **Why:** The reasons shown: none of the 14 `linux` jobs since the cure had a slow guest, at least two of them on each CI machine, against 4 of 16
  before it; and the long waits were meant only until the cause was known. Shown with them: the count alone does not prove the cure, and a slow start
  can fail a test again.
- **Supersedes:** rr-t13-199-limit-2; rr-t13-199-wait-2 (in part: the wait of up to 120 s; the printed time stays)
