# future/0118 — supervisor stop failures can retire a sandbox that remains live

> **Status:** Resolved
> **Kind:** defect
> **Severity:** medium
> **Resolved:** release-readiness T7 (2026-10-21) — every wall-clock arm (native Linux,
> AVF, HCS) keeps the sandbox ACTIVE after an unconfirmed stop and retries; residuals
> accepted or tracked (future/0090, owed/release-readiness/t6/04).
> **Blocking:** Was **Gate RELEASE** of the release-readiness PRD
> (docs/prds/release-readiness/README.md, hoisted 2026-10-06). The native-Linux arm was fixed
> at T7a (2026-10-12) and the macOS and Windows arms on 2026-10-21 (see the as-builts at the
> end). On an Unaddressable target the native-Linux wall-clock arm records nothing and
> retries (operator ruling 2026-10-12, "Use a) for the orphan case"); killing through the
> held pidfd is deferred to future/0239. The Windows helper-call timeout is deferred to
> future/0090 by the operator's ruling of 2026-10-21 (2026-12-23, #1051: a stop gives up after
> 90 s, and only a create and a start stay deferred; since 2026-12-26, #1117, after 120 s),
> and the native-Linux pidfd residual is an accepted risk (invariants.md §Sandboxing, the `TerminationReason` bullet).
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
When the libcontainer state loads, `handle_wall_clock` calls SIGTERM and
waits a 5 s grace; with no state it sends no SIGTERM and skips the grace.
Then it runs `destroy()`'s own `stop_container` (SIGKILL, or the
identity-checked `cgroup.kill` when the state is gone; death observed within
5 s). Only an observed death records `WallClockExceeded`.

Otherwise nothing is recorded or released: the kill failed, the init is
alive at the bound, nothing was addressable, or `/proc` is unreadable. The
entry, the egress policy, the cgroup, the state dir and the pidfd observer
all stay. The task logs one WARN from the loop; an Unaddressable stop adds
its own "NO kill issued" WARN. It retries after 10 s, doubling to a 300 s
cap, with no attempt limit, until a death is observed or `destroy()` claims.
Each attempt's waits hold the gate for at most 10 s (5 s grace plus the 5 s
kill bound).

A pidfd exit after an attempt that issued a signal (a SIGTERM or kill call
that ran, even if it errored partway) records `WallClockExceeded`. The
precedence is OOM evidence, then the wall-clock signal, then the destroy
hint, whose own test stays "the kill returned Ok". After attempts that
issued nothing, the destroy hint or `Graceful` applies (#607 R3, delta D1).
A `destroy()` between attempts owns the row. No new termination reason,
audit kind or wire field is added.

On an Unaddressable target (nothing could be signalled) the attempt is
Unconfirmed too. The operator ruled on 2026-10-12, "Use a) for the orphan
case": keep recording nothing, keep the pidfd watch and retry with a WARN,
instead of recording `Orphaned`. A kill through the held pidfd is
future/0239.

Pinned by `an_unconfirmed_wall_clock_stop_keeps_the_sandbox_active` (four
evidence shapes), `repeated_wall_clock_attempts_close_the_row_once_on_the_first_observation`,
`destroy_after_an_unconfirmed_wall_clock_stop_owns_the_row`,
`a_wall_clock_stop_after_an_unconfirmed_destroy_owns_the_row`,
`an_unaddressable_wall_clock_stop_leaves_the_row_to_destroy`,
`the_production_wall_clock_stop_reads_unavailable_proc_as_unconfirmed` and
`wall_clock_retry_backoff_table`; the live `wall_clock_terminates` covers the
confirming path. Proved to discriminate on odin by hand splice: the
finalize-on-unconfirmed fall-through restored ⇒ the first three red.

## As-built: the macOS and Windows arms (release-readiness, 2026-10-21)

As-built (release-readiness, 2026-10-21): the macOS and Windows supervisors keep a sandbox
ACTIVE after an unconfirmed stop and retry on T7a's shared backoff. On HCS a confirmed retry
releases the harness image and aborts the accept loops; on AVF a later observation records by
the ruled precedence. Deviation: the Windows timeout acceptance is deferred to future/0090 by
ruling, and the pidfd residual is accepted. Proved to discriminate by splice (finalize-on-error
restored): on mjolnir the first three HCS pins went red and the ordering pin stayed green; on
mac-dev the five AVF pins went red; the Paused-arm, sticky-sent and accept-loop splices each
turned their pins red.

The rule, its residuals and its pins are in docs/architecture/invariants.md §Sandboxing (the
`TerminationReason` bullet); the evidence record is
docs/prds/release-readiness/results/T7i.jsonl (the PRD's T7i close texts).
