# Milestone 1.4 — `PoolManage` capability

> **Status:** Ready for implementation. Expands milestone 1.4 of [`phase-1-pool-registry.md`](phase-1-pool-registry.md). Consumes [`phase-1-design-notes.md`](phase-1-design-notes.md) (recon A comes due here) and the 1.3 as-built state ([`phase-1-milestone-1.3.md`](phase-1-milestone-1.3.md)).
> **Target executor:** Claude Code (Opus 4.8, xhigh; no max-reasoning turns — the pattern is mechanical, but read §"The Attenuable arm" carefully: it is the one step the compiler will not catch if skipped).
> **Estimated effort:** 1 day including the docs pre-work.
> **Sequencing:** Lands after 1.3 (`f7afa5f`), before 1.5 (IPC + kernel gate). Workspace version stays `0.0.4`; audit kinds stay 36 (1.4 adds no kinds).

## Scope

1. **Docs pre-work** (two passes, same commit): the 1.3 milestone-doc consistency fix-up, and the phase-1 PRD prover-claim/versioning-hedge corrections that design-note recon A scheduled for "when 1.4 is planned."
2. **The `PoolManage` grant**: proto tag 23, the `CapabilityGrant` variant, the `"pool_manage"` discriminant, both codec arms, and the `Attenuable` reflexive arm.
3. **The seeded template**: owner role, session-bound, `introduced_in_version = "0.1.0"` via a new `POOL_REGISTRY_BASELINE` const.
4. **Tests**, including the attenuation unit test that springs the silent-trap described below, plus two small riders from the 1.3 review.

