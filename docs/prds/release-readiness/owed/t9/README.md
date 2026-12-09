# owed/release-readiness/t9 — owed items

> **Phase:** Open

<!-- tracker:index:begin -->

**[01](./01-ci-guest-determinism-check.md)** A CI check that builds the Firecracker guest twice and compares — Owed · hardening · cost.

**[02](./02-avf-guest-cold-build-variance.md)** The macOS AVF guest differs between two cold builds — Owed · defect · low · later-phase.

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

**[15](./15-no-ci-age-check-on-human-bun-lock-edits.md)** no CI age check on a bun.lock change a person makes — Owed · hardening · later-phase.

**[16](./16-cargo-age-exceptions-are-self-service.md)** a Cargo age exception is not checked against advisory-db — Owed · hardening · later-phase.

**[17](./17-bun-lock-ranges-and-platform-fields-are-not-verified.md)** the bun fix's in-range choice, placement and platform fields are not verified — Owed · hardening · second-opinion.

**[18](./18-a-main-ref-job-running-package-code-can-poison-main-scope-caches.md)** a main-ref job that runs package code can poison main-scope Actions caches — Owed · hardening · later-phase.

**[19](./19-the-hcs-helper-service-folder-sits-under-a-user-modifiable-parent.md)** the HCS helper service's folder sits under a user-modifiable parent — Owed · hardening · low · later-phase.

**[20](./20-install-service-registers-the-helper-wherever-its-exe-sits.md)** `install-service` registers the HCS helper wherever its exe sits — Owed · hardening · medium · later-phase.

**[21](./21-a-plumbing-rewrite-skips-commit-signing-and-the-commit-msg-hook.md)** a plumbing rewrite skips commit signing and the commit-msg hook — Owed · hardening · later-phase.

**[22](./22-a-branch-cut-before-c7acab73-cannot-take-main-by-merge.md)** a branch cut before `c7acab73` cannot take main by merge — Owed · hardening · later-phase.

<!-- owed/release-readiness/t9/23: unfiled -->

<!-- owed/release-readiness/t9/24: unfiled -->

**[25](./25-the-box-side-splice-staging-is-a-pointer-not-a-procedure.md)** the box-side splice staging for odin and mjolnir is a pointer, not a procedure — Owed · hardening · fix-optimization.

**[26](./26-the-updater-upgrade-has-not-run-a-real-update.md)** the upgraded updater has not run a real update — Owed · hardening · cost.

**[27](./27-tauri-builds-version-check-compares-nothing-without-npm.md)** `tauri build`'s version check compares nothing without npm, so CI can't see a mismatch — Owed · hardening · fix-optimization.

**[28](./28-the-windows-family-tripwire-checks-two-crates-by-0-minor.md)** the windows-family tripwire checks only two crates, and only by 0.MINOR — Owed · hardening · fix-optimization.

**[29](./29-a-re-verified-splice-trailers-run-has-no-durable-verdict.md)** a `Re-verified:` splice trailer's run has no durable verdict — Owed · hardening · later-phase.

**[30](./30-rustsec-2026-0387-is-ignored-until-ssh-key-0-7.md)** RUSTSEC-2026-0387 is an accepted ignore until ssh-key 0.7 is stable — Owed · limitation · later-phase.

**[31](./31-the-artifact-actions-still-target-node-20.md)** the artifact actions still target Node 20 — Owed · hardening · later-phase.

**[32](./32-splice-batches-as-one-multi-patch-file.md)** splice batches as one multi-patch file per batch — Owed · design-input · cost.

**[33](./33-a-long-lived-integration-branch-takes-main-weekly.md)** a long-lived integration branch takes main weekly — Fixed · hardening · cost. Fixed: 39b2deeae02ec6833f45e5a7c6a2cb9ddd5ea022 (2026-11-09) — `docs/parallel-batch-protocol.md` §"A long-lived integration branch takes main weekly": such a branch takes main at least once a week, and sooner when main merges build, release or lockfile inputs, by merge commit. Deviation: the kickoff's "at most weekly" became "at least once a week", to follow the operator's 2026-11-06 decision that a week is the longest delay; the operator approved the wording on 2026-11-09. No pin: a prose process rule has nothing executable to splice, and there is no reminder workflow, by the operator's decision.

<!-- owed/release-readiness/t9/34: unfiled -->

**[35](./35-compose-request-does-not-refuse-a-revoked-existing-uuid.md)** `compose-request` does not refuse an `--existing` uuid the installed snapshot lists as revoked — Owed · hardening · later-phase.

