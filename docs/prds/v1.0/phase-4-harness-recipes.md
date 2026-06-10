# PRD: v1.0/phase-4 — Harness recipes

> **Status:** **SHIPPED `0.4.0`** (milestones 4.1–4.7). As-built deep-dive: [`docs/architecture/harness-recipes.md`](../../architecture/harness-recipes.md) (incl. the validated operator runbook); empirical foundation: [`phase-4-design-notes.md`](phase-4-design-notes.md). The validation outcome is recorded in §"The Claude Code empirical risk" below; integration deviations live in the commit bodies (the 4.7 AVF + youki halves each carry a numbered fix list).
> **Priority:** v1.0 — the integration phase. It ties together sandboxing (foundation), credentials (foundation), network policy (phase-3), and the guest images into a one-call "launch a harness," and it closes phase-3's last open item. It is the gate for phase-6 (routing depends on 1, 2, 4, 5).
> **Target executor:** Claude Code (Opus 4.8, xhigh; bump to max for milestone 4.3, the recipe→create resolution + capability-minting).
> **Sequencing:** After phase-1 (`0.1.0`) and phase-2 (`0.2.0`); depends on phase-3 (network policy, substantially complete). Closes phase-3's tag-60 stub, which **reconciles the `0.3.0` version marker** (the catch-up the versioning convention anticipated), then phase-4 close bumps to **`0.4.0`**. Empirical foundation: [`phase-4-design-notes.md`](phase-4-design-notes.md) (the recipe schema, the recipe→create mapping, the Claude Code default, the four locked decisions).
> **Estimated effort:** 2–2.5 weeks.

## Phase summary

This phase ships the `HarnessRecipe` — the declarative spec for launching an agentic harness in a sandbox — plus the server-side `recipe_launch` that resolves a recipe into the existing `SandboxCreateRequest`, minting the capabilities it declares. A recipe bundles what foundation/phase-3 already made launchable (kind, limits, mounts, env, network policy, credential handles, lifetime) and adds the harness-specific bits (setup command, entrypoint, inference endpoint config). It persists in SQLite (`0005`), is managed through a `RecipeManage`-gated surface mirroring the pool registry, extends the guest images with Node.js (every first-class harness needs it), and implements phase-3's deferred `get_network_policy_for_recipe` (tag 60) now that recipes exist to resolve.

v1.0 ships exactly one default recipe — **Claude Code** — pointed at the operator's local oMLX endpoint, so phase-4 yields a working local-model harness path on its own (subject to the empirical risk below). The machinery is harness-agnostic; more harnesses are operator-registered later as config.

The full design rationale and the recipe schema are in [`phase-4-design-notes.md`](phase-4-design-notes.md); read it first.

## Goals

