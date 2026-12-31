# PRD: v1.0/phase-11 — Additional harnesses (Pi and OpenCode, brokered, local-only)

> **Status:** As-built (closed 2026-06-25, `0.11.0`). Shipped the brokered `pi`
> and `opencode` harnesses (`ApiFlavor::OpenAiCompatible` over `proxenos://broker`,
> keyless) on the as-built v1.0/phase-4 recipe machinery
> ([`phase-4-harness-recipes.md`](phase-4-harness-recipes.md) +
> [`docs/architecture/harness-recipes.md`](../../architecture/harness-recipes.md)),
> both seeded; config-from-env heredoc provisioning (no recipe-schema change); the
> `--harness <claude-code|pi|opencode>` flag on `recipe register`. **Live-proof:**
> both validated in-sandbox in an AVF VM 2026-06-25 — the config-from-env heredoc +
> a brokered tool-call round-trip; OpenCode's local tool-calling (the Vercel-AI-SDK
> risk carried into acceptance as a goal-with-fallback, the v1.0/phase-4
> Claude-Code-risk pattern) was disproven on capable local models, so it seeds
> alongside Pi. The youki **Linux** twin is the deferred device milestone.
> *Note (2026-12-28): the live proof above is for Pi 0.80.2 and OpenCode 1.17.11.
> The recipes install Pi 1.10.0 and `@opencode/cli` 2.5.1 now. A test of both
> from the app, and OpenCode's check with several tool calls in a row, are owed
> (release-readiness `t4/21`).*
> *Update (2026-12-29): with OpenCode 2.5.1, points 1 to 5 of that check passed in a
> macOS sandbox; point 6, the model's effective window, was not measured. Opened from
> the app, both agents answered on Linux, and Pi on a Mac; OpenCode has not been opened
> from it on a Mac, and neither agent on Windows (release-readiness `t4/21`).*
> **Priority:** v1.x leaf. Pure **harness integration** on top of shipped machinery —
> it touches none of the mesh one-way doors (ADRs 0010, 0011, 0012, 0014) and none of the routing
> trunk, so it **parallelizes the v2 coordinator work** rather than competing with it.
> It broadens the harness population (ADR 0006) to two harnesses that are materially
> lower-friction against local models than Claude Code was.
> **Target executor:** Claude Code (Opus 4.8, xhigh). The build (recipe builders +
> config provisioning + unit tests) is the executor's; the **live validation** —
> especially OpenCode tool-calling against a real local backend — is operator-run on
> the GPU hardware (the phase-10 operator-recorded-e2e precedent), since it needs a
> served model the CI image does not have.
> **Sequencing:** After phase-4 (the recipe machinery, `0.4.0`) and phase-7 (the
> brokered endpoint, `0.7.x`) — both shipped. **Pi first (M1), OpenCode second (M2)**;
> the OpenCode tool-calling validation gates whether its recipe ships validated or
> best-effort. Phase-11 close bumps to **`0.11.0`** (confirm against the versioning
> convention at close). **Audit kinds unchanged at 43**, no new capability tags — the
> recipes ride the existing `RecipeManage` / `recipe_launch` / `recipe.*` machinery
> entirely.
> **Estimated effort:** ~1–1.5 weeks (two recipes on existing machinery; the cost is
> the per-harness endpoint-redirect discovery + the tool-calling validation, not new
> infrastructure).

## Phase summary

Phase-4 shipped the harness-recipe machinery and one seeded default (Claude Code);
phase-7 made inference brokered (`proxenos://broker`, keyless in-guest, the
per-sandbox channel rather than egress). This phase adds **two more harnesses — Pi and
OpenCode — as brokered, local-model-only recipes**, chosen because both speak the
OpenAI chat-completions protocol over a configurable endpoint and both have
non-interactive modes, which makes them a clean fit for the sandbox where Claude Code's
hardcoded TUI preflight needed the [`future/0030`](../../future/0030-terminal-pane-broker-env.md)
interactive-broker carve-out. Neither needs that carve-out.

The recipes themselves are clones of the established shape ([`claude_code_variant`]'s
precedent): `OpenAiCompatible` flavor, `base_url = BROKER_BASE_URL`,
`model_override = "proxenos/default"`, keyless, Workspace+Harness mounts, setup+git
egress only. The brokered endpoint already serves `POST /v1/chat/completions` for the
`OpenAiCompatible` flavor (`proxenos-endpoint/src/dispatch.rs`), so the routing side is
done.

