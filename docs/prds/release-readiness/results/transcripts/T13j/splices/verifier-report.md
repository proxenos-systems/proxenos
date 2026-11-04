# Verifier report — rr-seccomp (future/0159) splices, batch-2

A fresh non-author splice verifier (an Opus 5.5 subagent) wrote this report.

- **Head under proof:** `5ce459d5` (parent `ac7dc337`).
- **Supersedes:** batch-1 (`.claude/verifier-report.md`, head ac7dc337).
- **Timing (PST, from `date`):** staging started 2026-11-03 22:12:32. Predictions were frozen before any patch was made. Every patch was made and checked by 22:14:15.
- **Odin:** nothing was run there. The parent runs the batch with `.claude/bin/odin-discriminate.sh`, unmodified, one line of `.claude/splices/batch-2/batch.tsv` at a time.

## Files

- **Predictions:** `.claude/splices/batch-2/predictions.md`. It was written first and has the reasoning.
- **Batch:** `.claude/splices/batch-2/batch.tsv`. It has 13 lines: S1–S12 and CONTROL, each with 3 TAB-separated fields.
  - Lines S1–S11 equal batch-1's lines byte for byte. The only change is the `batch-2/` path segment.
  - The CONTROL line is identical to batch-1's.

## What changed since batch-1

- `git diff --stat ac7dc337 HEAD` touches only `crates/proxenos-agent-entrypoint/src/seccomp_filter.rs`:
  - the `apply_allowlist` doc;
  - G's new row 11, `every_other_flag` = 0x81FD_FEFF, which expects EINVAL.
- `seccomp.rs` and `lib.rs` are byte-identical at both heads.

Unspliced sha256 (16 hex) at 5ce459d5:

| File | sha256 |
|---|---|
| `seccomp.rs` | `dde105c2b61ab424` |
| `seccomp_filter.rs` | `6ead761f579c23b8` (was `8bd6429606f40b16`) |
| `lib.rs` | `4c6bca2f9e40d09a` |

## Filter atoms (unchanged from batch-1)

| Atom | Filter |
|---|---|
| A | `test(/(^|::)default_profile_allows_clone_only_without_namespace_flags$/)` |
| M | `test(/(^|::)clone_namespace_mask_covers_each_namespace_flag_and_no_process_flag$/)` |
| L | `test(/(^|::)profile_as_loaded_refuses_clone_namespace_flags$/)` |
| P | `test(/(^|::)seccomp_blocks_clone_namespace_flags$/)` |
| K | `test(/(^|::)in_guest_allowlist_matches_the_oci_allowlist$/)` |
| G | `test(/(^|::)clone_with_a_namespace_flag_returns_eperm_after_arming$/)` |
| C | `test(/(^|::)clone_namespace_flags_are_the_seven_clone_new_bits$/)` |

G's child exit code is `10 + i` at the first failing row:

- rows 0–6 are the NEW* bits with SIGHAND;
- row 7 is SIGHAND alone;
- rows 8, 9 and 10 are the thread, spawn and fork sets;
- row 11 is new.

## Per row (all patches are at `.claude/splices/batch-2/`; one file each)

| Row | Patch | sha256 | Source | Filter | Predicted red | Verdict |
|---|---|---|---|---|---|---|
| S1 | `S1-container-clone-in-flat-list.patch` | `dc1c195a9fc04cd9` | copied | A \| L \| P \| K | A, L, P, K | MET 4/4 |
| S2 | `S2-container-clone-rule-errno.patch` | `4714322cd63b07cc` | copied | A \| L \| P | A, L, P | MET 3/3 |
| S3 | `S3-container-operands-swapped.patch` | `ac59e679f694b02f` | copied | A \| L \| P | A, L, P | MET 3/3 |
| S4 | `S4-container-literal-drops-newnet.patch` | `c0e54069aee497db` | copied | A \| M \| L \| P | A, M, L, P | MET 4/4 |
| S5 | `S5-inguest-clone-empty-rule.patch` | `bb22c8c86e7410d3` | regenerated | G | G, exit 10 | MET 1/1 |
| S6 | `S6-inguest-mask-drops-newnet.patch` | `1d7bec69dc4851ac` | regenerated | G | G, exit 16 | MET 1/1 |
| S7 | `S7-inguest-operands-swapped.patch` | `074646ef4aa1a488` | regenerated | G | G, exit 10 | MET 1/1 |
| S8 | `S8-inguest-mask-adds-clone-thread.patch` | `46230866aa9c80ff` | regenerated | G | G, exit 18 | MET 1/1 |
| S9 | `S9-const-drops-newnet.patch` | `dcac4a2dcd277885` | copied | C \| G \| A | C, G (exit 16), A | MET 3/3 |
| S10 | `S10-container-literal-adds-clone-thread.patch` | `8fba7499047ac754` | copied | A \| M \| L \| P | A, M, L, P | MET 4/4 |
| S11 | `S11-container-second-arg-ored.patch` | `26f2c88d45e9dd5a` | copied | A \| L \| P | A, L, P | MET 3/3 |
| **S12** | `S12-inguest-mask-adds-clone-parent.patch` | `1d650cc32f8d46a6` | new | G | G, exit **21** | MET 1/1 |
| CONTROL | none (unspliced 5ce459d5) | | | A \| M \| L \| P \| K \| G \| C | none | VIOLATED, 7 sel / 0 fail |

