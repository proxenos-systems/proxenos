| Id | Date | Decision |
|---|---|---|
| rr-k2-close-reasons-1 | 2026-11-28 | Operator: a host ssh session that its dial capability's revocation or expiry ends closes with two new reasons, `capability_revoked` and `capability_expired`; the cut covers expiry as well as revocation. [§](#rr-k2-close-reasons-1--how-a-host-ssh-session-ended-by-its-dial-capability-closes) |

### rr-k2-close-reasons-1 — how a host ssh session ended by its dial capability closes

- **Date:** 2026-11-28
- **Decided by:** operator, choosing the options recommended to them
- **Status:** in force
- **Question:** The host ssh dial door's relay now re-checks its `SshDial` capability after a revocation (owed/release-readiness/t13/14). When that check fails, which `SshClosed.reason` does the client receive, and does the capability's expiry end the relay too?
- **Decision:** Two new append-only reasons, `capability_revoked` and `capability_expired`, the egress proxy's refusal words for the same two events. Expiry ends the relay as revocation does, as it already ends the egress tunnels (owed/release-readiness/t13/04). The normative list of reasons gains the two once the operator approves its wording.
- **Why:** The operator picked the recommended options and gave no reason of their own. The reasons shown with them: the operator's terminal names the cause, where the existing `error` would read like a stream fault; no new word is coined; and the other door into a seat already ends a session at its capability's expiry.
- **Supersedes:** none
