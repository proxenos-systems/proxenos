| Id | Date | Decision |
|---|---|---|
| rr-relay-record-plan-1 | 2026-12-16 | Arbiter: owed t8/09's redeploy and first re-measure are a transcript-only record with no registry entry; the phone-hotspot leg is not counted as a CGNAT-to-NAT measurement; the README's sentence on the CGNAT-to-home-NAT pairs says the relay then served no QUIC address discovery. [§](#rr-relay-record-plan-1--the-relay-records-form-the-hotspot-legs-class-and-the-readmes-sentence) |

### rr-relay-record-plan-1 — the relay record's form, the hotspot leg's class and the README's sentence

- **Date:** 2026-12-16
- **Decided by:** arbiter
- **Status:** in force
- **Question:** How is owed t8/09's progress recorded (the relays redeployed with QUIC address discovery, and the first two legs of the re-measure), how is the phone-hotspot leg classed, and what happens to the README's line on byzantion/phase-1's CGNAT-to-home-NAT pairs?
- **Decision:**
  - The record is transcript-only, `docs/prds/release-readiness/results/transcripts/T8-09/README.md`, with no `evidence-registry.json` entry: t8/09 is an owed defect with no numbered criteria.
  - The records do not show the hotspot network's NAT type, so that leg is not counted as a CGNAT-to-NAT measurement.
  - The README's sentence on the two CGNAT-to-home-NAT pairs keeps its facts and says the relay then served no QUIC address discovery, so those runs do not separate NAT behaviour from the missing discovery.
- **Why:** The transcript-only form follows the earlier records of owed items. A class the records do not show is not claimed. The README read the relayed pairs as NAT behaviour, but the relay of that run served no address discovery.
- **Supersedes:** none