**[36](./36-ci-installs-bun-with-no-integrity-check.md)** release and CI builds install bun with no integrity check — Owed · defect · medium · cost.

**[37](./37-timing-tests-fail-under-host-load.md)** five timing-bound tests fail when the host is heavily loaded — Owed · defect · low · cost.

**[38](./38-windows-ci-runner-temp-dirs-grow-without-bound.md)** the Windows CI runner's temp folder grows without bound — Owed · defect · medium · cost.

<!-- owed/release-readiness/t9/39: unfiled -->

**[40](./40-sandbox-e2e-leaves-proxd-running-after-a-panic.md)** `sandbox_e2e` leaves its proxd running when the test panics — Owed · defect · low · cost.

<!-- owed/release-readiness/t9/41: unfiled -->

<!-- owed/release-readiness/t9/42: unfiled -->

**[43](./43-the-relay-coordinator-endpoint-handshakes-before-it-refuses-a-stranger.md)** the relay's coordinator endpoint completes a stranger's handshake before it refuses it — Owed · hardening · later-phase.

<!-- owed/release-readiness/t9/44: unfiled -->

**[45](./45-the-evidence-check-cannot-see-a-proof-a-later-change-voids.md)** The evidence check cannot see a proof a later change voids — Owed · hardening · cost.

**[46](./46-store-close-may-return-with-its-files-still-open-on-windows.md)** `Store::close` can return on Windows with its SQLite files still open — Owed · limitation · cost.

