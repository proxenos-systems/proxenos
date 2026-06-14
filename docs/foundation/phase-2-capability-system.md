# Phase 2 — Capability System

> **Status**: Specification, ready for implementation
> **Depends on**: Phase 1 (identity, sessions, audit log, IPC)
> **Required by**: Phases 3, 4, 5, 6, 7, 8, 9 (every phase that performs an authorized operation)
> **Estimated effort**: 3–4 weeks for one experienced Rust developer

## Overview

Phase 2 introduces the **capability engine**, the subsystem that gates every consequential operation in the daemon. A capability is an unforgeable, attenuable grant of authority — the right to perform a specific operation on a specific resource. Every syscall from Phase 5 onward, every credential use from Phase 3 onward, every sandbox lifecycle operation from Phase 4 onward, every MCP tool call from Phase 6 onward, every A2A delegation from Phase 7 onward, every checkpoint operation from Phase 8 onward, and every memory operation from Phase 9 onward consults the capability engine before executing.

The defining properties:

1. **Unforgeable.** Capabilities are stored in the database and referenced by opaque UUIDs. An agent (or any untrusted code path) holds `CapabilityId` values that are meaningful only because the engine agrees to honor them. A forged ID that doesn't exist in the table is rejected. A `CapabilityId` typed in by an attacker yields `NotFound` deterministically.
2. **Attenuable.** A capability can be narrowed to produce a child capability that is strictly less powerful. A task that was given "read any file in `~/projects/foo/`" can attenuate to "read `~/projects/foo/src/main.rs` only" before delegating to a sub-agent. Attenuation is one-directional: you cannot widen a capability, only narrow it. This is the foundation of hierarchical multi-model orchestration: a planning agent attenuates its own capability before handing work to a cheaper executor.
3. **Checked on every use.** There is no caching path that bypasses the check. Every syscall dispatch goes through `CapabilityEngine::check(capability_id, required_grant)` and is audited with the check's outcome.
4. **Bound to principals.** A capability is either bound to a session (for direct human operations) or bound to a task (for operations performed on the task's behalf, including operations performed by the sandboxes that execute that task). The engine verifies the binding before granting.
5. **Revocable.** A session or human user can revoke any capability they issued. Revocation is immediate — the next check will fail with `Revoked`. The audit log records both the revocation and the subsequent denials. Revocation cascades to descendants via `parent_id`.
6. **Derivable from roles.** Roles from Phase 1 carry `CapabilityTemplate` entries. When a task is created, the kernel instantiates templates into task-bound capabilities; when a session is opened, session-bound capabilities are instantiated the same way. This is how Phase 1's abstract role model becomes concrete capability grants.

This phase does not build a policy engine. A policy engine (declarative rules over principal/action/resource) is a v2 construction that sits *above* the capability engine and compiles down to attenuated capabilities. Phase 2 provides the enforcement primitive the policy engine would compile to.

## Goals

1. Define the `Capability` type, the `CapabilityGrant` enum (covering grant kinds for all later phases via forward declaration), and the attenuation lattice for each grant kind.
2. Persist capabilities in SQLite with provenance (parent capability, issuing session, binding, timestamps).
3. Implement the `CapabilityEngine` trait: issue, attenuate, revoke, check, list.
4. Define `CapabilityTemplate` as the role-bound, parameter-free form that is instantiated into concrete capabilities at task/session creation time.
5. Seed Phase 1's roles (`owner`, `operator`, `observer`, `agent_admin`) with the templates relevant to Phase 2 (`SystemMetadata`, `CapabilityIssue`, `TaskManage`). Each later phase appends templates for its own grant kinds via incremental migrations.
6. Implement the `CapabilityCheckPass` structural defense token: opaque proof of a successful check, with a private constructor, that downstream syscall dispatchers accept by value rather than re-checking.
7. Wire capability checks into the daemon's IPC handler for the small set of Phase 1+2 operations (query audit log, list sessions, get identity, create task — even though task execution comes in Phase 5).
8. Audit every capability lifecycle event: issuance, attenuation, revocation, use, denial.

## Non-goals

- A policy DSL. Declarative composition of capabilities into higher-level policies is v2.
- Capability transfer across users. In v1, every capability is owned by exactly one user, and delegation happens only through attenuation in the same user's subtree.
- Capability expiry via delegated revocation chains beyond immediate parent-child. v1 revocation cascades through `parent_id` only.
- Signed capability tokens (for transmission off-host or across A2A peers). Phase 7 will add a signed-token wrapper for cross-host capability delegation; v1 capabilities live entirely inside this daemon's database.
- A UI for capability authoring. Templates are seeded in code in v1.
- Cross-process capability passing as raw structs. Capabilities are only passed by ID over IPC; the kernel validates every lookup.
- Sandbox-specific capability binding. A capability is task-bound; the sandbox executing a task inherits the task's capabilities. Sandboxes do not get their own first-class capability binding kind. (This is a deliberate simplification — see "Risks and open questions.")

## Background

The architecture's threat model presumes that agents will be periodically exposed to injection and that a compromised agent should not be able to exfiltrate credentials, escalate privileges, or take actions beyond what a template-authored task authorized. Ambient authority — the Unix model where any code running as the user can do anything the user can do — is incompatible with that threat model.

The fix is capability-based security in the seL4/Fuchsia tradition: every operation's authorization is bound to a specific, unforgeable, inspectable grant. The check is as close to the operation as possible. The audit log records not just "syscall X was called" but "syscall X was called with capability Y which was issued from template Z at timestamp T by session S for task U executing in sandbox V."

This matters even more once Phase 4 (sandboxing) and the eventual hierarchical-orchestration design land. A planning agent in one sandbox can attenuate its capability to a strict subset and pass that subset to an executor agent in a different sandbox. The kernel mediates the handoff; the capability engine enforces the narrowing. Without this primitive, hierarchical delegation is unsafe.

## Architecture

### The capability record

```rust
use proxenos_types::{CapabilityId, UserId, SessionId, TaskId};
use time::OffsetDateTime;

#[derive(Debug, Clone)]
pub struct Capability {
    pub id: CapabilityId,
    pub parent_id: Option<CapabilityId>,
    pub grant: CapabilityGrant,
    pub bound_to_task: Option<TaskId>,
    pub bound_to_session: Option<SessionId>,
    pub owner_user: UserId,
    pub issued_by_session: SessionId,
    pub issued_at: OffsetDateTime,
    pub expires_at: Option<OffsetDateTime>,
    pub revoked_at: Option<OffsetDateTime>,
    pub revoke_reason: Option<String>,
    pub label: String,              // human-readable, for debugging
}
```

A capability is **bound** in exactly one of four ways:
1. `bound_to_task = Some(t), bound_to_session = None` — a task capability, valid while the task is alive. Inherited by all sandboxes executing on behalf of this task.
2. `bound_to_session = Some(s), bound_to_task = None` — a session capability, valid while the session is open.
3. `bound_to_task = None, bound_to_session = None` — a user-level capability, valid as long as the user is active (rare in v1; used for persistent grants like "the user owns all memory under `/user/alice/`").
4. Both set: invalid, rejected at issue time via the database `CHECK` constraint.

### The grant lattice

```rust
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum CapabilityGrant {
    // ---- Phase 2 ----

    /// Bootstrap grant for low-power operations: query audit log, list own sessions, ping.
    /// Instantiated for every session.
    SystemMetadata,

    /// Manage tasks: create, pause, resume, cancel.
    TaskManage,

    /// Issue capabilities derived from templates. The owner role holds this.
    CapabilityIssue,

    // ---- Phase 3 (forward-declared; semantics implemented in Phase 3) ----

    /// Use a specific credential via a specific operation kind.
    /// Granted once per (credential, operation) pair.
    CredentialUse {
        credential_ids: Vec<CredentialId>,
        operations: Vec<CredentialOperation>,
    },

    /// Enroll, rotate, revoke credentials.
    CredentialManage,

    // ---- Phase 4 (forward-declared; sandboxing & WASM) ----

    /// Create, signal, and destroy sandboxes (containers or WASM instances).
    SandboxLifecycle,

    /// Execute commands or write files inside a sandbox the holder did not create.
    /// Used for one-shot interactive operations against existing sandboxes.
    SandboxExec { sandbox_patterns: Vec<String> },

    /// Load and unload WASM modules into the daemon's WASM runtime.
    WasmModuleManage,

    /// Invoke a function exported by a loaded WASM module.
    WasmModuleExec { module_patterns: Vec<String> },

    // ---- Phase 5 (forward-declared; context manager & first adapter) ----

    /// Read files within a set of path globs.
    FilesystemRead { paths: Vec<PathGlob> },

    /// Write files within a set of path globs.
    FilesystemWrite { paths: Vec<PathGlob> },

    /// Pin/unpin context blocks for a specific task.
    ContextPin,

    /// Issue HTTP requests to a set of host patterns with specific methods.
    /// Stub in Phase 5, real later.
    HttpRequest { hosts: Vec<HostPattern>, methods: Vec<HttpMethodSet> },

    // ---- Phase 6 (forward-declared; MCP) ----

    /// Call a specific MCP tool on a specific server.
    /// `tool_patterns` may be exact names or glob patterns (e.g., "github.get_*").
    McpTool {
        server_id: McpServerId,
        tool_patterns: Vec<String>,
    },

    /// Configure MCP servers (add, remove, enable, disable).
    McpServerManage,

    // ---- Phase 7 (forward-declared; A2A) ----

    /// Delegate tasks to specific A2A peers via the agent-to-agent protocol.
    /// `peer_patterns` may be exact agent identifiers or glob patterns.
    A2ATask {
        peer_patterns: Vec<String>,
        skill_patterns: Vec<String>,
    },

    /// Configure A2A peers (add, remove, trust, distrust).
    A2APeerManage,

    // ---- Phase 8 (forward-declared; checkpoint & rewind) ----

    /// Create, list, inspect, rewind, hydrate, delete checkpoints.
    Checkpoint,

    // ---- Phase 9 (forward-declared; memory) ----

    /// Read memory entries under a namespace prefix.
    MemoryRead { namespace_prefix: String },

    /// Write memory entries under a namespace prefix.
    MemoryWrite { namespace_prefix: String },

    /// Attest to memory entries under a namespace prefix. Requires session binding.
    MemoryAttest { namespace_prefix: String },
}
```

**On forward-declaration of grant variants.** The enum is declared in full here, in Phase 2, even though the semantics for most variants don't exist yet. This is a deliberate trade: it means the protobuf schema for `CapabilityGrant` is stable from Phase 2 onward, IPC clients written against this enum can talk about future-phase grants without version-bumping, and later phases just wire syscall dispatchers to existing variants rather than threading enum changes through every consumer. The cost is that variants like `MemoryAttest` exist for several phases without being instantiable in any template (because the role templates that would use them aren't seeded until Phase 9). That's acceptable: an attempt to construct one of these grants from Phase 3 or 4 code will pass type-checking but the engine has nothing to do with it because no template references it and no syscall handler validates against it. The variant becomes meaningful when its phase lands.

