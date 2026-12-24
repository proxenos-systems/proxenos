| Id | Date | Decision |
|---|---|---|
| rr-stream-durations-1 | 2026-12-23 | Operator: the recorded durations of a closed ssh stream and a closed agent connection count the time the host slept, on every platform, read from the wall clock; the words in the proto are approved. [§](#rr-stream-durations-1--two-more-durations-that-count-sleep) |

### rr-stream-durations-1 — two more durations that count sleep

- **Date:** 2026-12-23
- **Decided by:** operator
- **Status:** in force
- **Question:** `duration_ms` of `ssh.stream_closed` and `duration_us` of `agent.connection_closed` left host sleep out on Linux and macOS and counted it on Windows (owed release-readiness/t13/207). Do they get the same meaning as a tunnel's duration, and in which words?
- **Decision:** Yes: the wall clock at the close minus the wall clock at the start, on every platform, never below 0. The new comments on both fields are approved word for word. For an agent connection the time runs from when the seat starts to serve it, so a wait for a free place before that is not counted, as before.
- **Why:** The operator gave no reason. The reason shown: rr-tunnel-duration-answers-1 settled the same question for tunnels, and one meaning per field is cheaper to settle before the first release than after it. Shown with it: if the clock is set while a stream or connection is open, the recorded time moves by that step. Noted since, and not part of the question: unlike a tunnel, neither kind has an opening row with the same id, so the audit log alone does not show that this happened.
- **Supersedes:** none
