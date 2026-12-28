# proxenos-credentials

The credential broker. Stores secret material in OS-protected
storage (macOS Keychain, Linux/WSL Secret Service via D-Bus, or
in-memory for tests), exposes opaque `HandleId` values to agents
and tasks, and attaches the actual secret to outbound operations
at the moment of use.

> Defining property: **stored secrets lie in the OS-protected
> backend, and proxd writes them to no log file and no state of its
> own**. The owner can choose to put a secret into a sandbox, by
> naming it in a recipe; then every program in that sandbox can
> read it.

The architecture deep-dive lives in
[`docs/architecture/credentials.md`](../../docs/architecture/credentials.md).
This README is the per-crate quickstart.

## What lives here

- `secret.rs` — `Secret(Zeroizing<Vec<u8>>)` wrapper. Four
  `compile_fail` doctests enforce: no `Display`, no `Serialize`,
  no `PartialEq`, no public field access. `Debug` redacts as
  `Secret(<redacted, N bytes>)`.
- `error.rs` — `CredentialError` (the broker's error surface) and
  `BackendError` (the storage trait's). Both `#[non_exhaustive]`.
- `backend/` — `StorageBackend` async trait. Implementations:
  - `KeyringBackend` (production; macOS Keychain + Linux/WSL
    Secret Service via the [`keyring`] crate)
  - `MemoryBackend` (tests; gated behind `test-memory-backend`
    feature)
- `store.rs` — `CredentialStore` over the shared `proxenos-store`
  pool. Includes the atomic `increment_handle_use_count` UPDATE
  that gives the broker its "exactly N succeed under N parallel
  attempts" property without a per-handle mutex.
- `broker.rs` — `Broker` trait + `BrokerImpl`. Composes the store,
  a `Box<dyn StorageBackend>`, the Phase 2 `CapabilityEngine`, and
  the audit log. Per-credential `tokio::sync::Mutex` map serializes
  rotate/use; entries swept on revoke.

[`keyring`]: https://crates.io/crates/keyring

## Reviewer rules

A small set of rules that keep the crate's security posture
intact. Reviewers should reject PRs that violate them.

1. **No `Display` / `Serialize` / `PartialEq` / public field
   access on `Secret`.** Four `compile_fail` doctests enforce
   this; if any of them ever start compiling, a regression has
   landed. The hygiene exists because `Display` leaks bytes through
   any logger, `Serialize` leaks through any serde-aware codec,
   `PartialEq` opens timing side channels on byte comparison, and
   a public field bypasses every one of those defenses.
2. **No exhaustive `match` on `CredentialKind` outside this
   crate.** The enum is `#[non_exhaustive]` on purpose; future
   variants (cloud-provider key pairs, GPG keys, etc.) extend it
   additively. Downstream code must accept that future variants
   will appear.
3. **Inbound IPC `bytes` fields carrying secret material must be
   moved into `Zeroizing<Vec<u8>>` at the dispatch boundary**
   (see `proxenos-kernel/src/dispatch.rs`'s
   `handle_enroll_credential` / `handle_rotate_credential`). The
   prost-generated `Vec<u8>` field type has no allocator hook;
   the discipline of `std::mem::take`-into-`Zeroizing` is what
   makes the boundary safe.
4. **Backend-first ordering for `enroll` and `rotate`.** Backend
   write happens before the metadata insert; metadata-write
   failure triggers a compensating backend delete. Reversing this
   order would create a window where the metadata says a
   credential exists but the backend has no entry — exactly the
   orphan that startup reconciliation has to clean up.
5. **`use_handle` re-validates `authorizing_capability` on every
   call.** Catches post-issuance revocation of the underlying
   `CredentialUse` capability. The 2-step pattern (load handle →
   `engine.check` on the cap → atomic increment → backend get)
   is load-bearing; combining steps would either weaken the
   re-check or break the atomic-increment property.

## Backends

Production daemons construct `KeyringBackend::new()` (default
service name `"proxenos"`). Tests use `MemoryBackend` behind the
`test-memory-backend` feature.

The `proxenos-doctor` CLI (in the sibling crate) wraps
`KeyringBackend` for diagnostics:

```bash
proxenos-doctor probe                       # probe production "proxenos"
proxenos-doctor probe --service proxenos-test  # probe the test namespace
proxenos-doctor clean-test                  # wipe smoke-test cruft
```

The `#[ignore]`-gated keyring smoke tests in
`tests/integration/keyring_smoke.rs` use `"proxenos-test"` so test entries are
segregated from production entries. Run them via:

```bash
cargo test -p proxenos-credentials --test integration keyring_smoke -- --ignored
```

## Lifecycle methods (Broker trait)

| Method | Required cap | Audits |
| --- | --- | --- |
| `enroll` | `CredentialManage` | `credential.enrolled` |
| `rotate` | `CredentialManage` | `credential.rotated` |
| `revoke` | `CredentialManage` | `credential.revoked` |
| `get_metadata`, `list_for_user` | none (self-list opacity rule) | — |
| `issue_handle` | `CredentialUse` covering cred + ops | `handle.issued` |
| `revoke_handle` | self-owned (dispatch checks ownership) | `handle.revoked` |
| `use_handle` | re-validates the handle's stored cap | `handle.used` or `handle.use_denied` |
| `use_handle_from_sandbox` | same as `use_handle` | same, with `calling_sandbox` populated |

`get_handle` is also on the trait — used by the dispatch layer to
look up a handle's backing credential for ownership checks before
calling `revoke_handle`.

## Forward-compat (Phase 4+)

`Broker::use_handle_from_sandbox(handle_id, operation,
calling_task, calling_sandbox)` ships in Phase 3 as the entry
point Phase 4's sandbox supervisor will call when injecting
credentials into container environments at spawn time. It differs
from `use_handle` only in the audit event's `calling_sandbox`
field. The convention reuses the `calling_sandbox` field name
established by Phase 2's `CapabilityCheckedPayload`.

## v2 evolution paths

Documented in
[`docs/architecture/credentials.md`](../../docs/architecture/credentials.md):
OAuth refresh, encrypted-file backend for headless Linux,
out-of-process broker, per-provider scope attenuation
(Amendment Principle 13), HSM backends.

## v1 credential-zeroization gap (Phase 4.4 → closed by v1-prelim-housekeeping H.3, 2026-05-21)

**Historical context.** At Phase 4.4 close, the
`Broker::use_handle_from_sandbox` resolution path used by
`NativeLinuxBackend::create` resolved credentials INSIDE
`create()`, wrapped the daemon-side env list in
`Zeroizing<String>`, and let the resolved bytes flow through
`oci_spec::Spec.process.env` (a `Vec<String>` with no Zeroizing) →
`serde_json::to_string_pretty(&oci)` (non-Zeroizing String) →
`config.json` on tmpfs. The macOS AVF backend had the analogous
problem with the kernel cmdline String. PRD line 833's
heap-scrub mandate was deferred at Phase 4 close because no
clean fix was available without rearchitecting.

**Closure (H.3).** Credential resolution is now deferred out of
`create()` entirely and onto a post-handshake `CredentialEnv`
control-channel frame (tag 12 of
`proto/sandbox_control.proto::SandboxControlFrame.body`).
`backend.create()` walks `spec.env` once, separates
`EnvValue::Literal` entries (which still flow into the
kernel cmdline) from `EnvValue::Credential` entries (which are
stashed in a per-sandbox `pending_credentials` map keyed by
`SandboxId`). The broker is never called from `create()`. After
the entrypoint's handshake completes, the backend resolves each
pending entry via `Broker::use_handle_from_sandbox`, builds a
`CredentialEnv` frame, and ships it through the
`LiveControlChannel`. The control-channel owner task scrubs the
in-frame `String` values via `String::zeroize()` immediately
after the connection's send returns successfully.

The heap-scrub test (PRD line 833 mandate) is
`create_neither_resolves_a_credential_nor_shows_it_to_the_vmm` in
`crates/proxenos-sandbox/tests/integration/firecracker.rs`; until ADR 0039
removed the Linux container it was
`credential_bytes_not_added_to_daemon_heap_by_create`. It enforces the
create-time invariant without a look at raw memory: it runs
`create()` with an `EnvValue::Credential` whose handle does not
exist. `use_handle_from_sandbox` (the SOLE path that decrypts a
credential to plaintext) would refuse that handle and fail the
create, so a create that succeeds never asked the broker, and no
plaintext was produced in the daemon at create time. The test also
checks that the credential waits for the handshake and that
neither its name nor its handle is in what the VMM was sent. An
earlier `/proc/self/mem` differential-scan formulation
was rejected: scanning the live process's address space is racy
under parallel-test memory churn AND deadlocks against the
concurrent `clone()`/`mmap` activity of the other
container-creating tests in the same test binary.
`a_credential_waits_for_the_handshake_and_is_on_no_command_line`
(`proxenos-sandbox`) covers the same deferral deterministically where the
backends build the guest's environment (`guest_env_literals`).

See [`docs/future/0001-oci-spec-env-zeroization.md`](../../docs/future/0001-oci-spec-env-zeroization.md)
for the full option trade-offs and residual-window
documentation. The CLAUDE.md "credential-zeroization" normative
invariant captures the post-H.3 invariants.

## Spec pointers

- `docs/foundation/phase-3-credential-broker.md` — normative PRD.
- `docs/architecture/credentials.md` — cross-crate architecture
  deep-dive.
- `docs/user/credentials-wsl.md` — Secret Service setup for WSL
  users.
- `proto/audit_events.proto`, `proto/ipc.proto` — wire schemas.