`CapabilityGrant` remains `#[non_exhaustive]` so phases can still add new variants if implementation surfaces a need not anticipated here.

### Helper types used by grants

```rust
/// A path glob supporting `*` (any segment), `**` (any path), and `?` (single char).
/// Canonicalized on construction: no `..`, absolute paths only.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PathGlob(String);

impl PathGlob {
    pub fn new(s: impl Into<String>) -> Result<Self, GlobError> { /* ... */ }
    pub fn is_subset_of(&self, other: &Self) -> bool { /* ... */ }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HostPattern {
    Exact(String),
    SuffixMatch(String),   // ".example.com" matches any subdomain
    Any,
}

impl HostPattern {
    pub fn is_subset_of(&self, other: &Self) -> bool { /* ... */ }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HttpMethodSet(u16);  // bitmask of HttpMethod enum

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum CredentialOperation {
    HttpAuthBearer,
    HttpAuthBasic,
    GitHttpsAuth,
    GitSshAuth,
    EnvInject(StaticOrOwned),    // inject as env var with the given name
    McpServerStdio,              // attach to an MCP stdio subprocess's env (Phase 6)
    Generic,
}
```

### Attenuation

The single rule that every grant kind must satisfy:

```rust
/// `child.is_at_most_as_permissive_as(&parent) == true`
/// means the child grant authorizes strictly fewer operations than the parent.
pub trait Attenuable {
    fn is_at_most_as_permissive_as(&self, parent: &Self) -> bool;
}

impl Attenuable for CapabilityGrant {
    fn is_at_most_as_permissive_as(&self, parent: &Self) -> bool {
        use CapabilityGrant::*;
        match (self, parent) {
            // Phase 2
            (SystemMetadata, SystemMetadata) => true,
            (TaskManage, TaskManage) => true,
            (CapabilityIssue, CapabilityIssue) => true,

            // Phase 3
            (CredentialUse { credential_ids: ci, operations: co },
             CredentialUse { credential_ids: pi, operations: po }) =>
                ci.iter().all(|id| pi.contains(id)) &&
                co.iter().all(|op| po.contains(op)),
            (CredentialManage, CredentialManage) => true,

            // Phase 4
            (SandboxLifecycle, SandboxLifecycle) => true,
            (SandboxExec { sandbox_patterns: c }, SandboxExec { sandbox_patterns: p }) =>
                c.iter().all(|cp| p.iter().any(|pp| pattern_is_subset(cp, pp))),
            (WasmModuleManage, WasmModuleManage) => true,
            (WasmModuleExec { module_patterns: c }, WasmModuleExec { module_patterns: p }) =>
                c.iter().all(|cp| p.iter().any(|pp| pattern_is_subset(cp, pp))),

            // Phase 5
            (FilesystemRead { paths: c }, FilesystemRead { paths: p }) =>
                c.iter().all(|cp| p.iter().any(|pp| cp.is_subset_of(pp))),
            (FilesystemWrite { paths: c }, FilesystemWrite { paths: p }) =>
                c.iter().all(|cp| p.iter().any(|pp| cp.is_subset_of(pp))),
            (ContextPin, ContextPin) => true,
            (HttpRequest { hosts: ch, methods: cm }, HttpRequest { hosts: ph, methods: pm }) =>
                ch.iter().all(|c| ph.iter().any(|p| c.is_subset_of(p))) &&
                cm.iter().all(|m| pm.contains(m)),

            // Phase 6
            (McpTool { server_id: cs, tool_patterns: ct },
             McpTool { server_id: ps, tool_patterns: pt }) =>
                cs == ps && ct.iter().all(|cp| pt.iter().any(|pp| pattern_is_subset(cp, pp))),
            (McpServerManage, McpServerManage) => true,

            // Phase 7
            (A2ATask { peer_patterns: cpp, skill_patterns: csp },
             A2ATask { peer_patterns: ppp, skill_patterns: psp }) =>
                cpp.iter().all(|c| ppp.iter().any(|p| pattern_is_subset(c, p))) &&
                csp.iter().all(|c| psp.iter().any(|p| pattern_is_subset(c, p))),
            (A2APeerManage, A2APeerManage) => true,

            // Phase 8
            (Checkpoint, Checkpoint) => true,

            // Phase 9
            (MemoryRead { namespace_prefix: c }, MemoryRead { namespace_prefix: p }) =>
                ns_is_subset(c, p),
            (MemoryWrite { namespace_prefix: c }, MemoryWrite { namespace_prefix: p }) =>
                ns_is_subset(c, p),
            (MemoryAttest { namespace_prefix: c }, MemoryAttest { namespace_prefix: p }) =>
                ns_is_subset(c, p),

            // Different grant kinds are never comparable.
            _ => false,
        }
    }
}

/// Glob/pattern subset for non-path string patterns (sandbox names, tool names,
/// peer identifiers). Supports `*` (any chars within segment) and `**` (any chars).
/// Canonicalized: leading/trailing whitespace stripped, lowercased for case-insensitive
/// kinds, validated against an allowed character set.
fn pattern_is_subset(child: &str, parent: &str) -> bool { /* ... */ }

/// Namespace prefix subset: a child prefix is a subset of a parent prefix iff
/// the child starts with the parent and the next character is `/` or end-of-string.
/// Prevents `user/alice` from being treated as a subset of `user/al`.
fn ns_is_subset(child: &str, parent: &str) -> bool {
    if !child.starts_with(parent) { return false; }
    let suffix = &child[parent.len()..];
    suffix.is_empty() || suffix.starts_with('/')
}
```

