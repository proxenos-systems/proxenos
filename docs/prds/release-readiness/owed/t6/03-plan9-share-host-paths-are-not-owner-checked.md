# owed/release-readiness/t6/03 — Plan9 share host paths are not owner-checked
> **Status:** Owed
> **Kind:** hardening
> **Owed-because:** cost
> **Blocking:** Gate RELEASE (REL-9; T6); and **the first signed
> Windows binary** (rr-sweep-picks-1): fixed before it ships; accepted at the source gate
> (PRD SRC-2) and named in `docs/security-posture.md`: Same helper, same sender: a writable Plan9 share's host
> folder is not checked against the connecting user. Whether the share is served with more than
> the per-VM worker account's rights is unmeasured; if it is, a guest can write a folder its user
> cannot. The first step is one measurement on the Windows seat (rr-owed-gates-1117-1).
> **Filed:** 2026-10-20 — the harness-image build (PR A), found by its M5 (b) builder; filed on the release-readiness arbiter's away-mode ruling the same day, not the operator's (paraphrased: file it owed, do not build it)

## The gap

The LocalSystem HCS helper's M5 check (`check_disk_owners`,
`crates/proxenos-hcs-helper/src/attachment_policy.rs`) refuses a writable SCSI disk the connecting
principal does not own. It does not look at `VirtualMachine.Devices.Plan9.Shares[]`: each share
names a host folder, possibly writable, that vp9fs serves to the guest. A share is a folder, so
the disk check's file-owner test does not apply as written.

Whether vp9fs opens the share as the per-VM worker account (so the folder's own ACL bounds it,
as it bounds a disk) or with more authority is not measured.

## Bounds

- The helper's pipe admits only SYSTEM and the daemon's own user SID.
- The daemon emits a share only for a spec `Bind`, whose host path the operator chose.

## Candidate fixes (unverified)

1. Measure which identity vp9fs serves a share as (mjolnir: a share on a folder only SYSTEM may
   write).
2. If it is more than the worker account, refuse in the helper a writable share whose folder the
   connecting principal cannot write (an access check for that principal, not an owner test).
