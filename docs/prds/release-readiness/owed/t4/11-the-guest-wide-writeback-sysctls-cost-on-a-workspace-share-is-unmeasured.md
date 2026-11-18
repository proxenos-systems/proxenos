# owed/release-readiness/t4/11 — The guest-wide writeback sysctls' cost on a workspace share is unmeasured
> **Status:** Owed
> **Kind:** limitation
> **Owed-because:** later-phase
> **Blocking:** after 1.0: A workspace-heavy build on Firecracker may run slower by an unmeasured
> amount, because the 1 s writeback is guest-wide; correctness is unaffected
> (rr-owed-bulk-1117-1).
> **Filed:** 2026-10-20 — the harness-image build (PR A), the #701 review (finding F9); filed on the release-readiness arbiter's away-mode ruling the same day, not the operator's (paraphrased: B1b is guest-wide as ruled; owe the measurement of its cost on the workspace mount)

## The gap

When a block-attached harness image mounts, the guest entrypoint sets the B1b sysctls
(`vm.dirty_expire_centisecs = 100`, `vm.dirty_writeback_centisecs = 50`;
`crates/proxenos-agent-entrypoint/src/linux.rs`, `mount_harness_image`). Linux has no
per-device dirty expiry, so they are guest-wide: the workspace share (9p `cache=mmap` on
Firecracker, virtio-fs on AVF once its build lands) and every tmpfs-backed path also write back
after 1 s instead of 30 s. The ruled design called that harmless for the workspace mount
(rr-plan §10, D10); the extra write traffic it causes on a workspace-heavy build (an `npm
install` or a compile writing thousands of small files into the share, each flush a 9p `TWRITE`
round trip to proxd's landlocked share thread) was not measured.

## Bounds

- Correctness is unaffected: only how soon dirty pages reach the share changes.
- The image's own window (B1b's point) needs the short expiry; `commit=1`, the exec-end
  `syncfs` (B3) and the stop flush (R1) are the other legs.

## Candidate fix (unverified)

Measure a workspace-heavy build on Firecracker with and without B1b (wall time, 9p request
count, proxd share-thread CPU). If the cost is material: set B1b only while no workspace share
is mounted, or drop it and lean on B3 + R1, each the operator's call.
