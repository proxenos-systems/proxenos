# future/0085 — VM-OOM classification races systemd's scope GC, and the live test flakes on it

> **Status:** Resolved
> **Kind:** defect
> **Severity:** low
> **Resolved:** sandbox exit-path batch (2026-09-17) — NOT direction 1 or 2:
> the probe on odin (kernel 7.1.12, cgroup v2, rootless user manager) showed
> an `EPOLLPRI` watcher on the scope's `memory.events` wakes once for `max`
> and never for `oom_kill` (the kernel's `cgroup_file_notify` throttles each
> file to one wake per 10 ms and `cgroup_rm_file` cancels the deferred one;
> inotify rides the same path), a held fd reads `ENODEV` after the scope's
> rmdir, and a parked poller is not woken by removal — dead ends, recorded in
> `invariants.md` §Firecracker so nobody re-walks them. The fix: the VMM's
> scope sits in a per-VM systemd SLICE (`proxenos-vm-<hex>.slice`, implicit
> via `Slice=`), whose hierarchical `memory.events` outlives the scope's GC;
> the Firecracker supervisor samples the slice at exit and stops it on every
> exit path; reconcile stops each surviving row's slice and every empty one
> (T12 `startup_sweep_stops_only_empty_per_vm_slices`); unreadable evidence
> is typed (`OomEvidence::Unavailable`) and recorded as the `BackendError`
> suffix `; oom evidence unavailable (cgroup scope already reaped)` (direction
> 3, as the legible floor); the native-Linux supervisor samples BEFORE the
> `ExitGate` mutex and WARNs on unavailable evidence. Pinned (each proved to
> discriminate by splicing its defect back): T7
> `vmm_cgroup_spec_places_rootless_vmm_in_a_per_vm_slice`, T8
> `exit_evidence_table`, T9
> `rootless_slice_keeps_oom_evidence_after_scope_gc_and_stops_on_remove`
> (the real user manager, no KVM), T10 `classify_exit_matrix`, T11
> `supervisor_samples_oom_evidence_before_waiting_on_the_exit_gate`,
> `memory_events_parser_is_defensive`. Live proof on odin (kernel
> 7.1.12-200.fc44, load ≈ 2–3): pre-fix 1 fail / 25 runs of
> `live_vm_oom_classified_memory_limit_exceeded` (retries 0); post-fix 100 /
> 100 passes (p ≈ 0.02 by chance at the measured 4 %), then the whole live
> set 5 / 5; the PR's frigg self-hosted step is the second instrument (its
> historic rate was 3 fails in 4 tries). Residual: the native-Linux tier keeps
> its scope sample (a per-sandbox slice there needs `cgroup_belongs_to_sandbox`
> to admit a `proxenos-<id>.slice` component and is not what the live
> instrument measures). PR #331.
> **Independent review follow-up (2026-09-17):** placement and the uid-global
> sweep now share a per-uid flock, closing the implicit-slice-before-scope
> creation race. `slice_lifecycle_lock_serializes_placement_and_sweep` fails
> with either lock acquisition removed; both splices observed red on odin.
> Pre-placement failures still degrade, including lock failure without an
> `add_task` attempt. From that attempt onward, failure retains cleanup
> ownership and makes create kill/reap the VMM and remove its scope/slice.
> `placement_error_after_add_task_rolls_back_the_created_unit` injects an error
> AFTER real `add_task` creates the unit; degrading that error or omitting
> rollback makes it fail. `placement_unavailable_still_reaches_vm_configuration`
> preserves the pre-placement posture. SIGKILL + destroy hint + unavailable
> evidence keeps `Killed { 9 }` with a sandbox-attributed WARN; the tracing test
> `destroy_hint_with_unavailable_oom_evidence_warns_and_stays_killed` fails when
> the warning is suppressed. Positive observed OOM retains precedence. These
> follow-up proofs use odin's real user manager, no KVM; the original live
> measurements above are not new live runs of the follow-up tree.
> **Blocking:** Nothing. The sandbox still terminates correctly and the row is
> still written; only the *recorded reason* is wrong when the race is lost. The
> practical cost today is a flaky CI job that can red an otherwise green tree.
> **First flagged:** repo-correctness hardening integration (2026-08-19), when
> the live tier failed twice on a tree whose diff could not reach it.
> **Owner:** founder

## What was observed

`firecracker::live_vm_oom_classified_memory_limit_exceeded`
(`crates/proxenos-sandbox/tests/integration/firecracker.rs`, the
`MemoryLimitExceeded` assertion) failed on the
`linux` job's *firecracker live tier, self-hosted only* step:

```
assertion `left == right` failed: the OOM-killed VM must classify MemoryLimitExceeded
  left: BackendError("firecracker exited: signal: 9 (SIGKILL)")
 right: MemoryLimitExceeded
```

Run 32290675141 failed **both** nextest tries. A re-run of the **identical
commit** then went `TRY 1 FAIL`, `TRY 2 PASS` — so three of four attempts on
one unchanged tree failed. The test is nondeterministic, not tree-dependent.

It matters that this surfaced during an integration merge: the tree it failed on
had just taken a PR that touches **no file in `proxenos-sandbox` at all**, so a
reader without this note would reasonably suspect the merge.

## The race, which the code already documents

`fc_supervisor_task.rs`:

> on exit, the task IMMEDIATELY reads the VMM scope's `memory.events` (before any
> other await — an emptied rootless transient scope is garbage-collected by
> systemd tens of milliseconds later; the youki-accepted race posture) and a
> nonzero `oom_kill` classifies the exit `MemoryLimitExceeded` […] No cgroup or
> no OOM evidence ⇒ the 8.1 arms stand (`Graceful`/`BackendError`).

`classify_exit(status, oom_kill)` returns `MemoryLimitExceeded` **iff**
`oom_kill > 0`. Lose the race to systemd's GC and the read yields 0, so the exit
falls through to `BackendError("firecracker exited: signal: 9 (SIGKILL)")` —
exactly the observed value. Nothing distinguishes "no OOM happened" from "the
evidence was collected before I could read it".

## Why this is more than a flaky test

The same race runs in production. A real host memory-ceiling kill can be recorded
as `BackendError(…signal: 9…)` instead of `MemoryLimitExceeded`, so an operator
investigating a dead sandbox sees a generic backend failure rather than the one
fact that explains it. The sandbox is still torn down and still audited; only the
reason is wrong, which is why this is low rather than higher. The nextest `ci`
profile's single retry usually hides the CI half.

## Fix directions, in rough order of preference

1. **Observe rather than sample.** cgroup v2 supports `poll(2)` on
   `memory.events`; a watcher established at VM start records `oom_kill`
   increments as they occur, so no read has to win a race against GC. This
   removes the failure mode instead of shrinking its window.
2. **Hold the evidence open.** Keep an fd on `memory.events` from create time.
   Needs verification that a cgroup v2 file stays readable after the directory is
   removed — if it does not, this collapses back into (1).
3. **Make the ambiguity legible.** If the cgroup is gone at exit, say so —
   `BackendError("firecracker exited: signal: 9; OOM evidence unavailable (scope
   already reaped)")` — so the two cases stop being indistinguishable. This is
   strictly a mitigation and should not substitute for (1).

Do **not** "fix" it by relaxing the test's assertion: the assertion is correct,
and it is the only thing that has ever surfaced this.

Related: [`0009`](0009-rootless-concurrent-scope-creation-wedge.md) — the same
rootless systemd-scope machinery on the same runner, a different symptom.
