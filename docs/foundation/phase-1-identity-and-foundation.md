# Phase 1 — Identity, Sessions, and Daemon Foundation

> **Status**: Specification, ready for implementation
> **Depends on**: Nothing
> **Required by**: Phases 2, 3, 4, 5, 6, 7, 8
> **Estimated effort**: 3–4 weeks for one experienced Rust developer

## Overview

Phase 1 establishes the daemon process, its persistence layer, its IPC surface, the identity primitives every later phase attributes operations to, and the shared `proxenos-types` crate whose forward declarations let later phases compile without circular dependencies.

By the end of Phase 1, the daemon can be started, a test client can connect over a Unix domain socket or named pipe, the connecting peer's OS user is verified via peer credentials, a session is established, and the session can make basic audit-logged calls. There are no agents, no capabilities, no credentials, no sandbox, and no context manager — those come in subsequent phases. What exists is the trustworthy foundation.

The single most important design property of Phase 1: **every persisted row and every IPC envelope is keyed by user ID and session ID even though v1 has exactly one user**. Adding additional users in v2 must require zero schema migrations to tables introduced in this phase.

A secondary design property worth flagging up front: **Phase 1 makes the IPC socket path predictable and bind-mountable**. Phase 4 (sandboxing) will run agents inside containers and will mount the daemon's IPC socket into them; Phase 1's socket placement, permissions, and discovery file are chosen with that in mind so Phase 4 doesn't have to rework them.

## Goals

1. Provide a daemon process that runs as the user, persists state in SQLite, and exposes a local IPC endpoint.
2. Authenticate connecting clients via OS-level peer credentials.
3. Define the persistent identity model: users, sessions, auth methods.
4. Establish the audit log as a hash-chained, tamper-evident persistent object used by every later phase.
5. Introduce the `proxenos-types` crate with forward-declared identifier types for `TaskId`, `CapabilityId`, `CredentialId`, `HandleId`, and the sandbox-related identifiers Phase 4 will introduce (`SandboxId`, `WasmModuleId`).
6. Implement enough of the IPC and stub-syscall machinery that a test client can open a session, read its own identity, and produce audit entries.

## Non-goals

- Any agent execution. No subprocess management, no PTYs, no Claude Code adapter.
- Any sandboxing or container management. Phase 4 builds the sandbox substrate; Phase 5 wires the first adapter through it.
- The capability system. Phase 2 builds it. Phase 1 stores `role_bindings` but does not enforce any capability check beyond "does the session exist and is it valid."
- Any syscall beyond the small set needed to test sessions and audit.
- Network IPC. UDS and named pipes only.
- Credential storage. Phase 3.
- Context blocks or trust labels. Phase 5.
- A real TUI. `proxenos-test-client` is sufficient.
- Multi-user runtime behavior, even though the schema supports it.

## Architecture

### Process model

A single long-running process, `proxenos-daemon`, owns:

- The SQLite database (`~/.local/share/proxenos/state.db` on Linux, `~/Library/Application Support/proxenos/state.db` on macOS, `%LOCALAPPDATA%\proxenos\state.db` on Windows). One file, opened once at startup, used by all subsystems through `proxenos-store`.
- One IPC listener (UDS path or named pipe name fixed at startup, communicated to clients via a discovery file).
- A connection handler task per accepted client connection, each running an authenticated session.
- A background task for housekeeping (session expiry, audit log fsync batching).

The daemon does not fork or spawn any other processes in Phase 1. Phase 4 will introduce the sandbox supervisor, which will spawn container processes (or VM-managed processes on macOS) — but those are not Phase 1's concern. Phase 1's job is to make the supervisor's work easy when it lands: stable socket path, stable lockfile, stable state directory layout.

### Crate boundaries

```
proxenos-daemon  (bin)
   │
   ├── proxenos-kernel        — kernel entry point, wires subsystems together
   │
   ├── proxenos-types         — cross-phase identifier types (Phase 1+)
   ├── proxenos-store         — sqlx pool, migrations, low-level SQL helpers
   ├── proxenos-ipc           — UDS/named pipe listener, framing, peer cred check
   ├── proxenos-proto         — protobuf-generated types for IPC envelopes
   ├── proxenos-audit         — audit log writer with hash chaining
   └── proxenos-identity      — users, sessions, auth methods
```

