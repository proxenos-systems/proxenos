| Id | Date | Decision |
|---|---|---|
| rr-operator-3489 | 2026-12-29 | Spent. Operator: approved an eighth dated note on `join.toml`, in the closed phase document of the Fleet pane, with the words of the notes under rr-operator-3477. |
| rr-j2b-slice-3-cases-1 | 2026-12-28 | Arbiter: a join whose coordinator is on a built-in relay ring writes its settings also when a relay outside every built-in ring is selected beside it; one check decides for the settings file and for what is printed. [§](#rr-j2b-slice-3-cases-1--an-own-relay-beside-a-built-in-coordinator-is-no-mix) |
| rr-j2b-slice-3-typed-table-1 | 2026-12-28 | Operator: Proxenos's built-in relays alone decide which selected relays are a mix, for the join's settings file and for what the join prints; a typed entitlement table no longer decides it. [§](#rr-j2b-slice-3-typed-table-1--a-typed-entitlement-table-does-not-decide-the-mix) |
| rr-operator-3477 | 2026-12-29 | Spent. Operator: approved seven dated notes in closed phase documents and ADR 0015: `join.toml`, the settings file that `proxd join` writes, turns the mesh on too, and a machine that has one leaves the mesh with `proxd leave`. |

### rr-j2b-slice-3-cases-1 — an own relay beside a built-in coordinator is no mix

- **Date:** 2026-12-28
- **Decided by:** arbiter
- **Status:** in force
- **Question:** The join prints no coordinator entry when the selected relays lie on both sides of
  the entitlement suffixes, whichever side the coordinator's relay is on. The join design's table
  writes the settings when the coordinator is on a built-in ring and the other relay is on none.
  Which one holds for the settings file, and does the printed text keep its own check?
- **Decision:** The design's table. Refused are mixed built-in rings, and a coordinator on an
  unlisted relay while a built-in ring is selected elsewhere. The reverse case is written, with the
  built-in ring's entitlement pair. The file and the printed text use the same one check, so the
  refusal of the reverse case goes from both.
- **Why:** The approved design names only those two refusals, and rr-join-q1b-1 does not name the
  reverse case; the check both ways came from a review triage and was wider than the ruling it cites.
  A relay voucher goes only to relays under its pair's suffix, so the own relay gets none.
- **Supersedes:** rr-856-cert-triage-1 (in part: finding 3, the mixed-relay check both ways)

### rr-j2b-slice-3-typed-table-1 — a typed entitlement table does not decide the mix

- **Date:** 2026-12-28
- **Decided by:** operator
- **Status:** in force
- **Question:** Finding 10 of rr-856-cert-triage-1 sorts the selected relays by `config.toml`'s
  entitlement settings, so a typed `[mesh.entitlement]` table that covers a built-in relay and an own
  one made them no mix. The approved text on the join's settings file goes by the built-in rings
  alone. Which one decides?
- **Decision:** The built-in rings alone, for the file and for the printed text. With a built-in
  relay also selected, a coordinator on an own relay is refused whatever table is typed, and one on
  the built-in relay is written. With own relays only, the settings are written also where a typed
  table covers some of them and not others. What stays of finding 10: whether the join says that no
  relay voucher will be asked for still goes by the settings in force.
- **Why:** One rule then decides what is written and what is printed. The price: a person with such a
  table selects only their own relays, or types the coordinator's lines.
- **Supersedes:** rr-856-cert-triage-1 (in part: finding 10, what decides a mix)