Every `Attenuable` arm is exhaustively tested via `proptest` against a generated lattice: random `(parent, child)` pairs where the child is structurally narrower than the parent must always satisfy `is_at_most_as_permissive_as`, and random `(parent, sibling)` pairs where the sibling widens the parent must never satisfy it.

### Capability templates

A template is a role-bound description that can be instantiated into a concrete capability at task/session creation time:

```rust
#[derive(Debug, Clone)]
pub struct CapabilityTemplate {
    pub id: CapabilityTemplateId,
    pub role_id: String,
    pub grant: CapabilityGrant,        // the template's grant, used as-is
    pub binding_kind: BindingKind,     // how the instantiated capability is bound
    pub label_prefix: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BindingKind {
    SessionBound,
    TaskBound,
    UserBound,
}

pub struct CapabilityTemplateId(pub Uuid);
```

**Instantiation.** When a new session is opened or a new task is created:

1. The kernel looks up the user's role bindings.
2. For each role, it fetches the templates with the matching `binding_kind`.
3. For each template, it calls `engine.issue_from_template(template, binding)` which creates a new `Capability` row with `parent_id = None`, the appropriate binding fields populated, and `grant` copied from the template.
4. The new capabilities are registered in the `capabilities` table and can be queried by `list_capabilities_for_session(s)` or `list_capabilities_for_task(t)`.

