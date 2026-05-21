# Phase 3 — Credential Broker

> **Status**: Specification, ready for implementation
> **Depends on**: Phase 1 (audit, identity, sessions, IPC), Phase 2 (capabilities — credential use requires a `CredentialUse` capability)
> **Required by**: Phase 4 (MCP stdio subprocess env injection — Phase 6 rewires this to use the sandbox substrate), Phase 5 (credential handles referenced from context), Phase 6 (MCP server auth), Phase 7 (A2A peer auth)
> **Estimated effort**: 2–3 weeks for one experienced Rust developer

## Overview

Phase 3 introduces the credential broker, the subsystem that holds API tokens, OAuth credentials, SSH keys, and any other secret material. The broker stores secret values in OS-protected storage (Keychain on macOS, Secret Service on Linux — including WSL running a Secret Service implementation), exposes only opaque handles to agents and tasks, attaches the actual secret to outbound requests at the moment of use, and records every operation in the audit log under capability attribution.

The defining property: **secrets never enter agent context, agent process memory, log files, or persistent state outside of the OS-protected backend**. A compromised agent cannot exfiltrate the credentials it uses, because it never has them.

For v1, because the only agent backend is Claude Code authenticated via the user's Max subscription, the broker does **not** manage Anthropic API keys — Claude Code handles its own auth. The broker exists for the credentials agents need to do work *in* their tasks: GitHub tokens, GitLab tokens, npm tokens, SSH keys for `git push`, AWS credentials for tests, cloud provider tokens, and so on. v1 ships with the broker fully functional even though only a few credential kinds are actually wired to syscalls in this phase.

## Goals

1. Provide cross-platform (Linux, macOS, WSL), OS-keychain-backed storage for arbitrary secret material.
2. Define a credential metadata model in SQLite referencing keychain entries by opaque ID.
3. Define a credential handle type safe to pass to tasks and agents — an opaque UUID with scope and lifetime metadata, never the secret itself.
4. Implement enrollment, listing, rotation, revocation, and use-time fetch, all gated by capabilities from Phase 2 and all audited.
5. Enforce rigorous in-memory hygiene: minimal lifetime, zeroized on drop, never logged, never serialized except to the keychain backend.
6. Integrate with Phase 1's session model and Phase 2's capability engine — credentials are owned by users, access is gated by `CredentialUse` and `CredentialManage` capabilities, every operation is capability-checked and audited.
7. Expose a `Broker::use_handle_from_sandbox` pathway so Phase 4's sandbox substrate can fetch secrets for injection into sandbox environments without touching the secret in the sandbox's process space.

## Non-goals

- Credential discovery or import from external password managers.
- Multi-user credential sharing.
- OAuth flow execution. v1 supports OAuth tokens as a credential kind but the user pastes the result of an external flow; the daemon does not implement OAuth client logic.
- HSM backends (TPM, Secure Enclave direct binding). v1 uses the platform keychain above HSMs.
- Automatic credential refresh. v1 stores refresh tokens but does not auto-refresh.
- Wiring credentials to outbound syscalls (HTTP, Git push, etc.). Phase 5+ does the wiring; Phase 3 ships the broker.
- Native Windows support (DPAPI). Windows is WSL-only in v1; the WSL-side Secret Service handles credentials.
- Injecting credentials into running sandbox environments. Phase 3 provides the fetch primitive; Phase 4 consumes it.

## Architecture

### Storage layering

The broker has two persistence layers:

- **Metadata layer** — a row in the `credentials` table in `state.db`. Contains the credential ID, owner user, provider, kind, scopes, label, timestamps, and a backend-specific reference to the secret (e.g., the keychain item name). Does not contain the secret value.
- **Secret layer** — the OS keychain, accessed through the `keyring` crate or platform-specific code. Contains the secret value, addressed by the reference stored in the metadata layer.

A `Broker` always touches both layers atomically from the caller's perspective. Operations that fail mid-way leave the system in a recoverable state via startup reconciliation.

### Handle layering

When a task needs to use a credential, it does not receive the credential itself. It receives a **credential handle** — a row in the `credential_handles` table that records:

- A fresh UUID (the handle ID, opaque to the agent)
- The credential ID it points to
- The capability that authorizes the grant (a `CapabilityId` of a `CredentialUse` capability)
- The task ID (or session ID) it was granted to
- The set of operations that may use it
- An expiry
- An optional use-count limit

When an agent issues a syscall that wants to use a credential, the syscall carries the handle ID. The broker:

1. Validates the handle (not expired, not revoked, use count not exceeded, operation is permitted).
2. Consults the capability engine: does the capability backing this handle still permit the requested operation? (This catches the case where the capability was revoked after the handle was issued.)
3. Fetches the secret from the keychain.
4. Attaches it to the outbound operation (e.g., `Authorization` header for HTTP).
5. Zeroizes the in-memory secret immediately after dispatch.
6. Emits an audit entry.

