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

The broker's defining property: **stored secrets lie in the
OS-protected backend, and proxd writes them to no log file and no
state of its own**. Agents and tasks receive `HandleId` UUIDs. For an
operation that proxd does itself, such as a model request, proxd adds
the secret outside the sandbox; the agent never has it. proxd keeps a
hosted model's key in its own memory after the first use, until the
key is found revoked or missing, or proxd stops. When a provider
refuses the key in a probe, proxd reads it from the backend again and
keeps that copy. It checks at every use that the key is not revoked.
The owner can choose to put a secret into a sandbox, by naming it in a
recipe; then every program in that sandbox can read it. A recipe that
calls a provider directly does this, and so does the interactive
Claude Code recipe ([`harness-recipes.md`](harness-recipes.md)).

This property extends to the **network egress path**. A
`DnsAllowList` sandbox's only off-box byte-stream route is the daemon's
egress proxy, which is **CONNECT-passthrough**: it reads the destination
host from the `CONNECT` line but never terminates TLS, so a
credential a harness legitimately places in an `Authorization`
header travels inside end-to-end TLS the proxy cannot read. Brokered
credentials and mediated egress coexist precisely because of this;
the one mode that would break it (`NetworkPolicy.mitm_enabled`, a
TLS-terminating proxy) is deferred to v1.x and refused at
sandbox-create. See [`network-policy.md`](network-policy.md).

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
`"proxenos"`); tests use `MemoryBackend` behind the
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

## The probe at startup

Before it listens, `proxd` writes, reads and deletes one test entry in the
backend, and refuses to start when that fails (`run_backend_doctor`). On Linux
a login can start `proxd` before the program that answers for the Secret
Service is up, so `proxd` first reads the entry, which does not exist yet, and
reads again for up to 10 seconds while the answer is
`BackendError::Unavailable`. That is also the answer on a machine with no
password store, which then refuses 10 seconds later than it could. Once the
store says that there is no such entry, the write is tried once; any other error
ends the start at once. The write is not repeated, because it can open the
password prompt, and a closed prompt arrives as `Unavailable` too: `keyring`
drops that error and then fails to write into the locked store. The login service
then starts `proxd` again after 2 seconds, and that start can ask again. The
service file sets no limit on these starts (`StartLimitIntervalSec=0`); one that
was written before it had that line gets it when it is next written. The 10
seconds do not cut off a prompt that the write opened. macOS and Windows do not
wait: they write at once.

KeePassXC with a locked database is different, by the source of its 2.7.9;
nobody has seen it. There a search opens the unlock dialog itself
(`UnlockBeforeSearch`, on by default) and answers when that closes, while
`dbus-secret-service` waits 2 seconds for each answer. So a start can give up
after about 12 seconds with the dialog open. If a person presses Cancel while a
read waits, that reads as "no such entry", and the write follows, which opens
the dialog again: for its own search, to unlock the database, and for the new
entry. So a person who cancels each at once sees four in one start; without the
read it would be three. After a Cancel in the half second between two reads the
next read opens the dialog again, and one start has up to five such reads (owed
`release-readiness/t9/191`).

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
enumeration. The unique `"proxenos"` service name limits the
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
`proxenos-audit`. The `proto_audited_markers_match_registered_kinds`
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
- `proxenos-doctor probe` round-trips the ASCII probe sentinel
  cleanly under both the `proxenos` and `proxenos-test` services.
- `proxenos-daemon` boot sequence runs end-to-end (`audit chain
  verified` → `capability templates seeded` → `backend doctor probe
  ok` → `credential reconcile complete` → `ready`) and shuts down
  cleanly on SIGINT.
- Edge cases:
  - A bogus `DBUS_SESSION_BUS_ADDRESS` produces a clear
    `backend doctor probe failed; check that the keychain
    (macOS) or Secret Service (Linux/WSL) is reachable, or set
    PROXENOS_SKIP_BACKEND_DOCTOR=1 if intentional` error with the
    underlying D-Bus connect failure in the cause chain. The
    daemon exits before reaching `ready`.
  - `PROXENOS_SKIP_BACKEND_DOCTOR=1` is a working escape hatch:
    the daemon logs `PROXENOS_SKIP_BACKEND_DOCTOR set; skipping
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
`crates/proxenos-credentials/tests/integration/keyring_smoke.rs` now probes
binary-safety with a single `0xFF` byte at the start and skips its
full-range assertion (with an `eprintln!` notice) when the backend
isn't binary-safe.

If a future credential kind needs raw binary bytes on KDE,
candidate fixes are: (a) base64-wrap secrets at the broker layer
before backend `put`, (b) use a binary-safe Secret Service provider
on Plasma (GNOME Keyring is the only verified one — KeePassXC's
FdoSecrets implementation has the same UTF-8 corruption issue, see
"Verified on WSL" below), or (c) bypass the `secretservicecompat`
shim and talk to KWallet directly. None are pursued in v1.

## Verified on WSL

Phase 3 milestone 3.12 (2026-05-06) validated the keyring backend
on WSL2 against both Secret Service implementations the user doc
walks: GNOME Keyring 46.1 (Path A) and KeePassXC 2.7.6 (Path B).
Host: Windows 11 with WSLg; distro: Ubuntu 24.04.4 LTS (Noble
Numbat); kernel: `6.6.87.2-microsoft-standard-WSL2`. Toolchain:
`rustc 1.95.0`. Session bus owned by `dbus.service` under
`systemd --user` (per `dbus-user-session`).

What was validated on both paths:

- Workspace builds cleanly with `protobuf-compiler libdbus-1-dev
  pkg-config` only — `libsecret-1-dev` is **not** required (the
  `keyring` crate uses `sync-secret-service` over the system's `libdbus`, not
  `libsecret`). The user doc previously listed `libsecret-1-dev`
  as a prereq; corrected in 3.12.
- Four-check acceptance gate (`fmt`, `clippy -D warnings`, `test`,
  `doc -D warnings`) green: 243 unit/integration tests + 5
  ignored.
- `proxenos-doctor probe` round-trips cleanly under both the
  `proxenos` and `proxenos-test` services.
- `proxenos-daemon` boot sequence runs end-to-end (`audit chain
  verified` → `capability templates seeded` → `backend doctor
  probe ok` → `credential reconcile complete` → `ready`) and
  shuts down cleanly on SIGINT.
- The `#[ignore]`-gated keyring smoke (4 tests) passes 4/4 on
  both paths.

