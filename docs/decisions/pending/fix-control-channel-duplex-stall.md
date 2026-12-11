| Id | Date | Decision |
|---|---|---|
| rr-stall-build-p2-1 | 2026-12-10 | Arbiter: the attach relay's pin uses a program that writes its output before it reads its input, since a program that echoes its input at once does not stall a one-loop relay once the owner is split; the relay split stays. [§](#rr-stall-build-p2-1--the-relay-pin-uses-an-output-before-input-program) |
| rr-st-plan-1 | 2026-12-10 | Arbiter: the plan for owed/release-readiness/t13/151 is accepted with four conditions, among them that the zeroize after a `CredentialEnv` send is pinned by a test through the one function the writer uses. [§](#rr-st-plan-1--the-plan-for-t13151-is-accepted-with-four-conditions) |

### rr-st-plan-1 — the plan for t13/151 is accepted with four conditions

- **Date:** 2026-12-10
- **Decided by:** arbiter
- **Status:** in force
- **Question:** The plan splits the daemon's control-channel owner and its attach relay into one loop per direction. Is it accepted, and is the zeroize after a `CredentialEnv` send, which no test pins, pinned in this change?
- **Decision:** Accepted, with four conditions. (1) The zeroize is pinned: the writer's send-then-scrub becomes one function and the test is its second caller. (2) The residual head-of-line, where one attach client that stops reading its output backs up that sandbox's control plane, is filed as an owed item in this change, not only named in the close text. (3) If the operator picks an owed item for the zeroize's drop-without-zeroize exits, it is filed in this change too. (4) Every live leg runs on a throwaway daemon kept apart from the installed one, under the quiet hold, after the disk-floor check.
- **Why:** A pin on the scrub is a test, reversible, and the scrub's code moves in this change; the residual stall is a known limit that needs an owner, not a line.
- **Supersedes:** none

### rr-stall-build-p2-1 — the relay pin uses an output-before-input program

- **Date:** 2026-12-10
- **Decided by:** arbiter
- **Status:** in force
- **Question:** The plan's pin for the attach relay modelled a program that echoes each input chunk twice. With the owner task split and the relay restored to one loop, that pin still passed, so it did not show the relay split is needed. A program that writes all its output before it reads any input, while the client has already sent a large input, does stall the one-loop relay and passes with the split. Which model does the pin use, and does the relay split stay?
- **Decision:** The pin uses the output-before-input program, and its doc says why the echo model does not discriminate. The relay split stays. The record and the close text correct the plan's inferred claim with both measurements, and the change's description lists this as a deviation from the plan.
- **Why:** A pin must fail on the code it guards against; the echo model does not, and the output-before-input program is a real shape (a program that prints before it reads its input).
- **Supersedes:** none