**The one substantive piece of new work** is a difference these two harnesses surface
that Claude Code did not: Claude Code takes its endpoint from an environment variable
(`ANTHROPIC_BASE_URL`), which the recipe already injects; **Pi and OpenCode are
config-file-driven** (Pi reads a custom provider from `models.json`; OpenCode from
`opencode.json` / `.opencode.json` with a custom `baseURL`). The recipe model today
delivers endpoint config via **env-injection plus `setup_command` only** — there is no
config-file-drop field. So this phase determines, per harness, whether the injected
`OPENAI_BASE_URL` alone redirects the harness to the broker (the cheap path, identical
to Claude Code) and, where it does not, adds a **launch-time-resolved config-file
provisioning** step. That is the real engineering content and the thing most likely to
need a small, clean recipe-model addition.

The full as-built recipe model is in [`harness-recipes.md`](../../architecture/harness-recipes.md);
read it and the phase-4 design notes first.

## Goals

1. A **`pi_broker_recipe()`** builder in `proxenos-recipes/src/defaults.rs` (the
   [`claude_code_variant`] precedent): `OpenAiCompatible` flavor, `BROKER_BASE_URL`,
   `model_override: "proxenos/default"`, empty `credential_handles` (keyless), the
   Workspace (`/workspace`) + Harness (`/harness`) mounts, the `harness_egress_policy`
   (setup+git only), `setup_command` installing the Pi npm package, `entrypoint: ["pi"]`.
2. An **`opencode_broker_recipe()`** builder, the same shape, `setup_command` installing
   `opencode-ai`, `entrypoint: ["opencode"]`.
3. **Per-harness endpoint-redirect resolution** — establish empirically whether the
   injected `OPENAI_BASE_URL` redirects each harness to the broker; where it does not,
   a config-file provisioning mechanism that writes the harness's config (models.json /
   opencode.json) into the Harness mount pointing its custom provider at the
   **launch-resolved** in-guest broker address (`INFERENCE_GUEST_ADDR`), reading the
   value the env-injection already computes (so the file and the env never diverge).
4. **OpenCode tool-calling validation** against a live local backend through the broker
   — the explicit milestone that decides whether the OpenCode recipe ships validated or
   best-effort (the AI-SDK weak spot, below). Pi is validated as the lower-risk path.
5. **Live e2e for both** through the existing provision/exec path, using each harness's
   **non-interactive mode** (Pi `--print`/JSON or RPC; OpenCode `run`), proving: a real
   inference round-trip through `proxenos://broker` to a local model, a tool call
   exercised end-to-end (read/edit/bash), **cloud egress denied** (the network policy
   carries no inference destination — brokered inference rides the per-sandbox channel),
   and the `recipe.launched` audit link. Operator-recorded runbook in
   [`harness-recipes.md`](../../architecture/harness-recipes.md), the phase-10 precedent.
6. **Seed Pi as a default recipe** once M1 validates it (a stable recipe UUID + a
   `seed_default_recipes` entry + a unit test, under the existing idempotent
   operator-removable sentinel), and **seed OpenCode conditionally** — only if M2's
   tool-calling validation passes; if OpenCode ships best-effort it stays
   operator-registered, *not* seeded (the `claude-code-local` lesson, §"Seed decision").
   Operator-registration runbooks for the direct-to-backend variants either way.
7. `proxenos-test-client recipe` coverage for registering + launching both.

## Non-goals

- **Seeding OpenCode while it is unvalidated** — Pi, and OpenCode *on validation*, ARE
  seeded as defaults this phase (overriding phase-4's single-default *stance*). But the
  phase-4 *empirical* lesson holds: a seeded recipe must work out-of-box, so a
  best-effort OpenCode is **not** seeded — it stays operator-registered with its
  documented limitation. See §"Seed decision."
- **The interactive-broker variant** ([`future/0030`](../../future/0030-terminal-pane-broker-env.md))
  — that exists for Claude Code's hardcoded `api.anthropic.com` TUI preflight. Pi and
  OpenCode point at the broker by configuration and have first-class non-interactive
  modes, so the standard provision/exec path covers them. Not needed; not built.
- **Cloud-model brokering** — this phase is local-model-only in the sandbox. The
  harnesses' BYOK cloud paths are out of scope (and the egress policy denies them by
  construction); a brokered-cloud recipe is a separate, later concern. **When cloud
  Claude through these harnesses is eventually wanted it is API-key only: Anthropic
  prohibits routing a Pro/Max subscription through any third-party harness (subscription
  OAuth is intended for native Claude Code only, and is enforced by client
  fingerprinting), so no subscription-auth recipe will be built — the sanctioned cloud
  path is the API-key `claude-code-api` shape, and shipping subscription auth in a
  product is the firmly-prohibited case that risks user account bans.**
