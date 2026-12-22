# Capabilities architecture

> Status: Phase 2 complete. This document captures the engine as
> implemented in milestones 2.1–2.9. Every later phase plugs into
> this primitive: credentials (Phase 3), sandboxes (Phase 4), the
> syscall context manager (Phase 5), MCP (Phase 6), A2A (Phase 7),
> checkpoints (Phase 8), and memory (Phase 9) all check capabilities
> before executing consequential operations.

## Threat model

The architecture's threat model presumes that agents will be
periodically exposed to prompt injection and that a compromised
agent should not be able to exfiltrate credentials, escalate
privileges, or take actions beyond what its task authorized.
Ambient authority — the Unix model where any code running as the
user can do anything the user can do — is incompatible with that
threat model.

The fix is capability-based security in the seL4/Fuchsia tradition:
every operation's authorization is bound to a specific, unforgeable,
inspectable grant. The check is as close to the operation as
possible. The audit log records not just "syscall X was called"
but "syscall X was called with capability Y issued from template Z
at timestamp T by session S for task U executing in sandbox V."

## Anatomy of a capability

A row in the `capabilities` table:

```text
id                  TEXT  PRIMARY KEY      -- UUID
parent_id           TEXT  REFERENCES capabilities(id) -- attenuation edge
grant_kind          TEXT                   -- discriminant ("system_metadata" etc.)
grant_payload       BLOB                   -- prost CapabilityGrantProto
owner_user          TEXT  REFERENCES users(id)
bound_to_task       TEXT                   -- FK added in Phase 5
bound_to_session    TEXT  REFERENCES sessions(id)
issued_by_session   TEXT  REFERENCES sessions(id)
issued_at           TEXT                   -- RFC 3339 'Z'
expires_at          TEXT                   -- nullable
revoked_at          TEXT                   -- nullable
revoke_reason       TEXT                   -- nullable
label               TEXT
```

The `CHECK ((bound_to_task IS NULL) OR (bound_to_session IS NULL))`
constraint is the second line of defense for the binding invariant;
the engine rejects double-bound caps before reaching SQL.

## The lattice

`CapabilityGrant` is a non-exhaustive enum carrying every variant
that any phase will ever issue, declared in full from Phase 2. The
shape is locked early so the proto encoding (in
`proto/capabilities.proto`) is stable across phases — later phases
add syscall handlers, not new enum cases (with the
`#[non_exhaustive]` escape hatch reserved for true unknowns).

Phase 2 variants and their narrowing rules:

| Variant                  | Narrows by                                  |
| ------------------------ | ------------------------------------------- |
| Unit variants (`SystemMetadata`, `TaskManage`, `CapabilityIssue`, `CredentialManage`, `SandboxLifecycle`, `WasmModuleManage`, `ContextPin`, `McpServerManage`, `A2APeerManage`, `Checkpoint`) | Reflexive only — `g ≤ g`. |
| `CredentialUse { credential_ids, operations }` | `child_ids ⊆ parent_ids ∧ child_ops ⊆ parent_ops`. |
| `SandboxExec { sandbox_patterns }`, `WasmModuleExec { module_patterns }`, `A2ATask { peer_patterns, skill_patterns }` | Each child pattern is a subset of some parent pattern (literal-equality or `**`-suffix). |
| `FilesystemRead/Write { paths }` | Each child `PathGlob` is a subset of some parent glob. |
| `HttpRequest { hosts, methods }` | Each child host is a subset of a parent host (`Exact ⊆ SuffixMatch ⊆ Any`); each child method-set is a bitmask subset. |
| `McpTool { server_id, tool_patterns }` | `server_id` must equal; tool patterns subset. |
| `MemoryRead/Write/Attest { namespace_prefix }` | Child prefix starts with parent + `/` boundary check (so `user/al` is **not** a parent of `user/alice`). |
| `SshDial { target_device_uuids }` (gortyn/2.2) | `child_uuids ⊆ parent_uuids` — exact canonical uuid strings, no globs (`"*"` is a literal). |

The trait `Attenuable` and its impl in
`crates/proxenos-capabilities/src/grant.rs` are the canonical
statement. Cross-variant pairs are never comparable (`_ => false`).
Both table-driven (`tests/attenuation_table.rs`) and proptest
(`tests/attenuation_proptest.rs`) test suites cover every variant;
the proptest defaults to 1024 cases per test on PR, dialled up to
`PROPTEST_CASES=10000` on the planned nightly lane.

## Bindings

A capability is bound in exactly one of four ways:

