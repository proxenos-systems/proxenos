| Id | Date | Decision |
|---|---|---|
| rr-operator-vm-stop-by-id-1 | 2026-12-26 | Operator: the Windows helper stops a VM by its id when no handle on it answers, only one with our owner, and calls it gone only when Windows does not list it; owed t6/08 is medium and fixed before 1.0. [§](#rr-operator-vm-stop-by-id-1--a-windows-vm-that-the-helper-has-lost) |

### rr-operator-vm-stop-by-id-1 — a Windows VM that the helper has lost

- **Date:** 2026-12-26
- **Decided by:** operator
- **Status:** in force
- **Question:** After a restart of Windows' VM service a running VM can no longer be stopped, and when the helper restarts
  too, it calls that VM gone while it runs. How severe is that (owed t6/08), when is it due, and may the helper, which
  runs as LocalSystem, end a VM by its id alone?
- **Decision:** Medium, and the fix comes before 1.0, not the measurement alone. Without a handle that answers, the helper
  looks the VM up in Windows' own list, read with serde_json. It ends the VM only when the list names our owner for it,
  leaves any other alone with an error, and says "gone" only when Windows does not list the VM. The live tests may
  restart Windows' VM service once, as their last step.
- **Why:** The operator took the recommendation and gave no reasons of their own. On record: a sandbox reported stopped
  must not run on, and the owner check guards against a wrong id, not against an admin who uses our name.
- **Supersedes:** rr-t6-08-gate-1; rr-windows-helper-plans-1 (in part: a VM that the helper does not hold is no longer
  reported stopped for that reason alone)
