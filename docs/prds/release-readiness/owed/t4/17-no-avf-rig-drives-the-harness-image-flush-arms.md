# owed/release-readiness/t4/17 — No AVF rig drives the harness-image flush arms
> **Status:** Owed
> **Kind:** hardening
> **Owed-because:** later-phase
> **Blocking:** None (no gate; it holds only the AVF_HARNESS_IMAGE flip, as its Bounds say):
> Nothing for a user: both unpinned flush arms are inert while the switch is off. It is a missing
> test rig, and matters only when the flip is on the table (rr-owed-bulk-1117-1).
> **Filed:** 2026-11-03 — the AVF harness-image re-cut (#804), from its security review (unit 3, a MINOR); the release-readiness arbiter's ruling on rr-avf-harness-image-15, not the operator's (paraphrased: owed, gating the flip)

*Open question (2026-11-17, #863 review): t4/09 is Gate RELEASE and t4/15, t4/16 and t4/17 are None, though all four hold the same AVF_HARNESS_IMAGE trigger; the values are settled together at the release-readiness close.*

## The gap

Two of the AVF backend's harness-image flush arms have no pin:
- **The wall clock's flush.** `vm_supervisor_task::run` flushes the image on the first `Deadline`
  event, outside the `ExitGate` and before the stop.
- **D9's timeout arm.** `NativeMacOsVmBackend::flush_harness_images_before_exit` WARNs and goes on
  when the set outlives `EXIT_FLUSH_BOUND`.

No hermetic AVF rig passes `harness_image_flush_ids` (the supervisor rig in `native_macos_vm.rs`
always passes `None`). The live legs cover only destroy's flush (W5/W6) and D9's completing path.
A change that drops the wall clock's flush, moves it under the gate, or makes D9 wait past its
bound would leave every test green. The Windows backend has such a rig.

## Bounds

- **The AVF switch (`proxenos_sandbox::AVF_HARNESS_IMAGE`) does not turn on while this item is
  Owed.** While it is off, no product sandbox carries an image, and both arms are inert.
- What is pinned: destroy's flush (W5/W6's `late`) and D9's completing flush (its `late`, within
  `EXIT_FLUSH_BOUND`). The live D9 leg cannot tell a real flush from a slow "flush" that only
  outwaits ext4's `commit=1` and the guest's 1 s dirty expiry. A wall-clock bound cannot fix
  that: AVF's `syncfs` measured up to 636 ms (R2, P1′). The record's no-exit-flush splice proves
  the flush itself.

## Candidate fixes (unverified)

- An AVF wall-clock rig variant that passes `harness_image_flush_ids` with a scripted control
  channel. Assert the flush request arrives before the first stop attempt, and that a destroy
  that owns cleanup suppresses it.
- A D9 rig with a channel that never answers: assert the WARN and that the call returns within
  `EXIT_FLUSH_BOUND`. A scripted channel that records the flush frame also pins that D9 asks the
  guest to flush, rather than merely waiting.