- **Mesh / federation** — the v2 coordinator trunk ([`future/0033`](../../future/0033-federation-routing-capability-performance.md)).
  This phase is deliberately the parallel leaf.
- **Deep MCP integration** — both harnesses support MCP (Pi via an extension, OpenCode
  natively); wiring MCP servers through the sandbox is its own scope. v1 of these
  recipes ships the four-tool / built-in agent loop only.
- **New capability tags or audit kinds** — none. `RecipeManage` (tag 24),
  `recipe_launch`, and `recipe.registered`/`removed`/`launched` already exist; kinds
  stay at 43.
- **Harness install caching** — both pay a per-launch `npm install` cold start, the
  same [`future/0015`](../../future/0015-recipe-base-image-layering.md) §1 payoff as
  Claude Code; not addressed here.

## Background

### Why now, why these two

ADR 0006 makes the platform harness-agnostic; phase-4 proved it with Claude Code and
explicitly left "more harnesses" as later config. Claude Code turned out to be the
*hard* case — a hardcoded cloud preflight that needed [`future/0016`](../../future/0016-in-sandbox-plain-http-inference.md)
diagnosis and the [`future/0030`](../../future/0030-terminal-pane-broker-env.md)
interactive-broker variant. Pi and OpenCode are the *easy* cases, and integrating them
now (a) demonstrates the harness-agnostic claim with harnesses that are genuinely
low-friction against local models, (b) gives the local-model-host story two strong,
open-source, MIT-licensed front ends, and (c) is independent leaf work that runs in
parallel with the coordinator phase without touching any one-way door.

### What it integrates (all shipped)

- **The recipe machinery** (phase-4): `HarnessRecipe` (id, setup_command, entrypoint,
  kind, limits, mount_spec, network_policy, credential_handles, endpoint_config),
  `recipe_launch` (resolve → pre-issue `SandboxLifecycle` + `NetworkPolicy` → create
  mints `CredentialUse` per handle → exec setup → `recipe.launched`), `RecipeManage`
  (tag 24), the SQLite registry (`0005`). New recipes are data on this machine; they
  add no infrastructure.
- **The brokered endpoint** (phase-7): `BROKER_BASE_URL = "proxenos://broker"`,
  resolved at launch to `INFERENCE_GUEST_ADDR`; keyless in-guest (`KEYLESS_LOCAL_API_KEY`
  is the injected dummy — the endpoint strips client auth at ingress); brokered traffic
  rides the per-sandbox channel, not egress. `proxenos-endpoint/src/dispatch.rs` serves
  `POST /v1/chat/completions` for `OpenAiCompatible` — the flavor both harnesses use.
- **`future/0016`** is *why brokering is mandatory here, not optional*: a direct
  connection to a host-local plain-HTTP backend from inside a sandbox is non-functional
  (loopback bypasses the proxy; the CONNECT-only egress refuses absolute-form plain
  HTTP). So a "point Pi at `http://localhost:1234`" recipe would not work in the
  sandbox the way it works on a developer's laptop — the broker is the path.

### The OpenCode empirical risk (carried into acceptance)

Pi's author — who maintains both Pi and is candid about the alternatives — states that
self-hosted-model support in harnesses built on the Vercel AI SDK (OpenCode among them)
"usually doesn't work well," specifically for **tool calling**. Pi's own unified API
(`pi-ai`) was written for any OpenAI-compatible endpoint with tool calling, which is
why it is the lower-risk integration. For a local-model-**only** sandbox where tool
calling *is* the agent loop, this is the load-bearing unknown for OpenCode:

- **Goal:** OpenCode, through `proxenos://broker` to a local backend, performs
  multi-turn tool-calling (read → edit → bash) correctly.