**[47](./47-a-busy-slot-s-reclaim-has-no-bound.md)** A busy slot's reclaim has no bound — Fixed · hardening · later-phase. Fixed: PR #867, 312283db (2026-11-17) — candidate (b): a prune tick that finds a slot due for reclaim but its decision lock busy marks it prune-pending, every new intake on a marked slot (a member's publish and the door's) refuses as detached BEFORE it takes the decision lock, and the next tick takes the lock and reclaims it; a tick that finds the slot no longer due clears the mark; the intake reads the mark only while the slot is still due (da8d66c7), so a mark that a fill or a renewed horizon left behind refuses nothing; the bound is two ticks, provisional pending the review rounds; deviations: the mark is read outside the registry lock as a hint, and the detach is still decided under the lock; each intake's read of the mark has its own pin and splice, and the intake reads the mark as void while the slot has a live connection, as prune does (cf03ef99, #867's first review round); the two-tick bound holds when each decision in flight ends within a tick (the mark stops new intakes only). Proved to discriminate by the T9d batch at 65246aa3: the door's (slots.rs:417) by `a_slot_held_busy_at_every_tick_is_reclaimed_within_two_ticks` (S16, `door_offer` ignores the mark: `20261201-015913Z-60950-000000` MET at its predicted line), the publish path's (slots.rs:379) by `a_slot_held_busy_by_publishes_is_reclaimed_within_two_ticks` (S16p: `20261201-015921Z-61169-000000` MET at its predicted line), the still-due read by `a_mark_left_by_a_tick_during_a_fill_refuses_nothing_after_it` (S23: `20261201-020456Z-68806-000000` MET at its predicted line), and the live-connection read by `a_mark_on_a_slot_with_a_live_connection_refuses_nothing` (S26: `20261201-020507Z-69037-000000` MET at its predicted line); the agora control `20261201-015505Z-55858-000000` VIOLATED; release-readiness README, T9d's close text.

<!-- owed/release-readiness/t9/48: unfiled -->

<!-- owed/release-readiness/t9/49: unfiled -->

<!-- owed/release-readiness/t9/50: unfiled -->

<!-- owed/release-readiness/t9/51: unfiled -->

**[52](./52-the-review-checker-credits-nothing-when-git-s-hash-width-changes.md)** The PR review's coverage check credits nothing when git's hash width changes between writing and checking — Fixed · defect · moderate · cost. Fixed: PR #861, 10a77610 and 03c3e9b5 (2026-11-17) — `pinned_parts` diffs with `--full-index`, so the parts written and the parts recomputed are byte-identical whatever the object count; a log-only, numbers-only diagnostic printed to stderr right after the credit step: `part NNNN-K: first mismatching line N` for each Read part not covered and `file NNNN: K of P parts never Read` for a file no channel credited whose per-file diff had a Read, and on every run `N Reads of .review-diffs seen (D of P parts), M files credited by them`; deviation: that summary line is not this item's text ("by them", the arbiter's wording, since M counts only the per-file channel; "(D of P parts)" and the counted never-Read line, from #861's first review); pinned by `test_parts_written_at_one_hash_width_credit_when_recomputed_at_another`, the two diagnostic tests and the per-file credit tests, proved to discriminate by the T9c batch at 03c3e9b5 (control MET, S1–S10 each VIOLATED at its predicted failing tests, both frozen copies matched; release-readiness README, T9c's close text); the replay of #859's two runs credits 0 and 0 raw (no retro-certification) and 3 and 4 on the SYNTHESIZED copy; the first live proof, #859's certified `/review` delta, has not run when this closes.

**[53](./53-the-relay-door-s-debug-lines-name-no-source-address-and-have-no-retention.md)** the relay door's debug lines name no source address, and their route, switch and retention are unsettled — Owed · hardening · later-phase.

**[54](./54-on-a-macos-exfat-mount-without-ownership-the-owner-only-checks-pass-on-every-file.md)** On a macOS exFAT mount without ownership, the owner-only checks pass on every file — Owed · limitation · cost.

**[55](./55-the-reviews-report-step-depends-on-the-default-branchs-checker-and-git-settings.md)** The review's Report step depends on the default branch's checker and git settings, and three log details from #861 are loose — Owed · defect · low · cost.

<!-- owed/release-readiness/t9/56: unfiled -->

<!-- owed/release-readiness/t9/57: unfiled -->

**[58](./58-loopback-only-mesh-endpoints-also-bind-ipv6-on-every-interface.md)** loopback-only mesh endpoints also bind IPv6 on every interface — Owed · hardening · later-phase.

**[59](./59-the-relay-door-serves-one-address-family-per-config.md)** the relay door serves one address family per config — Owed · hardening · later-phase.

<!-- owed/release-readiness/t9/60: unfiled -->

**[61](./61-a-program-running-as-the-seats-own-user-can-race-the-joins-checks.md)** A program running as the seat's own user can race the join's checks and acts in the state directory — Owed · limitation · cost.

<!-- owed/release-readiness/t9/62: unfiled -->

**[63](./63-the-citation-check-does-not-cover-owed-items-or-prds.md)** the tracker's citation check does not cover owed items or PRDs, so line-range citations into the release-readiness README drift silently — Owed · hardening · cost.

**[64](./64-odin-staging-drops-tracked-files-gitignore-re-includes.md)** odin's staging drops the tracked files `.gitignore` re-includes — Owed · defect · moderate · cost.

<!-- owed/release-readiness/t9/65: unfiled -->

**[66](./66-a-hosted-relay-s-coordinator-holds-state-for-every-stranger-it-refuses.md)** a hosted relay's coordinator holds state for every stranger it refuses — Owed · hardening · later-phase.

**[67](./67-the-local-appimage-build-does-not-check-bun-or-freeze-the-lockfile.md)** the local AppImage build does not check bun against the pin or freeze the lockfile — Owed · defect · low · cost.

**[68](./68-two-hex-decoders-outside-the-join-take-a-leading-plus.md)** Two hex decoders outside the join take a leading `+` — Owed · hardening · cost.

<!-- owed/release-readiness/t9/69: unfiled -->

**[70](./70-the-daemon-reads-under-mesh-without-judging-the-folder.md)** The daemon reads and writes under `mesh` without judging the folder as itself — Owed · hardening · cost.

**[71](./71-a-mint-s-seal-check-and-its-insert-share-one-hold-by-reading-only.md)** a mint's seal check and its insert share one hold by reading only — Owed · hardening · cost.

**[72](./72-eight-owed-blocking-lines-say-both-not-an-operator-ruling-and-kept-by-one.md)** eight owed Blocking lines say both "not an operator ruling" and "kept by" one — Owed · defect · low · cost.

**[73](./73-flushcompact-s-hook-appends-undefined-and-can-match-its-own-compact-row.md)** /flushcompact's hook appends "undefined" to a bare compact and can match its own /compact row — Owed · defect · low · cost.

**[74](./74-evidence-touched-does-not-read-pins-that-only-docs-cite.md)** `evidence.mjs touched` does not read pins that only docs cite — Owed · defect · low · cost.

**[75](./75-a-census-of-pins-cited-in-closed-docs-before-the-public-release.md)** A census, before the public release, of pins cited in closed docs and edited since — Owed · hardening · cost.

**[76](./76-ci-runners-md-says-linux-app-runner-is-unset-while-the-variable-is-set.md)** ci-runners.md says LINUX_APP_RUNNER is unset while the variable is set — Fixed · defect · minor · cost. Fixed: d3a48d0fcd4965737f95a51144b98d21845194d7 (2026-11-19) — corrected the two lines of `docs/build/ci-runners.md` (:17, the `linux-app-check`/`linux-app-build` row; :49, the hlin / syn row) from "unset"; f2fc6022c0387464357f1d9e8f5a1e000709dd5d (2026-11-20) rewords them to state no live value, and narrows :94 to the `linux` job. Deviation: the workflow comment below is not fixed here; owed t9/83. No pin: the change is prose, and a sentence has nothing executable to splice.

<!-- owed/release-readiness/t9/77: unfiled -->

**[78](./78-the-firecracker-share-test-checks-bun-s-bin-with-x-only.md)** the Firecracker share test checks bun's `.bin` with `-x` only — Owed · defect · minor · cost.

**[79](./79-the-1-4-4-windows-guest-has-not-booted-on-hcs.md)** the Bun 1.4.4 Windows guest has not booted on HCS — Owed · defect · medium · cost.

**[80](./80-a-non-administrator-account-on-mjolnir-for-unelevated-hcs-runs.md)** a non-administrator account on mjolnir for unelevated HCS runs — Owed · hardening · cost.

<!-- owed/release-readiness/t9/81: unfiled -->

<!-- owed/release-readiness/t9/82: unfiled -->

**[83](./83-ci-yml-comments-name-frigg-as-the-self-hosted-app-runner-while-ci-runners-md-names-the-guest-pool.md)** ci.yml's comments name frigg as the self-hosted app runner, while ci-runners.md names the guest pool — Owed · defect · minor · cost.

**[84](./84-two-measured-cargo-update-forms-re-pick-unmoved-packages-dependencies.md)** Two measured cargo update forms re-pick unmoved packages' dependencies in the root lock — Owed · limitation · cost.

**[85](./85-the-filed-check-s-history-walk-has-two-known-limits.md)** The Filed check's history walk has two known limits — Owed · limitation · cost.

**[86](./86-a-large-review-range-cannot-certify-and-a-failed-certification-cannot-be-examined.md)** a large review range cannot certify, and a failed certification cannot be examined — Owed · limitation · cost.

**[87](./87-the-approval-runners-cap-pin-can-lose-its-race-with-the-deadline-under-load.md)** the approval runner's cap pin can lose its race with the deadline under load — Owed · defect · low · cost.

**[88](./88-key-and-join-creation-name-a-file-they-left-behind-on-some-failure-arms-not-all.md)** Key and join creation name a file they left behind on some failure arms, not all, in two copies of the approved clause — Owed · hardening · cost.

**[89](./89-proxds-helper-waiting-signing-tests-time-out-in-local-gates-under-load.md)** proxd's helper-waiting signing tests time out in local gates under load — Owed · defect · low · cost.

**[90](./90-two-closed-texts-still-say-buns-share-install-fails.md)** two closed texts still say bun's share install fails — Owed · limitation · cost.

**[91](./91-t13ss-close-text-names-a-1-4-4-stub-as-refused.md)** T13s's close text names a 1.4.4 stub as refused — Owed · limitation · cost.

**[92](./92-every-worktree-runs-the-primary-checkouts-git-hooks.md)** every worktree runs the primary checkout's git hooks — Owed · defect · low · cost.

**[93](./93-the-macs-home-directory-path-is-in-committed-files-on-main.md)** the Mac's home directory path is in committed files on main — Owed · hardening · cost.

**[94](./94-the-review-probe-ci-job-keeps-no-transcript-so-a-red-cannot-be-read.md)** the review-probe CI job keeps no transcript, so a red cannot be read — Owed · limitation · cost.

**[95](./95-a-hosted-slot-s-install-decisions-run-on-the-relay-s-runtime-workers.md)** A hosted slot's install decisions run on the relay's runtime workers — Owed · hardening · minor · cost.

**[96](./96-the-relay-door-s-four-bounds-have-no-measured-basis.md)** The relay door's six bounds have no measured basis — Owed · hardening · later-phase.

**[97](./97-the-pre-push-address-check-skips-a-range-with-no-base-messages-included.md)** the pre-push address check skips a range with no base, messages included — Owed · hardening · cost.

**[98](./98-evidence-touched-a-change-to-a-test-file-asks-no-re-verification-of-a-record-that-names-the-file-and-pins-no-function-in-it.md)** evidence touched: a change to a test file asks no re-verification of a record that names the file and pins no function in it — Owed · defect · moderate · cost.

**[99](./99-a-revocation-signed-on-the-phone-reaches-the-relay-only-when-a-person-carries-the-file-to-a-seat.md)** A revocation signed on the phone reaches the relay only when a person carries the file to a seat, and nothing confirms it — Owed · defect · medium · later-phase.

**[100](./100-two-nat-traversal-behaviours-of-the-quic-library-run-on-every-endpoint-with-no-off-switch.md)** Two NAT-traversal behaviours of the QUIC library run on every endpoint, with no off switch — Owed · defect · medium · cost.

**[101](./101-a-root-signed-snapshot-has-byte-twins-and-the-first-installed-wins.md)** A root-signed snapshot has byte twins, and the first one installed wins — Owed · defect · low · cost.

**[102](./102-installs-can-delay-the-hosted-relay-s-prune-tick.md)** Installs can delay the hosted relay's prune tick — Owed · defect · low · cost.

**[103](./103-the-shared-key-file-loader-checks-the-mode-not-the-owner.md)** The shared key-file loader checks the mode, not the owner — Fixed · defect · low · cost. Fixed: PR #867, a8efbe2e (2026-11-28) — on Unix the shared loader also refuses a key file whose owner is not the process's effective user, after the mode check, with its own error (`KeyfileError::ForeignOwner`); deviation: the item's option text accepts root too, and this does not: a root-owned file is refused for a non-root process. Proved to discriminate by the T9d batch at 65246aa3: `a_key_file_owned_by_another_user_is_refused` (T1, the owner check removed from `check_unix`: `20261201-020443Z-68538-000000` MET, 1 run, 1 failed, at its predicted line, `keyfile.rs:655`); the mesh control `20261201-015551Z-56452-000000` VIOLATED, 1 run, 1 passed. Not pinned: the one line that passes the process's real effective user to the check; the Windows arm is unchanged. Release-readiness README, T9d's close text.

**[104](./104-stranger-driven-error-lines-on-the-relay-s-https-listener-can-meet-the-journal-s-rate-limit.md)** Stranger-driven error lines on the relay's HTTPS listener can meet the journal's rate limit — Owed · defect · low · cost.

**[105](./105-membership-after-a-certificate-s-expiry-on-the-relay.md)** Membership after a certificate's expiry on the relay — Owed · defect · low · cost.

**[106](./106-the-relay-s-opt-in-event-sink-writes-on-the-runtime-s-workers.md)** The relay's opt-in event sink writes on the runtime's workers — Owed · hardening · later-phase.

<!-- owed/release-readiness/t9/107: unfiled -->

**[108](./108-the-single-mesh-run-leaves-its-relay-serving-when-the-coordinator-fails-to-start.md)** A relay client can outlive agora's relay: `run`'s start-up error, and the relay library's spawn error and shutdown — Owed · hardening · later-phase.

**[109](./109-agora-s-coordinator-drops-its-endpoint-at-shutdown-without-closing-it.md)** Agora's coordinator drops its endpoint at shutdown without closing it — Owed · hardening · later-phase.

**[110](./110-on-macos-the-key-file-check-does-not-judge-a-key-file-s-extended-access-entries.md)** On macOS, the key-file check does not judge a key file's extended access entries — Owed · defect · low · second-opinion.

**[111](./111-the-windows-key-file-check-does-not-judge-the-key-file-s-owner.md)** The Windows key-file check does not judge the key file's owner — Owed · defect · low · second-opinion.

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

**[131](./131-re-splice-the-177-cited-pins-that-changed-with-no-re-check-since.md)** Re-splice the 177 cited pins that changed with no re-check since — Owed · hardening · cost.

**[132](./132-re-point-or-annotate-the-117-cites-whose-test-moved-or-is-gone.md)** Re-point or annotate the 117 cites whose test moved or is gone — Owed · limitation · cost.

<!-- owed/release-readiness/t9/133: unfiled -->

<!-- owed/release-readiness/t9/134: unfiled -->

<!-- owed/release-readiness/t9/135: unfiled -->

<!-- owed/release-readiness/t9/136: unfiled -->

<!-- owed/release-readiness/t9/137: unfiled -->

<!-- owed/release-readiness/t9/138: unfiled -->

<!-- owed/release-readiness/t9/139: unfiled -->

<!-- owed/release-readiness/t9/140: unfiled -->

<!-- owed/release-readiness/t9/141: unfiled -->

<!-- owed/release-readiness/t9/142: unfiled -->

<!-- owed/release-readiness/t9/143: unfiled -->

<!-- owed/release-readiness/t9/144: unfiled -->

<!-- owed/release-readiness/t9/145: unfiled -->

<!-- owed/release-readiness/t9/146: unfiled -->

<!-- owed/release-readiness/t9/147: unfiled -->

<!-- owed/release-readiness/t9/148: unfiled -->

<!-- owed/release-readiness/t9/149: unfiled -->

<!-- owed/release-readiness/t9/150: unfiled -->

<!-- tracker:index:end -->