`proxenos-kernel` is the only crate that depends on all the others. Library crates depend only on `proxenos-types`, `proxenos-store`, `proxenos-proto`, and `proxenos-audit` as needed. No circular dependencies.

### IPC transport

**Unix (Linux, macOS): Unix domain socket** at `${XDG_RUNTIME_DIR:-/tmp}/proxenos-${uid}.sock`, mode `0600`, created by the daemon at startup, removed at shutdown. The socket path is also written to a discovery file at `${state_dir}/socket-path` for clients.

**Windows: Named pipe** at `\\.\pipe\proxenos-${username}`, with a security descriptor that grants access only to the current user via `SECURITY_ATTRIBUTES`. Discovery file uses the same pattern.

All framing is **length-prefixed protobuf**: a 4-byte big-endian length followed by that many bytes of a `ClientFrame` or `ServerFrame` message defined in `proto/ipc.proto`. Maximum frame size is 16 MiB; frames larger than this are rejected. Use `tokio_util::codec::LengthDelimitedCodec`.

The protocol is bidirectional and fully asynchronous. Each frame carries a `request_id` (u64, monotonic per direction); responses reference the request they answer. Server-initiated frames (events) use `request_id = 0`.

**Bind-mountability into containers (Phase 4 forward-compatibility note).** On Linux, Phase 4's sandbox supervisor will bind-mount this socket into agent containers so the agent can talk to the daemon over the same UDS as a host-resident client. The peer credential check via `SO_PEERCRED` will return the in-container UID, which after PID/UID-namespace setup will map to the daemon's UID — verification still works. On macOS, where Phase 4 is likely to use Apple Virtualization Framework, agents will reach the daemon via virtio-vsock (or, if VMs are too heavyweight, over the host UDS via a `vsock-relay`); this is Phase 4's design choice and Phase 1 does not need to anticipate the specific transport. The IPC framing is transport-agnostic above the socket layer.

### Peer credential verification

Immediately after `accept()`, before any application-level handshake, the daemon verifies the peer's identity:

- **Linux**: `getsockopt(SO_PEERCRED)` via `rustix::net::sockopt::get_socket_peercred` to obtain the peer's UID, GID, and PID. Compare UID to the daemon's own UID. Reject if mismatch.
- **macOS**: `getpeereid()` via `rustix::net::sockopt::socket_peereid` or equivalent. Same check.
- **Windows**: For named pipes, call `GetNamedPipeClientProcessId` to get the client PID, then `OpenProcessToken` and `GetTokenInformation(TokenUser)` to get the user SID. Compare to the daemon's own SID via `EqualSid`. Reject if mismatch. Use the `windows-sys` crate.

If verification fails, log a warning with the rejected UID/SID, close the connection, and increment a counter. Successful verification proceeds to session establishment.

Phase 4 will extend peer verification to record the originating sandbox: when a connection comes from a known sandbox (PID-mapped to a tracked container), the resulting session is tagged with `sandbox_id` and operations attributable to that sandbox are auditable. Phase 1 does not need to implement this; it only needs to expose the verified peer info (UID and PID) on the `Connection` type so Phase 4 can layer sandbox attribution on top.

### Session establishment

After peer verification, the client sends an `OpenSession` request. The daemon:

1. Looks up the user record matching the verified peer (in v1, the single local user, created by the first connection if not present; see Initial-user creation).
2. Creates a session row with a fresh UUID v4, the user ID, the client metadata from the request, the current timestamp, and a default expiry of 24 hours.
3. Writes an audit entry: `session.opened`, with `actor_user`, `actor_session`, the client metadata.
4. Returns an `OpenSessionResponse` containing the session ID, user ID, user handle, and role bindings.

After this, all client requests on the connection carry the session ID implicitly (known from the connection state). Subsequent requests are validated against session expiry and existence.

### Initial-user creation

The first connection to a store whose `users` table is empty creates the owner. The daemon takes the verified peer's identity (UID + username on Unix; SID + username on Windows), creates a user row with that handle, binds the `LocalOs` auth method, and assigns the `owner` role binding. The create-or-refuse decision runs under the store's write lock, so two first connections cannot both become owner. This is the only auto-creation path. A later connection by a different identity is refused (`AutoCreateRefused`, answered `unauthenticated`); it never creates a second user.