**Parameter substitution.** Phase 9's `MemoryRead { namespace_prefix: "user/<self>/" }` template substitutes `<self>` for the user's handle at instantiation time. v1 supports only this single substitution token; broader parameterization is policy-engine work for v2. The substitution helper lives in `proxenos-capabilities::template::substitute_user_handle`.

**No template modification at runtime.** Templates are seeded in code and migrations and cannot be modified at runtime in v1. The seed code lives in `proxenos-capabilities::seed::default_templates()` for the Phase 2 set; later phases extend via their own migrations that append to `capability_templates`.

### The engine

```rust
#[async_trait::async_trait]
pub trait CapabilityEngine: Send + Sync {
    /// Issue a new capability directly (only for trusted callers like template
    /// instantiation and user-level persistent grants).
    async fn issue(
        &self,
        grant: CapabilityGrant,
        binding: CapabilityBinding,
        owner: UserId,
        issued_by: SessionId,
        expires_at: Option<OffsetDateTime>,
        label: String,
    ) -> Result<Capability, CapabilityError>;

    /// Instantiate a template into a concrete capability.
    async fn issue_from_template(
        &self,
        template_id: CapabilityTemplateId,
        binding: CapabilityBinding,
        owner: UserId,
        issued_by: SessionId,
    ) -> Result<Capability, CapabilityError>;

    /// Derive a child capability from a parent. The child's grant must be
    /// `is_at_most_as_permissive_as` the parent's grant.
    async fn attenuate(
        &self,
        parent_id: CapabilityId,
        child_grant: CapabilityGrant,
        binding: CapabilityBinding,
        issued_by: SessionId,
        expires_at: Option<OffsetDateTime>,
        label: String,
    ) -> Result<Capability, CapabilityError>;

    /// Revoke a capability. Cascades to children via parent_id.
    async fn revoke(
        &self,
        id: CapabilityId,
        reason: String,
        actor_session: SessionId,
    ) -> Result<u32, CapabilityError>;  // returns count of revoked capabilities (self + descendants)

    /// Check whether a capability authorizes the requested grant. The check:
    /// 1. Loads the capability by ID.
    /// 2. Verifies it is not revoked and not expired.
    /// 3. Verifies the requested grant `is_at_most_as_permissive_as` the capability's grant.
    /// 4. Verifies the binding matches the caller's context (task or session).
    /// 5. Emits an audit entry recording the outcome.
    ///
    /// Returns a `CapabilityCheckPass` token that the dispatcher carries to the
    /// actual syscall handler; this makes forgetting to check structurally impossible.
    async fn check(
        &self,
        id: CapabilityId,
        required: &CapabilityGrant,
        context: CheckContext,
    ) -> Result<CapabilityCheckPass, CapabilityError>;

    async fn get(&self, id: CapabilityId) -> Result<Option<Capability>, CapabilityError>;

    async fn list_for_session(&self, session: SessionId) -> Result<Vec<Capability>, CapabilityError>;
    async fn list_for_task(&self, task: TaskId) -> Result<Vec<Capability>, CapabilityError>;
    async fn list_for_user(&self, user: UserId) -> Result<Vec<Capability>, CapabilityError>;
}

#[derive(Debug, Clone)]
pub enum CapabilityBinding {
    Task(TaskId),
    Session(SessionId),
    User(UserId),
}

#[derive(Debug, Clone)]
pub struct CheckContext {
    pub calling_task: Option<TaskId>,
    pub calling_session: SessionId,
    pub calling_sandbox: Option<proxenos_types::SandboxId>,  // populated by Phase 4
    pub operation_summary: String,                            // for the audit entry
}

/// Opaque proof that a capability check passed. Construction is private to
/// `proxenos-capabilities`. The syscall dispatcher takes this as a parameter
/// rather than re-checking.
#[derive(Debug, Clone)]
pub struct CapabilityCheckPass {
    pub(crate) capability_id: CapabilityId,
    pub(crate) checked_at: OffsetDateTime,
    pub(crate) audit_sequence: u64,
}

impl CapabilityCheckPass {
    /// Public read-only accessors. No public constructor exists.
    pub fn capability_id(&self) -> CapabilityId { self.capability_id }
    pub fn checked_at(&self) -> OffsetDateTime { self.checked_at }
    pub fn audit_sequence(&self) -> u64 { self.audit_sequence }
}

#[derive(Debug, thiserror::Error)]
pub enum CapabilityError {
    #[error("capability not found")]
    NotFound,
    #[error("capability revoked")]
    Revoked,
    #[error("capability expired")]
    Expired,
    #[error("capability binding mismatch")]
    BindingMismatch,
    #[error("requested grant exceeds capability")]
    GrantExceeded,
    #[error("attenuation failed: child is not strictly weaker than parent")]
    AttenuationOverreach,
    #[error("template not found")]
    TemplateNotFound,
    #[error("storage error: {0}")]
    Storage(#[from] sqlx::Error),
    #[error("not authorized")]
    NotAuthorized,
}
```