| Binding           | `bound_to_task` | `bound_to_session` | Rationale                                           |
| ----------------- | --------------- | ------------------ | --------------------------------------------------- |
| Task              | Some(t)         | None               | Valid for the lifetime of the task; inherited by sandboxes executing it. |
| Session           | None            | Some(s)            | Valid while the session is open; revoked at close.  |
| User              | None            | None               | Persistent grants (rare in v1; e.g. memory-namespace ownership). |
| (invalid)         | Some            | Some               | Rejected by `CHECK` constraint and `validate_binding`. |

Bindings persist as the `(bound_to_task, bound_to_session)` column
pair. The typed [`BindingKind`][bindingkind] enum is what
`capability_templates.binding_kind` records; its discriminant
strings (`session` | `task` | `user`) are append-only forever.

The IPC dispatch layer enforces multi-user isolation as a separate
filter on top of the engine's `owner_user` column: List/Get/Revoke
all filter by the calling session's `user_id` before delegating to
the engine. The capabilities-e2e test pre-seeds a second user via a
side-channel sqlx connection and confirms the calling session
neither sees nor touches the other user's rows.

## Templates and seeding

Templates are role-bound, parameter-free grants that the engine
instantiates into concrete capabilities at session-open or task-
creation time. They live in `capability_templates` (introduced by
migration 0003). The Phase 2 default set is shipped in code via
`proxenos_capabilities::seed::default_templates()` and seeded by
`CapabilityEngineImpl::seed_default_templates` during daemon boot.

Seeding is idempotent. The collision check matches on
`(role_id, grant_kind, binding_kind, encoded grant_payload)` — not
on the template's own UUID, which is regenerated on every call to
`default_templates()`. Two daemons calling the seeder against the
same database see each other's rows as duplicates and skip them.

**Append-only across daemon versions.** A template row added by a
newer daemon is left in place by an older daemon's seeder; a
template removed from `default_templates()` between releases is
also left in place (existing instantiated capabilities keep their
original grants — there is no upgrade path that retroactively
narrows or widens the grant of a live capability). This matches
Phase 1's audit-table append-only rule.

Phase 2 templates:

```
owner       → SystemMetadata (session), SystemMetadata (task),
              CapabilityIssue (session),  TaskManage (session)
operator    → SystemMetadata (session),   TaskManage (session)
observer    → SystemMetadata (session)
agent_admin → (reserved; Phase 2 ships no templates)
```

Phase 3+ extend this set via additional migrations or a
`<phase>_templates()` helper.

## Lifecycle audits

Every engine method emits a typed audit payload before returning.

| Operation                           | Audit kind            |
| ----------------------------------- | --------------------- |
| `issue` / `issue_from_template`     | `capability.issued`   |
| `attenuate` (success only)          | `capability.attenuated` |
| `revoke` (per newly-revoked row)    | `capability.revoked`  |
| `check` (success)                   | `capability.checked`  |
| `check` (any failure)               | `capability.denied`   |

For `revoke`, one `capability.revoked` audit is emitted per
newly-revoked row in the cascade; the root payload's `cascade_count`
field carries N (newly-revoked total), descendants carry 0.

For `capability.denied`, the `reason` field is one of:

- `not_found` — engine could not load the capability id.
- `revoked` — the capability or an ancestor has been revoked.
- `expired` — `expires_at` has passed.
- `binding_mismatch` — caller's task/session doesn't match the
  capability's binding.
- `grant_exceeded` — required grant is not a subset of the
  capability's grant.
- `not_held` — emitted by the IPC dispatch layer when no session-
  bound capability satisfies the requested grant. The engine never
  sees this call; the dispatch path appends the audit directly to
  keep the chain forensic-complete.

These reason strings are append-only forever — they ship in audit
payload BLOBs that consumers may pattern-match.

## Revocation cascade

Implemented in `CapabilityStore::mark_descendants_revoked` as a
single `BEGIN IMMEDIATE` / recursive CTE on `parent_id` /
`COMMIT` transaction. The store returns the list of newly-revoked
[`CapabilityId`][capid]s in walk order (root first); the engine
iterates that list emitting audits.

A second cascade on the same root is a no-op (already-revoked rows
are not counted; the store filters with `WHERE revoked_at IS NULL`).

