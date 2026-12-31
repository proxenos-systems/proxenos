| Id | Date | Decision |
|---|---|---|
| rr-recipe-kinds-list-1 | 2026-12-28 | Operator: a recipe gets no list of allowed sandbox kinds for now, since a virtual machine is the only kind that starts; a second kind ships only with such a list. Wiping old recipes is no longer a condition of `future/0268`. [§](#rr-recipe-kinds-list-1--no-list-of-allowed-kinds-while-there-is-one-kind) |
| rr-posture-rows-18 | 2026-12-28 | Operator: the security posture row of owed release-readiness/t13/06 no longer names a list of allowed sandbox kinds, which was not built, nor says that the architecture docs describe the case, which they do not. [§](#rr-posture-rows-18--the-row-on-a-recipe-edits-lost-audit-row) |

### rr-recipe-kinds-list-1 — no list of allowed kinds while there is one kind

- **Date:** 2026-12-28
- **Decided by:** operator
- **Status:** in force
- **Question:** Two parts of `future/0268` were left. A recipe was to name the kinds of sandbox it allows, so that an edit could not quietly move it from a virtual machine to a container. And recipes and sandboxes from before the stable id were to be wiped. Are both still wanted now that the container is gone ([ADR 0039](../0039-every-sandbox-is-a-virtual-machine.md))?
- **Decision:** The list is not built now. Before a second kind of sandbox ships (`future/0017`, `future/0050`), a recipe must be able to name the kinds it allows. The wipe is no longer a condition, and `future/0268` closes.
- **Why:** On the wipe, the operator's view is that it has stopped mattering and that every old recipe may be reset. For the list they gave no reason of their own. Shown beforehand: a virtual machine is the only kind that starts, so the list would guard nothing; it would add permanent fields to the recipe format and to three audit entries; it can be added later without a migration; and an edit to the kind `wasm` is recorded but not refused, and that recipe does not start. Also shown, on the wipe: nothing had been released, and proxd does not depend on it.
- **Supersedes:** rr-recheck-gates-2 (in part: Gate RELEASE for `future/0268`)

### rr-posture-rows-18 — the row on a recipe edit's lost audit row

- **Date:** 2026-12-28
- **Decided by:** operator
- **Status:** in force
- **Question:** The security posture row of owed release-readiness/t13/06 says that a crash or a failed audit append just after a recipe edit is saved loses that edit's audit row, "a widened allowed-kinds list included", and that the architecture docs state this. The list was not built (rr-recipe-kinds-list-1), and no architecture doc describes the case. Are both parts taken out, in the words shown?
- **Decision:** Yes, both. The rest of the row, its acceptance and the number of rows stay.
- **Why:** The operator approved the words as shown and gave no reasons of their own. The reasons shown with them: the list does not exist, and the statement about the architecture docs was wrong before this change too.
- **Supersedes:** rr-src2-delta-picks-1 (in part: the words of the row for owed t13/06)
