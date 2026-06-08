# Milestone 1.4 — `PoolManage` capability

> **Status:** **SHIPPED 2026-06-06** (PR #19 → `0060235`). Expands milestone 1.4 of [`phase-1-pool-registry.md`](phase-1-pool-registry.md). Consumes [`phase-1-design-notes.md`](phase-1-design-notes.md) (recon A comes due here) and the 1.3 as-built state ([`phase-1-milestone-1.3.md`](phase-1-milestone-1.3.md)). **Read "As-built reconciliations (1.4)" first — the body below is the original plan; where it differs, the shipped code is authoritative (note: 1.5 pre-work A flipped the template stamp back to `0.1.0`; see the dated update at the end of that section).**
> **Target executor:** Claude Code (Opus 4.8, xhigh; no max-reasoning turns — the pattern is mechanical, but read §"The Attenuable arm" carefully: it is the one step the compiler will not catch if skipped).
> **Estimated effort:** 1 day including the docs pre-work.
> **Sequencing:** Lands after 1.3 (`f7afa5f`), before 1.5 (IPC + kernel gate). Workspace version stays `0.0.4`; audit kinds stay 36 (1.4 adds no kinds).

## As-built reconciliations (1.4)

Where the implementation (PR #19) grounded or corrected this brief against the tree. The body
below is the **original plan**; where it differs, the **shipped code is authoritative**:

1. **The template stamp is `"0.0.4"`, not `"0.1.0"`.** The brief proposed `0.1.0` and a
   convention change ("the pre-1.0 minor tracks the phase number"); that conflicts with
   CLAUDE.md, which reserves the first minor `0.1.0` for the first product feature (the
   inference backend, v1.0/phase-2) and stamps templates with the then-current workspace
   version. The user kept CLAUDE.md's convention: `POOL_REGISTRY_BASELINE = "0.0.4"`, test
   `pool_manage_seeded_owner_only_at_0_0_4`. Pre-work B items 5–6 therefore **confirm** the
   "v1.0/phase-2 is the `0.1.0` marker" framing rather than striking it. **Every `0.1.0` stamp in
   the body below is superseded by `0.0.4`.**
2. **Pre-work A was already ~80% done.** Items 1–5 of the 1.3-doc consistency pass landed in
   the PR #18 review; only item 6 (the embedded `set_by_session` SQL comment) actually
   remained and shipped here.
3. **The `Attenuable` proptest needed updating too (lockstep).** Beyond the table test, the
   change requires `attenuation_proptest.rs::anchor_set()` to include `PoolManage` (CLAUDE.md:
   "proptest + table tests in lockstep").
4. **Rider 2 was already done in 1.3** — the `PoolRemovedPayload` `backend_removed`-reserved
   comment; no proto change here.
5. **The owner-count fan-out (6→7 / 5→6) is wider than "seed.rs + skip-list":** four daemon
   e2e suites + `CLAUDE.md` + `invariants.md` owner-count invariants, all updated in lockstep.

**Update — 1.5 pre-work A (2026-06-07): the template stamp is `0.1.0` again; recon #1 above is the why-record.** The phase-tracked versioning convention (the pre-1.0 minor tracks the v1.0 phase number; phase-1 close = `0.1.0`) was actually decided *before* 1.4 was briefed — but the CLAUDE.md update that should have carried it was gated out at the time, so CLAUDE.md still read the old "reserve `0.1.0` for the first product feature" convention. Recon #1 was therefore **correct against the tree it saw**: it trusted the written convention, which was the drifted artifact — not the brief. 1.5 pre-work A landed the phase-tracked convention into CLAUDE.md and flipped `POOL_REGISTRY_BASELINE` and the seed-test name back to `"0.1.0"`. So this was **not a reversal** — it is the original decision finally landing in the file that should have carried it, and the body's original `0.1.0` stamps stand again. Recon #1 stays on the record as the explanation for the brief window when the stamp read `0.0.4`.

## Scope

1. **Docs pre-work** (two passes, same commit): the 1.3 milestone-doc consistency fix-up, and the v1.0/phase-1 PRD prover-claim/versioning-hedge corrections that design-note recon A scheduled for "when 1.4 is planned."
2. **The `PoolManage` grant**: proto tag 23, the `CapabilityGrant` variant, the `"pool_manage"` discriminant, both codec arms, and the `Attenuable` reflexive arm.
3. **The seeded template**: owner role, session-bound, `introduced_in_version = "0.0.4"` via a new `POOL_REGISTRY_BASELINE` const (see as-built #1).
4. **Tests**, including the attenuation unit test that springs the silent-trap described below, plus two small riders from the 1.3 review.

**Not in 1.4:** IPC tags 70–77, `Kernel.pool_registry`, dispatch handlers, the actual `check_supplied_capability` gate (all 1.5); the `CapabilityClassProto` wire codec (1.5); test-client subcommands (1.6); any workspace version bump (1.7 closes phase-1 in `0.0.x`; `0.1.0` opens at v1.0/phase-2); **any `proxenos-prover` change** (see pre-work B — the PRD's prover tasks were verified false in recon A and are corrected here, not executed).

## Docs pre-work

### A. `phase-1-milestone-1.3.md` consistency pass

**As-built:** items 1–5 below already landed in the PR #18 review; only item 6 (the `set_by_session` comment) actually remained and shipped here. (Original plan retained for the record.) The 1.3 commit prepended an "As-built reconciliations" section but left the body's superseded instructions standing, so the doc gave two answers to four questions. Inline-edit the body to match as-built (the v1.0/phase-3 M.1 precedent: the PRD evolves; git preserves the original); the recon section stays as the why-record. Specifically:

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
5. **§"Capability grant"** seeded-template sentence: drop the "verify against the workspace version at seed time" hedge and set the stamp to `"0.0.4"` (the then-current workspace version, per CLAUDE.md's convention; `0.1.0` is reserved for v1.0/phase-2 — see as-built #1).
6. **Milestone 1.7 bullet + §"Risks and open questions"**: **confirm** the "v1.0/phase-2 is the `0.1.0` marker" framing — settle the hedge the CLAUDE.md way (phase-1 closes in `0.0.x`; `0.1.0` opens at v1.0/phase-2) — rather than striking it.

## The grant

### `proto/capabilities.proto`

Append to the `oneof variant`, matching the file's section-comment style:

```protobuf
    // ---- v1.0/phase-1 (pool registry) ----
    UnitGrant pool_manage = 23;
```

Tag 23 is the next free slot after `network_policy = 22` (verify against the live file). Append-only as everywhere. If any doc pins 22 as the highest/latest grant tag (`git grep -n '= 22' CLAUDE.md docs/`), update the prose; the invariants bullet that names `network_policy = 22` in the append-only rule needs no change unless it claims 22 is last.

### `grant.rs` variant

Add to `CapabilityGrant`, placed after the v1.0/phase-3 `NetworkPolicy` variant with a section comment matching the enum's style:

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
/// (`PoolManage`, v1.0/phase-1). Stamped `"0.0.4"` — the then-current
/// workspace version when the template was defined — per CLAUDE.md's
/// versioning convention ("future templates take the then-current
/// version"). Deliberately NOT `"0.1.0"`: that minor is reserved for the
/// first real product feature (the inference backend, v1.0/phase-2), so
/// phase-1 infrastructure stays in the `0.0.x` line.
const POOL_REGISTRY_BASELINE: &str = "0.0.4";
```

2. New entry in `owner_templates()`, after the `SandboxLifecycle` entry, with a section comment in the existing style:

```rust
        // v1.0/phase-1 (workspace 0.0.4): owner gains the pool-registry
        // management surface. Reads are PoolManage-gated too (global
        // infrastructure; no owner scoping) — see the v1.0/phase-1 PRD.
        template(
            "owner",
            CapabilityGrant::PoolManage,
            BindingKind::SessionBound,
            "owner.pool_manage.session.",
            POOL_REGISTRY_BASELINE,
        ),
```

Owner only — `operator` deliberately does not get it (pool management is infrastructure administration; the operator role's template set stays SystemMetadata + TaskManage). The seeder's content-equality idempotency means no migration and no special handling for existing databases: next daemon startup inserts the one new row; older daemons skip it.

3. Update the seed.rs **module doc**: its "introduced_in_version — the workspace version at which the template was first defined in code" sentence predates the versioning convention and now misdescribes the stamp. Reword to "the version era the template belongs to (for pre-1.0 phase work, the then-current workspace version per the versioning convention in CLAUDE.md)."

4. **The skip-list tripwire** (this WILL fail until handled): `pre_versioned_templates_carry_baseline_version` asserts every template outside an explicit skip-list carries `PRE_VERSIONED_BASELINE`. Add `CapabilityGrant::PoolManage` to that test's `matches!` skip filter. This test failing first is expected and is the mechanism that forces a conscious version stamp — do not "fix" it by stamping the template `0.0.1`.

## Riders (from the 1.3 review; small, clearly out-of-band for a capability milestone)

1. **Serving-variant discriminator test at the registry level** (`crates/proxenos-pools/tests/registry.rs`): upsert `(backend, "m", None)` and `(backend, "m", Some("draft"))`; assert two distinct `PoolId`s and both present in `list_routable_pools`. The discriminator is currently proven only by the raw-SQL sentinel test; this pins it through the real write path.
2. **`backend_removed` reason comment** in `proto/audit_events.proto`: the `PoolRemovedPayload` comment reads as if the cascade emits per-pool events; as-built, `remove_backend` emits one `backend.removed` and the `backend_removed` reason string is registered-but-reserved. Comment-only change: mark the reason "reserved (the cascade is summarized by `backend.removed.pools_removed`; no per-pool emission as-built)."

## Testing strategy

- **Attenuation** (the trap-springer): `PoolManage.is_at_most_as_permissive_as(PoolManage)` is true; against a different unit grant (`CredentialManage`) and a scoped grant (`SandboxLifecycle` vs `SandboxExec` style) it is false in both directions. Mirror the existing unit-grant attenuation tests.
- **Codec round-trip**: `encode_grant`/`decode_grant` round-trips `PoolManage`; `grant_kind_str` returns `"pool_manage"`.
- **Seed**: a `pool_manage_seeded_owner_only_at_0_0_4` test mirroring `sandbox_lifecycle_seeded_owner_only_at_0_0_3` exactly — len 1, role `owner`, `SessionBound`, `POOL_REGISTRY_BASELINE`, label prefix `owner.pool_manage.session.`. Plus the skip-list update above; check for and update any template-count assertions.
- **Riders**: the serving-variant test per above.
- No IPC, dispatch, or kernel tests — there is nothing to gate until 1.5.

## Acceptance criteria

1. Docs pre-work A and B landed: the 1.3 doc gives one answer per question; the PRD's prover claims, seeded-template hedge, and `0.1.0`-placement hedges are corrected.
2. `pool_manage = 23` in the proto; `CapabilityGrant::PoolManage` with doc comment; `"pool_manage"` discriminant; both codec arms; the `Attenuable` reflexive arm — and **no wildcard widened anywhere** to absorb the variant.
3. The wildcard audit ran (`_ =>` over `CapabilityGrant` in capabilities/kernel/test-client) and any silent-absorption sites got a deliberate, noted decision.
4. `POOL_REGISTRY_BASELINE = "0.0.4"` const with the convention rationale; owner-only session-bound template seeded; seed.rs module doc reworded; the skip-list test updated (not version-downgraded).
5. Attenuation, codec, and seed tests green, including the two riders.
6. **Zero changes under `crates/proxenos-prover/`** — an explicit criterion, since the original PRD instructed otherwise.
7. Standard gate green (`fmt`, `clippy --workspace --all-targets -D warnings`, `test --workspace`, `doc -D warnings`); workspace version `0.0.4`; audit kinds 36.

## Stop-and-ask conditions

- Tag 23 is occupied in the live `proto/capabilities.proto` (something landed since this brief).
- Any seeding-path or engine validation compares `introduced_in_version` against the current workspace version (none is known; the stamp is `"0.0.4"` = the workspace version, so there is no ordering concern — see as-built #1).
- The wildcard audit finds a `CapabilityGrant` match in the kernel whose silent absorption of `PoolManage` would change 1.5's gating semantics — surface it rather than picking an arm unilaterally.