Session close calls `revoke_session_capabilities`, which first SEALS the
session (`owed/release-readiness/t13/11`), then finds the session-bound
roots (live caps whose `parent_id` is None or unreadable, or names a cap
that is bound to a different session/task, already revoked, or unreadable)
and cascades from each. Then it cascades from every live cap of the session
that no cascade has revoked: one in a loop of damaged parent ids, or below a
root whose cascade failed. This second pass ends when the database itself
fails, not when a row is damaged: with the database locked each try waits
out the busy timeout while the seal holds every mint out. The close reads no
grant, and it logs and skips a row whose id or owner it cannot read
(`owed/release-readiness/t13/15`). What can stay live: that cap; a cap whose
id is stored in another spelling than proxd writes; every cap above an
unreadable id, whose cascades fail; the descendants of any of these not
bound to the session; and what the second pass did not try. A damaged row
that still reads as a sound one is not noticed: a `revoked_at` that holds
anything counts as revoked, and a damaged session id hides the row from the
close. A cap not bound to the session is found only through stored parent
ids, so one is missed when its own is damaged or its parent's id is stored
in another spelling. The seal is an in-memory set of closed session ids
behind one daemon-wide `tokio::sync::RwLock`
(`CapabilityEngineImpl::sealed`). Every capability mint (`issue`,
`issue_from_template`, `attenuate`) holds the read side across its seal
check, its store insert and its audit row, and refuses a capability bound
to, or issued by, a sealed session; both revoke paths (`revoke`, and the
close from its seal on) hold the write side across their walk and rows.
So a mint never interleaves with a seal or a cascade: an async launch job
that outlives its client mints nothing after the close, and an
attenuation lands wholly before a walk (and is revoked with it) or wholly
after (and sees its parent revoked). The cost is that every mint, in
every session, waits while any revoke runs (measured in t13/11's close
text; the narrower lock is owed/release-readiness/t13/21). Task-bound
descendants of session-bound caps are revoked too via the cascade
walk; nothing in Phase 2 actually creates such cross-binding
chains, but the implementation handles it for the Phase 5 case
where tasks delegate from sessions.

## The `CapabilityCheckPass` structural defense

The only constructor of [`CapabilityCheckPass`][pass] lives in
`engine.rs::CapabilityEngineImpl::check`. The struct's fields are
`pub(crate)`; there is no public constructor, no `From` impl, and
no `#[derive(Default)]`. Downstream syscall handlers accept the
token by value, which makes "forgetting to check" structurally
impossible:

```rust
async fn handle_filesystem_read(
    pass: CapabilityCheckPass,   // can only come from engine.check()
    path: PathGlob,
) -> Result<Vec<u8>, _> { … }
```

A `compile_fail` doctest on `CapabilityCheckPass` itself catches
the most common regression: an external struct-literal
construction must fail to compile with E0451 (field is private).
Reviewers should additionally watch for any PR adding `pub fn new`
or a `From` impl directly.

## Wire layer

Phase 2 adds five RPCs to `proto/ipc.proto` (tags 20–24 in both
`ClientFrame.body` and `ServerFrame.body`):

| RPC                  | Purpose                                          |
| -------------------- | ------------------------------------------------ |
| `ListCapabilities`   | Enumerate caps in scope `session` / `user` / `task:UUID`. |
| `GetCapability`      | Fetch a single cap (summary + encoded grant).    |
| `IssueCapability`    | Issue a new root cap (requires `CapabilityIssue`). |
| `AttenuateCapability`| Derive a child cap (requires `CapabilityIssue`). |
| `RevokeCapability`   | Revoke + cascade (requires ownership only).      |

`QueryAuditLogRequest` from Phase 1 was modified in 2.7 to require
`SystemMetadata` before returning rows. The OS-user session
inherits SystemMetadata from the `owner` template, so existing
callers see no behaviour change beyond an additional
`capability.checked` audit per call.

**Issuance is unbounded by design (v1); `CapabilityIssue` is an
owner-admin primitive.** `IssueCapability` mints a fresh **root** cap
carrying any grant — with no check that the issuer holds subsuming
authority — because that is how *scoped, per-resource* capabilities the
issuer does not hold are created: the credential broker mints a
`CredentialUse` per handle (`CredentialUse` is never seeded; the owner
holds `CredentialManage`), and 4.8 mints a `SandboxExec` per sandbox.
v1 safety rests on `CapabilityIssue` being seeded owner-only and on
ADR 0007 D1 (sandboxes cannot open a session), so the only holder is
the host owner = trust root. `attenuate`, by contrast, **is** bounded —
a child must be `≤` its parent. Bounding issue-authority for the
non-root principals of v2/v3 is a real delegation-model problem,
deferred — see `docs/future/0006-issuance-authority-bounding.md`.

Wire error code mapping (in `proxenos-kernel/src/dispatch.rs`):

