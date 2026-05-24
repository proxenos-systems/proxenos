# `proxenos-capabilities`

The Proxenos capability engine. Stores capabilities and templates,
enforces the attenuation lattice, and audits every lifecycle event
through `proxenos-audit`. From Phase 2 onward, every consequential
operation in the daemon goes through `CapabilityEngine::check`
before it runs.

## What a capability is

An unforgeable, attenuable grant of authority — the right to perform
a specific operation on a specific resource. Concretely:

- **Unforgeable**: stored in SQLite (migration 0003), referenced by
  opaque [`CapabilityId`][cap-id] UUIDs. A forged ID that does not
  exist returns `NotFound` deterministically; the engine never trusts
  caller-supplied bytes beyond the ID.
- **Attenuable**: a child capability may authorize a strict subset
  of its parent's operations, never more. The lattice is defined by
  [`Attenuable::is_at_most_as_permissive_as`][attenuable] and is
  proptest-verified per grant kind.
- **Bound**: each capability is bound to a session, a task, or a
  user (mutually exclusive between session and task at the database
  layer via a `CHECK` constraint).
- **Revocable**: revocation cascades through the `parent_id` chain
  in a single transaction; descendants of a revoked root are
  marked revoked atomically.
- **Audited**: every lifecycle operation emits a typed audit
  payload — `capability.issued`, `capability.attenuated`,
  `capability.revoked`, `capability.checked`, `capability.denied` —
  appended to the hash-chained audit log.

## Engine surface

```rust
#[async_trait]
pub trait CapabilityEngine: Send + Sync {
    async fn issue(grant, binding, owner, issued_by, expires_at, label) -> Capability;
    async fn issue_from_template(template_id, binding, owner, issued_by) -> Capability;
    async fn attenuate(parent_id, child_grant, binding, issued_by, expires_at, label) -> Capability;
    async fn revoke(id, reason, actor_session) -> u32;            // returns cascade count
    async fn check(id, required, context) -> CapabilityCheckPass;
    async fn get(id) -> Option<Capability>;
    async fn list_for_session(session) -> Vec<Capability>;
    async fn list_for_task(task) -> Vec<Capability>;
    async fn list_for_user(user) -> Vec<Capability>;
    async fn instantiate_session_capabilities(roles, owner, session) -> Vec<CapabilityId>;
    async fn revoke_session_capabilities(session, reason) -> u32;
}
```

The default implementation [`CapabilityEngineImpl`][engine-impl]
composes a [`CapabilityStore`][store] (sqlx wrapper over the shared
`Store::pool()`) with an `Arc<dyn AuditLog>`. It is held by
`proxenos-kernel`'s `Kernel` struct from milestone 2.6 onward;
`proxenos-daemon`'s `main` constructs and seeds it during boot.

## Templates and seeding

Templates are role-bound, parameter-free descriptions that the engine
instantiates into concrete capabilities at session/task creation
time. Phase 2 ships seven templates (see [`seed::default_templates`][seed]):

| Role         | Templates                                                   |
| ------------ | ----------------------------------------------------------- |
| `owner`      | `SystemMetadata`×{session, task}, `CapabilityIssue`, `TaskManage` |
| `operator`   | `SystemMetadata`, `TaskManage`                              |
| `observer`   | `SystemMetadata`                                            |
| `agent_admin`| (reserved for the hierarchical-orchestration follow-on)     |

Seeding is idempotent: the engine matches on `(role_id, grant_kind,
binding_kind, encoded grant payload)`. A future-phase template row
already present in the database is left untouched. A second call on
the same database is a no-op.

## The structural defense: `CapabilityCheckPass`

`CapabilityEngine::check` returns a [`CapabilityCheckPass`][pass]
opaque token. The fields are `pub(crate)`; **there is no public
constructor**. Downstream syscall handlers accept the token by value,
which makes "forgetting to check" structurally impossible — calling
the handler requires a token, and obtaining a token requires a
successful engine check.

A `compile_fail` doctest on `CapabilityCheckPass` enforces this at
compile time: an external `CapabilityCheckPass { … }` struct literal
must fail to compile (E0451: field is private). The test catches
the most common regression.

> **Reviewer warning**: do not add a public constructor (`pub fn new`),
> a `From<…>` impl, or `#[derive(Default)]` to `CapabilityCheckPass`.
> Doing so breaks the only guarantee the type provides. The
> `compile_fail` doctest will detect a regression; reviewers should
> still flag any PR that adds such an impl directly.

## Lattice: `Attenuable`

The full match arm in `Attenuable for CapabilityGrant` is the
canonical statement of the partial order. Each variant has its own
narrowing rule (subset of `credential_ids`, paths under a
`/foo/**` glob, namespace prefix with the `/` boundary check, etc.).
Cross-variant pairs are never comparable; all helpers are property-
tested with 1024 cases per kind on PR runs (and `PROPTEST_CASES=10000`
on the planned nightly lane).

The proto encoding for `CapabilityGrant` (see
`proto/capabilities.proto`) is **stable from Phase 2 onward**: tag
numbers in the `oneof variant` are append-only, never renumbered.
Likewise the discriminant strings (`grant_kind_str`,
`binding_kind_str`) are append-only — they appear in row data and
audit payloads.

## Specs

- `docs/foundation/phase-2-capability-system.md` — normative PRD.
- `docs/architecture/amendments/01-worker-tiering-and-provider-boundary.md`
  — orchestration-layer amendment that informs Phase 3+ work; not
  binding on Phase 2.
- `docs/architecture/capabilities.md` — cross-crate architecture
  deep-dive.
- `proto/capabilities.proto`, `proto/audit_events.proto`,
  `proto/ipc.proto` — wire schemas.

[cap-id]: ../proxenos-types/src/lib.rs
[attenuable]: src/grant.rs
[engine-impl]: src/engine.rs
[store]: src/store.rs
[seed]: src/seed.rs
[pass]: src/pass.rs
