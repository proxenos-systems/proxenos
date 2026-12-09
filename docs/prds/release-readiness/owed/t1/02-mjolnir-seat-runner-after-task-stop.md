# owed/release-readiness/t1/02 — Does mjolnir's seat runner survive the task stop?
> **Status:** Fixed
> **Kind:** design-input
> **Owed-because:** second-opinion
> **Filed:** 2026-10-29 — PR #764's final delta (run 40439204121, finding 1), ruled into a measurement by the operator; rr-reroot-runbook-2 builder
> **Fixed:** PR #785 (2026-10-29) — measured (dates PDT) on mjolnir's live seat on the operator's words (`../../results/transcripts/T1-02/`, 2026-10-30 UTC): the runner SURVIVES `Stop-ScheduledTask` (only the task's conhost ends; the runner, its cmd and proxd live on, so the seat never left the mesh), and a `Start-ScheduledTask` while that chain lives adds a second runner, which retried proxd every 10 s, exit 1; in the seat's `seat-starts.log` each earlier kill of its proxd is followed by one relaunch 10 s later and nothing more (runner attribution inferred from the offset), and in the 3 such kills with the state lock free whose proxd.log was read, no proxd started from it (with the lock held the record cannot tell), mechanism unverified; so the M8.5 statement that an ABORT after step 3 leaves the seat down stands on those 3 kills (a dated note at its ABORT clause and at its step 1; the correction first proposed in this PR was withdrawn before merge), and the re-root runbook's §3 row (UNMEASURED replaced), §8 steps 2 and 4 and the PRD's W3 line end the runner explicitly BEFORE proxd rather than rely on that unverified failure, and confirm ONE runner with ONE proxd after the start; future/0255 gains a dated note; every prose-sweep hit is classified in the transcript README, M8.4's "one runner" as not determined; deviations: the two-runner cleanup ran on the operator's own words with the kickoff's final task start dropped (the task was already Running under the second runner), the second runner's exit-1 cause (presumably the held `daemon.lock`) was not read, two reads failed and are disclosed as instrument failures (a `ReadLines` pass on the open proxd.log, and `c-04`'s truncation dropping short lines), and saga's runner, the same shape, is still unmeasured (W2 stops it with its own `stop-seat.ps1`); no pin: this is a manual procedure, and the measurement is its evidence.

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

Two records touch it only indirectly.
`../../../gortyn/results/transcripts/M8.4-mjolnir.txt` (:44) read back "one
runner" after gortyn/8.4's install stopped and restarted the seat, but that
install's script (`m84-install.ps1`) is not in the tree, so whether its stop
also ended the runner is unknown. `../../../gortyn/results/M8.5-real-fleet.md`
(:179) states that an `l3-install.ps1` ABORT after its stop leaves the seat
down until `l3-rollback.ps1` runs, but no ABORT fired, so that is unobserved.
This item closes with that M8.5 statement confirmed or corrected: a
surviving runner makes it wrong, and the correction to gortyn/phase-8's
record is the operator's, made with the measurement.

Bounds: mjolnir only. Measured before W2, as the T1+T2 row says; W3's
mjolnir stop depends on it. W2 does not exercise mjolnir's stop: its Windows
seat, saga, stops with its own `stop-seat.ps1` (`tools/fleet/test-mesh.md`),
and its runner, the same shape, is not measured either.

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
