| Id | Date | Decision |
|---|---|---|
| rr-operator-readd-later-1 | 2026-12-27 | Operator: a signed removal keeps the removed machine's endpoint and public capability key in the phone's record, and the review warns when a later request brings that endpoint back, with the same key too. It refuses nothing. The exact lines in `Baseline.swift`, `CeremonyEngine.swift` and `MembershipDiff.swift` are approved by name. [§](#rr-operator-readd-later-1--the-app-warns-when-a-removed-machine-comes-back-in-a-later-request) |
| rr-operator-readd-later-2 | 2026-12-27 | Operator: the security page's row for t9/51 and two sentences of `invariants.md` say what the re-add warning still cannot see: a removed machine whose endpoint the phone's record does not hold. The words are approved by name. [§](#rr-operator-readd-later-2--the-record-keeps-too-little-of-a-removed-machine-to-warn) |

### rr-operator-readd-later-1 — the app warns when a removed machine comes back in a later request

- **Date:** 2026-12-27
- **Decided by:** operator
- **Status:** in force
- **Question:** The phone app warns of a re-added machine only when one request both removes and re-adds it (owed t9/51). Shall a signed removal keep the machine's endpoint and public capability key in the phone's record, so that the review of a later request can warn too? The change needs exact lines in three guarded files. Shall the words be "removed earlier"; shall such a machine also bring the caution to check with the sender, with "Close without signing" highlighted; and shall the app tell it too when the key is unchanged, which is wider than the item?
- **Decision:** Yes to all of it, with the words for invariants.md and ADR 0030.
- **Why:** The reasons shown: today such a machine looks like a new one, even with its key swapped or dropped, and one that comes back with its old key may have been removed because it was lost.
- **Supersedes:** none

### rr-operator-readd-later-2 — the record keeps too little of a removed machine to warn

- **Date:** 2026-12-27
- **Decided by:** operator
- **Status:** in force
- **Question:** With the re-add warning in place (rr-operator-readd-later-1), the security page's row for t9/51 is no longer true for removals signed since. Shall it name what is left, that is a machine removed before the fix, or whose endpoint the record lost because an older app signed a request since or because the record was rebuilt after a loss? And shall `invariants.md` say "brings no re-add warning" of an old tombstone, and name the endpoints and keys among what a rebuilt record lacks?
- **Decision:** Yes, with the three texts as shown.
- **Why:** The reason shown: the texts are to match the new code.
- **Supersedes:** none
