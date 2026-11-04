# B24 live splice batch: RESULT (non-author verifier)

- Worktree HEAD: `d6855a91a4547f074c131b99657b7c844a785b99`; ran 2026-11-04 01:52–01:59 PST, inside the
  author's lock window (`FLEET_LOCK=0`; `/tmp/proxenos-macdev.lock.d` not touched).
- The run store is at the worktree root: `.panoptest/runs/<id>/`. Each run dir was copied whole to
  `.claude/runs/<id>/` as soon as its run ended (Rule 14).
- No run parity-skipped. For each splice run, the stdout and stderr logs contain no
  `PARITY` / `parity_skip` / "lacks virtualization" / "guest image is empty" line. After each build,
  `codesign-proxd-macos.sh` verified the virtualization entitlement on both the lib and the
  `::integration` binary. S1, S5, S6 and S7 each failed at an assertion past VM start.

## Live legs: `FLEET_LOCK=0 PROXENOS_LIVE_AVF_TESTS=1 scripts/gate.sh avf`

- `GATE: PASSED (avf)`. nextest reported `80 tests run: 80 passed, 965 skipped`.
- Harness-image legs:
  - `vm_harness_image_persists_unsynced_writes_and_holds_its_lock`: PASS, 9.477 s.
  - `vm_harness_image_is_flushed_before_the_daemon_exits`: PASS, 12.006 s.
  - `vm_guest_reset_reboots_in_place_without_a_reformat`: PASS, 15.884 s.
  - `vm_harness_image_is_raw_even_as_a_complete_asif_file` and
    `vm_harness_image_is_raw_whatever_its_first_sector_says`: PASS but PARITY-SKIP ("the AVF
    format probe is an opt-in measurement"). These are the probe legs, which the brief puts out of
    scope.
- The gate also printed 11 `skipping` lines for opt-in daemon legs (PTY, internet, egress-group).
- Logs:
  - `.claude/runs/gate-avf-20261104.log` is gate.sh's stdout and stderr.
  - `.claude/runs/gate-avf-20261104.nextest.log` holds the per-leg nextest output. gate.sh deletes
    its own `mktemp` log on PASS, so I mirrored it with `tail -F` while the gate ran (`lsof` on
    nextest's stdout). gate.sh itself was not changed.

## Splices

| id | run id | verdict | failing assertion | matches prediction? |
|---|---|---|---|---|
| S1 | 20261104-095525Z-69660-000000 | met | `native_macos_vm.rs:714` "create with a harness image failed: backend error: the harness image …/rid/harness_image is not held by the VM after its start: it was replaced while the VM opened it, or the framework took no lock on it; the launch is refused" | **Partly.** The leg and the message match. The variant does not: it is `SandboxError::Backend` ("backend error:"), not the predicted `InvalidSpec`. `held_by_attach` in `harness_image.rs:249` returns `Backend`. |
| C1 | 20261104-095556Z-70625-000000 | **met** | `native_macos_vm.rs:718` "no vsock handshake within 20s (a guest without e2fsprogs or the `proxenos.disk` branch fails its boot)" | **NO.** VIOLATED was predicted, so the control did not behave as predicted. Both creates returned OK, so the swap went undetected. On the first VM (sandbox 41cbaea1) the guest found `/dev/vdb: clean` and mounted it r/w. On the second VM (sandbox 779e5f4a) the guest printed `e2fsck: Bad magic number in super-block … /dev/vdb`, then `mount setup failed: /usr/sbin/e2fsck -p /dev/vdb failed (exit status: 8)`, and init panicked. The leg did not pass. |
| S5 | 20261104-095708Z-73483-000000 | met | `native_macos_vm.rs:886` "stderr=cat: /harness/late: No such file or directory", left `Some(1)`, right `Some(0)` | Yes |
| S6 | 20261104-095745Z-81128-000000 | met | `native_macos_vm.rs:848` "expected the pre-check's refusal, got Backend(\"avf start: Invalid virtual machine configuration. The storage device attachment is invalid. (domain VZErrorDomain code 2)\")" | Yes |
| S7 | 20261104-095820Z-86668-000000 | met | `native_macos_vm.rs:1074` "D9: the exit flush saved `late`", left `"marker\n"`, right `"marker\nlate\n"` | Yes |

S1, C1, S5 and S6 used the filter
`test(=native_macos_vm::vm_harness_image_persists_unsynced_writes_and_holds_its_lock)`. S7 used
`test(=native_macos_vm::vm_harness_image_is_flushed_before_the_daemon_exits)`.

## Procedure notes and deviations

- I followed the brief's loop exactly. Its signing is the same as gate.sh lines 150–164: a
  `--workspace` listing, then signing both `proxenos-sandbox` and `proxenos-sandbox::integration`.
- Each patch passed `git apply --check` before it was applied. After each reverse,
  `git status --short` showed no `M` lines; after the last reverse it shows nothing.
- The only addition to the procedure was the `tail -F` log mirror described above.
- I did not set or unset PROXENOS_PREBUILT_MACOS_GUEST_IMAGE or PROXENOS_AVF_FORMAT_PROBE.
- `target/` still holds the last spliced (S7) build of the proxenos-sandbox test binaries, signed.
  The source is clean, so the next cargo build relinks them.

## Addendum: C1′ (run 02:00–02:01 PST)

- **Patch and filter:** `C1b-swap-first-create-without-check.patch`, run with S1's filter.
- **Before and after:** `git apply --check` passed. Both binaries were verified as entitled. After the reverse, `git status --short` is empty.
- **Run id:** `20261104-100058Z-2994-000000`. It is copied to `.claude/runs/20261104-100058Z-2994-000000/`.
- **Verdict:** violated, which matches the prediction (VIOLATED).
- **Pass line:** `PASS [   9.477s] (1/1) proxenos-sandbox::integration native_macos_vm::vm_harness_image_persists_unsynced_writes_and_holds_its_lock`
- **The leg ran:** there are no PARITY / parity_skip / entitlement / empty-image lines. The compiler's dead-code warnings on `confirm_held_by_attach` and `held_by_attach` show the splice was compiled in.
- **First VM's guest format line: NOT AVAILABLE.** The `panoptest_isolated` profile does not keep a passing test's output. The run's `stdout.log` is empty, `stderr.log` holds only the build and nextest status lines (35 lines), and `junit.xml` (556 B) has no captured output. So the claim that the first VM formatted the swapped file (`new`) is unobserved in this run. Getting it would need a rerun that keeps output (for example `--success-output immediate`). I did not do that because it is outside the briefed procedure.
- **Duration:** the leg's 9.477 s equals the unspliced gate run's 9.477 s for the same leg. This is stated as observed.

## C1′ freeze (recorded after the run; mtimes predate run 20261104-100058Z-2994-000000)

Recorded at 2026-11-04 02:02:25 PST. The C1′ run id's timestamp is 10:00:58Z, which is 02:00:58 PST. Both mtimes are earlier.

| file | sha256 | mtime |
|---|---|---|
| `.claude/splices/BRIEF.md` | `c1307fbc96ceb87af2e005046523e72b05098217fee3c39bcb325e8168480678` | 2026-11-04 02:00:17 PST |
| `.claude/splices/C1b-swap-first-create-without-check.patch` | `5e88f7fc53f51a74c8abac79203eb372c1faac5e0e2943b2d0b5a307aa54b037` | 2026-11-04 02:00:09 PST |

## Live controls L0 and L1 (`BRIEF-control.md`; no patch, HEAD d6855a91)

- **Rebuild and signing:** `target/` held C1′'s spliced build. Before L0, `cargo nextest run --workspace --no-run` with L0's filter recompiled proxenos-sandbox. Both binaries were signed, and `codesign -d --entitlements -` showed the virtualization entitlement on each. For L1, the rebuild was a no-op (`Finished` in 0.25 s, nothing compiled). I signed again and the entitlement check passed again.
- **Timing of `BRIEF-control.md`:** its mtime is 02:02:46 PST, and L1's row was already in it when I first read it at about 02:02:50, before L0 started at 02:02:58. The brief labels the L1 addition 02:02 (the coordinator corrected an earlier "02:04").

| id | run id | verdict | tests | predicted | matched |
|---|---|---|---|---|---|
| L0 | 20261104-100258Z-13335-000000 | violated | 2 run, 2 passed: `persists_unsynced_writes_and_holds_its_lock` PASS 9.709 s; `is_flushed_before_the_daemon_exits` PASS 12.355 s | VIOLATED: 2 run, 2 passed | yes |
| L1 | 20261104-100324Z-14451-000000 | violated | 1 run, 1 passed: `vm_guest_reset_reboots_in_place_without_a_reformat` PASS 15.923 s | VIOLATED: 1 run, 1 passed | yes |

- **Limit on the "the leg ran" evidence (this also applies to C1′):** the `panoptest_isolated` profile keeps no output from a passing test. So the absence of PARITY-SKIP lines in these runs is weak evidence. The positive evidence is two things:
  - The signed entitlements, checked before each run.
  - The durations. They are 9.7 s, 12.4 s and 15.9 s, in line with the gate's live runs of the same legs (9.5 s, 12.0 s, 15.9 s). The gate's parity-skipped legs took about 0.008 s.
- **Run storage:** both run directories are copied to `.claude/runs/<id>/`.
