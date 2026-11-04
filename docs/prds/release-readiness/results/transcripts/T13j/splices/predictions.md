# Splice predictions — rr-seccomp (future/0159) batch-2, head 5ce459d5

The fresh non-author verifier (batch-2) wrote these BEFORE making any batch-2 patch
(2026-11-03 22:12:32 PST, from `date`). This file is frozen once written.

What changed since batch-1 (head ac7dc337): only
`crates/proxenos-agent-entrypoint/src/seccomp_filter.rs` (`git diff --stat ac7dc337 HEAD`).
`seccomp.rs` and `lib.rs` are byte-identical. In G's child the rows now run as follows:

- 0-6: `CLONE_NEW{NS,CGROUP,UTS,IPC,USER,PID,NET} | SIGHAND`, expecting EPERM
- 7: `SIGHAND` alone; 8: the thread set; 9: the spawn set; 10: the fork set + SIGHAND,
  all expecting EINVAL
- 11 (NEW): `every_other_flag = 0xFFFF_FFFF & !crate::CLONE_NAMESPACE_FLAGS & !CLONE_VM` =
  0x81FD_FEFF, expecting EINVAL

The child exits `10 + i` at the FIRST failing row, so a splice that already failed at row ≤ 10 in
batch-1 keeps its exit code. Row 11 is built from the CONST, not from the builder's argument.

Atoms (all unchanged from batch-1):

- A = `test(/(^|::)default_profile_allows_clone_only_without_namespace_flags$/)`
- M = `test(/(^|::)clone_namespace_mask_covers_each_namespace_flag_and_no_process_flag$/)`
- L = `test(/(^|::)profile_as_loaded_refuses_clone_namespace_flags$/)`
- P = `test(/(^|::)seccomp_blocks_clone_namespace_flags$/)`
- K = `test(/(^|::)in_guest_allowlist_matches_the_oci_allowlist$/)`
- G = `test(/(^|::)clone_with_a_namespace_flag_returns_eperm_after_arming$/)`
- C = `test(/(^|::)clone_namespace_flags_are_the_seven_clone_new_bits$/)`

| Row | Intent (one line) | Filterset | Predicted red | Verdict |
|---|---|---|---|---|
| S1 | container: `"clone"` back into `allowed_syscalls()`, conditional rule kept | A \| L \| P \| K | A, L, P, K | MET, 4 sel / 4 fail |
| S2 | container: clone rule action → `ScmpActErrno` (libcontainer drops it) | A \| L \| P | A, L, P | MET, 3/3 |
| S3 | container: operands swapped (`value(MASK)`, `value_two(0)`) | A \| L \| P | A, L, P | MET, 3/3 |
| S4 | container: OCI literal drops `CLONE_NEWNET` (0x3E02_0000) | A \| M \| L \| P | A, M, L, P | MET, 4/4 |
| S5 | in-guest: Filter A's `clone` gets an empty rule vec | G | G, child exit 10 (row 0 EINVAL, not EPERM) | MET, 1/1 |
| S6 | in-guest: builder mask drops `CLONE_NEWNET` | G | G, child exit 16 (row 6 EINVAL) | MET, 1/1 |
| S7 | in-guest: operands swapped (`MaskedEq(0)`, value = mask → allows all) | G | G, child exit 10 | MET, 1/1 |
| S8 | in-guest: builder mask widened by `CLONE_THREAD` | G | G, child exit 18 (row 8, the thread set, EPERM) | MET, 1/1 |
| S9 | `lib.rs` const drops `CLONE_NEWNET` (0x3E02_0000) | C \| G \| A | C, G (exit 16, row 6: the builder reads the const), A | MET, 3/3 |
| S10 | container: OCI literal widened by `CLONE_THREAD` (0x7E03_0000) | A \| M \| L \| P | A, M, L, P | MET, 4/4 |
| S11 | container: a 2nd arg `{0, MaskedEq, value 0, valueTwo 0x80}` | A \| L \| P | A, L, P | MET, 3/3 |
| S12 (NEW) | in-guest: builder mask widened by `CLONE_PARENT` (0x8000) | G | G, child exit **21** (row 11 EPERM, not EINVAL) | MET, 1/1 |

Control (unspliced 5ce459d5): A | M | L | P | K | G | C → VIOLATED, 7 selected / 0 failed (G
now with 12 rows; the commit cites 9/9 seccomp_filter tests passing on odin at 22:11).

## Why S12 reds at row 11 and nowhere earlier

`CLONE_PARENT` = 0x0000_8000. With the mask widened to 0x7E02_8000:

- rows 0-6 still carry a NEW* bit → masked ≠ 0 → EPERM, as wanted;
- row 7 (`SIGHAND`, 0x800) → masked 0 → kernel EINVAL, as wanted;
- row 8 thread set (VM|FS|FILES|THREAD|SYSVSEM|SETTLS|PARENT_SETTID|CHILD_CLEARTID|DETACHED), row 9
  spawn set (VM|VFORK|THREAD|SIGCHLD) and row 10 fork set (CHILD_SETTID|CHILD_CLEARTID|SIGCHLD|
  SIGHAND) contain no 0x8000 (`PARENT_SETTID` is 0x0010_0000, a different bit) → EINVAL, as wanted;
- row 11 = 0x81FD_FEFF contains 0x8000 → masked ≠ 0 → filter EPERM ≠ EINVAL → `_exit(10 + 11)` = 21.
The real fork after the rows (`SIGCHLD` only) is unaffected. The parent's assert names "child exit 21".

## Does any batch-1 prediction change at 5ce459d5?

No. The reasoning for each:

- S1-S4, S10, S11: the target file `seccomp.rs` is unchanged, and so are pins A/M/L/P/K. The
  predictions are identical.
- S5, S7: row 0 fails first → exit 10, as before. Row 11 is never reached.
- S6: row 6 fails first (16). Row 11 uses the const, which still holds NEWNET, so row 11 carries no
  NEWNET either way.
- S8: row 8 (thread set, has CLONE_THREAD) fails first → 18, as before. Row 11 also holds
  CLONE_THREAD, but it is never reached.
- S9: the const loses NEWNET, so the builder mask and row 11 both change. Row 11 now carries NEWNET
  (masked 0 by the spliced builder → kernel EINVAL, so it would pass), but row 6 fails first → 16.
  C and A are unchanged.

## Patch provenance (planned)

- S1-S4, S9-S11: target files unchanged → copy from batch-1 if `git apply` +
  `git diff -- <path> | cmp -s - <patch>` succeeds at 5ce459d5.
- S5-S8: `seccomp_filter.rs` changed (its blob is now 94c772e3, not bf2eefab), so the `index` line
  of a fresh `git diff` cannot match the batch-1 patch. I expect the cmp check to fail, and these
  four get regenerated with the same edit (Edit tool, `git diff`, `git apply -R`). S12 is new and
  made the same way.

## Reading notes for the parent

- The batch-1 notes still apply (S1/P's real-NEWUSER line; the S2/S3/S10 infrastructure-red and
  slow-timeout caveat on P; S1/L red on both libseccomp branches).
- S12: MET alone does not show that row 11 is the discriminating row. Read the exit code from
  `panoptest output`: 21 = the new row. An earlier code would mean the CLONE_PARENT bit leaked
  into an older row, which these predictions say cannot happen.
