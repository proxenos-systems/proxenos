# owed/release-readiness/t4/14 — A reset-hung AVF VM keeps its row ACTIVE and holds the harness image
> **Status:** Owed
> **Kind:** defect
> **Severity:** minor
> **Owed-because:** later-phase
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

## Bounds

- Nothing is lost that the guest synced before the reset. The reset itself is the guest's own act
  (or a guest kernel fault).
- An explicit destroy, or the sandbox's wall clock, ends it. The wall clock's flush waits the same
  2 s first.
- A host-side signal exists: a refused second hello for a sandbox whose control channel is still
  live. So owed t4/10 ("no reset signal") stays reserved and unfiled, per the operator's
  reservation rule (2026-10-20, "5: good with the recommendation"), until the AVF security review
  decides what this finding becomes.
- The HCS and Firecracker analogues differ: HCS stops the UVM on a reset (StopOnReset; t7/16 holds
  its missing exit observation), and a Firecracker reset exits the VMM.

## Candidate fixes (unverified)

- Treat a refused hello on a live channel as the VM's reset: stop the VM and close the row with an
  observation-based reason (a new reason string is an append-only registered set, so the
  operator's).
- Or set the framework to stop, not reboot, on a guest reset, if `objc2-virtualization` exposes
  that. Not checked; a new binding class is a binding-review item.
- Either way, destroy could skip the flush when the channel is known stale (rule B: that is a
  fix-optimization, filed with the fix, not inside it).
