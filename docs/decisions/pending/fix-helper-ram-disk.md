| Id | Date | Decision |
|---|---|---|
| rr-operator-posture-1078-3 | 2026-12-25 | Operator: invariants.md says what a restart of the machine means for the startup pass's identity check (owed t11/02). [§](#rr-operator-posture-1078-3--a-restarted-machine-and-the-startup-pass) |
| rr-operator-t6-03-ramdisk-1 | 2026-12-24 | Operator: invariants.md says that the Windows VM helper refuses a VM document that names a RAM disk. [§](#rr-operator-t6-03-ramdisk-1--the-windows-helper-and-a-ram-disk) |

### rr-operator-posture-1078-3 — a restarted machine and the startup pass

- **Date:** 2026-12-25
- **Decided by:** operator
- **Status:** in force
- **Question:** The startup pass on Linux knows a micro-VM's process by its PID and its start time, and the start time counts from
  the machine's boot. After a restart of the machine, a row or a record from before it could match an unrelated process (owed
  t11/02). May invariants.md say so, in one sentence?
- **Decision:** Yes, in the words shown.
- **Why:** The reasons shown: a match needs chance and is very unlikely, it was found by reading the code, and its fix is tracked
  but not built.
- **Supersedes:** none

### rr-operator-t6-03-ramdisk-1 — the Windows helper and a RAM disk

- **Date:** 2026-12-24
- **Decided by:** operator
- **Status:** in force
- **Question:** invariants.md lists what the privileged Windows helper does: only the lifecycle of VMs. May it add there that
  the helper refuses a VM document that names a RAM disk?
- **Decision:** Yes, in the words shown.
- **Why:** The reason shown: proxd never sends such a document.
- **Supersedes:** none