> **As-built recast (2026-10-07).** This section originally said the daemon creates the owner "on first daemon startup" from "the running OS user". The implementation has always created it from the first connection's verified peer. Resolving the daemon's own identity at startup would let a root-run daemon claim the single-user slot (see `IdentityStore::seat_user`). Recast to the as-built at the operator's direction (PR #541); `docs/architecture/identity.md` has the detail.
>
> **As-built note (2026-12-23).** Only the first connection from the daemon's own account creates the owner. The dispatch door compares the two identities; any other peer is only looked up, through `IdentityStore::local_user`, a method added since the trait below was written.

## Data model

All schemas are SQLite. Migrations live in `crates/proxenos-store/migrations/` and are applied on daemon startup via `sqlx::migrate!`.

### Migration 0001: identity core

```sql
CREATE TABLE users (
    id              TEXT PRIMARY KEY NOT NULL,           -- UUID v4
    handle          TEXT NOT NULL UNIQUE,
    display_name    TEXT NOT NULL,
    status          TEXT NOT NULL DEFAULT 'active',      -- 'active' | 'suspended' | 'deleted'
    created_at      TEXT NOT NULL,
    updated_at      TEXT NOT NULL
);

CREATE INDEX idx_users_handle ON users(handle);

CREATE TABLE auth_methods (
    id              TEXT PRIMARY KEY NOT NULL,           -- UUID v4
    user_id         TEXT NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    kind            TEXT NOT NULL,                       -- 'local_os' | (future variants)
    parameters      TEXT NOT NULL,                       -- JSON blob, kind-specific
    created_at      TEXT NOT NULL,
    last_used_at    TEXT,
    UNIQUE(kind, parameters)
);

CREATE INDEX idx_auth_methods_user ON auth_methods(user_id);

CREATE TABLE sessions (
    id              TEXT PRIMARY KEY NOT NULL,           -- UUID v4
    user_id         TEXT NOT NULL REFERENCES users(id),
    auth_method_id  TEXT NOT NULL REFERENCES auth_methods(id),
    client_name     TEXT NOT NULL,
    client_version  TEXT NOT NULL,
    client_host     TEXT NOT NULL,
    sandbox_id      TEXT,                                -- nullable; populated by Phase 4 when applicable
    opened_at       TEXT NOT NULL,
    expires_at      TEXT NOT NULL,
    closed_at       TEXT,
    close_reason    TEXT
);

CREATE INDEX idx_sessions_user ON sessions(user_id);
CREATE INDEX idx_sessions_active ON sessions(closed_at) WHERE closed_at IS NULL;
CREATE INDEX idx_sessions_sandbox ON sessions(sandbox_id) WHERE sandbox_id IS NOT NULL;

CREATE TABLE roles (
    id              TEXT PRIMARY KEY NOT NULL,           -- 'owner', 'operator', etc.
    name            TEXT NOT NULL,
    description     TEXT NOT NULL
);

CREATE TABLE role_bindings (
    id              TEXT PRIMARY KEY NOT NULL,           -- UUID v4
    user_id         TEXT NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    role_id         TEXT NOT NULL REFERENCES roles(id),
    scope           TEXT NOT NULL DEFAULT '/**',         -- namespace path glob
    granted_by      TEXT REFERENCES users(id),
    granted_at      TEXT NOT NULL,
    expires_at      TEXT,
    UNIQUE(user_id, role_id, scope)
);

CREATE INDEX idx_role_bindings_user ON role_bindings(user_id);
```

**Note on the `sandbox_id` column.** Forward-declared in this migration so Phase 4's session attribution doesn't require an `ALTER TABLE`. Phase 1 leaves it null; Phase 4 populates it on connections originating from tracked sandboxes. The column has no foreign-key constraint in this migration; Phase 4's migration that creates the `sandboxes` table will add the FK by `ALTER TABLE` (or by recreate-and-copy if SQLite's `ALTER` proves too restrictive).

**Note on capabilities.** Roles in Phase 1 are bare identifiers. They do not carry capabilities directly. Phase 2 introduces a separate `capability_templates` table and an explicit template-to-role mapping. The capability system hangs off these roles without modifying this schema.

### Migration 0002: audit log

