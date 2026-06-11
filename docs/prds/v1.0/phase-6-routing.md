# PRD: v1.0/phase-6 — Routing engine + policy

> **Status:** SHIPPED — all milestones closed (6.1–6.5), workspace stamped `0.6.0`. As-built notes: `HostedOnlyWhenFlagged` retired as a preset (the gate is structural — decision 1); a sixth `capability` scoring factor was added at 6.2 (the five factors couldn't express `PreferLargestModel`); the bench trigger drives oMLX via `start` → poll `/results` (not SSE), maps `gen_tps`, and is the one dispatch-reachable `resolve_for_daemon` caller (a narrowing — see `invariants.md`); no new audit kind in 6.4 (advisory throughput write); the long-RPC async-status pattern is recorded as `future/0018`. Subsystem deep-dive: `docs/architecture/routing.md`.
> **Priority:** v1.0 — the decision layer phase-7's endpoint dispatches through; the consumer the registry (1), the adapters (2, 5), and the class-override layer were built for. Phase-6 close bumps the workspace to **`0.6.0`**.
> **Executor plan (two sessions, one model, no escalation turns — the cheapest phase since 1.x, deliberately):**
> - **Session A = 6.1 + 6.2** — Claude Opus 4.8, **xhigh**: the types, storage, and the engine — intricate but fully-specified deterministic logic under table-driven tests.
> - **Session B = 6.3 + 6.4 + 6.5** — Claude Opus 4.8, **high**: IPC/kernel/test-client on house templates, the bench trigger, docs + close.
> - No Fable 5, no max turns, no Sonnet: phase-6 touches no credential plaintext, no live-traffic unknown-unknowns, and no novel security design — the design weight is in this PRD and [`phase-6-design-notes.md`](phase-6-design-notes.md). Genuine semantic ambiguity in 6.2 is a stop-and-ask, not a model upgrade.
> **Sequencing:** After phase-5 (`0.5.0`). Phase-7 consumes the engine; phase-8 consumes the policy table and explanations. Read the design-notes first; its seven decisions are locked.
> **Estimated effort:** 1–1.5 weeks.

## Phase summary

This phase ships the selection engine: given a `RouteRequest` (a model string or alias, requirements, requestor attribution, and a fail-closed hosted flag) and the live registry, produce a **ranked candidate chain with per-candidate explanations** — or a `NoEligiblePool` whose near-miss report says exactly why. The policy layer is four documented weight-table presets behind the `RouteScorer` trait (the [`future/0017`](../../future/0017-wasm-component-host.md) seam); the ergonomic surface is the **route-alias table** — operator-editable named targets (`proxenos/small`, `proxenos/haiku`, …) that recipes pin once and the operator redefines as the model landscape drifts. It also ships throughput's first writer (the operator-explicit bench trigger) and the `route.decided` audit treatment, built to outlive strategos.

No live traffic flows in this phase — phase-7 wires the endpoint. The engine is exercised through `route_dry_run` over IPC, the test-client, and table-driven tests against synthetic registry states.

## Goals

1. A **`proxenos-routing`** crate: `RouteRequest` / `RouteDecision` / `RouteExplanation` / `NoEligiblePool`, the hard-filter pipeline, the four policy presets as documented weight tables, the `RouteScorer` trait with the default impl, `RouterState` (per-backend in-flight headroom counters; phase-7-fed, synthetically fed in tests).
2. **Route aliases** (design-notes decision 2): migration `0006`, the `RouteAlias` object, deterministic resolution (alias ▸ exact model ▸ not-found), seeded `proxenos/{small,mid,large,frontier}`, CRUD over IPC, audited mutations.
3. **The fail-closed hosted gate** (decision 1): `allow_hosted` default-false excludes hosted pools at the hard-filter stage; `NoEligiblePool` names the flag and the explanation shows the hosted near-misses.
4. **Class derivation** (decision 3): override ▸ facts-thresholds ▸ unclassified-excluded-from-class-floors; exact-model targets bypass class.
5. **No memory admission** (decision 4) — residency-weighted load-cost only; `RouterState` is the concurrency interface.
6. `route_dry_run` over IPC + a `route` test-client command rendering decision + explanation.
7. **The bench trigger** (decision 6): `pool calibrate <id>` → `BackendAdapter::trigger_bench` → oMLX's own bench → `record_pool_throughput`; CLI states the fault-in consequence; hosted returns typed-unsupported.
8. **`route.decided`** + `route.alias_set` / `route.alias_removed` (40 → **43**), with the append-only `scorer` discriminant set (`"default_v1"`).
9. Docs (`docs/architecture/routing.md` deep-dive), invariants, **`0.6.0`**.

## Non-goals

- **Live request dispatch / streaming / the endpoint** — phase-7 (which feeds `RouterState` and emits real-traffic `route.decided` volume).
- **Prefill/decode-ratio and latency-requirement scoring** — the `RouteRequest` fields are *reserved, unscored* (Amendment 01's dimensions; phase-7 can't infer them reliably yet). Scoring them is v1.x.
- **Memory admission / footprint accounting** — deliberately absent (decision 4; the 0014/orchestrator era owns it if ever).
- **Strategos / plugin scorer loading** — the seam is one trait boundary; the WASM host is `future/0017`.
- **A policy DSL or config-file policy authoring** — the four presets are code-defined weight tables; the Mac app's "user-configurable policy table" (phase-8) selects among presets and edits aliases, it does not author scorers.
- **Hosted throughput measurement; embedding routing** (no embedding pools exist — the phase-2 generative filter).
- **Mesh / cross-node routing** — `node` filtering exists in the registry; canonical model identity across nodes is the deferred mesh question (Amendment 07).

## Background

### Why now, and what it consumes

Every input the engine needs now exists: routable pools with residency and paging policy (1, 2), real cost vectors and context windows on hosted pools (5), the class-override layer (1) with its conservative contract fixed in Amendment 07, `model_filter` taming catalogs (5), and the scorer-seam boundary recorded in the 0017 sweep. The ledger items this phase closes: the facts→class default, admission-vs-`final_ceiling` (closed as *deliberately none*), the on-demand bench trigger (throughput's first writer — as-built, `effective_throughput` is **always `None`**: 2.2 found no bench-read route and the probe never measures), and the seam.

### The normative contract already fixed (Amendment 07)

Stale residency is a latency miss to absorb, never an error — authoritative readiness is known only at dispatch. Routing to `paged_out` incurs a load-cost the scorer weights. Class-floored selection **excludes unclassified pools**; the facts→class default never claims capability from absent information. `paging_policy` is what lets the engine reason about a backend serving B while holding A. The engine implements this contract; it does not relitigate it.

## Architecture

### The crate and the pipeline

`proxenos-routing` (types + engine; no I/O — the kernel hands it registry snapshots and `RouterState`). The pipeline per request:

1. **Resolve the target**: alias-name lookup ▸ exact `model_variant_id` ▸ `NotFound`. An alias contributes its target (class floor or exact model), optional preset, and `allow_hosted`.
2. **Hard filters** over `list_routable_pools`: target match (class floor with unclassified excluded, or exact model), `context_window` fit (request `min_context` vs facts; `None` facts = conservative fail for a stated requirement, pass when unstated), modality, **the hosted gate** (request-or-alias `allow_hosted`, else Local sovereignty only).
3. **Score** survivors via the `RouteScorer` trait — default impl = the preset's weight table over residency, locality, cost, throughput (`None` = neutral), headroom (`concurrency_budget` − in-flight from `RouterState`).
4. **Emit** a `RouteDecision`: the ranked chain (the explicit fallback list), per-candidate `RouteExplanation` (every factor's contribution), the resolved-target record — or `NoEligiblePool` carrying the near-miss explanations (which filter eliminated each almost-candidate; hosted near-misses name the flag).

`decide()` always emits `route.decided` (decision 7): requestor, target string, resolution discriminant, selected pool or the no-eligible reason, preset, candidate count, `scorer` (`"default_v1"`, append-only set with a tripwire test).

### The presets (the documented weight tables)

`PreferLocal` (default), `PreferFastest`, `PreferCheapest`, `PreferLargestModel`. Each is a small table over the five factors — landed in the deep-dive verbatim so operators read what the engine does. `HostedOnlyWhenFlagged` from the README sketch is *retired as a preset*: the gate is structural (decision 1), not a policy choice. The daemon default preset is a config knob (`PROXENOS_ROUTE_POLICY`, the house env/flag pattern); a request or alias may override.

### Route aliases

Per design-notes decision 2: migration `0006_route_aliases` (plain name-keyed table — four columns, no blob), `RouteAlias { name, target: Class|Model, policy: Option<Preset>, allow_hosted }`, seeded four class aliases (idempotent, the recipe-seed pattern), CRUD RPCs, mutations audited. Resolution shadowing (an alias over a real model id) is deterministic and documented — operator's explicit choice.

### The bench trigger

A new `BackendAdapter::trigger_bench(endpoint, credential, model) → ThroughputSample` (default impl: typed `Unsupported`). `MlxAdapter` implements it against oMLX's own `/admin/api/bench/*` (trigger, poll to completion, read PP/TG — ground the exact route shapes against the live 0.4.2 `openapi.json`, the 2.2 enumeration's successor step). The kernel handler resolves the pool → backend → adapter, runs the bench, writes `record_pool_throughput` (which stamps `last_probed_at`, the phase-2 rule). Gated `gate_pool_manage` (it perturbs the backend — manage, not read). The CLI prints the consequence before running: *faults the model in; may evict resident models*.

### IPC + gating (tags 85–90)

| Tag | RPC | Gate |
|---|---|---|
| 85 | `route_dry_run` | `gate_pool_read` |
| 86 | `calibrate_pool` | `gate_pool_manage` |
| 87 | `set_route_alias` (upsert) | `gate_pool_manage` |
| 88 | `remove_route_alias` | `gate_pool_manage` |
| 89 | `list_route_aliases` | `gate_pool_read` |
| 90 | `get_route_alias` | `gate_pool_read` |

No new grant — routing is pool-registry-adjacent global infrastructure; the `PoolObserve`-split seam (distinguishable wrappers) already exists and these slot into it. Request/response protos in `ipc.proto` importing a new `proto/routing.proto` (the pools-import precedent); explicit-bool encodings per house pattern; `map_route_error_to_wire` explicit-match + warned catch-all (the `#[non_exhaustive]` rule).

## Implementation plan

### Milestone 6.1 — Types, storage, derivation (Session A; 2–3 days)

- The crate; `RouteRequest` (with the two reserved-unscored fields documented as such) / `RouteDecision` / `RouteExplanation` / errors; `RouteAlias` + migration `0006` + storage (plain table; the small-store pattern, not the blob pattern — note the deviation rationale in the migration header) + the seeded four; class derivation (override ▸ thresholds ▸ unclassified) with the thresholds table as named constants.
- Unit tests: derivation precedence, threshold edges, alias resolution order incl. shadowing, seed idempotency.
- Gate.

### Milestone 6.2 — The engine (Session A; 3–4 days)

- Hard filters, the four weight tables, `RouteScorer` + default impl, `RouterState`, chain + explanation assembly, `NoEligiblePool` near-miss reporting, the hosted gate.
- **Table-driven tests are the milestone's substance**: a fixture registry (local oMLX-shaped + hosted Anthropic/OpenRouter-shaped pools across residency/class/cost states) and a scenario table — every preset × (local-only, hosted-flagged, class-floor, exact-model, unclassified-exclusion, context-fit, headroom-exhausted, paged-out-penalty, no-eligible-with-near-misses). Determinism test: same inputs ⇒ identical chain, stable tie-break (document the tie-break: pool id lexicographic — boring and reproducible).
- Gate.

### Milestone 6.3 — Kernel + IPC + test-client (Session B; 2 days)

- `Kernel.router` wiring (registry-snapshot + `RouterState` plumbing), tags 85 + 87–90, the dispatch handlers on the `handle_pool_*` template, `route.decided` + the two alias kinds registered and emitted (40 → 43; count guards), test-client `route` (rendering the chain + explanation) and `route-alias` subcommands (CLI vocabulary = stored discriminants).
- e2e through the daemon socket: dry-run against seeded aliases; denial sweep arms for the six new tags (the 1.6 pattern); alias CRUD round-trip + audit assertions.
- Gate.

### Milestone 6.4 — The bench trigger (Session B; 1–1.5 days)

- `trigger_bench` (trait + `MlxAdapter` impl grounded against the live `openapi.json`; hosted default `Unsupported`), tag 86, the CLI with the consequence text, `record_pool_throughput` write-through.
- Wiremock test (trigger → poll → read → recorded); a manual/ignored live test against the operator's oMLX (a real bench, throughput visible in `pool get` afterward — the one live item this phase has).
- Gate.

### Milestone 6.5 — Docs + close (Session B; 1 day)

- `docs/architecture/routing.md`: the pipeline, the weight tables verbatim, the alias drift story, the explanation format, the 0017 seam boundary restated.
- Invariants (below); CLAUDE.md snapshot; the v1.0 README phase-6 section rewritten as-built (the preset retirement noted); **`0.6.0`** + ledger + the PRD as-built pass.
- Gate.

## Normative invariants (what reviewers must protect)

- **The hosted gate is fail-closed**: absent the explicit flag (request or alias), hosted pools are filter-excluded — `NoEligiblePool` over silent widening, always.
- **Unclassified pools never match a class floor** and the facts→class default never upgrades on absent information (Amendment 07, now enforced in code).
- **Stale residency is a latency miss, never a routing error**; `paged_out` is routable at a weighted cost.
- **Alias resolution is deterministic and total-ordered** (alias ▸ exact model ▸ not-found); shadowing is documented operator choice.
- **The probe still never benchmarks**; `trigger_bench` is operator-explicit, manage-gated, and the only throughput writer.
- **Every `decide()` emits `route.decided`** with requestor attribution; the `scorer` discriminant set is append-only — strategos changes who scores, never whether the chain records it.
- **Routing performs no memory admission** — backend self-enforcement is authoritative; revisit only via future/0014.

## Testing strategy

The 6.2 scenario table is the phase's center of mass (every preset × every filter dimension × determinism). Plus: derivation/alias unit tests (6.1); the daemon e2e + denial arms + audit assertions (6.3); wiremock bench + the one manual live bench (6.4); the count guards at 43 and the scorer-set tripwire.

## Acceptance criteria

1. `proxenos-routing` ships the pipeline per §architecture; the reserved-unscored fields documented.
2. Migration `0006`; aliases seeded/CRUD'd/audited; resolution order pinned by test incl. shadowing.
3. The hosted gate fail-closed with the near-miss explanation, pinned by scenario tests.
4. Class derivation per decision 3; unclassified exclusion pinned.
5. The four presets as documented weight tables behind `RouteScorer`; determinism + tie-break pinned; the preset retirement (`HostedOnlyWhenFlagged` → structural gate) recorded in the README rewrite.
6. Tags 85–90 gated through the existing wrappers; denial arms; explicit error mapping.
7. `route.decided` on every decide incl. dry-run; kinds at **43**; the scorer tripwire.
8. The bench trigger end-to-end with the consequence text; hosted typed-unsupported; the manual live bench run and its result visible via `pool get`.
9. `routing.md`, invariants, README as-built, **`0.6.0`** with the PRD as-built pass.
10. Standard gate green; no behavior change to any existing RPC.

## Risks and open questions

- **The bench route shapes** are the one external-grounding item (the 2.2 enumeration found no *read* route; the *trigger* route shapes are confirmed against the live `openapi.json` in 6.4 — stop-and-ask if triggering is also absent or write-only-weird).
- **Threshold bikeshed** — the params thresholds are named constants with an override table in front; they are defaults, not doctrine.
- **`RouterState` is unconsumed by live traffic until phase-7** — mitigated by synthetic feeding in the scenario tests and the dry-run path; the interface is the deliverable.
- **Alias/model shadowing** — deterministic and documented; the seeded prefix makes accidents unlikely.

## What this phase does NOT cover

Live dispatch/streaming (7); prefill-decode/latency scoring (v1.x); memory admission (0014-era); strategos/plugin loading (0017); policy authoring beyond preset selection (8 selects, never authors); hosted throughput; embeddings; mesh identity.

## Open questions deferred to implementation

- The registry-snapshot shape handed to the engine (borrowed query vs owned snapshot) — lean owned snapshot per decide (tens of pools; simplicity wins), note which.
- Whether `route_dry_run` accepts a preset override parameter (lean yes — it is the operator's what-if tool).
- The explanation wire encoding (structured proto vs preformatted strings) — lean structured (phase-8 renders it), with the CLI doing the formatting.
