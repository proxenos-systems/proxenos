| Id | Date | Decision |
|---|---|---|
| rr-operator-3511 | 2026-12-29 | Operator: `proxd join` takes the entitlement service of the beta relays by itself, as production's, and refuses to mix beta relays with production relays, or beta relays with a coordinator on a relay outside both rings. [§](#rr-operator-3511--the-beta-relays-are-a-built-in-ring-for-proxd-join) |

### rr-operator-3511 — the beta relays are a built-in ring for proxd join

- **Date:** 2026-12-29
- **Decided by:** operator; what is printed, and what the daemon does, by the arbiter
- **Status:** in force
- **Question:** On a beta relay, a person had to give the beta entitlement service's address and
  suffix and type its host name, since that service receives the public key of the mesh's root. May
  `proxd join` use it by itself, and what becomes of a machine that uses relays of both kinds?
- **Decision:** `proxd` has the beta relays as a second built-in ring beside production's. A join takes
  the pair of the ring that the coordinator's signed relay is in, and asks for no host. Refused, with
  no settings written and the reason said: beta relays and production relays together, and a
  coordinator on a relay outside both rings while a relay of either ring is selected. By the arbiter: a
  join that writes no settings prints that ring's pair to paste, if relays of only one of the two rings
  are in use and the pair that the daemon would use gets the right vouchers for no relay in use; and the
  daemon itself never chooses between the rings: with no settings it uses production's pair.
- **Why:** The address is fixed in `proxd`, and only a beta relay in the member list that the root
  signed selects it. A machine has one entitlement address, so no one pair is right for a mix;
  `relay_selection` with one kind of relay solves it.
- **Supersedes:** rr-operator-177-180 (in part: a tester's machine gets the beta entitlement address
  and suffix from `proxd join`, not from the template file)
