# Architecture Amendment 05 — Capability framework as Principle 16

> **Status:** Accepted
> **Date:** 2026-05-20
> **Amends:** [architecture/principles.md](../principles.md) — adds Principle 16; updates Principle 3 framing; updates Principle 7 framing.
> **Related:** [decisions/0006-platform-with-sandboxed-harnesses.md](../../decisions/0006-platform-with-sandboxed-harnesses.md)

The capability system implemented in `solenoid-capabilities` is the architectural keystone of the v1.0 platform. The prior principles document mentioned "capability-based security with attenuation" as Principle 3 — accurate but insufficient. Capabilities aren't a property the system respects; they are the mediation layer the system is built on. This amendment lifts the capability framework to a load-bearing Principle 16 and updates Principle 3 and Principle 7 framings to reflect the broader role capabilities play.

## Principle 16 — Capabilities mediate every consequential operation

Every consequential operation in the Solenoid daemon — credential enrollment, credential use, sandbox creation, sandbox execution, inference routing (v1.0), fleet membership (v2.0), agent task execution (v3+) — is mediated by an unforgeable, attenuable, audit-attributed capability.

The mechanism:

1. **Capabilities are unforgeable.** They are SQLite rows referenced by opaque `CapabilityId`. An agent or external caller holds capability IDs that are meaningful only because the engine agrees to honor them. A forged ID returns `NotFound` deterministically.
2. **Capabilities are attenuable.** A capability can be narrowed to produce a child capability that is strictly less powerful. A planning agent that holds "read any file in `~/projects/foo/`" can attenuate to "read `~/projects/foo/src/main.rs` only" before delegating to an executor. Attenuation is one-directional, enforced by the `Attenuable` lattice with proptest verification per grant kind.
3. **Capabilities are checked on every use.** Every operation that touches a capability dispatches through `CapabilityEngine::check(capability_id, required_grant, context)`. There is no cache, no shortcut, no path that bypasses the check. The check produces a `CapabilityCheckPass` token returned to the caller; downstream operations accept the token by value rather than re-checking.
4. **`CapabilityCheckPass` is structurally inforgeable.** The struct's fields are `pub(crate)`. The only constructor lives inside `CapabilityEngineImpl::check`. A `compile_fail` doctest on the type catches external construction attempts at compile time with E0451. Reviewers must reject any PR that adds a public constructor, a `From` impl, or `#[derive(Default)]` on this type. This makes "forgetting to check" structurally impossible — operations that consume a `CapabilityCheckPass` *must* have obtained one through the engine.
5. **Capabilities are bound to principals.** A capability is bound to exactly one of: a session (for direct human operations), a task (for operations performed on the task's behalf, inherited by sandboxes executing that task), or a user (rare; for persistent grants). The engine verifies the binding before granting and audits the check.
6. **Capabilities are revocable.** A session or human user can revoke any capability they issued. Revocation is immediate — the next check fails with `Revoked`. Revocation cascades to descendants via `parent_id` (recursive-CTE in the store).
7. **Capabilities are derivable from roles.** Roles carry `CapabilityTemplate` entries. When a session opens, the engine instantiates the session-bound templates relevant to the session's role bindings. Templates are append-only across daemon versions; the seeder is idempotent.
8. **Every capability lifecycle event is audited.** Issuance, attenuation, revocation, check (success), check (denial). The audit entries carry full identity attribution and are linked in the hash-chained audit log.

## Why this principle exists

The threat model presumes that harnesses, agent code, and external integrations will be periodically exposed to injection, compromise, or misbehavior. Ambient authority — the Unix model where any code running as the user can do anything the user can do — is incompatible with the threat model.

Capability-based security in the seL4/Fuchsia tradition fixes this: every operation's authorization is bound to a specific, unforgeable, inspectable grant. The check is as close to the operation as possible. The audit log records not just "operation X was performed" but "operation X was performed using capability Y, which was issued from template Z at timestamp T by session S for task U executing in sandbox V."

This matters more, not less, as the platform extends. In v1.0, capabilities gate credential use and sandbox lifecycle. In v2.0, capabilities scope to fleet membership and cross-machine peer authority. In v3+ agent-task work, capabilities are the primitive that makes hierarchical orchestration safe — a planner agent attenuates its capability to a strict subset and passes that subset to an executor agent in a different sandbox, and the kernel mediates the handoff while the engine enforces the narrowing.

## Updates to existing principles

**Principle 3 (Capability-based security with attenuation) is subsumed by Principle 16.** Principle 3's text remains in `principles.md` as a brief summary; readers seeking the full mechanism are pointed to Principle 16 and this amendment. The summary stays because the principle order is load-bearing for narrative; the detail lives here.

**Principle 7 (Containment is the defense for agent-generated code) is reframed for v1.0.** The original text scoped containment to "agent-written scripts." In v1.0, the same containment infrastructure (libcontainer on Linux, AVF on macOS) hosts *agentic harnesses themselves*, not agent-written code. The threat model is different — known third-party binaries with a documented capability boundary, rather than text the model produced — but the defense mechanism is identical. Principle 7's commitment becomes: *containment is the defense for any code the daemon doesn't fully trust, whether it's an agentic harness configured by the user, agent-written scripts in a future task layer, or arbitrary tool processes.* The sandbox's security properties (no ambient network, no ambient filesystem outside the project directory, no environment-variable leakage, capability-checked daemon socket access) apply uniformly.

## Cross-references

- `solenoid-capabilities` crate (~4,675 LOC, 8 source files, 5 test suites including proptest at 1024 cases default)
- `crates/solenoid-capabilities/src/pass.rs` — `CapabilityCheckPass` definition with `compile_fail` doctest
- `crates/solenoid-capabilities/src/grant.rs` — `CapabilityGrant` enum with variants for all 9 planned phases; `#[non_exhaustive]`
- `crates/solenoid-capabilities/src/engine.rs::check` — the single authoritative check path
- `crates/solenoid-capabilities/tests/attenuation_proptest.rs` — lattice property tests
- `proto/capabilities.proto` — wire encoding, append-only tag numbers
