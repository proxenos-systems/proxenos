# owed/release-readiness/t1 — owed items

> **Phase:** Open

<!-- tracker:index:begin -->

**[01](./01-w3-validation-does-not-exercise-record-a.md)** W3's validation does not exercise record (a) under the new uuids — Owed · deferred-refinement · second-opinion.

**[02](./02-mjolnir-seat-runner-after-task-stop.md)** Does mjolnir's seat runner survive the task stop? — Fixed · design-input · second-opinion. Fixed: PR #785 (2026-10-29) — measured (dates PDT) on mjolnir's live seat on the operator's words (`../../results/transcripts/T1-02/`, 2026-10-30 UTC): the runner SURVIVES `Stop-ScheduledTask` (only the task's conhost ends; the runner, its cmd and proxd live on, so the seat never left the mesh), and a `Start-ScheduledTask` while that chain lives adds a second runner, which retried proxd every 10 s, exit 1; in the seat's `seat-starts.log` each earlier kill of its proxd is followed by one relaunch 10 s later and nothing more (runner attribution inferred from the offset), and in the 3 such kills with the state lock free whose proxd.log was read, no proxd started from it (with the lock held the record cannot tell), mechanism unverified; so the M8.5 statement that an ABORT after step 3 leaves the seat down stands on those 3 kills (a dated note at its ABORT clause and at its step 1; the correction first proposed in this PR was withdrawn before merge), and the re-root runbook's §3 row (UNMEASURED replaced), §8 steps 2 and 4 and the PRD's W3 line end the runner explicitly BEFORE proxd rather than rely on that unverified failure, and confirm ONE runner with ONE proxd after the start; future/0255 gains a dated note; every prose-sweep hit is classified in the transcript README, M8.4's "one runner" as not determined; deviations: the two-runner cleanup ran on the operator's own words with the kickoff's final task start dropped (the task was already Running under the second runner), the second runner's exit-1 cause (presumably the held `daemon.lock`) was not read, two reads failed and are disclosed as instrument failures (a `ReadLines` pass on the open proxd.log, and `c-04`'s truncation dropping short lines), and saga's runner, the same shape, is still unmeasured (W2 stops it with its own `stop-seat.ps1`); no pin: this is a manual procedure, and the measurement is its evidence.

**[03](./03-the-loopback-rehearsals-step-8a-predates-r4b.md)** The loopback rehearsal's step 8a still expects the old root's voucher to be admitted — Owed · defect · medium · later-phase.

**[04](./04-the-saga-placeholder-check-reads-0-on-a-wrong-path.md)** The W2 saga placeholder check reads its pass value on a wrong path — Owed · defect · low · later-phase.

**[05](./05-the-certs-only-fallback-would-carry-revoked-uuids.md)** The §14 certs-only fallback would carry revoked uuids if the installed snapshot listed any — Owed · defect · low · later-phase.

**[06](./06-the-relay-swaps-config-paths-are-unverified.md)** The relay swap's config paths are unverified — Owed · defect · medium · later-phase.

**[07](./07-820s-last-review-round-minors.md)** #820's last review rounds: minors in the re-root runbook, the rehearsal and the T1-03 record — Owed · defect · low · second-opinion.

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
