# Splice predictions — rr-seccomp (future/0159) batch-3, head d71e6153

The fresh non-author verifier (batch-3) wrote these BEFORE making any batch-3 patch
(2026-11-03 23:12:45 PST, from `date`). This file is frozen once written.

## What changed since batch-2 (head 5ce459d5)

`git diff 5ce459d5 d71e6153 -- crates/` touches two files:

- `crates/proxenos-sandbox/src/backend/seccomp.rs`, TEST code only: the one-caller helper
  `clone_rules()` is inlined into pin A and a redundant `use` is dropped. A's assertions are
  unchanged. Blob `9f47b6e9` → `4196807a`. Every hunk the container splices touch lies ABOVE
  line 602, so their positions are unchanged, but the `index` line is not.
- `crates/proxenos-agent-entrypoint/src/seccomp_filter.rs`: the NEW pin T is appended at the end of
  `mod tests`. Blob `94c772e3` → `e7425eee`. The in-guest splice hunks (lines ~470–515) have the
  same positions; again the `index` line differs.
- `lib.rs` is byte-identical (blob `b9d32924`).

Unspliced sha256 (16 hex) at d71e6153: `seccomp.rs` `886cc3e504a3ff68`, `seccomp_filter.rs`
`bc082f81ed9afa26`, `lib.rs` `4c6bca2f9e40d09a`.

## The new pin T

`a_thread_and_a_spawn_work_under_the_armed_in_guest_stack` re-execs the test binary. The child:

1. sets `no_new_privs`;
2. arms the PRODUCTION `apply_allowlist()`, which installs Filter A, then the clone3 override B,
   then the tty filter C;
3. runs `std::thread::spawn(|| 7).join()`. On odin's glibc 2.43 this is `pthread_create` →
   `clone3`. B answers `ENOSYS`, then glibc calls `clone` with
   `VM|FS|FILES|SIGHAND|THREAD|SYSVSEM|SETTLS|PARENT_SETTID|CHILD_CLEARTID`;
4. runs `Command::new("/bin/true").status()`. This is `posix_spawn` → `clone3` (`ENOSYS`) →
   `clone(VM|VFORK|SIGCHLD)`. If std takes its fork path instead, the call is
   `clone(CHILD_SETTID|CHILD_CLEARTID|SIGCHLD)`.

The parent asserts that the child's stderr contains `armed-in-guest: thread and spawn ok`.

How a failure shows: `std::thread::spawn` PANICS on an `Err` (`.expect("failed to spawn thread")`).
So a refused thread clone ends the child before the spawn half runs. The child's stderr then carries
`failed to spawn thread: Os { code: 1, kind: PermissionDenied, … }` and no `armed-in-guest: thread:`
line. libtest catches the panic and the child exits 101; the parent's assert message prints
`status exit status: 101`. A different status (a signal, say) still reds T, but it would be a
prediction miss in the mechanism, and I would report it as one.

## Atoms

- A = `test(/(^|::)default_profile_allows_clone_only_without_namespace_flags$/)`
- M = `test(/(^|::)clone_namespace_mask_covers_each_namespace_flag_and_no_process_flag$/)`
- L = `test(/(^|::)profile_as_loaded_refuses_clone_namespace_flags$/)`
- P = `test(/(^|::)seccomp_blocks_clone_namespace_flags$/)`
- K = `test(/(^|::)in_guest_allowlist_matches_the_oci_allowlist$/)`
- G = `test(/(^|::)clone_with_a_namespace_flag_returns_eperm_after_arming$/)`
- C = `test(/(^|::)clone_namespace_flags_are_the_seven_clone_new_bits$/)`
- T (NEW) = `test(/(^|::)a_thread_and_a_spawn_work_under_the_armed_in_guest_stack$/)`

G's child exit code is `10 + i` at its first failing row, as in batch-2: rows 0–6 are the NEW* bits
with SIGHAND, 7 is SIGHAND alone, 8 the thread set, 9 the spawn set, 10 the fork set, 11 every other
low-32 bit except VM.

## Rows

| Row | Intent (one line) | Filterset | Predicted red | Verdict |
|---|---|---|---|---|
| S1 | container: `"clone"` back into `allowed_syscalls()`, conditional rule kept | A \| L \| P \| K | A, L, P, K | MET, 4 sel / 4 fail |
| S2 | container: the clone rule's action → `ScmpActErrno` (libcontainer drops it) | A \| L \| P | A, L, P | MET, 3/3 |
| S3 | container: operands swapped (`value(MASK)`, `value_two(0)`) | A \| L \| P | A, L, P | MET, 3/3 |
| S4 | container: the OCI literal drops `CLONE_NEWNET` (0x3E02_0000) | A \| M \| L \| P | A, M, L, P | MET, 4/4 |
| S5 | in-guest: Filter A's `clone` gets an empty rule vec | G | G, child exit 10 | MET, 1/1 |
| S6 | in-guest: the builder's mask drops `CLONE_NEWNET` | G | G, child exit 16 | MET, 1/1 |
| S7 | in-guest: operands swapped (`MaskedEq(0)`, value = the mask) | G | G, child exit 10 | MET, 1/1 |
| S8 | in-guest: the builder's mask widened by `CLONE_THREAD` | G \| **T** | G (child exit 18), **T** (child exit 101, thread-spawn panic) | MET, **2/2** |
| S9 | `lib.rs` const drops `CLONE_NEWNET` | C \| G \| A | C, G (exit 16), A | MET, 3/3 |
| S10 | container: the OCI literal widened by `CLONE_THREAD` (0x7E03_0000) | A \| M \| L \| P | A, M, L, P | MET, 4/4 |
| S11 | container: a 2nd arg `{0, MaskedEq, value 0, valueTwo 0x80}` | A \| L \| P | A, L, P | MET, 3/3 |
| S12 | in-guest: the builder's mask widened by `CLONE_PARENT` (0x8000) | G | G, child exit 21 | MET, 1/1 |
| **S13** (NEW) | in-guest: the builder's mask widened by `CLONE_THREAD`, selecting T only (S8's edit) | T | T: the child's thread clone gets EPERM, `thread::spawn` panics, child exit 101 | MET, 1/1 |
| **S14** (NEW, mine) | in-guest: `apply_allowlist()` installs the clone3 override BEFORE the allow-list (A ↔ B order swapped) | T | T: clone3 → EPERM, so glibc does not fall back; `thread::spawn` panics, child exit 101 | MET, 1/1 |

