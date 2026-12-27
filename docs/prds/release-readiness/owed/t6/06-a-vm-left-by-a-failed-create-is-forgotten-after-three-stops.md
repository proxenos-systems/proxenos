# owed/release-readiness/t6/06 — A VM left by a failed create can be left running or never started
> **Status:** Owed
> **Kind:** defect
> **Severity:** minor
> **Owed-because:** second-opinion
> **Blocking:** After 1.0 (operator, 2026-12-22).
> **Filed:** 2026-12-21 — local review round 1 of `fix/hcs-document-keys` (owed t6/02 and t6/04); what that PR's retry leaves (rr-hcs-rowless-stop-1)

## The gap

On Windows, a sandbox create can fail after the helper has made the VM and before the row is written.
`stop_after_failed_create` (`crates/proxenos-sandbox/src/backend/native_windows_vm.rs`) then asks the
helper to stop it. No row names the VM, so no `destroy()` can. What is left:

1. Fixed 2026-12-23 (#1051, rr-failed-create-stop-1): a task now goes on asking after three failed stops.
2. A create call that fails without a harness image asks for no stop, though a VM may have been made.
3. A stop that overtakes its VM's create in the helper gets `Ok` while Windows does not list the VM yet; the create
   then leaves a VM, not started, that nobody stops. Once Windows lists it, the stop ends it by its id, and the helper
   may keep the dead VM's entry until it restarts. proxd reaches this only when its create call fails midway.
4. proxd's own end releases the image's lock, and its access entry then or at the next start, with no
   confirmed stop, and ends the asking of part 1: the VM may run, untracked, until the helper restarts, or
   longer, after a restart of `vmcompute`. A create still in its first three stops (5 to 6 minutes when each times
   out) gets 30 s on a connection and none as a job, and then no `sandbox.create_failed` row is written.

## Bounds

- Read from the code, not reproduced. The three and its pauses are the startup pass's, not measured here.
- A terminate failing on a running VM is on record only after a restart of `vmcompute`
  (`owed/release-readiness/t6/08`). What it returns while a start is still in progress, as after a start
  that times out, is not measured.
- The create's cleanup ends the control loop, so no exec reaches that guest.
- The VM worker's own exclusive open of the image blocks a second attach while it runs.
- A create that fails after its row is written keeps the row, ACTIVE for the wall clock.
- A client that disconnects, or a job whose session closes, does not drop a create already under way.
- Each stop ends after 120 s if the helper does not answer. The create and start calls before the stops
  have no such limit (`future/0090`).
- Part 4 keeps an image that this create made, perhaps never formatted, since nobody confirmed the stop. The
  recipe's next launch adopts it, its check fails, and the message says "delete it to reset".

## Candidate fix

At startup, before the sweep, ask the helper for the VMs it holds and stop those that no active row
names. That stops the VM of parts 2 to 4 at the next proxd start. It needs a new helper request.
Also ask for the stop when a create call fails without an image (part 2).
Related: `owed/release-readiness/t6/07` (a VM that does have a row) and `owed/release-readiness/t6/08`.
