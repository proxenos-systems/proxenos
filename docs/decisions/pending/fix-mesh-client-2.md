| Id | Date | Decision |
|---|---|---|
| rr-t13-118-plan-1 | 2026-12-22 | Arbiter: a seat drops every relay URL that LAN discovery returns, permitted or not, and keeps the direct addresses; the filter sits in the one place where the endpoint gets its lookup. [§](#rr-t13-118-plan-1--a-relay-url-from-lan-discovery) |
| rr-t13-118-answers-1 | 2026-12-22 | Operator: a seat no longer announces its relay on the LAN; the rules text says what LAN discovery may bring to a dial and that a removed relay can still be used; the gap that stays, a relay that iroh remembers, is filed and does not block the release. [§](#rr-t13-118-answers-1--what-a-seat-announces-on-the-lan-and-what-the-rules-say) |

### rr-t13-118-plan-1 — a relay URL from LAN discovery

- **Date:** 2026-12-22
- **Decided by:** arbiter
- **Status:** in force
- **Question:** A seat holds the relay hints it composes to its relay ceiling, but a relay URL that LAN discovery returned went to iroh unchecked (owed release-readiness/t13/118). Hold those URLs to the ceiling, or drop them all?
- **Decision:** Drop them all, before iroh sees them, and keep the direct addresses. The mDNS lookup goes through one wrapper where the endpoint is built, so a bind and a rebind both get it. The gate and the sweep stay as the backstop. Whether a seat also stops announcing its own relay is a commit of its own, and the operator's decision, as is the wording of the rules.
- **Why:** The mDNS record is not signed, so a false one can name a permitted relay too, and before the first snapshot the ceiling permits every relay. Dropping all needs no knowledge of the ceiling in the transport. Accepted with it: a peer on the LAN that answers on no direct address is reached only through a relay that the directory or the config names.
- **Supersedes:** none

### rr-t13-118-answers-1 — what a seat announces on the LAN, and what the rules say

- **Date:** 2026-12-22
- **Decided by:** operator
- **Status:** in force
- **Question:** With the fix for owed release-readiness/t13/118, a seat ignores every relay that LAN discovery names. Should a seat also stop telling the LAN which relay it uses? How do the rules state both? Does the second way back to a removed relay, the library's memory of a peer's relays (owed release-readiness/t13/203), block the release? Is a start warning for an entry that names no relay filed as its own item?
- **Decision:** A seat's announcement carries its direct addresses and no relay. The invariants and the mesh rules say that a relay URL from LAN discovery never reaches a dial, what the announcement carries, and that the relay transport left after the last relay is removed is not idle: it still uses a relay that a dial names or that iroh remembers for a peer. t13/203 is filed in the same PR and does not block the release. The warning is filed as an item of its own, t13/204.
- **Why:** The arbiter's and the builder's grounds: no seat with the fix would use an announced relay, and announcing it tells the LAN which relay a machine uses. A removed relay had been permitted before, learns little, and a restart of the seat ends its use. Accepted with it: a seat without the fix loses the relay it could pick up from an updated seat's announcement.
- **Supersedes:** none
