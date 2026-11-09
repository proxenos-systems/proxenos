# owed/release-readiness/t1 — owed items

> **Phase:** Open

<!-- tracker:index:begin -->

**[01](./01-w3-validation-does-not-exercise-record-a.md)** W3's validation does not exercise record (a) under the new uuids — Owed · deferred-refinement · second-opinion.

**[02](./02-mjolnir-seat-runner-after-task-stop.md)** Does mjolnir's seat runner survive the task stop? — Fixed · design-input · second-opinion. Fixed: PR #785 (2026-10-29) — measured (dates PDT) on mjolnir's live seat on the operator's words (`../../results/transcripts/T1-02/`, 2026-10-30 UTC): the runner SURVIVES `Stop-ScheduledTask` (only the task's conhost ends; the runner, its cmd and proxd live on, so the seat never left the mesh), and a `Start-ScheduledTask` while that chain lives adds a second runner, which retried proxd every 10 s, exit 1; in the seat's `seat-starts.log` each earlier kill of its proxd is followed by one relaunch 10 s later and nothing more (runner attribution inferred from the offset), and in the 3 such kills with the state lock free whose proxd.log was read, no proxd started from it (with the lock held the record cannot tell), mechanism unverified; so the M8.5 statement that an ABORT after step 3 leaves the seat down stands on those 3 kills (a dated note at its ABORT clause and at its step 1; the correction first proposed in this PR was withdrawn before merge), and the re-root runbook's §3 row (UNMEASURED replaced), §8 steps 2 and 4 and the PRD's W3 line end the runner explicitly BEFORE proxd rather than rely on that unverified failure, and confirm ONE runner with ONE proxd after the start; future/0255 gains a dated note; every prose-sweep hit is classified in the transcript README, M8.4's "one runner" as not determined; deviations: the two-runner cleanup ran on the operator's own words with the kickoff's final task start dropped (the task was already Running under the second runner), the second runner's exit-1 cause (presumably the held `daemon.lock`) was not read, two reads failed and are disclosed as instrument failures (a `ReadLines` pass on the open proxd.log, and `c-04`'s truncation dropping short lines), and saga's runner, the same shape, is still unmeasured (W2 stops it with its own `stop-seat.ps1`); no pin: this is a manual procedure, and the measurement is its evidence.

**[03](./03-the-loopback-rehearsals-step-8a-predates-r4b.md)** The loopback rehearsal's step 8a still expects the old root's voucher to be admitted — Owed · defect · medium · later-phase.

**[04](./04-the-saga-placeholder-check-reads-0-on-a-wrong-path.md)** The W2 saga placeholder check reads its pass value on a wrong path — Owed · defect · low · later-phase.

**[05](./05-the-certs-only-fallback-would-carry-revoked-uuids.md)** The §14 certs-only fallback would carry revoked uuids if the installed snapshot listed any — Owed · defect · low · later-phase.

**[06](./06-the-relay-swaps-config-paths-are-unverified.md)** The relay swap's config paths are unverified — Owed · defect · medium · later-phase.

**[07](./07-820s-last-review-round-minors.md)** #820's last review rounds: minors in the re-root runbook, the rehearsal and the T1-03 record — Fixed · defect · low · second-opinion. Fixed: PR #830 (2026-11-09) — per finding, on the operator's ruling rr-t1-07-1 (plan, texts approved verbatim, item 8's citation, the hand harness as the rig proof): **1–3** (2694091c) the PRD's W3 paragraph and runbook §8 step 3 state the pre-R4b measurements apart, in future/0215's scope (R4's rehearsal) with no run count: 8a (service unreachable) admitted in the old root's slot, 8b (new root comp'd, service reachable) admitted in the new root's slot as an outcome that raced the boot refresh, not a rule, and R4b's repro (a directly installed new-root voucher did not move an admitted seat within 20 s); deviation from the candidate: no "one run" (0215 gives no count), 8b's comp'd condition kept, and the slower-refresh case stated as not measured; no pin (prose, checked against future/0215 :31-41 and d60c12e6's body). **4** (d29dd886) §3.6's chain renames an earlier paths record as its first link, reads into `.new`, requires exactly two lines, only then gives the record its name, and otherwise prints `REFUSED: stop and ask` and fails; deviation: beyond the candidate's echo and rename, the `.new` file and the count link, after the arbiter's check showed the candidate still left a 0-, 1- or 3-line record; proof: the block extracted verbatim, bash and zsh, a stale record planted, refused with no record on a bad or empty C, a failed ssh, and zero, one or three lines, the stale record kept only on a failed rename (REFUSED), against the e6424210 text, which printed no refusal in any case and left the stale, 0-, 1- or 3-line record (`../../results/transcripts/T1-07/` s36-fixed.out and s36-control-e6424210.out). **5** (650161f2) the rig resolves A's voucher once, before 8a, from 8a's glob, refused unless exactly one non-empty file; proof (`../../results/transcripts/T1-07/`): a harness running the rig's own lines, green on the fix (9/9, rig-fixed.out), red with the old lines restored (none, two and one empty voucher no longer refused, rig-splice-5.out). **6** (650161f2) `not_same_file` requires a readable reference; proof: red with the old one-liner restored (a missing reference passes, target present or absent, rig-splice-6.out). **7** (d29dd886, 650161f2) §15 step 8 and the rig's header name 8b's cache check. **8** (#830) the T1-03 record cites the coordinator's lock grants (16:22–17:30 and 16:10–16:40 PST on 2026-11-06), recorded in its session ledger, not in the repository. **9** (d29dd886) §10's EXPECT names a cause per empty value; an empty E2 means §7's record is missing or empty. **10** (d29dd886) §10's checked note gives the E2 stand-in rounds their own dated sentence, with the zsh control result (the unguarded block installed the new root and failed the snapshot install; bash stopped at scp) and round 12's `allow-dev-software` substitution. The full rehearsal at 650161f2 (tree 826593f9) passed on mac-dev under the coordinator's lock grant, 2026-11-09 13:45 PST, steps 1–11, 39 OK lines.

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
