# owed/release-readiness/t11 — owed items

> **Phase:** Open

<!-- tracker:index:begin -->

**[01](./01-firecracker-destroy-check-then-kill.md)** Firecracker's destroy checks the VMM's identity, then signals, in two steps — Fixed · defect · low · later-phase. Fixed: #762 (ae813009, bc4d727d) (2026-10-26) — Firecracker `destroy` signals (`pidfd_send_signal`) and observes death (the pidfd's readability, within the unchanged 5 s bound) through a pidfd opened at spawn while proxd owns the un-`wait()`ed child; `ESRCH`, and a non-reaping `waitid(P_PIDFD)` peek that finds the VMM already exited, are the loser shape that leaves the row to the supervisor; the tier probes for pidfd support at startup (`probe_pidfd`, Linux 5.10) and is absent with a named reason without it; deviation: the kill is process-scoped, not group-scoped (the group is the VMM alone, the live `live_boot_handshake_exec_and_mac_stack` asserts one member, a jailer is the trigger), and reconcile's check-then-`killpg` window stays open because no pidfd survives a daemon restart — `owed/release-readiness/t11/02`, with the per-VM scope's `cgroup.kill` as its follow-on; residuals: an exit between the peek and the signal is still recorded as the kill, and a retry after an unconfirmed destroy whose SIGKILL later kills the VMM finds it exited (or reaped) and returns without claiming — the supervisor records `Killed { 9 }` from the hint but audits `sandbox.unexpected_termination`, not `sandbox.destroyed`, so the destroy's capability and reason are not recorded (`owed/release-readiness/t11/06`; before #762 the reaped case was the same); pinned by `destroy_signals_and_observes_the_pidfd_not_a_recycled_pid` (red under S1 signal-by-pid and S2 observe-by-pid), `destroy_of_a_reaped_vmm_leaves_the_row_to_the_supervisor` (S3: both reaped arms disabled; the `ESRCH` arm alone covers only a reap between the peek and the signal, unpinned), `a_delivered_signal_sets_the_hint_and_records_one_destroy` (S4, pidfd leak), `destroy_unwatchable_pidfd_keeps_the_entry_and_observer` (S5), `destroy_of_an_exited_unreaped_vmm_leaves_the_row_to_the_supervisor` (S6, no peek) and `tier_decision_names_every_missing_prerequisite` (S7, probe dropped from the decision), each hand-spliced on odin, plus the kernel pins `a_reaped_pidfd_refuses_the_signal_and_a_zombie_takes_it` and `probe_pidfd_passes_on_this_host`.

**[02](./02-firecracker-reconcile-check-then-killpg.md)** Firecracker's reconcile checks a survivor's identity, then signals its group, in two steps — Owed · defect · low · later-phase.

**[03](./03-native-linux-pidfd-open-unprobed.md)** native Linux needs pidfd_open but no startup probe checks it — Owed · defect · medium · later-phase.

**[04](./04-probe-pidfd-does-not-exercise-pidfd-send-signal.md)** the Firecracker pidfd probe does not exercise `pidfd_send_signal` or a pidfd's readability — Owed · defect · low · later-phase.

**[05](./05-doctor-micro-vm-probe-lacks-the-pidfd-check.md)** proxenos-doctor's micro-VM probe lacks the pidfd check — Owed · defect · low · later-phase.

**[06](./06-a-late-confirmed-destroy-is-not-audited-as-a-destroy.md)** a destroy whose kill lands after its bound is not audited as a destroy — Owed · defect · medium · later-phase.

