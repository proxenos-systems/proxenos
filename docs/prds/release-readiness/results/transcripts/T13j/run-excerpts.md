# T13j — run excerpts (from the odin panoptest run dirs, copied back per launch-round rule 14)

Each line below is `grep` output from the run's own `stdout.log`/`stderr.log`, copied verbatim from
`~/fleet/proxenos-rr-seccomp/.panoptest/runs/<id>/` on odin (panoptest 0.6.0-dev). Extracted 2026-11-03 22:49:22 PST.

## batch-2 S5 (head 5ce459d5) — run `20261104-062004Z-657863-000000`

```
assertion `left == right` failed: child exit 10: 0=ok, 70=arming failed, 10+i=row i of [(20800, 1), (2000800, 1), (4000800, 1), (8000800, 1), (10000800, 1), (20000800, 1), (40000800, 1), (800, 16), (7d0700, 16), (14111, 16), (1200811, 16), (81fdfeff, 16)] not its errno (0-6 a namespace bit not EPERM, 7-11 a non-namespace set not EINVAL), 30=fork refused
```

## batch-2 S6 — run `20261104-062045Z-685750-000000`

```
assertion `left == right` failed: child exit 16: 0=ok, 70=arming failed, 10+i=row i of [(20800, 1), (2000800, 1), (4000800, 1), (8000800, 1), (10000800, 1), (20000800, 1), (40000800, 1), (800, 16), (7d0700, 16), (14111, 16), (1200811, 16), (81fdfeff, 16)] not its errno (0-6 a namespace bit not EPERM, 7-11 a non-namespace set not EINVAL), 30=fork refused
```

## batch-2 S7 — run `20261104-062134Z-714841-000000`

```
assertion `left == right` failed: child exit 10: 0=ok, 70=arming failed, 10+i=row i of [(20800, 1), (2000800, 1), (4000800, 1), (8000800, 1), (10000800, 1), (20000800, 1), (40000800, 1), (800, 16), (7d0700, 16), (14111, 16), (1200811, 16), (81fdfeff, 16)] not its errno (0-6 a namespace bit not EPERM, 7-11 a non-namespace set not EINVAL), 30=fork refused
```

## batch-2 S8 — run `20261104-062231Z-743458-000000`

```
assertion `left == right` failed: child exit 18: 0=ok, 70=arming failed, 10+i=row i of [(20800, 1), (2000800, 1), (4000800, 1), (8000800, 1), (10000800, 1), (20000800, 1), (40000800, 1), (800, 16), (7d0700, 16), (14111, 16), (1200811, 16), (81fdfeff, 16)] not its errno (0-6 a namespace bit not EPERM, 7-11 a non-namespace set not EINVAL), 30=fork refused
```

## batch-2 S9 — run `20261104-062311Z-771788-000000`

```
assertion `left == right` failed: child exit 16: 0=ok, 70=arming failed, 10+i=row i of [(20800, 1), (2000800, 1), (4000800, 1), (8000800, 1), (10000800, 1), (20000800, 1), (40000800, 1), (800, 16), (7d0700, 16), (14111, 16), (1200811, 16), (c1fdfeff, 16)] not its errno (0-6 a namespace bit not EPERM, 7-11 a non-namespace set not EINVAL), 30=fork refused
```

## batch-2 S12 — run `20261104-062712Z-878379-000000`

```
assertion `left == right` failed: child exit 21: 0=ok, 70=arming failed, 10+i=row i of [(20800, 1), (2000800, 1), (4000800, 1), (8000800, 1), (10000800, 1), (20000800, 1), (40000800, 1), (800, 16), (7d0700, 16), (14111, 16), (1200811, 16), (81fdfeff, 16)] not its errno (0-6 a namespace bit not EPERM, 7-11 a non-namespace set not EINVAL), 30=fork refused
```

## batch-2 S1 (the live probe's real nested-userns row) — run `20261104-061641Z-542194-000000`

```
clone-ns: real CLONE_NEWUSER|SIGCHLD: errno=0, expected 1
```

## batch-1 S1 (head ac7dc337, superseded) — run `20261104-060026Z-117770-000000`

```
clone-ns: real CLONE_NEWUSER|SIGCHLD: errno=0, expected 1
```

## batch-1 control (head ac7dc337, superseded) — run `20261104-060849Z-430320-000000`

```
PASS [   0.002s] (1/7) proxenos-agent-entrypoint seccomp_filter::tests::clone_namespace_flags_are_the_seven_clone_new_bits
PASS [   0.003s] (2/7) proxenos-sandbox backend::seccomp::tests::in_guest_allowlist_matches_the_oci_allowlist
PASS [   0.003s] (3/7) proxenos-sandbox backend::seccomp::tests::clone_namespace_mask_covers_each_namespace_flag_and_no_process_flag
PASS [   0.003s] (4/7) proxenos-sandbox backend::seccomp::tests::default_profile_allows_clone_only_without_namespace_flags
PASS [   0.004s] (5/7) proxenos-agent-entrypoint seccomp_filter::tests::clone_with_a_namespace_flag_returns_eperm_after_arming
PASS [   0.006s] (6/7) proxenos-sandbox backend::seccomp::tests::profile_as_loaded_refuses_clone_namespace_flags
PASS [   5.925s] (7/7) proxenos-sandbox::integration native_linux::seccomp_blocks_clone_namespace_flags
Summary [   5.935s] 7 tests run: 7 passed, 4049 skipped
```

