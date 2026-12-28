# PRD: v1.0/phase-5 — Hosted adapters

> **Status:** **SHIPPED `0.5.0`** (milestones 5.1–5.5). As-built deep-dive: [`docs/architecture/backends.md`](../../architecture/backends.md) (the trait, all three adapters, the resolver, the plaintext rules; generalized from `omlx-adapter.md`) + the recipe runbooks in [`docs/architecture/harness-recipes.md`](../../architecture/harness-recipes.md); empirical foundation: [`phase-5-design-notes.md`](phase-5-design-notes.md). The flagship validation outcome is recorded in §"5.5 — Recipes, live validation, close" below; integration deviations live in the commit bodies (the 5.3 grounding-forced revision is also summarized in CLAUDE.md).
> **Priority:** v1.0 — the second producer family for the pool registry, the credential broker's return to the critical path, and the unlock for phase-6 (routing formally depends on 1, 2, 4, 5). Phase-5 close bumps the workspace to **`0.5.0`**.
> **Executor plan (three sessions, two configurations; switching is an expense):**
> - **Session A = 5.1 + 5.2** — Claude Fable 5, **xhigh**; escalate the 5.2 design/plan-approval turn to **max** (credential-plaintext handling + audit semantics — the 2.2/4.3 precedent class).
> - **Session B = 5.3 + 5.4** — Claude Opus 4.8, **high** (template work against `MlxAdapter` + unblocking existing machinery; the phase-2 workhorse config).
> - **Session C = 5.5** — Claude Fable 5, **high**; reserve per-turn **max** for live-found deep bugs (the 4.7 precedent: live runs are where unknown-unknowns surface).
> - Sonnet 4.5 is deliberately not used: the only Sonnet-shaped milestone (5.4) is too small to justify two config switches, and everything else touches wire contracts, credential plaintext, or live debugging.
> **Sequencing:** After phase-4 (`0.4.0`). Independent of phase-6/7 (which consume it). The empirical/decision foundation is [`phase-5-design-notes.md`](phase-5-design-notes.md) — read it first; its five decisions are locked.
> **Estimated effort:** 1.5–2 weeks.

## Phase summary

