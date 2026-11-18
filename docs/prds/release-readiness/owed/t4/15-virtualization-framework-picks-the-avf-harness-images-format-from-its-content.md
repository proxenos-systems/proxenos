# owed/release-readiness/t4/15 — Virtualization.framework picks the AVF harness image's format from its content
> **Status:** Owed
> **Kind:** defect
> **Severity:** moderate
> **Owed-because:** later-phase
> **Blocking:** None (no gate; it holds only the AVF_HARNESS_IMAGE flip, as its Bounds say):
> Nothing while the switch is off (`crates/proxenos-sandbox/src/spec.rs:178`): no product sandbox
> on macOS carries an image. If the switch ever flipped unfixed, guest-written bytes would pick
> how the host framework parses the image (rr-owed-bulk-1117-1).
> **Filed:** 2026-11-03 — the AVF harness-image re-cut (B24, `release-readiness/avf-harness-image`), on the operator's ruling of rr-avf-harness-image-5 the same day (paraphrased: land the PR with the attach off, record the finding for the security review, file it owed with both measurements; the NBD route's Warrant comes separately; no magic-byte denylist)

*Open question (2026-11-17, #863 review): t4/09 is Gate RELEASE and t4/15, t4/16 and t4/17 are None, though all four hold the same AVF_HARNESS_IMAGE trigger; the values are settled together at the release-readiness close.*

## The gap

The AVF harness image attaches by path through `VZDiskImageStorageDeviceAttachment`
(`crates/proxenos-avf/src/config.rs`, `disk_attachment`). No initializer names the container
format, and the block-device attachment refuses a regular file. The guest owns every byte of
`/dev/vdb`, sector 0 included. Measured on mac-dev, macOS 27, 2026-11-03, objc2-virtualization
0.3.2, the attach named `Full`/`Automatic`:

- **A complete ASIF container at the image's head is parsed.** The image was an 8 GiB, 0600,
  proxd-shaped file whose first bytes were a valid ASIF image (`diskutil image create blank
  --format ASIF --size 1g`) and the rest zero. The R5 pre-check adopted it and the start
  succeeded. The guest kernel reported `[vdb] 1953125 512-byte logical blocks (1.00 GB/954 MiB)`:
  the ASIF's 1,000,000,000 B, not the file's 16777216 sectors. Reproduced twice (`scripts/gate.sh
  avf` at `cdda75c1`, 22:03 PST; a focused run at `352cb1da`, 22:04 PST), by the leg
  `vm_harness_image_is_raw_even_as_a_complete_asif_file`.
- **An ASIF magic in sector 0 refuses the next start.** A guest `dd`ed the first 512 bytes of a
  real ASIF image over sector 0 of its own `/dev/vdb` (ext4 leaves it unused) and the VM was
  destroyed. The relaunch's start then failed: "Internal Virtualization error. The virtual machine
  failed to start." (VZErrorDomain code 1). The leg is
  `vm_harness_image_is_raw_whatever_its_first_sector_says` at `352cb1da`.
- **qcow2 and VHDX headers read RAW.** The same leg wrote a qcow2 v3 header (1 GiB virtual) and a
  VHDX file identifier: 8 GiB, sector 0 byte-for-byte.

So bytes the guest writes choose how the host's framework parses the image at the next launch.
That is a host-side parse of guest-chosen container metadata, beside the invariant that no host
component interprets a harness image ("A harness image is proxd's alone",
`docs/architecture/invariants.md`). The refused start is a denial of service against the user's
own next launch; the 1 GB attach is a size confusion.

## Bounds

- **The AVF switch (`proxenos_sandbox::AVF_HARNESS_IMAGE`) does not turn on while this item is
  Owed.**
- Nothing ships it today: the AVF attach is OFF behind `proxenos_sandbox::AVF_HARNESS_IMAGE`, and
  macOS keeps its virtio-fs harness folder. Severity moderate (operator, 2026-11-03), beside
  proxenos-cf's major-if-shipped read: the severity reads as major if the attach ever ships as
  built.
- Measured for ASIF, qcow2 and VHDX only, on one macOS version. Other container formats, and what
  the framework's ASIF parser does with hostile metadata, are not measured. Two formats Apple's
  own stack reads are untested: UDIF, whose `koly` trailer sits in the LAST 512 bytes, and the
  sparseimage header.
- The image is per RECIPE, not per seat. One seat's guest that writes a container over its device
  denies service to every seat that launches that recipe.
- The 8 GiB no-growth bound assumes RAW. An ASIF whose header declares more than 8 GiB might
  grow the host file (UNVERIFIED).
- Recovery is not signposted. The framework's error passes through raw (`avf start: …`), not the
  invariant's "delete it to reset" message. Deleting the image is the reset.
- The two legs are an opt-in measurement (`PROXENOS_AVF_FORMAT_PROBE=1`, outside `scripts/gate.sh
  avf`; operator, rr-avf-harness-image-5).

## What settles it (the security review's measurements, #804)

- **U1:** which process parses the container (proxd, the framework's XPC helper, or
  `diskimagesiod`), via `lsof` and `vmmap` during an attach.
- **U2:** host-file growth, with an ASIF of `--size 64g` at the image's head.
- **U3:** whether any accepted format can reference another host file.
- **U4:** the UDIF trailer and sparseimage probes.
- **U5:** fuzzing hostile ASIF metadata.
- **U6:** the 2 s flush bound and `.full` through an ASIF layer.

The severity is re-rated after U1 and U2.

## Candidate fixes (unverified)

- **NBD served by proxd** (D3's option (c)): `VZNetworkBlockDeviceStorageDeviceAttachment` over a
  proxd NBD server that holds the image's locked descriptor, RAW by construction. It is permanent
  mechanism (a data-plane server, the `com.apple.security.network.client` entitlement, a new binding
  class), so its Warrant goes to the operator separately with this evidence.
- A format-naming attach, if Apple adds one (none in the 0.3.2 headers).
- NOT a magic-byte denylist in proxd (operator, rr-avf-harness-image-5): a heuristic that any
  format the framework adds later defeats.
