| Id | Date | Decision |
|---|---|---|
| rr-stall-build-inv-1 | 2026-12-10 | Operator: the credential-scrub paragraph in invariants.md is reworded in this change, since the split made two of its claims untrue: it names the writer's send-then-scrub and limits the only-window claim to a successful send, and it says a frame dropped unsent is not zeroized. [§](#rr-stall-build-inv-1--the-credential-scrub-invariant-is-reworded-in-this-change) |
| rr-stall-build-p2-1 | 2026-12-10 | Arbiter: the attach relay's pin uses a program that writes its output before it reads its input, since a program that echoes its input at once does not stall a one-loop relay once the owner is split; the relay split stays. [§](#rr-stall-build-p2-1--the-relay-pin-uses-an-output-before-input-program) |
| rr-st-plan-1 | 2026-12-10 | Arbiter: the plan for owed/release-readiness/t13/151 is accepted with four conditions, among them that the zeroize after a `CredentialEnv` send is pinned by a test through the one function the writer uses. [§](#rr-st-plan-1--the-plan-for-t13151-is-accepted-with-four-conditions) |

### rr-stall-build-inv-1 — the credential-scrub invariant is reworded in this change

- **Date:** 2026-12-10
- **Decided by:** operator
- **Status:** in force
- **Question:** The plan left the credential-scrub paragraph of invariants.md unchanged. The change's local review then found it untrue in two places: it names a send call the split replaced, and it calls the encoder's buffer the only window where a credential stays unscrubbed, while a frame dropped unsent (a failed send, the writer dropped mid-send, a frame still queued when the owner ends) is never scrubbed, one of those exits new with the split. Is the paragraph reworded now?
- **Decision:** Yes, in this change. The paragraph names the writer's send-then-scrub, says the scrub follows a successful send, limits the only-window claim to after a successful send, and adds that a frame dropped unsent is not zeroized, pointing at the owed item for those exits.
- **Why:** A new fact from the review: the earlier keep-it decision rested on the paragraph still being true, and it no longer was.
- **Supersedes:** none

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