**Not in 1.4:** IPC tags 70–77, `Kernel.pool_registry`, dispatch handlers, the actual `check_supplied_capability` gate (all 1.5); the `CapabilityClassProto` wire codec (1.5); test-client subcommands (1.6); the `0.1.0` workspace bump (1.7, phase close); **any `proxenos-prover` change** (see pre-work B — the PRD's prover tasks were verified false in recon A and are corrected here, not executed).

## Docs pre-work

### A. `phase-1-milestone-1.3.md` consistency pass

The 1.3 commit prepended an "As-built reconciliations" section but left the body's superseded instructions standing, so the doc currently gives two answers to four questions. Inline-edit the body to match as-built (the phase-3 M.1 precedent: the PRD evolves; git preserves the original); the recon section stays as the why-record. Specifically:

1. §"`SqlitePoolRegistry` impl notes" → "Transaction discipline" bullet says audit `append` happens **inside** the row transaction. Recon 1 shipped after-commit (`AuditLog::append` takes its own connection). Rewrite the bullet to the as-built behavior, including the accepted post-commit window and the `PoolError::Audit` consequence (row persists even when the audit append errors).
2. Same section → "Column-list consts" bullet (`BACKEND_COLUMNS` / `POOL_COLUMNS`). As-built reads `SELECT descriptor_blob` only; no consts exist. Strike the bullet, noting blob-only reads.
3. Same section → the struct sketch shows `{ pool: SqlitePool, audit }`. As-built is the two-layer split: `SqlitePoolRegistry { store: PoolStore, audit }` over `store.rs`. Update the sketch.
4. §"Testing strategy" final bullet and acceptance criterion #6 still say the `CapabilityClass` ↔ `CapabilityClassProto` codec ships in 1.3. Recon 4 deferred the proto codec to 1.5; the **string discriminants** shipped. Rewrite both to match.
5. §"Open questions" still lists audit-in-transaction-vs-after-commit. Resolved by recon 1; strike it (the other two open items stand).
6. The embedded migration SQL's `set_by_session` comment is the short pre-ship version; the shipped `0004` carries the longer "reserved; NULL in v1.3; the audit event is the canonical actor record" rationale. Align the embedded copy with the shipped file.

### B. `phase-1-pool-registry.md` corrections (recon A due + versioning-convention cleanup)

Design-note recon A verified the PRD's prover claims false: `proxenos-prover/tests/lattice_differential.rs` models only the `HostPattern` lattice, not `CapabilityGrant` variants. Correct the PRD now, since 1.4 is the milestone those claims attach to:

1. **Goal #8** ("the `proxenos-prover` grant model updated to include `PoolManage`…") → replace with: no prover change is needed for a unit grant; the guards are the explicit `Attenuable` arm plus its unit test (see the nuance below — do NOT claim "the compiler catches a missing arm," because for `Attenuable` specifically it does not).
2. **Milestone 1.4 task list** → replace the "Add `PoolManage` to `proxenos-prover`'s grant enumeration…" bullet with this brief's task list.
3. **Acceptance criterion #3** → strike "the prover differential test passes with `PoolManage` in its enumeration."
4. **§"Normative invariants"** → remove "`PoolManage` is in the prover's grant enumeration…" and replace with the accurate guard: *every `CapabilityGrant` variant has an explicit same-variant `Attenuable` arm; the trailing `_ => false` exists only for cross-variant pairs and must never absorb a same-variant comparison; each unit grant's reflexive arm is pinned by a unit test.*
5. **§"Capability grant"** seeded-template sentence: drop the "verify against the workspace version at seed time" hedge — under the versioning convention (minor tracks the v1.0 phase; bump at phase close), the stamp is `"0.1.0"` regardless of the workspace sitting at `0.0.4` during development.
6. **Milestone 1.7 bullet + §"Risks and open questions"**: the "phase-2 may be the more natural `0.1.0` marker" hedge is settled by the same convention (phase-1 close = `0.1.0`). Strike both instances.

## The grant

### `proto/capabilities.proto`

Append to the `oneof variant`, matching the file's section-comment style:

```protobuf
    // ---- v1.0/phase-1 (pool registry) ----
    UnitGrant pool_manage = 23;
```

Tag 23 is the next free slot after `network_policy = 22` (verify against the live file). Append-only as everywhere. If any doc pins 22 as the highest/latest grant tag (`git grep -n '= 22' CLAUDE.md docs/`), update the prose; the invariants bullet that names `network_policy = 22` in the append-only rule needs no change unless it claims 22 is last.

### `grant.rs` variant

Add to `CapabilityGrant`, placed after the phase-3 `NetworkPolicy` variant with a section comment matching the enum's style:

```rust
    /// Authority over the pool-registry management surface: register and
    /// remove backend instances, enable/disable pools, edit the model-keyed
    /// capability-class overrides — and read the registry over IPC. The pool
    /// registry is global system infrastructure with no per-user scoping, so
    /// reads are gated here too (design-note decision 4), unlike the
    /// owner-scoped sandbox/credential list paths.
    PoolManage,
```

### Codec arms

Three matches reference every variant, all verified wildcard-free, so the compiler enumerates them the moment the variant lands:

- `codec.rs::grant_kind_str` → add `PoolManage => "pool_manage"`. The discriminant string is **append-only** (it persists in `capabilities.grant_kind`).
- `codec.rs::grant_to_proto` → add the encode arm mapping to the new oneof field (`UnitGrant {}` payload, the `CapabilityIssue`/`CredentialManage` shape).
- `codec.rs::proto_to_grant` → add `V::PoolManage(_) => CapabilityGrant::PoolManage`.

Fix every compile error the new variant raises with an **explicit arm** — never by widening a wildcard. After the build is green, run `git grep -n '_ =>' crates/proxenos-capabilities crates/proxenos-kernel crates/proxenos-test-client` and inspect any match over `CapabilityGrant`: a wildcard there silently absorbs the new variant instead of erroring, so each such site needs a deliberate decision (usually "generic behavior is correct"; write it down if not). The known one is `Attenuable` — next section.

### The Attenuable arm — the one silent trap in this milestone

`Attenuable for CapabilityGrant` ends with `_ => false` ("cross-variant pairs are never comparable"). That wildcard means **adding `PoolManage` without its reflexive arm compiles cleanly** — and then `(PoolManage, PoolManage)` falls through to `false`, so every capability check, template instantiation, and attenuation involving `PoolManage` fails closed. Nothing in 1.4 exercises that path except the unit test below; without it, the bug ships silent and 1.5's RPCs all return `permission_denied` with the capability correctly held.

Add, in the match's phase-ordered position with a section comment:

```rust
            // ---- v1.0/phase-1 (pool registry) ----
            (PoolManage, PoolManage) => true,
```

This is also why pre-work B item 1 matters: the design-note recon's casual "the exhaustiveness compile-check is the safety net" is true for `grant_kind_str` and the codec but **false for `Attenuable`**. The corrected PRD text must say so, and the unit test below is the actual net.

### Seeded template (`seed.rs`)

1. New baseline const, after `SANDBOX_BASELINE`:

```rust
/// Workspace version that introduces the pool-registry template
/// (v1.0/phase-1 close). The owner role gains `PoolManage` here.
/// Stamped "0.1.0" — not the in-development workspace version (0.0.4) —
/// per the versioning convention: the pre-1.0 minor tracks the v1.0
/// phase number and bumps at phase close, so phase-1 work is 0.1.0-era
/// regardless of when during the phase it lands.
const POOL_REGISTRY_BASELINE: &str = "0.1.0";
```

2. New entry in `owner_templates()`, after the `SandboxLifecycle` entry, with a section comment in the existing style:

```rust
        // v1.0/phase-1 (workspace 0.1.0 at phase close): owner gains the
        // pool-registry management surface. Reads are PoolManage-gated too
        // (global infrastructure; no owner scoping) — see the phase-1 PRD.
        template(
            "owner",
            CapabilityGrant::PoolManage,
            BindingKind::SessionBound,
            "owner.pool_manage.session.",
            POOL_REGISTRY_BASELINE,
        ),
```

Owner only — `operator` deliberately does not get it (pool management is infrastructure administration; the operator role's template set stays SystemMetadata + TaskManage). The seeder's content-equality idempotency means no migration and no special handling for existing databases: next daemon startup inserts the one new row; older daemons skip it.

3. Update the seed.rs **module doc**: its "introduced_in_version — the workspace version at which the template was first defined in code" sentence predates the versioning convention and now misdescribes the stamp. Reword to "the version era the template belongs to (for pre-1.0 phase work, the phase's close version per the versioning convention in CLAUDE.md)."

4. **The skip-list tripwire** (this WILL fail until handled): `pre_versioned_templates_carry_baseline_version` asserts every template outside an explicit skip-list carries `PRE_VERSIONED_BASELINE`. Add `CapabilityGrant::PoolManage` to that test's `matches!` skip filter. This test failing first is expected and is the mechanism that forces a conscious version stamp — do not "fix" it by stamping the template `0.0.1`.

## Riders (from the 1.3 review; small, clearly out-of-band for a capability milestone)

1. **Serving-variant discriminator test at the registry level** (`crates/proxenos-pools/tests/registry.rs`): upsert `(backend, "m", None)` and `(backend, "m", Some("draft"))`; assert two distinct `PoolId`s and both present in `list_routable_pools`. The discriminator is currently proven only by the raw-SQL sentinel test; this pins it through the real write path.
2. **`backend_removed` reason comment** in `proto/audit_events.proto`: the `PoolRemovedPayload` comment reads as if the cascade emits per-pool events; as-built, `remove_backend` emits one `backend.removed` and the `backend_removed` reason string is registered-but-reserved. Comment-only change: mark the reason "reserved (the cascade is summarized by `backend.removed.pools_removed`; no per-pool emission as-built)."

## Testing strategy

- **Attenuation** (the trap-springer): `PoolManage.is_at_most_as_permissive_as(PoolManage)` is true; against a different unit grant (`CredentialManage`) and a scoped grant (`SandboxLifecycle` vs `SandboxExec` style) it is false in both directions. Mirror the existing unit-grant attenuation tests.
- **Codec round-trip**: `encode_grant`/`decode_grant` round-trips `PoolManage`; `grant_kind_str` returns `"pool_manage"`.
- **Seed**: a `pool_manage_seeded_owner_only_at_0_1_0` test mirroring `sandbox_lifecycle_seeded_owner_only_at_0_0_3` exactly — len 1, role `owner`, `SessionBound`, `POOL_REGISTRY_BASELINE`, label prefix `owner.pool_manage.session.`. Plus the skip-list update above; check for and update any template-count assertions.
- **Riders**: the serving-variant test per above.
- No IPC, dispatch, or kernel tests — there is nothing to gate until 1.5.

## Acceptance criteria

1. Docs pre-work A and B landed: the 1.3 doc gives one answer per question; the PRD's prover claims, seeded-template hedge, and `0.1.0`-placement hedges are corrected.
2. `pool_manage = 23` in the proto; `CapabilityGrant::PoolManage` with doc comment; `"pool_manage"` discriminant; both codec arms; the `Attenuable` reflexive arm — and **no wildcard widened anywhere** to absorb the variant.
3. The wildcard audit ran (`_ =>` over `CapabilityGrant` in capabilities/kernel/test-client) and any silent-absorption sites got a deliberate, noted decision.
4. `POOL_REGISTRY_BASELINE = "0.1.0"` const with the convention rationale; owner-only session-bound template seeded; seed.rs module doc reworded; the skip-list test updated (not version-downgraded).
5. Attenuation, codec, and seed tests green, including the two riders.
6. **Zero changes under `crates/proxenos-prover/`** — an explicit criterion, since the original PRD instructed otherwise.
7. Standard gate green (`fmt`, `clippy --workspace --all-targets -D warnings`, `test --workspace`, `doc -D warnings`); workspace version `0.0.4`; audit kinds 36.

## Stop-and-ask conditions

- Tag 23 is occupied in the live `proto/capabilities.proto` (something landed since this brief).
- Any seeding-path or engine validation compares `introduced_in_version` against the current workspace version (none is known; if found, the `"0.1.0"` > `"0.0.4"` stamp needs a decision before proceeding).
- The wildcard audit finds a `CapabilityGrant` match in the kernel whose silent absorption of `PoolManage` would change 1.5's gating semantics — surface it rather than picking an arm unilaterally.
