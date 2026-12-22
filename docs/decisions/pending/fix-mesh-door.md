| Id | Date | Decision |
|---|---|---|
| rr-t13-109-slots-1 | 2026-12-22 | Operator: a seat shares out its 64 handshake slots by source. Up to 32 go to direct dialers whose address is not proven; past that a direct dialer proves its address first; one proven IPv4 address or IPv6 /48 holds at most 8 and is refused above that; relayed dials are not counted by address; seats only. [§](#rr-t13-109-slots-1--how-a-seat-shares-out-its-handshake-slots) |

### rr-t13-109-slots-1 — how a seat shares out its handshake slots

- **Date:** 2026-12-22
- **Decided by:** operator
- **Status:** in force
- **Question:** Owed t13/109: a seat answers 64 handshakes at once, and one stranger could hold all of them. When must a direct dialer prove its address, how many slots may one source hold, what counts as one IPv6 source, and is a dial over the limit refused or ignored?
- **Decision:** Up to 32 of the 64 slots go to direct dialers whose address is not proven, as before. From the next one on, a direct dialer proves its address (QUIC Retry) before it takes a slot. One proven source holds at most 8 slots; an IPv4 address is one source, and so is an IPv6 /48. A dial over that limit is refused at once. A relayed dial is not counted by address. This holds for seats only, not for the relay's own endpoints, and there is no new setting. The texts for `docs/architecture/invariants.md`, `.claude/rules/mesh.md` and the changelog were approved word for word.
- **Why:** The operator accepted the recommendations. The reasons shown with them: asking every direct dialer for the proof would let forged addresses hold no slot, but a member that dials by relay and directly at once would then leave a slot held for 30 s each time, and many members redialing together would wait. A home line often has 256 IPv6 networks of /64, so a limit per /64 would not bound it. A refused dialer learns of it at once, where an ignored one can wait up to 30 s. The numbers 32 and 8 are choices, not measurements: half of the slots, and just above the six protocols one peer can dial at once.
- **Supersedes:** none
