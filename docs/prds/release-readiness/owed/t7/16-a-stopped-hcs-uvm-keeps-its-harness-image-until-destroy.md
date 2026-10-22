# owed/release-readiness/t7/16 — A stopped HCS UVM keeps its harness image until destroy
> **Status:** Owed
> **Kind:** defect
> **Severity:** minor
> **Owed-because:** later-phase
> **Filed:** 2026-10-20 — the harness-image build (PR A), its HCS live legs on mjolnir; filed on the release-readiness arbiter's away-mode ruling the same day, not the operator's (paraphrased: file it, don't build it)

## The gap

The Windows HCS backend never observes a UVM that stops on its own: its supervisor has the
wall-clock arm only, and the spontaneous-exit arm was deferred at v1.0/M12.4–M12.5
(`crates/proxenos-sandbox/src/backend/windows_uvm_supervisor_task.rs`). Measured on mjolnir
(2026-10-20): after a guest reset (`sysrq b`, and the document's `StopOnReset`) the UVM stopped,
but the sandbox row stayed ACTIVE and the control channel still read live for 40 s. With a harness
image, the image's lock and the per-VM ACE (`HarnessImageHold`) stay held until an explicit
destroy, so a relaunch of the recipe is refused "in use" meanwhile. The missing arm is
pre-existing; the held image is this build's consequence.

## Bounds

- A destroy releases everything: the helper reports the stopped UVM as already gone, the hold is
  dropped and the ACE revoked.
- The wall clock closes the row at its deadline.
- Related: `owed/release-readiness/t6/04` (how the helper reports a stop), `owed/release-readiness/t7/11`.

## Candidate fixes (unverified)

- An HCS exit-notification watcher (`HcsSetComputeSystemCallback` in the helper, relayed to the
  daemon), closing the row as the other backends' spontaneous-exit arms do.
- Or a liveness poll of the compute system's state in the supervisor.
