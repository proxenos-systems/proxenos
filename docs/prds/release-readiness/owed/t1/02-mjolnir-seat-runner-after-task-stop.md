# owed/release-readiness/t1/02 — Does mjolnir's seat runner survive the task stop?
> **Status:** Owed
> **Kind:** design-input
> **Owed-because:** second-opinion
> **Filed:** 2026-10-29 — PR #764's final delta (run 40439204121, finding 1), ruled into a measurement by the operator; rr-reroot-runbook-2 builder

## The gap

The re-root runbook's mjolnir stop (`../../reroot-runbook.md` §3's row, §8
step 2) is gortyn/8.5's as-built stop: `Stop-ScheduledTask -TaskName
proxenos-seat`, then `Stop-Process -Force` on each `proxd.exe` under the
seat's `bin\`. The task's chain is conhost → powershell `run-seat.ps1` → cmd
→ proxd (`../../../gortyn/results/transcripts/M8.4-mjolnir.txt`), and
`run-seat.ps1` is a `while ($true)` loop that starts proxd again 10 s after
it exits (read-only read on mjolnir, 2026-10-16,
`../../../gortyn/phase-8-code-security-review.md` §Measurements, W14).

`future/0255` measured that `proxd.exe` outlives the task stop. Nobody has
recorded whether the PowerShell runner outlives it too. If it does, it
relaunches proxd on the OLD root about 10 s after the seat-only kill, and a
later `Start-ScheduledTask` starts a second runner beside it. The kits fail
closed either way (they refuse while `<state>/daemon.lock` is held, and hold
it while they run), so the risk is a stalled or racing switch at W3, not a
half-switched seat.

Bounds: mjolnir only. W2's Windows seat is saga, whose runner is the same
shape (`tools/fleet/test-mesh.md`) and is not measured either. Needed before
W2, the rehearsal of the stop W3 uses on mjolnir.

## The measurement

Read-only on mjolnir's live seat, on the operator's words, with the mjolnir
token: the process tree (`Win32_Process`: name, pid, parent pid, command line,
executable path) for the seat's conhost, powershell, cmd and proxd; one
`Stop-ScheduledTask -TaskName proxenos-seat`; watch 30 s, reading the tree
again; then `Start-ScheduledTask -TaskName proxenos-seat` and read it once
more. Change nothing else. If the runner survived, the restart leaves two
runners: the cleanup (end the orphan powershell whose command line names the
seat's `run-seat.ps1`, then the seat's `proxd.exe`, then start the task and
confirm one runner) needs its own words.

The measured result replaces "UNMEASURED" in the runbook's §3 row. Only if the
runner survives does the stop need a runner step, written from the measured
process tree.