**[07](./07-the-0155-create-rollback-orphans-on-unaddressable.md)** future/0155's create append-failure arm orphans on Unaddressable on a non-operator path — Fixed · defect · medium · later-phase. Fixed: PR #773, bcc098b5, f9878d74 and e3f866fc (2026-10-29) — merged 8265f17c; the item's first candidate fix, as the Shipped section below states: `close_with_stop` takes a `CloseFor`, and create's future/0155 rollback (`roll_back_failed_append`) passes `CreateRollback`, so on Unaddressable it claims nothing, tears nothing down and keeps the row ACTIVE with its entry and both dirs for its supervisor and wall clock, while `destroy()` still orphans; the rollback forfeits the pending handshake before the stop; deviation: none. Pinned by `backend::native_linux::tests::an_unaddressable_create_rollback_keeps_the_sandbox_for_its_supervisor` (`proxenos-sandbox`, `cfg(target_os = "linux")`), proved to discriminate on odin (record T13s) in a tree that equals main 024850cb at every path outside `.claude/` and `.codex/` (the staged tree, compared at 17:31 PST after both runs, with the splice reversed and the base sha confirmed, read MISMATCH: those folders' 33 tracked paths were not staged; the tree at run time is inferred from that comparison and the staging, not measured then; `results/transcripts/T13s/odin/treecheck/`; owed/release-readiness/t9/64): splice A (`8181d91492bb35aa`, the rollback passes `CloseFor::Destroy`) discriminate `20261118-011102Z-2828988-000000` MET, 1 selected / 1 failed, first at `native_linux.rs:4958` (the caller's "may still be running" suffix missing); control `20261118-011016Z-2814289-000000` VIOLATED, 1 selected / 1 passed. The odin tree has no `.git` (staged as remote-gate stages it), so neither run records a head or a dirty flag, and `proof_table_check.py` v6.3 reads DIFF on exactly those fields (and the index pair that follows from them), every other field matching: the rows are read row by row; the patch was applied there at the spliced sha recorded on mac-dev and reversed to the base sha. A first odin attempt read instrument_error (cargo-nextest not on PATH: the toolchain env was not sourced), kept in the record. Residuals as the Shipped section states (the live create path is not driven on Unaddressable; owed t11/09 and t11/10).

**[08](./08-a-non-death-create-rollback-leaves-an-entry-less-active-row.md)** a native Linux create rollback that observes no death leaves an ACTIVE row destroy cannot act on, with no wall-clock — Owed · defect · medium · later-phase.

**[09](./09-firecracker-0155-unconfirmed-rollback-keeps-the-pending-handshake.md)** Firecracker's future/0155 Unconfirmed create rollback keeps the sandbox's pending handshake — Owed · defect · medium · later-phase.

**[10](./10-a-sandbox-handshake-can-complete-before-its-create-succeeds.md)** a sandbox's handshake can complete before its create returns success — Owed · defect · medium · later-phase.

**[11](./11-owed-numbers-stop-at-99.md)** owed numbers stop at 99 per directory — Fixed · limitation · later-phase. Fixed: 0a29584114c4bf95dd2429e016d83f72fbceebab (2026-11-20) — owed numbers run to three digits: an owed item's filename, H1 and cited id take two digits, then three from 100 to 999, never a zero-padded three-digit spelling (`OWED_NUM` in `tools/tracker/tracker.mjs`); the index ceiling clamps at 999; a dir's files sort by number, so `triage` lists 99 before 100; the tracker README states the number rule and filing by the track that owns the subject; the eight owed-number patterns (`\d{2}`) in the release-readiness evidence registry take the same number (485c6d5d3edbd9f6ee909b13438f1dcdec749ff4); deviation: commit 1 also registers the `owed-table` suite in `panoptest.toml` and adds the placeholders 100 to 110 to t13's generated index; pinned by `tools/tracker/owed.test.mjs`'s "names: 2- and 3-digit IDs, the H1 matches the filename and the dir", "the index ceiling clamps at 999", "a 3-digit item sorts after 99, in the index and in triage", "a future's Origin may name a 3-digit owed item" and "OWED_NUM accepts two digits, or three from 100", proved to discriminate by panoptest's `owed-table` suite at 0a295841, the failing tests and counts named from each run's node test output: splice S1 (`e4436cef82b9f338`) `20261120-203956Z-56541-000000` VIOLATED, 2 of 20 failed (the ceiling, the sort); S2 (`55b02c64b13d7f63`) `20261120-204000Z-57651-000000` VIOLATED, 4 failed (names, ceiling, sort, Origin); S3 (`0d0af705b929c7cc`) `20261120-204004Z-58719-000000` VIOLATED, 2 failed (names, OWED_NUM); S4 (`61550208c8f5e1fd`) `20261120-204009Z-59802-000000` VIOLATED, 2 failed (names, OWED_NUM); S5 (`9856968ae6892013`) `20261120-204013Z-61009-000000` VIOLATED, 1 failed (Origin); S6 (`72d9148e480ebc45`) `20261120-204017Z-62052-000000` VIOLATED, 4 failed (names, ceiling, sort, Origin); S7 (`ca47eb83d12a6bee`) `20261120-204021Z-63129-000000` VIOLATED, 1 failed (the sort); control `20261120-203952Z-55482-000000` MET, 20 of 20 passed; the evidence tool reads such an id whole (85cbb50e39c065d0d6f94d8ec5c838c1796f736a): its lost-item check matches each listed line to a scraped item by position, not by id, so a pattern that tries its two-digit arm first keeps a three-digit item; deviation: 85cbb50e changes `tools/evidence/evidence.mjs`, outside the tracker's own files under `tools/tracker/`; pinned by two `evidence-self-test` cases, (i) a two-digit-first pattern whose three-digit item builds and validates and (ii) a two-digit pattern whose lost three-digit line is refused beside a real item named by its prefix, proved to discriminate by panoptest's `evidence-self-test` suite at 85cbb50e: splice S-F1 (`9640dbca6be0fb64`) `20261121-000154Z-42018-000000` VIOLATED, its error naming both (i) and (ii); control `20261121-000137Z-34874-000000` MET, the self-test printing "103 mutations are refused"; the review's fixes 52a48613 and 4e56fc37 name both widths in the filename and H1 refusals, pinned in `tools/tracker/owed.test.mjs`'s "names" test by S-F4 (`aede6221e5ab4f9f`) and S-F5 (`fb3b95a4ac638d22`); 10d7bd51, a0631895 and c6e28db5 change the evidence self-test's closing line and its third-PRD cleanup; re-proved at c6e28db5, each splice applied unchanged or, where its context had moved, re-targeted with the same changed lines as S2r (`a3632e5cef68574a`), S3r (`cdbace52acc99638`), S4r (`891613a55b1a6ded`), S5r (`f990336cb014aaa0`) and S6r (`5fbe7ac9c8ba958a`): on `owed-table` S1 `20261121-074105Z-51075-000000`, S2r `20261121-074245Z-60929-000000`, S3r `20261121-074249Z-61977-000000`, S4r `20261121-074253Z-63120-000000`, S5r `20261121-074257Z-64184-000000`, S6r `20261121-074302Z-65234-000000`, S7 `20261121-074109Z-52157-000000`, S-F4 `20261121-074114Z-53213-000000` and S-F5 `20261121-074118Z-54269-000000`, and on `evidence-self-test` S-F1 `20261121-074122Z-55364-000000`, each VIOLATED, S1 to S7 and S-F1 with the same failures as their first runs above, S-F4 and S-F5 failing the "names" test; controls `20261121-074051Z-43073-000000` (`owed-table`) and `20261121-074055Z-44108-000000` (`evidence-self-test`) MET.

<!-- owed/release-readiness/t11/12: unfiled -->

<!-- owed/release-readiness/t11/13: unfiled -->

<!-- owed/release-readiness/t11/14: unfiled -->

<!-- owed/release-readiness/t11/15: unfiled -->

<!-- owed/release-readiness/t11/16: unfiled -->

<!-- owed/release-readiness/t11/17: unfiled -->

<!-- owed/release-readiness/t11/18: unfiled -->

<!-- owed/release-readiness/t11/19: unfiled -->

<!-- owed/release-readiness/t11/20: unfiled -->

<!-- owed/release-readiness/t11/21: unfiled -->

<!-- owed/release-readiness/t11/22: unfiled -->

<!-- owed/release-readiness/t11/23: unfiled -->

<!-- owed/release-readiness/t11/24: unfiled -->

<!-- owed/release-readiness/t11/25: unfiled -->

<!-- owed/release-readiness/t11/26: unfiled -->

<!-- owed/release-readiness/t11/27: unfiled -->

<!-- owed/release-readiness/t11/28: unfiled -->

<!-- owed/release-readiness/t11/29: unfiled -->

<!-- owed/release-readiness/t11/30: unfiled -->

<!-- tracker:index:end -->
