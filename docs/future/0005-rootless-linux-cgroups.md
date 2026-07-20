# future/0005 — rootless cgroups for the native-Linux backend

> **Status:** Resolved
> **Kind:** limitation
> **Resolved:** foundation/4.9 — Option 1, systemd cgroup manager (rootless
> user.slice scopes).
> **Blocking:** Not blocking any release (prod `proxd` runs privileged);
> dev/test ergonomics. Proper fix (rootless → systemd user-slice) is its own
> milestone
> **Note:** A non-root daemon (`host_uid != 0`) now hands youki a systemd
> `user.slice:proxenos:<id>` cgroup path; the systemd manager creates a
> transient scope under the delegated user slice over the per-user session
> bus, and the supervisor derives the cgroup fs path from
> `/proc/<init_pid>/cgroup`. The full `native_linux` integration suite runs
> (not skips) and passes rootless. **Scoping:** rootless drops the mount-level
> read-only rootfs (youki 0.6.0 cannot remount root RO in a user namespace)
> and relies on landlock alone, which is landlock-ABI-dependent (≥6.2 for full
> parity; see the "rootless RO" rule in docs/architecture/invariants.md). Both
> modes work and auto-select on `host_uid`. Per **ADR 0008 (Accepted)**
> rootless is the default and root is the explicit fallback; the
> operator-facing mode reporting + root-mode coverage are a pre-release step
> (release-engineering-followups.md). The original analysis below is retained
> for context.
> **Status (original):** Open.
> **Severity (original):** Minor. Dev/test ergonomics only — production
> `proxd` runs privileged (root or with a delegated cgroup subtree), so this
> does not affect shipped behavior. It blocks running the create-dependent
> `native_linux` integration tests on an unprivileged dev host.
> **First flagged:** v1.0/3.4 egress verification on x86_64 Aurora
> (2026-05-31).
> **Owner:** founder

## Summary

On an unprivileged host, `NativeLinuxBackend::create()` fails before the
container starts:

```
backend.create failed: libcontainer create: failed to create container:
  cgroup error: failed to open /sys/fs/cgroup/cgroup.subtree_control:
  Permission denied (os error 13)
```

Root cause: the backend uses youki's **cgroupfs** driver
(`native_linux.rs::start_container`, `with_systemd(false)`) with the
**absolute** OCI cgroup path `cgroupsPath = /proxenos/<sandbox_id>`
(`oci_spec.rs::build_linux`). To place a cgroup at `/sys/fs/cgroup/proxenos/<id>`,
youki must enable controllers by writing the **root** cgroup's
`cgroup.subtree_control` — which only root can do. User namespaces (the
part the backend documents as "unprivileged") work fine; it is specifically
the cgroup setup that needs privilege.

Confirmed during verification that this still fails even inside a delegated
`systemd-run --user --scope -p Delegate=yes` (where the invoking user owns a
writable `cgroup.subtree_control` in its own scope): the cgroupfs driver
addresses the absolute root path and ignores the delegated subtree.

## Impact

All create-dependent `crates/proxenos-sandbox/tests/native_linux.rs` tests
(`egress_policy_registered_on_create_unregistered_on_destroy`,
`create_destroy_round_trip`, `exec_in_echo_hello`, `signal_sent_audited`,
`credential_injection_writes_env`, `seccomp_blocks_keyctl`,
`landlock_blocks_etc_write`, `memory_limit_terminates`,
`wall_clock_terminates`) **self-skip** on an unprivileged host — the skip is
an early `return`, so they report `... ok` and look like they ran unless run
with `--nocapture`. Only `reconcile_recovers_orphaned_sandbox` (no live
create) and the hermetic unit/`egress_uds` tests exercise real logic
unprivileged. CI green on these privileged tests should be read as
"compiled + skipped", not "exercised", unless the CI host grants cgroup
access.

## Normative touch-points (must move in lockstep)

Any change here must keep two documented invariants aligned:

- `oci_spec.rs::build_linux` — `cgroupsPath = /proxenos/<id>`
  (CLAUDE.md "Proxenos's cgroup path is `/proxenos/<sandbox_id>`").
- `native_linux.rs` — supervisor `cgroup_path = /sys/fs/cgroup/proxenos/<id>`,
  read by `supervisor_task.rs::read_oom_kill_count` as
  `${cgroup_path}/memory.events` for OOM-vs-graceful classification.

If the rootless path differs from `/proxenos/<id>`, both the OCI spec and
the supervisor's `memory.events` path must derive from the same source.

## Options considered

1. **Rootless → systemd cgroup manager under the user slice** *(proper fix).*
   Detect `euid != 0` (or inability to write the root cgroup) and switch to
   `with_systemd(true)` with a systemd-slice cgroup path. youki's systemd
   manager creates the scope under `/user.slice/user-<uid>.slice/
   user@<uid>.service/...`, which is properly delegated (controllers
   `cpu memory pids` available, `subtree_control` writable — verified on the
   Aurora host). The supervisor then derives the actual cgroup from
   `/proc/<init_pid>/cgroup` instead of the hard-coded path. Preserves
   resource enforcement; matches how rootless podman/runc behave. Cost: a
   second cgroup-manager code path, a dependency on `systemd --user` + the
   session bus being reachable from the daemon, and edits to both normative
   sites + the supervisor. Belongs in its own milestone with its own tests.

2. **Minimal dev-gated cgroup-less mode.** Detect rootless → omit
   `cgroupsPath`/resources so youki skips cgroup setup; `create()` succeeds
   with no enforcement, and `memory.events` is absent (the OOM read already
   degrades to 0). Smallest change, but silently drops memory/cpu/pids
   limits — a footgun unless loudly gated as dev-only, and
   `memory_limit_terminates` can't pass under it.

3. **One-time privileged cgroup delegation for test hosts (no code change).**
   Document a one-time root step that pre-creates `/sys/fs/cgroup/proxenos`,
   enables controllers in the root `subtree_control`, and `chown`s it to the
   test user. Unverified whether youki then avoids touching the root
   `subtree_control`; needs an empirical check. Keeps production behavior
   unchanged.

## Recommendation

Option 1 is the correct long-term answer but is a real milestone touching
normative invariants and the supervisor; it should not ride on an egress
branch. Near term, keep the production-privileged model and treat the
privileged `native_linux` tests as requiring cgroup access (root, a
delegated subtree, or a privileged CI lane). Schedule Option 1 explicitly
when rootless dev ergonomics become a priority.
