# Phase-4 design notes — harness recipes (locked)

> **Status:** Locked. The contract + decision record for [`phase-4-harness-recipes.md`](phase-4-harness-recipes.md). Captures the `HarnessRecipe` schema, how a recipe resolves into the existing `SandboxCreateRequest`, the endpoint env-injection, the v1.0 Claude Code default recipe, and the four settled design decisions.
> **Date:** 2026-06-08

## The four settled decisions

1. **One flagship default recipe: Claude Code.** The recipe machinery is harness-agnostic; additional harnesses (Codex CLI, Gemini CLI, …) are operator-registered later as config, not code. v1.0 ships exactly one default.

2. **Endpoint target is operator-set and forward-compatible; v1 points at the local backend directly.** A recipe declares endpoint config (base URL + API flavor); `recipe_launch` injects it as env into the sandbox. In v1 the target is the operator's oMLX endpoint directly (oMLX exposes an Anthropic-compatible `/v1/messages`, which Claude Code speaks), giving a working local-model path out of phase-4. Phase-7 later flips the target to the daemon's brokered endpoint with no recipe-schema change. **The inference call is not brokered in v1** — but the sandbox's phase-3 network policy still gates whether it may reach that URL, so it is policy-bounded, just not routed.

   **Empirical risk + fallback (load-bearing):** Claude Code is Anthropic's product with its own auth handshake and model-name expectations; `ANTHROPIC_BASE_URL` → a local Anthropic-compatible server may or may not satisfy it (model-name mapping is the likeliest friction). Phase-4 does **not depend** on this working: the recipe machinery ships regardless, and if Claude Code won't run against local-only, its recipe degrades to best-effort and a genuinely local-only harness becomes the *validated* flagship instead. Acceptance treats "Claude Code against the local endpoint" as the goal-with-a-fallback, not a gate.

3. **Server-side `recipe_launch`.** The daemon resolves a recipe id into a `SandboxCreateRequest` and mints the capabilities the recipe declares, rather than the client assembling the spec. Better UX (one call) and centralized capability-minting. Gated by `RecipeManage`; the recipe's declared policy/credentials must be within the launching principal's authority (v1: the single owner, unrestricted — the v2 attenuation refinement is `recipe.grants ⊆ principal.grants`). Minting-on-behalf is not novel: the credential broker already mints a `CredentialUse` per handle at sandbox-create.

4. **Node.js in the base image for v1 (option A).** All first-class harnesses are Node, so harness-sandboxes dominate and per-recipe scoping would save little while adding composition machinery on two backends. This reverses the base `Containerfile`'s current "Node deliberately not here" stance — justified now that the recipe machinery makes the harness use case concrete and dominant. The base image stays under its 200 MB ceiling. The build-time-layer (B) and recipe-time-composition (C) refinements are tracked in [`future/0015`](../../future/0015-recipe-base-image-layering.md) — B as a v1.x refinement if a non-harness sandbox population emerges, C as a v2+ capability with its build/reproducibility/patch-cadence/AVF-disk costs recorded.

## The `HarnessRecipe` schema

A `RecipeId` (new UUID newtype in `proxenos-types`). The descriptor (full proto in `recipes.proto`; the blob-authoritative + denormalized-column storage shape mirrors the pool registry):

| Field | Type | Notes |
|---|---|---|
| `id` | `RecipeId` | UUID |
| `name` | `String` | e.g. `claude-code`; unique among enabled recipes |
| `recipe_version` | `String` | the recipe's own version, not the harness's |
| `setup_command` | `Option<Vec<String>>` | run once at sandbox provision (e.g. `npm install -g @anthropic-ai/claude-code@<v>`); needs the network policy to permit the install registry |
| `entrypoint` | `Vec<String>` | the harness invocation (e.g. `["claude"]`) |
| `kind_requested` | `SandboxKindRequest` | native by default |
| `limits` | `ResourceLimits` | CPU/mem caps (defaults if unset) |
| `mount_spec` | `Vec<RecipeMount>` | mount *structure* (target path, rw/ro, role: project/work); host paths supplied at launch |
| `network_policy` | `NetworkPolicy` (phase-3) | the egress allow-list; `recipe_launch` mints the `NetworkPolicy` capability from it; tag-60 resolves it |
| `credential_handles` | `Vec<CredentialHandleRef>` | credentials to issue at create; `recipe_launch` mints a `CredentialUse` per handle |
| `endpoint_config` | `EndpointConfig` | `{ base_url, api_flavor, model_override }` — injected as env (below) |
| `lifetime` | `Lifetime` | `Session` \| `OneShot` (decision: maps onto the existing `owning_task`) |
| `extra_env` | `Vec<EnvEntry>` | additional env beyond the injected endpoint vars |
| `enabled` | `bool` | operator toggle (the pool-registry `enabled` precedent) |