### The new splice: S12

S12 widens the in-guest builder's mask to `crate::CLONE_NAMESPACE_FLAGS | libc::CLONE_PARENT as u64`, which is 0x7E02_8000.

Why every row before row 11 still passes:

- Rows 0–6 still hit a NEW* bit, so they get EPERM.
- Row 7 (0x800) masks to 0, so the kernel returns EINVAL.
- The thread, spawn and fork sets do not contain 0x8000, so they get EINVAL. `PARENT_SETTID` is 0x10_0000; the libc 0.2.x values were checked.
- Row 11 is 0x81FD_FEFF, which contains 0x8000.

So the filter returns EPERM where EINVAL is wanted, and the child exits with `_exit(21)`.

What to read in the result: MET alone does not show that the new row is what discriminates. Read "child exit 21" in `panoptest output`. Any other exit code is a prediction miss and should be reported as one.

### Patch provenance and checks

**Copied patches** (S1–S4, S9–S11). Their target file is unchanged, so the batch-1 patch was checked at 5ce459d5 before copying:

- `git apply` succeeded with no offset;
- `git diff -- <file> | cmp -s - <patch>` returned OK;
- `git apply -R` restored the file to its unspliced sha256.

**Regenerated patches** (S5–S8). Each batch-1 patch still applied, but the `cmp` check failed as predicted. The reason is the `index` line: the base blob is now `94c772e3`, not `bf2eefab`. The hunk positions are unchanged, because the doc edit kept its line count.

- Each patch was regenerated the batch-1 way: Edit tool, then `git diff -- <file> > <patch>`, then `git apply -R`.
- Beyond the `diff`/`index` header lines, each new patch's body is byte-identical to batch-1's (checked with `diff` on `tail -n +3`).
- S12 was made the same way.

**Final check over all 12 batch-2 patches:**

- apply OK, cmp OK, and the reverse restored the sha256 for every one;
- `git status --porcelain --untracked-files=no` is empty;
- the untracked changelog fragment was not touched.

**Compilation:**

- No `cargo check` was run, because the brief limits writes to `.claude/`.
- S12 has the same expression shape as S8 (`CONST | libc::CLONE_X as u64`), which batch-1 compiled warning-free for musl.

## Does any batch-1 prediction change at 5ce459d5?

No. Full reasoning is in `predictions.md`.

- **Container side (S1–S4, S10, S11):** the target file and the pins are unchanged.
- **S5 and S7:** the child still fails at row 0, so the exit is 10.
- **S6:** the child still fails at row 6, so the exit is 16. Row 11 is built from the const, not the builder.
- **S8:** the child fails at row 8 before reaching row 11, so the exit is 18.
- **S9:** the const loses NEWNET. Row 11 then gains NEWNET, which the spliced builder lets through to the kernel's EINVAL, so row 11 would pass. Row 6 still fails first, so the exit is 16. C and A are unchanged.

## MAJOR findings

None.

The in-guest mask is now bounded on both sides:

- **From below:** rows 0–6, one per NEW* bit (S6).
- **From above:**
  - row 11 covers every other low-32 bit except CLONE_VM, CSIGNAL included (S12);
  - rows 8 and 9 cover CLONE_VM, and also CLONE_THREAD (S8).

This closes the review's M2 gap.

Coverage per pin:

| Pin | Reddened by |
|---|---|
| A | S1–S4, S9–S11 |
| M | S4, S10 |
| L | S1–S4, S10, S11 |
| P | S1–S4, S10, S11 |
| K | S1 |
| G | S5–S8, S9, S12 |
| C | S9 |

## Residuals (not MAJOR)

- **No CLONE_VM splice.** The commit says a mask widened by CLONE_VM reds the thread-set row. That is argued, not spliced. It goes through the same mechanism as S8, since CLONE_THREAD and CLONE_VM are both in rows 8 and 9.
- **High-32 mask bits are untested.** No row covers a mask widened by a bit above bit 31. The kernel's legacy `clone` reads only `lower_32_bits(flags)`, and the condition is `Dword`. A bit above 31 either has no effect on a real libc caller or is rejected at assembly. This is an equivalent or near-equivalent mutant, as batch-1 noted for Dword vs Qword.
- **Batch-1 residuals still stand:**
  - P has no unique coverage over L for this change;
  - G arms through the `build_*_program()` functions, not `apply_allowlist()`;
  - there is no aarch64 execution lane.
