# Hermetic mode-pin batch: result (non-author verifier)

- **Brief:** `.claude/splices/BRIEF-mode.md`.
- **Tree:** `rr-avf-harness-image` worktree, HEAD `d6855a91a4547f074c131b99657b7c844a785b99`.
- **Suite and order:** suite `discriminate`; rows ran one at a time, M0, M1, M2, from 02:04:02 to 02:04:44 PST on 2026-11-04.
- **Environment:** `PROXENOS_LIVE_AVF_TESTS`, `PROXENOS_AVF_FORMAT_PROBE` and `PROXENOS_PREBUILT_MACOS_GUEST_IMAGE` were all unset, and none of them was changed. No VM, no lock, no signing.
- **Tree checks:** `git apply --check` passed before each apply. `git status --short | grep -v '^??'` was empty before and after every row; during a splice it showed only `crates/proxenos-avf/src/config.rs`.
- **Run storage:** every run directory is copied to `.claude/runs/<run id>/`.
- **Skip check:** the pins have no skip path. Both test bodies build the attachment and assert unconditionally (`pins.rs:538`, `:603`).

| row | patch | run id | verdict | tests | predicted | matched |
|---|---|---|---|---|---|---|
| M0 | none (control) | 20261104-100402Z-15943-000000 | violated | 2 run, 2 passed | VIOLATED: 2 run, 2 passed | yes |
| M1 | `M1-modes-dropped.patch` | 20261104-100414Z-16398-000000 | met | 1 run, 1 failed | MET | yes |
| M2 | `M2-root-read-write.patch` | 20261104-100431Z-19788-000000 | met | 1 run, 1 failed | MET | yes |

## Failing assertions (from `panoptest output <id> --stream stderr`)

M1, `proxenos-avf pins::a_named_mode_reads_back`:

```
panicked at crates/proxenos-avf/src/pins.rs:571:13:
assertion `left == right` failed: the modes asked for
  left: (VZDiskImageSynchronizationMode(1), VZDiskImageCachingMode(0))
 right: (VZDiskImageSynchronizationMode(2), VZDiskImageCachingMode(2))
```

The values decode using objc2-virtualization's constants: sync `Full`=1, `Fsync`=2, `None`=3; caching `Automatic`=0, `Uncached`=1, `Cached`=2.
- The row that failed is the Fsync/Cached row. It read back Full/Automatic, which matches the prediction.
- The first row is the product's own Full/Automatic. It passed, because the no-mode initializer's defaults equal it.
- The None/Uncached row was not reached.

M2, `proxenos-avf pins::the_root_disk_attaches_read_only`:

```
panicked at crates/proxenos-avf/src/pins.rs:614:9:
the root disk attaches read-only
```

That is the `assert!(attachment.isReadOnly(), …)` assertion, so `isReadOnly()` returned false, as predicted.
