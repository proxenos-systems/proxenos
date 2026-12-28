| Id | Date | Decision |
|---|---|---|
| rr-windows-helper-plans-1 | 2026-12-21 | Operator: the Windows VM helper reports a VM stopped only on a confirmed stop, with the new text in invariants.md. [§](#rr-windows-helper-plans-1--when-the-windows-helper-reports-a-vm-stopped) |
| rr-hcs-rowless-stop-1 | 2026-12-21 | Operator: the stop after a Windows create that failed before its row was written is asked up to three times; two sentences in invariants.md change. [§](#rr-hcs-rowless-stop-1--how-often-a-failed-windows-create-asks-for-its-vms-stop) |
| rr-t6-07-gate-1 | 2026-12-21 | Operator: one Windows VM that cannot be stopped keeps every later start degraded (owed t6/07): fixed after 1.0. [§](#rr-t6-07-gate-1--when-owed-t607-is-due) |
| rr-t6-08-gate-1 | 2026-12-21 | Operator: what HCS answers for a VM it has lost (owed t6/08) is measured before 1.0. [§](#rr-t6-08-gate-1--when-owed-t608-is-due) |

### rr-windows-helper-plans-1 — when the Windows helper reports a VM stopped

- **Date:** 2026-12-21
- **Decided by:** operator
- **Status:** partly superseded by rr-operator-vm-stop-by-id-1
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
- **Status:** partly superseded by rr-failed-create-stop-1
- **Question:** A create that fails before its row is written has no sandbox that a later destroy could retry. With
  rr-windows-helper-plans-1 the helper keeps the VM's handle when a stop fails, so one failed stop can leave that VM
  running. Should this PR retry the stop, or should the gap be owed?
- **Decision:** The daemon asks for that stop up to three times in this PR. The invariants.md text on a VM that cannot be
  stopped now covers a failed create, and its sentence on the shutdown result `0x80070032` says what the helper does next.
- **Why:** The number and the pauses are the ones proxd's startup already uses. They are not measured for this case, and
  there is no overall cap: three stops that all time out take about three minutes. What the retry does not reach is owed
  t6/06.
- **Supersedes:** none

### rr-t6-07-gate-1 — when owed t6/07 is due

- **Date:** 2026-12-21
- **Decided by:** operator
- **Status:** in force
- **Question:** When one Windows VM cannot be stopped, every later proxd start keeps all Windows rows active until the helper
  restarts. Must that be fixed before 1.0?
- **Decision:** No. It is due after 1.0.
- **Why:** The operator took the recommendation and gave no reasons of their own. On record: proxd still starts and names the
  rows it kept, restarting the helper clears it, and no terminate failing on a running VM is on record.
- **Supersedes:** none

### rr-t6-08-gate-1 — when owed t6/08 is due

- **Date:** 2026-12-21
- **Decided by:** operator
- **Status:** superseded by rr-operator-vm-stop-by-id-1
- **Question:** The helper counts only measured HCS answers as a stop. What HCS answers for a VM whose worker process crashed, or
  after its own service restarted, is not measured. Must that be known before 1.0?
- **Decision:** Yes, the measurement. Each run on a Windows box needs its own approval of the exact script.
- **Why:** The operator took the recommendation and gave no reasons of their own. On record: if HCS answers something else
  there, a VM that is gone would read as one that cannot be stopped.
- **Supersedes:** none