1. A `HarnessRecipe` data model (a new `RecipeId` type, the descriptor, a `recipes.proto` codec) persisted in SQLite migration `0005`, blob-authoritative with denormalized filter columns (the pool-registry storage shape).
2. A `RecipeManage` capability (grant tag 24, owner-template, the `PoolManage` precedent), gating the recipe management + launch surface.
3. Recipe management RPCs (register / remove / list / get) at IPC tags 80+, and the server-side `recipe_launch`.
4. `recipe_launch`: resolve a recipe + launch params into a `SandboxSpec`, mint the `SandboxLifecycle` + `NetworkPolicy` + `CredentialUse` capabilities the recipe declares (from the launching principal's authority), call the existing create path, provision via the existing exec path, link recipe → sandbox → caps in audit.
5. Guest-image Node.js extension (base + macOS AVF), under the 200 MB base ceiling, with the image-hash-sentinel bumps.
6. Endpoint env-injection per API flavor, targeting the local backend in v1, forward-compatible to phase-7.
7. Tag-60 closure: `get_network_policy_for_recipe` resolves a recipe's declared `NetworkPolicy`, completing phase-3.
8. The Claude Code default recipe, seeded; `proxenos-test-client recipe` subcommands.

## Non-goals

- **Routing / the brokered endpoint** — phases 6 and 7. v1 recipes point at the backend directly (the network policy still gates reachability); phase-7 flips the target with no schema change.
- **Re-implementing sandbox execution** — phase-4 leans on the foundation sandbox create/exec/lifecycle RPCs; it maps recipes onto them, it does not rebuild them.
- **Additional harnesses as defaults** — Claude Code only; others are operator-registered (config).
- **Recipe base-image layering / operator-supplied userland** — Node goes in the base image (decision 4); the layering refinements are [`future/0015`](../../future/0015-recipe-base-image-layering.md).
- **v2 multi-principal launch attenuation** — v1 is single-owner (the recipe's grants mint directly); the `recipe.grants ⊆ principal.grants` check is a v2 refinement, noted not built.
- **Harness install caching** — v1's Claude Code recipe pays a per-launch `npm install` cold-start; pre-baking is the [`future/0015`](../../future/0015-recipe-base-image-layering.md) §1 payoff.

## Background

### Why now, why its own phase

Phase-3's own README sketch said `get_network_policy_for_recipe` "is a v1.0/phase-4 deliverable by nature (it needs the recipe registry)" — phase-4 is where recipes exist, so it both closes that stub and is the integration point every prior phase feeds into. It's the gate for phase-6 (routing needs recipes + pools + hosted). Keeping it a distinct phase matches how the substrate phases stayed separate from the product phases.

### What it integrates

- **Sandboxing** (foundation): `SandboxSpec` = kind/limits/mounts/env/networking/label/name_hint; `SandboxCreateRequest` = spec + `owning_task` + `lifecycle_capability_id` + `network_policy_capability_id`. A recipe produces all of this.
- **Credentials** (foundation): the broker mints a `CredentialUse` per handle *inside* the create flow — the precedent for the **one** create-internal mint `recipe_launch` relies on (the lifecycle/network capabilities are *not* minted by create; see below).
- **Capability issuance** (foundation): the `CapabilityEngine` exposes `issue` (direct, explicit grant), `issue_from_template` (a template's fixed grant), and `attenuate` (child ⊆ held parent). The as-built `handle_sandbox_create` **checks** supplied `lifecycle_capability_id`/`network_policy_capability_id` against the requested grant (`requested ⊆ grant` lattice check) — it does not issue them. So `recipe_launch` must *pre-issue* both via the engine, then feed their IDs into create.
- **Network policy** (phase-3): `NetworkingMode::DnsAllowList(NetworkPolicy)` with a create-time `requested ⊆ grant` gate + per-connection recheck. A recipe declares the policy; launch issues the capability from it; tag-60 reads it.
- **Guest images**: `assets/base-image/Containerfile` (debian trixie-slim, digest-pinned, `include_bytes!` into `proxenos-sandbox`, bind-mounted read-only) and `assets/macos-guest/Containerfile`, with a reproducibility hash and image-hash sentinel. The base currently **omits Node deliberately** — phase-4 reverses that per decision 4.

### The Claude Code empirical risk (carried into acceptance)

Pointing `ANTHROPIC_BASE_URL` at a local Anthropic-compatible server (oMLX's `/v1/messages`) may not fully satisfy Claude Code's auth/model-name expectations. Phase-4 does not depend on it: the recipe machinery ships regardless, and acceptance treats "Claude Code against local" as a goal-with-fallback — if it won't cooperate, its recipe is best-effort and a genuinely local-only harness becomes the validated flagship. See design-notes decision 2.

**Outcome (recorded at close, 2026-06-09): the goal held — host-level claude → oMLX works, live-validated.** `ANTHROPIC_BASE_URL=http://127.0.0.1:8000` (the host root — never `/v1`; the SDK appends `/v1/messages`), any `ANTHROPIC_API_KEY`, and `ANTHROPIC_MODEL` naming a served model produced a real inference round-trip (runbook in the deep-dive). The remaining hop — *in-sandbox* claude → host-local **plain-http** oMLX — is a documented v1.0 limitation ([`docs/future/0016`](../../future/0016-in-sandbox-plain-http-inference.md)): HTTP clients bypass the proxy for loopback targets, and for plain-http base URLs claude speaks absolute-form proxying, which the CONNECT-only egress refuses (normative; not changed by this phase). Everything up to that hop is live-proven on BOTH backends — the real `npm install -g @anthropic-ai/claude-code` through the egress proxy and in-guest `claude --version` = 2.1.170 on each. Phase-7's brokered endpoint is the designed resolution; v1.x `allow_http` is the recorded alternative. The Claude Code recipe ships **validated**, not best-effort; the fallback was not needed.

## Architecture

### Crate placement

The recipe registry is large and management-shaped like the pool registry; it lands in a **`proxenos-recipes`** crate (the `proxenos-pools` precedent): the `HarnessRecipe` types + codec, a `RecipeRegistry` trait (`registry.rs`) + `SqliteRecipeRegistry` (`registry_impl.rs`) over a `RecipeStore` (`store.rs`), carrying `sqlx`/`async-trait`/`proxenos-audit`/`time`. It depends on `proxenos-capabilities` (the `NetworkPolicy` type a recipe embeds) and `proxenos-sandbox` (the spec types a recipe produces). `recipe_launch` itself — the resolution + minting + create-call — lives in the **daemon/kernel** (it needs the capability engine, the sandbox registry, and the credential broker, which the kernel already holds), with the recipe registry providing the stored recipe.

### The recipe data model + storage

Per the design-notes schema. `RecipeId` joins the `proxenos-types` UUID family. `recipes.proto` carries the full descriptor; storage is blob-authoritative with denormalized columns (`name`, `enabled`) for the management queries, mirroring `0004`'s pattern. Migration `0005`.

### `RecipeManage` capability

A unit grant at proto tag 24 (next after `pool_manage = 23`), the `PoolManage` shape exactly: enum variant + `"recipe_manage"` discriminant + codec arm + the reflexive `Attenuable` arm (**the `(RecipeManage, RecipeManage) => true` arm is mandatory and compiler-silent — the same `_ => false` trap as PoolManage; pin it with a unit test**) + a seeded owner template at `introduced_in_version = "0.4.0"`. It gates the whole recipe surface (register/remove/list/get/launch); a future `RecipeLaunch`-vs-`RecipeManage` split is the `PoolObserve` precedent (gate reads/manage/launch at distinguishable call sites so the split is local).

### `recipe_launch` (server-side resolution + capability pre-issuance)

The load-bearing addition. `recipe_launch(recipe_id, launch_params)` (gated `RecipeManage`). The create path *checks* supplied capability IDs, so the capabilities are issued **first**, then create validates them:

1. Fetch the recipe; reject if disabled/absent (`not_found`).
2. Build the `SandboxSpec` from the recipe + `launch_params` (host paths for the `mount_spec` roles; the project dir is a launch argument). Inject the endpoint env per flavor (design-notes table), merged with `extra_env`.
3. Pre-issue `SandboxLifecycle` via `issue_from_template` (the seeded owner template; `SessionBound`, `owner` = launching user, `issued_by` = launching session) → `lifecycle_capability_id`.
4. Pre-issue `NetworkPolicy` via `issue` (direct, scoped — grant = the recipe's `network_policy`; no template exists for this scoped grant, matching how phase-3 mints NetworkPolicy capabilities today) → `network_policy_capability_id`.
5. Set `owning_task` from `lifetime` (`Session` → session-scoped; `OneShot` → a task UUID).
6. Call the existing create path with the spec + those two IDs + the `credential_handles`; **create internally mints a `CredentialUse` per handle** (the existing broker step — the only create-internal mint). Create's `requested ⊆ grant` check on the network capability is equality (spec policy = granted policy = recipe policy).
7. On the provisioned sandbox, run `setup_command` via the existing exec path; record the `entrypoint` for interactive exec.
8. Emit `recipe.launched` (recipe id → sandbox id → issued capability ids). The two pre-issues emit their own `capability.issued`; create emits `sandbox.created`.

The issuance is gated and bounded: `RecipeManage` authorizes `recipe_launch`, and the v1 scoping is that it issues **exactly the recipe's declared grants — no more** (the caller cannot request a policy beyond the recipe). This is not escalation: it does server-side what the owner can already do via the same `issue` path. The "bounded by the launching principal's own authority" property is the v2 layer (non-owner launchers), where `attenuate`-from-a-held-parent replaces direct `issue` — needing a `NetworkPolicy` authority-root that isn't seeded today.

### Endpoint env-injection

Per the design-notes table — `anthropic` flavor injects `ANTHROPIC_BASE_URL`/`_API_KEY`/`_MODEL`; `openai_compatible` injects the `OPENAI_*` trio. The base URL targets the operator's local backend in v1; phase-7 flips it. The `model_override` is where the Claude-Code-local model-name friction lives.

### Guest-image Node.js (decision 4 / option A)

Extend `assets/base-image/Containerfile` and `assets/macos-guest/Containerfile` to install Node.js (the LTS the harnesses target) + npm, multi-stage to stay under the 200 MB base ceiling. Update the reproducibility hash (`docs/build/base-image.md`) and **bump the image-hash sentinels** (the rebuild invalidates the embedded image; the sentinel bump is the existing invariant). This reverses the Containerfile's "Node deliberately not here" comment — replace it with a comment pointing at decision 4 and `future/0015` for the layering refinement.

### Tag-60 closure

Implement `get_network_policy_for_recipe` (the request/response messages already exist at tag 60; the handler currently returns a `bad_request` stub at `dispatch.rs`): look up the recipe, return its embedded `NetworkPolicy`. This completes phase-3 — the milestone that lands it stamps **`0.3.0`** (phase-3 fully closed), reconciling the version catch-up.

## Implementation plan

### Milestone 4.1 — `proxenos-recipes` crate: types + proto + codec + `RecipeManage` (2-3 days) — **SHIPPED 2026-06-09** (`6382ee7`)

- `RecipeId` in `proxenos-types`. The `HarnessRecipe` + sub-types (`RecipeMount`, `EndpointConfig`, `Lifetime`, `CredentialHandleRef`) per the design-notes. `recipes.proto` + codec (the `proxenos-pools` validation/codec discipline: reject `*_UNSPECIFIED`, `Option`↔sentinel, `validate()` on decode).
- `RecipeManage` grant (tag 24): enum + discriminant + codec + the reflexive `Attenuable` arm + **its unit test** + seeded owner template at `"0.4.0"`.
- Acceptance gate.

### Milestone 4.2 — Migration `0005` + `RecipeStore` + `RecipeRegistry` (2-3 days) — **SHIPPED 2026-06-09** (`497212f`)

- `0005_harness_recipes.sql` (blob + `name`/`enabled` columns; `UNIQUE(name)` among enabled). The `RecipeRegistry` trait + `SqliteRecipeRegistry` over `RecipeStore`, register/remove/get/list, the pool-registry store/registry split.
- Audit kinds `recipe.registered` / `recipe.removed` (operator-driven), registered in `proxenos-audit` + `audit_events.proto` (the count guard bumps — see 4.5 for the total).
- Integration tests against a temp DB (the pool-registry test shape).
- Acceptance gate.

### Milestone 4.3 — `recipe_launch` resolution + capability pre-issuance (3-4 days; max reasoning) — **SHIPPED 2026-06-09** (`22d4c58`)

- The resolution + **pre-issuance** in the kernel per §`recipe_launch`: `issue_from_template` for `SandboxLifecycle`, `issue` (direct, scoped to the recipe's policy) for `NetworkPolicy`, then create (which validates them and mints `CredentialUse` per handle internally). The endpoint env-injection. The `recipe.launched` audit kind.
- **Settle the authority model** (the load-bearing call): v1 uses direct `issue` by the launching principal, scoped to exactly the recipe's declared grants; confirm against the tree that this matches phase-3's existing NetworkPolicy issuance path (so `recipe_launch` reuses it server-side rather than inventing one). Record the v2 `attenuate`-from-held-parent refinement (and its missing `NetworkPolicy` authority-root) as deferred.
- Tests: resolution produces the expected `SandboxSpec` from a recipe + launch params; the pre-issued capabilities carry exactly the recipe's declared grants (the network capability's grant == the recipe's policy; the caller cannot widen it); `Session`/`OneShot` → `owning_task`; env injection per flavor. (Mock or in-process the create path where a full sandbox is heavy; a real-create path is exercised in 4.7's integration test.)
- Acceptance gate.

### Milestone 4.4 — Guest-image Node.js (1-2 days) — **SHIPPED 2026-06-09** (`85087cb`; Linux hash recapture in the 4.7 youki half)

- Extend both Containerfiles (multi-stage, LTS Node + npm), update the reproducibility hash, bump the image-hash sentinels, verify the base stays under 200 MB. Replace the "Node deliberately not here" comment with the decision-4/`future/0015` pointer.
- Acceptance gate (image build + the existing image-hash lockstep).

### Milestone 4.5 — IPC + dispatch + tag-60 (2-3 days) — **SHIPPED 2026-06-09** (`d01259a`; **`0.3.0` stamped**)

- Recipe RPCs at tags 80+ (register / remove / list / get / launch), referencing `recipes.proto`. Kernel dispatch handlers per the `handle_pool_*` template, gated via a `gate_recipe_manage` wrapper (reads/manage/launch at distinguishable sites for the future split), with the registry-absent `UNAVAILABLE` arm and a `map_recipe_error_to_wire` (explicit match; the cross-crate `#[non_exhaustive]` forces a warned catch-all → `internal`, the `map_pool_error_to_wire` precedent).
- **Tag-60**: implement `get_network_policy_for_recipe` (replace the stub) — resolve the recipe's `NetworkPolicy`. **This milestone stamps `0.3.0`** (phase-3 fully closed) and updates the phase-3 PRD/README/CLAUDE.md to mark 3.x complete.
- Register the three new audit kinds (`recipe.registered`/`removed`/`launched`): 36 → **39**; the proto-marker + count-guard tests pass at 39.
- Acceptance gate.

### Milestone 4.6 — Claude Code default recipe + test-client (1-2 days) — **SHIPPED 2026-06-09** (`fc3b01c`)

- Seed the Claude Code recipe (design-notes definition); seeding is idempotent and operator-removable.
- `proxenos-test-client recipe register|remove|list|get|launch` (the `pool`/`backend` subcommand precedent; CLI enum vocabulary = the discriminant strings; `launch` takes the project-dir path).
- Acceptance gate.

### Milestone 4.7 — Integration test + Claude Code validation + docs + phase close (2-3 days) — **SHIPPED 2026-06-09** (`ae197f3` the AVF half, five integration fixes; `23d007f` the youki half, fix #6 + the hash recapture; the close commit stamps `0.4.0`)

- **Integration test**: `recipe_launch` the seeded Claude Code recipe against a real create path → assert the sandbox is created with the resolved spec (mounts, injected env, `DnsAllowList` policy), the minted capabilities exist, `recipe.launched` + `sandbox.created` fire, and `get_network_policy_for_recipe` returns the recipe's policy. No live oMLX or live Claude Code needed for this test (it asserts the *launch resolution + sandbox*, not the harness running).
- **Claude Code validation (the empirical risk)**: a manual/ignored test (or a documented operator runbook) that launches the recipe and runs Claude Code against the local oMLX endpoint. If it works → the local-harness path is validated and documented. If it doesn't → record the failure mode, mark the Claude Code recipe best-effort, and note that a local-only harness is the path to a validated flagship. **Either outcome closes the phase** — the recipe machinery is what ships.
- Docs: a `docs/architecture/harness-recipes.md` deep-dive; finalize `phase-4-design-notes.md`; land `future/0015`; update `docs/prds/v1.0/README.md` (phase-4 SHIPPED `0.4.0`, phase-3 fully closed `0.3.0`); CLAUDE.md status (the `proxenos-recipes` crate, `recipe_launch`, audit 39, the Node-in-base reversal); invariants (the new ones below).
- **The `0.4.0` bump** (phase-4 close) — workspace version + the lockstep cite + the Progression ledger gains both `0.3.0` (phase-3 closed, stamped in 4.5) and `0.4.0` (phase-4 closed).
- Acceptance gate.

## Normative invariants (what reviewers must protect)

- **`recipe_launch` pre-issues exactly the recipe's declared grants, gated by `RecipeManage`.** It issues `SandboxLifecycle` (from template) + `NetworkPolicy` (direct, scoped to the recipe's policy) *before* create, which validates them; the caller cannot widen the policy beyond the recipe. It is not an unbounded capability factory. The v2 refinement bounds issuance by the launching principal's own authority (`attenuate`-from-held-parent) for non-owner launchers.
- **A recipe's network policy is the single source for both its launches and tag-60.** `recipe_launch` issues the `NetworkPolicy` capability from it and `get_network_policy_for_recipe` returns it — they never diverge.
- **Phase-4 maps onto the existing sandbox lifecycle; it does not re-implement execution.** Create/exec/destroy stay the foundation RPCs.
- **The endpoint target is operator-set and forward-compatible.** v1 points at the backend directly (policy-bounded, not brokered); phase-7 flips it without a recipe-schema change.
- **`RecipeManage` has an explicit reflexive `Attenuable` arm** (the `_ => false` trap; unit-tested), and `map_recipe_error_to_wire` is an explicit match with a warned catch-all.
- (Reaffirmed) Node-in-base is a deliberate v1 choice with the layering refinement tracked in `future/0015`; image rebuilds bump the hash sentinels.

## Testing strategy

- Recipe codec round-trips (the `*_UNSPECIFIED`/sentinel discipline); `RecipeManage` attenuation + codec + seed tests (incl. the reflexive-arm test).
- `SqliteRecipeRegistry` integration tests against temp DBs (register/get/list/remove, `UNIQUE(name)`, enabled filtering).
- `recipe_launch` resolution tests (spec from recipe + params, minted-capability correctness, env injection per flavor, lifetime → `owning_task`).
- e2e through the daemon: `recipe_launch` the seeded recipe → real sandbox created with the resolved spec + policy + minted caps; `get_network_policy_for_recipe` resolves; the `RecipeManage` gate (denied without, allowed with); audit kinds fire; the count guard at 39.
- Guest-image build + hash-sentinel lockstep; base under 200 MB.
- The Claude Code local validation as a manual/ignored test with its documented fallback.

## Acceptance criteria

1. `proxenos-recipes` crate (types/proto/codec/registry/store); `RecipeId` in `proxenos-types`.
2. `RecipeManage` at tag 24 (enum/discriminant/codec/reflexive-`Attenuable`-arm+test/seeded `0.4.0` owner template).
3. `0005` migration; `SqliteRecipeRegistry` with the management surface, tested.
4. `recipe_launch` resolves + mints + creates + provisions + emits `recipe.launched`; the minted capabilities match the recipe; bounded by `RecipeManage`.
5. Recipe RPCs at tags 80+, `RecipeManage`-gated through distinguishable wrappers, `UNAVAILABLE`-when-absent, explicit error mapping.
6. Guest images carry Node under the 200 MB ceiling; hash sentinels bumped; the reproducibility hash updated; the Containerfile comment reversed with a `future/0015` pointer.
7. `get_network_policy_for_recipe` (tag 60) resolves a recipe's policy — phase-3 fully closed, **`0.3.0` stamped**.
8. The Claude Code default recipe seeded; `proxenos-test-client recipe` subcommands work; the local validation run (pass → documented; fail → best-effort + fallback noted) — phase closes either way. **As built: PASS** — host-level claude → oMLX validated live and documented (the deep-dive runbook); the in-sandbox plain-http hop is `docs/future/0016` (phase-7 resolves). The fallback was not needed.
9. Three audit kinds added (36 → 39); the count guard passes.
10. `harness-recipes.md` deep-dive, `phase-4-design-notes.md`, and `future/0015` landed; README/CLAUDE.md/invariants updated.
11. Standard gate green; workspace version **`0.4.0`** at close (with `0.3.0` reconciled in 4.5).

## Risks and open questions

- **Claude Code against local-only** — the load-bearing empirical risk; handled by the goal-with-fallback in 4.7 + design-notes decision 2. The phase does not gate on it.
- **Per-launch `npm install` cold-start** — accepted in v1 (the recipe's `setup_command`); the pre-baked Node+harness layer in `future/0015` §1 is the fix.
- **Capability-minting surface** — `recipe_launch` mints on the caller's behalf; mitigated by the `RecipeManage` gate + the credential-broker precedent + the v2 attenuation note. Reviewers should confirm no path mints beyond the recipe's declarations.
- **Base-image size** — Node risks the 200 MB ceiling; multi-stage build + the existing reproducibility check; if it can't fit, that *forces* the `future/0015` §1 layer earlier (note, don't pre-solve).
- **Two version bumps in one phase** (`0.3.0` then `0.4.0`) — deliberate, the convention's catch-up resolving; both ledgered.

## What this phase does NOT cover

- Routing, the brokered endpoint — phases 6, 7.
- Additional harnesses as defaults — operator-registered config.
- Recipe base-image layering / operator userland — `future/0015`.
- v2 multi-principal launch attenuation; harness install caching.
- Re-implementing sandbox create/exec/destroy — foundation RPCs.

## Open questions deferred to implementation

- **`recipe_launch` home** (kernel vs `proxenos-recipes`) — lean kernel (it holds the capability engine + sandbox registry + broker); the registry only supplies the stored recipe.
- **Provisioning sequencing** (`setup_command` via exec, then interactive `entrypoint`) — bounded by the foundation sandbox-exec RPCs; the exact sequence is an implementation detail, not a new mechanism.
- **`RecipeLaunch` vs `RecipeManage` split** — one grant in v1; split later at distinguishable call sites (the `PoolObserve` precedent) if delegated principals need launch-without-manage.