This phase makes hosted providers first-class backends: an **`AnthropicAdapter`** and an **`OpenAiCompatibleAdapter`** (whose first registered instance is OpenRouter) probe their `/models` catalogs into the pool registry — always-resident pools under a new `PAGING_POLICY_HOSTED`, with cost vectors probe-derived where the API offers them — authenticated through a new daemon-internal credential resolver with bounded plaintext lifetime and per-resolution (not per-probe) audit. It wires the recipe `credential_handles` path end-to-end (removing phase-4's deliberate `Unsupported` rejection) so a sandboxed harness can receive a brokered API key at spawn, and it closes on the flagship live validation: **sandboxed Claude Code against the real Anthropic API** — the first fully working in-sandbox harness, because hosted endpoints are HTTPS and HTTPS rides the CONNECT-only egress that `future/0016` blocks for plain-HTTP local inference.

Subscription OAuth tokens are **excluded from the broker by policy** (design-notes decision 2): enrollment hard-refuses them, and the compliant mount-based recipe pattern is documented instead.

## Goals

1. `PagingPolicy::Hosted` (proto tag 4, discriminant `"hosted"`, Amendment 07 note); hosted pools always `Resident`.
2. `BackendConfig` gains `credential: Option<CredentialId>` and `model_filter: Vec<String>` (prefix semantics per design-notes decision 4), through proto/codec/validation/registry round-trip.
3. A daemon-internal credential resolver: resolve-and-cache (`Zeroizing`), **`credential.resolved`** audit kind (39 → 40) emitted per resolution with an append-only `consumer` discriminant set, `401`-triggered re-resolution, credential-failure → backend `Unreachable` with failure isolation.
4. Enrollment hard-refuses `sk-ant-oat*` secrets with an error naming the subscription runbook pattern.
5. `AnthropicAdapter` (paginated `/v1/models`, `x-api-key` + `anthropic-version`) and `OpenAiCompatibleAdapter` (base shape + opportunistic OpenRouter enrichment: context length, pricing → cost vectors; `Authorization: Bearer`), both on the phase-2 `BackendAdapter` trait, fixture-tested.
6. The reconcile applies `model_filter` before upsert; filtered-out ⇒ unserved (narrowing the filter removes pools on the next pass — documented behavior).
7. Recipe credential-handle wiring: `resolve_launch` issues a handle per `CredentialHandleRef` and emits `EnvValue::Credential { handle_id, operation }` spec entries — the existing spawn-time injection does the rest; the `RecipeError::Unsupported` rejection is removed.
8. The recipe arc: seeded recipe renamed `claude-code-local`; `claude-code-api` documented + registered by the live e2e (not seeded — design-notes decision 3); `claude-code-subscription` runbook mount pattern (date-stamped, interactive-only, never automation-driven).
9. The flagship live validation: in-sandbox Claude Code → `api.anthropic.com` with a brokered key, through the CONNECT egress.
10. Docs, invariants, **`0.5.0`**.

## Non-goals

- **Routing/cost-aware selection** — phase-6 (this phase produces its inputs: hosted pools, real cost vectors).
- **The brokered inference endpoint** — phase-7 (which also dissolves the transitional recipe split back to one `claude-code`).
- **Google / OpenAI-direct adapters** — v1.x fast-follows; their `BackendKind` variants exist.
- **Subscription OAuth brokering** — excluded by policy, permanently (the mount pattern is the supported posture).
- **Operator price-override surface** — phase-6 decides if it wants one; no static price tables (they rot).
- **Multi-user credential/backend ownership semantics** — recorded in the design-notes, deferred to v2.
- **On-demand hosted "calibration"** — hosted throughput is whatever the provider gives; `effective_throughput` stays `None` (phase-6's concern if ever).

## Background

### Why now

Four consumers queued on this phase: the recipe `credential_handles` field (phase-4 ships it schema-only with a loud launch-time rejection), `BackendConfig`'s credential slot (phase-2 reserved it in a comment), the phase-2 `None`-boundary watch-item (verified no-bite here), and phase-6's dependency list. It is also the earliest point the platform delivers a *complete* in-sandbox harness experience — the local path waits on phase-7, the hosted path does not.

### What already exists (the machinery this phase rides)

The injection pipeline is **done and live-proven** (foundation 4.9, both platforms): `EnvValue::Credential { handle_id, operation }` in the sandbox spec; the supervisor resolves via the broker at spawn, injects pre-exec, drops the secret (zeroize); audit records the handle id, never bytes; the heap-scrub test pins that create-time produces no plaintext. `SandboxCreateRequest` carries **no credential field** — credentials ride the spec. So 5.4 is *translation + handle issuance*, not new plumbing. The adapter pattern, reconcile loop, failure isolation, and `record_backend_probe` (fresh-stamp-on-failure) are phase-2's, reused verbatim.

### The policy context (decision 2's basis)

Anthropic's consumer-terms clarification (Feb 19, 2026) and enforcement (Jan 9 / Apr 4, 2026) prohibit subscription OAuth tokens in any non-official product or service, and explicitly list keychain/credential-file extraction-for-reuse among the banned patterns — which is mechanically what brokering would be. The mount-based recipe keeps the official binary managing its own OAuth state, untouched by Proxenos, inside a sandbox whose CONNECT tunnel never even sees the token. The runbook section carries its own date stamp; the policy messaging has been volatile.

## Architecture

### 5.1 — Groundwork (types/proto) — **SHIPPED 2026-06-10** (`1569ffe`)

- `PagingPolicy::Hosted` + `PAGING_POLICY_HOSTED = 4` + `paging_policy_str` arm `"hosted"` (append-only discriminant) + the Amendment 07 variant note. **Explicit-arm discipline**: fix every compile error the new variant raises with an explicit arm, never a widened wildcard; run the `_ =>` audit over `PagingPolicy` matches after the build is green (the `Attenuable`-class trap generalizes).
- `BackendConfig.credential: Option<CredentialId>`, `BackendConfig.model_filter: Vec<String>`; mirrored on `BackendInstance` (blob); proto fields (append-only tags) on `BackendConfigProto`/`BackendInstanceProto` and the register RPC; codec arms; validation (filter entries non-empty after trim; credential id parseable).
- The `None`-boundary verification test (design-notes decision 5): hosted-shape register → reachable probe with `None` version/ceiling → preserved `None`; the watch-item language is confirmed, not amended.

### 5.2 — The credential resolver (the load-bearing design) — **SHIPPED 2026-06-10** (`f7db037`)

Per design-notes decision 2. A daemon-side `CredentialResolver` owning a `Zeroizing` cache keyed by `CredentialId`:

- `resolve(credential_id, consumer) → Secret`: cache hit returns; miss reads through the broker (working name `resolve_for_daemon` — **ground the exact integration point against the broker's real surface**; `use_handle_from_sandbox` is the wrong door, the probe is not a sandbox), emits **`credential.resolved`** `{ credential_id, consumer, backend_id }`, caches.
- Invalidation: API `401` → evict + single re-resolve + retry once, then fail the probe pass for that backend; revoked/missing at resolve → fail. **Stop-and-ask if credential rotation is not detectably surfaced** by the broker/store (the design assumes a rotate leaves the id stable and the next resolve returns new bytes — verify).
- Failure → `record_backend_probe(_, false, None, None)` (fresh `last_probed_at`, transition-only reachability audit — the phase-2 refinement-C guarantee extends to credential failure) + a log line distinguishing auth-failure from network-unreachable. Never aborts the loop; no new reachability state.
- Plaintext rules (normative): secrets live only in the `Zeroizing` cache and short-lived call-site borrows; never in logs, errors, audit payloads, or panics; cache dropped on shutdown.
- The `sk-ant-oat*` enrollment refusal lands here (broker-side, at enroll), error text naming the runbook section.
- `consumer` discriminant set: append-only, starts `["backend_probe"]` (a tripwire test mirrors `POOL_REMOVAL_REASONS`).

### 5.3 — The two adapters — **SHIPPED 2026-06-10** (`2983246`; the grounding-forced revision: live `/v1/models` returns `max_input_tokens` + a `capabilities` tree, so `context_window` and Vision are populated — the design notes assumed neither)

Both implement the phase-2 `BackendAdapter` trait; the probe signature gains the credential parameter the phase-2 comment reserved (`probe(&self, endpoint_url, credential: Option<&Secret>)` or equivalent — adapters own header shape).

- **`AnthropicAdapter`** (`kind() = Anthropic`): GET `/v1/models` with `x-api-key` + `anthropic-version`; **follow pagination** (or max page size) so the catalog is complete; one `DiscoveredPool` per model — facts conservative (`context_window: None` — the API doesn't return it; class overrides do the labeling), residency `Resident`, cost zeros. Reachability: a `200` is reachable; `401` is the resolver's signal (above). `backend_version: None`.
- **`OpenAiCompatibleAdapter`** (`kind() = OpenAiCompatible`): GET `{endpoint}/models` — base shape `data[] { id }` plus the **optional enrichment fields** per the design-notes table (`context_length`, `pricing` strings × 1e6 → per-mtok, `architecture.modality` mapped conservatively), all `Option`, serde allow-unknown throughout (the phase-2 rule). Works unmodified for vanilla providers (enrichment absent → `None`/zeros) and OpenRouter (`https://openrouter.ai/api/v1`). *(2026-12-28: one more field is read now. `has_more: true`, or any value but a boolean or `null`, fails the probe; and at `https://api.anthropic.com` the request also carries `anthropic-version` and `limit=1000`. #1142.)*
- **Fixture capture procedure** (the phase-2 pattern, baked in): one authenticated capture each against the live Anthropic API and OpenRouter — `models` first page + a continuation page (Anthropic), the full OpenRouter list (it is the enrichment fixture and the scale fixture) — committed under `tests/fixtures/{anthropic,openrouter}-<date>/`, keys redacted, with the capture commands in the fixture README. Unit tests: mappings, enrichment-present/absent, pagination stitching, modality fallback, free-model zero-cost.
- The reconcile applies `model_filter` (prefix, design-notes decision 4) to `result.pools` **before** upsert — the adapter stays filter-unaware; a wiremock test pins filtered ⇒ unserved removal on narrowing.

### 5.4 — Recipe credential-handle wiring — **SHIPPED 2026-06-10** (`9b825c8`)

Remove the `RecipeError::Unsupported` rejection. Issuance is **kernel-side** (the pure `resolve_launch` stays I/O-free): the pure half frees the credential slot, and `recipe_launch` issues the handles — mirroring its `NetworkPolicy` pre-issuance. For each `CredentialHandleRef { credential_id, operation, env_name }`, `recipe_launch` mints a minimal `CredentialUse` cap (the named credential + operation), checks it for the pass `issue_handle` requires, issues a **session-bound** handle (`handle.issued` audits; the supervisor's per-sandbox use tolerates the task-scoped call), and appends `EnvEntry { name: env_name, value: EnvValue::Credential { handle_id, operation } }` to the spec env. **Env precedence per name:** the flavor's API-key var is the *credential slot* — a `credential_handles` entry replaces the keyless placeholder (and any colliding `extra_env` literal) as its sole source; `*_BASE_URL`/`*_MODEL` remain endpoint-controlled, and a credential entry targeting them is a launch error; duplicate `env_name`s within `credential_handles` are a launch error; `extra_env` never overrides either class (a literal cannot carry a key past the placeholder — by design). Create and the supervisor do the rest — **zero new injection code**. Launch-time failures (credential not found / not owned) are clear errors naming the enroll step (`RecipeLaunchError::Credential`). Tests: resolution frees the slot (four-corner precedence) + the kernel integration test pins issuance + injection + `handle.issued`; the in-guest exact-value env assertion (the 4.9 sha256 pattern, `handle.used` with the sandbox attribution) rides the **5.5** `claude-code-api` live run (it *is* the credential-handle recipe).

### 5.5 — Recipes, live validation, close — **SHIPPED 2026-06-10** (`7519765`; the `0.5.0` close commit carries the youki half of the validation)

- Seed rename → `claude-code-local` (seed-name change only; note for long-lived dev DBs: old row is CLI-removable).
- `claude-code-api`: the runbook one-liner (enroll → label→id → `recipe register` with the handle-ref flags) and the live e2e registering it programmatically. The live test: launch → in-guest `claude -p` round-trip against `api.anthropic.com` through the CONNECT egress with the brokered key — manual/ignored (`PROXENOS_LIVE_INTERNET_TESTS` + a real key), the 4.7 pattern.
- `claude-code-subscription` runbook section: the mount pattern (config-dir mount + OAuth/refresh hosts in the allow-list, no `credential_handles`), the policy basis with dates, the **interactive-only / never-strategos** rule stated as normative.
- Wiremock reconcile e2e: a hosted backend end-to-end (register with credential → resolver → adapter → pools with enrichment → filter behavior → 401 path → credential-failure isolation).
- Docs: generalize `omlx-adapter.md` → `docs/architecture/backends.md` (the trait, all three adapters, the resolver, the plaintext rules) or a sibling `hosted-adapters.md` — executor's call, note which; invariants below; CLAUDE.md snapshot; **`0.5.0`** + ledger + the PRD as-built pass (the 4.7-close precedent: outcome recorded in-body, not just a SHIPPED stamp).

**Outcome (recorded at close): the flagship live validation PASSED on BOTH backends** — `drive_live_claude_code_api_flagship` (enroll a real Anthropic key → register `claude-code-api` programmatically → launch with the real `npm install -g @anthropic-ai/claude-code` through the CONNECT egress → the 5.4 in-guest exact-value `$ANTHROPIC_API_KEY` sha256 assertion → a real `claude -p` against `api.anthropic.com` with the brokered key → sandbox-attributed `handle.used` + `recipe.launched` + chain verify). **macOS AVF: 2026-06-11 UTC, 22.2s wall** — claude replied `proxenos` via an allowed CONNECT to `api.anthropic.com:443`. **Linux youki (x86_64, rootless): 2026-06-11 UTC, ~13s wall** — the same three assertion lines (`npm install … OK`, in-guest key sha256 match, `claude replied: proxenos`); the suite's other two live tests re-verified the `claude-code-local` rename on the Linux backend (3/3 in 29.76s). The first fully working in-sandbox harness round-trip shipped validated; the acceptance-8 "failure is a finding" clause was not needed. Docs choice: `backends.md` (one file for the trait + all three adapters — chosen over a sibling `hosted-adapters.md`).

## Normative invariants (what reviewers must protect)

- **The broker never stores or injects a subscription OAuth token**; enrollment refuses `sk-ant-oat*` with the runbook pointer. Subscription auth is mount-pattern, interactive-only, never automation-driven.
- **Credential plaintext lifetime is bounded and silent**: `Zeroizing` cache + call-site borrows only; never in logs, errors, audit payloads, or panics; audit carries ids, never bytes.
- **`credential.resolved` is emitted per resolution, not per probe** — the chain records plaintext leaving the store without advisory drumbeat. The `consumer` discriminant set is append-only.
- **Credential failure is probe failure, not loop failure**: `Unreachable` + fresh `last_probed_at` + distinguishing log; never an abort, never a new reachability state.
- **Hosted pools are always `Resident` under `PagingPolicy::Hosted`**; hosted backends emit no residency churn; the probe never measures hosted throughput.
- **`model_filter` is reconcile-applied; filtered-out ⇒ unserved** (narrowing removes pools next pass). Adapters stay filter-unaware.
- (Reaffirmed) serde allow-unknown on all provider response models; append-only discriminants (`"hosted"`, the consumer set); explicit-arm discipline on the new enum variant.

## Testing strategy

- 5.1: codec/validation round-trips incl. the new fields; the `None`-boundary verification; the `_ =>` audit over `PagingPolicy`.
- 5.2: resolver unit tests (cache hit/miss/evict, 401-retry-once, revoked, audit-per-resolution, zeroize-on-drop via a scrub-style assertion); the `sk-ant-oat` refusal; the consumer-set tripwire.
- 5.3: fixture-driven adapter tests per §5.3; wiremock reconcile incl. filter semantics and pagination.
- 5.4: spec-translation unit tests; the live in-guest exact-value env assertion; duplicate-env-name rejection.
- 5.5: the flagship live test (manual/ignored); the wiremock hosted e2e; no live keys or plaintext in CI or fixtures.

## Acceptance criteria

1. `PagingPolicy::Hosted` end-to-end (proto/discriminant/codec/Amendment 07), no widened wildcards.
2. `BackendConfig.credential` + `model_filter` through proto/codec/registry/IPC with validation.
3. The resolver per §5.2: cache, `credential.resolved` (kinds = **40**), 401 handling, failure isolation, plaintext rules — with the rotation-detection point grounded or stop-and-asked.
4. `sk-ant-oat*` enrollment refusal with the runbook-naming error.
5. Both adapters fixture-tested per the capture procedure; Anthropic pagination stitched; OpenRouter enrichment → real cost vectors; filter applied at reconcile with the narrowing-removes-pools test.
6. Recipe handle wiring live-proven (in-guest exact-value assertion; `handle.used` attributed); the `Unsupported` rejection gone.
7. The recipe arc landed: `claude-code-local` rename; `claude-code-api` runbook + e2e-registered; the subscription runbook section with dates and the interactive-only rule.
8. The flagship live validation run and recorded (pass expected; any failure is a finding, not a phase-blocker — the machinery is what ships). **As-built: PASS on both backends** — outcome recorded in §5.5 above; no finding to triage.
9. Docs/invariants/CLAUDE.md updated; **`0.5.0`** at close with the as-built PRD pass.
10. Standard gate green; no credential plaintext anywhere in the repo, fixtures, or CI logs.

## Risks and open questions

- **Rotation detection** (5.2's stop-and-ask): the design assumes id-stable rotation with next-resolve-returns-new-bytes; if the broker surfaces rotation differently, the invalidation hook adjusts — surface, don't improvise.
- **Anthropic `/v1/models` pagination** — handled, but the fixture must include a real continuation page or the stitching test is fiction.
- **OpenRouter catalog drift** (~300 models, fields evolving) — allow-unknown + the filter make this operational, not structural; fixtures date-stamped.
- **Policy volatility** on the subscription posture — the runbook self-dates; the exclusion is conservative by construction.
- **Resolver/broker integration point** — `resolve_for_daemon` is a working name; the executor grounds the real seam (Session A's max turn exists for exactly this).

## What this phase does NOT cover

Routing/selection (6); the brokered endpoint and the recipe re-convergence (7); Google/OpenAI-direct adapters (v1.x); subscription brokering (never); operator price overrides (6 decides); multi-user ownership semantics (v2); hosted throughput measurement.

## Open questions deferred to implementation

- The resolver's home (`proxenos-credentials` vs the daemon) — lean the credentials crate (it owns plaintext discipline), wired by the daemon; note which.
- `consumer` plumbing into the audit payload (`backend_id` is probe-specific — keep the payload generic with an optional context field, or per-consumer payloads? lean: one payload, optional `context` string).
- Whether `claude-code-api`'s e2e uses a dedicated low-limit key (recommended; the runbook should say so).
