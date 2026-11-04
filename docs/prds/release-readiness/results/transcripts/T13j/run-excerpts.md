# T13j — run excerpts: batch-1 and batch-2 rows (superseded, cited by heads ac7dc337 and 5ce459d5) and batch-3 rows (the live-cited batch, d71e6153), each section headed by its batch and extraction time

Each line below is `grep` output from the run's own `stdout.log`/`stderr.log`, copied verbatim from
`~/fleet/proxenos-rr-seccomp/.panoptest/runs/<id>/` on odin (panoptest 0.6.0-dev). The first sections were extracted 2026-11-03 22:49:22 PST; later sections carry their own times.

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


# Batch-3 (head d71e6153, live-cited; extracted 2026-11-03 23:32:24 PST)

## batch-3 S1 — run `20261104-071752Z-1167777-000000`

```
clone-ns: real CLONE_NEWUSER|SIGCHLD: errno=0, expected 1
```

## batch-3 S3 (operands swapped: the namespace rows reach the kernel) — run `20261104-071927Z-1225213-000000`

```
assertion `left == right` failed: expected probe exit 0 (every clone row as expected); stderr: clone-ns: CLONE_NEWNS|CLONE_SIGHAND: errno=22, expected 1
clone-ns: CLONE_NEWCGROUP|CLONE_SIGHAND: errno=22, expected 1
clone-ns: CLONE_NEWIPC|CLONE_SIGHAND: errno=22, expected 1
clone-ns: CLONE_NEWNET|CLONE_SIGHAND: errno=22, expected 1
clone-ns: CLONE_NEWPID|CLONE_SIGHAND: errno=22, expected 1
clone-ns: CLONE_NEWUSER|CLONE_SIGHAND: errno=22, expected 1
clone-ns: CLONE_NEWUTS|CLONE_SIGHAND: errno=22, expected 1
clone-ns: real CLONE_NEWUSER|SIGCHLD: errno=0, expected 1
loaded-profile: CLONE_NEWCGROUP: rc=-1 errno=22 want=1 ok=false
loaded-profile: CLONE_NEWIPC: rc=-1 errno=22 want=1 ok=false
loaded-profile: CLONE_NEWNET: rc=-1 errno=22 want=1 ok=false
loaded-profile: CLONE_NEWNS: rc=-1 errno=22 want=1 ok=false
loaded-profile: CLONE_NEWPID: rc=-1 errno=22 want=1 ok=false
loaded-profile: CLONE_NEWUSER: rc=-1 errno=22 want=1 ok=false
loaded-profile: CLONE_NEWUTS: rc=-1 errno=22 want=1 ok=false
```

## batch-3 S5 — run `20261104-072102Z-1282134-000000`

```
assertion `left == right` failed: child exit 10: 0=ok, 70=arming failed, 10+i=row i of [(20800, 1), (2000800, 1), (4000800, 1), (8000800, 1), (10000800, 1), (20000800, 1), (40000800, 1), (800, 16), (7d0700, 16), (14111, 16), (1200811, 16), (81fdfeff, 16)] not its errno (0-6 a namespace bit not EPERM, 7-11 a non-namespace set not EINVAL), 30=fork refused
```

## batch-3 S6 — run `20261104-072144Z-1310492-000000`

```
assertion `left == right` failed: child exit 16: 0=ok, 70=arming failed, 10+i=row i of [(20800, 1), (2000800, 1), (4000800, 1), (8000800, 1), (10000800, 1), (20000800, 1), (40000800, 1), (800, 16), (7d0700, 16), (14111, 16), (1200811, 16), (81fdfeff, 16)] not its errno (0-6 a namespace bit not EPERM, 7-11 a non-namespace set not EINVAL), 30=fork refused
```

## batch-3 S7 — run `20261104-072223Z-1338311-000000`

```
assertion `left == right` failed: child exit 10: 0=ok, 70=arming failed, 10+i=row i of [(20800, 1), (2000800, 1), (4000800, 1), (8000800, 1), (10000800, 1), (20000800, 1), (40000800, 1), (800, 16), (7d0700, 16), (14111, 16), (1200811, 16), (81fdfeff, 16)] not its errno (0-6 a namespace bit not EPERM, 7-11 a non-namespace set not EINVAL), 30=fork refused
```

## batch-3 S8 — run `20261104-072303Z-1366613-000000`

```
assertion `left == right` failed: child exit 18: 0=ok, 70=arming failed, 10+i=row i of [(20800, 1), (2000800, 1), (4000800, 1), (8000800, 1), (10000800, 1), (20000800, 1), (40000800, 1), (800, 16), (7d0700, 16), (14111, 16), (1200811, 16), (81fdfeff, 16)] not its errno (0-6 a namespace bit not EPERM, 7-11 a non-namespace set not EINVAL), 30=fork refused
failed to spawn thread: Os { code: 1, kind: PermissionDenied, message: "Operation not permitted" }
```

## batch-3 S9 — run `20261104-072348Z-1395029-000000`

```
assertion `left == right` failed: child exit 16: 0=ok, 70=arming failed, 10+i=row i of [(20800, 1), (2000800, 1), (4000800, 1), (8000800, 1), (10000800, 1), (20000800, 1), (40000800, 1), (800, 16), (7d0700, 16), (14111, 16), (1200811, 16), (c1fdfeff, 16)] not its errno (0-6 a namespace bit not EPERM, 7-11 a non-namespace set not EINVAL), 30=fork refused
```

