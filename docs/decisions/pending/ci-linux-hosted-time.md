| Id | Date | Decision |
|---|---|---|
| rr-operator-hosted-linux-time-1 | 2026-12-27 | Operator: on GitHub's machines the `linux` job may take 105 minutes, not 75. [§](#rr-operator-hosted-linux-time-1--the-hosted-linux-job-gets-30-minutes-more-for-its-steps-that-block-nothing) |

### rr-operator-hosted-linux-time-1 — the hosted linux job gets 30 minutes more, for its steps that block nothing

- **Date:** 2026-12-27
- **Decided by:** operator
- **Status:** in force
- **Question:** The live Firecracker steps at the end of the hosted `linux` job block nothing by themselves (rr-operator-hosted-fc-1), but by their own limits they may take 30 minutes, inside the job's 75. If the checks before them are slow and one of these steps hangs, GitHub cancels the required job although every check had passed. Should the job's limit go up?
- **Decision:** Yes, from 75 to 105 minutes on GitHub's machines. Our own machines keep 45. The tests stay not required.
- **Why:** The operator gave no reason. The reasons shown: the gap is real, though nobody has seen it happen and the usual run takes about 36 minutes; the cost is that a job that really hangs is stopped 30 minutes later.
- **Supersedes:** none
