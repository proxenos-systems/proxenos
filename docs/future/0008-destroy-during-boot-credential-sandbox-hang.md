# future/0008 — destroy() of a still-booting credential sandbox can wedge under high parallelism

> **Status:** Open
> **Kind:** defect
> **Severity:** minor
> **Blocking:** Not blocking; test-only (rootless, high parallelism).
> Production destroys *ready* sandboxes, which works. Mitigated in tests by
> not destroying a still-booting credential sandbox
> **Note:** Worked around in tests. Only observed in the rootless
> `native_linux.rs` integration suite when MANY container-creating tests run
> concurrently (`cargo test` default parallelism, ~13 simultaneous
> `create()`s). The normal lifecycle —
> `create → (await handshake) → exec → destroy`, where `destroy()` runs
> against a sandbox that has already completed its control-channel handshake
> — works (the daemon live e2e `Test A` does exactly this and passes). No
> production path destroys a sandbox in the sub-second window between
> `create()` returning and the entrypoint's handshake completing.
> **First flagged:** v1.0/phase-4.9, while adding the credential heap-scrub
> integration test on x86_64 Aurora (rootless, systemd-user cgroups).
> **Owner:** founder

## Summary

Calling `NativeLinuxBackend::destroy()` on a sandbox that carries an
`EnvValue::Credential` (so `create()` has registered a per-sandbox
`pending_credentials` entry and a control-channel accept loop) **immediately
after `create()` returns** — i.e. while the container is still booting and
before its entrypoint has connected + completed the handshake — can hang the
test process when it happens concurrently with the high-volume container
creation of the rest of the suite.

Empirically isolated during 4.9:

- `credential_injection_writes_env` (credential sandbox, **no destroy**): passes
  at full suite parallelism.
- `create_destroy_round_trip` (**destroy**, **no credential**): passes at full
  suite parallelism.
- A new test combining **credential + immediate destroy()**: the lone test left
  hanging in the otherwise-green 13-test parallel run. Removing the immediate
  `destroy()` (letting the harness drop tear the state dir down, mirroring
  `credential_injection_writes_env`) made the full suite pass in ~7s with no
  leaked scopes.

The two ingredients together — a pending control-channel/credential-delivery
accept loop AND a `destroy()` that aborts it mid-boot — are what trip it; either
alone is fine. The most likely shape is a race between `destroy()`'s teardown
(aborting the accept loop / clearing `pending_credentials` / killing the
cgroup-scoped processes) and the in-flight container boot + control-listener
setup, made reachable only when the rootless systemd-user manager is under heavy
concurrent transient-scope load.

## Why it is not blocking 4.9

The create→exec→destroy demo destroys a *ready* sandbox (post-handshake), which
is the supported and exercised path. This issue is specific to destroying during
the boot window, which only the test harness does (and only by accident, when
asserting a create-time invariant that does not need the sandbox afterward).

## Follow-up

- Reproduce deterministically (a `destroy()` call injected at a controlled point
  during the boot/handshake window) outside the parallel suite to confirm the
  race and pinpoint the lock/order at fault (candidate sites:
  `native_linux.rs` `destroy()` vs. the per-sandbox control accept loop and the
  `pending_credentials` map; the rootless systemd cgroup-scope teardown over
  dbus).
- Decide whether `destroy()` should serialize against an in-progress handshake
  (e.g. take the same per-sandbox lock the accept loop holds, or wait for /
  cancel the accept loop cleanly before tearing down the scope).
- Until then, integration tests that only need a create-time assertion should
  not `destroy()` a credential sandbox mid-boot (see the comment in
  `credential_bytes_not_added_to_daemon_heap_by_create`).
