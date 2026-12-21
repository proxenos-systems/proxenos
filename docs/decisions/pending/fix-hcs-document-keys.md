| Id | Date | Decision |
|---|---|---|
| rr-windows-helper-plans-1 | 2026-12-21 | Operator: the Windows VM helper reports a VM stopped only on a confirmed stop, with the new text in invariants.md. [§](#rr-windows-helper-plans-1--when-the-windows-helper-reports-a-vm-stopped) |

### rr-windows-helper-plans-1 — when the Windows helper reports a VM stopped

- **Date:** 2026-12-21
- **Decided by:** operator
- **Status:** in force
- **Question:** When both HCS stop calls fail, should the helper still report the VM stopped, and may the sentence in
  invariants.md that says so change?
- **Decision:** It reports a stop only when a stop call succeeded, when HCS says the VM had already stopped, or when it
  holds no such VM. Anything else is an error, and it keeps the VM's handle for a retry. The invariants.md text says this
  and names the VM that can never be confirmed stopped: it stays active until the helper restarts.
- **Why:** The daemon releases the VM's disk image on that report, so an unconfirmed stop must not read as one.
- **Supersedes:** none
