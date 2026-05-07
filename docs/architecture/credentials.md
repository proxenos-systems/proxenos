# Credentials architecture

> Status: Phase 3 complete (workspace 0.0.2). This document captures
> the credential broker as implemented in milestones 3.1–3.10. Phase 4
> consumes `Broker::use_handle_from_sandbox` for env-var injection at
> sandbox spawn; Phase 5+ wires `Broker::use_handle` to outbound
> syscalls.

## Threat model

A compromised agent must not be able to exfiltrate the credentials
it uses, even though it does need to *use* them — to push to GitHub,
fetch from a private npm registry, sign a Docker manifest, etc. The
ambient-authority model where any process running as the user can
read every secret in the user's keyring is exactly the failure mode
prompt injection makes urgent.

The broker's defining property: **secrets never enter agent context,
agent process memory, log files, or persistent state outside the
OS-protected backend**. Agents and tasks receive `HandleId` UUIDs;
the broker attaches the secret bytes to outbound operations at the
moment of use and zeroizes them immediately after.

## Architecture

The broker has two persistence layers:

- **Metadata layer** — `credentials` and `credential_handles` rows in
  `state.db`. Carries the credential id, owner user, provider, kind,
  scopes, label, timestamps, and a backend-specific reference to the
  secret. Never holds the secret bytes.
- **Secret layer** — the OS keychain (macOS Keychain, Linux/WSL
  Secret Service via D-Bus) or the in-memory `MemoryBackend` for
  tests. Stores secret values addressed by the reference recorded in
  the metadata layer.

The `StorageBackend` trait abstracts the secret layer:

```rust
trait StorageBackend {
    async fn put(&self, ref_hint: &str, secret: &Secret) -> Result<String, BackendError>;
    async fn get(&self, reference: &str) -> Result<Secret, BackendError>;
    async fn delete(&self, reference: &str) -> Result<(), BackendError>;
    fn kind(&self) -> &'static str;
}
```

Production daemons construct `KeyringBackend` (service name
`"solenoid"`); tests use `MemoryBackend` behind the
`test-memory-backend` feature.

## Secret hygiene

The `Secret` type wraps `Zeroizing<Vec<u8>>` and is the one place in
the codebase where secret bytes live in process memory at all
(outside the backend). Four `compile_fail` doctests on the type
enforce structural invariants:

1. No `Display` impl — `format!("{}", s)` does not compile.
2. No `Serialize` impl — `serde_json::to_string(&s)` does not compile.
3. No `PartialEq` impl — `s == s` does not compile.
4. No public field access — `s.0` does not compile.

`Debug` redacts: `Secret(<redacted, N bytes>)`, never the bytes.

At the IPC dispatch boundary, inbound `bytes` fields carrying secret
material (`EnrollCredentialRequest.secret`, `RotateCredentialRequest.new_secret`)
are *moved* into `Zeroizing<Vec<u8>>` immediately after prost decode,
with the original prost-owned `Vec<u8>` replaced by `Vec::new()`.
This is load-bearing because prost has no allocator hook for
zeroize-on-drop on its generated types — the discipline lives at the
boundary.

## Credential lifecycle

Every operation is gated by a Phase 2 capability (`CredentialManage`
for `enroll`/`rotate`/`revoke`; `CredentialUse` for `issue_handle` /
`use_handle`) and audited.

```
                        IPC dispatch arm              Broker
                        ----------------              ------
EnrollCredential   →    engine.check(manage_cap_id)
                        manage_pass = ...
                        broker.enroll(manage_pass, ...)
                                              →       backend.put(...)
                                                      store.insert_credential(...)
                                                      audit.append(credential.enrolled)
```

`enroll` and `rotate` use **backend-first ordering**: the backend
write happens before the metadata insert. If the metadata insert
fails, the broker attempts a compensating backend delete; if that
*also* fails, startup reconciliation cleans up the orphan on next
daemon boot.

