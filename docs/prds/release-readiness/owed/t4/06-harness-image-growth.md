# owed/release-readiness/t4/06 — Harness image growth
> **Status:** Owed
> **Kind:** deferred-feature
> **Owed-because:** later-phase
> **Blocking:** after 1.0: A harness home that fills its fixed 8 GiB image gets ENOSPC, and the
> only remedy is deleting the image; the measured home is about 600 MB (rr-owed-bulk-1117-1).
> **Filed:** 2026-10-19 — the harness-image design session (unattended builder; operator rulings relayed by the coordinator)

## The gap

The harness image has a fixed logical size (8 GiB, sparse) with no growth (Q3, RULED
2026-10-19). A home that fills it gets ENOSPC inside the harness; the only remedy is a purge
(manual today; t4/05 owes a reset action).

## Bounds

- The measured home after a Claude Code + pi install was ~600 MB (the FC measurement,
  2026-10-18); 8 GiB is ~13× that.
- The host file is sparse and grows to its high-water mark; it never shrinks (no discard on
  Firecracker, `assumed`).

## Candidate fixes (unverified)

- Online grow: proxd extends the file while the VM is down; at the next mount the guest runs
  `resize2fs` (shipped with e2fsprogs per Q3) or issues `EXT4_IOC_RESIZE_FS`.
- A per-recipe size field (a recipe-schema addition) instead of one constant.
- Trigger: an observed ENOSPC in a harness home, or a harness whose install exceeds a few GiB.

Source: the harness-image design session (release-readiness, 2026-10-19), Q3.2.
