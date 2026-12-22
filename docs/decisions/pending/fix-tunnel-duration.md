| Id | Date | Decision |
|---|---|---|
| rr-tunnel-duration-plan-1 | 2026-12-22 | Arbiter: a closed tunnel's duration is read from the wall clock, not from a clock that counts sleep and ignores clock steps. [§](#rr-tunnel-duration-plan-1--which-clock-times-a-tunnel) |
| rr-tunnel-duration-answers-1 | 2026-12-22 | Operator: a closed tunnel's duration counts the time the host slept, on every platform, and starts at the connection attempt; the same gap in the ssh stream and agent connection rows is one new item that gates the release. [§](#rr-tunnel-duration-answers-1--what-a-tunnels-duration-means) |

### rr-tunnel-duration-plan-1 — which clock times a tunnel

- **Date:** 2026-12-22
- **Decided by:** arbiter
- **Status:** in force
- **Question:** `duration_ms` of `network.connection_closed` is to count host sleep everywhere (owed release-readiness/t13/16). Read it from the wall clock, or from a clock per platform that counts sleep and ignores a step of the wall clock?
- **Decision:** The wall clock: its reading at the close minus its reading at the attempt, never below 0.
- **Why:** The value then agrees with the times recorded for the same connection, so a reader can check it. The other clock needs one arm per platform, and no test can tell it from the wrong one on a machine that has not slept. Accepted with it: a step of the wall clock while the tunnel is open moves the value, on Windows too, where it did not before.
- **Supersedes:** none

### rr-tunnel-duration-answers-1 — what a tunnel's duration means

- **Date:** 2026-12-22
- **Decided by:** operator
- **Status:** in force
- **Question:** The field left host sleep out on Linux and macOS and counted it on Windows, and it started after the name lookup although its definition says the attempt. What should it mean before the first release fixes it, and does the answer reach the two other audit rows that time a long-lived stream?
- **Decision:** It counts host sleep on every platform and starts at the attempt; the words in the proto and in the network policy document are approved. `ssh.stream_closed` and `agent.connection_closed` have the same gap and become one new item with the release as its gate.
- **Why:** One field should mean one thing on every platform, and the meaning of a permanent audit field is cheaper to settle before the first release than after it.
- **Supersedes:** none
