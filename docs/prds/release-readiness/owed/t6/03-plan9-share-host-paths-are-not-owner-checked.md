# owed/release-readiness/t6/03 — Plan9 share host paths are not owner-checked
> **Status:** Fixed
> **Kind:** hardening
> **Owed-because:** cost
> **Blocking:** Gate RELEASE (REL-9; T6); and **the first published
> Windows build, signed or not** (rr-windows-gate-1): fixed before it ships; accepted at the source gate
> (PRD SRC-2) and named in `docs/security-posture.md`: Same helper, same sender: a Plan9 share's host
> folder is not checked against the connecting user. A guest can read and change files
> inside a folder shared with it that its user's own account may not open (measured).
> **Filed:** 2026-10-20 — the harness-image build (PR A), found by its M5 (b) builder; filed on the release-readiness arbiter's away-mode ruling the same day, not the operator's (paraphrased: file it owed, do not build it)
> **Fixed:** PR #1092 (2026-12-26) — shipped crates/proxenos-hcs-helper/src/shares.rs::open_shares; deviation the helper checks whether the user may open the folder and not who owns it, and Windows holds the rights inside it, in the live tests the test's own process, with admin rights, does the helper's work, and proxd with the installed helper was not run; pin proxenos-sandbox::live_hcs_a_share_has_only_the_users_rights; run 20261226-192406Z-27212-000000 MET 0/1; record T6; applies when a sandbox with a shared folder runs on Windows

## The gap

The LocalSystem HCS helper's M5 check (`check_disk_owners`,
`crates/proxenos-hcs-helper/src/attachment_policy.rs`) refuses a writable SCSI disk the connecting
principal does not own. It does not look at `VirtualMachine.Devices.Plan9.Shares[]`: each share
names a host folder, possibly writable, that vp9fs serves to the guest. A share is a folder, so
the disk check's file-owner test does not apply as written.

Measured on a Windows 11 box on 2026-12-23, at main `6d4130c649134dd9ac3a91fe1bc9b1adbd1aa56e` with
a throwaway test patch; the helper was the test's own process, with admin rights. In one shared
folder lay three folders, open to LocalSystem alone, to the VMs' accounts alone and to the login
account alone. The guest listed, read, overwrote and created in all three, through a writable share,
and read them through a read-only one. The third is the user's own; the first two show the gap.

## Bounds

- The helper's pipe admits only SYSTEM and the daemon's own user SID.
- The daemon emits a share only for a spec `Bind`, whose host path the operator chose.

## Candidate fixes

1. Done, 2026-12-23: see the Blocking line.
2. **Shipped in PR #1092, with more than the check.** Before the VM starts, the helper opens each
   shared folder as the connecting user, without admin rights, and refuses one that this user may
   not open. After the start it adds each folder with that user's token and the flag that makes
   Windows use the token's rights inside the folder. A folder that the user may read but not change
   can still be shared as writable.

   **Proved** at `797c20397e85c1d9036668fd05feabfd30c20ca6` on Windows 11: the eleven live tests
   pass (`20261226-192303Z-2644-000000`, 11/0). The run in `Fixed:` leaves the flag out: the guest
   then lists a folder that is open to LocalSystem alone. Two more runs, each with one part left
   out, make their live test fail (MET, 0/1). Without the token (`20261226-192356Z-4312-000000`)
   Windows does not add the folder to the running VM. Without the helper's own check
   (`20261226-192419Z-13052-000000`) the VM starts, and Windows then refuses the closed folder
   itself. In both the create fails and the VM is ended, so the check is not the only bar: it
   refuses before the start and says why. Twelve more runs, each after a passing control, leave one
   part out and make another test fail. All runs are in the record T6.
