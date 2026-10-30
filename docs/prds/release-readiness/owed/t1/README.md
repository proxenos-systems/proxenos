# owed/release-readiness/t1 — owed items

> **Phase:** Open

<!-- tracker:index:begin -->

**[01](./01-w3-validation-does-not-exercise-record-a.md)** W3's validation does not exercise record (a) under the new uuids — Owed · deferred-refinement · second-opinion.

**[02](./02-mjolnir-seat-runner-after-task-stop.md)** Does mjolnir's seat runner survive the task stop? — Fixed · design-input · second-opinion. Fixed: PR #785 (2026-10-29) — measured on mjolnir's live seat on the operator's words (`../../results/transcripts/T1-02/`): the runner SURVIVES `Stop-ScheduledTask` (only the task's conhost ends; the runner, its cmd and proxd live on, so the seat never left the mesh), and a `Start-ScheduledTask` while that chain lives adds a second runner, which retried proxd every 10 s, exit 1; the seat's whole `seat-starts.log` shows that after a KILL of its proxd the orphaned runner's last line is one relaunch 10 s later in all 7 such stops on record, and proxd.log, read for 5 of them (3 with the state lock free), shows no proxd from it, mechanism unverified; so the M8.5 statement that an ABORT after step 3 leaves the seat down is CONFIRMED (a dated confirmation at its ABORT clause and a dated note at its step 1; the correction first proposed in this PR was withdrawn before merge), and the re-root runbook's §3 row (UNMEASURED replaced), §8 steps 2 and 4 and the PRD's W3 stop line end the runner explicitly BEFORE proxd rather than rely on that unverified failure, and confirm ONE runner with ONE proxd after the start; future/0255 gains a dated note; every prose-sweep hit is classified in the transcript README; deviations: the two-runner cleanup ran on the operator's own words with the kickoff's final task start dropped (the task was already Running under the second runner), why the orphaned runner dies at its relaunch is not known, the second runner's exit-1 cause (presumably the held `daemon.lock`) was not read, and saga's runner, the same shape, is still unmeasured (W2 stops it with its own `stop-seat.ps1`); no pin: this is a manual procedure, and the measurement is its evidence.

<!-- owed/release-readiness/t1/03: unfiled -->

<!-- owed/release-readiness/t1/04: unfiled -->

<!-- owed/release-readiness/t1/05: unfiled -->

<!-- owed/release-readiness/t1/06: unfiled -->

<!-- owed/release-readiness/t1/07: unfiled -->

<!-- owed/release-readiness/t1/08: unfiled -->

<!-- owed/release-readiness/t1/09: unfiled -->

<!-- owed/release-readiness/t1/10: unfiled -->

<!-- owed/release-readiness/t1/11: unfiled -->

<!-- owed/release-readiness/t1/12: unfiled -->

<!-- owed/release-readiness/t1/13: unfiled -->

<!-- owed/release-readiness/t1/14: unfiled -->

<!-- owed/release-readiness/t1/15: unfiled -->

<!-- owed/release-readiness/t1/16: unfiled -->

<!-- owed/release-readiness/t1/17: unfiled -->

<!-- owed/release-readiness/t1/18: unfiled -->

<!-- owed/release-readiness/t1/19: unfiled -->

<!-- owed/release-readiness/t1/20: unfiled -->

<!-- tracker:index:end -->
