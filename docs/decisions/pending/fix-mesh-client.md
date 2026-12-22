| Id | Date | Decision |
|---|---|---|
| rr-mesh-client-plan-1 | 2026-12-22 | Arbiter: a coordinator exchange may take a seat 75 seconds; the redial delay grows when the coordinator, or that limit, ends a session before one whole pass was answered; the ssh leg's 10 second silence test also covers the agent leg. [§](#rr-mesh-client-plan-1--how-a-seat-gives-up-on-a-silent-coordinator-or-connection) |
| rr-mesh-client-round1-1 | 2026-12-22 | Arbiter: an SSH-agent request whose cached connection did not answer goes back to the supervisor, once, and joins the peer's one fresh dial; a request released by a failed dial never gets that connection again and dials by itself. [§](#rr-mesh-client-round1-1--who-dials-after-an-ssh-agent-connection-did-not-answer) |
| rr-1015-review1-triage-1 | 2026-12-22 | Arbiter: a cached SSH-agent connection that was heard, but on which no stream has opened after 30 seconds, is replaced again; this narrows rr-mesh-client-plan-1 for that one step. [§](#rr-1015-review1-triage-1--a-heard-connection-that-opens-no-stream) |

### rr-mesh-client-plan-1 — how a seat gives up on a silent coordinator or connection

- **Date:** 2026-12-22
- **Decided by:** arbiter
- **Status:** in force
- **Question:** Three waits in a seat's mesh client had no limit, or the wrong one (owed release-readiness/t13/116, t13/164 with t13/167, and t13/23). How long may a coordinator take over one exchange, when does the redial delay grow, and does the ssh leg's 10 second silence test extend to the SSH-agent leg?
- **Decision:** 75 seconds for one exchange, above the two 30 second waits the coordinator allows itself. The delay grows when the coordinator, or that limit, ended the session before one whole pass (fetch, directory query, self-publish) was answered, a refusal counting as an answer; a plain lost connection, and one whose cause does not arrive in a short bounded wait, keeps the short delay. The close reason is a field on the existing disconnect line, not a line once per change. The silence test covers the agent leg, its stream open included.
- **Why:** A limit at or under 60 seconds could cut an exchange the coordinator still allows. A rule on "no completed request" would lengthen the wait after a plain lost connection, and would miss a client whose fetch succeeds and whose publish is cut.
- **Supersedes:** none

### rr-mesh-client-round1-1 — who dials after an SSH-agent connection did not answer

- **Date:** 2026-12-22
- **Decided by:** arbiter
- **Status:** in force
- **Question:** The local review found that an agent request whose cached connection did not answer dialed from its own leg: also while proxd was stopping, at an address read before a relay was taken away, and once per waiting request instead of once per peer. Fix it in the same PR, or record it as owed?
- **Decision:** Fix it. The request goes back to the supervisor with the connection that did not answer, and takes the path of a first dial: one dial per peer, the others parked, the address read again. That connection is recognised by identity only and retired only when a fresh one registers. A request goes back once; a second connection that does not answer ends it as unreachable. A request released by a failed dial is not handed the first connection again and dials by itself.
- **Why:** Handing the silent connection back after a failed dial would make each waiting request wait, miss and park behind the next one, which the operator's decision on parked agent dials rules out.
- **Supersedes:** none

### rr-1015-review1-triage-1 — a heard connection that opens no stream

- **Date:** 2026-12-22
- **Decided by:** arbiter
- **Status:** in force
- **Question:** The review of #1015 found that a cached SSH-agent connection which still receives packets, but on which no stream can be opened, was no longer replaced, so every later request on it waited 30 seconds and failed. Should the rule "a connection that was heard is never replaced" hold for the stream's open?
- **Decision:** No. On the agent leg, a stream still not open 30 seconds after the start counts as no answer, heard or not, and the request goes back for a fresh dial, as before #1015. Once the stream is open the rule holds: a connection that was heard is waited for and not replaced. The ssh leg keeps its behaviour; its own case goes into an owed item.
- **Why:** Opening a stream waits only for the peer to allow one more. That the connection is alive does not show that it can carry another stream. Accepted with it: that permission crosses the link too, so with every stream in use on a slow link it can come after the 30 seconds, and replacing the connection then ends the streams still running, as before #1015.
- **Supersedes:** rr-mesh-client-plan-1 (in part: the silence test on the agent leg's stream open)
