# owed/release-readiness/t11/01 — Firecracker's destroy checks the VMM's identity, then signals, in two steps
> **Status:** Fixed
> **Kind:** defect
> **Severity:** low
> **Owed-because:** later-phase
> **Filed:** 2026-10-25 — PR #704's delta review (run 40173522761), found while checking T11's killpg item; operator ruling rr-704-7 (2026-10-25)
> **Fixed:** #762 (ae813009, bc4d727d) (2026-10-26) — Firecracker `destroy` signals (`pidfd_send_signal`) and observes death (the pidfd's readability, within the unchanged 5 s bound) through a pidfd opened at spawn while proxd owns the un-`wait()`ed child; `ESRCH`, and a non-reaping `waitid(P_PIDFD)` peek that finds the VMM already exited, are the loser shape that leaves the row to the supervisor; the tier probes for pidfd support at startup (`probe_pidfd`, Linux 5.10) and is absent with a named reason without it; deviation: the kill is process-scoped, not group-scoped (the group is the VMM alone, the live `live_boot_handshake_exec_and_mac_stack` asserts one member, a jailer is the trigger), and reconcile's check-then-`killpg` window stays open because no pidfd survives a daemon restart — `owed/release-readiness/t11/02`, with the per-VM scope's `cgroup.kill` as its follow-on; residuals: an exit between the peek and the signal is still recorded as the kill, and a retry after an unconfirmed destroy whose SIGKILL later kills the VMM finds it exited (or reaped) and returns without claiming — the supervisor records `Killed { 9 }` from the hint but audits `sandbox.unexpected_termination`, not `sandbox.destroyed`, so the destroy's capability and reason are not recorded (`owed/release-readiness/t11/06`; before #762 the reaped case was the same); pinned by `destroy_signals_and_observes_the_pidfd_not_a_recycled_pid` (red under S1 signal-by-pid and S2 observe-by-pid), `destroy_of_a_reaped_vmm_leaves_the_row_to_the_supervisor` (S3: both reaped arms disabled; the `ESRCH` arm alone covers only a reap between the peek and the signal, unpinned), `a_delivered_signal_sets_the_hint_and_records_one_destroy` (S4, pidfd leak), `destroy_unwatchable_pidfd_keeps_the_entry_and_observer` (S5), `destroy_of_an_exited_unreaped_vmm_leaves_the_row_to_the_supervisor` (S6, no peek) and `tier_decision_names_every_missing_prerequisite` (S7, probe dropped from the decision), each hand-spliced on odin, plus the kernel pins `a_reaped_pidfd_refuses_the_signal_and_a_zombie_takes_it` and `probe_pidfd_passes_on_this_host`. (2026-12-22, appended, ruling rr-late-destroy-plan-1: the supervisor now audits that exit by the `ExitGate` rule in invariants.md: as `sandbox.destroyed`, with the capability and reason of the destroy whose kill was delivered first, when the hint decides the reason.)

## The gap

The rule this touches: CLAUDE.md's checklist bullet "kills are ALWAYS
cgroup-scoped AND the cgroup is identity-checked — never a raw `kill(pid)`,
and never a path merely derived from a possibly-recycled PID". Its full text
is in `docs/architecture/invariants.md` §Sandboxing, which says Firecracker
never kills at a recycled PID (the Firecracker reconcile bullet) and that
"Destroy checks the handle starttime before signalling".

At the commit that files this item, `destroy` in
`crates/proxenos-sandbox/src/backend/firecracker.rs` makes two separate
calls:
- it checks the VMM's identity (`identity_matches_checked`, :1609): the PID
  is alive and its `/proc/<pid>/stat` start time equals the one recorded at
  spawn;
- it signals the process group with a bare `killpg_sigkill` (:1627).

Holding the per-sandbox gate between the two does not stop a reap. The
supervisor's spontaneous-exit arm waits on the child inside its `select!`
without taking the gate (`fc_supervisor_task.rs:222-223`; the comment at
:286 says so). If the VMM exits on its own after the check, the supervisor
can reap it. A process that then reuses that PID as a process-group leader
would receive the signal. The comment at `firecracker.rs:1625` ("Identity
held under the gate") claims more than the code holds.

The window is a few synchronous instructions with no `await` between the
two calls, so it needs the PID space to wrap inside it. That is why the
severity is low.

`reconcile_at_startup` has the same shape for daemon-restart survivors:
`killpg_if_identity_matches` (:322, called at :1725) checks, then signals.
No child handle or pidfd survives a daemon restart, so a pidfd fix for
`destroy` leaves reconcile's window open.

This narrows a closed claim. byzantion/phase-8 ledger 8
(`docs/prds/byzantion/phase-8-firecracker-microvm.md`) says
reconcile verifies identity and then kills, "never a raw `kill(pid)` at a
recycled PID", and `docs/prds/byzantion/results/M8.5.jsonl` records the
reap as "the identity-checked killpg". Both describe the check and the
signal as one guarantee, though they are two steps. The closed phase docs
are left as they are. The fix PR carries any correction note.

`destroy` then confirms death with `wait_for_death(handle.pid,
DESTROY_KILL_BOUND)` (:1631; `supervisor_task.rs:715`). It polls
`pid_alive` on the bare PID every 50 ms for up to the whole bound, with no
identity check. That window is seconds, not instructions. Its direction is
fail-safe. If the supervisor reaps the VMM and the PID is reused while it
polls, the new process reads as alive. `destroy` then returns "destroy
unconfirmed" and the row stays ACTIVE: no false death claim, and no second
signal.

The other kill sites are not affected. The create rollbacks (:982, each
followed by `child.wait()`) and the wall-clock arm
(`fc_supervisor_task.rs:278`) hold the child before it is reaped, so its
PID cannot have been recycled.

## Candidate fixes

Owner: release-readiness T7 (linux-parity), the track for the Linux
sandbox fixes. Firecracker runs on Linux only, and the fix needs the odin
gate.

- **`destroy`:** take a pidfd at spawn (`pidfd_open`), keep it in
  `ActiveVm`, and signal through it (`pidfd_send_signal`). A pidfd names
  that one process even after its PID is reused. Observe death through
  the same pidfd (it polls readable on exit), not `wait_for_death` on the
  bare PID. Sized read-only by the
  arbiter session at about 40–60 lines, Linux-only, so it needs the odin
  gate.
  - It signals the process, not the group. Keeping the group kill means
    checking the pidfd and then calling `killpg`, which leaves a smaller
    window.
  - It changes what `invariants.md` says ("Destroy checks the handle
    starttime before signalling", and the identity-checked process-group
    kill), so the fix PR carries a normative wording line for the
    operator.
- **Reconcile:** where the per-VM cgroup exists, kill through its
  `cgroup.kill`. This is identity-safe when the cgroup path is checked the
  way the native-Linux reconcile checks it (`reconcile_kill_target`).
  Otherwise keep today's check-then-signal and record that residual window.
- **Comments:** correct `firecracker.rs:318-320`, :1625 and
  `fc_supervisor_task.rs:273-277` in the same change.