### In-memory secret hygiene

Every code path that touches a secret value must:

1. Use `zeroize::Zeroizing<Vec<u8>>` or the `Secret` wrapper type, never raw `Vec<u8>` or `String`.
2. Pass the value by reference, never by clone, unless the API boundary forces it (the clone is also `Zeroizing`).
3. Drop the value as early as possible. The function that fetches the secret must not hold it across an `await` that does anything other than dispatch the consuming operation.
4. Never include the value in any `Debug`, `Display`, `Serialize`, or `tracing` output. Implement custom `Debug` for any struct containing a secret that prints `<redacted>`.
5. Never write the value to a file the daemon owns. The only persistent home for a secret is the OS keychain.

The `solenoid-credentials` crate is the one place in the codebase where this discipline is enforced strictly. It uses `#![deny(missing_debug_implementations)]` and requires redaction-aware `Debug` impls for any type with secret material. The CI lane runs a `cargo semver-checks` comparable test to verify no public item exposes secret bytes through `Serialize`, `Display`, or equivalent traits.

### Sandbox-aware fetch semantics (Phase 4 forward-compatibility note)

Phase 4's sandbox substrate will need to inject environment-variable credentials into containers at spawn time. The naive approach — sandbox supervisor fetches the secret and sets it via the container's env before exec — means the supervisor process sees the secret briefly. The better approach, implemented in Phase 4 but enabled here in Phase 3, is that the sandbox supervisor passes the handle ID and the env var name to a one-shot credential injection helper: a tiny dedicated process or kernel thread that fetches the secret, builds the syscall buffer for the container setup, and exits. The broker's `use_handle_from_sandbox` method is the entry point for this pattern.

Phase 3 ships the method with the same contract as `use_handle` but an additional `sandbox_id: SandboxId` parameter for audit attribution. Phase 4 will wire the sandbox supervisor to call it. v1 keeps the supervisor process and the broker in-process in the same daemon, so the secret briefly exists in daemon memory — this is the same trust boundary as any other broker operation. A future out-of-process broker architecture (separate `solenoid-broker` process reachable only by the daemon) is a v2 consideration; the API shape here does not preclude it.

### Crate structure

```
solenoid-credentials/
├── src/
│   ├── lib.rs              — public API and Broker trait
│   ├── store.rs            — SQLite-backed metadata store
│   ├── handle.rs           — Handle type, validation, expiry
│   ├── secret.rs           — Secret type with zeroize
│   ├── error.rs            — CredentialError
│   ├── backend/
│   │   ├── mod.rs          — StorageBackend trait
│   │   ├── keyring.rs      — keyring-crate-based impl (default)
│   │   └── memory.rs       — in-memory test backend (test-only, gated)
│   └── audit.rs            — audit event helpers
└── tests/
    └── e2e.rs              — full enrollment-grant-use-revoke cycle
```

