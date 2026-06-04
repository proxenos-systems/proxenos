# Phase 2 — Capability system (shipped)

> **Status:** Shipped. Close commit: `fce954b` (milestone 2.9, doc pass + Phase 2 close-out).
> **Source of truth:** `docs/foundation/phase-2-capability-system.md` in the code repo (46k).
> **Companion:** `docs/architecture/amendments/01-worker-tiering-and-provider-boundary.md` (orchestration-layer addendum, 20k).
> **Crate introduced:** `proxenos-capabilities` (4,675 LOC, 8 source files, 5 test suites).
> *Metrics note: LOC / file / test counts in this summary are a snapshot at the close commit — not maintained (later cross-cutting work, e.g. `v1.0/phase-3` adding `policy.rs`, grows these crates). `tokei` + `git log` are authoritative.*

## What ships

The capability engine: every consequential operation in the daemon is mediated by an unforgeable, attenuable, audit-attributed capability. This is the architectural keystone of the entire system and the basis for [Principle 16 (Amendment 05)](../architecture/amendments/05-capability-framework-as-foundation.md).

**Concrete capabilities at close:**

- `CapabilityEngine` trait with operations: `issue`, `issue_from_template`, `attenuate`, `revoke`, `check`, `list_for_session`, `list_for_task`, `list_for_user`, `instantiate_session_capabilities`, `revoke_session_capabilities`.
- `Capability` record with binding (one of `task`, `session`, or `user`), `parent_id` for revocation cascade, `grant: CapabilityGrant`, `authorizing_session`, `expires_at`, `revoked_at`, `revoke_reason`, `label`.
- `CapabilityGrant` enum with variants for **all nine planned phases**, declared up front so the protobuf encoding is stable from Phase 2. `#[non_exhaustive]`; tag numbers in `proto/capabilities.proto` are append-only forever.
- `Attenuable` lattice: every grant kind has a `is_at_most_as_permissive_as` rule; proptest verifies reflexivity, transitivity, and antisymmetry per kind. Cross-variant pairs are never comparable.
- `CapabilityCheckPass` — the structural defense token. Fields are `pub(crate)`; the only constructor is in `CapabilityEngineImpl::check`. A `compile_fail` doctest with E0451 catches external construction attempts at compile time.
- `CapabilityTemplate` — role-bound parameter-free grants that the engine instantiates into concrete capabilities at session-open and task-create. Templates are append-only across daemon versions; the seeder is idempotent.
- 5 audit kinds: `capability.{issued, attenuated, revoked, checked, denied}`. The `capability.denied` reason strings (`not_found`, `revoked`, `expired`, `binding_mismatch`, `grant_exceeded`, `not_held`) are append-only.

## Normative invariants that landed

- **`CapabilityCheckPass` has no public constructor.** Reviewers must reject any PR that adds `pub fn new`, `From`, or `Default`. The compile_fail doctest is the canonical defense.
- **`CapabilityGrant` proto encoding is stable from Phase 2.** Tag numbers in `oneof variant` (`proto/capabilities.proto`) are append-only forever; later phases extend the enum but never renumber.
- **`grant_kind_str` and `binding_kind_str` discriminants are append-only** — they appear in row data and in audit payload BLOBs.
- **Capability templates are append-only across daemon versions.** The seeder inserts only when no row matches `(role_id, grant_kind, binding_kind, encoded grant_payload)`; never updates or deletes.
- **The `Attenuable` partial order is canonical.** Proptest at 1024 cases default (10K via `PROPTEST_CASES` env var); table-driven unit tests in lockstep.

## Divergences from the original PRD

The PRD shipped as written. One notable refinement during implementation: an orchestration-layer amendment (`docs/architecture/amendments/01-worker-tiering-and-provider-boundary.md`) was added between milestone 2.2 and 2.3 to inform Phase 3+ design — specifically about `#[non_exhaustive]` on `CredentialOperation`, broker dependency wiring even when unused, and content-based adapter dispatching. The amendment is not binding on Phase 2 but informed the credential broker's API surface.

## What this enables downstream

- **Credentials (Phase 3):** every Broker method takes a `CapabilityCheckPass`. `use_handle` re-validates the underlying capability on every call via `engine.check` — catches post-issuance revocation.
- **Sandboxes (Phase 4):** `SandboxLifecycle` capability gates `create`; `SandboxExec { sandbox_patterns }` gates `exec_in`; the engine is consulted at every step.
- **v1.0 inference routing (forthcoming):** the planned `LlmInference { providers, model_classes, max_cost_cents_per_window }` grant gates the routing engine.
- **v2.0 fleet (forthcoming):** capabilities scope to fleet membership; revoking a node from the fleet cascades capability revocation across the mesh.
- **v3+ agent tasks (deferred):** the planner-attenuates-then-delegates pattern is structurally enforced by the lattice.

## Testing

- `attenuation_proptest.rs` — proptest at 1024 cases default, exercising the full lattice per grant kind.
- `attenuation_table.rs` — deterministic table-driven cases for the same code path.
- `engine.rs` — engine integration tests (issue, attenuate, revoke, check happy paths and failure modes).
- `store.rs` — store integration tests.
- `seed.rs` — template seeder integration tests.

## What's *not* in Phase 2

- The capability templates for Phase 3+ grants (added in their respective phases).
- The policy DSL — declarative composition of capabilities into higher-level policies; v2 work.
- Signed capability tokens for cross-host A2A delegation — v3+ work.
