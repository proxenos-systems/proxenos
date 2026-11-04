# Verifier report — rr-seccomp (future/0159) splices, batch-3

A fresh non-author splice verifier (an Opus 5.5 subagent) wrote this report.

- **Head under proof:** `d71e6153` (parent `b2501461`; batch-2 ran at `5ce459d5`).
- **Supersedes:** batch-2 (`.claude/verifier-report-batch2.md`).
- **Timing (PST, from `date`):**
  - 23:11:07: staging began.
  - 23:12:45: `predictions.md` was frozen, before any patch existed.
  - 23:15:05: the patches were done.
  - 23:15:27: the checks and `batch.tsv` were done.
- **Odin:** nothing was run there. The parent runs each line of
  `.claude/splices/batch-3/batch.tsv` through `.claude/bin/odin-discriminate.sh`, unmodified, one at
  a time.

## Files

- **Predictions:** `.claude/splices/batch-3/predictions.md`. It was frozen first and holds all the
  reasoning.
- **Batch:** `.claude/splices/batch-3/batch.tsv`. It has 15 lines (S1–S14 and CONTROL), each with 3
  TAB-separated fields.
  - S1–S7 and S9–S12 match batch-2's lines byte for byte apart from the `batch-3/` path.
  - S8 gains T.
  - S13 and S14 are new.
  - CONTROL gains T.

## What changed at d71e6153

| File | Change | Blob | sha256 at d71e6153 |
|---|---|---|---|
| `crates/proxenos-sandbox/src/backend/seccomp.rs` | Test-only. `clone_rules()` is inlined into A and a redundant `use` is dropped. A's assertions are unchanged. | `9f47b6e9` → `4196807a` | `886cc3e504a3ff68` |
| `crates/proxenos-agent-entrypoint/src/seccomp_filter.rs` | The new pin T and its re-exec child are appended to `mod tests`. | `94c772e3` → `e7425eee` | `bc082f81ed9afa26` |
| `crates/proxenos-agent-entrypoint/src/lib.rs` | Unchanged. | `b9d32924` | `4c6bca2f9e40d09a` |

## Filter atoms

A, M, L, P, K, G and C are unchanged from batch-2. One atom is new:

**T** = `test(/(^|::)a_thread_and_a_spawn_work_under_the_armed_in_guest_stack$/)`

## Per row

All patches are in `.claude/splices/batch-3/`, one file each, and apply to d71e6153.

