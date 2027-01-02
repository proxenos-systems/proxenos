# owed/release-readiness/t9 — owed items

> **Phase:** Open

<!-- tracker:index:begin -->

**[01](./01-ci-guest-determinism-check.md)** A CI check that builds the Firecracker guest twice and compares — Fixed · hardening · cost. Fixed: PR #1136 (2026-12-27) — shipped scripts/rebuild-guest-image.sh::expect; deviation the second build runs at each tag and each Monday and not on main's own builds, so a Firecracker guest that stops being reproducible on main shows at the next tag and not at the commit that caused it, a failure prints the two hashes and not the files that differ, and no tag has run it yet; pin scripts/test-guest-release.sh::another-hash; run 20261228-062310Z-89615-000000 MET 176/1; applies when a release is tagged, or the weekly run finds a published release

**[02](./02-avf-guest-cold-build-variance.md)** The macOS AVF guest differs between two cold builds — Fixed · defect · low · later-phase. Fixed: PR #990 (2026-12-21) — shipped assets/macos-guest/Containerfile::SOURCE_DATE_EPOCH; deviation `/etc/machine-id` is removed, where the item says emptied, and a build on a Mac still differs from CI's in the entrypoint; pin none two cold builds of a guest are no test's work, a CI job compares them on a dispatch; run none; applies when CI builds the macOS guest twice from one commit while the package mirror holds the same versions

**[03](./03-guest-images-differ-across-hosts.md)** The Linux-built guests differ between an Odin build and a CI build of one commit — Owed · limitation · later-phase.

**[04](./04-cited-test-run-records-have-no-durable-home.md)** cited test-run records have no durable home — Fixed · hardening · cost. Fixed: PR #799 (2026-11-03) — a record carries each cited run's verdict object at `<scope>/transcripts/<record>/evidence/verdicts.jsonl`, written by `evidence.mjs verdicts` from the store (`show`) or a copied run directory (`meta`), local paths shortened and refused if left, nothing written on a missing id; `validate` refuses a record registered after the change without a complete, well-formed file; deviation: the 53 earlier records are a frozen, scope-keyed exemption (a verdicts file they carry is checked line by line), 216 of their 594 cited ids salvaged by the operator's ruling and 378 lost, and trailer-cited runs are `owed/release-readiness/t9/29`; pinned by the evidence self-test's verdicts cases, twenty splices VIOLATED and the control MET at `c4de30de` (each red's failing line in `transcripts/T9v/splices/BATCH.md`) (release-readiness README, T9v's close text).

**[05](./05-windows-binaries-are-unsigned.md)** Windows binaries are unsigned, and Defender flags the helper — Owed · hardening · later-phase.

**[06](./06-fleet-lock-releases-while-the-wrapped-commands-descendants-run.md)** fleet-lock releases while the wrapped command's descendants run — Fixed · defect · low · second-opinion. Fixed: 86ee731f, 1431204e, 2f66fafd, dabb7c2c (2026-10-21) — `fleet-lock.sh` launches the wrapped command under `set -m` (its own process group, SIGINT no longer ignored), sends INT/TERM/HUP to the whole group and holds the lock until the group is empty, after a normal exit too, and a live group keeps a SIGKILLed wrapper's lock from going stale; deviation: the group route the item named as the design question, taken after measuring its job-control cost on both bashes (output to the pty unaffected; a wrapped command that prompts on the terminal stops), with no KILL escalation and no timeout (a stopped group is sent SIGCONT after the signal), and Ctrl-C, which this item called unaffected, found broken and fixed by the same change; pinned by self-test rows 9a–9f, each red under a splice in a fresh temp dir (the signal sent to the child only: 9a 9b 9c; no `set -m`: 9a 9b 9c 9d 9f; the stale check ignoring the group: 9d; no wait after a normal exit: 9f; the pre-fix script with the rows grafted in: 9a 9b 9c 9d 9f), by the adversarial read's rows (no SIGCONT to the group: 9g; no `set +e` on the signal path: 9h; messages not best-effort: 9i), and by the PR review's (zombies counted as members: 9j; the release's redirect order: 9k; a fixed `--help` range: 10), 40/40 on macOS and odin; residuals: a process that leaves the group (`setsid`, nextest's per-test groups, which nextest stops itself) is not waited for; a wrapped command that prompts on the terminal stops, and the run waits silently until a signal, which the wrapper CONT-backs (owed t9/09); and a SIGKILL to the caller's group kills only the wrapper; the work keeps the lock until it ends (both kept by the operator's ruling of 2026-10-21 on the PR review).

