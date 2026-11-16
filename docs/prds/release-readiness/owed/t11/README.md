# owed/release-readiness/t11 — owed items

> **Phase:** Open

<!-- tracker:index:begin -->

**[01](./01-firecracker-destroy-check-then-kill.md)** Firecracker's destroy checks the VMM's identity, then signals, in two steps — Fixed · defect · low · later-phase. Fixed: #762 (ae813009, bc4d727d) (2026-10-26) — Firecracker `destroy` signals (`pidfd_send_signal`) and observes death (the pidfd's readability, within the unchanged 5 s bound) through a pidfd opened at spawn while proxd owns the un-`wait()`ed child; `ESRCH`, and a non-reaping `waitid(P_PIDFD)` peek that finds the VMM already exited, are the loser shape that leaves the row to the supervisor; the tier probes for pidfd support at startup (`probe_pidfd`, Linux 5.10) and is absent with a named reason without it; deviation: the kill is process-scoped, not group-scoped (the group is the VMM alone, the live `live_boot_handshake_exec_and_mac_stack` asserts one member, a jailer is the trigger), and reconcile's check-then-`killpg` window stays open because no pidfd survives a daemon restart — `owed/release-readiness/t11/02`, with the per-VM scope's `cgroup.kill` as its follow-on; residuals: an exit between the peek and the signal is still recorded as the kill, and a retry after an unconfirmed destroy whose SIGKILL later kills the VMM finds it exited (or reaped) and returns without claiming — the supervisor records `Killed { 9 }` from the hint but audits `sandbox.unexpected_termination`, not `sandbox.destroyed`, so the destroy's capability and reason are not recorded (`owed/release-readiness/t11/06`; before #762 the reaped case was the same); pinned by `destroy_signals_and_observes_the_pidfd_not_a_recycled_pid` (red under S1 signal-by-pid and S2 observe-by-pid), `destroy_of_a_reaped_vmm_leaves_the_row_to_the_supervisor` (S3: both reaped arms disabled; the `ESRCH` arm alone covers only a reap between the peek and the signal, unpinned), `a_delivered_signal_sets_the_hint_and_records_one_destroy` (S4, pidfd leak), `destroy_unwatchable_pidfd_keeps_the_entry_and_observer` (S5), `destroy_of_an_exited_unreaped_vmm_leaves_the_row_to_the_supervisor` (S6, no peek) and `tier_decision_names_every_missing_prerequisite` (S7, probe dropped from the decision), each hand-spliced on odin, plus the kernel pins `a_reaped_pidfd_refuses_the_signal_and_a_zombie_takes_it` and `probe_pidfd_passes_on_this_host`.

**[02](./02-firecracker-reconcile-check-then-killpg.md)** Firecracker's reconcile checks a survivor's identity, then signals its group, in two steps — Owed · defect · low · later-phase.

**[03](./03-native-linux-pidfd-open-unprobed.md)** native Linux needs pidfd_open but no startup probe checks it — Owed · defect · medium · later-phase.

**[04](./04-probe-pidfd-does-not-exercise-pidfd-send-signal.md)** the Firecracker pidfd probe does not exercise `pidfd_send_signal` or a pidfd's readability — Owed · defect · low · later-phase.

**[05](./05-doctor-micro-vm-probe-lacks-the-pidfd-check.md)** proxenos-doctor's micro-VM probe lacks the pidfd check — Owed · defect · low · later-phase.

**[06](./06-a-late-confirmed-destroy-is-not-audited-as-a-destroy.md)** a destroy whose kill lands after its bound is not audited as a destroy — Owed · defect · medium · later-phase.

**[07](./07-the-0155-create-rollback-orphans-on-unaddressable.md)** future/0155's create append-failure arm orphans on Unaddressable on a non-operator path — Owed · defect · medium · later-phase.

**[08](./08-a-non-death-create-rollback-leaves-an-entry-less-active-row.md)** a native Linux create rollback that observes no death leaves an ACTIVE row destroy cannot act on, with no wall-clock — Owed · defect · medium · later-phase.

**[09](./09-firecracker-0155-unconfirmed-rollback-keeps-the-pending-handshake.md)** Firecracker's future/0155 Unconfirmed create rollback keeps the sandbox's pending handshake — Owed · defect · medium · later-phase.

**[10](./10-a-sandbox-handshake-can-complete-before-its-create-succeeds.md)** a sandbox's handshake can complete before its create returns success — Owed · defect · medium · later-phase.

**[11](./11-owed-numbers-stop-at-99.md)** owed numbers stop at 99 per directory — Owed · limitation · later-phase.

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
