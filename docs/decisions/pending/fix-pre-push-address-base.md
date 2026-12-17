| Id | Date | Decision |
|---|---|---|
| rr-coord-roles-push-stop-1 | 2026-12-16 | Arbiter: the pre-push address check reads a pushed branch's lines from its merge-base with `origin/main`, also when the branch is already on the remote. [§](#rr-coord-roles-push-stop-1--the-address-check-reads-the-branchs-own-lines) |

### rr-coord-roles-push-stop-1 — the address check reads the branch's own lines

- **Date:** 2026-12-16
- **Decided by:** arbiter
- **Status:** in force
- **Question:** For a branch already on the remote, the pre-push address check compared the old remote head with the new tip, so a merge of main made main's own lines count as the branch's, and a push was refused for them. Fix the hook, clean those lines out of main first, or bypass the hook once?
- **Decision:** Fix the hook. The diff starts at the merge-base with `origin/main`, as it already does for a new branch. With no `origin/main` or no merge-base it starts at the old remote head, and is never skipped. The commit messages keep their range, and the choice of the other lanes is unchanged.
- **Why:** The check then reads everything the branch holds over main, its earlier pushes included, and leaves out only lines main already holds. A bypass would skip every other check of that push too.
- **Supersedes:** none