### Path A — GNOME Keyring 46.1

Binary-safe: yes. The `binary_round_trip_handles_non_utf8_bytes`
smoke completes its full-range assertion without self-skipping —
contrast with KDE's `secretservicecompat` (3.11 finding) and
KeePassXC (Path B below).

First-run recipe required clarification from the user doc as
written. The doc had presented `gnome-keyring-daemon --unlock` and
`gnome-keyring-daemon --start --components=...` as alternative
invocations; on a fresh WSL with no prior keyring, **both are
required in sequence**:

```bash
echo -n "<password>" | gnome-keyring-daemon --unlock --components=secrets
gnome-keyring-daemon --start --components=secrets,pkcs11,ssh
```

`--unlock` alone creates `~/.local/share/keyrings/login.keyring`
on disk with the chosen password but does not register the `login`
collection on D-Bus. Running `proxenos-doctor probe` against that
state fails with `Object does not exist at path
"/org/freedesktop/secrets/collection/login"`. The `--start`
invocation is what surfaces the collection on the session bus.
The user doc's first-run section now documents both steps.

The doc's rc-script for re-establishing the keyring across
`wsl --shutdown` had two bugs that 3.12 fixed:

- `pgrep -u "$USER" gnome-keyring-daemon` always returned no
  match — Linux kernel truncates `/proc/.../comm` to 15
  characters, but `gnome-keyring-daemon` is 20. Fixed to
  `pgrep -u "$USER" -f gnome-keyring-daemon`.
- The script ran only `--start`, omitting the `--unlock` step
  that's required if the daemon was fully terminated. Fixed to
  run both in sequence.

A simulated `wsl --shutdown` recovery (kill all
`gnome-keyring-daemon` processes, run the corrected rc-script
snippet) re-established a working `login` collection and the
keyring smoke passed 4/4 against the recovered state. Note this
is a **partial** simulation: a real `wsl --shutdown` also
restarts `dbus-daemon` itself and the `systemd --user` session
bus, neither of which the daemon-kill simulation exercises.
Validating those is a follow-up exercise for a later session.

### Path B — KeePassXC 2.7.6

Binary-safe: **no**. The `binary_round_trip_handles_non_utf8_bytes`
smoke self-skipped its full-range assertion with the same
`Got [239, 191, 189] for [0xFF]` symptom as KDE's
`secretservicecompat` (3.11). KeePassXC's FdoSecrets storage path
goes through Qt's `QString` machinery, which interprets non-UTF-8
bytes as invalid and substitutes U+FFFD. ASCII content (the v1
documented kinds: `api_key`, `oauth_token`, PEM-formatted
`ssh_private_key`, `username_password`, `generic`) round-trips
fine.

This generalizes the 3.11 KDE finding: of the three Secret
Service providers verified to date, only **GNOME Keyring is
binary-safe**. KDE's compat shim and KeePassXC's FdoSecrets
implementation both go through QString-based storage and corrupt
bytes ≥ 0x80.

Other Path B observations:

- KeePassXC and `gnome-keyring` compete for `org.freedesktop.secrets`
  on the same session bus. On Ubuntu 24.04 with `dbus-user-session`
  configured and both packages installed, systemd-user prefers
  `gnome-keyring-daemon` for auto-activation. Switching to
  KeePassXC requires either uninstalling `gnome-keyring`,
  killing its daemon before launching KeePassXC, or masking the
  systemd-user activation. Documented in the user doc's "Caveats
  for the KeePassXC path".
- KeePassXC's per-database "exposed group" setting is GUI-only
  in 2.7.6 (no `keepassxc-cli` command, stored inside the kdbx
  custom-data). The application-wide `[FdoSecrets]` toggle in
  `~/.config/keepassxc/keepassxc.ini` is editable, but per-database
  groups must be configured through **Database → Database Settings
  → Secret Service Integration**. The user doc previously omitted
  the per-database step.
- The exposed collection is named after the database filename
  (URL-encoded), not `login`. The keyring crate resolves via the
  `default` alias, so this is transparent to the broker, but
  scripts that hard-code `/collection/login` (e.g. in inspection
  recipes) will not match.
- With `ConfirmAccessItem=true` (the default), KeePassXC pops a
  GUI dialog on every read. This blocks unattended daemon
  startup; the doc now recommends setting `ConfirmAccessItem=false`
  for daemon use.

### Additional doc fixes folded into 3.12

- Removed `libsecret-1-dev` from the build-prereq list (workspace
  doesn't link against it).
- Added `libsecret-tools` to the prereqs (the doc's
  troubleshooting section uses `secret-tool` for inspection but
  never listed it).
- Added a troubleshooting entry for the
  `Object does not exist at path .../collection/login` error.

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
  `proxenos-credentials` crate must not match exhaustively on it.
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

[See `docs/architecture/amendments/01-worker-tiering-and-provider-boundary.md`
Principle 13 and the orchestration-addendum forward-compat section
in the Phase 3 plan for the full reasoning.]
