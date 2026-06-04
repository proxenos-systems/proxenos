# Phase 3 — Credential broker (shipped)

> **Status:** Shipped. Close commits: `4e0c5d4` (3.10 macOS close), `7c38315` (3.11 Linux validation), `82326f1` (3.12 WSL validation).
> **Source of truth:** `docs/foundation/phase-3-credential-broker.md` in the code repo (40k).
> **Architecture deep-dive:** `docs/architecture/credentials.md` in the code repo.
> **Crates introduced:** `proxenos-credentials` (5,252 LOC, 14 source files, 6 test suites), `proxenos-doctor` (222 LOC).
> *Metrics note: LOC / file / test counts in this summary are a snapshot at the close commit — not maintained (later cross-cutting work grows these crates). `tokei` + `git log` are authoritative.*

## What ships

The credential broker. Secrets live in the OS keychain, never in agent memory; access is via opaque handles; every operation is capability-gated and audited; the broker is reachable end-to-end through IPC.

**Concrete capabilities at close:**

- `Broker` trait with operations: `enroll`, `rotate`, `revoke`, `get_metadata`, `list_for_user`, `issue_handle`, `get_handle`, `revoke_handle`, `use_handle`, `use_handle_from_sandbox`, `reconcile`.
- `BrokerImpl` composing `CredentialStore`, `Box<dyn StorageBackend>`, `Arc<dyn CapabilityEngine>`, `Arc<dyn AuditLog>`.
- `Secret` type: `Zeroizing<Vec<u8>>` inner, redaction-aware `Debug`, no `Display` / `Serialize` / `PartialEq` (four `compile_fail` doctests catch regressions at compile time).
- `StorageBackend` trait with two implementations: `KeyringBackend` (production; uses `keyring` crate v3 with `apple-native` + `sync-secret-service` + `crypto-rust` features) and `MemoryBackend` (test-only, gated behind `test-memory-backend` feature, used by the daemon for `--backend memory` E2E tests).
- `CredentialStore` — SQLite-backed metadata: credentials table, credential_handles table with `authorizing_capability` FK to capabilities table.
- `proxenos-doctor` standalone CLI: keychain diagnostics + test-cruft cleanup against the `proxenos-test` service name (production uses `proxenos`).
- 7 audit kinds: `credential.{enrolled, rotated, revoked}`, `handle.{issued, revoked, used, use_denied}`. The `handle.use_denied` reason strings (`not_found`, `expired`, `revoked`, `binding_mismatch`, `operation_not_permitted`, `use_limit_exceeded`, `authorizing_capability_invalid`, `credential_revoked`, `credential_not_found`, `internal`) are append-only.
- 7 IPC RPCs at oneof tags 30–36 (`enroll_credential`, `list_credentials`, `revoke_credential`, `rotate_credential`, `issue_handle`, `revoke_handle`, `get_credential_metadata`). No `UseHandle` RPC by design — handle use is kernel-internal only.

## use_handle validation sequence

The load-bearing 10-step sequence in `BrokerImpl::use_handle_inner` (re-verified during code review):

1. Load handle.
2. Validate binding (task-bound handles require matching `calling_task`).
3. Validate operation in allowed set.
4. Re-validate authorizing capability via `engine.check(handle.authorizing_capability, required_grant, ctx)` — catches post-issuance revocation/expiry/attenuation.
5. Atomic increment use_count via single conditional `UPDATE` returning rows-affected (encodes "not revoked AND not expired AND under limit" in one statement). On 0 rows affected, re-load to distinguish revoked / expired / limit-exceeded.
6. Acquire per-credential mutex (serializes vs rotate).
7. Re-fetch credential metadata; reject if revoked.
8. Fetch from backend.
9. Best-effort `update_last_used`.
10. Audit `handle.used` (or `handle.use_denied` with typed reason on failure).

## Normative invariants that landed

- **`Secret` has no `Display`, `Serialize`, `PartialEq`, or public field access.** Four `compile_fail` doctests enforce at compile time.
- **Inbound IPC `bytes` fields carrying secret material are zeroized at the dispatch boundary.** `EnrollCredentialRequest.secret` and `RotateCredentialRequest.new_secret` are moved via `std::mem::take` into `Zeroizing<Vec<u8>>` immediately after decode in `proxenos-kernel/src/dispatch.rs`.
- **Backend-first ordering for enroll/rotate.** Backend `put` happens before metadata insert/update. Failed metadata triggers a compensating backend `delete`; if that fails too, startup reconciliation cleans up the orphan.
- **`use_handle` re-validates `authorizing_capability` on every call.** The validation order (load handle → binding → operation → engine.check → atomic increment → backend get) is load-bearing.
- **Service-name segregation.** Production uses keyring service name `proxenos`; `#[ignore]`-gated tests use `proxenos-test`. `proxenos-doctor clean-test` operates only on `proxenos-test`.

