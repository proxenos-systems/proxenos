# PRD: phase-9 — LM Studio backend integration

> **Status:** As-built (closed 2026-06-20, `0.9.0`). Shipped `BackendKind::LmStudio`
> (Local, dual-flavor) + `LmStudioAdapter` (native `/api/v1/models` probe), the
> dual-flavor dispatch + routing coverage, the `local_engine_*` onboarding
> generalization, and the macOS brokered flagship. Field-level decisions 2 & 3 were
> re-grounded against a live `/api/v1` instance — see the design-notes "Amendments
> / as-built corrections". **Live-proof:** the macOS in-sandbox brokered flagship
> (`live_macos_recipe_launch_claude_code_broker_lmstudio`) PASSED live — recorded
> 2026-06-20: claude-code → broker → daemon → LM Studio, brokered keyless reply,
> `route.decided` `sandbox:<id>`→`proxenos/default`→the LM Studio pool (acceptance
> #5 met by a recorded run, not an assertion). The **Linux** youki→LM Studio run is
> the next phase's hard acceptance gate (the Linux GUI/LM Studio bringup).
> Original status: Draft, ready for the executor to turn into an implementation plan.
> **Priority:** The pre-mesh backend-generalization feature — a second *local* engine (LM Studio) alongside oMLX, which (a) generalizes the backend layer past the single-engine assumption and (b) gives Linux a local backend Claude Code can reach, the concrete prerequisite for running the UI + backends e2e on Linux. Close bumps the workspace minor (**`0.9.0`** — confirm the naming/version per the design-notes header).
> **Read first:** [`phase-9-lmstudio-design-notes.md`](phase-9-lmstudio-design-notes.md) — its nine decisions are locked; this PRD assumes them. The executor builds the detailed step plan from this pair (the established division: PRD → agent plan → agent execution).
> **Model/effort plan (two sessions):**
> - **Session A = M1 + M2** — Claude **Opus 4.8, high**: the adapter + dispatch wiring. Fixture-driven and pattern-following (`MlxAdapter`/`mlx.rs` is the template), with real external grounding — not novel enough for xhigh, but not mechanical either.
> - **Session B = M3 + M4** — Claude **Opus 4.8, high**, with **Fable 5 + per-turn max reserved** only if M3's live work hits genuine unknown-unknowns: the live flagship on both platforms + UI detection + docs/close. Lower-risk than the phase-4/7 live-guest work because the **sandbox transport is unchanged** (LM Studio is a daemon-side HTTP dispatch target, the phase-5 hosted-adapter risk profile); the real risk is fixtures-vs-live-API drift, which is a stop-and-ask/re-ground, not a model bump.
> **Estimated effort:** ~1–1.5 weeks.

## Phase summary

Add LM Studio as a second local inference engine. LM Studio is a flavor-peer to oMLX — it serves both the OpenAI `/v1/chat/completions` and the native **Anthropic `/v1/messages`** surfaces — so Claude Code reaches it with no translation, and unlike oMLX it runs on Linux. The work is a new `BackendKind::LmStudio` (Local, dual-flavor), a new `LmStudioAdapter` probing LM Studio's **native `/api/v1/models`** endpoint (richer than the OpenAI model list: `state`, `max_context_length`, native `quantization`, `type`, `capabilities`), the one-line-each routing/flavor/sovereignty wiring, and the live proof that the founding flagship now runs on Linux as well as macOS. Inference dispatch, the sandbox transport, credentials, routing, audit, and the app's panes are reused unchanged; the per-engine surface is deliberately confined to the adapter and the `flavor_admits_kind`/sovereignty mappings (design-notes decision 7).

## Goals

1. `BackendKind::LmStudio`, `SovereigntyClass::Local`, and `flavor_admits_kind(LmStudio)` admitted on **both** flavors (the `Mlx` precedent) — the exhaustiveness/compile-checked changes.
2. `LmStudioAdapter` (a new `crates/proxenos-backends/src/lmstudio.rs`, modeled on `mlx.rs`): liveness + mandatory `/api/v1/models` probe via the `origin()` helper; normalization per design-notes decision 2 (generative filter, residency, native quant, context, capabilities); `trigger_bench → Unsupported`.
3. Residency mapping per decision 3 (`not-loaded`→`PagedOut`, `loaded`→`Evictable`, `Resident` reserved), with a branch-covering unit test.
4. Wire `LmStudioAdapter` into the daemon's adapter set (one `Box::new` in `main.rs`) and the reconcile path; register an LM Studio backend (`{kind: LmStudio, endpoint_url, credential: Option}`) end-to-end.
5. Inference dispatch to LM Studio for **both** flavors, byte pass-through, no translation; the seeded `claude-code` recipe routes to an LM Studio pool unchanged.
6. Optional credential (keyless default; `Bearer`/`x-api-key` when the operator enables LM Studio auth) via the existing bind-time resolver — no new credential code.
7. App onboarding **detects** a running LM Studio (default `:1234`) and offers registration; the backend/pool panes render LM Studio pools (kind label + residency) with no new panes; engine ops deep-link/CLI-point out (the oMLX tenets, per-engine).
   > **Note (2026-12-29):** since #1193, Setup names no model server and no longer points to LM Studio's own app or command line. It has one row for each model server that it finds (rr-operator-3279, rr-operator-3284). "Manage in oMLX" is still on the Pools page.
8. The **live flagship on both platforms**: in-sandbox Claude Code → daemon → LM Studio (Linux *and* macOS), `route.decided` attribution asserted, the alias default proven; plus an OpenAI-flavor harness round-trip to exercise the `/v1/chat/completions` path.
9. `docs/architecture/landscape.md` entry (dual-flavor local-engine consolidation); the `docs/future/0027` generic-calibrator note; the design-notes amendments + as-built pass; **`0.9.0`**.

## Non-goals

- **Cross-flavor translation** — unneeded (LM Studio is dual-flavor); the phase-7 v1.x deferral stands.
- **A generic synthetic throughput calibrator** — recorded as `future/0027`; `trigger_bench` stays `Unsupported` for LM Studio here.
- **`loaded_context_length` precision, embedding routing, the `lms`-CLI control surface, model loading/unloading from the app** — engine management is out (decision 8); `max_context_length`-as-fact and the JIT/failover behavior (decision 3) are the v1 story.
- **Ollama / llama.cpp / `Lemonade` / `Vllm`** — same shape, future engines; this milestone establishes the pattern (decision 7), it does not implement them.
- **Any change to the sandbox transport, the egress posture, the credential model, routing scoring, or audit kinds** — all reused unchanged (kinds stay **43**).

## Background

The backend layer was built single-engine (oMLX) but anticipated more: `BackendKind` already reserves `Lemonade`/`Vllm`, the adapter set is an `Arc<[Box<dyn BackendAdapter>]>` built once in `main.rs`, and the `origin()`-derives-paths helper exists precisely so a backend's probe path can diverge from its `/v1` inference base. LM Studio is the first engine to exercise that generality, and it's the right first one: it's cross-platform (the Linux unblock), and its native `/v1/messages` support makes it a true oMLX peer rather than an OpenAI-only second-class backend. The single subtle finding the executor must respect is the **flavor fact** (decision-notes §"two facts"): get `flavor_admits_kind` and sovereignty right and Claude Code routes to LM Studio natively; get either wrong and the founding flagship silently can't reach a local Linux engine.

## Architecture

`LmStudioAdapter` is a near-structural copy of `MlxAdapter`, differing only in the four per-engine specifics:

1. **Probe** (`{origin}/api/v1/models`): liveness GET, then the mandatory model-list fetch (the destructive-empty-result rule); deserialize the documented shape (`id`, `type`, `state`, `max_context_length`, `quantization`, optional `capabilities`/`loaded_context_length`, allow-unknown to absorb LM Studio's additive fields); filter to generative (`type ∈ {llm, vlm}`); map each surviving model to a pool fact. Use the `origin()` helper — do **not** join onto the stored `/v1` base.
2. **Residency** (decision 3): a small `derive_residency(state)` with the two-state mapping and the `Resident`-reserved comment, branch-tested.
3. **Flavor** (`flavor_admits_kind`): `LmStudio` in both arms; add a routing scenario row proving an LM Studio pool is admitted for `/v1/messages` *and* `/v1/chat/completions`, and (the sovereignty check) that it routes **without** `allow_hosted` (it's Local).
4. **Calibration**: `trigger_bench → Unsupported` (default-impl-equivalent; a hosted-adapter-style typed error).

Inference, transport, credentials: **no new code** — the endpoint's `inference_url` already produces `{origin}/v1/messages` and `{origin}/v1/chat/completions` from the stored endpoint_url; the bind-time resolver already attaches an optional backend credential; the broker channel is untouched. Registration: an LM Studio backend is `{kind: LmStudio, endpoint_url: "http://localhost:1234/v1", credential: None|Some, model_filter}` — the `/v1`-suffixed endpoint_url convention (4.7), from which the adapter derives the `/api/v1` origin and the endpoint derives the `/v1/...` inference paths.

## Implementation plan (milestones — the executor refines into a step plan)

### Milestone 9.1 — The adapter + the kind/flavor/sovereignty wiring (Session A)
`BackendKind::LmStudio` + `Local` sovereignty + `flavor_admits_kind` both arms (chase the compile errors the exhaustive matches surface — that's the design working). `lmstudio.rs` with the probe, normalization, residency mapping, and `Unsupported` bench. **Fixtures captured against a live LM Studio instance** (both residency states, version-stamped, dated dir — the oMLX procedure), and unit tests over them: generative filter (embeddings skipped), residency branches, native-quant/context extraction, the origin-path construction. Wire into the adapter set.

### Milestone 9.2 — Registration + dispatch end-to-end (Session A)
Register an LM Studio backend through the daemon; reconcile → pools appear with correct residency/sovereignty/flavor. Wiremock the **dual-flavor** dispatch (`/v1/messages` and `/v1/chat/completions`): success, the model rewrite asserted at the mock, the keyless and the auth-enabled (Bearer) paths, failover, and the routing scenario rows (LM Studio admitted on both flavors, routes without `allow_hosted`). Confirm the seeded `claude-code` recipe resolves to an LM Studio pool in a dry-run.

### Milestone 9.3 — The live flagship, both platforms (Session B; the centerpiece)
LM Studio headless (`lms server start`) on **Linux** and **macOS**; a small model loaded (or JIT enabled). Drive the founding loop: `recipe_launch` the seeded `claude-code` → in-guest `claude -p` round-trip **through the daemon to LM Studio** → assert a `route.decided` with `sandbox:<id>` attribution selecting the LM Studio pool, the alias default working with no recipe edit, the keyless path (or auth, if cheap). Plus an OpenAI-flavor harness (or a direct `/v1/chat/completions` client) to exercise that path. Gate the live drives behind an env var (the `PROXENOS_LIVE_*` idiom; LM Studio reachability is the skip condition). **Stop-and-ask** if the live API shape diverges from the captured fixtures (re-ground, don't paper over) or if anything would touch a normative posture.

### Milestone 9.4 — UI detection + docs + close (Session B)
App onboarding: detect a running LM Studio at the configured/default endpoint and offer registration (the oMLX detect-and-offer flow); confirm the backend/pool panes render LM Studio pools correctly (no new panes); engine-management intents deep-link/CLI-point out. `landscape.md` entry; the `future/0027` generic-calibrator doc + its index row; the design-notes amendments dated; the README/as-built pass recording LM Studio as the second local backend and the Linux-flagship generalization; **`0.9.0`** + ledger.

## Normative invariants (what reviewers must protect)

- **LM Studio is `Local`** — it routes without `allow_hosted`; mis-classifying it `Hosted` is a regression that severs Claude Code from local Linux inference.
- **Residency is honest** — `loaded`→`Evictable` (never `Resident`); the probe still **never benchmarks** and never faults a model in to measure (the bench stays operator-triggered and, for LM Studio, `Unsupported`).
- **The probe's empty result is destructive** — a reachable LM Studio with an unreadable/failed `/api/v1/models` is `Err`, never reachable-with-no-pools (the phase-2 rule).
  *(2026-12-22: until this date a 200 answer with an empty list was still read as reachable with no pools, for LM Studio and oMLX, and removed every pool. It is an `Err` now; a list that names only non-generative models still removes them. `owed/release-readiness/t13/29`.)*
- **No translation, no transport change** — both flavors pass through byte-for-byte; the broker channel and egress posture are untouched; audit kinds stay **43**; no new credential code.
- **Engine management stays out** — the app never loads/unloads/downloads/quantizes LM Studio models (the oMLX tenets, per-engine).
- (Generalization) the four per-backend specifics (probe, residency, flavor, calibration) are the *only* per-engine surface; downstream stays backend-generic.

## Testing strategy

Fixtures captured against a live LM Studio instance are the unit-test backbone (both residency states; the generative filter, residency branches, native quant/context, origin-path). Wiremock covers dual-flavor dispatch + the auth/keyless/failover paths. Routing scenario rows pin the flavor-admission and the Local-routes-without-`allow_hosted` properties. The live flagship on both platforms is the integration truth (env-gated, LM-Studio-reachability skip). Re-grounding against the live API at 9.1 and 9.3 is the defense against fixture drift — the find that the oMLX work repeatedly rewarded.

## Acceptance criteria

1. `BackendKind::LmStudio` Local + dual-flavor; the exhaustive matches updated; routing rows pin both-flavor admission and Local-without-`allow_hosted`.
2. `LmStudioAdapter` probes `/api/v1/models` via `origin()`, normalizes per decision 2, maps residency per decision 3, returns `Unsupported` for bench; unit-tested over live-captured fixtures.
3. An LM Studio backend registers and reconciles to pools with correct residency/sovereignty/flavor; the seeded `claude-code` dry-run resolves to it.
4. Dual-flavor dispatch works (wiremock: rewrite asserted, keyless + Bearer, failover); the broker channel and egress show no diff.
5. **The live flagship passes on both Linux and macOS**: in-sandbox Claude Code → daemon → LM Studio, attribution + pool selection asserted via `route.decided`, alias default unedited; the OpenAI-flavor path exercised.
6. App detects a running LM Studio and offers registration; panes render LM Studio pools; engine ops point out.
7. `landscape.md`, `future/0027`, the design-notes amendments, the as-built pass; **`0.9.0`**.
8. Standard gate green; audit kinds at **43**; no new external dep beyond what `reqwest`/the existing stack already provides.

## Risks and open questions

- **Fixtures vs. the live API** — the one real external-grounding risk (the native `/api/v1` shape, the exact `state` values, whether `capabilities`/`loaded_context_length` are always present). Capture against a live instance at 9.1; re-verify at 9.3; stop-and-ask on divergence.
- **Native API version skew** (v0.4.0 promoted `/api/v0`→`/api/v1`) — target `/api/v1`, record the probed version; decide whether to fall back to `/api/v0` for older installs or to require a minimum LM Studio version (lean: require ≥0.4.1, since that's also the `/v1/messages` floor — note it).
- **JIT-disabled, nothing loaded** — every pool `PagedOut`; routing picks one, dispatch fails clean, the chain fails over (no special handling — confirm the failover path covers it in a live or wiremock case).
- **Linux LM Studio operationalization** — headless `lms server start` in the CI/devbox lane (pairs with the rootless-operationalization follow-ups); if hosted CI can't run LM Studio, the live flagship is devbox-gated like the PTY twin (the `PROXENOS_LIVE_*` idiom).

## What this phase does NOT cover

Cross-flavor translation; a generic calibrator (`future/0027`); embedding/`loaded_context_length` precision; other local engines (Ollama/llama.cpp/`Lemonade`/`Vllm`); any sandbox-transport, egress, credential-model, routing-score, or audit-kind change; the mesh work.
