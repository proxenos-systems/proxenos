| Id | Date | Decision |
|---|---|---|
| rr-recipe-dir-cleanup-1 | 2026-12-21 | Arbiter: a refused VM-tier create removes only the empty recipe directory the launch made, never the collection; the earlier exits are owed. [§](#rr-recipe-dir-cleanup-1--what-a-refused-vm-tier-create-removes) |

### rr-recipe-dir-cleanup-1 — what a refused VM-tier create removes

- **Date:** 2026-12-21
- **Decided by:** arbiter
- **Status:** in force
- **Question:** A recipe launch on a host without the VM tier prepares `<collection>/<recipe id>/` for the harness image, and then the registry refuses the create (owed `t4/12`). What should the fix remove, and on which exits?
- **Decision:** Only on the create's two failure arms, the launch removes the recipe directory if it made it, and only while that directory is empty, with a non-recursive removal. The image's reservation is held until the removal returns. The collection always stays. The pin asserts both: the recipe directory is gone and the collection is still there. The exits before the create (the two stops and the capability mints) keep the directory and become an owed item. A folder-tier launch of the same recipe after an in-place kind change is not excluded: it can be refused once. That bound is stated in the code and in the item's close line. The removal's result is logged and never changes the launch's error. One changelog fragment.
- **Why:** Every recipe shares the collection, and no reservation keeps another recipe's launch out of it. The recipe's own directory is covered by this launch's reservation. Covering the earlier exits would need new mechanism.
- **Supersedes:** none