```sql
CREATE TABLE audit_entries (
    id              TEXT PRIMARY KEY NOT NULL,           -- UUID v7
    sequence        INTEGER NOT NULL,                    -- monotonic, used for ordering
    timestamp       TEXT NOT NULL,                       -- RFC 3339
    event_kind      TEXT NOT NULL,                       -- 'session.opened', etc.
    actor_user      TEXT REFERENCES users(id),
    actor_session   TEXT REFERENCES sessions(id),
    actor_task      TEXT,                                -- task ID, FK added in Phase 5
    actor_sandbox   TEXT,                                -- sandbox ID, FK added in Phase 4
    payload         BLOB NOT NULL,                       -- protobuf-encoded event-specific data
    prev_hash       BLOB NOT NULL,                       -- 32 bytes
    entry_hash      BLOB NOT NULL,                       -- 32 bytes
    UNIQUE(sequence)
);

CREATE INDEX idx_audit_user ON audit_entries(actor_user);
CREATE INDEX idx_audit_session ON audit_entries(actor_session);
CREATE INDEX idx_audit_task ON audit_entries(actor_task);
CREATE INDEX idx_audit_sandbox ON audit_entries(actor_sandbox);
CREATE INDEX idx_audit_kind ON audit_entries(event_kind);
CREATE INDEX idx_audit_sequence ON audit_entries(sequence);

-- Genesis row inserted by the migration itself.
INSERT INTO audit_entries (id, sequence, timestamp, event_kind, payload, prev_hash, entry_hash)
VALUES (
    '00000000-0000-7000-8000-000000000000',
    0,
    '1970-01-01T00:00:00Z',
    'genesis',
    X'',
    X'0000000000000000000000000000000000000000000000000000000000000000',
    X'0000000000000000000000000000000000000000000000000000000000000000'
);
```

Hash chain rule: `entry_hash = SHA256(sequence_be || timestamp || event_kind || actor_fields || payload || prev_hash)`. Verification at startup walks the table in sequence order and confirms each row's hash matches its computed hash and its `prev_hash` matches the previous row's `entry_hash`. Tampering is detected at the first divergence. A `--fast-start` flag skips full verification and checks only the last 1000 entries.

The `actor_sandbox` column is forward-declared the same way `sandbox_id` is on `sessions`. Phase 4 populates it; Phase 1 leaves it null.

## API surface

### `proxenos-types`

This crate is shared by every other crate. Forward-declared types live here from day one even if their tables don't exist yet.

```rust
use uuid::Uuid;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct UserId(pub Uuid);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct SessionId(pub Uuid);

/// Forward-declared. The `tasks` table is introduced in Phase 5, but TaskId
/// is referenced in Phase 2 (capabilities bound to tasks) and Phase 3
/// (credential handles granted to tasks).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct TaskId(pub Uuid);

/// Forward-declared. Introduced in Phase 2.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct CapabilityId(pub Uuid);

/// Forward-declared. Introduced in Phase 3.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct CredentialId(pub Uuid);

/// Forward-declared. Introduced in Phase 3.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct HandleId(pub Uuid);

/// Forward-declared. Introduced in Phase 4 (sandboxing). Identifies a running
/// container or VM that hosts an agent or a tool process.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct SandboxId(pub Uuid);

/// Forward-declared. Introduced in Phase 4. Identifies a WASM module loaded
/// into the daemon's WASM runtime for tool execution.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct WasmModuleId(pub Uuid);

// Serde, Display, FromStr implementations follow the same pattern for all.
```

### Protobuf (`proto/ipc.proto`)

```protobuf
syntax = "proto3";
package proxenos.ipc.v1;

message ClientFrame {
  uint64 request_id = 1;
  oneof body {
    OpenSessionRequest open_session = 10;
    CloseSessionRequest close_session = 11;
    GetIdentityRequest get_identity = 12;
    QueryAuditLogRequest query_audit = 13;
    PingRequest ping = 14;
  }
}

message ServerFrame {
  uint64 request_id = 1;
  oneof body {
    OpenSessionResponse open_session = 10;
    CloseSessionResponse close_session = 11;
    GetIdentityResponse get_identity = 12;
    QueryAuditLogResponse query_audit = 13;
    PingResponse ping = 14;
    Error error = 100;
    Event event = 101;
  }
}

message OpenSessionRequest {
  string client_name = 1;
  string client_version = 2;
  string client_host = 3;
}

message OpenSessionResponse {
  string session_id = 1;
  string user_id = 2;
  string user_handle = 3;
  repeated RoleBinding bindings = 4;
  string expires_at = 5;
}

message RoleBinding {
  string role_id = 1;
  string scope = 2;
}

message CloseSessionRequest {}
message CloseSessionResponse {}

message GetIdentityRequest {}
message GetIdentityResponse {
  string user_id = 1;
  string user_handle = 2;
  string display_name = 3;
  string session_id = 4;
}

message QueryAuditLogRequest {
  uint64 since_sequence = 1;
  uint32 limit = 2;
  string event_kind_filter = 3;  // empty = all
}

message QueryAuditLogResponse {
  repeated AuditEntry entries = 1;
}

message AuditEntry {
  string id = 1;
  uint64 sequence = 2;
  string timestamp = 3;
  string event_kind = 4;
  string actor_user = 5;
  string actor_session = 6;
  string actor_task = 7;
  string actor_sandbox = 8;
  bytes payload = 9;
}

message PingRequest {}
message PingResponse { string daemon_version = 1; }

message Error {
  string code = 1;
  string message = 2;
}

message Event {
  string kind = 1;
  bytes payload = 2;
}
```

