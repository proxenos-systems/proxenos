| Id | Date | Decision |
|---|---|---|
| rr-t13-199-limit-2 | 2026-12-23 | Operator: the live Firecracker tests of `proxenos-sandbox` may wait up to 120 s, not 10 s, for a guest's handshake, until the cause of the slow starts is found. [§](#rr-t13-199-limit-2--a-longer-handshake-wait-in-the-live-firecracker-tests-for-now) |

### rr-t13-199-limit-2 — a longer handshake wait in the live Firecracker tests, for now

- **Date:** 2026-12-23
- **Decided by:** operator
- **Status:** superseded by rr-t13-199-close-1
- **Question:** On the CI machines a Firecracker guest sometimes misses the 10 s that the live tests of `proxenos-sandbox` wait for its
  handshake, and the cause is not known (owed `release-readiness/t13/199`). Do these tests wait longer too, as the daemon's do since
  rr-t13-199-wait-2?
- **Decision:** Yes, up to 120 s, until the cause is found. Then the limit goes back to 10 s. No other limit, retry or count changes, and t13/199
  stays open. The tests use 110 s of it (arbiter): that ends before the VM's own wall clock of 120 s, so the figures of a guest that never comes up
  are read while its VM still runs.
- **Why:** The operator gave no reason. The reasons shown: #1058, a docs change, went red on this limit in both tries, 2 of 286 counted `linux`
  jobs had gone red on it before (first shown as 5, corrected the same evening: the other three were the daemon's test), and seven PRs were
  still to come. Shown against it: a slow start then passes and is easier to overlook. It still shows in each test's run time.
- **Supersedes:** none
