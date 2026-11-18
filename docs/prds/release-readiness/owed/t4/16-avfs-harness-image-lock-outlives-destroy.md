# owed/release-readiness/t4/16 — AVF's harness-image lock outlives destroy: VZ's lock is freed by task teardown, not under the ExitGate claimant
> **Status:** Owed
> **Kind:** defect
> **Severity:** moderate
> **Owed-because:** later-phase
> **Blocking:** None (no gate; it holds only the AVF_HARNESS_IMAGE flip, as its Bounds say):
> Nothing while the switch is off. With it on and unfixed, a relaunch right after a destroy could
> be refused "in use" (rr-owed-bulk-1117-1).
> **Filed:** 2026-11-03 — the AVF harness-image re-cut (#804), from its security review (unit 3, a MAJOR the lead verified); the release-readiness arbiter's ruling on rr-avf-harness-image-15, not the operator's (paraphrased: owed, gating the flip); severity moderate by the operator's ruling the same day

*Open question (2026-11-17, #863 review): t4/09 is Gate RELEASE and t4/15, t4/16 and t4/17 are None, though all four hold the same AVF_HARNESS_IMAGE trigger; the values are settled together at the release-readiness close.*

## The gap

On AVF, proxd holds no descriptor of the harness image after the start: the only lock on it is
the framework's own, taken when it opens the file by path. That lock is released only when the
last `Arc<Vm>` drops. The holders are `ActiveVm`, the supervisor's closures, the accept loops'
listeners, and any in-flight `StopHandle`.

`close_vm_with` (`crates/proxenos-sandbox/src/backend/native_macos_vm.rs`) runs
`supervisor.abort()` and `drop(active)` and returns `Claimed`. The framework's lock frees only
later, once the aborted tasks have dropped their references. So `destroy` returns `Ok` while the
image can still be locked. An immediate relaunch of the same recipe then meets the pre-check's
"in use by another sandbox or another proxd" (`launch.rs` does not retry).

The live pin `vm_harness_image_persists_unsynced_writes_and_holds_its_lock` polls up to 10 s for
the lock to free after destroy, rather than asserting it free on return, so it masks this.
Firecracker and HCS hold the image descriptor in proxd and close it under the gate.

A related gap: in the window between the pre-check's release and the framework's open, two
creates can both pass the pre-check. Exclusion then rests on the framework's lock, whose acquire
semantics are not pinned.
- The run-time hold is measured: a second create and a test `flock` are refused while a VM runs.
- Two framework attaches racing one file were measured once, on the first AVF branch
  (2026-10-20): its splice (b) removed the pre-check's `flock`, and the framework refused the
  second VM AT START ("The storage device attachment is invalid").
- That is one run, not a pin. The record's S6 splice re-measures it.

## Bounds

- **The AVF switch (`proxenos_sandbox::AVF_HARNESS_IMAGE`) does not turn on while this item is
  Owed.** While it is off, no product sandbox carries an image.
- The release latency after destroy is not measured. It is bounded in practice by the aborted
  tasks' teardown, and the live pin's 10 s poll has always been enough.
- proxd's own descriptor never leaks and is never closed twice, on any create exit path (security
  review, unit 3).

## Candidate fixes (unverified)

- The `ExitGate` claimant awaits the supervisor's `JoinHandle` and the `AcceptTasks` before it
  returns `Claimed`, so the last `Arc<Vm>` drops under the gate.
- Or proxd keeps the pre-check descriptor for the VM's life and closes it under the gate. That
  needs the framework's lock to coexist with proxd's.
- Or document and pin the bound: assert the lock is free within a measured bound after
  destroy's return, and make `launch.rs` wait that bound for a lock held by its own recipe's
  previous sandbox.
- With any of them, the live pin asserts the lock is free at destroy's return.