> **Errata (repo-correctness hardening).** `QueryAuditLogRequest.since_sequence`
> ships as `optional uint64` (explicit presence), not the bare `uint64` above,
> as does the later `QueryPeerAuditLogRequest.since_sequence`. GENESIS IS
> sequence 0, so the proto3 default made `since_sequence = 0` mean both "no
> lower bound" and "everything after genesis" — a client paging from the first
> page could never move past genesis. Adding `optional` to an existing proto3
> scalar is wire-compatible in both directions: the field number and varint
> encoding are unchanged, so no tag moved. The general rule ("a scalar whose
> ZERO is a meaningful value carries explicit presence") now lives in
> `architecture/invariants.md`; `docs/future/0081` carries the closed-phase
> edit-in-place history this block is following.

> **Errata (release-readiness).** An audit answer may now end before the
> caller's limit, when the next entry does not fit the frame.
> `QueryAuditLogResponse` carries `optional bool more = 2` for that: true when
> matching entries follow, absent from an older daemon. A client that wants
> the whole log goes on until `more` is false or, with an older daemon, until
> an answer is empty; a short answer alone is not the end. `AuditEntry`
> carries `optional uint64 payload_bytes_left_out = 10`, the size of a payload
> that alone is too large for one answer; `payload` is empty then. The trait
> `AuditLog` also has `query_page`, which returns such a page. No tag moved.

> **Errata (release-readiness).** `PingResponse` carries `optional string
> sandbox_unavailable_reason = 2`: why no sandbox can start on this computer,
> as proxd found it when it started. Absent: one can start, or this proxd does
> not say. No tag moved.

### Rust traits (`proxenos-identity`)

```rust
use proxenos_types::{UserId, SessionId};
use time::OffsetDateTime;
use uuid::Uuid;

#[derive(Debug, Clone)]
pub struct User {
    pub id: UserId,
    pub handle: String,
    pub display_name: String,
    pub status: UserStatus,
    pub created_at: OffsetDateTime,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UserStatus { Active, Suspended, Deleted }

#[derive(Debug, Clone)]
#[non_exhaustive]
pub enum AuthMethod {
    LocalOs { uid_or_sid: String },
    // v2+: Sso { provider: String, subject: String }, ApiToken { ... }, WebAuthn { ... }
}

#[derive(Debug, Clone)]
pub struct Session {
    pub id: SessionId,
    pub user_id: UserId,
    pub auth_method_id: Uuid,
    pub client_name: String,
    pub client_version: String,
    pub client_host: String,
    pub sandbox_id: Option<proxenos_types::SandboxId>,    // populated by Phase 4
    pub opened_at: OffsetDateTime,
    pub expires_at: OffsetDateTime,
    pub closed_at: Option<OffsetDateTime>,
}

#[async_trait::async_trait]
pub trait IdentityStore: Send + Sync {
    async fn get_or_create_local_user(&self, os_user: OsUserInfo) -> Result<User, IdentityError>;
    async fn open_session(&self, user: &User, client: ClientInfo) -> Result<Session, IdentityError>;
    async fn close_session(&self, session_id: SessionId, reason: &str) -> Result<(), IdentityError>;
    async fn get_session(&self, session_id: SessionId) -> Result<Option<Session>, IdentityError>;
    async fn list_role_bindings(&self, user_id: UserId) -> Result<Vec<RoleBinding>, IdentityError>;
}

#[derive(Debug, Clone)]
pub struct OsUserInfo {
    pub uid_or_sid: String,
    pub username: String,
    pub display_name: String,
}

#[derive(Debug, Clone)]
pub struct ClientInfo {
    pub name: String,
    pub version: String,
    pub host: String,
}

#[derive(Debug, thiserror::Error)]
pub enum IdentityError {
    #[error("user not found")]
    UserNotFound,
    #[error("session not found")]
    SessionNotFound,
    #[error("session expired")]
    SessionExpired,
    #[error("storage error: {0}")]
    Storage(#[from] sqlx::Error),
}
```

### Rust traits (`proxenos-audit`)

```rust
use proxenos_types::{UserId, SessionId, TaskId, SandboxId};
use time::OffsetDateTime;
use uuid::Uuid;

#[derive(Debug, Clone)]
pub struct AuditEntry {
    pub id: Uuid,                       // v7
    pub sequence: u64,
    pub timestamp: OffsetDateTime,
    pub event_kind: String,
    pub actor_user: Option<UserId>,
    pub actor_session: Option<SessionId>,
    pub actor_task: Option<TaskId>,
    pub actor_sandbox: Option<SandboxId>,
    pub payload: Vec<u8>,
}

#[async_trait::async_trait]
pub trait AuditLog: Send + Sync {
    async fn append(&self, event: AuditEvent) -> Result<AuditEntry, AuditError>;
    async fn query(&self, filter: AuditQuery) -> Result<Vec<AuditEntry>, AuditError>;
    async fn verify_chain(&self, fast: bool) -> Result<ChainVerification, AuditError>;
}

#[derive(Debug, Clone)]
pub struct AuditEvent {
    pub kind: String,
    pub actor_user: Option<UserId>,
    pub actor_session: Option<SessionId>,
    pub actor_task: Option<TaskId>,
    pub actor_sandbox: Option<SandboxId>,
    pub payload: Vec<u8>,
}

#[derive(Debug, Clone, Default)]
pub struct AuditQuery {
    pub since_sequence: Option<u64>,
    pub limit: Option<u32>,
    pub event_kind: Option<String>,
    pub actor_user: Option<UserId>,
    pub actor_session: Option<SessionId>,
    pub actor_task: Option<TaskId>,
    pub actor_sandbox: Option<SandboxId>,
}

#[derive(Debug)]
pub struct ChainVerification {
    pub valid: bool,
    pub entries_checked: u64,
    pub first_invalid_sequence: Option<u64>,
}

#[derive(Debug, thiserror::Error)]
pub enum AuditError {
    #[error("storage error: {0}")]
    Storage(#[from] sqlx::Error),
    #[error("chain integrity violation at sequence {0}")]
    ChainBroken(u64),
    #[error("audit kind {0} is retired; no new row may carry it")]
    RetiredKind(String),
}
```

`AuditLog::append` must be transactional: row insert and hash chain update happen in the same SQLite transaction with `BEGIN IMMEDIATE`. Sequence numbers are allocated inside the transaction by reading `MAX(sequence) + 1`. A `tokio::sync::Mutex` around append calls serializes writers and provides a batching point for future fsync optimization.

## Audit events (Phase 1)

| Kind | Trigger | Payload |
|------|---------|---------|
| `session.opened` | `IdentityStore::open_session` succeeds | client_name, client_version, client_host |
| `session.closed` | `IdentityStore::close_session` | close_reason |
| `session.expired` | Background sweep finds expired session | — |
| `user.created` | Initial user creation by the first connection | uid_or_sid, username |

## Implementation plan

### Milestone 1.1 — Workspace skeleton (1–2 days)

- Create the Cargo workspace and all crate skeletons listed in the layout.
- Set up `cargo fmt`, `clippy`, and CI (GitHub Actions) running on Linux and macOS tier-one, Windows best-effort.
- Add `proto/ipc.proto` with placeholder messages.
- Add `prost-build` build script in `proxenos-proto`.

**Acceptance**: `cargo build --workspace` and `cargo test --workspace` both succeed against empty crates.

### Milestone 1.2 — `proxenos-types` (0.5 days)

- Define `UserId`, `SessionId`, `TaskId`, `CapabilityId`, `CredentialId`, `HandleId`, `SandboxId`, `WasmModuleId` as newtype wrappers around `Uuid`.
- Implement `Debug`, `Display`, `FromStr`, `Serialize`, `Deserialize`.
- Add type-level tests that round-trip each through string form.

**Acceptance**: Crate compiles, round-trip tests pass.

### Milestone 1.3 — Store and migrations (2–3 days)

- Implement `proxenos-store` with a `Store` struct wrapping `sqlx::SqlitePool`.
- Add migrations 0001 (identity) and 0002 (audit log) exactly as specified, including the forward-declared `sandbox_id` and `actor_sandbox` columns.
- Startup logic resolves state directory per OS, creates it if missing with `0700`, opens DB with `journal_mode=WAL` and `synchronous=NORMAL`, runs migrations.
- Lockfile-based mutual exclusion: `flock` on a file in `state_dir` on Unix; `LockFileEx` on Windows. Second daemon fails fast with a clear error.

**Acceptance**: Fresh startup creates state dir, applies migrations, genesis row present.

### Milestone 1.4 — Identity store (2–3 days)

- Implement `proxenos-identity::SqliteIdentityStore`.
- `get_or_create_local_user` is idempotent.
- `open_session` writes the row and emits `session.opened`. Accepts an optional `sandbox_id` parameter (always `None` from Phase 1 callers; Phase 4 will pass real values).
- `close_session` updates the row and emits `session.closed`.
- Seed roles: `owner`, `operator`, `observer`, `agent_admin`.
- Tests for create-user, open-session, double-create-rejection, expired-session, close-session paths.
- **Multi-user schema test**: create two users, open a session as each, assert that each session sees only its own user's role bindings. The runtime refuses to auto-create the second user, but the test goes through the store directly.

**Acceptance**: All tests pass. Audit log shows expected entries after each operation.

### Milestone 1.5 — IPC transport and peer credential check (4–5 days)

- Implement `proxenos-ipc::Listener` with backends for UDS (Linux/macOS) and named pipes (Windows) via `cfg`.
- `accept() -> (PeerInfo, Connection)` where peer verification happens inside `accept()` before the connection is yielded.
- `PeerInfo` carries verified UID and PID on Unix, SID and PID on Windows. Phase 4 will use the PID to attribute connections to specific sandbox PIDs.
- Framing layer uses `tokio_util::codec::LengthDelimitedCodec` with 16 MiB max.
- Discovery file written at startup with `0600`, removed at shutdown.
- Integration tests with paired client/server using `tempfile`. Test mismatched-UID rejection (`#[ignore]` on platforms where simulating requires elevated privileges).

**Acceptance**: Test client connects, exchanges `Ping`, disconnects. Wrong-UID connections are rejected.

### Milestone 1.6 — Daemon entry point and session handler (4–5 days)

- `proxenos-daemon` binary. `main` parses CLI args (`--state-dir`, `--log-level`, `--fast-start`), initializes `tracing`, opens store, runs migrations, instantiates identity store and audit log, opens IPC listener, enters accept loop.
- Each accepted connection spawns `handle_client(peer_info, connection, kernel)`:
  1. Reads first frame, expects `OpenSessionRequest`.
  2. Calls `kernel.open_session(peer_info, client_info)`.
  3. Sends `OpenSessionResponse`.
  4. Loops dispatching subsequent frames.
  5. On disconnect or `CloseSession`, calls `kernel.close_session(...)`.
- Errors at every step produce proper `Error` frames. No panic in a connection handler.
- SIGTERM/SIGINT handler closes the listener, waits 30s for in-flight connections, fsyncs the audit log, exits.

**Acceptance**: Daemon starts cleanly, accepts a connection, processes session lifecycle, shuts down cleanly on signal.

### Milestone 1.7 — Test client and end-to-end smoke test (2–3 days)

- `proxenos-test-client` binary. CLI: `open-session`, `get-identity`, `query-audit --since 0`.
- E2E integration test in `tests/e2e.rs`:
  1. Spawns daemon as child with temp state dir.
  2. Waits for discovery file.
  3. Connects via test client.
  4. Performs full session lifecycle.
  5. Queries audit log and asserts expected sequence.
  6. Sends SIGTERM, waits for clean exit.
- Verify audit chain via `SqliteAuditLog::verify_chain(false)`.

**Acceptance**: E2E test passes on Linux and macOS. Windows best-effort.

### Milestone 1.8 — Documentation pass (1–2 days)

- `crates/proxenos-daemon/README.md` and `crates/proxenos-identity/README.md` with usage and architecture.
- `docs/architecture/identity.md` covering the identity model and v2 expansion plan.
- Doc comments on every public item.
- `cargo doc --no-deps --workspace` builds clean.

**Acceptance**: Docs build, no clippy warnings, README and ARCHITECTURE files exist.

## Testing strategy

- **Unit tests** on every public function in `proxenos-identity` and `proxenos-audit`. 90%+ coverage on these crates.
- **Integration tests** for IPC (paired client/server), daemon end-to-end flow, migration upgrades.
- **Property tests** for the audit hash chain: random sequences of `(actor, kind, payload)` always produce a chain that `verify_chain` accepts.
- **Snapshot tests** (`insta`) for JSON representation of audit entries to catch unintentional schema drift.
- **Multi-user schema test** as described in Milestone 1.4.
- **Manual smoke testing** on Windows for Milestones 1.5 and 1.6.

## Acceptance criteria for Phase 1

1. `cargo test --workspace` passes on Linux and macOS, with the e2e test included.
2. `cargo clippy --workspace --all-targets -- -D warnings` is clean.
3. `cargo doc --no-deps --workspace` builds without warnings.
4. The daemon can be started manually, a test client can open a session, `GetIdentity`, query audit, close session, and the daemon exits cleanly on SIGTERM.
5. The audit log is hash-chained, tamper-detectable, and queryable by user, session, kind, and sequence range.
6. A second daemon process started against the same state directory fails fast with a clear error.
7. A connection attempt from a different OS user is rejected at the IPC layer, logged, and never reaches session logic.
8. The `users`, `sessions`, `auth_methods`, `roles`, `role_bindings`, and `audit_entries` tables exist with exactly the schemas specified, including the forward-declared `sandbox_id` and `actor_sandbox` columns.
9. No `unsafe` code outside the documented exceptions in `proxenos-ipc`.
10. The state directory has `0700` permissions on Unix, the database file has `0600`, the socket has `0600`, the discovery file has `0600`.
11. `proxenos-types` compiles and is used by `proxenos-identity`, `proxenos-audit`, and `proxenos-daemon`.

## Risks and open questions

- **Windows named pipe peer credential check** is the trickiest part of this phase. Must be reviewed carefully and ideally tested on a Windows machine with a second user account. If time pressure forces a choice, ship Windows as `experimental` with a startup warning rather than skipping the check.
- **SQLite WAL mode** with multiple readers and a single writer is fine for v1 but revisit if audit log write rate exceeds a few hundred entries per second (it won't in v1).
- **Time handling** in audit timestamps: always `OffsetDateTime::now_utc()`, never local time. Format with `time::format_description::well_known::Rfc3339`.
- **Discovery file location** on macOS could go in `~/Library/Application Support/proxenos/socket-path` or `${TMPDIR}/proxenos-${uid}.sock`. Pick the state-dir location for consistency.
- **Sessions persisting across daemon restarts?** v1 answer: no. Closing the daemon closes all sessions. The schema supports persistent sessions if needed later.
- **Socket bind-mountability for containers (Phase 4 forward concern).** The chosen UDS path under `XDG_RUNTIME_DIR` works on Linux for bind-mount-into-container with one caveat: `XDG_RUNTIME_DIR` is typically a `tmpfs` mount, and bind-mounting a socket out of `tmpfs` into a different mount namespace works on modern kernels but should be smoke-tested on the lowest-supported-kernel target before Phase 4 commits to this layout. If problems surface, an alternative path under `${state_dir}/sockets/daemon.sock` is also `0600`-able and lives on a regular filesystem.

## What Phase 2 expects from Phase 1

- `IdentityStore` trait, fully functional.
- `UserId`, `SessionId`, `TaskId`, `CapabilityId`, `CredentialId`, `HandleId`, `SandboxId`, `WasmModuleId` types stable in `proxenos-types`.
- `AuditLog` trait accepting arbitrary event kinds by string, with `actor_sandbox` field plumbed through (always `None` at Phase 2's call sites).
- IPC framing layer reusable for additional request/response types.
- The daemon's session-handler dispatch loop extensible to new request variants without restructuring.
- `PeerInfo` exposing verified UID and PID for connections, ready for Phase 4 to layer sandbox attribution on top.