A per-credential `Arc<Mutex<()>>` map serializes `rotate` against
concurrent `use_handle`. `revoke` also acquires the mutex so it
doesn't pull the secret out from under an in-flight `use_handle`.
The map is swept on revoke (entry removed when no callers hold the
`Arc`) so long-running daemons don't accumulate stale guards.

## Handle lifecycle

A handle authorizes a session or task to use a credential without
ever seeing the secret bytes:

```
credential_handles row:
  id                       UUID  -- opaque to agents
  credential_id            UUID  -- target
  authorizing_capability   UUID  -- the CapabilityId of the CredentialUse cap
  granted_to_session       UUID  -- exactly one of session/task is set
  granted_to_task          UUID
  granted_by_session       UUID  -- IPC session that called IssueHandle
  allowed_operations       JSON  -- subset of CredentialOperation
  use_count_limit          INT?  -- nullable (unlimited)
  use_count                INT
  granted_at               TEXT
  expires_at               TEXT
  revoked_at, revoke_reason
```

`use_handle` validation order:

1. Load the handle row (404 → `HandleNotFound`).
2. Validate binding (task-bound handles require `calling_task` to
   match; session-bound handles tolerate task callers).
3. Validate `operation` is in `allowed_operations`.
4. **Re-validate `authorizing_capability` via `engine.check`**.
   This catches the case where the underlying `CredentialUse`
   capability was revoked, expired, or attenuated below the
   requested operation *after* the handle was issued. The
   engine.check call also emits its own `capability.checked` /
   `capability.denied` audit, so the chain has two perspectives on
   every handle use (cap-side and handle-side).
5. **Atomic `increment_handle_use_count` via a single conditional
   UPDATE**. Encodes "not revoked AND not expired AND under limit"
   in one round trip. No per-handle mutex needed — this is what
   gives the broker its "exactly N succeed under N parallel
   attempts" property.
6. Acquire per-credential mutex (serializes against rotate).
7. Re-fetch credential metadata; reject if revoked.
8. Backend `get` for the secret bytes.
9. Best-effort `update_last_used`.
10. Audit `handle.used` on success / `handle.use_denied` with a
    reason string on every failure path.

Reason strings for `handle.use_denied` are append-only: `"not_found"`,
`"expired"`, `"revoked"`, `"binding_mismatch"`, `"operation_not_permitted"`,
`"use_limit_exceeded"`, `"authorizing_capability_invalid"`,
`"credential_revoked"`, `"credential_not_found"`, `"internal"`.

## Sandbox-aware fetch (Phase 4 forward-compat)

`Broker::use_handle_from_sandbox(handle_id, operation, calling_task,
calling_sandbox)` differs from `use_handle` only in the audit
event's `calling_sandbox` field. Phase 4's sandbox supervisor calls
this when injecting credentials into container environments at
spawn time. The convention reuses the `calling_sandbox` field name
established by Phase 2's `CapabilityCheckedPayload`.

## Startup reconciliation

`Broker::reconcile()` runs at daemon boot, after the backend
doctor passes:

- Walks every active credential row.
- For each, probes the backend for the matching reference.
- On `BackendError::NotFound`, marks the metadata revoked with
  reason `"orphaned: backend entry missing on startup"` and emits
  `credential.revoked` (with empty `authorizing_capability` —
  system-driven revocation).
- Backend-kind mismatches are logged but skipped (the credential
  was enrolled under a different backend; not an orphan).
- Other backend errors (`Unavailable`, `PermissionDenied`) are
  logged but not revoked — the backend may simply be locked.

Backend-without-metadata orphans are *not* detectable from the
metadata side because the `keyring` crate doesn't expose
enumeration. The unique `"solenoid"` service name limits the
practical risk of cross-app collisions; if it becomes a concern,
v2 can ship a platform-native sweep.

## Audit attribution

