# owed/release-readiness/t4/14 — A reset-hung AVF VM keeps its row ACTIVE and holds the harness image
> **Status:** Owed
> **Kind:** defect
> **Severity:** minor
> **Owed-because:** later-phase
> **Blocking:** after 1.0: On macOS a guest reset or guest kernel fault leaves the sandbox listed
> active with an exec that never ends, and that recipe's relaunch refused until a destroy or the
> wall clock ends it; nothing synced is lost. It ships today with the harness folder
> (rr-owed-bulk-1117-1).
> **Filed:** 2026-11-03 — the AVF harness-image re-cut (B24, `release-readiness/avf-harness-image`), carrying the finding the AVF build recorded under rr-hib-28 (2026-10-20); the release-readiness arbiter's ruling there, not the operator's (paraphrased: file it in the AVF PR as its own item, the AVF analogue of t7/16)

## The gap

On macOS AVF a guest reset does not stop the VM: the framework reboots it in place. Measured on
the first AVF build (mac-dev, macOS 27, 2026-10-20, a guest `echo b > /proc/sysrq-trigger`, the
live leg `vm_guest_reset_reboots_in_place_without_a_reformat`):

- The VM reboots in ~0.46 s and the second boot mounts the same filesystem (no reformat; D18
  (a)'s superblock skip holds).
- The rebooted guest's second hello is REFUSED ("control handshake rejected: no pending nonce",
  then "macOS guest handshake failed"): the nonce is single-use by design.
- The guest then panics ("Attempted to kill init") and the VM stays Running.
- The old control channel sees no EOF: an exec in flight is still pending 5 s later.
- The row stays ACTIVE (the supervisor observes no stop), the live channel stays registered, and
  the framework's lock keeps holding the harness image, so a relaunch of that recipe is refused
  "in use" until an explicit destroy.
- That destroy waits the full 2 s flush deadline on the stale channel, then WARNs, then stops the
  VM.

This exists today with the virtio-fs harness folder (the folder stays bound to the hung VM). With
the harness image switched on, the held image is the user-visible consequence.

*Note (2026-12-25): the rebooted guest's dial is now dropped unread, with one WARN per sandbox
("the guest dialed its control port with no nonce pending"), in place of the refused hello above.
The signal that the first candidate fix needs is still there.*

## Bounds

- Nothing is lost that the guest synced before the reset. The reset itself is the guest's own act
  (or a guest kernel fault).
- An explicit destroy, or the sandbox's wall clock, ends it. The wall clock's flush waits the same
  2 s first. The outer bound is the proxd process:
  - If destroy's force-stop times out (its 12 s budget, `stop_vm_classified`), the row stays
    ACTIVE and the image's lock stays held until a retried destroy or the wall clock's stop is
    confirmed. Only a permanently stuck queue holds them for the daemon's life.
  - Each destroy retry pays the 2 s flush wait again. The wall-clock arm's retries do not
    re-flush. (The security review of #804, unit 4.)
- The live leg `vm_guest_reset_reboots_in_place_without_a_reformat` asserts that the row stays
  ACTIVE, but prints, rather than asserts, the exec across the reset and the live channel. The
  "in use" relaunch refusal and destroy's 2 s wait were observed once on the first AVF branch
  (2026-10-20, rr-hib-28) and have no leg at all. So a later change could leave the leg green
  while this record goes stale. Instruments for all four belong with the fix.
- A host-side signal exists: a refused second hello for a sandbox whose control channel is still
  live. Owed t4/10 ("no reset signal") was reserved for this subject (the operator,
  2026-10-20). After #804's security review the operator ruled (2026-11-03) that this item absorbs
  it: the reset-signal fix is this item's first candidate, and the t4 README's dated note releases
  t4/10.
- The HCS and Firecracker analogues differ: HCS stops the UVM on a reset (StopOnReset; t7/16 holds
  its missing exit observation), and a Firecracker reset exits the VMM.

## Candidate fixes (unverified)

- (Absorbs the reserved t4/10.) Treat a refused hello on a live channel as the VM's reset: stop the VM and close the row with an
  observation-based reason (a new reason string is an append-only registered set, so the
  operator's).
- Or set the framework to stop, not reboot, on a guest reset, if `objc2-virtualization` exposes
  that. Not checked; a new binding class is a binding-review item.
- Either way, destroy could skip the flush when the channel is known stale (rule B: that is a
  fix-optimization, filed with the fix, not inside it).
