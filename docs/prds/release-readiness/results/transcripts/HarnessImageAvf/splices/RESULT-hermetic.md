# Hermetic splice batch: result (non-author verifier)

Brief: `.claude/splices/BRIEF-hermetic.md`. Suite `discriminate` (nextest/fail), listed in both
trees before the runs. Rows ran one at a time in the order A0, A1, B0, B1, B2. Before and after
every row, `git status --short | grep -v '^??'` printed nothing (during a splice it showed only the
patched file). Every `git apply` and `git apply -R` succeeded. In A,
`PROXENOS_PREBUILT_MACOS_GUEST_IMAGE` was exported to the scratchpad `empty-guest.img`. In B it was
unset. `PROXENOS_LIVE_AVF_TESTS` was unset in both trees. No gate, no VM, no lock. Every run
directory is copied to `.claude/runs/<run id>/` in this worktree.

- A = `rr-avf-late-dispatch-pin-order`, HEAD `6107bfbcc74748549bc8530e4117b13aaf39f6b5`
- B = `rr-avf-harness-image`, HEAD `d64a7dabc2696f420ca0cc0d6434bf477789212f`
- `P` = `docs/prds/release-readiness/results/transcripts/T13i/splices`

| row | tree HEAD | patch | run id | verdict | tests | predicted | matched |
|---|---|---|---|---|---|---|---|
| A0 | 6107bfbc | none (control) | 20261104-060913Z-25968-000000 | violated | 1 run, 1 passed | VIOLATED | yes |
| A1 | 6107bfbc | `$P/late-sent-not-read.patch` | 20261104-060926Z-30346-000000 | met | 1 run, 1 failed | MET | yes |
| B0 | d64a7dab | none (control) | 20261104-060957Z-34492-000000 | violated | 2 run, 2 passed | VIOLATED (both pass) | yes |
| B1 | d64a7dab | `$P/late-sent-not-read.patch` | 20261104-061012Z-37247-000000 | met | 1 run, 1 failed | MET | yes |
| B2 | d64a7dab | `$P/console-host-reader-leaks.patch` | 20261104-061036Z-46923-000000 | met | 1 run, 1 failed | MET | yes |

## Panic lines (MET rows, from the run's stderr)

A1, `backend::native_macos_vm::tests::a_dispatch_returning_after_its_timeout_labels_the_stopped_vm_the_wall_clocks`:

```
panicked at crates/proxenos-sandbox/src/backend/native_macos_vm.rs:4352:13:
assertion `left == right` failed
  left: Some(Graceful)
 right: Some(WallClockExceeded)
```

B1, the same test:

```
panicked at crates/proxenos-sandbox/src/backend/native_macos_vm.rs:4530:13:
assertion `left == right` failed
  left: Some(Graceful)
 right: Some(WallClockExceeded)
```

B2, `pins::a_failed_build_leaves_no_console_descriptor`:

```
panicked at crates/proxenos-avf/src/pins.rs:511:5:
assertion `left == right` failed: descriptors left by failed builds
  left: 8
 right: 5
```

Note: `panoptest output <id>` with the default stream (stdout) printed nothing for these runs.
nextest writes the failure to stderr, so the lines above come from `--stream stderr`.