## Endpoint env-injection (by API flavor)

`recipe_launch` injects these into the sandbox's `env` (merged with `extra_env`, endpoint vars winning):

| `api_flavor` | Injected env |
|---|---|
| `anthropic` | `ANTHROPIC_BASE_URL = base_url`; `ANTHROPIC_API_KEY = <dummy>` (keyless local); `ANTHROPIC_MODEL = model_override` (if set — the Claude-Code-local model-name friction lives here) |
| `openai_compatible` | `OPENAI_BASE_URL = base_url`; `OPENAI_API_KEY = <dummy>`; `OPENAI_MODEL = model_override` (if set) |

The Claude Code default recipe uses `anthropic` pointed at the operator's oMLX `/v1` (oMLX's Anthropic-compatible surface), `model_override` set to a model the oMLX instance serves.

## Recipe → `SandboxCreateRequest` resolution

`recipe_launch(recipe_id, launch_params)` where `launch_params` carries the host paths for `mount_spec` roles (the project dir is a launch-time argument, not baked in the recipe) and the lifetime/task context. The daemon:

1. Builds a `SandboxSpec`: `kind_requested`, `limits`, `mounts` (= `mount_spec` × launch host paths), `env` (= injected endpoint env + `extra_env`), `networking = DnsAllowList(network_policy)`, `label`/`name_hint` derived from the recipe name.
2. Mints a `SandboxLifecycle` capability (from the principal's authority) → `lifecycle_capability_id`.
3. Mints a `NetworkPolicy` capability from `network_policy` (v1: directly; v2: attenuated ⊆ principal) → `network_policy_capability_id`.
4. Mints a `CredentialUse` per `credential_handles` entry (the existing handle path).
5. Sets `owning_task` from `lifetime` (`Session` → empty/session-scoped; `OneShot` → a task UUID).
6. Calls the existing create path; on the provisioned sandbox, runs `setup_command` via the existing sandbox-exec machinery; the `entrypoint` is recorded for interactive exec (phase-4 leans on the foundation sandbox-lifecycle/exec RPCs — it does not re-implement sandbox execution).
7. Emits `recipe.launched` linking recipe → sandbox → minted capabilities (the capability mints also emit their own `capability.issued`; the sandbox emits `sandbox.created`).

## The v1.0 Claude Code default recipe (seeded)

```
name: claude-code
recipe_version: "1"
setup_command: ["npm", "install", "-g", "@anthropic-ai/claude-code@<pinned>"]
entrypoint: ["claude"]
kind_requested: native
mount_spec: [ {role: project, target: /workspace, rw}, {role: work, target: /work, rw} ]
network_policy: DnsAllowList { registry.npmjs.org (setup), <oMLX host> (inference), github.com + the git hosts (harness git flows) }
credential_handles: []        # keyless local inference in v1; git creds added by the operator as needed
endpoint_config: { base_url: <oMLX>/v1, api_flavor: anthropic, model_override: <an oMLX-served model> }
lifetime: Session
enabled: true
```

The `network_policy` must permit the npm registry for `setup_command`, the oMLX host for inference, and the git hosts for harness git operations — a concrete instance of recipe network policy tying setup + inference + harness flows together. Per-launch `npm install` is a cold-start cost; pre-baking the harness into a Node+harness image layer is the [`future/0015`](../../future/0015-recipe-base-image-layering.md) payoff.
