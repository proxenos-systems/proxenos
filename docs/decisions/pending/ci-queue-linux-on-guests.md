| Id | Date | Decision |
|---|---|---|
| rr-queue-guests-stall-1 | 2026-12-09 | Operator, on a stated trade-off: the merge queue's `linux` job moves to the guest pool although nothing fails the pool over on its own; a pool outage stalls landings until the lever is unset by hand, and the queue watch reports a `linux` job left waiting with no runner within minutes, so that unset comes within minutes. [§](#rr-queue-guests-stall-1--a-pool-outage-stalls-the-queue) |
| rr-queue-guests-plan-2 | 2026-12-09 | Spent. Arbiter: the plan to route merge-queue runs of `linux` through the same lever as pull requests is accepted at T2, below the earlier bar of three to five green guest runs by the operator's choice, with a shared pool of four guests, main-push runs left hosted, the gate table's pin changed with it, and every prose hit about queue routing and the watchdog classified in the same commit. |

### rr-queue-guests-stall-1 — a pool outage stalls the queue

- **Date:** 2026-12-09
- **Decided by:** operator
- **Status:** in force
- **Question:** The runner watchdog holds no GitHub credential, so it stops runners but never unsets `vars.LINUX_RUNNER`, and the guests do not run it; all four guests sit on one host. With queue runs on the pool, a pool outage leaves each queued `linux` job waiting until the queue's check timeout. Go ahead anyway, and how is the stall caught?
- **Decision:** Go ahead. The queue watch reports within minutes a queue run whose `linux` job is waiting with no runner, naming the run and the wait; it reports only. The operator unsets the lever by hand, which sends queue runs back to hosted at once.
- **Why:** Each landing gains about 15 to 20 minutes and the landing tree gets the Firecracker live tier; a watched stall costs minutes, not the two-hour timeout.
- **Supersedes:** none
