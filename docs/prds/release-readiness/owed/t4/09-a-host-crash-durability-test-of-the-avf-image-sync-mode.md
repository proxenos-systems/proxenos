# owed/release-readiness/t4/09 — A host-crash durability test of the AVF image's disk sync mode
> **Status:** Owed
> **Kind:** hardening
> **Owed-because:** later-phase
> **Blocking:** Gate RELEASE (T4; the item's own ## Gate, which applies once AVF_HARNESS_IMAGE
> turns on): With the AVF attach on and this test not run, a macOS user's harness home after a
> host crash or power loss rests on a sync mode nobody crashed a host to check. With the switch
> off (`crates/proxenos-sandbox/src/spec.rs:178`) nothing goes wrong (rr-owed-gates-1117-1).
> **Filed:** 2026-10-20 — the harness-image build (PR A), on the operator's ruling r2-2 the same day (paraphrased: fulla runs the host-crash test at some point before the release)

*Open question (2026-11-17, #863 review): t4/09 is Gate RELEASE and t4/15, t4/16 and t4/17 are None, though all four hold the same AVF_HARNESS_IMAGE trigger; the values are settled together at the release-readiness close.*

## The gap

On macOS AVF the harness image is a `VZDiskImageStorageDeviceAttachment` whose synchronization mode
decides what survives a HOST crash or power loss. Today's attach uses `.full` (`F_FULLFSYNC`), the
safe end. The harness-image measurement (R2's arm D, mac-dev) measured the modes' cost and their
loss under a VM or proxd kill, but a bench cannot measure what a mode gives up on a host crash
without crashing the host: no measurement backs any mode other than `.full` against power loss.
Note: the vendor left with #796, so no re-vendor can change the mode; `proxenos-avf`'s only disk
attachment is the read-only root disk and names no mode (`initWithURL:readOnly:error:`,
`crates/proxenos-avf/src/config.rs`).

**Note (2026-11-02):** the premise above is corrected; the status stays Owed (operator,
rr-avf-port-s3-14). `main` is folder-only on AVF: the harness role is a virtio-fs folder. This test's
subject is the unmerged branch `release-readiness/harness-image-build-avf` @ `efe14429`
(security-review hold, `AVF_HARNESS_IMAGE = false`), which attaches the image read-write naming no
mode; its comment calls that the default `.full` sync (its `native_macos_vm.rs:676-680`), and the SDK
header states no default. The RELEASE gate below applies when that
branch lands.
That branch's attach is the vendor's `StorageDeviceConfiguration::disk_image`, which #796 removes, so it moves
onto `proxenos-avf` before it can land.

**Note (2026-11-03):** the subject moves to #804 (`release-readiness/avf-harness-image`), which
re-cuts the attach on `proxenos-avf` and names both modes, `SyncMode::Full` and
`CachingMode::Automatic` (`crates/proxenos-avf/src/config.rs`, `DiskImage`; operator,
rr-avf-harness-image-1 (i)). Three things above change:
- `proxenos-avf` now attaches the harness image too, read-write as `/dev/vdb`.
- The read-only root disk goes through the same mode-naming initializer, so "names no mode" no
  longer holds.
- The no-mode initializer's default is now measured: it reads back `Full`/`Automatic` (mac-dev,
  macOS 27, 2026-11-03), so the old branch's "default `.full`" was right.
The product's `SyncMode` holds only `Full`, so no other mode can be attached before this test
runs. The gate stands as written: it applies when the AVF attach is switched on.
`AVF_HARNESS_IMAGE` is still false, and t4/15 holds that switch back.

## Gate

RELEASE. Any AVF image sync mode other than today's `.full` waits for this test (operator,
2026-10-20). As of 2026-11-02 `main` attaches no AVF harness image: "today's `.full`" is the attach
on `release-readiness/harness-image-build-avf`, and the gate applies when that branch lands.

## What the test is

On fulla (a disposable host): launch a recipe with an image on AVF, write a known manifest in the
guest (fsync'd and un-fsync'd parts), then cut the host's power or force a kernel panic; on reboot
relaunch and record what survived per sync mode, plus `e2fsck -n` in the guest.
