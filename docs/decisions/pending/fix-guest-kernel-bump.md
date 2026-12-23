| Id | Date | Decision |
|---|---|---|
| rr-guest-kernel-618-1 | 2026-12-22 | Operator: the two kernels we build for guests, Firecracker's and Windows's, move from 6.6.87 to kernel.org's 6.18 line, with 6.6.166 as the fallback. [§](#rr-guest-kernel-618-1--the-self-built-guest-kernels-move-to-linux-618) |

### rr-guest-kernel-618-1 — the self-built guest kernels move to Linux 6.18

- **Date:** 2026-12-22
- **Decided by:** operator
- **Status:** in force
- **Question:** The kernels that we build for the Firecracker and Windows guests were at 6.6.87, many fix releases behind their line. Do they move to the newest 6.6, or to a newer line?
- **Decision:** Both move to the 6.18 line in one update. If either guest fails its build, its boot or its tests on 6.18, both take 6.6.166 instead, and 6.18 becomes an item of its own.
- **Why:** The operator gave no reason. Facts at the time: kernel.org ends 6.6 in December 2027 and 6.18 in December 2028, and 6.6's landlock is too old to restrict ioctls on devices in the Firecracker guest.
- **Supersedes:** none
