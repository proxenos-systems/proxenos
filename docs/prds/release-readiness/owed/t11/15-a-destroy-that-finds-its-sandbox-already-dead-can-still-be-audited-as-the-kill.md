# owed/release-readiness/t11/15 — A destroy that finds its sandbox already dead can still be audited as the kill (AVF, native Linux)

> **Status:** Owed
> **Kind:** defect
> **Severity:** low
> **Owed-because:** second-opinion
> **Blocking:** None (operator, 2026-12-22)
> **Filed:** 2026-12-22 — the second local review of `owed/release-readiness/t11/06`'s fix; number assigned by the orchestrator

## The gap

A sandbox ends by itself, and a destroy arrives at almost the same moment. On two tiers that destroy can still close
the row as `Killed { 9 }` and audit `sandbox.destroyed` with its own capability and reason, though it stopped nothing.

- **AVF.** The stop goes out, and AVF's handler answers it with an error. `VZVirtualMachine.h` says that this happens
  when the guest stopped first. `proxenos-avf`'s `settled` (`crates/proxenos-avf/src/vm.rs`) then reads the VM's state,
  and a VM that reads `Stopped` counts as a confirmed stop (rr-avf-port-s1-2, decision 2), so `destroy()` claims the
  row. A completion that was lost takes the same path.
- **Native Linux.** `destroy()` does not look at the init before it kills. If the init has just ended by itself and the
  supervisor does not hold the `ExitGate` yet, `stop_container` sees it dead, `classify_destroy` reads `Dead`
  (`crates/proxenos-sandbox/src/backend/native_linux.rs`), and the destroy claims the row. That a dead init counts as
  killed, whatever the kill returned, is `future/0088`'s accepted ruling.

Firecracker looks first: its `waitid` peek hands a VMM that already exited to the supervisor.

AVF has a third case, where the sandbox runs on after the destroy: a stop refused late (the last point of Bounds).

## Bounds

- Rare: in the first two cases the sandbox must end by itself in the short time before the destroy sees it; the third
  needs a stop that AVF leaves unanswered for 12 s and then refuses.
- In the first two cases the sandbox is gone, the row is closed and nothing leaks. In the third it runs on, its row
  active. Somebody did ask for the destroy; what is wrong is the cause: the log says killed, not the sandbox's own exit.
- The first two cases are older than `owed/release-readiness/t11/06`'s fix. That fix changes only what a supervisor
  records.
- `future/0087` is the opposite case: the supervisor wins, and the destroy leaves no trace.
- **The third case: AVF, a stop nobody heard the end of.** When AVF's handler has not answered inside the 12 s budget,
  `destroy()` gives up and drops the stop's handle, and the stop counts as delivered (`record_destroy_stop`,
  `native_macos_vm.rs`). If AVF then answers with an error and the VM runs on, a later exit of its own is still
  recorded as that destroy's kill, unless something that outranks the hint decides the reason. The exit can come long
  after the destroy. Whether a handler can take 12 s at all is unmeasured (`owed/release-readiness/t13/43`).

## Candidate fix

Unverified. Each changes a ruling in force, so each needs a new one first.

- **AVF:** let `settled` say that the stop failed on a VM that reads `Stopped`, and read it as
  `StopOutcome::ObservedStopped`, as the guard's own observation is. Then the supervisor records the exit. The wall
  clock's stop would take the same path, so its reason in that case would no longer be `WallClockExceeded`.
- **Native Linux:** look at the init under the gate before the kill, and leave an init that is already dead to the
  supervisor, as Firecracker does. An exit between that look and the kill would still be recorded as the kill.
- **AVF, the third case:** keep the stop's handle after the timeout. If AVF then answers with an error, take back,
  under the gate, the record that this destroy left. A later exit then names no destroy, as after an error that was
  heard in time. This changes rr-late-destroy-plan-1, decision 4: a stop whose wait ran out counts as delivered.
