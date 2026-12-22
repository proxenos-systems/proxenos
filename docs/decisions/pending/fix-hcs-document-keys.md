| Id | Date | Decision |
|---|---|---|
| rr-windows-helper-plans-1 | 2026-12-21 | Operator: the Windows VM helper reports a VM stopped only on a confirmed stop, with the new text in invariants.md. [§](#rr-windows-helper-plans-1--when-the-windows-helper-reports-a-vm-stopped) |
| rr-hcs-rowless-stop-1 | 2026-12-21 | Operator: the stop after a Windows create that failed before its row was written is asked up to three times; two sentences in invariants.md change. [§](#rr-hcs-rowless-stop-1--how-often-a-failed-windows-create-asks-for-its-vms-stop) |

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
- **Supersedes:** rr-hib-18 (in part: decision 1, the stopped report when the forced stop also fails)

### rr-hcs-rowless-stop-1 — how often a failed Windows create asks for its VM's stop

- **Date:** 2026-12-21
- **Decided by:** operator
- **Status:** in force
- **Question:** A create that fails before its row is written has no sandbox that a later destroy could retry. With
  rr-windows-helper-plans-1 the helper keeps the VM's handle when a stop fails, so one failed stop can leave that VM
  running. Should this PR retry the stop, or should the gap be owed?
- **Decision:** The daemon asks for that stop up to three times in this PR. The invariants.md text on a VM that cannot be
  stopped now covers a failed create, and its sentence on the shutdown result `0x80070032` says what the helper does next.
- **Why:** The number and the pauses are the ones proxd's startup already uses. They are not measured for this case, and
  there is no overall cap: three stops that all time out take about three minutes. What the retry does not reach is owed
  t6/06.
- **Supersedes:** none
