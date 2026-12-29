| Id | Date | Decision |
|---|---|---|
| rr-j2b-slice-3-cases-1 | 2026-12-28 | Arbiter: a join whose coordinator is on a built-in relay ring writes its settings also when a relay outside every built-in ring is selected beside it; one check decides for the settings file and for what is printed. [§](#rr-j2b-slice-3-cases-1--an-own-relay-beside-a-built-in-coordinator-is-no-mix) |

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
