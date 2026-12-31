| Id | Date | Decision |
|---|---|---|
| rr-t13-109-slots-2 | 2026-12-26 | Partly superseded by rr-operator-3559. Operator: a dial that comes over a relay has a share of the 64 handshake slots. On a relay's coordinator one endpoint id holds at most 4 and, on a hosted relay, one mesh at most 16, with the last 16 only for a mesh that holds none; on a seat one endpoint id holds at most 32. A dial past its share is left unanswered. [§](#rr-t13-109-slots-2--relayed-dials-have-a-share-of-the-handshake-slots) |

### rr-t13-109-slots-2 — relayed dials have a share of the handshake slots

- **Date:** 2026-12-26
- **Decided by:** operator
- **Status:** partly superseded by rr-operator-3559
- **Question:** Does a dial that comes over a relay have a share of the 64 handshake slots, on a seat and on a relay's coordinator, and what happens to one past it?
- **Decision:** Yes. On a relay's coordinator one endpoint id holds at most 4 and, on a hosted relay, one mesh at most 16; once 48 are held, only a mesh that holds none gets one. On a seat one endpoint id holds at most 32. A dial past its share is left unanswered. Direct dials keep the rules they have.
- **Why:** The operator accepted the recommendations. The reasons shown with them: a relayed dial has no address to count by. A refusal would end the dial. One left unanswered goes on: its dialer sends again after waits that grow from one second to seven, and gets in on the same dial if a slot frees in time, otherwise on its next one. The numbers are choices, not measurements.
- **Supersedes:** rr-t13-109-slots-1 in part: "seats only", and that a relayed dial is counted by nothing.
