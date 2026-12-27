# v1.0 — Single-machine platform phase plan

> **Status:** Active.
> **Related:** [decisions/0004-v1-product-pivot-fleet-orchestration.md](../../decisions/0004-v1-product-pivot-fleet-orchestration.md), [decisions/0005-defer-mesh-to-v2.md](../../decisions/0005-defer-mesh-to-v2.md), [decisions/0006-platform-with-sandboxed-harnesses.md](../../decisions/0006-platform-with-sandboxed-harnesses.md), [architecture/amendments/03-fleet-product-v1.md](../../architecture/amendments/03-fleet-product-v1.md), [architecture/amendments/06-platform-with-sandboxed-harnesses.md](../../architecture/amendments/06-platform-with-sandboxed-harnesses.md)

The v1.0 product is the single-machine, free, capability-gated platform for agentic harnesses described in [ADR-0006](../../decisions/0006-platform-with-sandboxed-harnesses.md). v1.0 is built on the foundation that shipped in code Phases 1–4.5e (see [`docs/foundation/`](../../foundation/)).

This README is the canonical phase plan for v1.0. The fleet README in the prior docs workspace was a staging document; this is the in-repo source of truth going forward.

## Phase plan

```
            ┌─────────────────────────────────────┐
            │ foundation/phase-1..4.5e (shipped)   │
            └───────────────────┬─────────────────┘
                                │
            ┌───────────────────┴─────────────────┐
            │ foundation close-out (4.7-4.10)      │
            │  prerequisite; 4.6 Wasmtime deferred │
            └───────────────────┬─────────────────┘
                                │
        ┌───────────────────────┼───────────────────────┐
        │                       │                       │
        ▼                       ▼                       ▼
  ┌───────────────┐     ┌───────────────┐     ┌───────────────┐
  │ v1.0/phase-1   │     │ v1.0/phase-2   │     │ v1.0/phase-3   │
  │ pool registry  │     │ oMLX backend   │     │ network policy │
  │ (single-mach.) │     │ adapter        │     │ framework      │
  └───────┬───────┘     └───────┬───────┘     └───────┬───────┘
          │                     │                     │
          └─────────────────────┼─────────────────────┘
                                │
            ┌───────────────────┴─────────────────┐
            │ v1.0/phase-4 harness recipes +       │
            │ macOS guest image extensions         │
            │ (depends on phase-3)                 │
            └───────────────────┬─────────────────┘
                                │
            ┌───────────────────┴─────────────────┐
            │ v1.0/phase-5 hosted-provider         │
            │ adapters (Anthropic, OpenAI, etc.)   │
            └───────────────────┬─────────────────┘
                                │
            ┌───────────────────┴─────────────────┐
            │ v1.0/phase-6 routing engine + policy │
            │ (depends on phases 1, 2, 4, 5)       │
            └───────────────────┬─────────────────┘
                                │
            ┌───────────────────┴─────────────────┐
            │ v1.0/phase-7 unified OpenAI-          │
            │ compatible endpoint                   │
            └───────────────────┬─────────────────┘
                                │
            ┌───────────────────┴─────────────────┐
            │ v1.0/phase-8 Mac control plane app   │
            │ + signed/notarized DMG distribution  │
            └─────────────────────────────────────┘
```

Phases 1, 2, and 3 can run in parallel after foundation close-out lands. Phase 4 depends on phase-3. Phase 5 depends on the capability framework (already shipped) but not on phases 1-4. Phase 6 depends on phases 1, 2, 4, and 5. Phase 7 depends on phase 6. Phase 8 can be sketched in parallel with 6-7 but cannot ship until they exist.

## Phase sketches

### foundation close-out (prerequisite)

Per [`docs/foundation/phase-4-summary.md`](../../foundation/phase-4-summary.md): the substrate is shipped through 4.5e and needs 4.7 (registry composition), 4.8 (IPC RPCs for sandbox management), 4.9 (e2e demo), and 4.10 (docs pass) to close. **4.6 (Wasmtime backend) is recommended for deferral to v1.x or v3+** because the v1.0 platform-with-sandboxed-harnesses framing makes WASM execution less urgent — harnesses run in native containers/VMs, not WASM. When built, 4.6 is the sibling component-host primitive per [`future/0017`](../../future/0017-wasm-component-host.md). This close-out unblocks the v1.0 product phases.

