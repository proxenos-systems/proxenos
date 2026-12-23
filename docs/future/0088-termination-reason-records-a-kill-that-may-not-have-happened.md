# future/0088 — `destroy()` records `Killed { signal: 9 }` whether or not either kill path worked

> **Status:** Resolved
> **Kind:** defect
> **Severity:** medium
> **Resolved:** sandbox exit-path batch (2026-09-17), ruling D2 (operator-decided
> 2026-09-16): a `destroy()` records a terminal row ONLY on an observation, on
> all four backends, with no new `TerminationReason` variant. Native Linux
> classifies its own stop (`classify_destroy`): Dead (kill call attempted AND
> `wait_for_death(init_pid, 5 s)` observed the init dead or zombie) ⇒
> `Killed { 9 }`; Unaddressable (libcontainer state absent AND
> `reconcile_kill_target` refuses the pid's cgroup — nothing signalled) ⇒
> `Orphaned`, one WARN; Unconfirmed (kill attempted, init still alive at the
> bound or death observation unavailable) ⇒ nothing recorded, `Err("destroy unconfirmed …")`, the active entry + cgroup +
> state dir retained for the retry. Ownership (`destroy_owns_cleanup`) is claimed
> AFTER the observation; the new `ExitGate.destroy_signalled` is a reason HINT
> only, set under the gate only after a successful kill call, so a supervisor
> that observes the exit after an unconfirmed destroy
> records `Killed { 9 }` (OOM still first). The `/proc/<pid>` existence poll
> became the zombie-aware `wait_for_death` (a reparented zombie kept the entry, so
> the old poll burned its 5 s on every successful kill). Windows and macOS
> consult `shutdown_uvm` / `stop_vm_async` before claiming (Err ⇒ no claim, the
> supervisor stays alive as the observer, row ACTIVE); Firecracker checks the
> handle's identity before claiming (a reaped VMM ⇒ `Ok` without claiming — the
> supervisor records the real exit) and otherwise `killpg` + `wait_for_death`.
> Pinned (each proved to discriminate by splicing its defect back on odin /
> mjolnir): T12 `classify_destroy_table`, T13 `wait_for_death_is_zombie_aware`,
> T14 `destroy_completes_host_teardown_when_libcontainer_state_is_gone` (the
> `Orphaned` row), T15 `destroy_unconfirmed_keeps_the_sandbox_active_and_a_retry_succeeds`,
> T16 `supervisor_records_killed_after_an_unconfirmed_destroy` +
> `supervisor_records_graceful_when_no_destroy_signalled` (both orderings), T17
> `destroy_keeps_the_uvm_active_when_shutdown_fails_and_a_retry_succeeds`
> (Windows), the two `destroy_signalled` rows of `classify_exit_matrix`
> (Firecracker); `exit_gate_admits_exactly_one_terminal_writer` unchanged and
> green. Platform proofs: the native-Linux and Firecracker (fake-VMM) round-trips
> and the AVF live round-trip each assert `Killed { 9 }`. macOS: Ok-path
> live-proven, Err-path shape-identical to the Windows arm (T17), not
> hermetically pinned (no `ActiveVm` constructor, no hook into
> `VZVirtualMachine.stop`). Q1 (a new variant) and Q3 (`Killed` = "executed")
> rejected — `invariants.md` §Sandboxing. PR #331.
> *Note (2026-10-26, `owed/release-readiness/t11/01`, PR #762):* Firecracker's
> destroy no longer checks the handle's identity or uses `killpg` +
> `wait_for_death`: it signals and observes the VMM through a pidfd taken at
> spawn, and a VMM already exited (`ESRCH`, or the non-reaping `waitid` peek)
> is the `Ok`-without-claiming loser shape. The three Firecracker pins cited
> below were renamed to match (rename only).
> **Independent review (2026-09-17):** unreadable or malformed `/proc` is
> unavailable evidence, not death or an already-reaped Firecracker identity.
> `comm` is parsed as bytes, so a non-UTF-8 process name remains observable.
> Native destroy retains tracking and libcontainer state on that error;
> Firecracker returns an unconfirmed error before claiming. Its group-kill
> primitive now returns the syscall result, and a failed signal sets no hint.
> The accepted failed-kill + observed-corpse ruling is unchanged.
> Pinning tests: `unavailable_proc_stat_is_not_death`,
> `proc_stat_accepts_non_utf8_process_names_and_rejects_malformed_fields`,
> `destroy_unreadable_proc_keeps_the_sandbox_active`,
> `unavailable_vmm_identity_is_not_a_reaped_process`,
> `destroy_unwatchable_pidfd_keeps_the_entry_and_observer`,
> `a_refused_signal_does_not_label_a_later_exit_as_destroyed`, and
> `a_delivered_signal_sets_the_hint_and_records_one_destroy`.
> T15 and both T16 orderings now register an actual egress policy, pinning
> retention on unconfirmed destroy and release on retry/supervisor cleanup.
> Hand-spliced proofs on odin: read errors collapsed to absence; UTF-8 required
> for `comm`; identity errors collapsed to mismatch (helper and destroy wiring);
> hint set unconditionally or never set; policy unregistered before the active
> lookup or not released by host teardown. Each corresponding test failed,
> then passed after restoration. The signed commits name the exact tests and
> gate runs; no dependency, reason variant, codec string or IPC code was added.
> **Review follow-up (2026-09-17):** Firecracker spontaneous child-wait errors
> now use a distinct private outcome and record
> `BackendError("firecracker wait failed: …")`, exit code -1. `failed_child_wait_is_backend_error` exercises the same
> wait-result conversion and classification as the supervisor; substituting a
> default successful status for the wait error fails the test. This is a pure
> injected-result proof, not a reproduced production child-reaper collision.
> The accepted corpse ruling is unchanged. Pre-existing supervisor stop-failure
> retirement is explicitly deferred to future/0118; CLAUDE.md's summary wording
> is maintainer-owned and is not edited by this review.
> **Blocking:** A failed kill/delete can leave a confined payload running after
> its active entry and persisted row have been retired. The daemon then has no
> ordinary lifecycle handle for that process, in addition to recording a false
> `Killed { signal: 9 }` reason.
> **First flagged:** repo-correctness hardening, the pre-merge review round
> (2026-08-20).
> **Owner:** founder

## What happens

`NativeLinuxBackend::destroy` writes
`mark_sandbox_terminated(.., TerminationReason::Killed { signal: 9 })`
unconditionally. Above it, both kill routes are best-effort and neither result
is consulted:

- `Container::load(..)` ⇒ `container.kill(SIGKILL, true)` — result discarded
  (`let _ =`), then a bounded wait for `/proc/<pid>` to disappear that may time
  out, then `container.delete(true)` — also discarded.
- `Container::load` fails ⇒ the identity-checked `cgroup.kill` fallback, whose
  write error is logged at WARN and then ignored.

So a `destroy` that killed nothing — including a failed libcontainer kill/delete
or libcontainer state gone AND `reconcile_kill_target` returning `None`
(identity mismatch, or the cgroup path absent) — records the same `killed:9` as
one that worked. Because `destroy` also removes the active entry and proceeds to
the terminal row write, a failed kill can leave a still-running, confined
payload untracked by the ordinary runtime lifecycle.

## Why it is worth a note

This is the opposite posture from the Windows reconcile decision taken in the
same review round, where a shutdown that could not be confirmed leaves the rows
ACTIVE precisely so the metadata never claims something the daemon did not
observe. The two paths disagree about whether an unconfirmed teardown may be
recorded as a completed one.

The Linux observation signal is weaker than the Windows one — the container's init is a
grandchild the daemon cannot `wait()` (the observation-based-`TerminationReason`
invariant), so `destroy` genuinely cannot confirm death the way the helper's
`ShutdownUvm` reply can. That is an argument for the record being *approximate*,
not for it being *unconditional*.

Superseded in part by release-readiness `t7/03`, 2026-12-23 (ruling
rr-1041-words-1): the init is the daemon's own child, not a grandchild, and could
be waited for; the daemon does not do it (`owed/release-readiness/t7/31`).
`destroy` has recorded only what it observed since this note was resolved.

## What to decide

1. Whether the fallback arm should record something weaker than `killed:9`
   when `reconcile_kill_target` returned `None` — the row is being terminated
   on an operator's say-so, and `Killed` is an observation-shaped reason.
   `TerminationReason` is an append-only discriminant set, so a new variant is
   a wire decision.
2. Whether a failed teardown must retain enough active/identity state for a
   later retry, rather than allowing the process to become untracked.
3. Or whether `Killed { signal: 9 }` should be read as "destroy was executed",
   not "a kill was observed to land" — in which case the invariant text should
   say that, since `TerminationReason` is documented as observation-based. That
   ruling alone would not resolve the possible live-process leak.

This needs a lifecycle ruling, not only a wording patch, which is why it remains
deferred rather than changing the Linux destroy path in this branch.
