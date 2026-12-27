| Id | Date | Decision |
|---|---|---|
| rr-t13-199-wait-2 | 2026-12-23 | Operator: the daemon's live tests wait up to 120 s, not 15 s, for a sandbox's first answer, and the notice test prints in CI how long it took. [§](#rr-t13-199-wait-2--a-longer-wait-for-a-slow-guest-in-the-daemons-live-tests) |

### rr-t13-199-wait-2 — a longer wait for a slow guest in the daemon's live tests

- **Date:** 2026-12-23
- **Decided by:** operator
- **Status:** partly superseded by rr-t13-199-close-1
- **Question:** On the CI machines a Firecracker guest sometimes takes longer than the 15 s that the daemon's live tests wait for a sandbox's
  first answer, and the cause is not known (owed `release-readiness/t13/199`). Do the tests wait longer until it is?
- **Decision:** Yes, up to 120 s, together with a printed line that says after how many ms the sandbox answered. The CI log shows that line for
  the notice test when it passes too. No other limit, retry or count changes, and t13/199 stays open.
- **Why:** The operator gave no reason. The reasons shown: slow guests were seen to answer after 45 and 47 s, and the test then passed; with
  guest kernel 6.18.70 both tries failed in 4 of 64 `linux` jobs, and each PR passes the test twice. Shown against it: the cause is not named,
  and a slowness that came with the new guest kernel would show only in the printed time.
- **Supersedes:** none