Control (unspliced d71e6153): A \| M \| L \| P \| K \| G \| C \| T → VIOLATED, **8 selected / 0
failed**. The commit cites T passing on odin at 23:07–23:08.

## S13: the thread half reds; the spawn half alone would survive

The mask becomes 0x7E03_0000. glibc's thread `clone` carries `CLONE_THREAD` (0x10000), so the
masked value is ≠ 0, the rule does not match, and Filter A returns EPERM. B and C return Allow for
`clone`. `pthread_create` returns EPERM and std's `thread::spawn` panics.

The spawn half ALONE WOULD SURVIVE S13. Neither of its clones carries `CLONE_THREAD`:
`posix_spawn`'s `VM|VFORK|SIGCHLD` = 0x4111, and the fork path's
`CHILD_SETTID|CHILD_CLEARTID|SIGCHLD` = 0x0120_0011. Both mask to 0 and are allowed. `clone3` is
answered by B's ENOSYS whatever the mask is. So a test made of the spawn alone would stay green
under S13. In T as written the spawn line never runs, because the thread panic comes first. The
whole of S13's discrimination therefore rests on the thread half.

## Is T reddened by an existing splice?

- **S8: yes**, the same edit as S13, so T is added to S8's filter (G \| T, 2/2). G's exit stays 18.
- **S5** (empty rule = allow every `clone`), **S6** (mask narrower), **S7** (allows every `clone`)
  and **S9** (the const, and with it the builder's mask, narrower): each allows the same or MORE.
  T stays green, so T is not in their filters.
- **S12** (`CLONE_PARENT`, 0x8000): none of the thread, `posix_spawn` or fork flag words carries
  0x8000 (`PARENT_SETTID` is 0x0010_0000). T stays green.
- **S1–S4, S10, S11**: all are in `proxenos-sandbox`'s `seccomp.rs`. The entrypoint's filters do
  not read that file (the OCI literal is the sandbox's own; the const lives in `lib.rs`). T stays
  green.

## Should a splice exist that only T catches? Yes: S14

T is the ONLY test that arms through `apply_allowlist()`, apart from linux.rs's
`publish_run_file_works_under_the_armed_in_guest_allowlist` (W). W makes no `clone` or `clone3`
call. G, `clone3_returns_enosys_after_arming` and the tty test all install the `build_*` programs
themselves, in their own order. So batch-1 and batch-2's residual "G arms through the builders, not
`apply_allowlist()`" now has a pin, T, and S14 is the splice that proves it.

How S14 works. With B installed before A, the kernel runs C, then A, then B (newest first). It
keeps the lowest action, and on a tie the one it met first. For `clone3`, A's
`ERRNO(EPERM)` ties with B's `ERRNO(ENOSYS)` and comes first, so `clone3` → EPERM. glibc falls
back to `clone` ONLY on ENOSYS, so `pthread_create` returns EPERM and `thread::spawn` panics.

What else S14 leaves alone:

- G, `clone3_returns_enosys_after_arming` and the tty test do not call `apply_allowlist`, so they
  stay green.
- W stays green: a file publish makes no `clone3` call.

So S14 is T-only by construction. I chose the order swap over "B not installed at all", which has
the same mechanism, because the doc calls the order "load-bearing". One run proves the pin can see
it.

## Patch provenance (planned)

- S9: `lib.rs` is unchanged, so copy from batch-2 if `git apply` + `cmp` succeeds.
- S1–S4, S10, S11 (`seccomp.rs`) and S5–S8, S12 (`seccomp_filter.rs`): the blobs changed, so a
  fresh `git diff` has a different `index` line. I expect `cmp` to fail and will regenerate each one
  (Edit tool → `git diff -- <path> > <patch>` → `git apply -R`).
- S13 is regenerated with S8's edit. Its patch bytes should equal S8's, sha256 included.
- S14 is new, made the same way.

## Reading notes for the parent

- S8, S13, S14: MET alone does not show the mechanism. Read T's assert message in
  `panoptest output`. It should show `status exit status: 101` and stderr with
  `failed to spawn thread` and `PermissionDenied`/`code: 1`, with no `armed-in-guest: thread:` line.
  For S8, also read G's "child exit 18".
- The batch-1 and batch-2 notes still apply: S1/P's real-NEWUSER line; the S2/S3/S10
  infrastructure-red and slow-timeout caveat on P; S1/L red on both libseccomp branches; S12 =
  exit 21.