## batch-3 S12 — run `20261104-072610Z-1480370-000000`

```
assertion `left == right` failed: child exit 21: 0=ok, 70=arming failed, 10+i=row i of [(20800, 1), (2000800, 1), (4000800, 1), (8000800, 1), (10000800, 1), (20000800, 1), (40000800, 1), (800, 16), (7d0700, 16), (14111, 16), (1200811, 16), (81fdfeff, 16)] not its errno (0-6 a namespace bit not EPERM, 7-11 a non-namespace set not EINVAL), 30=fork refused
```

## batch-3 S13 — run `20261104-072650Z-1508688-000000`

```
failed to spawn thread: Os { code: 1, kind: PermissionDenied, message: "Operation not permitted" }
```

## batch-3 S14 — run `20261104-072730Z-1536487-000000`

```
failed to spawn thread: Os { code: 1, kind: PermissionDenied, message: "Operation not permitted" }
```

## batch-3 control — run `20261104-072814Z-1564783-000000`

```
PASS [   0.002s] (1/8) proxenos-agent-entrypoint seccomp_filter::tests::clone_namespace_flags_are_the_seven_clone_new_bits
PASS [   0.003s] (2/8) proxenos-sandbox backend::seccomp::tests::default_profile_allows_clone_only_without_namespace_flags
PASS [   0.003s] (3/8) proxenos-sandbox backend::seccomp::tests::clone_namespace_mask_covers_each_namespace_flag_and_no_process_flag
PASS [   0.003s] (4/8) proxenos-sandbox backend::seccomp::tests::in_guest_allowlist_matches_the_oci_allowlist
PASS [   0.004s] (5/8) proxenos-agent-entrypoint seccomp_filter::tests::clone_with_a_namespace_flag_returns_eperm_after_arming
PASS [   0.007s] (6/8) proxenos-sandbox backend::seccomp::tests::profile_as_loaded_refuses_clone_namespace_flags
PASS [   0.008s] (7/8) proxenos-agent-entrypoint seccomp_filter::tests::a_thread_and_a_spawn_work_under_the_armed_in_guest_stack
PASS [   5.941s] (8/8) proxenos-sandbox::integration native_linux::seccomp_blocks_clone_namespace_flags
Summary [   5.950s] 8 tests run: 8 passed, 4049 skipped
```


# Added 2026-11-03 23:39:31 PST: the rows the close text cites that the sections above lacked

## batch-1 S3 (head ac7dc337; operands swapped) — run `20261104-060206Z-174851-000000`

```
assertion `left == right` failed: expected probe exit 0 (every clone row as expected); stderr: clone-ns: CLONE_NEWNS|CLONE_SIGHAND: errno=22, expected 1
clone-ns: CLONE_NEWCGROUP|CLONE_SIGHAND: errno=22, expected 1
clone-ns: CLONE_NEWIPC|CLONE_SIGHAND: errno=22, expected 1
clone-ns: CLONE_NEWNET|CLONE_SIGHAND: errno=22, expected 1
clone-ns: CLONE_NEWPID|CLONE_SIGHAND: errno=22, expected 1
clone-ns: CLONE_NEWUSER|CLONE_SIGHAND: errno=22, expected 1
clone-ns: CLONE_NEWUTS|CLONE_SIGHAND: errno=22, expected 1
clone-ns: real CLONE_NEWUSER|SIGCHLD: errno=0, expected 1
```

## batch-2 S3 (head 5ce459d5; operands swapped) — run `20261104-061817Z-600076-000000`

```
assertion `left == right` failed: expected probe exit 0 (every clone row as expected); stderr: clone-ns: CLONE_NEWNS|CLONE_SIGHAND: errno=22, expected 1
clone-ns: CLONE_NEWCGROUP|CLONE_SIGHAND: errno=22, expected 1
clone-ns: CLONE_NEWIPC|CLONE_SIGHAND: errno=22, expected 1
clone-ns: CLONE_NEWNET|CLONE_SIGHAND: errno=22, expected 1
clone-ns: CLONE_NEWPID|CLONE_SIGHAND: errno=22, expected 1
clone-ns: CLONE_NEWUSER|CLONE_SIGHAND: errno=22, expected 1
clone-ns: CLONE_NEWUTS|CLONE_SIGHAND: errno=22, expected 1
clone-ns: real CLONE_NEWUSER|SIGCHLD: errno=0, expected 1
```

## batch-3 S8, the thread-and-spawn pin (wait status 25856 = exit 101) — run `20261104-072303Z-1366613-000000`

```
failed to spawn thread: Os { code: 1, kind: PermissionDenied, message: "Operation not permitted" }
the armed child did not report a working thread and spawn (status ExitStatus(unix_wait_status(25856))); stderr:
```

## batch-3 S13, the thread-and-spawn pin (wait status 25856 = exit 101) — run `20261104-072650Z-1508688-000000`

```
failed to spawn thread: Os { code: 1, kind: PermissionDenied, message: "Operation not permitted" }
the armed child did not report a working thread and spawn (status ExitStatus(unix_wait_status(25856))); stderr:
```

## batch-3 S14, the thread-and-spawn pin (wait status 25856 = exit 101) — run `20261104-072730Z-1536487-000000`

```
failed to spawn thread: Os { code: 1, kind: PermissionDenied, message: "Operation not permitted" }
the armed child did not report a working thread and spawn (status ExitStatus(unix_wait_status(25856))); stderr:
```