| Engine error                           | Wire code             |
| -------------------------------------- | --------------------- |
| `NotFound`                             | `not_found`           |
| `Revoked` / `Expired`                  | `revoked`             |
| `BindingMismatch` / `GrantExceeded`    | `permission_denied`   |
| `AttenuationOverreach` / `InvalidBinding` | `bad_request`      |
| `NotAuthorized`                        | `permission_denied`   |
| `TemplateNotFound`                     | `not_found`           |
| `Storage` / `AuditWrite` / `GrantDecode` | `internal` (logged) |

The two new error codes (`permission_denied`, `revoked`) join the
six Phase 1 codes; all eight are append-only forever.

## v2 evolution and deferred items

**Policy DSL.** Declarative composition of capabilities into
higher-level policies is v2 work; the engine in v1 is the
enforcement primitive a future policy engine compiles to. The
shape of that DSL is deliberately not pinned in Phase 2.

**Signed cross-host tokens (deferred to v2.0 mesh — `docs/future/0022`).**
Cross-host capability delegation needs an Ed25519-signed *envelope*
(issuing-node id + peer audience + issuance metadata) over the grant. The grant
payload already has a stable protobuf wire form (`codec::encode_grant`), so the
v2 gap is the **signed envelope**, not basic serializability of the grant —
`Capability`'s local identity fields (`owner_user` / `issued_by_session`) are
DB-local UUIDs, meaningless cross-node, which the envelope (not the struct)
carries. Originally scoped to "Phase 7 design"; v1.0/phase-7 was repurposed to
the inference endpoint and mesh moved to v2.0 (ADR-0005), so this is tracked as
`docs/future/0022` rather than left as a "serialisable enough" aside here.

**Issue-authority bounding deferred.** `CapabilityIssue` is unbounded
in v1 (see Wire layer): a holder can mint any grant, by design, to
support scoped per-resource minting (`CredentialUse`, `SandboxExec`).
Safe in v1 because the only holder is the host owner = root and
sandboxes cannot open sessions (ADR 0007 D1). Once v2 fleet peers /
v3+ sub-agents can hold issue authority, issuance needs a real
delegation model — delegate-only-what-you-hold **plus** scoped
minting — tracked in
`docs/future/0006-issuance-authority-bounding.md`.

**Sandbox-bound binding deferred.** Capabilities are task-bound,
not sandbox-bound. A task can run across multiple sandboxes
(planner + executor sub-agents) without each sandbox needing its
own capability set — they share the task's. If Phase 4 demonstrates
that per-sandbox scoping is needed, the engine can introduce
attenuated children at sandbox-creation time without a schema
change.

**Expiry sweep deferred.** The engine checks `expires_at` on every
use, but no background task sweeps expired rows. The single-user
v1 scale doesn't need it; a periodic GC is a v2 add-on.

**`PathGlob` macOS NFD.** Phase 2 canonicalises `PathGlob` strings
at ASCII level (absolute path, no `..`, no trailing `/`). Phase 5
will add macOS NFD (HFS+/APFS Unicode normalization) when the glob
is used to gate real filesystem syscalls. The `PathGlob` type
already isolates this concern.

**Provider-shaped credential capabilities.** The Phase 2 amendment
(`docs/architecture/amendments/01-worker-tiering-and-provider-boundary.md`)
introduces per-provider trust domains and attenuable credential
scopes (model class, dollar cap, time window, allowed-callers).
Phase 3 will refine `CredentialUse` to carry that shape; the
variant is `#[non_exhaustive]` so the change is forward-compatible.

## Where to look

- **Code**: `crates/proxenos-capabilities/`,
  `crates/proxenos-kernel/src/dispatch.rs`,
  `crates/proxenos-daemon/src/main.rs`.
- **Schema**: `crates/proxenos-store/migrations/0003_capabilities.sql`.
- **Wire**: `proto/capabilities.proto`,
  `proto/ipc.proto` (tags 20–24),
  `proto/audit_events.proto` (capability.* payloads).
- **Tests**: `crates/proxenos-capabilities/tests/`,
  `crates/proxenos-daemon/tests/integration/capabilities_e2e.rs`,
  `crates/proxenos-kernel/tests/handshake.rs`.
- **PRDs**: `docs/foundation/phase-2-capability-system.md` (normative),
  `docs/architecture/amendments/01-worker-tiering-and-provider-boundary.md`
  (informs Phase 3+).
- **Per-crate README**: `crates/proxenos-capabilities/README.md`.

[bindingkind]: ../../crates/proxenos-capabilities/src/lib.rs
[capid]: ../../crates/proxenos-types/src/lib.rs
[pass]: ../../crates/proxenos-capabilities/src/pass.rs
