| Id | Date | Decision |
|---|---|---|
| rr-operator-3548 | 2026-12-29 | Operator: at every mesh endpoint an inbound handshake keeps its slot for 3 seconds after its end, unless it finished under a member's key or, by relay, under the very key that the relay named. While all 64 slots are held, a new dial is left unanswered. [§](#rr-operator-3548--an-ended-handshake-keeps-its-slot-for-3-seconds) |

### rr-operator-3548 — an ended handshake keeps its slot for 3 seconds

- **Date:** 2026-12-29
- **Decided by:** operator
- **Status:** in force
- **Question:** When does the slot of an inbound mesh handshake come back, and what happens to a dial that arrives while all 64 are held?
- **Decision:** 3 seconds after the handshake's end. It comes back at once when the handshake finished under a member's key or, by relay, under the very key that the relay named. The snapshot door knows no members, so there every handshake keeps its slot. A dial that finds all 64 held is left unanswered. The shares by address, endpoint id and mesh stay as they are.
- **Why:** The operator accepted the recommendation. The reason shown with it: the slots and the 3 seconds together bound how many attempts that keep their slot an endpoint takes in a given time. Shown as its price: a dial can go unanswered and is sent again by itself, and a machine can have to wait for another one at the same address.
- **Supersedes:** none