## Platform validation status

| Platform | Backend | Round-trip | Binary-safe | Status |
|---|---|---|---|---|
| macOS | Keychain | ✓ | ✓ | Validated end-to-end (3.10) |
| Linux + GNOME Keyring | Secret Service | ✓ | ✓ | Validated on Ubuntu 24.04 (3.12) |
| Linux + KDE `secretservicecompat` | Secret Service | ✓ | ✗ (QString U+FFFD-replaces high-bit) | Validated on Aurora; binary smoke self-skips on non-binary-safe backends (3.11) |
| WSL + GNOME Keyring | Secret Service | ✓ | ✓ | Validated (3.12) |
| WSL + KeePassXC 2.7.6 | Secret Service | ✓ | ✗ (same QString issue) | Validated; documented in `docs/user/credentials-wsl.md` (3.12) |

Of the three Secret Service implementations verified, only GNOME Keyring round-trips arbitrary bytes cleanly. The `binary_round_trip_handles_non_utf8_bytes` smoke test self-skips on non-binary-safe backends.

## Divergences from the original PRD

- **None at the API level.** The PRD shipped as written.
- **Migration squash:** the pre-0.0.2 four-migration sequence (identity, audit, capabilities, credentials) was squashed into `0001_initial.sql` at the 0.0.1 → 0.0.2 boundary while still pre-release. The append-only invariant resets there; future schema changes ship as new migrations on top.
- **Documented v1 zeroization gap (closed 2026-05-21 in v1-prelim-housekeeping H.3):** at Phase 3 close, the heap-scrub test required by PRD line 833 was *deferred* — `oci_spec::Spec.process.env` is `Vec<String>` (no Zeroizing), `serde_json::to_string` allocates a non-Zeroizing String, and the resulting `config.json` lives on tmpfs. Phase 4.4d's post-start `remove_file(config.json)` shrank the on-disk window from sandbox-lifetime to microseconds, but heap copies in oci-spec's internal `Vec<String>` survived until `create()`'s frame dropped. v1-prelim-housekeeping H.3 closed this by deferring credential resolution out of `create()` and onto a post-handshake `CredentialEnv` control-channel frame at tag 12 of `proto/sandbox_control.proto::SandboxControlFrame.body`; the heap-scrub test (`credential_bytes_not_added_to_daemon_heap_by_create` in `crates/proxenos-sandbox/tests/native_linux.rs`) now enforces a create-time differential invariant. See [`docs/future/0001-oci-spec-env-zeroization.md`](../future/0001-oci-spec-env-zeroization.md) for the option trade-offs and residual-window documentation.

## Testing

- `broker_handles.rs` — 19 tests covering every handle error path (binding mismatch, operation not permitted, use-limit exceeded, post-issuance capability revocation, expired, revoked, concurrent contention).
- `broker_writes.rs` — broker enroll/rotate/revoke paths.
- `store.rs` — store integration tests.
- `reconcile.rs` — orphan reconciliation.
- `backend_memory.rs` — memory backend.
- `keyring_smoke.rs` — `#[ignore]`-gated, runs against the user's actual keychain.
- `credentials_e2e.rs` in `proxenos-daemon/tests/` — end-to-end through IPC against a real daemon subprocess with `--backend memory`, including multi-user isolation check.

## What this enables for v1.0

- **All hosted-provider routing.** API keys for Anthropic, OpenAI, etc., live in the OS keychain. The v1.0 routing engine calls `Broker::use_handle` (with a fresh `CapabilityCheckPass`) to attach the right key to outbound requests.
- **All harness service credentials.** GitHub, GitLab, npm, AWS, SSH — the harness sandbox calls back over the daemon socket; the daemon resolves the handle via `use_handle_from_sandbox` and attaches the credential.
- **Per-credential audit attribution.** Every credential use is recorded with the calling sandbox, calling task, capability used.

## What's *not* in Phase 3 (and not in v1.0 without additional work)

- **Budget enforcement.** No per-handle dollar caps, no per-credential token-cost tracking. v1.0 could add this if the routing engine needs it; the credential broker doesn't enforce it today.
- **Model-class scoping on handles.** No `allowed_models` field. If the v1.0 routing engine needs per-handle model restrictions, the capability layer (`CapabilityGrant::CredentialUse`) is the right place — extend the grant or add a sibling.
- **Predictive cost reservation.** No reserve-then-commit pattern.
- **OAuth flow execution.** v1 stores OAuth tokens but the user pastes the result of an external flow.
- **Native Windows DPAPI.** Windows is WSL-only; the WSL-side Secret Service handles credentials.
