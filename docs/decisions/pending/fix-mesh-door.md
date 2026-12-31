| Id | Date | Decision |
|---|---|---|
| rr-t13-109-slots-1 | 2026-12-22 | Partly superseded by rr-t13-109-slots-2; rr-operator-3559. Operator: a seat shares out its 64 handshake slots by source. Up to 32 go to direct dialers whose address is not proven; past that a direct dialer proves its address first; one proven IPv4 address or IPv6 /48 holds at most 8 and is refused above that; relayed dials are not counted by address; seats only. [§](#rr-t13-109-slots-1--how-a-seat-shares-out-its-handshake-slots) |
| rr-t9-43-coordinator-cap-1 | 2026-12-22 | Operator: the per-source cap on a hosted relay's coordinator stays off. The protection is that the box's firewall keeps the coordinator's port closed, and that is now a written rule. [§](#rr-t9-43-coordinator-cap-1--the-coordinators-port-stays-closed-and-its-cap-off) |
| rr-hosted-lan-default-1 | 2026-12-22 | Operator: LAN discovery is off by default for a hosted relay's coordinator. An explicit `lan_discovery = true` still turns it on, and a single mesh keeps its default, on. [§](#rr-hosted-lan-default-1--lan-discovery-is-off-by-default-on-a-hosted-relay) |
| rr-lan-relay-readme-2 | 2026-12-22 | Operator: a relay that serves only one local network is not a supported setup, and the agora README says so. A relay belongs where seats outside that network can reach it, a second network that only routes to the first included. [§](#rr-lan-relay-readme-2--a-relay-inside-one-local-network) |

### rr-t13-109-slots-1 — how a seat shares out its handshake slots

- **Date:** 2026-12-22
- **Decided by:** operator
- **Status:** partly superseded by rr-t13-109-slots-2; rr-operator-3559
- **Question:** Owed t13/109: a seat answers 64 handshakes at once, and one stranger could hold all of them. When must a direct dialer prove its address, how many slots may one source hold, what counts as one IPv6 source, and is a dial over the limit refused or ignored?
- **Decision:** Up to 32 of the 64 slots go to direct dialers whose address is not proven, as before. From the next one on, a direct dialer proves its address (QUIC Retry) before it takes a slot. One proven source holds at most 8 slots; an IPv4 address is one source, and so is an IPv6 /48. A dial over that limit is refused at once. A relayed dial is not counted by address. This holds for seats only, not for the relay's own endpoints, and there is no new setting. The texts for `docs/architecture/invariants.md`, `.claude/rules/mesh.md` and the changelog were approved word for word.
- **Why:** The operator accepted the recommendations. The reasons shown with them: asking every direct dialer for the proof would let forged addresses hold no slot, but a member that dials by relay and directly at once would then leave a slot held for 30 s each time, and many members redialing together would wait. A home line often has 256 IPv6 networks of /64, so a limit per /64 would not bound it. A refused dialer learns of it at once, where an ignored one can wait up to 30 s. The numbers 32 and 8 are choices, not measurements: half of the slots, and just above the six protocols one peer can dial at once.
- **Supersedes:** none

### rr-t9-43-coordinator-cap-1 — the coordinator's port stays closed and its cap off

- **Date:** 2026-12-22
- **Decided by:** operator
- **Status:** in force
- **Question:** Owed t9/43: the coordinator of a hosted relay can cap the connections of one source address, and the cap is off until a starvation run gives it a basis. The run is done. Does the cap go on, or is the closed port the protection?
- **Decision:** The cap stays off. A hosted relay box admits no inbound UDP but port 7842, and the snapshot door's port while a door runs, and its coordinator does not use LAN discovery. Before another UDP port is opened, or LAN discovery is turned on, the coordinator needs a measured bound on direct dials. t9/43 closes with this rule in place of the cap. The texts for `crates/proxenos-agora/README.md` and ADR 0028's door amendment, rule 7, were approved word for word.
- **Why:** The operator accepted the recommendation. The reasons shown with it: the cap guards a way in that the firewall already closes, and it can turn away a relay's own members. In the runs of 2026-12-22, on loopback, 100 members at one address each fetched once, by relay and directly at once, from a fresh endpoint: with a share of 16, 36 of the 100 failed, with no flood at all. Members that dial by relay only were served in every arm.
- **Supersedes:** none
- **Correction (2026-12-22):** This entry supersedes two older ones in part: rr-join-r2-flood-1, that the cap also covers the coordinator endpoint; and rr-owed-bulk-1117-1, that the cap closes owed t9/43.

### rr-hosted-lan-default-1 — LAN discovery is off by default on a hosted relay

- **Date:** 2026-12-22
- **Decided by:** operator
- **Status:** in force
- **Question:** The rule of rr-t9-43-coordinator-cap-1 needs LAN discovery off on a hosted relay's coordinator, but a config that did not name `lan_discovery` turned it on. Does the default change, or does only the text say so?
- **Decision:** On a hosted relay an absent `lan_discovery` means off. An explicit `true` still turns it on. A single mesh keeps its default, on. The sentence for `crates/proxenos-agora/README.md` was approved word for word.
- **Why:** The operator accepted the recommendation. The reasons shown with it: the default was made for a coordinator with no relay, which members must find without an address, and a hosted one always has a relay. A rule that rests on a setting should not have the opposite default.
- **Supersedes:** none

### rr-lan-relay-readme-2 — a relay inside one local network

- **Date:** 2026-12-22
- **Decided by:** operator
- **Status:** in force
- **Question:** Does a relay make sense for a mesh that stays on one local network, and what does the agora README tell someone who sets one up there?
- **Decision:** It is not a supported setup. Such a mesh runs agora with no `[relay]` section, or lets a seat serve the member list. A relay is for seats outside that network, and a second network that only routes to the first counts as outside. The README paragraph was approved word for word. No code changes: such a relay still starts.
- **Why:** On one local network seats connect directly and find each other by LAN discovery (off by default on a Mac), so the mesh needs no relay. LAN discovery does not cross to another network, and an address in a static peer list holds only until that machine restarts, because proxd takes a new port at each start. This was read in the code, not tried on two networks.
- **Supersedes:** none
