| Id | Date | Decision |
|---|---|---|
| rr-operator-vm-stop-by-id-1 | 2026-12-26 | Operator: the Windows helper stops a VM by its id when no handle on it answers, only one with our owner, and calls it gone only when Windows does not list it; owed t6/08 is medium and fixed before 1.0. [§](#rr-operator-vm-stop-by-id-1--a-windows-vm-that-the-helper-has-lost) |
| rr-operator-vm-stop-by-id-2 | 2026-12-26 | Operator: the Windows helper also stops a VM that Windows lists without an owner, if this running helper made it and still holds it. [§](#rr-operator-vm-stop-by-id-2--a-windows-vm-that-has-lost-its-owner) |
| rr-operator-vm-stop-deadline-1 | 2026-12-26 | Operator: a stop request from proxd to the Windows helper gives up after 120 seconds, no longer 90. [§](#rr-operator-vm-stop-deadline-1--proxd-waits-longer-for-a-windows-stop) |
| rr-operator-vm-stop-two-lists-1 | 2026-12-27 | Operator: a VM that the Windows helper still holds is gone only when two of Windows' lists, 3 seconds apart, lack it. [§](#rr-operator-vm-stop-two-lists-1--when-a-held-windows-vm-is-gone) |

### rr-operator-vm-stop-by-id-1 — a Windows VM that the helper has lost

- **Date:** 2026-12-26
- **Decided by:** operator
- **Status:** partly superseded by rr-operator-vm-stop-by-id-2; rr-operator-vm-stop-two-lists-1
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

### rr-operator-vm-stop-by-id-2 — a Windows VM that has lost its owner

- **Date:** 2026-12-26
- **Decided by:** operator
- **Status:** in force
- **Question:** After a restart of Windows' VM service Windows still lists our VM, but without an owner (measured), so the
  rule of rr-operator-vm-stop-by-id-1 leaves it alone. How may the helper recognise it?
- **Decision:** It also ends a VM that is listed without an owner, if this running helper made it itself and still holds
  it. One with another owner's name stays refused. A helper that restarted too no longer knows its VMs and refuses with
  an error, not with "gone".
- **Why:** The operator took the recommendation and gave no reasons of their own. On record: a file in which the helper
  keeps its VMs across its own restart was not chosen, and accepting every VM without an owner was not offered, since it
  could end another program's VM.
- **Supersedes:** rr-operator-vm-stop-by-id-1 (in part: our owner's name is no longer the only sign that a VM is ours)

### rr-operator-vm-stop-deadline-1 — proxd waits longer for a Windows stop

- **Date:** 2026-12-26
- **Decided by:** operator
- **Status:** in force
- **Question:** With rr-operator-vm-stop-by-id-1 the helper tries one way more, so one stop can take up to 100 seconds in
  the helper, where it was 60. How long does proxd wait for its answer?
- **Decision:** 120 seconds, the connect included. The rest of rr-helper-stop-deadline-1 stays as it is.
- **Why:** The operator took the recommendation and gave no reasons of their own. The reasons shown: usual stops are not
  slower; with a helper that never answers, a failed start of a sandbox takes about 6 minutes to give up, where it was
  about 4.5.
- **Supersedes:** rr-helper-stop-deadline-1 (in part: the 90 seconds)

### rr-operator-vm-stop-two-lists-1 — when a held Windows VM is gone

- **Date:** 2026-12-27
- **Decided by:** operator
- **Status:** in force
- **Question:** When no handle answers, one list of Windows' that lacks a VM was enough to call it gone. A list that is
  not complete for a moment would end in a sandbox reported stopped while it runs, and in the loss of the handle that
  lets the helper end it. Is one list enough?
- **Decision:** Not for a VM that the helper still holds: it asks again after 3 seconds, and the VM is gone only when
  both lists lack it. Otherwise the stop is an error and can be asked for again. Owed t6/07 was looked at again with
  this and stays after 1.0.
- **Why:** The operator took the recommendation and gave no reasons of their own. The reasons shown: such a list was
  never seen, but only an orderly restart with one VM was measured, not a crash; the 3 seconds are chosen, not
  measured, and make the case less likely without ruling it out; no time limit changes.
- **Supersedes:** rr-operator-vm-stop-by-id-1 (in part: one list without the VM no longer shows that a held one is gone)
