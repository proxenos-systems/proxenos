| Id | Date | Decision |
|---|---|---|
| rr-st-plan-1 | 2026-12-10 | Arbiter: the plan for owed/release-readiness/t13/151 is accepted with four conditions, among them that the zeroize after a `CredentialEnv` send is pinned by a test through the one function the writer uses. [§](#rr-st-plan-1--the-plan-for-t13151-is-accepted-with-four-conditions) |

### rr-st-plan-1 — the plan for t13/151 is accepted with four conditions

- **Date:** 2026-12-10
- **Decided by:** arbiter
- **Status:** in force
- **Question:** The plan splits the daemon's control-channel owner and its attach relay into one loop per direction. Is it accepted, and is the zeroize after a `CredentialEnv` send, which no test pins, pinned in this change?
- **Decision:** Accepted, with four conditions. (1) The zeroize is pinned: the writer's send-then-scrub becomes one function and the test is its second caller. (2) The residual head-of-line, where one attach client that stops reading its output backs up that sandbox's control plane, is filed as an owed item in this change, not only named in the close text. (3) If the operator picks an owed item for the zeroize's drop-without-zeroize exits, it is filed in this change too. (4) Every live leg runs on a throwaway daemon kept apart from the installed one, under the quiet hold, after the disk-floor check.
- **Why:** A pin on the scrub is a test, reversible, and the scrub's code moves in this change; the residual stall is a known limit that needs an owner, not a line.
- **Supersedes:** none