The `keyring` crate (version 3+) provides cross-platform abstraction over Keychain and Secret Service. Sufficient for v1; can be replaced with platform-specific code later for finer ACL control. On WSL, the `keyring` crate targets Secret Service — the user must have a D-Bus Secret Service implementation available (GNOME Keyring or KeePassXC's Secret Service integration are the common choices). On a headless WSL instance with no Secret Service, the broker fails loudly on startup and exits; an `EncryptedFileBackend` for headless environments is deferred to v2 with its own design (key derivation, sealing, user passphrase).

## Data model

### Migration 0004: credentials

```sql
CREATE TABLE credentials (
    id              TEXT PRIMARY KEY NOT NULL,           -- UUID v4
    owner_user      TEXT NOT NULL REFERENCES users(id),
    provider        TEXT NOT NULL,                       -- 'github', 'gitlab', 'npm', 'aws', 'ssh', 'generic'
    kind            TEXT NOT NULL,                       -- 'api_key', 'oauth_token', 'ssh_private_key', 'username_password', 'generic'
    label           TEXT NOT NULL,
    scopes          TEXT NOT NULL,                       -- JSON array of provider-specific scope strings
    backend_kind    TEXT NOT NULL,                       -- 'keyring' | 'memory' (test only)
    backend_ref     TEXT NOT NULL,
    created_at      TEXT NOT NULL,
    last_used_at    TEXT,
    expires_at      TEXT,
    revoked_at      TEXT,
    revoke_reason   TEXT,
    UNIQUE(owner_user, provider, label)
);

CREATE INDEX idx_credentials_owner ON credentials(owner_user);
CREATE INDEX idx_credentials_provider ON credentials(provider);
CREATE INDEX idx_credentials_active ON credentials(revoked_at) WHERE revoked_at IS NULL;

CREATE TABLE credential_handles (
    id                       TEXT PRIMARY KEY NOT NULL,  -- UUID v4, opaque to agents
    credential_id            TEXT NOT NULL REFERENCES credentials(id) ON DELETE CASCADE,
    authorizing_capability   TEXT NOT NULL REFERENCES capabilities(id),
    granted_to_session       TEXT REFERENCES sessions(id),
    granted_to_task          TEXT,                       -- FK added in Phase 5
    granted_by_session       TEXT NOT NULL REFERENCES sessions(id),
    allowed_operations       TEXT NOT NULL,              -- JSON array of operation strings
    use_count_limit          INTEGER,
    use_count                INTEGER NOT NULL DEFAULT 0,
    granted_at               TEXT NOT NULL,
    expires_at               TEXT NOT NULL,
    revoked_at               TEXT,
    revoke_reason            TEXT,

    CHECK ((granted_to_session IS NULL) OR (granted_to_task IS NULL))
);

CREATE INDEX idx_handles_credential ON credential_handles(credential_id);
CREATE INDEX idx_handles_task ON credential_handles(granted_to_task);
CREATE INDEX idx_handles_session ON credential_handles(granted_to_session);
CREATE INDEX idx_handles_capability ON credential_handles(authorizing_capability);
CREATE INDEX idx_handles_active ON credential_handles(revoked_at, expires_at);
```

**No `audit_required` flag.** Per the "always audit" architectural invariant, every handle use emits an audit entry. If volume becomes a concern, retention policy handles it, not selective logging.

### Phase 3 capability templates

```sql
-- owner role gets full credential management.
INSERT INTO capability_templates (...) VALUES
    (..., 'owner', 'CredentialManage', ?, 'session', 'owner.cred_manage.', 3, ...);

-- CredentialUse is not seeded as a template. Individual CredentialUse
-- capabilities are issued explicitly when a handle is granted.
```

## API surface

### Rust types (`solenoid-credentials`)

```rust
use solenoid_types::{CredentialId, HandleId, UserId, SessionId, TaskId, CapabilityId, SandboxId};
use solenoid_capabilities::{CapabilityCheckPass, CapabilityEngine};
use time::OffsetDateTime;
use zeroize::Zeroizing;

#[derive(Debug, Clone)]
pub struct Credential {
    pub id: CredentialId,
    pub owner_user: UserId,
    pub provider: String,
    pub kind: CredentialKind,
    pub label: String,
    pub scopes: Vec<String>,
    pub created_at: OffsetDateTime,
    pub expires_at: Option<OffsetDateTime>,
    pub last_used_at: Option<OffsetDateTime>,
    pub revoked: bool,
    // Note: does NOT contain secret material.
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum CredentialKind {
    ApiKey,
    OAuthToken,
    SshPrivateKey,
    UsernamePassword,
    Generic,
}

/// Operations a handle may authorize. The `CredentialOperation` enum is already
/// defined in solenoid-capabilities (for use in CapabilityGrant::CredentialUse);
/// this crate re-exports it for API ergonomics.
pub use solenoid_capabilities::CredentialOperation;

#[derive(Debug, Clone)]
pub struct CredentialHandle {
    pub id: HandleId,
    pub credential_id: CredentialId,
    pub authorizing_capability: CapabilityId,
    pub granted_to_session: Option<SessionId>,
    pub granted_to_task: Option<TaskId>,
    pub granted_by_session: SessionId,
    pub allowed_operations: Vec<CredentialOperation>,
    pub use_count_limit: Option<u32>,
    pub use_count: u32,
    pub granted_at: OffsetDateTime,
    pub expires_at: OffsetDateTime,
    pub revoked: bool,
}

/// A live secret. Never logged, never serialized, zeroized on drop.
#[derive(Clone)]
pub struct Secret(Zeroizing<Vec<u8>>);

impl Secret {
    pub fn new(bytes: Vec<u8>) -> Self { Self(Zeroizing::new(bytes)) }
    pub fn as_bytes(&self) -> &[u8] { &self.0 }
    pub fn as_str(&self) -> Result<&str, std::str::Utf8Error> { std::str::from_utf8(&self.0) }
    pub fn len(&self) -> usize { self.0.len() }
    pub fn is_empty(&self) -> bool { self.0.is_empty() }
}

impl std::fmt::Debug for Secret {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Secret(<redacted, {} bytes>)", self.0.len())
    }
}

// Deliberately no Display, no Serialize, no PartialEq. A CI lane confirms these
// traits are not implemented for Secret via a compile-fail trybuild test.

#[async_trait::async_trait]
pub trait Broker: Send + Sync {
    /// Enroll a new credential. Requires a `CredentialManage` capability.
    async fn enroll(
        &self,
        manage_pass: CapabilityCheckPass,
        owner: UserId,
        provider: String,
        kind: CredentialKind,
        label: String,
        scopes: Vec<String>,
        secret: Secret,
        expires_at: Option<OffsetDateTime>,
        actor_session: SessionId,
    ) -> Result<Credential, CredentialError>;

    async fn get_metadata(&self, id: CredentialId) -> Result<Option<Credential>, CredentialError>;

    async fn list_for_user(&self, user: UserId) -> Result<Vec<Credential>, CredentialError>;

    /// Rotate requires a `CredentialManage` capability.
    async fn rotate(
        &self,
        manage_pass: CapabilityCheckPass,
        id: CredentialId,
        new_secret: Secret,
        actor_session: SessionId,
    ) -> Result<(), CredentialError>;

    /// Revoke requires a `CredentialManage` capability.
    async fn revoke(
        &self,
        manage_pass: CapabilityCheckPass,
        id: CredentialId,
        reason: String,
        actor_session: SessionId,
    ) -> Result<(), CredentialError>;

    /// Issue a handle. Requires a `CredentialUse` capability that includes the
    /// target credential and the intended operations. The issued handle records
    /// the authorizing capability for traceability.
    async fn issue_handle(
        &self,
        use_pass: CapabilityCheckPass,
        credential_id: CredentialId,
        granted_to_task: Option<TaskId>,
        granted_to_session: Option<SessionId>,
        allowed_operations: Vec<CredentialOperation>,
        ttl: std::time::Duration,
        use_count_limit: Option<u32>,
        actor_session: SessionId,
    ) -> Result<CredentialHandle, CredentialError>;

    async fn revoke_handle(
        &self,
        id: HandleId,
        reason: String,
        actor_session: SessionId,
    ) -> Result<(), CredentialError>;

    /// Fetch the secret material for a handle, validate the handle, validate
    /// that the authorizing capability is still active, and increment the use
    /// count. The returned Secret should be used immediately and dropped.
    ///
    /// `calling_task` is used for both audit attribution and binding validation:
    /// if the handle is task-bound, the calling_task must match.
    async fn use_handle(
        &self,
        id: HandleId,
        operation: CredentialOperation,
        calling_task: Option<TaskId>,
    ) -> Result<Secret, CredentialError>;

    /// Same as use_handle but records the originating sandbox in the audit entry.
    /// Called by Phase 4's sandbox supervisor when injecting credentials into
    /// container environments at spawn time.
    async fn use_handle_from_sandbox(
        &self,
        id: HandleId,
        operation: CredentialOperation,
        calling_task: Option<TaskId>,
        calling_sandbox: SandboxId,
    ) -> Result<Secret, CredentialError>;
}

#[derive(Debug, thiserror::Error)]
pub enum CredentialError {
    #[error("credential not found")]
    NotFound,
    #[error("credential revoked")]
    Revoked,
    #[error("handle expired")]
    HandleExpired,
    #[error("handle revoked")]
    HandleRevoked,
    #[error("handle use limit exceeded")]
    HandleUseLimitExceeded,
    #[error("handle binding mismatch: handle bound to task {bound:?}, caller task {caller:?}")]
    HandleBindingMismatch { bound: Option<TaskId>, caller: Option<TaskId> },
    #[error("operation {0:?} not permitted by handle")]
    OperationNotPermitted(CredentialOperation),
    #[error("authorizing capability revoked or expired")]
    AuthorizingCapabilityInvalid,
    #[error("backend error: {0}")]
    Backend(String),
    #[error("storage error: {0}")]
    Storage(#[from] sqlx::Error),
    #[error("not authorized")]
    NotAuthorized,
}
```

### Storage backend trait

```rust
#[async_trait::async_trait]
pub trait StorageBackend: Send + Sync {
    async fn put(&self, ref_hint: &str, secret: &Secret) -> Result<String, BackendError>;
    async fn get(&self, reference: &str) -> Result<Secret, BackendError>;
    async fn delete(&self, reference: &str) -> Result<(), BackendError>;
    fn kind(&self) -> &'static str;
}

#[derive(Debug, thiserror::Error)]
pub enum BackendError {
    #[error("not found")]
    NotFound,
    #[error("backend unavailable: {0}")]
    Unavailable(String),
    #[error("permission denied")]
    PermissionDenied,
    #[error("other: {0}")]
    Other(String),
}
```

### Keyring backend

The default backend wraps the `keyring` crate. Service name is `"solenoid"`, account for each item is `"cred-${credential_id}"`.

```rust
pub struct KeyringBackend;

#[async_trait::async_trait]
impl StorageBackend for KeyringBackend {
    async fn put(&self, ref_hint: &str, secret: &Secret) -> Result<String, BackendError> {
        let account = format!("cred-{}", ref_hint);
        let entry = keyring::Entry::new("solenoid", &account)
            .map_err(|e| BackendError::Unavailable(e.to_string()))?;
        let secret_bytes = secret.as_bytes().to_vec();
        let acct_clone = account.clone();
        tokio::task::spawn_blocking(move || {
            entry.set_secret(&secret_bytes).map_err(map_keyring_err)
        })
        .await
        .map_err(|e| BackendError::Other(e.to_string()))??;
        let _ = Zeroizing::new(secret_bytes);
        Ok(acct_clone)
    }

    async fn get(&self, reference: &str) -> Result<Secret, BackendError> {
        let entry = keyring::Entry::new("solenoid", reference)
            .map_err(|e| BackendError::Unavailable(e.to_string()))?;
        let bytes = tokio::task::spawn_blocking(move || {
            entry.get_secret().map_err(map_keyring_err)
        })
        .await
        .map_err(|e| BackendError::Other(e.to_string()))??;
        Ok(Secret::new(bytes))
    }

    async fn delete(&self, reference: &str) -> Result<(), BackendError> {
        let entry = keyring::Entry::new("solenoid", reference)
            .map_err(|e| BackendError::Unavailable(e.to_string()))?;
        tokio::task::spawn_blocking(move || {
            match entry.delete_credential() {
                Ok(()) => Ok(()),
                Err(keyring::Error::NoEntry) => Ok(()),
                Err(e) => Err(map_keyring_err(e)),
            }
        })
        .await
        .map_err(|e| BackendError::Other(e.to_string()))??;
        Ok(())
    }

    fn kind(&self) -> &'static str { "keyring" }
}
```

Use `keyring::Entry::set_secret`/`get_secret` (binary) rather than string variants, since SSH keys and other binary credentials may not be valid UTF-8.

### Platform notes

- **Linux (native)**: Secret Service via D-Bus. GNOME Keyring or KDE Wallet typically present. Document the dependency.
- **macOS**: Keychain via Security framework. The `keyring` crate wraps `SecItemAdd` / `SecItemCopyMatching`. Unsigned dev builds will prompt for permission on first read; signed production builds can bind to the developer ID and pre-approve.
- **WSL (Windows's v1 path)**: Secret Service inside the WSL distribution. User must install and configure a Secret Service provider inside WSL. Document the required setup in a dedicated section of `docs/user/credentials-wsl.md`. The daemon's startup `doctor` check (Phase 1 acceptance criteria include a doctor command in a follow-on patch, or earlier in Phase 3 if we add one) verifies Secret Service availability before entering the accept loop.

### IPC additions

```protobuf
message ClientFrame {
  oneof body {
    // ... existing Phase 1 + 2 ...
    EnrollCredentialRequest enroll_credential = 30;
    ListCredentialsRequest list_credentials = 31;
    RevokeCredentialRequest revoke_credential = 32;
    RotateCredentialRequest rotate_credential = 33;
    IssueHandleRequest issue_handle = 34;
    RevokeHandleRequest revoke_handle = 35;
    GetCredentialMetadataRequest get_credential_metadata = 36;
  }
}

message EnrollCredentialRequest {
  string provider = 1;
  string kind = 2;          // 'api_key', 'oauth_token', etc.
  string label = 3;
  repeated string scopes = 4;
  bytes secret = 5;         // raw secret bytes; zeroized server-side after enrollment
  string expires_at = 6;    // optional RFC 3339, empty for none
  string manage_capability_id = 7;  // the CapabilityId authorizing this
}

message EnrollCredentialResponse {
  string credential_id = 1;
}

message ListCredentialsRequest {}
message ListCredentialsResponse {
  repeated CredentialMetadata credentials = 1;
}

message CredentialMetadata {
  string id = 1;
  string provider = 2;
  string kind = 3;
  string label = 4;
  repeated string scopes = 5;
  string created_at = 6;
  string last_used_at = 7;
  string expires_at = 8;
  bool revoked = 9;
}

message IssueHandleRequest {
  string credential_id = 1;
  string granted_to_task = 2;      // empty for session-scoped
  repeated string allowed_operations = 3;
  uint64 ttl_seconds = 4;
  uint32 use_count_limit = 5;      // 0 = unlimited
  string use_capability_id = 6;
}

message IssueHandleResponse {
  string handle_id = 1;
}

message RevokeHandleRequest {
  string handle_id = 1;
  string reason = 2;
}
message RevokeHandleResponse {}

message RotateCredentialRequest {
  string credential_id = 1;
  bytes new_secret = 2;                 // zeroized server-side after rotation
  string manage_capability_id = 3;
}
message RotateCredentialResponse {}

message RevokeCredentialRequest {
  string credential_id = 1;
  string reason = 2;
  string manage_capability_id = 3;
}
message RevokeCredentialResponse {}

message GetCredentialMetadataRequest {
  string credential_id = 1;
}
message GetCredentialMetadataResponse {
  CredentialMetadata metadata = 1;
}
```

## Audit events (Phase 3)

| Kind | Trigger | Payload |
|------|---------|---------|
| `credential.enrolled` | `enroll` succeeds | credential_id, provider, kind, label, authorizing_capability |
| `credential.rotated` | `rotate` succeeds | credential_id, authorizing_capability |
| `credential.revoked` | `revoke` succeeds | credential_id, reason, authorizing_capability |
| `handle.issued` | `issue_handle` succeeds | handle_id, credential_id, granted_to_task, allowed_operations, expires_at, authorizing_capability |
| `handle.revoked` | `revoke_handle` succeeds | handle_id, reason |
| `handle.used` | `use_handle` or `use_handle_from_sandbox` succeeds | handle_id, credential_id, operation, calling_sandbox (nullable) |
| `handle.use_denied` | Either succeeds but denied | handle_id, reason |

Each payload is a protobuf message defined in `proto/audit_events.proto`. The `calling_sandbox` field populates only for `use_handle_from_sandbox`; `use_handle` audits emit `null` for it.

## Implementation plan

### Milestone 3.1 — Crate skeleton and types (1–2 days)

- Create `solenoid-credentials` crate.
- Define `CredentialId`, `HandleId` (import from `solenoid-types`), `Credential`, `CredentialKind`, `CredentialHandle`, `Secret`, `CredentialError`, `BackendError`.
- Re-export `CredentialOperation` from `solenoid-capabilities`.
- Implement `Secret` with `Zeroizing` and custom redacted `Debug`.
- Unit test: `format!("{:?}", secret)` does not contain the secret bytes.
- `trybuild` compile-fail test: external code cannot serialize a `Secret` (no `Serialize` impl), cannot `Display` it (no `Display` impl), cannot compare two `Secret`s for equality.

**Acceptance**: Crate compiles, types exist, redaction test passes, `trybuild` tests confirm no secret-leaking trait implementations.

### Milestone 3.2 — StorageBackend trait and memory backend (1 day)

- Define `StorageBackend` trait.
- Implement `MemoryBackend` (test-only, behind `cfg(feature = "test-memory-backend")`) using `tokio::sync::Mutex<HashMap<String, Vec<u8>>>` with zeroizing values.
- Unit tests for `put`/`get`/`delete` round-trip.

**Acceptance**: Trait stable, memory backend tests pass.

### Milestone 3.3 — Keyring backend (2–3 days)

- Implement `KeyringBackend` against the `keyring` crate. Wrap blocking calls in `spawn_blocking`.
- Handle cross-platform behavior:
  - Linux (native): Secret Service may be unavailable in headless environments; fail loudly with a clear error, do not fall back silently.
  - macOS: Handle the first-read permission prompt via keyring's `ItemStatus`; signed vs. unsigned handling documented.
  - WSL: Same as Linux native; additional documentation for setting up a Secret Service provider inside WSL. A brief note in the README points users to `docs/user/credentials-wsl.md`.
- Integration tests gated behind `#[ignore]` that hit the real keychain on a developer's machine. Separate CI lane running on macOS and Linux runners with pre-configured keychains.
- Document macOS code-signing implications: unsigned developer builds prompt for permission on first read; signed builds bind to the daemon's signature.

**Acceptance**: Manual smoke on macOS, Linux native, and WSL with a Secret Service provider. Integration tests pass on developer machines.

### Milestone 3.4 — Metadata store (2–3 days)

- Add migration 0004 exactly as specified.
- Implement `CredentialStore` wrapping the shared `Store`.
- Methods: `insert_credential`, `get_credential`, `list_credentials_for_user`, `update_last_used`, `mark_revoked`, `insert_handle`, `get_handle`, `mark_handle_revoked`, `increment_handle_use_count`, `list_handles_for_task`, `list_handles_for_session`.
- All writes use `BEGIN IMMEDIATE`.
- Unit tests using temp SQLite.

**Acceptance**: All store methods tested. FK constraints enforced. Concurrent-use tests confirm use_count increments are atomic.

### Milestone 3.5 — Broker implementation (3–4 days)

- Implement `BrokerImpl` composing `CredentialStore`, `Box<dyn StorageBackend>`, `Arc<dyn CapabilityEngine>` (Phase 2), `Arc<dyn AuditLog>`.
- `enroll`: validate `manage_pass`, write to backend first, then metadata, then audit. If metadata write fails after backend write, attempt compensating backend delete; log if that also fails (reconciliation handles).
- `rotate`: per-credential mutex serializes against concurrent use. Backend put with same reference, audit.
- `revoke`: mark metadata revoked, delete backend entry, audit. Handles to revoked credentials remain in the table but `use_handle` fails with `Revoked`.
- `issue_handle`: validate `use_pass`, confirm it authorizes the requested credential + operations, insert handle row with `authorizing_capability`, audit.
- `revoke_handle`: mark revoked, audit.
- `use_handle`:
  1. Load handle, check expiry/revocation/use count/operation.
  2. Validate binding: if handle is task-bound, `calling_task` must match.
  3. Call `engine.check(authorizing_capability, ...)` to verify the capability still permits the operation. This catches post-issuance capability revocation.
  4. Atomically increment use count (UPDATE with WHERE clause asserting count is within limit; retry on miss).
  5. Fetch from backend, return `Secret`.
  6. Audit `handle.used` with `calling_sandbox: None`.
- `use_handle_from_sandbox`:
  1. Same as `use_handle` but the final audit entry carries `calling_sandbox: Some(sandbox_id)`.
  2. Intended to be called only from Phase 4's sandbox supervisor. A debug assertion in the implementation checks that the caller is not the IPC path (via a thread-local marker set by Phase 4's supervisor); this is defense-in-depth against accidental misuse, not a security boundary.
- Per-credential `tokio::sync::Mutex` serializes rotate/revoke against concurrent use. The mutex map is an `Arc<RwLock<HashMap<CredentialId, Arc<Mutex<()>>>>>`.

**Acceptance**: All methods covered by unit tests against memory backend. Failure modes return correct typed errors. `use_handle_from_sandbox` audit records `calling_sandbox` correctly. Concurrent use_handle tests show atomic increment behavior.

### Milestone 3.6 — Startup reconciliation (1 day)

- On daemon startup, walk non-revoked `credentials`, confirm backend has corresponding entries.
- Metadata-without-backend: mark revoked with reason `"orphaned: backend entry missing on startup"`, audit.
- Backend-without-metadata: log warning, do not delete (could be another application using the same service name — our service name is unique so this is defensive).
- Test that simulates failure: insert credential row directly without backend entry, run reconciliation, confirm it gets revoked.

**Acceptance**: Reconciliation test passes. Startup logs the pass.

### Milestone 3.7 — IPC integration (2–3 days)

- Extend session handler to dispatch new request types. For each, extract the capability ID from the request, call `engine.check(...)` to produce a `CapabilityCheckPass`, pass to the broker.
- **Zeroize inbound secret bytes** from `EnrollCredentialRequest` and `RotateCredentialRequest` immediately after the broker call returns. Use `Zeroizing<Vec<u8>>` to wrap the inbound buffer at the deserialization boundary so prost's generated `bytes` field becomes a zeroized buffer.
- Extend `solenoid-test-client` with `cred enroll`, `cred list`, `cred revoke`, `cred rotate`, `cred get`, `handle issue`, `handle revoke`. `cred enroll` and `cred rotate` prompt for the secret on stdin via `rpassword`, never as CLI arguments.

**Acceptance**: Test client drives the full credential lifecycle. Audit log shows expected entries with correct actor and capability attribution. Memory inspection via debug hook (test-only) confirms no secret bytes persist in request buffers after the RPC completes.

### Milestone 3.8 — End-to-end test (1–2 days)

- Write `tests/credentials_e2e.rs`:
  1. Spawn daemon with temp state and memory backend.
  2. Open session as owner.
  3. Enroll a fake API token (given `CredentialManage` capability via the owner template).
  4. List credentials, confirm it appears.
  5. Issue a `CredentialUse` capability explicitly (not from template), then issue a handle for `HttpAuthBearer`.
  6. Call `Broker::use_handle` via a kernel test hook and confirm the secret matches.
  7. Revoke the `CredentialUse` capability, retry `use_handle`, confirm `AuthorizingCapabilityInvalid`.
  8. Re-issue the capability and handle, then revoke the handle, confirm `use_handle` fails with `HandleRevoked`.
  9. Revoke the credential, confirm further handle issuance fails with `Revoked`.
  10. Verify audit log chain integrity; confirm all expected events are present with correct attribution.
- **Multi-user schema test**: create two users in DB, enroll credentials for each, confirm user B cannot list or use user A's credentials via the IPC (direct store-level assertions).
- **Sandbox-audit test**: call `use_handle_from_sandbox` with a synthetic `SandboxId`, verify the audit entry carries it.

**Acceptance**: E2E passes. Multi-user test confirms isolation. Sandbox audit attribution confirmed.

### Milestone 3.9 — Documentation pass (1 day)

- `crates/solenoid-credentials/README.md`: broker, secret hygiene, backend selection, sandbox-aware fetch.
- `docs/architecture/credentials.md`: threat model, v2 expansion (refresh tokens, OAuth flows, additional backends, out-of-process broker).
- `docs/user/credentials-wsl.md`: how to set up Secret Service in WSL (GNOME Keyring or KeePassXC guide, which to pick when).
- Doc comments on every public item.
- `SECURITY.md` note: what to do if a secret leaks (revoke immediately, rotate at provider, audit log query for handle uses).

**Acceptance**: Docs build clean.

## Testing strategy

- **Unit tests** for every method on `Broker`, `CredentialStore`, `MemoryBackend`, IPC handlers.
- **Property tests** for handle expiry and use-count enforcement under randomized concurrent use.
- **The redaction test** is mandatory: `Debug`-format every credential type, assert output does not contain the original bytes. `trybuild` tests confirm `Display`, `Serialize`, `PartialEq` are not implemented on `Secret`.
- **Integration tests** for keyring backend, `#[ignore]`-gated, run on macOS and Linux native CI lanes.
- **E2E test** as in Milestone 3.8.
- **Audit log volume test**: enroll 100 credentials, issue 100 handles, use each 10 times, confirm hash chain verifies.
- **Capability revocation test**: verify that revoking the `CredentialUse` capability invalidates all handles backed by it on their next use.
- **Sandbox-attribution test**: verify `use_handle_from_sandbox` produces correctly attributed audit entries distinguishable from `use_handle` entries.

## Acceptance criteria for Phase 3

1. Phase 1 and 2 acceptance criteria still pass.
2. `cargo test --workspace` passes including the credentials e2e test.
3. The daemon supports the full credential lifecycle over IPC, gated by capability checks.
4. Secrets are stored exclusively in the keyring backend in production.
5. Inbound IPC secret bytes are zeroized immediately after enrollment or rotation.
6. The redaction test confirms no `Debug` output leaks secret material; the `trybuild` tests confirm no `Display`, `Serialize`, or `PartialEq` implementations exist for `Secret`.
7. Audit entries are written for every credential and handle operation — always, no `audit_required` flag.
8. `use_handle` validates the authorizing capability on every call, not just at issue time.
9. `use_handle_from_sandbox` exists with correct audit attribution, ready for Phase 4 to consume.
10. Startup reconciliation handles orphaned metadata and logs warnings for orphan backend entries.
11. `cargo clippy --workspace --all-targets -- -D warnings` is clean.
12. Keyring backend works on macOS native, Linux native, and WSL with a configured Secret Service provider.
13. Multi-user schema test confirms credential isolation.

## Risks and open questions

- **Linux/WSL headless environments** without a Secret Service implementation will fail at keyring access. v1 detects this on startup and exits with a clear error. A `EncryptedFileBackend` for headless servers is a v2 item with its own design constraints (key derivation, sealing, user passphrase handling, HSM optional). Document the v1 limitation and the v2 direction in `docs/architecture/credentials.md`.
- **macOS code signing** affects keychain ACL behavior. Unsigned dev builds prompt the user on first read (acceptable but documented). Signed builds need a developer ID and proper entitlements; track as a release-engineering item. The daemon should emit a warning at startup if it detects it is running unsigned on macOS.
- **WSL Secret Service choice.** GNOME Keyring requires a GNOME session or manual `gnome-keyring-daemon` setup; KeePassXC's Secret Service integration is lighter but requires the KeePassXC process to be running. Document both paths in `credentials-wsl.md`; default recommendation should depend on whether the user already has a GUI session available.
- **`keyring` crate API** may change between major versions. Pin to a specific version and document the pinning rationale.
- **Concurrent rotate/use** is serialized with a per-credential mutex. Revisit with RW lock or optimistic concurrency if this becomes a bottleneck (it shouldn't in v1).
- **Revoked credentials occupy keyring slots** until immediate deletion on revoke. v1 policy: immediate deletion, no undo.
- **OAuth refresh** is not implemented. A credential whose `expires_at` approaches gets warning-level audit entries from a background sweep; the user refreshes manually via `rotate`.
- **Cross-process secret leakage** via `/proc/<pid>/maps`: the defense-in-depth here is that the daemon runs as the user and any process running as the user can already read the keychain. True for the local-user threat model. An out-of-process broker (v2) tightens this boundary.
- **Keyring locked** (user logged out, screen-locked macOS auto-lock): calls during lock fail with typed error; daemon passes through clearly so the user knows to unlock. Test manually before declaring the phase done.
- **Sandbox credential injection race**: Phase 4 will inject credentials at container spawn via `use_handle_from_sandbox`. If the sandbox is killed between fetch-and-inject and setup-done, the supervisor must ensure the secret buffer is zeroized even on error paths. Phase 4's responsibility; Phase 3 provides a `Secret` that zeroizes on drop, so correct use of `?` / explicit drops in Phase 4 handles it automatically.

## What Phase 4 expects from Phase 3

- `CredentialId`, `HandleId`, `Secret`, `CredentialHandle` types stable.
- `Broker::use_handle_from_sandbox(handle_id, operation, calling_task, calling_sandbox) -> Secret` callable from inside the kernel without IPC, with the returned `Secret` that drops cleanly.
- `CredentialOperation::McpServerStdio` variant exists (Phase 6 uses it, but Phase 4's sandbox-env-injection primitive needs to accept the same operation kind).
- `CredentialHandle` records persist across daemon restarts (handles not yet expired are still valid).
- Capability-gated access on every broker operation.
- Audit trail discriminates `handle.used` vs `handle.used` from a sandbox via `calling_sandbox` population.
