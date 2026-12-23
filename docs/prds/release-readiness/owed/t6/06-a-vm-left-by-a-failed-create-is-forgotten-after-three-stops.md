# owed/release-readiness/t6/06 — A VM left by a failed create is forgotten after three stops
> **Status:** Owed
> **Kind:** defect
> **Severity:** minor
> **Owed-because:** second-opinion
> **Blocking:** After 1.0 (operator, 2026-12-22).
> **Filed:** 2026-12-21 — local review round 1 of `fix/hcs-document-keys` (owed t6/02 and t6/04); what that PR's retry leaves (rr-hcs-rowless-stop-1)

## The gap

On Windows, a sandbox create can fail after the helper has made the VM and before the row is written.
`stop_after_failed_create` (`crates/proxenos-sandbox/src/backend/native_windows_vm.rs`) then asks the
helper to stop it, up to three times. No row names the VM, so nothing asks after that. What is left:

1. Three failed stops: the VM may run, untracked, until the helper restarts. If the row's own write
   was what failed, the guest has already booted. Before PR #989 the helper closed the VM's handle here,
   which starts a teardown; nobody has measured whether that works on a VM whose terminate fails.
2. A create call that fails without a harness image asks for no stop, though a VM may have been made.
3. A stop that overtakes its VM's create in the helper gets `Ok`; the create then leaves a VM, not
   started, that nobody stops. proxd reaches this only when its create call fails midway.
4. proxd's own end releases the image's lock, and its access entry then or at the next start, with no
   confirmed stop. A create still in its stops (3 to 4.5 minutes when each times out) gets 30 s on a
   connection and none as a job, and then no `sandbox.create_failed` row is written.

## Bounds

- Read from the code, not reproduced. The three and its pauses are the startup pass's, not measured here.
- Part 1 needs three stops that all fail. No run on record shows a terminate failing on a running VM
  (t6/04). What it returns while a start is still in progress, as after a start that times out, is
  not measured.
- The create's cleanup ends the control loop, so no exec reaches that guest.
- The VM worker's own exclusive open of the image blocks a second attach while it runs.
- A create that fails after its row is written keeps the row, ACTIVE for the wall clock.
- A client that disconnects, or a job whose session closes, does not drop a create already under way.
- Since 2026-12-23 (#1051) each stop ends after 90 s if the helper does not answer, so such a helper is
  a second way into part 1; before, it held the create without end. The create and start calls before
  the stops have no such limit (`future/0090`).

## Candidate fix

At startup, before the sweep, ask the helper for the VMs it holds and stop those that no active row
names. That stops the VM of all four parts at the next proxd start. It needs a new helper request.
Also ask for the stop when a create call fails without an image (part 2), and let the helper drop the
handle on request after the last try (part 1): the image stays locked, and a teardown at least starts.
Related: `owed/release-readiness/t6/07` (a VM that does have a row) and `owed/release-readiness/t6/08`.
