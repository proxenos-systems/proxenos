# owed/release-readiness/t4/09 — A host-crash durability test of the AVF image's disk sync mode
> **Status:** Owed
> **Kind:** hardening
> **Owed-because:** later-phase
> **Filed:** 2026-10-20 — the harness-image build (PR A), on the operator's ruling r2-2 the same day (paraphrased: fulla runs the host-crash test at some point before the release)

## The gap

On macOS AVF the harness image is a `VZDiskImageStorageDeviceAttachment` whose synchronization mode
decides what survives a HOST crash or power loss. Today's attach uses `.full` (`F_FULLFSYNC`), the
safe end. The harness-image measurement (R2's arm D, mac-dev) measured the modes' cost and their
loss under a VM or proxd kill, but a bench cannot measure what a mode gives up on a host crash
without crashing the host: no measurement backs any mode other than `.full` against power loss.
Note: any `arcbox-vz` ≥ 0.6.3 hardcodes `.automatic`/`.fsync`, so a re-vendor can change the mode
silently.

## Gate

RELEASE. Any AVF image sync mode other than today's `.full` waits for this test (operator,
2026-10-20).

## What the test is

On fulla (a disposable host): launch a recipe with an image on AVF, write a known manifest in the
guest (fsync'd and un-fsync'd parts), then cut the host's power or force a kernel panic; on reboot
relaunch and record what survived per sync mode, plus `e2fsck -n` in the guest.
