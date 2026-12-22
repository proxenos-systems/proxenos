| Id | Date | Decision |
|---|---|---|
| rr-entitlement-delete-2 | 2026-12-21 | Operator: for `root delete`, another mesh's row needs the second flag for as long as it is still marked active, whatever its end date. [§](#rr-entitlement-delete-2--what-counts-as-live-for-another-roots-row) |
| rr-entitlement-delete-1 | 2026-12-21 | Operator: `root delete` follows a moved Apple purchase to every root's row, and another mesh's live row is deleted only with its own second flag. [§](#rr-entitlement-delete-1--how-far-a-deletion-request-reaches) |

### rr-entitlement-delete-2 — what counts as live for another root's row

- **Date:** 2026-12-21
- **Decided by:** operator
- **Status:** in force
- **Question:** rr-entitlement-delete-1 puts another mesh's live row behind a second flag. A row whose period has just ended does not entitle at that moment, although Apple may have renewed it and the renewal notice has not arrived yet. Without the flag the command would delete such a row, and the late notice would then find nothing to renew. Does the row need the flag until it is no longer marked active, or only while it entitles, with the gap documented?
- **Decision:** For as long as it is still marked active, whatever its end date. The flag then deletes it, also when the subscription really ended and Apple's end notice never came. This settles what counts as live for another root's row. The named root's own rows keep the test they had: they need their flag only while they entitle.
- **Why:** The operator picked the recommended option and gave no reasons of their own. The reason on record is the arbiter's: a paying mesh must not lose its row to a request that did not prove it, and a refusal too many costs one more flag.
- **Supersedes:** none

### rr-entitlement-delete-1 — how far a deletion request reaches

- **Date:** 2026-12-21
- **Decided by:** operator
- **Status:** in force
- **Question:** A purchase moved between mesh roots leaves a row with the subscriber's Apple id under each root (owed t13/80). A deletion request that names an old root leads, through that id, to the current root's row, which is usually live and which the request did not prove. Delete every such row behind the one existing live flag, ask for a second flag for another root's live row, or never delete another root's live row?
- **Decision:** A second flag. The command lists and deletes every row that holds the same Apple purchase, under any root. A live row of the named root needs the existing flag, a live row under another root needs the new one, and neither covers the other's. If a live row is not covered, nothing is deleted.
- **Why:** The operator picked the recommended option and gave no reasons of their own. The reason on record is the arbiter's: with one flag, a command operators already know would also end the entitlement of a mesh the request did not prove.
- **Supersedes:** none
