# owed/release-readiness/t6/03 — Plan9 share host paths are not owner-checked
> **Status:** Owed
> **Kind:** hardening
> **Owed-because:** cost
> **Blocking:** Gate RELEASE (REL-9; T6); and **the first published
> Windows build, signed or not** (rr-windows-gate-1): fixed before it ships; accepted at the source gate
> (PRD SRC-2) and named in `docs/security-posture.md`: Same helper, same sender: a writable Plan9 share's host
> folder is not checked against the connecting user. A guest can read and change files
> inside a folder shared with it that its user's own account may not open (measured).
> **Filed:** 2026-10-20 — the harness-image build (PR A), found by its M5 (b) builder; filed on the release-readiness arbiter's away-mode ruling the same day, not the operator's (paraphrased: file it owed, do not build it)

## The gap

The LocalSystem HCS helper's M5 check (`check_disk_owners`,
`crates/proxenos-hcs-helper/src/attachment_policy.rs`) refuses a writable SCSI disk the connecting
principal does not own. It does not look at `VirtualMachine.Devices.Plan9.Shares[]`: each share
names a host folder, possibly writable, that vp9fs serves to the guest. A share is a folder, so
the disk check's file-owner test does not apply as written.

## Bounds

- The helper's pipe admits only SYSTEM and the daemon's own user SID.
- The daemon emits a share only for a spec `Bind`, whose host path the operator chose.

## Candidate fixes (unverified)

1. Done, 2026-12-23: see the Blocking line.
2. If it is more than the worker account, refuse in the helper a writable share whose folder the
   connecting principal cannot write (an access check for that principal, not an owner test).