**[07](./07-a-cancelled-remote-gate-keeps-the-fleet-lock-on-the-box.md)** a cancelled remote gate keeps the fleet lock on the box — Fixed · defect · medium · cost. Fixed: 86ee731f, 71a5a9ba, 1431204e, 2f66fafd, dabb7c2c (2026-10-21) — traced on odin first (the box's wrapper DID get SIGHUP when the Mac's ssh exited, forwarded it to its direct child only, and that bash deferred it behind its foreground command, so the wrapper blocked holding the lock: t9/06's cause), then fixed by t9/06's group lifetime in `fleet-lock.sh` plus `remote-gate` running ssh in the background and forwarding INT/TERM/HUP to it while ssh is still in the job table (a signal to remote-gate itself had been deferred until ssh exited), a cancel exiting 130 as before when ssh ended on a signal (a gate that had already finished keeps its own status), and the busy message naming the holder, how to check it on the box, and that a vanished client holds until its command ends; deviation: a client that dies without exiting (SIGKILLed, a laptop asleep, a VPN gone) still holds the box's lock until its gate ends — the trace saw no hangup for 95 s and 240 s after a kill -9 — owed to t9/08's lease by the operator's ruling of 2026-10-21 (no lease in this fix); pinned by `test-remote-gate.sh`'s cancel row (TERM to remote-gate: the box's work stopped, its lock released, and remote-gate itself exiting within 10 s with 130; red with remote-gate's foreground ssh spliced back in, re-run against this row, and red without the 130 mapping, each in a fresh temp dir) and fleet-lock self-test 9b (a HUP to the wrapper over a trapping, deferring child; red with the signal sent to the child only, and red on the pre-fix script) and 9h (a failed write on the signal path, as to a hung-up terminal, must not release early; red without `set +e` there), green on macOS and odin, and the trace re-run live on odin with the fixed script (TERM and ^C: no lock and no stub within 6 s).

**[08](./08-a-remote-gate-whose-client-dies-keeps-the-box-lock.md)** a remote gate whose client dies without exiting keeps the box's lock until its gate ends — Owed · defect · medium · fix-optimization.

**[09](./09-a-prompt-in-a-wrapped-command-stops-it.md)** a terminal prompt inside a fleet-locked command stops it until a signal — Owed · limitation · fix-optimization.

**[10](./10-cargo-lock-alignment-is-refused-not-automated.md)** a url/IDNA bump in one Cargo.lock is refused, not carried to the other locks — Owed · deferred-feature · cost.

**[11](./11-cargo-min-publish-age-at-the-1-100-toolchain-bump.md)** set Cargo's `global-min-publish-age` at the 1.100 toolchain bump — Owed · hardening · later-phase.

**[12](./12-no-age-check-on-new-action-shas-or-image-digests.md)** no age check on a newly pinned action SHA or image digest — Owed · hardening · cost.

**[13](./13-dependabot-cooldown-with-version-updates.md)** add Dependabot `cooldown` if version updates are ever turned on — Owed · deferred-refinement · later-phase.

**[14](./14-no-age-gate-on-in-sandbox-harness-installs.md)** no minimum package age on installs a harness makes inside its sandbox — Owed · design-input · later-phase.

**[15](./15-no-ci-age-check-on-human-bun-lock-edits.md)** no CI age check on a bun.lock change a person makes — Fixed · hardening · later-phase. Fixed: PR #950 (2026-12-16) — shipped: `scripts/check-bun-lock-age.sh`, run by CI's `app` job on every PR before the install (705c3ba6, 5d222b8b): `bun-lock-age.ts` over a person's `app/bun.lock` change against the base lock (new releases at least 3 days old; each changed entry's dependency lists and integrity equal to the registry's), exempting exactly the targets of `bun audit fix --dry-run --json` over the BASE lock, with the verify job's guards (a plan was given; the copy was not written and gained no `node_modules`); deviation: no exceptions file (the operator's pick, rr-bun-lock-age-1), so a fix bun does not pick itself still waits 3 days; pins, `autofix-table`'s pr-gate rows, one cited batch at a3c895aa, each run printing all 61 rows; panoptest grades these verdicts weak (exit code only), so each run's PASS and FAIL counts are the evidence: splice S8 (`d958a8fa89f7d6ea`), no targets: `20261216-082725Z-51787-000000` VIOLATED, 60 PASS, 1 FAIL (b_target); S9 (`0f8f5fdd23fcae15`), the dry run over the PR's lock: `20261216-082729Z-53028-000000` VIOLATED, 59 PASS, 2 FAIL (b_over_base; b_plan_writes, because the splice puts the copy back and so undoes that row's write); S10 (`8b4faff28abd05f8`), no plan guard: `20261216-082732Z-54304-000000` VIOLATED, 60 PASS, 1 FAIL (b_no_plan); S11 (`3f1b12860557ab34`), no write guard: `20261216-082736Z-55569-000000` VIOLATED, 59 PASS, 2 FAIL (b_plan_writes, b_plan_installs); S1 (`220479a2df415b4a`), no node_modules check: `20261216-082739Z-56975-000000` VIOLATED, 60 PASS, 1 FAIL (b_plan_installs); S2 (`0359cedbee930825`), a missing base file not refused: `20261216-082743Z-58271-000000` VIOLATED, 58 PASS, 3 FAIL (the three b_no_base_* rows); control `20261216-082747Z-59528-000000` MET, 61 PASS, 0 FAIL

**[16](./16-cargo-age-exceptions-are-self-service.md)** a Cargo age exception is not checked against advisory-db — Owed · hardening · later-phase.

**[17](./17-bun-lock-ranges-and-platform-fields-are-not-verified.md)** the bun fix's in-range choice, placement and platform fields are not verified — Owed · hardening · second-opinion.

**[18](./18-a-main-ref-job-running-package-code-can-poison-main-scope-caches.md)** a main-ref job that runs package code can poison main-scope Actions caches — Fixed · hardening · later-phase. Fixed: PR #1002 (2026-12-21) — merged 4aab038d; no job in `release.yml` restores a cache; `ci.yml`'s attested bundle jobs are owed t9/155; pin none a workflow setting, and the operator chose no automatic check for it (rr-release-wiring-no-check-1); run none. The text is under "Shipped" below.

**[19](./19-the-hcs-helper-service-folder-sits-under-a-user-modifiable-parent.md)** the HCS helper service's folder sits under a user-modifiable parent — Owed · hardening · low · later-phase.

**[20](./20-install-service-registers-the-helper-wherever-its-exe-sits.md)** `install-service` registers the HCS helper wherever its exe sits — Fixed · hardening · medium · later-phase. Fixed: PR #1010 (2026-12-22) — shipped crates/proxenos-hcs-helper/src/service.rs::place_helper; deviation the copy goes to Program Files and not ProgramData, where ordinary users may create folders, no access list is set or read because the new folder and the new copy take what Program Files hands down, the guard of fix 2 was not built and the folder that install-service is run from is still unchecked (owed t9/156), an install folder that is already there is refused and an administrator deletes it by hand before each later install, an older install keeps its old path until it is installed again, and the pin runs without admin rights in a test folder, so the real install is shown only by the elevated test, run once by hand; pin proxenos-hcs-helper::the_service_runs_a_new_copy_in_a_new_folder; run 20261222-082313Z-30848-000000 MET 0/1; applies when an administrator runs install-service on Windows

**[21](./21-a-plumbing-rewrite-skips-commit-signing-and-the-commit-msg-hook.md)** a plumbing rewrite skips commit signing and the commit-msg hook — Owed · hardening · later-phase.

**[22](./22-a-branch-cut-before-c7acab73-cannot-take-main-by-merge.md)** a branch cut before `c7acab73` cannot take main by merge — Owed · hardening · later-phase.

**[23](./23-the-ios-bounded-egress-check-never-runs-in-ci-on-the-real-tree.md)** the iOS bounded-egress check never runs in CI on the real tree — Fixed · hardening · cost. Fixed: PR #775 (2026-10-29) — CI's `agent-hooks` job runs `ios/tools/assert-bounded-egress.sh` on the real tree, against the event's own base, as its last step (`.github/workflows/ci.yml`); the deviations and the pins stand under "Close text" below

**[24](./24-can-a-ruleset-path-rule-carry-the-signing-file-approvals.md)** can a ruleset path rule carry the signing-file approvals? — Owed · hardening · cost.

**[25](./25-the-box-side-splice-staging-is-a-pointer-not-a-procedure.md)** the box-side splice staging for odin and mjolnir is a pointer, not a procedure — Owed · hardening · fix-optimization.

**[26](./26-the-updater-upgrade-has-not-run-a-real-update.md)** the upgraded updater has not run a real update — Owed · hardening · cost.

**[27](./27-tauri-builds-version-check-compares-nothing-without-npm.md)** `tauri build`'s version check compares nothing without npm, so CI can't see a mismatch — Owed · hardening · fix-optimization.

**[28](./28-the-windows-family-tripwire-checks-two-crates-by-0-minor.md)** the windows-family tripwire checks only two crates, and only by 0.MINOR — Owed · hardening · fix-optimization.

**[29](./29-a-re-verified-splice-trailers-run-has-no-durable-verdict.md)** a `Re-verified:` splice trailer's run has no durable verdict — Owed · hardening · later-phase.

**[30](./30-rustsec-2026-0387-is-ignored-until-ssh-key-0-7.md)** RUSTSEC-2026-0387 is an accepted ignore until the move to ssh-key 0.7 — Fixed · limitation · later-phase. Fixed: 3c00fd47 (2026-12-28) — `ssh-key` 0.7.1 is on the 0.14 curve crates, so `crypto-bigint` 0.5.5 has left the root lock and the broker's fuzz lock. The ignore, the route guard in the root `deny.toml` and the five bans in `ee/deny.toml` went in the same pull request, and the row in the advisory table says so. No test pins it: the scheduled check reports the advisory again if the old release comes back. RUSTSEC-2023-0071 (`rsa`) went with it. The text below is as it was filed.

**[31](./31-the-artifact-actions-still-target-node-20.md)** the artifact actions still target Node 20 — Fixed · hardening · later-phase. Fixed: PR #945 (2026-12-15) — shipped .github/workflows/ci.yml::upload-artifact; deviation `release.yml` has not run with these pins, and the first release tag will be its first run of them, and `fuzz-explore.yml`'s upload step has run with them but has had nothing to upload; pin none a version pin in a workflow file, which no test in the repository can run; run none; applies when always

**[32](./32-splice-batches-as-one-multi-patch-file.md)** splice batches as one multi-patch file per batch — Owed · design-input · cost.

**[33](./33-a-long-lived-integration-branch-takes-main-weekly.md)** a long-lived integration branch takes main weekly — Fixed · hardening · cost. Fixed: 39b2deeae02ec6833f45e5a7c6a2cb9ddd5ea022 (2026-11-09) — `docs/parallel-batch-protocol.md` §"A long-lived integration branch takes main weekly": such a branch takes main at least once a week, and sooner when main merges build, release or lockfile inputs, by merge commit. Deviation: the kickoff's "at most weekly" became "at least once a week", to follow the operator's 2026-11-06 decision that a week is the longest delay; the operator approved the wording on 2026-11-09. No pin: a prose process rule has nothing executable to splice, and there is no reminder workflow, by the operator's decision.

**[34](./34-a-swift-test-has-no-discriminate-suite-so-a-pin-cannot-cite-a-run-id.md)** a Swift test has no discriminate suite, so its pin cannot cite a run id — Fixed · hardening · cost. Fixed: PR #851 (2026-11-14) and PR #942 (2026-12-15) — shipped: #851 the `discriminate-ios` suite (`scripts/discriminate-ios.sh`, one `-only-testing:` identifier through `simulator-tests.sh`) and its table `discriminate-ios-table`; #942 its verdict's counts through panoptest's `declared` parser (e4a33136); deviation: an instrument fault exits 3 with no counts, which panoptest reads as `instrument_error`, instead of the candidate fix's self-kill; pins, one cited batch at b78287ca with its predictions frozen first: `ProxenosRootTests/PeriodTextTests/aPaidOfferGetsNoLineSoItIsNeverCalledFree()` under a splice that drops `PeriodText.introLine`'s free-trial guard, `20261215-103117Z-28820-000000` MET 1 run, 1 failed, and its control `20261215-103152Z-31078-000000` VIOLATED 1 run, 0 failed; the whole run `ios-simulator` `20261215-103226Z-32951-000000` MET 248 run, 0 failed

**[35](./35-compose-request-does-not-refuse-a-revoked-existing-uuid.md)** `compose-request` does not refuse an `--existing` uuid the installed snapshot lists as revoked — Fixed · hardening · later-phase. Fixed: 54868807e4f986374f0d63d395cffde705b7f64d (2026-12-30) — shipped spikes/iroh-mesh/src/ceremony.rs::resolve_existing; deviation none; pin spikes/iroh-mesh/tests/compose_mint.rs::an_existing_member_that_was_revoked_refuses_and_writes_no_request; run 20261231-084015Z-93977-000000 MET 1/2; applies when the installed snapshot carries a revocation list

**[36](./36-ci-installs-bun-with-no-integrity-check.md)** release and CI builds install bun with no integrity check — Fixed · defect · medium · cost. Fixed: PR #1002 (2026-12-21) — merged 4aab038d; every bun install in the workflows, the disk-image script and the CI container is checked against `.bun-version.sha256` before it is unzipped; pinned by `scripts/test-install-bun.sh`, proved to discriminate at 52a81f01 (`20261222-060909Z-17765-000000` and `20261222-060910Z-18196-000000` MET, control `20261222-060907Z-17377-000000` VIOLATED). The text is under "Shipped" below.

**[37](./37-timing-tests-fail-under-host-load.md)** eight timing-bound tests fail on a busy host, three of them with no cause established — Owed · defect · low · cost.

**[38](./38-windows-ci-runner-temp-dirs-grow-without-bound.md)** the Windows CI runner's temp folder grows without bound — Owed · defect · medium · cost.

**[39](./39-a-new-members-endpoint-and-key-lines-two-line-limit-is-unpinned.md)** a two-or-more-line limit on a new member's endpoint and key lines is unpinned — Fixed · limitation · later-phase. Fixed: PR #992 (2026-12-21) — shipped ios/ProxenosRoot/ProxenosRootTests/MembershipRowSnapshots.swift::eachNewMemberLineWrapsRatherThanCuts; deviation no refactor of the new-member row, because an existing check already fails for a two-line limit on either line, and only this test's comment changed (rr-ios-tests-1); pin ios/ProxenosRoot/ProxenosRootTests/ApprovalScreenGlyphs.swift::noRowShowsAGlyphItsValueDoesNotHold; run 20261222-023542Z-70788-000000 MET 0/1; applies when a line is cut at a width and text size the check draws (320 and 393 pt, at the default, accessibility1 and accessibility5 sizes)

**[40](./40-sandbox-e2e-leaves-proxd-running-after-a-panic.md)** `sandbox_e2e` leaves its proxd running when the test panics — Fixed · defect · low · cost. Fixed: PR #994 (2026-12-21) — shipped crates/proxenos-daemon/tests/integration/isolated.rs::ReapOnDrop; deviation the pin drives the guard with a sleep child, and that each file uses the guard was shown by single uncited runs, not by a standing test; pin crates/proxenos-daemon/tests/integration/rig_discovery.rs::a_panicking_body_leaves_no_live_child; run 20261222-025058Z-96028-000000 MET 0/1; applies when always

**[41](./41-the-approval-screens-petname-field-is-outside-the-screen-wide-glyph-check.md)** the approval screen's petname field is outside the screen-wide glyph check — Fixed · limitation · cost. Fixed: PR #958 (2026-12-16) — shipped: the review repeats the name whole, as "Local name: …", under its one-line field, inside the screen-wide glyph check; deviation: the fixture holds the 64-byte name in the field, which import fills from the proposal, not in a request; the field itself stays one line (rr-petname-field-1); pin, record T9f, at 72d953ea: splice d (`1c94440e64e07315`), the repeated name limited to one line: `20261217-050246Z-84491-000000` MET, 1 run / 1 failed; control `20261217-045556Z-51460-000000` VIOLATED, 1 run / 1 passed

**[42](./42-the-approval-screens-wrapping-of-long-words-and-addresses.md)** the approval screen's wrapping of long words and addresses — Owed · limitation · cost.

**[43](./43-the-relay-coordinator-endpoint-handshakes-before-it-refuses-a-stranger.md)** the relay's coordinator endpoint completes a stranger's handshake before it refuses it — Accepted · hardening · later-phase. Accepted: "The close" below, with its bounds — the operator's decision, 2026-12-22 (rr-t9-43-coordinator-cap-1): the coordinator's cap stays off, and the protection is that a hosted box's firewall keeps the coordinator's port closed

**[44](./44-the-script-judged-discriminate-suites-record-no-counts-in-the-verdict.md)** the script-judged discriminate suites record no counts in the verdict — Fixed · hardening · cost. Fixed: PR #942 (2026-12-15) — shipped: `scripts/discriminate-{doc,shim,vitest,ios}.sh` write `{"run": N, "failed": M}` to panoptest's `declared` parser (`expect = "fail"`), and `discriminate-doc.sh` and `discriminate-shim.sh` refuse a selected ignored test as an instrument fault (e4a33136); deviation: an instrument fault now exits 3 with no counts instead of killing itself, a direct call exits as a test runner does (0 no failure, 1 a failure), and the vitest and ios table suites keep their own self-kill when their interpreter is missing; pins, one cited batch at b78287ca with its predictions frozen first: discriminate-doc `20261215-103022Z-24849-000000` MET 1 run, 1 failed (a splice that makes `CapabilityCheckPass`'s fields public) and its control `20261215-103036Z-25793-000000` VIOLATED 1 run, 0 failed; discriminate-ios `20261215-103117Z-28820-000000` MET 1 run, 1 failed and its control `20261215-103152Z-31078-000000` VIOLATED 1 run, 0 failed, each verdict's counts equal to the script's `selected N, failed M` line; an ignored doctest `20261215-103036Z-26010-000000` instrument_error (unparseable output, no counts); the tables `discriminate-doc-table` `20261215-102822Z-45893-000000` and `discriminate-ios-table` `20261215-102825Z-47123-000000` MET

**[45](./45-the-evidence-check-cannot-see-a-proof-a-later-change-voids.md)** The evidence check cannot see a proof a later change voids — Owed · hardening · cost.

**[46](./46-store-close-may-return-with-its-files-still-open-on-windows.md)** `Store::close` can return on Windows with its SQLite files still open — Owed · limitation · cost.

**[47](./47-a-busy-slot-s-reclaim-has-no-bound.md)** A busy slot's reclaim has no bound — Fixed · hardening · later-phase. Fixed: PR #867, 312283db (2026-11-17) — candidate (b): a prune tick that finds a slot due for reclaim but its decision lock busy marks it prune-pending, every new intake on a marked slot (a member's publish and the door's) refuses as detached BEFORE it takes the decision lock, and the next tick takes the lock and reclaims it; a tick that finds the slot no longer due clears the mark; the intake reads the mark only while the slot is still due (da8d66c7), so a mark that a fill or a renewed horizon left behind refuses nothing; the bound is two ticks, provisional pending the review rounds; deviations: the mark is read outside the registry lock as a hint, and the detach is still decided under the lock; each intake's read of the mark has its own pin and splice, and the intake reads the mark as void while the slot has a live connection, as prune does (cf03ef99, #867's first review round); the two-tick bound holds when each decision in flight ends within a tick (the mark stops new intakes only). Proved to discriminate by the T9d batch at 65246aa3: the door's (slots.rs:417) by `a_slot_held_busy_at_every_tick_is_reclaimed_within_two_ticks` (S16, `door_offer` ignores the mark: `20261201-015913Z-60950-000000` MET at its predicted line), the publish path's (slots.rs:379) by `a_slot_held_busy_by_publishes_is_reclaimed_within_two_ticks` (S16p: `20261201-015921Z-61169-000000` MET at its predicted line), the still-due read by `a_mark_left_by_a_tick_during_a_fill_refuses_nothing_after_it` (S23: `20261201-020456Z-68806-000000` MET at its predicted line), and the live-connection read by `a_mark_on_a_slot_with_a_live_connection_refuses_nothing` (S26: `20261201-020507Z-69037-000000` MET at its predicted line); the agora control `20261201-015505Z-55858-000000` VIOLATED; release-readiness README, T9d's close text.

**[48](./48-a-request-with-a-capability-key-the-certificate-shim-refuses-is-approved-then-fails-at-sign.md)** a request with a capability key the certificate shim refuses is approved, then fails at sign — Owed · hardening · cost.

**[49](./49-relay-entries-reach-the-approval-screen-unchecked.md)** look-alike and invisible characters in a relay entry reach the approval screen and are signed — Fixed · defect · medium · second-opinion. Fixed: #862 (0e2417a3, f0c473f5, 257218d8, 64c0c14c, 16fdae4b, 0dd2eb22, 92b76ea0, 5ee19801; the review round's c45fa904, 1f237c5d, 84cb419e, d8a93fc2, ad57763d; the second cross-model round's c93375a5, a2637c29, 99a309cc; the third's b57e4828, 73ac0788; the fourth's 0e505f42; the certified review's 5179f63b, 44c4669f; the delta review's 461e1606) (2026-11-17) — one relay set rule, `proxenos_mesh_cert::relay_set_input_errors`, now runs at all four doors: mint (both builders), the phone's request decode through the certificate shim, the desktop app's composer and the spike's composer. Each entry passes the input rule (`relay_entry_input_error`): the address must already be in the URL parser's canonical spelling and its host a DNS name (within DNS's length limits, no label starting or ending with a hyphen) or an IPv4 address, and the name and a present region must match the grant-id grammar; across the set, names and parsed addresses are unique. Each door names a refused entry by its own position, and no refusal shows an invisible or non-ASCII character from the entry. Verification of signed snapshots is unchanged. The pins were proved to discriminate in frozen batches (the first proof round at 92b76ea0 and 5ee19801; the review round's batches A to D; the second cross-model round's batches G to I; the third's J1 and the fourth's K1, re-run with the shim's arm and the preview slot's pin through panoptest's `discriminate-vitest` and `discriminate-shim` at 44c4669f, the frontend arms again through the fixed suite at 461e1606), each a panoptest run beside a VIOLATED panoptest control (the earlier vitest and plain cargo checks, superseded, are not counted); the run ids are in the README's T13r close text. ASCII look-alikes still pass (below).

**[50](./50-the-approval-screens-information-density.md)** the approval screen's information density — Fixed · deferred-feature · later-phase. Fixed: PR #958 (2026-12-16) — shipped: each change is a short line that still names the fact approved, with its full explanation and whole values on a detail screen one tap away, and an icon guide drawn from the same list the rows use; deviation: the phone has no request-building steps yet, so owed/release-readiness/t14/02 carries the shared icons to the first one; pins, record T9f, at 72d953ea, each a `discriminate-ios` run: splice a (`ba0f0b4e1c7207f7`), the disclosed text's typesetting language dropped: `20261217-045633Z-52538-000000` MET, 1 run / 1 failed; splice b (`dc1855a596c0a732`), a row's title limited to one line: `20261217-045710Z-53548-000000` MET, 1 run / 1 failed; splice c (`84df572b6eeafa24`), a localizable literal in the short text: `20261217-045824Z-55540-000000` MET, 1 run / 1 failed; splice e (`63fd3c58f270c7d1`), one in the disclosed text: `20261217-050628Z-14405-000000` MET, 1 run / 1 failed; controls `20261217-045556Z-51460-000000` and `20261217-045750Z-54776-000000`, each VIOLATED, 1 run / 1 passed

**[51](./51-a-re-add-in-a-later-request-is-not-flagged.md)** a removed member's endpoint re-added in a later request is not flagged — Fixed · hardening · cost. Fixed: PR #1120 (2026-12-27) — shipped ios/ProxenosRoot/ProxenosRoot/MembershipDiff.swift::lastHolders; deviation wider than the item (one history of every endpoint and key that a member gives up, by a change too, read in both roles), and it cannot name what was given up before the history starts, nor say that an older holder in the other role may be missing when only one is on record; pin ios/ProxenosRoot/ProxenosRootTests/RemovedMemberReadd.swift::aMachineRemovedEarlierIsNamed; run 20261228-022740Z-3698-000000 MET 0/1; applies when a request is reviewed on a phone whose record has a key history

**[52](./52-the-review-checker-credits-nothing-when-git-s-hash-width-changes.md)** The PR review's coverage check credits nothing when git's hash width changes between writing and checking — Fixed · defect · moderate · cost. Fixed: PR #861, 10a77610 and 03c3e9b5 (2026-11-17) — `pinned_parts` diffs with `--full-index`, so the parts written and the parts recomputed are byte-identical whatever the object count; a log-only, numbers-only diagnostic printed to stderr right after the credit step: `part NNNN-K: first mismatching line N` for each Read part not covered and `file NNNN: K of P parts never Read` for a file no channel credited whose per-file diff had a Read, and on every run `N Reads of .review-diffs seen (D of P parts), M files credited by them`; deviation: that summary line is not this item's text ("by them", the arbiter's wording, since M counts only the per-file channel; "(D of P parts)" and the counted never-Read line, from #861's first review); pinned by `test_parts_written_at_one_hash_width_credit_when_recomputed_at_another`, the two diagnostic tests and the per-file credit tests, proved to discriminate by the T9c batch at 03c3e9b5 (control MET, S1–S10 each VIOLATED at its predicted failing tests, both frozen copies matched; release-readiness README, T9c's close text); the replay of #859's two runs credits 0 and 0 raw (no retro-certification) and 3 and 4 on the SYNTHESIZED copy; the first live proof, #859's certified `/review` delta, has not run when this closes.

**[53](./53-the-relay-door-s-debug-lines-name-no-source-address-and-have-no-retention.md)** the relay door's debug lines name no source address, and their route, switch and retention are unsettled — Accepted · hardening · later-phase. Accepted: "The close" below — the operator's decision, 2026-12-22 (rr-door-watch-port-1): no door line names a source address and no such logging is built; whoever runs the relay watches the door's port instead, on the screen only (the agora README, "The snapshot door")

**[54](./54-on-a-macos-exfat-mount-without-ownership-the-owner-only-checks-pass-on-every-file.md)** On a macOS exFAT mount without ownership, the owner-only checks pass on every file — Owed · limitation · cost.

**[55](./55-the-reviews-report-step-depends-on-the-default-branchs-checker-and-git-settings.md)** The review's Report step depends on the default branch's checker and git settings, and three log details from #861 are loose — Owed · defect · low · cost.

**[56](./56-the-bounded-egress-guard-reads-a-guarded-path-through-a-symlink.md)** the bounded-egress guard reads a guarded path through a symlink — Fixed · hardening · second-opinion. Fixed: #868 (19ba420b, 4ee79db4, 2fc11131, 67f5ffd8) (2026-11-20) — `ios/tools/assert-bounded-egress.sh` check 3 judges each of the nine signing paths by its tree entry, mode and blob, in the commit (HEAD), the index and the work tree (by lstat, never through a link, the path's own or a leading directory's; the executable bit as git would record it: the owner's, or, where core.fileMode is false, the index entry's regular mode, else 100644), and judges an approved entry's cited commit by its tree entry too: a symlink, a symlinked leading directory in the work tree (named there; in the commit or the index a path below a symlinked directory has no entry, so it reads absent and is refused as a deletion), a mode change, a gitlink or directory, or an unmerged index entry is refused by name, so is a signing path that is not a regular file at the base while any state still holds that entry's mode (a repair to a regular file passes only as a listed transition from the base's blob, held by its commit; a state holding that mode with another blob, a retargeted symlink, is also named as that change where the state's blob is read, and a work-tree symlink's blob is its target text's), and an unapproved blob or a missing entry gets a note naming its state (rr-guard-tree-entry-1; the leading directory, the base's refusal by name and the owner's bit from #868's first review, rr-868-r1-triage-1; the base's repair and core.fileMode from its delta review, rr-arb12-answer-1; the named change from its third review, rr-868-round3-fix-1). Pinned by the harness's M64 to M79 (`ios/tools/test-assert-bounded-egress.sh`): a symlink and a mode change in all three states (M64, M65) and in each state alone (M66 to M71), a cited commit holding the approved blob as a symlink (M72), a gitlink staged over the file (M73), a symlinked leading directory in the work tree alone (M74), a symlink committed at a signing path on the base (M75, which pins the base refusal's name; 3b7c0651's guard refused that tree too, through the work tree's symlink), that base repaired with no transition listed (M76), and that base's symlink retargeted in all three states (M77), in the index alone (M78) and in the work tree alone (M79); and two must-pass cases: that repair listed as an approved transition (P10), and core.fileMode=false with a signing file made executable in the work tree alone (P11). Proved to discriminate through the `bounded-egress-table` panoptest suite (rr-guard-tree-entry-suite-1): `20261118-213011Z-63017-000000` VIOLATED at 33271eb7 plus 19ba420b's harness cases and suite entry, with the guard unchanged, as a patch of sha256 d4d7b517… (the old guard: M64 to M73 MISS, each with the guard exiting 0; the other 77 lines ok; M0 reports all 19 check-3 cases missed), and `20261118-225744Z-62616-000000` MET at 19ba420b (87 ok, M0 all 19); then `20261118-235001Z-50337-000000` VIOLATED at 3b7c0651 plus the harness's M74 and M75, with the guard unchanged (M74 MISS with the guard exiting 0; M75 MISS with the guard exiting 1 for another reason, the work tree's symlink; the other 87 lines ok), and `20261119-002742Z-38469-000000` MET at 4ee79db4 (89 lines ok, M0 all 21); then `20261120-070249Z-98356-000000` VIOLATED at aa02f7c1 plus the harness's P10, P11 and M76 (P10, P11 and M76 MISS, each with the guard exiting 1: P10 and M76 on the base refusal, P11 on the work tree's mode; the other 89 lines ok; M0 all 22), and `20261120-070810Z-86520-000000` MET at the commit candidate, the diff 2fc11131 commits (92 lines ok, M0 all 22); then `20261120-110655Z-54965-000000` VIOLATED at 02ffbc0e plus round 3's harness patch (M77, M78 and M79 MISS, each with the guard exiting 1 without the wanted name; the other 92 lines ok; M0 all 25), and `20261120-111120Z-37236-000000` MET at the commit candidate, the diff 67f5ffd8 commits (95 lines ok, M0 all 25). Read, not pinned: the unmerged-index form of the not-a-regular-file refusal; the base's note printing beside a changed-in note; which executable bit the read takes where core.fileMode is true (the owner's); the stop on a failed core.fileMode read (any `git config` failure but an unset key, which reads as git's default, true); the stated limit (rr-868-r1-triage-1), a hand run on a mount that marks every file executable refusing every signing file, now holds only where core.fileMode is true; and the stop on a failing git in the entry helpers (checked by hand with a stand-in `git` failing only the base's `ls-tree`, then only `ls-files -s`: exit 1 at check 3, no check-3 PASS). The run-1 prediction listed the case lines, not the guard's notes the harness echoes under each MISS, and the new cases print in table order, between M46 and M47. M73's prediction rests on a plain-git measurement in a throwaway scratch repository, and so does the work-tree symlink's blob (git 2.54.0: the blob of the `readlink` text equals the index entry's blob). The core.fileMode=false rule rests on a plain-git measurement too (git 2.54.0, a scratch repository): an indexed 100644 file made executable is added as 100644, a 0644 file over an index 100755 entry as 100755, and a new executable file, or one over an index symlink, as 100644.

**[57](./57-the-url-idna-stack-is-held-equal-only-in-graphs-that-build-proxenos-grants.md)** the url/IDNA stack is held equal only in graphs that build proxenos-grants — Owed · hardening · second-opinion.

**[58](./58-loopback-only-mesh-endpoints-also-bind-ipv6-on-every-interface.md)** loopback-only mesh endpoints also bind IPv6 on every interface — Owed · hardening · later-phase.

**[59](./59-the-relay-door-serves-one-address-family-per-config.md)** the relay door serves one address family per config — Owed · hardening · later-phase.

**[60](./60-the-gate-and-ci-never-build-the-ceremony-spikes-binary-test-modules.md)** the gate and CI never build the ceremony spike's binary test modules — Fixed · hardening · cost. Fixed: #862 (f7576a8d) (2026-11-17) — the spike's pinned test step gains `--bin mesh-root` in `scripts/gate.sh`, in `.github/workflows/ci.yml` and in the `--no-run` copy in `.github/workflows/linux-hosted-cache.yml`, so mesh-root's own test module is built and run in the gate and in CI (rr-862-spike-pins-1). Two firing checks in a scratch copy: a mesh-root test module that does not compile, and a failing mesh-root test, each pass the old step (exit 0) and fail the new one (exit 101). The step's warm time is unchanged (4.1 to 4.2 s on mac-dev); an edit to `mesh_root.rs` adds about 1.6 s.

**[61](./61-a-program-running-as-the-seats-own-user-can-race-the-joins-checks.md)** A program running as the seat's own user can race the join's checks and acts in the state directory — Owed · limitation · cost.

**[62](./62-concurrent-test-processes-can-inherit-a-sibling-s-stdout-pipe.md)** Concurrent test processes can inherit a sibling's stdout pipe end, so nextest flags LEAK on tests that hold nothing — Owed · limitation · cost.

**[63](./63-the-citation-check-does-not-cover-owed-items-or-prds.md)** the tracker's citation check does not cover owed items or PRDs, so line-range citations into the release-readiness README drift silently — Owed · hardening · cost.

**[64](./64-odin-staging-drops-tracked-files-gitignore-re-includes.md)** odin's staging drops the tracked files `.gitignore` re-includes — Owed · defect · moderate · cost.

**[65](./65-a-relay-row-missing-a-key-is-refused-without-its-position.md)** a relay row missing a key is refused without its position — Owed · hardening · cost.

**[66](./66-a-hosted-relay-s-coordinator-holds-state-for-every-stranger-it-refuses.md)** a hosted relay's coordinator holds state for every stranger it refuses — Fixed · hardening · later-phase. Fixed: PR #1148 (2026-12-28) — shipped crates/proxenos-agora/src/replace.rs::serve_hosted; deviation the bound is the coordinator's part only, a replacement of its endpoint after a count of arrivals, which frees what that endpoint kept for past arrivals (measured in live bytes on macOS and Linux, the records kept outside the repository), the size that the system shows for the process need not fall with it and on Linux still grew over many replacements, its cause is not established and nothing was measured at the shipped count, so that size stays open in owed t9/182 and is decided again before the public launch, the relay's key cache is bounded by its fixed size and no replacement frees it, the box-level memory ceiling with restart is the operator's setting on the box (docs/beta/operator-runbook.md) and nothing here sets it, and the door's rebuild, a seat's endpoint and a long idle are owed t9/182 too; pin proxenos-agora::the_coordinator_is_replaced_at_the_count_and_serves_its_member_again; run 20261228-192902Z-44412-000000 MET 0/1; applies when agora runs as a hosted relay

**[67](./67-the-local-appimage-build-does-not-check-bun-or-freeze-the-lockfile.md)** the local AppImage build does not check bun against the pin or freeze the lockfile — Owed · defect · low · cost.

**[68](./68-two-hex-decoders-outside-the-join-take-a-leading-plus.md)** Two hex decoders outside the join take a leading `+` — Owed · hardening · cost.

**[69](./69-the-desktop-ceremony-composers-display-limits.md)** the desktop ceremony composer's display limits — Owed · hardening · cost.

**[70](./70-the-daemon-reads-under-mesh-without-judging-the-folder.md)** The daemon reads and writes under `mesh` without judging the folder as itself — Owed · hardening · cost.

**[71](./71-a-mint-s-seal-check-and-its-insert-share-one-hold-by-reading-only.md)** a mint's seal check and its insert share one hold by reading only — Fixed · hardening · cost. Fixed: PR #983 (2026-12-21) — shipped crates/proxenos-capabilities/src/seal.rs::MintPermit; deviation one compile_fail doctest per mistake and not one per mint path, because a doctest compiles as an outside crate and cannot see the paths' bodies, and two limits stand (SessionSeal::new is public, so another crate can build its own empty seal, and the insert does not compare the row's binding and issuer with the permit's); pin crates/proxenos-capabilities/src/seal.rs::MintPermit; run 20261222-004131Z-77788-000000 MET 3/1; applies when always

**[72](./72-eight-owed-blocking-lines-say-both-not-an-operator-ruling-and-kept-by-one.md)** eight owed Blocking lines say both "not an operator ruling" and "kept by" one — Owed · defect · low · cost.

**[73](./73-flushcompact-s-hook-appends-undefined-and-can-match-its-own-compact-row.md)** /flushcompact's hook appends "undefined" to a bare compact and can match its own /compact row — Owed · defect · low · cost.

**[74](./74-evidence-touched-does-not-read-pins-that-only-docs-cite.md)** `evidence.mjs touched` does not read pins that only docs cite — Owed · defect · low · cost.

**[75](./75-a-census-of-pins-cited-in-closed-docs-before-the-public-release.md)** A census, before the public release, of pins cited in closed docs and edited since — Fixed · hardening · cost. Fixed: PR #910 (2026-12-09) and PR #932 (2026-12-12) — shipped `tools/evidence/evidence.mjs`'s `census` and the census record at `3ee931d6` (`docs/prds/release-readiness/results/t9-75-census/`); this close adds its delta at `9f122691` (`results/t9-75-census-delta-9f122691/`: no new row, no row in a new group; of the 8 pins their items name only in a new-form Fixed line's `pin` field, hand-checked from each item's last Fixed write, none changed in its span); deviation: no cited test is re-checked: 177 rows are pending t9/131, 117 rows t9/132 (both Blocking: No, rr-pins-census-dispo-1), 132 recorded as known; the count is a floor (the record's escape table); t9/134 (the close-texts branch has no self-test pin), t9/135 (a new-form Fixed line's pin is outside the census) and t9/74 (diffs after `9f122691`) stay open; pins: panoptest suites `evidence-self-test` and `t975-group`, #910's cited batch at `881d492c`: 2 controls MET, 12 splices VIOLATED (run ids in the PRD's SRC-1 close text; the ids and verdicts are committed in `results/t9-75-census-delta-9f122691/cited-runs-881d492c.tsv`, first recorded in #910's pull-request description)

**[76](./76-ci-runners-md-says-linux-app-runner-is-unset-while-the-variable-is-set.md)** ci-runners.md says LINUX_APP_RUNNER is unset while the variable is set — Fixed · defect · minor · cost. Fixed: d3a48d0fcd4965737f95a51144b98d21845194d7 (2026-11-19) — corrected the two lines of `docs/build/ci-runners.md` (:17, the `linux-app-check`/`linux-app-build` row; :49, the hlin / syn row) from "unset"; f2fc6022c0387464357f1d9e8f5a1e000709dd5d (2026-11-20) rewords them to state no live value, and narrows :94 to the `linux` job. Deviation: the workflow comment below is not fixed here; owed t9/83. No pin: the change is prose, and a sentence has nothing executable to splice.

<!-- owed/release-readiness/t9/77: unfiled -->

**[78](./78-the-firecracker-share-test-checks-bun-s-bin-with-x-only.md)** the Firecracker share test checks bun's `.bin` with `-x` only — Fixed · defect · minor · cost. Fixed: PR #997 (2026-12-21) — shipped crates/proxenos-sandbox/tests/integration/firecracker.rs::live_fc_share_link_semantics_and_installers; deviation none; pin crates/proxenos-sandbox::live_fc_share_link_semantics_and_installers; run 20261222-045408Z-679155-000000 MET 0/1; applies when PROXENOS_LIVE_FIRECRACKER_TESTS is set on a Linux host with KVM

**[79](./79-the-1-4-4-windows-guest-has-not-booted-on-hcs.md)** the release head's Windows guest has not booted on HCS — Owed · defect · medium · cost.

**[80](./80-a-non-administrator-account-on-mjolnir-for-unelevated-hcs-runs.md)** a non-administrator account on mjolnir for unelevated HCS runs — Owed · hardening · cost.

**[81](./81-the-bounded-egress-guards-plist-count-stops-at-a-symlinked-app-directory.md)** the bounded-egress guard's plist search stops at a symlinked app directory — Owed · hardening · cost.

**[82](./82-the-bounded-egress-guards-naming-and-p11s-pin-have-three-limits.md)** the bounded-egress guard's naming and P11's pin have three limits — Owed · hardening · cost.

**[83](./83-ci-yml-comments-name-frigg-as-the-self-hosted-app-runner-while-ci-runners-md-names-the-guest-pool.md)** ci.yml's comments name frigg as the self-hosted app runner, while ci-runners.md names the guest pool — Fixed · defect · minor · cost. Fixed: PR #1002 (2026-12-21) — merged 4aab038d; both comments name the self-hosted guest pool; pin none the change is to comments only; run none. The text is under "Shipped" below.

**[84](./84-two-measured-cargo-update-forms-re-pick-unmoved-packages-dependencies.md)** Two measured cargo update forms re-pick unmoved packages' dependencies in the root lock — Owed · limitation · cost.

**[85](./85-the-filed-check-s-history-walk-has-two-known-limits.md)** The Filed check's history walk has two known limits — Owed · limitation · cost.

**[86](./86-a-large-review-range-cannot-certify-and-a-failed-certification-cannot-be-examined.md)** a large review range cannot certify, and a failed certification cannot be examined — Owed · limitation · cost.

**[87](./87-the-approval-runners-cap-pin-can-lose-its-race-with-the-deadline-under-load.md)** the approval runner's cap pin can lose its race with the deadline under load — Owed · defect · low · cost.

**[88](./88-key-and-join-creation-name-a-file-they-left-behind-on-some-failure-arms-not-all.md)** Key and join creation name a file they left behind on some failure arms, not all, in two copies of the approved clause — Owed · hardening · cost.

**[89](./89-proxds-helper-waiting-signing-tests-time-out-in-local-gates-under-load.md)** proxd's helper-waiting signing tests time out in local gates under load — Owed · defect · low · cost.

**[90](./90-two-closed-texts-still-say-buns-share-install-fails.md)** two closed texts still say bun's share install fails — Owed · limitation · cost.

**[91](./91-t13ss-close-text-names-a-1-4-4-stub-as-refused.md)** T13s's close text names a 1.4.4 stub as refused — Owed · limitation · cost.

**[92](./92-every-worktree-runs-the-primary-checkouts-git-hooks.md)** every worktree runs the primary checkout's git hooks — Owed · defect · low · cost.

**[93](./93-the-macs-home-directory-path-is-in-committed-files-on-main.md)** the Mac's home directory path is in committed files on main — Accepted · hardening · cost. Accepted: `docs/release-engineering-followups.md`, "Old history is published as it stands" — the operator's pick of the first end below, 2026-12-16 (rr-home-path-accepted-1): the path stays where it is. Counted again that day at `25cda50d1c49c7151bc5305739a8692fd750c4e4` with the same command: 229 files, 970 lines, each folder as in the table. The broader pattern is not part of this: its hits are left to the go-public disclosure scan (PRD SRC-4). A new commit still carries no absolute home or scratch path (rr-home-path-owed-1).

**[94](./94-the-review-probe-ci-job-keeps-no-transcript-so-a-red-cannot-be-read.md)** the review-probe CI job keeps no transcript, so a red cannot be read — Owed · limitation · cost.

**[95](./95-a-hosted-slot-s-install-decisions-run-on-the-relay-s-runtime-workers.md)** A hosted slot's install decisions run on the relay's runtime workers — Owed · hardening · minor · cost.

**[96](./96-the-relay-door-s-four-bounds-have-no-measured-basis.md)** The relay door's six bounds have no measured basis — Owed · hardening · later-phase.

**[97](./97-the-pre-push-address-check-skips-a-range-with-no-base-messages-included.md)** the pre-push address check skips a range with no base, messages included — Owed · hardening · cost.

**[98](./98-evidence-touched-a-change-to-a-test-file-asks-no-re-verification-of-a-record-that-names-the-file-and-pins-no-function-in-it.md)** evidence touched: a change to a test file asks no re-verification of a record that names the file and pins no function in it — Owed · defect · moderate · cost.

**[99](./99-a-revocation-signed-on-the-phone-reaches-the-relay-only-when-a-person-carries-the-file-to-a-seat.md)** A revocation signed on the phone reaches the relay only when a person carries the file to a seat, and the phone does not show whether it arrived — Owed · defect · medium · later-phase.

**[100](./100-two-nat-traversal-behaviours-of-the-quic-library-run-on-every-endpoint-with-no-off-switch.md)** On the relay's door, any peer can start path probes and learn the machine's addresses — Owed · defect · medium · cost.

**[101](./101-a-root-signed-snapshot-has-byte-twins-and-the-first-installed-wins.md)** A root-signed snapshot has byte twins, and the first one installed wins — Owed · defect · low · cost.

**[102](./102-installs-can-delay-the-hosted-relay-s-prune-tick.md)** Installs can delay the hosted relay's prune tick — Fixed · defect · low · cost. Fixed: PR #1001 (2026-12-21) — shipped crates/proxenos-agora/src/lib.rs::tick_or_install; deviation no test runs the hosted loop, so that it calls this function is not tested (owed t9/154 covers the loops' text-reading tests), and the single-mesh loop, which the item does not cover, still serves an install before its tick; pin crates/proxenos-agora/src/lib.rs::a_due_tick_is_served_before_a_waiting_install; run 20261222-045539Z-74930-000000 MET 0/1; applies when agora runs a hosted relay

**[103](./103-the-shared-key-file-loader-checks-the-mode-not-the-owner.md)** The shared key-file loader checks the mode, not the owner — Fixed · defect · low · cost. Fixed: PR #867, a8efbe2e (2026-11-28) — on Unix the shared loader also refuses a key file whose owner is not the process's effective user, after the mode check, with its own error (`KeyfileError::ForeignOwner`); deviation: the item's option text accepts root too, and this does not: a root-owned file is refused for a non-root process. Proved to discriminate by the T9d batch at 65246aa3: `a_key_file_owned_by_another_user_is_refused` (T1, the owner check removed from `check_unix`: `20261201-020443Z-68538-000000` MET, 1 run, 1 failed, at its predicted line, `keyfile.rs:655`); the mesh control `20261201-015551Z-56452-000000` VIOLATED, 1 run, 1 passed. Not pinned: the one line that passes the process's real effective user to the check; the Windows arm is unchanged. Release-readiness README, T9d's close text.

**[104](./104-stranger-driven-error-lines-on-the-relay-s-https-listener-can-meet-the-journal-s-rate-limit.md)** Stranger-driven error lines on the relay's HTTPS listener can meet the journal's rate limit — Fixed · defect · low · cost. Fixed: PR #1001 (2026-12-21) — shipped crates/proxenos-agora/src/logging.rs::stranger_driven; deviation a TLS relay's plain-HTTP port still writes one error line for a stranger's broken request (owed t9/152), and one rare line about a panicked iroh task leaves the journal too, and that a real datagram causes the iroh lines was read in iroh 1.7.0 and not run; pin crates/proxenos-agora/src/logging.rs::stranger_driven_error_lines_stay_out_of_the_journal; run 20261222-045618Z-97755-000000 MET 0/1; applies when always

**[105](./105-membership-after-a-certificate-s-expiry-on-the-relay.md)** Membership after a certificate's expiry on the relay — Fixed · defect · low · cost. Fixed: PR #984 (2026-12-21) — shipped crates/proxenos-agora/src/slots.rs::admits_session; deviation the same defect as owed t13/111, whose close line has the deviations; pin crates/proxenos-agora/src/slots.rs::a_lapsed_member_is_admitted_nowhere_and_reopens_no_window; run 20261222-015634Z-5819-000000 MET 0/1; applies when agora runs a hosted relay

**[106](./106-the-relay-s-opt-in-event-sink-writes-on-the-runtime-s-workers.md)** The relay's opt-in event sink writes on the runtime's workers — Owed · hardening · later-phase.

<!-- owed/release-readiness/t9/107: unfiled -->

**[108](./108-the-single-mesh-run-leaves-its-relay-serving-when-the-coordinator-fails-to-start.md)** A relay client can outlive agora's relay: `run`'s start-up error, and the relay library's spawn error and shutdown — Owed · hardening · later-phase.

**[109](./109-agora-s-coordinator-drops-its-endpoint-at-shutdown-without-closing-it.md)** Agora's coordinator drops its endpoint at shutdown without closing it — Fixed · hardening · later-phase. Fixed: PR #1001 (2026-12-21) — shipped crates/proxenos-agora/src/coord.rs::close_within; deviation each serve loop closes the endpoint itself before it returns, as the door's does, and a stopping seat had the same drop and is fixed too (crates/proxenos-mesh/src/supervisor.rs, close_by), and the waits (at most 3 s in agora, 1 s on a seat) are unmeasured, and a loop whose own task is aborted from outside still drops its endpoint unclosed, and the lost closes were read in the code and never seen; pin crates/proxenos-agora/tests/coord/main.rs::the_single_mesh_coordinator_closes_its_endpoint_when_it_stops; run 20261222-045426Z-83850-000000 MET 0/1; applies when always

**[110](./110-on-macos-the-key-file-check-does-not-judge-a-key-file-s-extended-access-entries.md)** On macOS, the key-file check does not judge a key file's extended access entries — Fixed · defect · low · second-opinion. Fixed: PR #948 (2026-12-16) — shipped: `crates/proxenos-ipc/src/macos_acl.rs` reads a file's extended ACL on its open handle and reports any entry but a deny entry; every mesh key loader refuses a key file that carries one, the key create path checks the new file before the write and removes it, and the state directory is judged the same way when it is prepared (9a32cb42, rr-macos-acl-1); each refusal prints its fix with the path quoted, `chmod -R -N` for a directory (d336ea7d, a76c6b59, e0219265; rr-batch-d-fix1-1); the inherited copy is read by the create path's check, which finds the folder's inheritable allow entry on the new key file; deviation: no run read whether another local user can read a key through such an entry, and a path holding a single quote still breaks the quoted fix; pins, record T9e, at 5e9ed2a5: splice S3v2 (`66f5f518da85f2bb`), an allow entry read as none: `20261216-190500Z-25018-000000` MET, 3 run / 3 failed; S4v2 (`0ed672520f2979af`), a deny entry refuses: `20261216-190521Z-33890-000000` MET, 2 run / 2 failed; S5v4 (`a9206dc3601c5544`), no check at create: `20261216-190549Z-45478-000000` MET, 2 run / 1 failed (`a_key_that_would_inherit_an_allow_entry_is_never_written`); S6v2 (`92c43ab12085bc17`), no check on the state directory: `20261216-190556Z-46308-000000` MET, 1 run / 1 failed; S7v4 (`93cd1f7fce776864`), no check at load: `20261216-190625Z-50595-000000` MET, 2 run / 1 failed (`a_key_file_with_an_extended_allow_entry_is_refused`); S15v3 (`7ee19b4ea5d2e881`), the path unquoted: `20261216-190848Z-90327-000000` MET, 2 run / 2 failed, and `20261216-190900Z-94547-000000` MET, 1 run / 1 failed; S16v3 (`aa43b077ab6e1b3b`), a directory's fix not recursive: `20261216-190945Z-13449-000000` MET, 2 run / 1 failed, and `20261216-190955Z-19819-000000` MET, 1 run / 1 failed; S18v2 (`b736218af791462f`), the refusal names the temp file: `20261216-191043Z-39155-000000` MET, 2 run / 1 failed; controls `20261216-191254Z-95116-000000` VIOLATED, 13 run / 13 passed, and `20261216-191302Z-97355-000000` VIOLATED, 2 run / 2 passed

**[111](./111-the-windows-key-file-check-does-not-judge-the-key-file-s-owner.md)** The Windows key-file check does not judge the key file's owner — Fixed · defect · low · second-opinion. Fixed: PR #1036 (2026-12-23) — shipped crates/proxenos-ipc/src/dir_custody.rs::file_owner_admitted; deviation the check itself shipped in PR #948 and this PR brings the suite and the proof, the owners of the key files on both installed Windows seats were read on 2026-12-16 and are the daemon's account, and no proxd was run, neither unelevated nor elevated nor as SYSTEM, the tests call the key loaders; pin crates/proxenos-mesh/src/keyfile.rs::a_key_file_owned_outside_the_trusted_set_is_refused; run 20261223-092957Z-2276-000000 MET 0/1; applies when proxd runs on Windows

**[112](./112-the-hosted-relay-s-coordinator-endpoint-keeps-the-quic-library-s-port-mapping-and-network-probes.md)** The hosted relay's coordinator endpoint keeps the QUIC library's port mapping and network probes — Owed · hardening · second-opinion.

**[113](./113-evidence-touched-a-merge-of-the-base-whose-resolution-drops-the-bases-change-inside-a-pin-reads-as-no-change.md)** evidence touched: a merge of the base whose resolution drops the base's change inside a pin reads as no change — Owed · defect · low · cost.

**[114](./114-flushcompact-s-typed-and-automatic-paths-queue-their-pair-from-two-copies.md)** /flushcompact's typed and automatic paths queue their pair from two copies — Owed · deferred-refinement · fix-optimization.

<!-- owed/release-readiness/t9/115: unfiled -->

<!-- owed/release-readiness/t9/116: unfiled -->

<!-- owed/release-readiness/t9/117: unfiled -->

<!-- owed/release-readiness/t9/118: unfiled -->

<!-- owed/release-readiness/t9/119: unfiled -->

<!-- owed/release-readiness/t9/120: unfiled -->

**[121](./121-stripfences-toggles-on-either-fence-marker-so-a-citation-after-a-mixed-fence-is-hidden.md)** stripFences toggles on either fence marker, so a citation after a mixed fence is hidden — Owed · defect · minor · cost.

**[122](./122-the-quote-check-finds-an-owed-id-in-any-track-so-a-reference-to-the-wrong-track-reads-found.md)** The quote check finds an owed id in any track, so a reference to the wrong track reads FOUND — Owed · defect · minor · cost.

**[123](./123-git-destructive-guard-misses-wrapper-options-and-wrappers-it-does-not-list.md)** git-destructive-guard misses wrapper options and wrappers it does not list — Owed · limitation · cost.

<!-- owed/release-readiness/t9/124: unfiled -->

<!-- owed/release-readiness/t9/125: unfiled -->

**[126](./126-evidence-touched-the-capture-check-s-trailer-parse-git-calls-merge-writer-rule-and-report-fields.md)** evidence touched: the capture check's trailer parse, git calls, merge-writer rule and report fields — Owed · deferred-refinement · cost.

**[127](./127-the-change-text-check-s-not-found-parse-branch-name-fallback-and-range-forms-a-release-guard-for-t13-121.md)** The change-text check's NOT FOUND parse, branch-name fallback and range forms; a release guard for t13/121 — Owed · defect · minor · cost.

<!-- owed/release-readiness/t9/128: unfiled -->

**[129](./129-the-local-checks-private-disclosure-class-stops-on-product-doc-paths-and-test-names.md)** The local checks' private disclosure class stops on product doc paths and test names — Owed · limitation · cost.

**[130](./130-evidence-touched-the-log-follow-self-test-row-does-not-discriminate-no-follow.md)** evidence touched: the log.follow self-test row does not discriminate --no-follow — Owed · defect · low · cost.

**[131](./131-re-splice-the-177-cited-pins-that-changed-with-no-accepted-re-verified-trailer-since.md)** Re-splice the 177 cited pins that changed with no accepted Re-verified trailer since — Owed · hardening · cost.

**[132](./132-re-point-or-annotate-the-117-cites-whose-test-moved-or-is-gone.md)** Re-point or annotate the 117 cites whose test moved or is gone — Owed · limitation · cost.

**[133](./133-evidence-touched-keptby-takes-a-ruling-line-from-anywhere-in-the-body-not-git-s-trailer-block.md)** evidence touched: keptBy takes a Ruling: line from anywhere in the body, not git's trailer block — Owed · defect · trivial · cost.

**[134](./134-the-census-self-test-reads-no-section-document-so-the-corpus-s-section-branch-has-no-pin.md)** The census self-test reads no section document, so the corpus's section branch has no pin — Owed · defect · minor · cost.

**[135](./135-the-census-reads-only-backticked-names-so-a-new-form-fixed-line-s-pin-is-outside-it.md)** The census reads only backticked names, so a new-form Fixed line's pin is outside it — Owed · limitation · cost.

**[136](./136-a-regressed-evidence-self-test-that-throws-instrumenterror-exits-2-which-the-pre-push-hook-passes-as-a-host-gap.md)** A regressed evidence self-test that throws InstrumentError exits 2, which the pre-push hook passes as a host gap — Owed · limitation · cost.

**[137](./137-the-review-session-s-posture-is-claude-args-flags-not-a-managed-policy.md)** the review session's posture is claude_args flags, not a managed policy — Owed · hardening · later-phase.

**[138](./138-the-review-s-medium-and-low-recipes-are-unread-at-the-new-pin.md)** the review's medium and low recipes are unread at the new pin — Owed · limitation · later-phase.

**[139](./139-a-seat-that-redials-as-its-place-frees-can-wait-out-a-half-hello.md)** A seat that redials as its place frees can wait out a half hello — Owed · defect · low · later-phase.

**[140](./140-the-store-s-windows-custody-refusal-prints-its-icacls-commands-with-the-folder-unquoted.md)** The store's Windows custody refusal prints its icacls commands with the folder unquoted — Fixed · defect · low · second-opinion. Fixed: PR #996 (2026-12-21) — shipped crates/proxenos-store/src/lib.rs::Custody; deviation the commands still print the placeholder `<dir>` and not the real folder, so the pin holds no real path with a space, a `$` in the folder's path is expanded by PowerShell inside the quotes (from its quoting rules, not run, and the changelog says to put a backtick before it), each grant is quoted too because PowerShell runs a bare `(OI)` as a command, and the pin runs on every OS, not only on Windows; pin proxenos-store::the_custody_refusal_prints_commands_that_paste_whole; run 20261222-033604Z-95334-000000 MET 0/1; applies when proxd refuses a Windows state directory

**[141](./141-the-release-jobs-take-each-other-s-files-by-artifact-name-and-a-name-can-be-uploaded-twice.md)** The release jobs take each other's files by artifact name, and a name can be uploaded twice — Fixed · hardening · medium · later-phase. Fixed: PR #1002 (2026-12-21) — shipped .github/workflows/release.yml::artifact-ids; deviation step 3's second measuring run was not made, because the one run held both forms, and two downloads that feed no bundle stay by name (ci.yml's linux job and advisories.yml's lockfile); pin none a check would be new rows in the hand-written scripts/ci-gate-table.py, which the operator declined to widen (rr-release-wiring-no-check-1); run none; applies when always

**[142](./142-ed25519-dalek-2-keeps-a-curve25519-dalek-with-an-open-advisory.md)** ed25519-dalek 2 keeps a second curve25519-dalek in the build — Owed · limitation · later-phase.

**[143](./143-the-bundled-sqlite-waits-on-rust-1-94-and-sqlx-0-9.md)** The bundled SQLite waits on Rust 1.94 and sqlx 0.9 — Fixed · limitation · later-phase. Fixed: PR #1147 (2026-12-28) — shipped deny.toml::libsqlite3-sys; deviation no test reads the version of the bundled SQLite, cargo-deny refuses an older one instead, and the pin covers the port, that the checksums of existing migrations still match; pin proxenos-store::the_checksum_does_not_depend_on_line_endings; run 20261228-190336Z-66122-000000 MET 0/1; applies when always

**[144](./144-daemon-tests-on-a-mac-sometimes-time-out-waiting-for-proxd-to-start.md)** Daemon tests on a Mac sometimes time out waiting for proxd to start — Owed · defect · low · later-phase.

**[145](./145-a-doctest-behind-a-crate-feature-cannot-be-proved-by-discriminate-doc.md)** A doctest behind a crate feature cannot be proved by discriminate-doc, because the suite takes no features — Owed · limitation · cost.

**[146](./146-the-disclosure-scan-rules-a-line-ok-when-a-tracked-claude-folder-path-sits-beside-a-non-relative-one.md)** The disclosure scan rules a line ok when a tracked repository-relative path into the Claude folder sits beside a non-relative one — Fixed · hardening · cost. Fixed: PR #980 (2026-12-21) — shipped scripts/check-disclosure.py::judge_line; deviation the mixed line is an advisory stop, not a real hit, as the path alone is, and a bare mention of the folder beside a tracked path is now one too; pin scripts/check-disclosure.py::mixed-path; run 20261221-220145Z-90686-000000 VIOLATED; applies when always

**[147](./147-ci-jobs-that-never-build-the-prover-still-install-z3.md)** CI jobs that never build the prover still install z3 — Owed · deferred-refinement · later-phase.

**[148](./148-the-prover-s-chain-check-has-no-pin-on-its-read-and-write-monotonicity-edges.md)** The prover's chain check has no pin on its read and write monotonicity edges — Owed · hardening · later-phase.

**[149](./149-the-whole-workspace-mutation-suites-do-not-run-the-prover-s-differential-test.md)** The whole-workspace mutation suites do not run the prover's differential test — Owed · limitation · later-phase.

**[150](./150-a-store-property-test-failed-its-first-try-in-two-windows-ci-runs-and-the-log-does-not-say-why.md)** A store property test failed its first try in two Windows CI runs, and the log does not say why — Owed · defect · low · later-phase.

**[151](./151-the-prover-s-build-script-does-not-run-again-when-libz3-is-installed-after-a-failed-build.md)** The prover's build script does not run again when libz3 is installed after a failed build — Owed · limitation · later-phase.

**[152](./152-a-stranger-can-fill-the-relay-s-journal-through-its-plain-http-listener.md)** A stranger can fill the relay's journal through its plain-HTTP listener — Owed · defect · low · cost.

**[153](./153-shell-scripts-and-other-sources-without-a-licence-header-which-ci-does-not-check.md)** Shell scripts and other sources without a licence header, which CI does not check — Owed · hardening · cost.

**[154](./154-agora-s-run-loop-tests-read-the-source-s-text-because-no-test-runs-the-loops.md)** Agora's run-loop tests read the source's text, because no test runs the loops — Owed · hardening · cost.

**[155](./155-jobs-that-feed-ci-yml-s-attested-bundles-restore-caches.md)** Jobs that feed ci.yml's attested bundles restore caches — Owed · hardening · low · cost.

**[156](./156-install-service-trusts-the-folder-it-is-run-from.md)** `install-service` trusts the folder it is run from — Fixed · hardening · medium · later-phase. Fixed: PR #1045 (2026-12-23) — shipped crates/proxenos-hcs-helper/src/service.rs::refuse_if_others_can_change; deviation both commands refuse and no copy of proxd.exe is made, the swap before the start is accepted by the operator on condition that the released helper is signed (owed t9/05), a program that a link leads to and one that is not on a drive of this machine are refused too, it is one look when the command runs, a refusal by the program's own path does not name the path that was typed, and no test covers the call that compares the open helper with the file at its path; pin proxenos-hcs-helper::a_helper_that_another_account_can_change_is_not_installed; run 20261223-230417Z-19496-000000 MET 0/1; applies when install-service or install-daemon-task runs on Windows

<!-- owed/release-readiness/t9/157: unfiled -->

<!-- owed/release-readiness/t9/158: unfiled -->

**[159](./159-every-review-since-the-action-moved-to-v1-0-298-shows-no-findings-and-stays-green.md)** Every review since the action moved to v1.0.298 shows no findings and stays green — Fixed · defect · medium · later-phase. Fixed: PR #1021 (2026-12-22) — shipped tools/review/report.py::agent_message; deviation two additions, `/review low` is refused because no list came back at that effort, and the default model is claude-opus-5-6; pin tools/review/test_report.py::test_a_list_that_cannot_be_read_is_red_and_shows_the_final_message; run 20261223-010028Z-57996-000000 MET 115/5; applies when always

**[160](./160-nothing-checks-that-a-finding-listed-only-in-the-status-comment-was-answered.md)** Nothing checks that a finding listed only in the status comment was answered — Owed · limitation · cost.

**[161](./161-the-two-release-jobs-that-build-the-desktop-app-also-hold-signing-secrets.md)** the two release jobs that build the desktop app also hold signing secrets — Fixed · hardening · second-opinion. Fixed: PR #1039 (2026-12-23) — shipped .github/workflows/release.yml::sign-appimage; deviation the split protects the keys and not the content, so bad code in a build still ends up in an app that is then signed, and tauri-cli and the runner's own tools still run beside the secrets, and the signing jobs run the scripts of the tag's commit, and the pin reads the workflow's text, so whether the jobs run on GitHub as written shows only at the first tag; pin scripts/ci-gate-table.py::release-signing-jobs-found; run 20261223-201933Z-70766-000000 VIOLATED; applies when a version tag runs release.yml

<!-- owed/release-readiness/t9/162: unfiled -->

**[163](./163-someone-else-cannot-rebuild-a-release-s-guest-images-to-the-same-bytes.md)** Someone else cannot rebuild a release's guest images to the same bytes — Owed · hardening · later-phase.

**[164](./164-nobody-boots-the-firecracker-guest-that-a-release-or-a-dispatched-bundle-ships.md)** Nobody boots the Firecracker guest that a release or a dispatched bundle ships — Fixed · hardening · low · cost. Fixed: PR #1060 (2026-12-24) — shipped docs/build/release.md::PROXENOS_FIRECRACKER_GUEST_ROOTDISK; deviation only the first way is built, so a dispatched bundle is still not booted by any job; pin none it is a step that a person runs before a release is published; run none; applies when a release draft holds a Linux bundle

**[165](./165-the-two-guest-kernels-we-compile-are-79-stable-releases-old-and-nobody-is-told-to-update-them.md)** the two guest kernels we compile are 79 stable releases old, and nobody is told to update them — Fixed · hardening · cost. Fixed: PR #1033 (2026-12-23) — shipped assets/windows-guest/build-kernel.sh::KERNEL_VERSION; deviation both kernels moved to 6.18.70 and not inside the 6.6 line (operator ruling rr-guest-kernel-618-1), and before the change that makes a release's guest images rebuildable, not after it; pin none a kernel's version is a build input, so a test could only repeat the pin, and whether it is current is read at kernel.org by a person; run none; applies when always

**[166](./166-the-firecracker-line-we-ship-gets-no-more-fixes-since-2026-12-03.md)** the Firecracker line we ship gets no more fixes since 2026-12-03 — Fixed · hardening · cost. Fixed: PR #1060 (2026-12-24) — shipped crates/proxenos-sandbox/src/backend/firecracker_version.rs::FIRECRACKER_PINNED_VERSION_LINE; deviation none; pin proxenos-sandbox::version_pin_accepts_the_line_and_refuses_others; run 20261224-074818Z-3583681-000000 MET 0/1; applies when the Linux micro-VM tier starts

**[167](./167-the-windows-binaries-may-not-start-on-a-clean-windows-the-c-runtime-is-not-shipped.md)** the Windows binaries may not start on a clean Windows: the C runtime is not shipped — Owed · defect · medium · later-phase.

**[168](./168-proxd-and-proxenos-doctor-start-windows-own-programs-by-their-bare-names.md)** `proxd` and `proxenos-doctor` start Windows' own programs by their bare names — Fixed · hardening · low · later-phase. Fixed: PR #1059 (2026-12-24) — shipped crates/proxenos-ipc/windows_link_args.rs::take_linked_dlls_from_system_dir_only; deviation Windows' own programs are started by their full path since PR #1038, proxd alone also loads advapi32.dll late and cryptbase.dll by name because the linker flag does not cover a function that one of Windows' own DLLs hands on to another, a program built for a windows-gnu target has neither the flag nor the manifest, and no test covers the stop when Windows refuses the limit; pin proxenos-daemon::a_dll_planted_beside_proxd_is_not_loaded; run 20261224-085239Z-3772-000000 MET 0/1; applies when proxd, proxenos-ssh, proxenos-test-client, proxenos-doctor or the helper starts on Windows

**[169](./169-nothing-checks-that-a-changed-runtime-version-also-changed-its-source.md)** Nothing checks that Bun's pinned commit is the one of its version — Owed · hardening · low · cost.

**[170](./170-on-windows-a-start-of-proxd-can-fail-once-when-a-sqlite-file-goes-away-during-the-check.md)** On Windows, a start of proxd can fail once when one of SQLite's files goes away during the check of the state folder — Fixed · defect · low · cost. Fixed: PR #1032 (2026-12-22) — shipped crates/proxenos-store/src/lib.rs::unless_gone; deviation only state.db-wal and state.db-shm may be found gone, and only when the read and a second look both give Windows' error 2, so a start still fails when another trusted file goes away during the check; pin proxenos-store::a_trusted_file_that_goes_away_during_the_check_table; run 20261223-065305Z-19976-000000 MET 0/1; applies when proxd opens its store on Windows

**[171](./171-on-windows-the-first-look-at-a-trusted-file-skips-it-when-its-drive-or-share-is-gone-for-a-moment.md)** On Windows, the first look at a trusted file skips it when its drive or share is gone for a moment — Owed · hardening · low · cost.

**[172](./172-proxd-s-log-holds-a-vm-sandbox-s-control-nonce-and-environment-values.md)** proxd's log holds a VM sandbox's control nonce and environment values — Fixed · defect · moderate · cost. Fixed: PR #1040 (2026-12-23) — shipped crates/proxenos-sandbox/src/backend/cmdline.rs::loggable; deviation the tests feed each backend's reader a made-up console, the log of a real guest was searched on Linux only, once and before the review, a value that a guest program prints without one of the two tokens is logged as before, a valid foreign byte inside a token hides it, logs written before are not cleaned, and the error text of a failed create is owed t9/173; pin crates/proxenos-sandbox/src/backend/cmdline.rs::a_line_with_the_nonce_or_an_env_value_is_left_out_of_the_log; run 20261223-201006Z-18411-000000 MET 0/1; applies when a sandbox runs on a VM tier (Firecracker, AVF or HCS)

**[173](./173-the-error-text-of-a-failed-vm-create-is-passed-on-unread.md)** the error text of a failed VM create is passed on unread — Owed · hardening · minor · cost.

**[174](./174-a-vm-guest-can-grow-proxd-s-memory-through-its-console-and-one-bad-byte-ends-that-console-s-log.md)** a VM guest can grow proxd's memory through its console, and one bad byte ends that console's log — Fixed · defect · moderate · cost. Fixed: PR #1064 (2026-12-24) — shipped crates/proxenos-sandbox/src/backend/console.rs::ConsoleLines; deviation the tests feed each backend's reader a made-up console, no real guest was made to write a line without an end, lines per second are not bounded, and a line that is not UTF-8 is left out whole, so its readable rest is lost; pin crates/proxenos-sandbox/src/backend/console.rs::a_console_without_a_newline_costs_a_bounded_buffer; run 20261224-110754Z-64043-000000 MET 0/1; applies when a sandbox runs on a VM tier (Firecracker, AVF or HCS)

**[175](./175-the-advisory-scan-does-not-report-every-unsound-advisory-in-the-root-and-ee-locks.md)** The advisory scan does not report every unsound advisory in the root and ee/ locks — Fixed · hardening · low · cost. Fixed: fad2410ad8a91711a055cbbf52bd5fb86b668ced (2026-12-27) — shipped deny.toml::unsound; deviation `glib` needed no accepted risk, and all four `deny.toml` files also set `unmaintained` to "all"; pin none a test is possible, with made-up advisories in a local database as `future/0240` shows, but none is built, so a later edit could take a setting out unseen (rr-operator-advisory-close-1); run none; applies when always

**[176](./176-the-advisory-scan-does-not-read-spikes-iroh-mesh-whose-ceremony-tools-are-in-use.md)** The advisory scan does not read spikes/iroh-mesh, whose ceremony tools are in use — Owed · hardening · low · cost.

**[177](./177-the-appimage-s-daemon-refresh-has-not-run-from-a-real-appimage.md)** The AppImage's daemon refresh has not run from a real AppImage — Fixed · hardening · cost. Fixed: PR #1090 (2026-12-26) — shipped app/src-tauri/src/proxd_refresh.rs::in_an_appimage; deviation one run on one Linux desktop, and the first start at the new login failed and the service's restart brought it up (t9/178); pin none the item asks for a run of two built AppImages with a person at a desktop, which no test here does; run none; applies when the app runs from an AppImage and its login switch is on

**[178](./178-a-daemon-started-at-a-linux-login-can-lose-its-first-start-to-the-password-store.md)** A daemon started at a Linux login can lose its first start to the password store — Fixed · defect · low · cost. Fixed: c582f5198bced963a9eea910f204f324357762ee (2026-12-31) — shipped crates/proxenos-daemon/src/main.rs::put_when_store_is_there; deviation no real login and no real password prompt was seen, both are read from the code, and a closed prompt still comes back at each start (t9/191); pin crates/proxenos-daemon/src/main.rs::a_store_that_comes_late_is_waited_for; run 20261231-185514Z-21183-000000 MET 3/4; applies when proxd runs on Linux with the keyring backend

**[179](./179-the-shipped-windows-pair-has-not-run-a-sandbox-with-a-shared-folder.md)** The shipped Windows pair has not run a sandbox with a shared folder — Owed · hardening · cost.

**[180](./180-the-daily-advisory-check-does-not-report-an-advisory-that-has-no-number-yet.md)** The daily advisory check does not report an advisory that has no number yet — Accepted · hardening · low · cost. Accepted: `docs/security-posture.md`, the row for this item — the operator's decision, 2026-12-30 (rr-operator-3651): the daily check stays as it is, and before each release such advisories are checked by hand (`docs/build/release.md` §1)

**[181](./181-the-release-workflow-does-not-check-the-locks-for-advisories.md)** The release workflow does not check the locks for advisories — Fixed · hardening · later-phase. Fixed: 7b39afab14c5c89b4d3570572b68b7500580d551 (2026-12-30) — shipped .github/workflows/release.yml::advisories; deviation the job does not install the app's packages, since bun audit needs only the lock. The row holds that every build waits, not what the job checks. The job itself has not run yet: release.yml runs on a tag only; pin scripts/ci-gate-table.py::tag_policy_rows; run 20261231-063546Z-88026-000000 VIOLATED; applies when a release tag starts release.yml

**[182](./182-the-snapshot-door-s-endpoint-is-not-rebuilt-and-t9-66-leaves-three-points-open.md)** the snapshot door's endpoint is not rebuilt, and t9/66 leaves three points open — Owed · hardening · later-phase.

**[183](./183-an-app-that-ends-while-it-refreshes-proxd-leaves-proxd-stopped.md)** An app that ends while it refreshes proxd leaves proxd stopped — Owed · defect · low · later-phase.

**[184](./184-the-windows-guest-has-not-run-since-its-start-program-lost-the-container-s-way-in.md)** The Windows guest has not run since its start program lost the container's way in — Fixed · hardening · cost. Fixed: PR #1173 (2026-12-29) — shipped crates/proxenos-sandbox/tests/integration/native_windows_vm.rs::vm_create_exec_destroy_round_trip; deviation the run was made on 2026-12-28 with a guest built from main at f5fc10b7 and tests from an earlier state of this PR's branch, and the live tests cover the sandbox crate and not a recipe launch by proxd; pin none the item is one owed run and no fix, the tests that ran exist, and no CI lane has a Windows host with HCS to run them; run none; applies when the Windows guest is built from a tree without the container's code

**[185](./185-proxd-s-warning-about-a-shared-daemon-folder-says-more-than-can-happen-on-linux-and-macos.md)** proxd's warning about a shared daemon folder says more than can happen on Linux and macOS — Owed · limitation · cost.

**[186](./186-a-members-peer-can-start-path-probes-from-a-seat-and-learn-its-addresses.md)** A peer can start path probes from a seat or the coordinator, and learns the machine's addresses — Accepted · defect · moderate · cost. Accepted: this item's Bounds — two machines need both behaviours to find a direct path to each other; looked at again at each update of iroh

**[187](./187-the-linux-guest-refuses-timer-create.md)** The Linux guest refuses `timer_create` — Owed · limitation · later-phase.

**[188](./188-the-provenance-records-of-the-dmg-and-the-appimage-have-not-been-made-by-a-release-run.md)** The provenance records of the DMG and the AppImage have not been made by a release run — Owed · hardening · later-phase.

**[189](./189-a-seat-sends-a-refused-member-list-again-at-every-poll.md)** A seat sends a refused member list again at every poll — Fixed · hardening · low · later-phase. Fixed: 07b2fe238d7c808a3190608630bc16af9b301685 (2026-12-31) — shipped crates/proxenos-mesh/src/coordinator.rs::RefusedList; deviation the wait comes after every refusal, `busy` too, because a machine would have to read the reason's words to tell them apart, so once a relay has room again and keeps it, a removal can reach it up to about 75 s later than before; pin proxenos-mesh::a_list_refused_for_good_is_sent_about_once_a_minute; run 20261231-141634Z-31019-000000 MET 0/4; applies when always

**[190](./190-a-machine-cannot-be-removed-from-the-phone-alone.md)** A machine cannot be removed from the phone alone — Owed · deferred-feature · later-phase.

**[191](./191-on-linux-a-closed-password-prompt-comes-back-every-2-seconds.md)** On Linux a closed password prompt comes back every 2 seconds — Owed · hardening · low · cost.

**[192](./192-proxd-cannot-start-on-a-linux-desktop-whose-password-store-has-no-default-collection.md)** proxd cannot start on a Linux desktop whose password store has no default collection — Owed · defect · medium · cost.

**[193](./193-writes-to-a-release-and-to-actions-secrets-stay-guarded-by-the-hook-alone.md)** Writes to a Release and to Actions secrets stay guarded by the hook alone — Owed · hardening · low · later-phase.

<!-- owed/release-readiness/t9/194: unfiled -->

<!-- owed/release-readiness/t9/195: unfiled -->

<!-- owed/release-readiness/t9/196: unfiled -->

<!-- owed/release-readiness/t9/197: unfiled -->

<!-- owed/release-readiness/t9/198: unfiled -->

<!-- owed/release-readiness/t9/199: unfiled -->

<!-- owed/release-readiness/t9/200: unfiled -->

<!-- owed/release-readiness/t9/201: unfiled -->

<!-- owed/release-readiness/t9/202: unfiled -->

<!-- owed/release-readiness/t9/203: unfiled -->

<!-- owed/release-readiness/t9/204: unfiled -->

<!-- owed/release-readiness/t9/205: unfiled -->

<!-- owed/release-readiness/t9/206: unfiled -->

<!-- owed/release-readiness/t9/207: unfiled -->

<!-- owed/release-readiness/t9/208: unfiled -->

<!-- owed/release-readiness/t9/209: unfiled -->

<!-- owed/release-readiness/t9/210: unfiled -->

<!-- tracker:index:end -->