The `CapabilityCheckPass` token is the load-bearing structural defense: because every syscall handler accepts a `CapabilityCheckPass` by value and the only way to construct one is through `CapabilityEngine::check`, it is impossible to forget the check. The struct's fields are `pub(crate)` — only `proxenos-capabilities` can construct it. Reviewers must watch for any `pub fn new` or `From<...>` impls being added and reject them. A `#[deny(missing_docs)]` plus a doc comment on the struct that explicitly states "construction is private; do not add a public constructor" serves as a tripwire.

## Data model

### Migration 0003: capabilities

```sql
CREATE TABLE capability_templates (
    id               TEXT PRIMARY KEY NOT NULL,           -- UUID v4
    role_id          TEXT NOT NULL REFERENCES roles(id) ON DELETE CASCADE,
    grant_kind       TEXT NOT NULL,                       -- discriminant of CapabilityGrant
    grant_payload    BLOB NOT NULL,                       -- protobuf-encoded grant
    binding_kind     TEXT NOT NULL,                       -- 'session' | 'task' | 'user'
    label_prefix     TEXT NOT NULL,
    introduced_in_phase INTEGER NOT NULL,                 -- 2..9; documents which phase added this template
    created_at       TEXT NOT NULL
);

CREATE INDEX idx_templates_role ON capability_templates(role_id);
CREATE INDEX idx_templates_kind ON capability_templates(grant_kind);

CREATE TABLE capabilities (
    id                  TEXT PRIMARY KEY NOT NULL,        -- UUID v4
    parent_id           TEXT REFERENCES capabilities(id), -- ON DELETE handled in code
    grant_kind          TEXT NOT NULL,                    -- discriminant of CapabilityGrant
    grant_payload       BLOB NOT NULL,                    -- protobuf-encoded grant
    owner_user          TEXT NOT NULL REFERENCES users(id),
    bound_to_task       TEXT,                             -- FK added in Phase 5
    bound_to_session    TEXT REFERENCES sessions(id),
    issued_by_session   TEXT NOT NULL REFERENCES sessions(id),
    issued_at           TEXT NOT NULL,
    expires_at          TEXT,
    revoked_at          TEXT,
    revoke_reason       TEXT,
    label               TEXT NOT NULL,

    CHECK ((bound_to_task IS NULL) OR (bound_to_session IS NULL))
);

CREATE INDEX idx_capabilities_owner ON capabilities(owner_user);
CREATE INDEX idx_capabilities_session ON capabilities(bound_to_session);
CREATE INDEX idx_capabilities_task ON capabilities(bound_to_task);
CREATE INDEX idx_capabilities_parent ON capabilities(parent_id);
CREATE INDEX idx_capabilities_active ON capabilities(owner_user, revoked_at)
    WHERE revoked_at IS NULL;
```

The `bound_to_task` column has no FK constraint in Phase 2; Phase 5's migration that creates `tasks` adds the FK by `ALTER TABLE` (or by recreate-and-copy if SQLite's `ALTER` proves too restrictive). Until Phase 5, the column accepts any string and Phase 2 never populates it (no tasks exist yet).

### Seed data

Phase 2's seed migration inserts these templates:

```sql
-- Owner role: full capability authority for managing the daemon.
INSERT INTO capability_templates (id, role_id, grant_kind, grant_payload, binding_kind, label_prefix, introduced_in_phase, created_at) VALUES
    (..., 'owner', 'SystemMetadata',  ?, 'session', 'owner.system_metadata.', 2, ...),
    (..., 'owner', 'SystemMetadata',  ?, 'task',    'owner.system_metadata.', 2, ...),
    (..., 'owner', 'CapabilityIssue', ?, 'session', 'owner.cap_issue.',       2, ...),
    (..., 'owner', 'TaskManage',      ?, 'session', 'owner.task_manage.',     2, ...);

-- Operator role: can manage tasks but not capabilities.
INSERT INTO capability_templates (...) VALUES
    (..., 'operator', 'SystemMetadata', ?, 'session', 'operator.system_metadata.', 2, ...),
    (..., 'operator', 'TaskManage',     ?, 'session', 'operator.task_manage.',     2, ...);

-- Observer role: read-only.
INSERT INTO capability_templates (...) VALUES
    (..., 'observer', 'SystemMetadata', ?, 'session', 'observer.system_metadata.', 2, ...);

-- agent_admin reserved for v2 hierarchical-orchestration grants; no Phase 2 templates yet.
```

**Idempotent seeding.** Each phase's seed migration uses `INSERT OR IGNORE` keyed on `(role_id, grant_kind, sha256(grant_payload), binding_kind)`. Re-running an earlier daemon version against a database that already has later-phase templates is harmless — the earlier version skips the templates it doesn't know how to handle and operates on its own subset.

