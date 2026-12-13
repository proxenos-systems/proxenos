# owed/release-readiness/t6/02 — Document keys outside Devices go unchecked
> **Status:** Owed
> **Kind:** hardening
> **Owed-because:** cost
> **Blocking:** Gate RELEASE (REL-9; T6); and **the first signed
> Windows binary** (rr-sweep-picks-1): fixed before it ships; accepted at the source gate
> (PRD SRC-2) and named in `docs/security-posture.md`: A Windows user who installs the release runs a
> LocalSystem helper that takes its VM document from any process running as that user, and keys
> outside `Devices` go to HCS unchecked. If HCS opens what they name on the helper's authority
> (assumed in the item, unmeasured), that is a path from the user to files only SYSTEM may reach.
> The allow-list is about 40 lines (rr-owed-gates-1117-1).
> **Filed:** 2026-10-20 — the harness-image build (PR A), found by its M5 (b) builder; filed on the release-readiness arbiter's away-mode ruling the same day, not the operator's (paraphrased: file it owed and do not build it tonight; building it widens the helper beyond the operator's M5 (b) ruling, so it is the operator's call)

## The gap

The LocalSystem HCS helper checks the compute-system document the daemon sends before it creates
the UVM (M5, defense in depth): `proxenos_hcs::document_disk_attachments`
(`crates/proxenos-hcs/src/document.rs`) refuses a repeated key anywhere, any
`VirtualMachine.Devices` key outside the four the builder emits (HvSocket, ComPorts, Plan9,
Scsi), and a case variant of a key it follows; `check_disk_owners`
(`crates/proxenos-hcs-helper/src/attachment_policy.rs`) then refuses a writable disk the
connecting principal does not own.

Keys outside `Devices` are not checked. HCS schema keys such as `VirtualMachine.GuestState`, a
`Chipset.Uefi` boot entry or a top-level `HostingSystemId` can name host files or objects HCS
opens on the helper's authority (`assumed`, from the HCS schema; not measured). A daemon that
sends one could reach a file the M5 check would refuse as a disk. The daemon's own builder
(`ComputeSystemDocument::to_json`) emits none of them.

## Bounds

- The helper's pipe admits only SYSTEM and the daemon's own user SID, so the sender is the
  daemon's user or a process running as it.
- The kernel and initrd paths the builder emits are opened read-only.

## Candidate fix (unverified)

A key allow-list at the `VirtualMachine` level and at the top level, built like the `Devices`
one: the keys `ComputeSystemDocument` can emit, pinned by a test against a builder document with
every field present (~40 lines).
