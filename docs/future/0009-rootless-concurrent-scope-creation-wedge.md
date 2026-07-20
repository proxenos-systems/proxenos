# future/0009 — rootless systemd-user wedges under concurrent container creation

> **Status:** Open
> **Kind:** defect
> **Severity:** minor
> **Blocking:** Not blocking; dev-host test reliability only (CI tests
> self-skip on unprivileged). Mitigated: the live suites serialize container
> creation
> **Note:** Mitigated in tests by serialization. Affects the rootless
> `native_linux.rs` integration suite when many create-dependent tests run
> concurrently; does NOT affect CI (those tests self-skip on unprivileged
> runners) and does NOT affect production (`proxd` creates sandboxes on
> demand, not in a ~13-wide burst). A dev-host test-reliability issue, now
> worked around.
> **First flagged:** v1.0/phase-4.9, on x86_64 Aurora (rootless, systemd-user
> cgroups).
> **Owner:** founder

## Summary

On the rootless backend, `NativeLinuxBackend::create()` places each container in
a systemd **transient scope** under the user slice, created over the per-user
session bus (dbus) via youki's systemd cgroup manager (ADR 0008). When MANY such
creations happen concurrently — as they do when `cargo test` runs the
create-dependent `native_linux.rs` tests in parallel (default ~13-way) — the
systemd-user manager intermittently **wedges**: a container init gets stuck and
the owning test hangs (visible as `... has been running for over 60 seconds`,
typically on the exec-heavy tests), leaking the transient scope.

It is **not** a memory/OOM issue (observed with ~96 GiB free) and **not** caused
by any one test — non-credential exec tests (`exec_in_echo_hello`) are among
those that hang. It is inherent to concurrent scope creation over the session
bus.

## Measured wedge rate (x86_64 Aurora, 2026-06-03)

Full `native_linux` integration suite (13 create-dependent tests), per run:

| `--test-threads` | runs | passes | wedges |
|---|---|---|---|
| 1 (serial)       | 2    | 2      | 0      |
| 4                | 6    | 5      | 1      |

`--test-threads=4` wedged ~1-in-6 (~17%); only fully-serial creation was
wedge-free. The wedge probability rises with concurrency, so no bounded count
`> 1` is reliable — the only wedge-proof level is serial creation.

## Mitigation (in place)

Both live test files serialize container creation through a process-wide
`tokio::sync::Mutex` acquired at the top of each test
(`serial_guard()` in `crates/proxenos-sandbox/tests/native_linux.rs` and
`crates/proxenos-daemon/tests/integration/sandbox_live_e2e.rs`). Container creation never
overlaps, so `cargo test` (at any `--test-threads`, including the
`cargo test --workspace` default) is reliable. Cost: the native_linux integration
suite runs sequentially (~38s) instead of ~7-13s, which is acceptable for an
integration suite.

When a pre-mitigation run wedged it leaked transient scopes; clean up with:

```sh
for s in $(systemctl --user list-units 'proxenos-*' --all --no-legend | awk '{print $1}'); do
  systemctl --user stop "$s"
done
systemctl --user reset-failed
```

## Follow-up (optional, pre-release)

- Determine whether the wedge is a youki-0.6.0 systemd-manager issue, a
  systemd-user/dbus throughput limit, or our supervisor — and whether a retry /
  backoff around scope creation would let bounded parallelism be safe.
- If a privileged (root, cgroupfs) CI lane is added for these tests, re-measure:
  the cgroupfs manager does not go through the session bus and may not wedge, in
  which case the serialization could be relaxed for root mode.