## API surface

### IPC additions

```protobuf
message ClientFrame {
  oneof body {
    // ... existing Phase 1 ...
    ListCapabilitiesRequest list_capabilities = 20;
    RevokeCapabilityRequest revoke_capability = 21;
    IssueCapabilityRequest issue_capability = 22;     // requires CapabilityIssue grant
    AttenuateCapabilityRequest attenuate_capability = 23;
    GetCapabilityRequest get_capability = 24;
  }
}

message ListCapabilitiesRequest {
  string scope = 1;  // 'session' | 'task:<task_id>' | 'user'
}

message ListCapabilitiesResponse {
  repeated CapabilitySummary capabilities = 1;
}

message CapabilitySummary {
  string id = 1;
  string grant_kind = 2;
  string grant_description = 3;    // human-readable, e.g., "read files matching ~/projects/**"
  string binding = 4;
  string parent_id = 5;
  string issued_at = 6;
  string expires_at = 7;
  bool revoked = 8;
  string label = 9;
}

message RevokeCapabilityRequest {
  string capability_id = 1;
  string reason = 2;
}
message RevokeCapabilityResponse {
  uint32 cascade_count = 1;
}

message IssueCapabilityRequest {
  bytes grant = 1;              // protobuf-encoded CapabilityGrant
  string binding = 2;           // 'session' | 'task:<id>' | 'user'
  string expires_at = 3;        // empty = no expiry
  string label = 4;
}
message IssueCapabilityResponse {
  string capability_id = 1;
}

message AttenuateCapabilityRequest {
  string parent_id = 1;
  bytes child_grant = 2;        // must be `is_at_most_as_permissive_as` parent's grant
  string binding = 3;
  string expires_at = 4;
  string label = 5;
}
message AttenuateCapabilityResponse {
  string capability_id = 1;
}

message GetCapabilityRequest {
  string capability_id = 1;
}
message GetCapabilityResponse {
  CapabilitySummary capability = 1;
}
```