- **If it holds:** the OpenCode recipe ships **validated**.
- **If it does not** (the AI-SDK tool-calling path mis-serializes against the local
  model, and proxd's endpoint normalization cannot absorb it): the limitation is
  documented as a new `future/` note, the OpenCode recipe ships **best-effort**, and Pi
  stands as the validated clean local harness. This is the phase-4 goal-with-fallback,
  applied to the harness that carries the risk.

This is precisely why the sequencing is Pi first: M1 lands a fully-validated harness
before M2 takes on the one that might not cooperate.

## Architecture

### Crate placement

No new crate. Both builders land in `proxenos-recipes/src/defaults.rs` beside
`claude_code_broker_recipe` / `claude_code_variant`; any config-provisioning helper
lands in `proxenos-recipes` (the descriptor layer) or, if it must run at launch with
the resolved address, in the daemon's `recipe_launch` path (where the endpoint
translation already happens). The shape is a clone, not a new abstraction.

### The two recipes

Both are the brokered shape, `OpenAiCompatible`:

- `endpoint_config { base_url: BROKER_BASE_URL, api_flavor: OpenAiCompatible,
  model_override: Some("proxenos/default") }` — so launch resolves the in-guest broker
  address and injects `OPENAI_BASE_URL` / `OPENAI_API_KEY` (= `KEYLESS_LOCAL_API_KEY`) /
  `OPENAI_MODEL` (= `proxenos/default`, the `AliasTarget::Any` "best available" alias the
  broker resolves).
- `credential_handles: []` (keyless), `network_policy: harness_egress_policy()` (setup
  + git only; **no inference destination** — that is the proof that cloud inference is
  structurally denied), `kind_requested: Native`, the Workspace + Harness mounts, the
  HOME/TMPDIR/npm env on the writable Harness mount (RO-rootfs constraint).
- **Pi:** `setup_command` = `npm install -g --ignore-scripts @earendil-works/pi-coding-agent`
  (confirm the scope/package name and the `--ignore-scripts` flag at build — the
  `@mariozechner/pi-coding-agent` scope also exists; pin a version for reproducibility,
  the `future/0015` pre-bake removes the install entirely), `entrypoint: ["pi"]`.
- **OpenCode:** `setup_command` = `npm install -g opencode-ai`, `entrypoint: ["opencode"]`.

### Endpoint-redirect: env-first, config-file where required (the new work)

The recipe model injects `OPENAI_BASE_URL` and runs `setup_command`; it does not write
arbitrary config files. The phase resolves, per harness, in this order:

1. **Env-only (the Claude Code path).** Test whether the harness honors
   `OPENAI_BASE_URL` for its endpoint (not just `OPENAI_API_KEY` for the key). If it
   does, the recipe is config-clean: nothing beyond the existing injection. This is the
   hoped-for outcome and must be tried first for each.
2. **Config-file provisioning (where env is insufficient).** Pi's custom provider lives
   in `models.json`; OpenCode's custom `baseURL` in `opencode.json`. Where a harness
   ignores `OPENAI_BASE_URL` for its base URL, the recipe must write that file into the
   Harness mount **at launch, with the resolved `INFERENCE_GUEST_ADDR`** — not a static
   file baked into the descriptor, because the address is launch-time. The least-invasive
   implementation reads the already-injected `$OPENAI_BASE_URL` inside the
   `setup_command` and writes the config from it (`sh -c 'mkdir -p … && printf … "$OPENAI_BASE_URL" > …'`),
   keeping the file and the env identical by construction and requiring **no recipe-schema
   change**. If that proves too awkward across both harnesses, the clean alternative is a
   small, additive **`config_files: Vec<RecipeConfigFile { guest_path, template }>`**
   descriptor field resolved by `recipe_launch` with the same address — a generalization
   the recipe model will plausibly want for the next config-file-driven harness anyway,
   and a candidate to land here or as a scoped `future/` note.

The decision between the `setup_command`-writes-from-env path and the schema-field path
is made empirically during M1/M2 and recorded in the architecture doc; the PRD's
position is **env-only if possible; `setup_command`-from-env if not; schema field only
if both harnesses force it.**

### Capability, audit, and the launch path — unchanged

`recipe_launch` resolves each recipe exactly as for Claude Code: pre-issue
`SandboxLifecycle` (owner template) + `NetworkPolicy` (direct, scoped to
`harness_egress_policy`), create mints `CredentialUse` per handle (none — keyless), run
`setup_command`, emit `recipe.launched`. No new tags, no new kinds. The recipes are
gated by `RecipeManage` like every other recipe surface.

### Non-interactive validation, not the TUI