Phase 3 grows the audit registry from 9 to 16 kinds:

- `credential.enrolled` (3.5)
- `credential.rotated` (3.5)
- `credential.revoked` (3.5)
- `handle.issued` (3.6)
- `handle.revoked` (3.6)
- `handle.used` (3.6) — carries `calling_sandbox`, populated only by
  `use_handle_from_sandbox`
- `handle.use_denied` (3.6) — every failure path, with reason string

Every kind has a matching `// AUDITED:` marker in
`proto/audit_events.proto` and an `impl AuditPayload` in
`solenoid-audit`. The `proto_audited_markers_match_registered_kinds`
test enforces lockstep at compile time.

## Wire layer

Phase 3 adds 7 RPCs at oneof tags 30–36. No new wire error codes —
every `CredentialError` variant maps to one of the existing 8
strings:

| Variant | Wire code |
| --- | --- |
| `NotFound`, `HandleNotFound` | `not_found` |
| `Revoked`, `HandleRevoked`, `HandleExpired`, `AuthorizingCapabilityInvalid` | `revoked` |
| `HandleUseLimitExceeded`, `HandleBindingMismatch`, `OperationNotPermitted`, `NotAuthorized` | `permission_denied` |
| `DuplicateLabel`, `InvalidInput(_)` | `bad_request` |
| `Backend(NotFound)` | `not_found` |
| `Backend(PermissionDenied/Unavailable)` | `unavailable` |
| `Backend(Other)`, `AuditWrite`, `Storage` | `internal` |

