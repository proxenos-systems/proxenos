# future/0118 — supervisor stop failures can retire a sandbox that remains live

> **Status:** Open
> **Kind:** defect
> **Severity:** medium
> **Blocking:** **Gate RELEASE** of the release-readiness PRD
> (docs/prds/release-readiness/README.md, hoisted 2026-10-06). It did not block
> the sandbox exit-path batch: this is pre-existing supervisor behavior. A
> failed wall-clock stop can retire the active entry and record terminal state
> while the sandbox is still running, leaving no ordinary lifecycle handle for a
> retry.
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
