| Id | Date | Decision |
|---|---|---|
| rr-operator-3559 | 2026-12-29 | Operator: at a seat and at a relay's coordinator direct dials together hold at most 48 of the 64 handshake slots, and one past that is left unanswered. The other 16 are for dials by relay. [§](#rr-operator-3559--direct-dials-hold-at-most-48-handshake-slots) |
| rr-operator-3592 | 2026-12-29 | Operator: a seat gives up a handshake that is not complete after 10 seconds, not 30, if its first message came by relay. The words for both limits were approved with it. [§](#rr-operator-3592--a-seat-gives-a-relayed-handshake-10-seconds) |

### rr-operator-3559 — direct dials hold at most 48 handshake slots

- **Date:** 2026-12-29
- **Decided by:** operator
- **Status:** in force
- **Question:** How many of the 64 handshake slots of a mesh endpoint may direct dials hold together?
- **Decision:** At most 48, proven or not, at a seat and at a relay's coordinator. A direct dial past that is left unanswered, as when every slot is held. Dials by relay may use all 64. The snapshot door is on no relay and has no such part. The shares by address, endpoint id and mesh stay as they are.
- **Why:** The operator accepted the recommendation. The reason shown with it: the other 16 slots stay free for dials by relay. Shown as its price: when more than 48 direct dials start at the same moment, the rest wait and send again.
- **Supersedes:** rr-t13-109-slots-1 (in part: that direct dials can hold every slot); rr-t13-109-slots-2 (in part: that direct dials can hold every slot)

### rr-operator-3592 — a seat gives a relayed handshake 10 seconds

- **Date:** 2026-12-29
- **Decided by:** operator
- **Status:** in force
- **Question:** How long may an inbound handshake by relay go on at a seat before it is given up?
- **Decision:** 10 seconds, chosen by the way of its first message. Every direct handshake, and every one at a relay's coordinator, keeps 30. The texts for `docs/architecture/invariants.md` and `.claude/rules/mesh.md`, for this limit and for rr-operator-3559's, were approved word for word.
- **Why:** The operator accepted the recommendation. The reason shown with it: a machine that dials directly and by relay at once can leave its relayed copy unfinished, and that copy holds a slot until it is given up. Shown as its price: an honest dial by relay that needs longer fails. A standing connection is dialed again by itself, a single call can return an error.
- **Supersedes:** rr-handshake-deadline-rule-1 (in part: the 30 seconds, for a handshake by relay to a seat)
