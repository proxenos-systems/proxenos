| Id | Date | Decision |
|---|---|---|
| rr-mesh-client-plan-1 | 2026-12-22 | Arbiter: a coordinator exchange may take a seat 75 seconds; the redial delay grows when the coordinator, or that limit, ends a session before one whole pass was answered; the ssh leg's 10 second silence test also covers the agent leg. [§](#rr-mesh-client-plan-1--how-a-seat-gives-up-on-a-silent-coordinator-or-connection) |

### rr-mesh-client-plan-1 — how a seat gives up on a silent coordinator or connection

- **Date:** 2026-12-22
- **Decided by:** arbiter
- **Status:** in force
- **Question:** Three waits in a seat's mesh client had no limit, or the wrong one (owed release-readiness/t13/116, t13/164 with t13/167, and t13/23). How long may a coordinator take over one exchange, when does the redial delay grow, and does the ssh leg's 10 second silence test extend to the SSH-agent leg?
- **Decision:** 75 seconds for one exchange, above the two 30 second waits the coordinator allows itself. The delay grows when the coordinator, or that limit, ended the session before one whole pass (fetch, directory query, self-publish) was answered, a refusal counting as an answer; a plain lost connection, and one whose cause does not arrive in a short bounded wait, keeps the short delay. The close reason is a field on the existing disconnect line, not a line once per change. The silence test covers the agent leg, its stream open included.
- **Why:** A limit at or under 60 seconds could cut an exchange the coordinator still allows. A rule on "no completed request" would lengthen the wait after a plain lost connection, and would miss a client whose fetch succeeds and whose publish is cut.
- **Supersedes:** none