The e2e uses each harness's scriptable mode so the capstone is deterministic and runs
unattended: Pi's `--print`/JSON (or RPC) mode, OpenCode's `run` single-shot. The
`entrypoint` remains the interactive binary for interactive operator use; the validation
path does not depend on the TUI, which is what lets these recipes skip the
`future/0030` interactive-broker machinery entirely.

### Forward note (not this phase): the affinity-key interaction

Both harnesses auto-compact context as it approaches the window limit. That is exactly
the context-compaction case [`future/0033`](../../future/0033-federation-routing-capability-performance.md)
flags as the affinity-key false-negative risk for v2 routing. These two recipes are
therefore the realistic test fixtures for that key derivation when the routing phase
lands — worth recording, out of scope to act on here.

### Seed decision (resolved: seed, validation-gated)

**Pi is seeded** as a default recipe once M1 validates it; **OpenCode is seeded only if
M2's tool-calling validation passes** — if OpenCode ships best-effort it stays
operator-registered, not seeded. This overrides phase-4's single-seeded-default
*stance* (a posture, not a constraint — seeding well-supported defaults is curation, and
the seed is idempotent and operator-removable, so dropping one costs an operator
nothing) while keeping its *empirical* lesson: the `claude-code-local` recipe was retired
because a seeded recipe that does not work "misled operators away from the working
brokered default" (`future/0016`), and a best-effort OpenCode would repeat exactly that.
Each seed is a stable recipe UUID (the `CLAUDE_CODE_BROKER_RECIPE_ID` pattern) + a
`seed_default_recipes` entry + a unit test, under the existing per-generation sentinel
(an operator who deletes one does not get it back). Net: up to three seeded defaults —
`claude-code`, `pi`, and `opencode` (the last iff validated).

## Milestones

- **M1 — Pi recipe, validated.** `pi_broker_recipe()` + the endpoint-redirect
  resolution for Pi (env-only if it honors `OPENAI_BASE_URL`; else config-file from env)
  + unit tests (keyless-injection, brokered base URL, mount/env shape — the
  `claude_code` test precedents) + the live e2e: Pi `--print` through `proxenos://broker`
  to a local backend, a tool call exercised, cloud egress denied, `recipe.launched`
  audited; **on validation, Pi is seeded as a default** (stable UUID +
  `seed_default_recipes` entry + unit test). Operator-recorded.
- **M2 — OpenCode recipe + the tool-calling gate.** `opencode_broker_recipe()` + its
  endpoint-redirect resolution + unit tests, then the **validation milestone**: live
  multi-turn tool-calling through the broker to a local model. Outcome recorded —
  validated, or best-effort with the limitation written up as a `future/` note. Operator-run.
- **M3 — Seeding, runbooks, close.** **OpenCode seeded as a default iff M2 validated**
  (else operator-registered with the documented limitation); operator-registration
  runbooks for the direct-to-backend variants in `harness-recipes.md`;
  `proxenos-test-client recipe` register/launch coverage; the config-provisioning
  decision recorded; version bump to `0.11.0`; the e2e capstone linked from the
  architecture doc.

## Acceptance

- Both recipe builders exist, are operator-registerable, and pass unit tests mirroring
  the `claude_code` suite (keyless injection, `BROKER_BASE_URL`, mount/env shape,
  `OpenAiCompatible` env trio).
- **Pi is live-validated**: real inference + a real tool call through `proxenos://broker`
  to a local backend, cloud egress denied (no inference destination in the policy),
  `recipe.launched` audited.
- **OpenCode tool-calling is resolved one way or the other**: either live-validated
  identically to Pi, or documented as a `future/` limitation with the recipe marked
  best-effort and Pi standing as the validated local harness.
- **Pi is seeded as a default; OpenCode is seeded iff its tool-calling validated** (else
  operator-registered with the documented limitation). Each seeded recipe carries a
  stable UUID + a unit test, under the idempotent operator-removable sentinel — up to
  three seeded defaults (`claude-code`, `pi`, `opencode`).
- The per-harness **endpoint-redirect mechanism is decided and recorded** (env-only vs
  config-file-from-env vs schema field), with no recipe-schema change unless both
  harnesses forced it.
- **No new capability tags; audit kinds remain 43**; the `future/0030` interactive-broker
  variant is **not** used.
- Operator-recorded e2e runbook in `harness-recipes.md`; `0.11.0` cut.

[`claude_code_variant`]: ../../../crates/proxenos-recipes/src/defaults.rs