Ownership opacity is preserved at the dispatch layer: credentials
or handles owned by another user return `not_found`, never
`permission_denied` (mirrors Phase 2's `GetCapability` rule).

## Verified on Linux

Phase 3 milestone 3.11 (2026-05-06) validated the keyring backend
on Aurora Linux (rpm-ostree-based, KDE Plasma 6) against the live
KDE Secret Service implementation. Provider:
`org.kde.secretservicecompat`, hosted in the same `ksecretd`
process that owns `org.kde.ksecretd` and `org.kde.kwalletd6`.

What was validated:

- Workspace builds cleanly with the system toolchain (`rustc
  1.95.0`) once `dbus-1.pc` is on `PKG_CONFIG_PATH`. Aurora's base
  image doesn't ship `dbus-devel` headers; the workspace built with
  `PKG_CONFIG_PATH=/home/linuxbrew/.linuxbrew/opt/dbus/lib/pkgconfig`
  pointing at brew-installed `dbus`. `brew install dbus` is the
  preferred path on rpm-ostree systems (no reboot, no overlay);
  `rpm-ostree install dbus-devel pkgconf-pkg-config` is also
  valid but slower.
- Four-check acceptance gate (`fmt`, `clippy -D warnings`, `test`,
  `doc -D warnings`) all green: 243 unit/integration tests + 5
  ignored.
- `solenoid-doctor probe` round-trips the ASCII probe sentinel
  cleanly under both the `solenoid` and `solenoid-test` services.
- `solenoid-daemon` boot sequence runs end-to-end (`audit chain
  verified` → `capability templates seeded` → `backend doctor probe
  ok` → `credential reconcile complete` → `ready`) and shuts down
  cleanly on SIGINT.
- Edge cases:
  - A bogus `DBUS_SESSION_BUS_ADDRESS` produces a clear
    `backend doctor probe failed; check that the keychain
    (macOS) or Secret Service (Linux/WSL) is reachable, or set
    SOLENOID_SKIP_BACKEND_DOCTOR=1 if intentional` error with the
    underlying D-Bus connect failure in the cause chain. The
    daemon exits before reaching `ready`.
  - `SOLENOID_SKIP_BACKEND_DOCTOR=1` is a working escape hatch:
    the daemon logs `SOLENOID_SKIP_BACKEND_DOCTOR set; skipping
    backend probe` at WARN level, skips the probe, runs
    reconciliation, and reaches `ready`.

### Known limitation: KDE `secretservicecompat` is not binary-safe

The `secretservicecompat` shim that KDE provides for the
freedesktop Secret Service API stores values through KWallet's
`QString` storage internally. Any byte in the secret value with the
high bit set (`>= 0x80`) is reinterpreted as invalid UTF-8 and
replaced with U+FFFD (`0xEF 0xBF 0xBD`) on the way through. ASCII
content round-trips correctly; non-ASCII binary blobs (X.509 DER,
raw Ed25519 bytes, etc.) are corrupted.

The `keyring`-crate side is already using the binary-safe D-Bus
byte-array API; the corruption happens server-side. GNOME Keyring
and macOS Keychain are both binary-safe and unaffected.

For Phase 3 v1, the documented credential kinds (`api_key`,
`oauth_token`, `ssh_private_key` in PEM form, `username_password`,
`generic`) are ASCII or base64 in normal use, so this limitation is
not user-impacting in v1. The
`binary_round_trip_handles_non_utf8_bytes` smoke test in
`crates/solenoid-credentials/tests/keyring_smoke.rs` now probes
binary-safety with a single `0xFF` byte at the start and skips its
full-range assertion (with an `eprintln!` notice) when the backend
isn't binary-safe.

If a future credential kind needs raw binary bytes on KDE,
candidate fixes are: (a) base64-wrap secrets at the broker layer
before backend `put`, (b) use a binary-safe Secret Service provider
on Plasma (KeePassXC's built-in service, GNOME Keyring), or (c)
bypass the `secretservicecompat` shim and talk to KWallet directly.
None are pursued in v1.

## v2 evolution paths

Documented for the orchestration phase that follows Phase 3 +
hardening:

- **OAuth refresh tokens**: v1 stores them passively. v2 adds a
  background sweep that emits warning audits when `expires_at`
  approaches; user runs `cred rotate` manually. Auto-redemption
  is a separate v3 item.
- **Encrypted-file backend** for headless Linux without Secret
  Service: not in v1 (the daemon refuses to start when the doctor
  probe can't reach the backend). v2 design item with its own
  constraints (key derivation, sealing, user passphrase, optional
  HSM).
- **Out-of-process broker**: keeps secrets out of the daemon's
  address space. The broker's API contract already supports it
  (calls already async-await; backend trait is `Send + Sync`).
- **Per-provider scope attenuation** (Amendment Principle 13):
  `CredentialUse` extended with model class, $/day cap, time
  window, allowed-callers. The proto encoding does not preclude
  this — `CredentialOperation` is `#[non_exhaustive]`, and adding
  scope fields to `CredentialUseGrant` is additive.
- **HSM backends**: TPM-backed secret storage on Linux,
  Secure Enclave direct-binding on macOS. v1 sits above the
  platform keychain abstraction.

## Orchestration-layer forward-compat

Per the orchestration addendum, Phase 3 makes these structural
commitments to keep later phases additive:

- `CredentialKind` is `#[non_exhaustive]` — code outside the
  `solenoid-credentials` crate must not match exhaustively on it.
  Future variants (cloud-provider key pairs, GPG keys, etc.) extend
  the enum without breaking downstream consumers.
- `Kernel` carries `Arc<dyn Broker>` from milestone 3.8 onward,
  even though Phase 3 has no syscall consumer beyond the new
  credential RPCs. Later phases drop in `HttpRequest` / inference
  syscalls additively.
- Future `HandleUsedPayload` / `HandleUseDeniedPayload` extensions
  for adapter / pool attribution are additive proto-field adds at
  *new* tag numbers when the orchestration layer ships those
  concepts. Phase 3 doesn't pre-add empty fields — that would be
  dead schema.

[See `docs/phase-2-capability-amendment.md` Principle 13 and the
orchestration-addendum forward-compat section in the Phase 3 plan
for the full reasoning.]
