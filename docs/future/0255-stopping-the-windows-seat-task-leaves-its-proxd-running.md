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

## 2026-10-29: the wrapper outlives the stop too (owed t1/02)

Measured on mjolnir's live seat (`docs/prds/release-readiness/results/transcripts/T1-02/`).
The task stop ends only the conhost. The PowerShell runner `run-seat.ps1`, its
`cmd.exe` and proxd all survive. The runner loops, starting proxd again 10 s
after it exits, so a `Stop-Process` on proxd alone is not a remedy: the
runner restarts proxd 10 s later (seen at gortyn/8.5 L3's stop on
2026-10-22, the same log). A following `Start-ScheduledTask` starts a second
runner beside the first. That runner retried proxd every 10 s, and each try
exited 1 while the survivor held the seat. The manual stop is now: the task,
then the runner (by its command line), then proxd (re-root runbook §3). The
attended check in the outline above should also find no runner from the
seat directory.
