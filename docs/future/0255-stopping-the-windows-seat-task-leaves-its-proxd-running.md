# future/0255 — Stopping the Windows seat task leaves its proxd running

> **Status:** Open
> **Kind:** defect
> **Severity:** low
> **Blocking:** not blocking; the gortyn/phase-8 Windows-parity successor is
> its natural home.
> **First flagged:** release-readiness 0141 B-lite live proof (record T4b),
> mjolnir, 2026-10-14; filed by the rr-0141b builder.
> **Owner:** founder
> **Related:** `docs/prds/gortyn/phase-8-windows-fleet-ssh.md` (the
> Interactive `proxenos-seat` task, session 1), `future/0141` and
> `docs/prds/release-readiness/results/T4b.jsonl` (where it was met).

## What happened

The live proof needed mjolnir's seat paused, because a second proxd cannot
bind `\\.\pipe\proxenos` while the seat's holds it.
`Stop-ScheduledTask -TaskName proxenos-seat` returned, and the task's state
read `Ready`. But the seat's `proxd.exe` (pid 17328,
`C:\Users\dustin\proxenos-seat\bin\proxd.exe`) kept running and kept the
pipe. Only a `Stop-Process` on that pid freed it.

The task's action is
`conhost.exe --headless powershell.exe -NoProfile -ExecutionPolicy Bypass
-File C:\Users\dustin\proxenos-seat\run-seat.ps1`. Stopping a scheduled task
ends the process the task started (the conhost host), and Windows does not
stop that process's descendants with it. The PowerShell wrapper's `proxd`
outlives it.

## Why it matters

"Stop the seat" is the step every Windows seat operation assumes: an update,
a restore drill, a throwaway daemon for a live test. With this behaviour:

- the task reports stopped while the daemon still serves;
- a following start can either fail to bind the pipe or race the survivor
  (the task's `MultipleInstances` is `IgnoreNew`, which guards the task, not
  the process);
- a forced `Stop-Process` is the only remedy, and it skips proxd's own
  orderly shutdown.

## The fix, in outline

Make stopping the seat stop its daemon:

- run the seat's proxd in a Windows job object that kills on close, so ending
  the wrapper ends the tree;
- or have the task's action be proxd itself, with no wrapper in between;
- or give the seat a documented stop command that signals proxd for an
  orderly shutdown and waits.

Pin it with a seat-level test on the Windows lane, or an attended check on
mjolnir: stop the task, and no `proxd.exe` from the seat directory survives.

## 2026-10-29 (PDT): the wrapper outlives the stop too (owed t1/02)

Measured on mjolnir's live seat (`docs/prds/release-readiness/results/transcripts/T1-02/`).
The task stop ends only the conhost. The PowerShell runner `run-seat.ps1`, its
`cmd.exe` and proxd all survive it. A `Start-ScheduledTask` while that chain
lives starts a second runner beside the first; it retried proxd every 10 s,
each try exiting 1, while the survivor held the seat.

After a `Stop-Process` on proxd, the surviving runner logs one relaunch 10 s
later and nothing more in `seat-starts.log`. In the 3 such stops where the
state lock was free and proxd.log was read, no proxd started from it, so the
kill has acted as the remedy there. Why is unverified, and with the lock held
the record cannot tell, so the manual stop now ends the runner explicitly:
the task, then the runner (by its command line), then proxd (re-root runbook
§3).

For the outline above: a kill-on-close job object fires only when its last
handle closes. If the runner holds it, the task stop (which leaves the runner
alive) does not close it, so that option needs the job held by the process the
task stop actually ends, or proxd as the task's own action. The attended
check should also find no runner from the seat directory.