### v1.0/phase-1 — Pool registry (single-machine) — **SHIPPED `0.1.0`** ([PRD](phase-1-pool-registry.md) · [deep-dive](../../architecture/pool-registry.md))

The data structure that drives routing. A pool descriptor is `(host × model × backend)` per [Amendment 01](../../architecture/amendments/01-worker-tiering-and-provider-boundary.md) and [Amendment 02](../../architecture/amendments/02-inference-backends.md), with attributes for cost vector, sovereignty class, batch behavior, concurrency profile, effective throughput, acceleration features, endpoint URL, endpoint concurrency limit, and trust-class isolation. In v1.0, all pools have `host = local`; the multi-host generalization arrives at v2.0 mesh. Registry is durable (a new SQLite migration; specific number determined at PRD-write time — `0003_network_policy.sql` already shipped in v1.0/3.1, so this will be `0004` or later) and observable in the Mac app. Capability-gated via a new `PoolManage` grant for the management surface; the registry's *read* surface (which the routing engine consumes) is internal.

### v1.0/phase-2 — oMLX backend adapter — **SHIPPED `0.2.0`** ([PRD](phase-2-omlx-adapter.md) · [design notes](phase-2-design-notes.md) · [deep-dive](../../architecture/omlx-adapter.md))

The first backend adapter, implementing the OpenAI-compatible-adapter pattern from [Amendment 02](../../architecture/amendments/02-inference-backends.md). The `proxenos-backends` crate ships a `BackendAdapter` trait + `MlxAdapter` that probes a registered oMLX instance — `/health` (liveness), `/openapi.json` (version), `/v1/models/status` (per-model residency) — and `reconcile_pools` applies the result to the phase-1 registry: backend reachability/version/ceiling and one pool per generative model with residency + facts. The daemon runs it as its first periodic background task (immediate first tick = startup probe). **As-built deltas from this sketch**, each a deliberate phase-2 decision: the probe target is `/v1/models/status`, not `/v1/models` (the latter is catalog-only); the probe **never runs a calibration prompt** (faulting a model into a demand-paged backend evicts the operator's working set — `effective_throughput` reads a prior bench or stays `None`); inference *forwarding* is phase-7, not this phase (phase-2 produces registry state, it does not route). Later engines ship as additional adapters with the same shape — in-crate modules, not crates (the phase-9 `LmStudioAdapter` precedent; `VllmAdapter` landed the same way at the byzantion-arc `0.19.1` patch item).

### v1.0/phase-3 — Network policy framework

The substrate that v1.0/phase-4 (harness recipes) depends on for any harness needing more than `NetworkingMode::DaemonOnly`. Scope:

- `NetworkingMode::DnsAllowList(NetworkPolicy)` variant on `SandboxSpec`, where `NetworkPolicy` carries a typed allow list of `AllowedDestination { host_pattern: DnsHostPattern, ports, protocols }` plus flags (`allow_http`, `mitm_enabled`, `bandwidth_cap_bps`).
- Seccomp profile changes to allow DNS resolution but not arbitrary network.
- Outbound HTTPS handling: CONNECT-proxy or transparent-MITM decision (PRD investigates both; default is CONNECT passthrough preserving end-to-end TLS).
- Per-connection audit attribution (sandbox ID, recipe ID, destination).
- New `NetworkPolicy` capability grant gating recipe-declared egress.
- Updates to the Linux backend (libcontainer networking) and macOS AVF backend (vsock-mediated egress).

This phase is genuinely complex enough to warrant its own PRD rather than being folded into phase-4. See [`docs/prds/v1.0/phase-3-network-policy.md`](phase-3-network-policy.md) for the full spec and [`docs/architecture/network-policy.md`](../../architecture/network-policy.md) for the subsystem deep-dive. **Phase-3 is fully closed (milestones 3.1–3.10; workspace stamped `0.3.0`).** Mediated egress (empty-netns / NIC-less-guest → in-guest `HTTPS_PROXY` relay → daemon egress proxy) is proven allow-and-deny-live on both backends, gated by a real `NetworkPolicy` capability (create-time `requested ⊆ grant` + a per-connection re-check) and observable via `list_recent_network_events` (tag 61); MITM deep-audit is deferred to v1.x and refused at create (3.9). Its last open item, `get_network_policy_for_recipe` (tag 60) — a **v1.0/phase-4** deliverable by nature (it needs the recipe registry) — **resolved at v1.0/4.5**, which stamped the `0.3.0` version marker the convention anticipated.

### v1.0/phase-4 — Harness recipes + guest-image Node — **SHIPPED `0.4.0`** ([PRD](phase-4-harness-recipes.md) · [design notes](phase-4-design-notes.md) · [deep-dive](../../architecture/harness-recipes.md))

The harness integration story, as built:

1. **Recipe data model.** A `HarnessRecipe` declares: name, network policy (from phase-3), mount set (`Project`/`Work` roles; host paths arrive as launch params), credential handle refs (empty in v1 — the wiring lands with phase-5, its first consumer), lifetime hint (`Session` vs `OneShot`), setup command + entrypoint, and endpoint config (`base_url` *without* `/v1` + API flavor + model override → injected `ANTHROPIC_*`/`OPENAI_*` env). Persisted in SQLite (`0005`, blob-authoritative), managed via `RecipeManage`-gated RPCs at tags 80–84, launched server-side by `recipe_launch` — resolution + **capability pre-issuance** (the launch mints the lifecycle/network caps from the recipe's declared grants and returns them; the caller cannot widen) over the create core shared with sandbox-create. Tag-60 (`get_network_policy_for_recipe`) resolves the same stored policy, closing phase-3.
2. **One first-class recipe** (as-built delta from the original three): **Claude Code**, seeded idempotently and operator-removable, live-validated end-to-end on both backends (the real `npm install -g @anthropic-ai/claude-code` through the egress proxy + in-guest `claude --version`; host-level claude → oMLX inference validated live — the in-sandbox plain-http hop is [`future/0016`](../../future/0016-in-sandbox-plain-http-inference.md), resolved by phase-7's brokered endpoint). OpenCode / Open WebUI are operator-registered config, not v1.0 defaults.
3. **Guest image extensions.** Both Containerfiles gained Node 24 LTS via a digest-pinned `node:24-trixie-slim` donor stage; the Linux artifact is 68 MB compressed (the 200 MB ceiling holds — [`future/0015`](../../future/0015-recipe-base-image-layering.md) §1 stays deferred), byte-reproducibility recaptured at close.

Capability-gated via the **`RecipeManage`** grant (tag 24, the `PoolManage` precedent; one grant covers manage + launch in v1 — a `RecipeLaunch` split is deferred until delegated principals need launch-without-manage; the sketched `HarnessRun { recipe_patterns }` shape was not built). Full spec: [`docs/prds/v1.0/phase-4-harness-recipes.md`](phase-4-harness-recipes.md).

### v1.0/phase-5 — Hosted-provider adapters — **SHIPPED `0.5.0`** ([PRD](phase-5-hosted-adapters.md) · [design notes](phase-5-design-notes.md) · [deep-dive](../../architecture/backends.md))

Hosted providers as first-class backends, as built:

1. **Two adapters in `proxenos-backends`** (as-built delta from the sketched per-provider crates): **`AnthropicAdapter`** (paginated `/v1/models`, `x-api-key` + `anthropic-version`) and **`OpenAiCompatibleAdapter`** (base shape + opportunistic enrichment; **OpenRouter** is the first registered instance — its `context_length`/`pricing`/`modality` fields become real cost vectors and facts), both on the phase-2 `BackendAdapter` trait. Google/Cerebras/Groq/Together front through the compatible adapter as operator-registered instances; OpenAI-direct/Google-native adapters are v1.x fast-follows (their `BackendKind` variants exist). Hosted pools are always `Resident` under the new `PagingPolicy::Hosted`; `BackendConfig.model_filter` (prefix semantics) tames the ~300-model catalogs at reconcile.
2. **Credentials via the broker, not a new grant** (as-built delta: no `LlmInference` capability — that authority story belongs to phase-6/7 routing): `BackendConfig.credential` names an enrolled credential; the daemon-internal **`CredentialResolver`** (`Broker::resolve_for_daemon`, `Zeroizing` cache, per-resolution `credential.resolved` audit — kind 40, 401 → re-resolve → retry-once, credential-failure-is-probe-failure) authenticates probes. Harness keys ride recipe `credential_handles` → launch-issued session-bound handles → the foundation-4.9 spawn-time injection (zero new injection code).
3. **The recipe arc + the flagship validation.** The seed renamed `claude-code-local`; `claude-code-api` documented + registered programmatically (`claude_code_variant`, `recipe register --base-url/--model/--credential`); subscription OAuth **excluded by policy** (`sk-ant-oat*` enrollment refusal; the `claude-code-subscription` mount-pattern runbook, interactive-only, normative). The flagship live e2e — in-sandbox Claude Code → `api.anthropic.com` with a brokered key through the CONNECT egress — **passed on both backends** (AVF + youki, 2026-06-11): the first fully working in-sandbox harness round-trip.

Full spec + the recorded validation outcome: [`docs/prds/v1.0/phase-5-hosted-adapters.md`](phase-5-hosted-adapters.md).

### v1.0/phase-6 — Routing engine + policy — **SHIPPED `0.6.0`** ([PRD](phase-6-routing.md) · [design notes](phase-6-design-notes.md) · [deep-dive](../../architecture/routing.md))

The decision layer. Given an inbound request and current pool registry state, pick a target pool — a ranked candidate chain with per-candidate explanations, or a `NoEligiblePool` near-miss report. The pure `proxenos-routing` crate; the kernel hands it owned registry snapshots and `RouterState` (no live traffic until phase-7's endpoint feeds it). Routing ships **mechanism + a conservative default policy in proxd**; the policy-scorer seam is reserved for `strategos` ([`future/0017`](../../future/0017-wasm-component-host.md)), which assumes the policy layer only once fully integrated.

As-built deltas from the sketch above:

1. **Four presets, not five — the hosted gate is structural.** `prefer_local` (default), `prefer_fastest`, `prefer_cheapest`, `prefer_largest_model`; `route-hosted-only-when-flagged` was **retired as a preset** — the fail-closed `allow_hosted` gate is a *structural* hard filter (request- or alias-level opt-in), not a policy choice (design-notes decision 1).
2. **Six scoring factors, not the sketch's dimension list.** residency · locality · cost · throughput · headroom · **capability** (the sixth, added at 6.2 to give `prefer_largest_model` a dimension). Amendment 01's **prefill/decode-ratio** and **latency-budget** are *reserved, unscored* fields — phase-7 can't infer them reliably yet. Each preset is a documented weight table (verbatim in the deep-dive); ties break pool-id-lexicographic.
3. **Route aliases** (the ergonomic, drift-tolerant, strategos-replaceable layer): migration `0006`, seeded `proxenos/{small,mid,large,frontier}`, CRUD over IPC, deterministic alias ▸ exact-model ▸ not-found resolution. The "policy table user-configurable in the Mac app" (phase-8) *selects* presets and edits aliases — it does not author scorers.
4. **The bench trigger (6.4)** — `pool calibrate` → `BackendAdapter::trigger_bench` → oMLX's `/admin/api/bench/*` (grounded live: `start` → poll `/results` → `gen_tps`) → `record_pool_throughput`, throughput's only writer; the periodic probe still never benches; hosted is typed-`Unsupported`. The handler is the one dispatch-reachable `resolve_for_daemon` caller (a deliberate narrowing — see [invariants.md](../../architecture/invariants.md)).
5. **No new grant** — routing is pool-registry-adjacent infra, `PoolManage`-gated (tags 85–90). Decisions audited (`route.decided`) with full requestor attribution ([Principle 14](../../architecture/principles.md)); the `scorer` discriminant (`default_v1`) is append-only. The long-RPC async-status pattern (`calibrate_pool` + `recipe_launch`) is recorded as [`future/0018`](../../future/0018-async-long-rpc-status.md).

### v1.0/phase-7 — Unified OpenAI-compatible endpoint

The harness-facing interface. The daemon exposes `http://<canonical>/v1/{chat/completions,embeddings,models}` for any OpenAI-compatible harness. Inside a v1.0 sandbox, the canonical name is resolvable via the daemon socket bind-mount (likely a `daemon.proxenos.local` alias or similar). Outside a sandbox (for non-sandboxed-harness users who opt in), the endpoint is `http://127.0.0.1:<port>/v1`. Requests annotated with requestor, routed via phase-6 engine, streamed back with normal OpenAI streaming semantics.

### v1.0/phase-8 — Mac control plane app + distribution

The flagship UX surface. Native macOS app (SwiftUI). Surfaces:

- **Onboarding** — install, optionally configure oMLX or hosted providers, configure a harness recipe, first request — under 10 minutes for a user with oMLX already installed.
- **Credential management** — enroll, rotate, revoke; per-credential capability/handle visibility; audit of recent uses.
- **Routing policy configuration** — visual policy editor; live preview of routing decisions for sample requests.
- **Pool overview** — model availability, current load, effective throughput, last-used timestamps; per-host status (single host in v1.0).
- **Harness recipes** — enrolled recipes, edit/disable/run; per-recipe sandbox status; one-click "Run Claude Code in sandbox" launcher; per-recipe audit view.
- **Audit/telemetry view** — chronological view of consequential events filtered by harness, sandbox, capability, credential.
- **Backend status** — oMLX connectivity, hosted-provider reachability, sandbox runtime health.

**Distribution and updates:**

- **Signed and notarized DMG** as primary distribution. Apple Developer signing identity handles code signing; `notarytool` handles notarization; one-time CI setup makes the release process automatic.
- **Homebrew Cask** as secondary channel.
- **Sparkle** for in-app updates. Static signed appcast hosted on a CDN. Daemon ships inside the Mac app bundle as a helper binary registered with launchd; daemon updates piggyback on Mac app updates. *(Note, 2026-12-26: an update replaces `proxd`'s file and leaves the running daemon as it is. The app offers the refresh.)*
- **No hosted update server.** Zero per-user infrastructure cost.

## v1.0 acceptance — soft public availability gate

v1.0 ships to soft public availability when:
- All eight v1.0 phases above are feature-complete and tested.
- The success metrics from the product brief (in the prior docs workspace; will land at `docs/prds/v1.0/product-brief.md` as a follow-up) are met.
- Quality bar passes (defined at feature-complete).
- Update mechanism end-to-end verified.

## v1.1 and v1.2

Incremental backend additions:

- **v1.1** adds Lemonade backend (`v1.1/phase-1` — as an in-crate adapter in
  `proxenos-backends`, the phase-9 pattern; the original separate-crate sketch
  is superseded).
- **vLLM — SHIPPED early** (superseding this section's `v1.2/phase-1` +
  `proxenos-backend-vllm`-separate-crate sketch): it landed as a
  **byzantion-arc patch item at `0.19.1`** — `VllmAdapter` in
  `proxenos-backends`, dual-flavor (vLLM core ships the native Anthropic
  `/v1/messages` since v0.11.1), live-proven on Odin 2026-07-16. PRD:
  `docs/prds/byzantion/vllm-backend.md`.

No other phases planned in v1.1 or v1.2.

## v2.0 (sketch only)

v2.0 adds multi-machine inference distribution over a direct mesh; paid tiers tied to mesh infrastructure costs. **The generation is code-named Byzantion** (poleis codenames, [`docs/naming.md`](../../naming.md)) **and its phase plan lives at [`docs/prds/byzantion/README.md`](../byzantion/README.md)** (phase-1 opened 2026-07-01); the sketch below is the original and stands as the historical record. Brief shape:

- v2.0/phase-1: mesh transport (WireGuard vs Noise decision — **resolved by [ADR 0015](../../decisions/0015-mesh-transport-iroh.md): iroh/QUIC**; PRD: [`../byzantion/phase-1-mesh-transport.md`](../byzantion/phase-1-mesh-transport.md), OPEN as `byzantion/phase-1`)
- v2.0/phase-2: fleet coordination + hosted control plane
- v2.0/phase-3: cross-machine identity and audit
- v2.0/phase-4: fleet-aware routing
- v2.0/phase-5: fleet Mac UI
- v2.0/phase-6: billing and subscription

## Open questions specific to v1.0

- **Mac control plane: SwiftUI assumed.** Tauri/Electron is a path to cross-platform parity faster but compromises Mac-native feel. Confirm at v1.0/phase-8 PRD time.
- **Whether to ship 4.6 (Wasmtime) in v1.0 substrate close-out.** Recommended deferral; final call at foundation close-out planning.
- **DNS resolution path in phase-3.** CONNECT proxy vs transparent MITM — phase-3 PRD investigates both.
