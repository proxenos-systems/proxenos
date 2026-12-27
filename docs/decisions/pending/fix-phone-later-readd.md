| Id | Date | Decision |
|---|---|---|
| rr-operator-readd-later-1 | 2026-12-27 | Operator: a signed removal keeps the removed machine's endpoint and public capability key in the phone's record, and the review warns when a later request brings that endpoint back, with the same key too. It refuses nothing. The exact lines in `Baseline.swift`, `CeremonyEngine.swift` and `MembershipDiff.swift` are approved by name. [§](#rr-operator-readd-later-1--the-app-warns-when-a-removed-machine-comes-back-in-a-later-request) |

### rr-operator-readd-later-1 — the app warns when a removed machine comes back in a later request

- **Date:** 2026-12-27
- **Decided by:** operator
- **Status:** in force
- **Question:** The phone app warns of a re-added machine only when one request both removes and re-adds it (owed t9/51). Shall a signed removal keep the machine's endpoint and public capability key in the phone's record, so that the review of a later request can warn too? The change needs exact lines in three guarded files. Shall the words be "removed earlier"; shall such a machine also bring the caution to check with the sender, with "Close without signing" highlighted; and shall the app tell it too when the key is unchanged, which is wider than the item?
- **Decision:** Yes to all of it, with the words for invariants.md and ADR 0030.
- **Why:** The reasons shown: today such a machine looks like a new one, even with its key swapped or dropped, and one that comes back with its old key may have been removed because it was lost.
- **Supersedes:** none
