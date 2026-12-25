| Id | Date | Decision |
|---|---|---|
| rr-operator-t6-03-ramdisk-1 | 2026-12-24 | Operator: invariants.md says that the Windows VM helper refuses a VM document that names a RAM disk. [§](#rr-operator-t6-03-ramdisk-1--the-windows-helper-and-a-ram-disk) |

### rr-operator-t6-03-ramdisk-1 — the Windows helper and a RAM disk

- **Date:** 2026-12-24
- **Decided by:** operator
- **Status:** in force
- **Question:** invariants.md lists what the privileged Windows helper does: only the lifecycle of VMs. May it add there that
  the helper refuses a VM document that names a RAM disk?
- **Decision:** Yes, in the words shown.
- **Why:** The reason shown: proxd never sends such a document.
- **Supersedes:** none
