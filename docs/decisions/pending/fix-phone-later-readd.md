| Id | Date | Decision |
|---|---|---|
| rr-operator-readd-later-1 | 2026-12-27 | Operator: a signed removal keeps the removed machine's endpoint and public capability key in the phone's record, and the review warns when a later request brings that endpoint back, with the same key too. It refuses nothing. The exact lines in `Baseline.swift`, `CeremonyEngine.swift` and `MembershipDiff.swift` are approved by name. [§](#rr-operator-readd-later-1--the-app-warns-when-a-removed-machine-comes-back-in-a-later-request) |
| rr-operator-readd-later-2 | 2026-12-27 | Operator: the security page's row for t9/51 and two sentences of `invariants.md` say what the re-add warning still cannot see: a removed machine whose endpoint the phone's record does not hold. The words are approved by name. [§](#rr-operator-readd-later-2--the-record-keeps-too-little-of-a-removed-machine-to-warn) |
| rr-operator-readd-later-3 | 2026-12-27 | Operator: a signed request records what a member gives up, by a change or a removal, in one history that replaces the two tombstone fields, and the review names the last holder of every new or changed endpoint and capability key. The request decoder also refuses one member's endpoint as another's capability key. The guarded lines, the screen words and the texts are approved by name. [§](#rr-operator-readd-later-3--the-phone-keeps-a-history-of-given-up-keys-and-names-the-last-holder) |
| rr-operator-readd-later-4 | 2026-12-27 | Operator: the review no longer says that a new machine's capability key is added or replaced when the last holder of its endpoint had that capability key, too, at another time, and no longer says below two lines on one member that nobody else has held the value since. Where a key is added, it says that the earlier member held no capability key with this endpoint. One condition in `MembershipDiff.swift` and four comments in guarded files are approved by name. [§](#rr-operator-readd-later-4--two-sentences-that-could-contradict-the-line-beside-them) |

### rr-operator-readd-later-1 — the app warns when a removed machine comes back in a later request

- **Date:** 2026-12-27
- **Decided by:** operator
- **Status:** partly superseded by rr-operator-readd-later-3. Still in force: the warning, its words, the caution, and that it refuses nothing. Superseded: where the endpoint and key are kept, and the lines in the three guarded files.
- **Question:** The phone app warns of a re-added machine only when one request both removes and re-adds it (owed t9/51). Shall a signed removal keep the machine's endpoint and public capability key in the phone's record, so that the review of a later request can warn too? The change needs exact lines in three guarded files. Shall the words be "removed earlier"; shall such a machine also bring the caution to check with the sender, with "Close without signing" highlighted; and shall the app tell it too when the key is unchanged, which is wider than the item?
- **Decision:** Yes to all of it, with the words for invariants.md and ADR 0030.
- **Why:** The reasons shown: today such a machine looks like a new one, even with its key swapped or dropped, and one that comes back with its old key may have been removed because it was lost.
- **Supersedes:** none

### rr-operator-readd-later-2 — the record keeps too little of a removed machine to warn

- **Date:** 2026-12-27
- **Decided by:** operator
- **Status:** superseded by rr-operator-readd-later-3
- **Question:** With the re-add warning in place (rr-operator-readd-later-1), the security page's row for t9/51 is no longer true for removals signed since. Shall it name what is left, that is a machine removed before the fix, or whose endpoint the record lost because an older app signed a request since or because the record was rebuilt after a loss? And shall `invariants.md` say "brings no re-add warning" of an old tombstone, and name the endpoints and keys among what a rebuilt record lacks?
- **Decision:** Yes, with the three texts as shown.
- **Why:** The reason shown: the texts are to match the new code.
- **Supersedes:** none

### rr-operator-readd-later-3 — the phone keeps a history of given-up keys and names the last holder

- **Date:** 2026-12-27
- **Decided by:** operator
- **Status:** partly superseded by rr-operator-readd-later-4: the key comparison and the sentence "No other member has held it since." in two rare cases. The rest is in force.
- **Question:** The re-add warning (rr-operator-readd-later-1) covers only a removed machine's endpoint. A review also calls a machine new when it takes over what a member gives up by a change, and does not name a removed machine whose endpoint or key a member takes. Shall one history in the phone's record, of what members give up by a change or a removal, replace the two tombstone fields, and the review name the last holder of every new or changed endpoint and capability key? And shall the request decoder refuse one member's endpoint as another's capability key?
- **Decision:** Yes to both. Where the review names nobody, it says if older keys are not on record; the history warns and refuses nothing. The lines in `Baseline.swift`, `CeremonyEngine.swift`, `CeremonyRequest.swift` and `MembershipDiff.swift`, the seven stored names, the screen words and the texts are approved by name.
- **Why:** The note is information, not a barrier. For someone who often removes and re-adds machines, it confirms that the expected one came back; for anyone else, it is a cue to check. Also shown: the review then also names a machine that gave up an endpoint or key in an earlier request, for everything given up since the history starts; and the stored names cannot change once released.
- **Supersedes:** rr-operator-readd-later-2, and of rr-operator-readd-later-1 where the endpoint and key are kept and the lines in the three guarded files

### rr-operator-readd-later-4 — two sentences that could contradict the line beside them

- **Date:** 2026-12-27
- **Decided by:** operator
- **Status:** in force
- **Question:** The words of rr-operator-readd-later-3 can contradict each other in two rare cases. The review can say that a key is added or replaced, beside a line that the same member held this key. And below two lines on one member it can say that no other member has held the value since, which can be wrong for the earlier of the two times. Shall both sentences be left out there? A third case, found while the fix was checked: the review says that a member held no capability key, beside a line that this endpoint was later that member's capability key. What shall it say?
- **Decision:** Yes, both are left out. In the third case the words become "held no capability key with this endpoint". The condition in `MembershipDiff.swift` and four comments, three there and one in `CeremonyEngine.swift`, are approved by name.
- **Why:** What was shown: a signing screen that reads as false in one line, with an example before and after. The member it names, its warnings and what the phone signs were right.
- **Supersedes:** rr-operator-readd-later-3 (in part: the key comparison and the sentence "No other member has held it since." in these two cases); rr-859-row-2 (in part: the words for an added key)