The daemon's session handler for each of these calls:
1. Verifies the acting session has a `CapabilityIssue` capability for `issue` and `attenuate`; revoking only requires owning the capability (or owning a parent of it).
2. Verifies ownership (the capability being revoked/attenuated must be owned by the session's user).
3. Dispatches to the engine.
4. Translates errors to typed `Error` frames.

The `QueryAuditLogRequest` handler from Phase 1 is **modified** in Phase 2 to perform a `SystemMetadata` capability check before returning entries. Pre-Phase-2, the handler accepted any open session; from Phase 2 onward, the session must hold a `SystemMetadata` capability (which it always will via the templates seeded for `owner`, `operator`, and `observer`).

## Audit events (Phase 2)

| Kind | Trigger | Payload |
|------|---------|---------|
| `capability.issued` | `issue` or `issue_from_template` succeeds | capability_id, grant_kind, binding, parent_id, owner_user, label, expires_at |
| `capability.attenuated` | `attenuate` succeeds | new_capability_id, parent_id, grant_kind, binding |
| `capability.revoked` | `revoke` succeeds | capability_id, reason, cascade_count |
| `capability.checked` | `check` completes successfully | capability_id, required_grant_kind, calling_task, calling_session, calling_sandbox, operation_summary |
| `capability.denied` | `check` fails | capability_id (or null for not-found), required_grant_kind, reason, calling_task, calling_session, calling_sandbox |

## Implementation plan

### Milestone 2.1 — Crate skeleton and types (2 days)

- Create `proxenos-capabilities` crate.
- Define `Capability`, `CapabilityGrant` (all variants for Phases 2–9), `CapabilityTemplate`, `CapabilityBinding`, `CheckContext`, `CapabilityCheckPass`, `CapabilityError`, `BindingKind`.
- Implement `PathGlob`, `HostPattern`, `HttpMethodSet` with `is_subset_of`. Implement `pattern_is_subset` and `ns_is_subset` helpers.
- Unit tests for each grant kind's attenuation logic (table-driven).
- Verify `CapabilityCheckPass` cannot be constructed from outside the crate: add a compile-fail test using `trybuild` confirming an external attempt at `CapabilityCheckPass { capability_id, ... }` fails to compile.

**Acceptance**: Crate compiles. Attenuation tests pass for each grant kind. The `trybuild` compile-fail test demonstrates `CapabilityCheckPass`'s structural defense.

### Milestone 2.2 — Attenuation property tests (2 days)

- `proptest`-based lattice tests: generate random parent/child pairs where the child is structurally narrower (fewer paths, fewer host patterns, narrower prefix), assert `is_at_most_as_permissive_as` holds.
- Generate random parent/sibling pairs where the sibling adds elements, assert `is_at_most_as_permissive_as` is false.
- Generate cross-variant pairs, assert `is_at_most_as_permissive_as` is false.
- 10K iterations per grant kind. Run only on CI's nightly profile to keep PR turnaround fast (1K iterations on PR).

**Acceptance**: 10,000 property test iterations pass for every grant kind on the nightly lane; 1,000 iterations pass on PRs.

### Milestone 2.3 — Migration and store (2–3 days)

- Add migration 0003 exactly as specified.
- Implement `CapabilityStore` (internal) wrapping the shared `Store`.
- Methods: `insert_capability`, `get_capability`, `list_by_session`, `list_by_task`, `list_by_user`, `mark_revoked`, `mark_descendants_revoked` (recursive CTE over `parent_id`), `insert_template`, `get_template`, `list_templates_for_role`.
- All async sqlx queries with `BEGIN IMMEDIATE` for write transactions.

**Acceptance**: Round-trip capabilities and templates through the store. Revocation cascade test: revoke a root, confirm all descendants are marked revoked in a single transaction.

### Milestone 2.4 — CapabilityEngine implementation (4–5 days)

- Implement `CapabilityEngineImpl` composing `CapabilityStore` and `Arc<dyn AuditLog>`.
- `issue`: validate binding, insert capability, audit `capability.issued`.
- `issue_from_template`: fetch template, run `<self>` substitution if applicable, delegate to `issue`.
- `attenuate`: load parent, validate child-is-weaker, check parent not revoked/expired, set child's `parent_id`, insert, audit.
- `revoke`: mark the capability and all descendants in one transaction, audit each revocation, return count.
- `check`: load capability, validate state (not revoked, not expired), validate grant via `is_at_most_as_permissive_as`, validate binding (calling_task or calling_session matches), audit `capability.checked` or `capability.denied`, construct `CapabilityCheckPass` on success.
- `list_for_*`: straightforward queries; results filtered by ownership.
- Tests cover each path including all error cases.

**Acceptance**: All engine methods tested against a temp DB. Attenuation rejection test (trying to widen a parent fails). Forgery rejection test (random `CapabilityId` returns `NotFound`). Binding mismatch test (capability bound to task A used from task B fails).

### Milestone 2.5 — Template seeding (1 day)

- Implement `proxenos-capabilities::seed::default_templates()` returning the Phase 2 template set.
- Seeding runs idempotently at daemon startup: for each template in the seed list, check existence by `(role_id, grant_kind, sha256(grant_payload), binding_kind)` and insert if missing.
- A daemon binary downgrade (running an older version against a database with newer templates) is harmless: the older daemon uses only the templates it understands.

**Acceptance**: Seeding produces the expected template rows on first startup. Second startup is idempotent (no duplicate inserts). Downgrade scenario is documented and tested with a fixture database.

### Milestone 2.6 — Session capability instantiation (2 days)

- On session open (Phase 1's `IdentityStore::open_session` is now wrapped by a kernel function that calls into the capability engine), the kernel calls `engine.instantiate_session_capabilities(user, session)` which:
  1. Queries the user's role bindings.
  2. For each role, fetches templates with `binding_kind = 'session'`.
  3. Calls `issue_from_template` for each.
  4. Returns the list of issued capability IDs.
- Session close revokes all session-bound capabilities via the cascade rule.
- Update Phase 1's `OpenSessionResponse` to include the count of issued capabilities (the IDs themselves are queryable via `ListCapabilities`).

**Acceptance**: Opening a session as the `owner` user creates the `SystemMetadata`, `CapabilityIssue`, and `TaskManage` capabilities for that session. Closing the session revokes them. Audit log shows the full sequence.

### Milestone 2.7 — IPC integration (2–3 days)

- Extend `proto/ipc.proto` with the five new request types.
- Wire the session handler to dispatch them to the engine, with capability checks where required (`IssueCapability` and `AttenuateCapability` require `CapabilityIssue`).
- The `QueryAuditLogRequest` handler now performs a `SystemMetadata` capability check before returning entries.
- Extend `proxenos-test-client` with `cap list`, `cap get`, `cap issue`, `cap attenuate`, `cap revoke` subcommands.

**Acceptance**: Test client can list its session's capabilities, issue a new capability (given `CapabilityIssue`), attenuate it, revoke it, and observe `capability.denied` errors when an operation's required grant isn't satisfied.

### Milestone 2.8 — End-to-end test (2 days)

- Write `tests/capabilities_e2e.rs`:
  1. Spawn the daemon, open a session as `owner`, assert expected capabilities were instantiated.
  2. Attempt `QueryAuditLog` — succeeds because `SystemMetadata` is held.
  3. Revoke the `SystemMetadata` capability via IPC.
  4. Retry `QueryAuditLog` — fails with `capability.denied`.
  5. Issue a new capability of a forward-declared kind (e.g., `FilesystemRead { paths: ["/tmp/**"] }`), attenuate it to `["/tmp/foo/**"]`, verify the attenuated child cannot be widened.
  6. Verify revocation cascade by issuing a 3-level chain and revoking the root.
  7. Verify the audit log contains `capability.issued`, `capability.checked`, `capability.denied`, `capability.revoked` in the expected sequence with correct hash chain.
- **Multi-user schema test**: insert two users directly in the DB, instantiate capabilities for each, confirm user B cannot revoke user A's capabilities (the IPC handler refuses) and cannot list them.

**Acceptance**: E2E test passes. Multi-user test confirms isolation at both the schema and the IPC layer.

### Milestone 2.9 — Documentation pass (1–2 days)

- `crates/proxenos-capabilities/README.md` describing the engine, attenuation, the template seeding mechanism, and the `CapabilityCheckPass` structural defense.
- `docs/architecture/capabilities.md` covering the threat model, the lattice semantics, the relationship to hierarchical multi-model orchestration (planner attenuates → executor inherits), and the v2 policy-engine evolution path.
- Doc comments on every public item.
- A short note in the README warning reviewers to reject any PR that adds a public constructor or `From` impl for `CapabilityCheckPass`.

**Acceptance**: Docs build clean.

## Testing strategy

- **Unit tests** for every grant kind's attenuation, table-driven.
- **Property tests** for the lattice: 10K iterations per grant kind on the nightly lane.
- **Integration tests** for the engine against a temp DB, covering all error paths.
- **The revocation cascade test**: build a 3-level capability tree, revoke the root, confirm all levels are marked revoked in a single call.
- **The forge-rejection test**: construct a random UUID, pass it as a capability ID to `check`, confirm `NotFound` is returned and no operation succeeds.
- **The binding mismatch test**: issue a task-bound capability, attempt to check it from a different task, confirm rejection.
- **The structural-defense compile-fail test**: `trybuild` test confirming external code cannot construct `CapabilityCheckPass`.
- **Multi-user schema test** as in Milestone 2.8.
- **E2E test** that drives the full session-capability instantiation and check flow.
- **Idempotent-seed test**: run the seed function twice, confirm no duplicate templates.

## Acceptance criteria for Phase 2

1. All Phase 1 acceptance criteria still pass.
2. `cargo test --workspace` passes including the capabilities e2e test.
3. The engine supports issue, attenuate, revoke, check, list for all defined grant kinds. Forward-declared variants compile and round-trip through the store; templates for forward-declared variants exist in code but are seeded only by their owning phases.
4. Attenuation of every grant kind is proptest-verified with at least 10K iterations each on the nightly lane.
5. Revocation cascades to descendants via `parent_id`.
6. Every IPC operation in Phase 1+2 that requires authorization performs a capability check and is audited (no exceptions; the original Phase 1 `QueryAuditLog` is re-routed through `SystemMetadata`).
7. Opening a session instantiates session-bound capabilities from templates; closing a session revokes them.
8. The template seeding mechanism is idempotent and append-only across daemon versions.
9. The `CapabilityCheckPass` token cannot be constructed from outside `proxenos-capabilities`; the `trybuild` test enforces this.
10. `cargo clippy --workspace --all-targets -- -D warnings` is clean.
11. The multi-user schema test confirms capability isolation between users.

## Risks and open questions

- **Sandbox-binding deferred.** Capabilities are task-bound, not sandbox-bound. The simplification is that one task may execute across multiple sandboxes (planner + executor sub-agents) without each sandbox needing its own capability set — they share the task's. The risk is that if Phase 4's design wants per-sandbox capability scoping (e.g., a planner sandbox holding broader capabilities than its executor sub-sandboxes), Phase 4 will need to introduce attenuated-child capabilities for each sub-sandbox at sandbox-creation time. This is implementable in the current design (the planner attenuates and binds the child to the same task), but the audit story is slightly less clean than per-sandbox binding would be. Decision: stay with task-binding in v1; revisit if Phase 4 demonstrates the limitation matters in practice.
- **Grant payload encoding.** Storing grants as protobuf in a BLOB is pragmatic but means we can't easily query "which capabilities grant filesystem read access to `/etc/passwd`" in SQL. If forensic queries of that shape become common, a follow-up migration adds denormalized columns per grant kind. v1 defers this.
- **Path canonicalization on Linux** is straightforward; on macOS, case-insensitive HFS+/APFS volumes need normalization via `NFD` (Unicode normalization form D) per Apple's filesystem spec — `PathGlob` should canonicalize accordingly. Document and test. (WSL paths are Linux-native; no Windows-side work required given the WSL-only Windows decision.)
- **Expiry enforcement.** The engine checks `expires_at` on every call, but there's no background sweep that revokes expired capabilities. A periodic GC task sweeping `expires_at < now` can be added if the table grows. v1's single-user scale makes this unnecessary.
- **Template versioning.** If a template's grant is changed (e.g., a Phase 9 patch tightens a default `MemoryRead` namespace), existing instantiated capabilities are unaffected — they retain their original grant. This is correct (old tasks keep their old grants) but may surprise users expecting a schema update to "apply immediately." Document clearly.
- **`CapabilityCheckPass` forgeability.** The private constructor is the whole defense. The `trybuild` test catches accidental visibility leaks; reviewers must still watch for `From<...>` impls or public functions returning the type. Consider a custom lint or a CI grep for `pub fn .* CapabilityCheckPass` as a tripwire.
- **Performance.** Capability checks are on the hot path for every syscall. In v1, a simple indexed `SELECT` per check is fine; v2 may want a per-session cache of active capabilities, invalidated on revoke. Defer until profiling shows the need.
- **A2A capability transmission.** Phase 7's design will need to transmit attenuated capabilities to remote A2A peers. This requires a signed token wrapper (Ed25519 over the capability payload + issuance metadata + peer audience) — not in Phase 2's scope, but Phase 2's `Capability` struct should be straightforwardly serializable for that purpose. Verify during Phase 7 design. **(v1.0/8r correction:** v1.0/phase-7 was repurposed to the inference endpoint and mesh moved to v2.0 (ADR-0005), so this checkpoint did not run as written; it is now tracked as [`docs/future/0022`](../future/0022-cross-host-capability-token.md). Framing note: the grant already has a stable protobuf wire form (`codec::encode_grant`) — the v2 gap is the signed *envelope* (issuing-node + audience), not basic serializability of the grant.**)**

## What Phase 3 expects from Phase 2

- `CapabilityEngine` trait, fully functional.
- `CapabilityGrant::CredentialUse` and `CredentialManage` variants defined.
- `CredentialManage` template exists and is granted to the owner role (Phase 3's migration adds the templates; Phase 2 ensures the variant exists).
- The engine can issue task-bound and session-bound capabilities.
- `CapabilityCheckPass` token flows through to the credential broker, which accepts it as proof of authorization.
- `CheckContext.calling_sandbox` field is plumbed through (always `None` from Phase 3 callers; Phase 4 will populate).
