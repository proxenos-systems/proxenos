# future/0118 — supervisor stop failures can retire a sandbox that remains live

> **Status:** Open
> **Kind:** defect
> **Severity:** medium
> **Blocking:** **Gate RELEASE** of the release-readiness PRD
> (docs/prds/release-readiness/README.md, hoisted 2026-10-06). The native-Linux arm is fixed
> (T7a, 2026-10-12; see the as-built at the end). Still open, owner the release-readiness
> coordinator: the Windows arm (`windows_uvm_supervisor_task.rs` ignores `shutdown_uvm`'s
> error; proof needs mjolnir: a helper refusal and a transport/timeout failure), the macOS arm
> (`vm_supervisor_task.rs` ignores `stop_vm_async`'s error; needs a deterministic stop seam),
> and the native-Linux pidfd arm's residual: an `AsyncFd::readable` error is treated as an exit
> without an observation. On an Unaddressable target the native-Linux wall-clock arm records
> nothing and retries (operator ruling 2026-10-12, "Use a) for the orphan case"); killing
> through the held pidfd is deferred to future/0239.
> **First flagged:** PR #331 independent review, Q5 (2026-09-17); deferred explicitly during confirmation of the exit-path fixes.
> **Owner:** founder

## What happens

The observation-and-retention rule in future/0088 applies to `destroy()`.
Three supervisor paths still finalize termination after a failed or unconfirmed
stop:

- Native Linux `supervisor_task::handle_wall_clock` ignores kill errors and the
  result of its second `wait_for_death`, then deletes container state and records
  `WallClockExceeded`. The init can still be alive, or its liveness unavailable.
- Windows `windows_uvm_supervisor_task::run` ignores the helper's
  `shutdown_uvm` error, then clears tracking and records `WallClockExceeded`.
- macOS `vm_supervisor_task::run` ignores `stop_vm_async` errors for the wall-clock
  outcome, then clears tracking and records `WallClockExceeded`. The same stop
  path is used for an unexpected paused VM.

Concrete scenario: the wall-clock deadline fires, the helper/AVF stop fails or
Linux's kill cannot be confirmed, and the supervisor retires the sandbox anyway.
An ordinary later destroy sees no active entry and cannot retry that stop. The
terminal row overstates what the daemon observed.

This is distinct from future/0086's empty container-state leak and future/0087's
missing operator-request audit. Firecracker's wall-clock arm waits for its owned
child after signalling; this note does not claim it has the same bounded-wait
fall-through defect.

## Decision and acceptance needed

Define supervisor ownership after the budget expires but stopping is unconfirmed:
retain the active entry and stop address, preserve the observer and egress policy,
and decide a bounded retry/backoff policy and how to expose the failed enforcement.
Do not create a second terminal writer or a tight deadline retry loop. Reuse the
existing termination and error representations unless a separate wire decision
is made.

Pin each backend's refusal/unconfirmed path with an injected stop failure, then
prove that the row remains active and a later observed stop closes it once. Test
supervisor-versus-destroy and repeated-enforcement orderings; splice the old
finalize-on-error behavior back and observe the tests fail. On Linux include both
a live init at the bound and unavailable `/proc` evidence. Windows must include
a helper refusal and transport/timeout failure; macOS needs a deterministic stop
error seam before claiming equivalent proof.

No supervisor stop policy is changed by the PR #331 follow-up. The maintainer
explicitly chose this separate note while confirming the destroy-path fixes.

## As-built: the native-Linux arm (release-readiness T7a, 2026-10-12)

`supervisor_task::run` is a loop over the pidfd and a wall-clock deadline.
`handle_wall_clock` SIGTERMs, waits a 5 s grace, then runs `destroy()`'s own
`stop_container` (SIGKILL, or the identity-checked `cgroup.kill` when the
state is gone; death observed within 5 s). Only an observed death records
`WallClockExceeded`. Otherwise (kill failed, init alive at the bound, nothing
addressable, `/proc` unreadable) nothing is recorded or released: the entry,
the egress policy, the cgroup, the state dir and the pidfd observer stay. The
task logs one WARN and retries after 10 s, doubling to a 300 s cap, without
limit, until a death is observed or `destroy()` claims. Each attempt holds the
gate for at most 10 s; the SIGTERM grace runs only when a SIGTERM was
attempted. A pidfd exit after an attempt that issued a signal (a SIGTERM or
kill call that ran, even if it errored partway) records `WallClockExceeded`
(OOM first; it outranks the destroy hint, whose own test stays "the kill
returned Ok"); after attempts that issued nothing, the destroy hint or
`Graceful` applies (#607 R3, delta D1). A `destroy()`
between attempts owns the row. No new termination reason, audit kind or wire
field. On an Unaddressable target (nothing could be signalled) the attempt is
Unconfirmed too: the operator ruled on 2026-10-12, "Use a) for the orphan
case", to keep recording nothing, keep the pidfd watch and retry with a WARN,
instead of `Orphaned`. A kill through the held pidfd is future/0239. Rulings P2/P4 (arbiter, operator `away`) are listed for the operator's
veto; the Unaddressable choice (record nothing, versus `Orphaned` as
`destroy()` does) is one of them.

Pinned by `an_unconfirmed_wall_clock_stop_keeps_the_sandbox_active` (four
evidence shapes), `repeated_wall_clock_attempts_close_the_row_once_on_the_first_observation`,
`destroy_after_an_unconfirmed_wall_clock_stop_owns_the_row`,
`a_wall_clock_stop_after_an_unconfirmed_destroy_owns_the_row`,
`an_unaddressable_wall_clock_stop_leaves_the_row_to_destroy`,
`the_production_wall_clock_stop_reads_unavailable_proc_as_unconfirmed` and
`wall_clock_retry_backoff_table`; the live `wall_clock_terminates` covers the
confirming path. Proved to discriminate on odin by hand splice: the
finalize-on-unconfirmed fall-through restored ⇒ the first three red.