| Row | Patch | sha256 | Source | Filter | Predicted red | Verdict |
|---|---|---|---|---|---|---|
| S1 | `S1-container-clone-in-flat-list.patch` | `943146320e6e022e` | regen | A\|L\|P\|K | A, L, P, K | MET 4/4 |
| S2 | `S2-container-clone-rule-errno.patch` | `3ae83fd633539932` | regen | A\|L\|P | A, L, P | MET 3/3 |
| S3 | `S3-container-operands-swapped.patch` | `598c1d1e4476949a` | regen | A\|L\|P | A, L, P | MET 3/3 |
| S4 | `S4-container-literal-drops-newnet.patch` | `c587b4c41b04a8cb` | regen | A\|M\|L\|P | A, M, L, P | MET 4/4 |
| S5 | `S5-inguest-clone-empty-rule.patch` | `e5afeb0b3482f657` | regen | G | G (child exit 10) | MET 1/1 |
| S6 | `S6-inguest-mask-drops-newnet.patch` | `ed77d8be59c779e1` | regen | G | G (exit 16) | MET 1/1 |
| S7 | `S7-inguest-operands-swapped.patch` | `1752ada62dd1077d` | regen | G | G (exit 10) | MET 1/1 |
| S8 | `S8-inguest-mask-adds-clone-thread.patch` | `22e33cdfaae9d3e8` | regen | G\|**T** | G (exit 18), **T** (child exit 101) | MET **2/2** |
| S9 | `S9-const-drops-newnet.patch` | `dcac4a2dcd277885` | copied | C\|G\|A | C, G (exit 16), A | MET 3/3 |
| S10 | `S10-container-literal-adds-clone-thread.patch` | `5a881818b8e030b0` | regen | A\|M\|L\|P | A, M, L, P | MET 4/4 |
| S11 | `S11-container-second-arg-ored.patch` | `e2f84d94756d97f3` | regen | A\|L\|P | A, L, P | MET 3/3 |
| S12 | `S12-inguest-mask-adds-clone-parent.patch` | `500b636ff863ff7d` | regen | G | G (exit 21) | MET 1/1 |
| **S13** | `S13-inguest-mask-adds-clone-thread-thread-pin.patch` | `22e33cdfaae9d3e8` (= S8) | new (S8's edit) | T | T (child exit 101) | MET 1/1 |
| **S14** | `S14-inguest-clone3-override-installed-first.patch` | `3f4245c547b974f0` | new (mine) | T | T (child exit 101) | MET 1/1 |
| CONTROL | none (unspliced d71e6153) | | | A\|M\|L\|P\|K\|G\|C\|T | none | VIOLATED, **8 sel / 0 fail** |

### What T should print when it goes red (S8, S13 and S14)

T's assert message should contain:

- `status exit status: 101`;
- in the stderr, `failed to spawn thread` with `PermissionDenied` / `code: 1`;
- no `armed-in-guest: thread:` line.

The reason: `std::thread::spawn` panics on an `Err`, so the child dies before its spawn half runs, and
libtest exits it with 101. A different status still reds T, but it would mean the mechanism differs
from what I predicted, and should be reported as a prediction miss.

### S13

S13 widens Filter A's mask by `CLONE_THREAD` (to 0x7E03_0000).

- The thread half reds. glibc's thread `clone` (after `clone3` gets `ENOSYS`) carries `CLONE_THREAD`,
  so Filter A returns EPERM and `pthread_create` fails.
- **The spawn half ALONE would survive S13.** `posix_spawn`'s `clone(VM|VFORK|SIGCHLD)` = 0x4111
  and the fork path's 0x0120_0011 both mask to 0.
- So all of S13's discrimination comes from the thread half.
- The patch bytes are identical to S8's (shown by `cmp`): it is the same splice, run with T selected
  alone.

### S14: the splice only T catches

S14 makes `apply_allowlist()` install the clone3 override (B) before the allow-list (A).

What happens:

- The kernel now evaluates C, then A, then B.
- On `clone3`, A's `ERRNO(EPERM)` ties with B's `ERRNO(ENOSYS)` and wins, because the kernel met it
  first.
- glibc falls back from `clone3` only on ENOSYS, so `pthread_create` fails with EPERM and T reds.

Why no other test sees it:

- G, `clone3_returns_enosys_after_arming` and the tty test install the `build_*` programs
  themselves, not through `apply_allowlist()`.
- linux.rs's `publish_run_file_works_under_the_armed_in_guest_allowlist` does go through
  `apply_allowlist()`, but it makes no `clone3` call.

Batch-1 and batch-2 listed "G arms through the builders, not `apply_allowlist()`" as a residual.
That residual now has a pin, T, and S14 is the splice that proves it.

### T against the existing splices

| Splice | T | Why |
|---|---|---|
| S8 | red | added to S8's filter |
| S5, S6, S7, S9 | green | each allows the same `clone` calls or more |
| S12 | green | 0x8000 is in none of the thread, spawn or fork flag words |
| S1–S4, S10, S11 | green | they change the sandbox crate's file, which the entrypoint's filters do not read |

T is not in those splices' filters, because I predict it stays green.

## Apply / cmp / reverse checks

**Batch-2's patches at d71e6153:**

- All 12 applied with exit 0.
- Only S9 passed `cmp`, and it was copied.
- The other 11 failed `cmp` as I predicted, because the blobs changed and so did the `index` lines.

**Regeneration:** each of the 11 was redone the batch-1 way: the Edit tool, then
`git diff -- <path> > <patch>`, then `git apply -R`. Below the `diff`/`index` header, every
regenerated patch body is byte-identical to batch-2's (checked with `diff` on `tail -n +5`). S13 and
S14 were made the same way.

**Final pass over all 14 batch-3 patches**, one at a time:

- `git apply` exited 0 with no offset;
- `git diff -- <path> | cmp -s - <patch>` passed;
- the spliced file's sha256 was recorded;
- `git apply -R` restored the unspliced sha256.

All 14 passed every step. Spliced-file sha256 values (16 hex), for comparison on odin:

| Patch | Spliced sha256 |
|---|---|
| S1 | `cdb42cd886117229` |
| S2 | `4a6c761b88eb6f5d` |
| S3 | `c364104772cebd52` |
| S4 | `9a74973bc44a56e5` |
| S5 | `879aadf1c5784ccc` |
| S6 | `f5e1961f7e175e17` |
| S7 | `7b98051bc11371b9` |
| S8 | `8f6ed5ce48f3e2aa` |
| S9 | `513210aa6f54a977` |
| S10 | `212a499a37e6047f` |
| S11 | `ccf971fd7b50fe91` |
| S12 | `e7c7d267ccd7a1ff` |
| S13 | `8f6ed5ce48f3e2aa` |
| S14 | `88b974d132b47271` |

**Tree state:** `git status --porcelain --untracked-files=no` is empty. No splice is left applied.

**Not checked:**

- No `cargo check` was run, because writes are limited to `.claude/`.
- S14 only reorders two existing statements.
- Every other edit is identical in shape to a batch-2 edit that compiled.

## Does any batch-2 prediction change at d71e6153?

S1–S7 and S9–S12 do not change, and neither do their child exit codes:

- the container pins' assertions are unchanged;
- the in-guest splice hunks are unchanged;
- G is unchanged.

Two things do change:

- S8's filter gains T (2/2).
- CONTROL gains T (8 selected).

## MAJOR findings

None.

## Residuals (not MAJOR)

- **T's spawn half has no discriminating splice of its own.**
  - Every mask splice that reds the spawn (for example a mask widened by `CLONE_VFORK`) also reds G
    at row 9.
  - No `apply_allowlist` splice reds the spawn without first redding the thread.
  - So that half of T adds observation of the real `posix_spawn` path, but no unique coverage.
  - The commit itself records the spawn path as "assumed", since odin has no strace.
- **Filter C has no `apply_allowlist`-level pin.** Dropping the tty filter's install from
  `apply_allowlist()` would leave every pin green: the tty test arms its own builders, and T makes
  no denied ioctl. This predates the change and is outside future/0159's scope; I record it only.
- **"B never installed" is not separately spliced.** It goes through the same mechanism as S14
  (`clone3` → EPERM) and is caught by T. One run of the order swap covers the pin's ability to see
  it.
- **Carried from batch-2:**
  - high-32 mask bits are untested (an equivalent mutant under `Dword`);
  - P has no unique coverage over L;
  - there is no aarch64 execution lane.
