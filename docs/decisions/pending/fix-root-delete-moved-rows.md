| Id | Date | Decision |
|---|---|---|
| rr-entitlement-delete-1 | 2026-12-21 | Operator: `root delete` follows a moved Apple purchase to every root's row, and another mesh's live row is deleted only with its own second flag. [§](#rr-entitlement-delete-1--how-far-a-deletion-request-reaches) |

### rr-entitlement-delete-1 — how far a deletion request reaches

- **Date:** 2026-12-21
- **Decided by:** operator
- **Status:** in force
- **Question:** A purchase moved between mesh roots leaves a row with the subscriber's Apple id under each root (owed t13/80). A deletion request that names an old root leads, through that id, to the current root's row, which is usually live and which the request did not prove. Delete every such row behind the one existing live flag, ask for a second flag for another root's live row, or never delete another root's live row?
- **Decision:** A second flag. The command lists and deletes every row that holds the same Apple purchase, under any root. A live row of the named root needs the existing flag, a live row under another root needs the new one, and neither covers the other's. If a live row is not covered, nothing is deleted.
- **Why:** The operator picked the recommended option and gave no reasons of their own. The reason on record is the arbiter's: with one flag, a command operators already know would also end the entitlement of a mesh the request did not prove.
- **Supersedes:** none
