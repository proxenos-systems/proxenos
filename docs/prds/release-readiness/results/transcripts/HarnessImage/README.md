# Harness home as a per-recipe disk image — measurement (2026-10-19, odin + mac-dev)

This run measures the harness-image design (the coordinator's design copy, `rr-harness-image-design.md`
§8) on Firecracker (odin) and AVF (mac-dev). It is a measurement only. Product changes lived on a
scratch splice branch that was never pushed. The HCS tier was not run in this session; a separate
session measured it on mjolnir on 2026-10-20 (`hcs/README.md`). The operator's rulings on both
halves are in `RULINGS.md`.

Every arm is reported against the design's PROPOSED margin as a reference, not a gate:
- FC: image ≤ max(1.5× tmpfs, tmpfs + 1.0 s).
- AVF: image ≤ max(1.1× virtio-fs, virtio-fs + 0.3 s).

Nothing here says "adopt" or "reject".

## Files
- `summary.txt`: distributions per workload and arm (median, min-max, IQR at n ≥ 8), the reference
  comparison, and W6 per cycle.
- `fc-hh.log`: every FC sample line, in run order, scrubbed. It covers rounds 1-6 (round 1 is the
  pilot), X1, the extras, the loss window and the fsck2 follow-up.
- `avf-hh-r1.log`: AVF rounds 1-6 and the AVF extras. W6, w3p and the launch-B `rc` are void here
  (see the instrument events below).
- `avf-hh-r2.log`: AVF W6 (n = 5 per arm), W6-sync, W8a with fsck-n, and the split format-sniff.
- `avf-probe.log`: the AVF attach-with-our-lock-off probe and VZ's own lock.
- `fc-verify.log`, `avf-verify.log`: the instrument verification runs.
- `fc-build.txt`: the splice head and the guest-archive digest.
- `method/`: the exact scripts, plus `METHOD.md`, which records the adversarial-read folds.
  - `runner.sh` (FC) and `runner-avf.sh` drive a scratch release `proxd` through
    `proxenos-test-client recipe launch --exec`.
  - The stages are `prelude.sh` plus `w*.sh`, `loss*.sh` and `fsckn.sh`.
  - `analyze.py` produced `summary.txt`.

Log prefixes are the FC half's (`HH`, `LAUNCH`, `STEPRC`), plus:
- `HH_DISK`: the guest's `mke2fs`/`e2fsck -p`/mount timings per boot;
- `HH_BLK`: the virtio-blk `write_cache` and `discard_max`;
- `IMGSZ`: host allocated bytes of the image;
- `CTL`: the splice control per launch;
- `X1*`, `N1`, `SNIFF*`, `W8C`, `FSCK2`, `loss_survived`.

## Instrument

- **Splice:** `scratch/harness-image-splice` at 3d557170 (62e0847e plus the adversarial-read fold).
  - A per-create control file swaps the harness role's mount token for `proxenos.disk.0` and
    attaches `<collection>/<recipe id>/harness_image` as `/dev/vdb`.
  - Image opening: `O_NOFOLLOW`, an fstat check, `flock`, and `new` iff created or `st_blocks == 0`.
  - Guest: `mke2fs` on `new`, `e2fsck -p` before every mount, and a mount with
    `nosuid,nodev,errors=remount-ro`.
  - FC hands the locked descriptor to the VMM (`pre_exec`) and attaches through
    `/proc/self/fd/<n>`.
  - AVF uses a second `disk_image(path, false)`. It ran with proxd's lock OFF, because VZ takes its
    own (measured).
- **Deviation:** the image path comes from the control file, not from `recipe_launch`. This
  bypasses both Q6 doors (path derivation in `recipe_launch`, and the raw door's refusal). Nothing
  here is evidence for R-12 or for the raw-door refusal.
- **FC:** Firecracker v1.16.1.
  - Guest archive sha256 `b2c8c98ed61c4a761807c128728f309cb8cb273943699f82e2d4f6494a7639a1`
    (kernel sha `d3ecb779…`). It is the splice tree, so e2fsprogs 1.47.2 is in the rootfs, adding
    1537 KiB installed.
  - Host: odin, btrfs (images `chattr +C`), kernel 7.2.11.
- **AVF:** macOS 27.0.1 (thor = mac-dev).
  - Guest archive sha256 `f4a4e06c4c6ec0b747e6df8323ab5f06366da6327a60a1fa7da68ff61f6b7c04`,
    e2fsprogs adding 2125 KiB installed.
  - The live seat's proxd was not running during the AVF runs.
- **Pins:** Claude Code 2.1.303, pi 0.80.2.
- **Scratch daemons:** each ran with its own state dir and `HOME=~/hi/h` (its own collection),
  never `~/.proxenos`.
- **Verification:**
  - A fresh Opus 5.5 verifier VERIFIED the FC instrument before any sample: ext4 on `/dev/vdb`,
    token-off and wrong-fs sabotages exit 97, and the `/drives/harness` PUT uses `/proc/self/fd/N`.
  - Every step's prelude refuses the wrong mount (`findmnt -M` plus SOURCE).

## Known instrument events
- **FC round attempt 1 was void (stale control file).** A daemon left up by the verify run was
  reading the verify run's control file, so the image arm ran on tmpfs. The prelude refused every
  step (97), no sample was recorded, and the run moved to `r1-void-stalectl`. The runner now
  restarts any daemon whose environment names another run's control file.
- **AVF r1 W6, w3p and fsck-n are void.** `manifest.sh`, `w3p.sh` and fsck-n wrote to `/tmp`,
  which is read-only in the AVF guest. W6 and fsck-n were re-run in r2 with the fix. AVF r1
  timings are unaffected.
- **Two earlier AVF verification attempts are void and not counted:**
  - the launch lacked the workspace bind that AVF requires;
  - the bench-made collection directories were mode 755, and the product refuses those.
- **The W8C "lock after kill" reading is void.** The path lookup needed the dead daemon. X1.2
  measures the same state correctly (held).
- **`e2fsck -fn` from an exec cannot replay the journal.** Its rc 4 after a kill is the un-replayed
  state, and the exec cannot open the device rw to preen. A bench-only `e2fsck -fy` on host COPIES
  of the W8 images found only the free-block and free-inode counters wrong after the replay, and the
  recheck was clean. The product never runs a host fsck.
- **The TMPFS arm's W3s-skip pi resolves the recipe's own `/harness` pi.** It is not an empty-home
  install; the comparator for the skip is TMPFS W3s.
- **W6's metadata digest is not compared.** The tail marker, written after A's manifest, changes
  HOME's own mtime. Entries, content and the tail are compared.
