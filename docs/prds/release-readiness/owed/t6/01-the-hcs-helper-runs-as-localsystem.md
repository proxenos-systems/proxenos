# owed/release-readiness/t6/01 — The HCS helper runs as LocalSystem
> **Status:** Owed
> **Kind:** hardening
> **Owed-because:** cost
> **Blocking:** None (the operator's ruling in the item's Filed line): Nothing by itself. A bug in
> the helper costs the whole machine on a Windows seat, where a narrower account would cost less.
> The narrowing has never worked in measurement (the pipe drops under the virtual account)
> (rr-owed-bulk-1117-1).
> **Filed:** 2026-10-20 — the harness-image HCS measurement on mjolnir (arm F-7); filed by the release-readiness coordinator on the operator's ruling the same day (paraphrased: owed hardening, no gate)

## The gap

`proxenos-hcs-helper` runs as LocalSystem (`install-service`'s default,
`crates/proxenos-hcs-helper/src/service.rs:263-271`; invariants.md §Sandboxing, "The helper's SCM
floor is LocalSystem"). A bug in the helper is therefore a full machine compromise at once. The
narrowing to Hyper-V Administrators (`S-1-5-32-578`) planned since v1.0/phase-12 (M12.5, E3) has
never been measured.

What F-7 found on 2026-10-20 (mjolnir):
- As LocalSystem, everything passes: create, start, an exec over HvSocket, shutdown, and a
  writable `.vhdx` attach. A SYSTEM-only file attached read-write is refused by vmwp (M5).
- Under the service's virtual account `NT SERVICE\proxenos-hcs-helper`, with and without
  Hyper-V Administrators membership, every request fails with "helper closed without a
  response". The helper drops the pipe connection before any HCS call, so whether HCS accepts a
  group member was not measured. The cause was not isolated (the service's stderr was not
  captured). The suspects are the peer-identity read in `crates/proxenos-ipc/src/peer.rs` under a
  virtual account, or pipe-instance creation under a DACL that names only SYSTEM and the
  daemon's user.

## Bounds

- Microsoft does not treat Hyper-V Administrators as a security boundary: a member is assumed
  able to reach SYSTEM. So the narrowing is defence in depth against bugs in the helper, not
  against a determined attacker.
- `vmcompute` itself runs as LocalSystem (measured on mjolnir).
- Windows offers nothing finer for this. Hyper-V's older Authorization Manager roles are gone,
  and HCS's access check is not configurable (`assumed`, from memory).
- The helper is small: Rust, three operations (create, start, shutdown), on a pipe scoped to
  SYSTEM and the daemon's SID.
- Since PR #1092 (2026-12-25) the helper also adds a VM's shared folders with the connecting user's
  token (`owed/release-readiness/t6/03`). A narrower account has to be able to do that too; this was
  not measured.

## Candidate fixes (unverified)

The most restricted helper Windows allows, in order:
1. **Find the pipe drop.** Run the helper under its virtual account with its logs captured (a
   console run or the event log), and fix the peer path.
2. **Measure HCS:** check whether `HcsCreateComputeSystem` accepts a Hyper-V Administrators
   member. If it does not, record that and keep LocalSystem.
3. **Install with the account and the group:** `install-service --account
   "NT SERVICE\proxenos-hcs-helper"`, with the account added to `S-1-5-32-578` at install and
   removed at uninstall (before the service is deleted, so no orphaned SID is left in the group).
4. **Trim privileges:** declare the service's required privileges (`sc privs`) so it keeps only
   what the pipe peer check needs.
5. **Restrict the SID type** (`sc sidtype restricted`) if HCS and the pipe still work with it.

A cheaper partial step: keep LocalSystem but trim its required privileges (step 4 alone). This is
weak on its own, because the SYSTEM identity still has full access to most files.

The F-7 bench is in the harness-image transcripts (`results/transcripts/HarnessImage/hcs/`, once
landed).
