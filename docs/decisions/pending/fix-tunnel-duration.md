| Id | Date | Decision |
|---|---|---|
| rr-tunnel-duration-plan-1 | 2026-12-22 | Arbiter: a closed tunnel's duration is read from the wall clock, not from a clock that counts sleep and ignores clock steps. [§](#rr-tunnel-duration-plan-1--which-clock-times-a-tunnel) |
| rr-tunnel-duration-answers-1 | 2026-12-22 | Operator: a closed tunnel's duration counts the time the host slept, on every platform, and starts at the connection attempt; the same gap in the ssh stream and agent connection rows is one new item that gates the release. [§](#rr-tunnel-duration-answers-1--what-a-tunnels-duration-means) |
| rr-posture-rows-3 | 2026-12-22 | Operator: the security posture statement names owed `t13/207` in place of `t13/16`, and gets a new row for owed `t13/211`. [§](#rr-posture-rows-3--two-audit-record-gaps-named-in-the-posture-statement) |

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

### rr-posture-rows-3 — two audit-record gaps named in the posture statement

- **Date:** 2026-12-22
- **Decided by:** operator
- **Status:** partly superseded by rr-posture-rows-7
- **Question:** The security posture statement names every known open item of its kind, and two had no row. Owed release-readiness/t13/207: the recorded duration of a closed ssh stream or agent connection leaves out host sleep on Linux and macOS and counts it on Windows. Owed release-readiness/t13/211: a session can be recorded as closed with no `session.closed` row in the audit log. Name both, and in which words?
- **Decision:** Name both, in the words put to the operator. t13/207 takes the place of t13/16, which its own fix closes, also in the sentence above the table. t13/211 is a new row, and goes in with the change that files the item.
- **Why:** The operator took the recommended option and gave no reasons of their own. The reason put to them: without the rows the statement would claim to be complete and would not be.
- **Supersedes:** none
