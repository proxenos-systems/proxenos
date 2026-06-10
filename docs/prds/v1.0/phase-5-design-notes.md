# Phase-5 design notes — hosted adapters (locked)

> **Status:** Locked. The contract + decision record for [`phase-5-hosted-adapters.md`](phase-5-hosted-adapters.md). Captures the provider scope, the credential model (including the subscription-token exclusion and its policy basis), the recipe arc, the `model_filter`, and the hosted pool semantics — each grounded against the as-built tree.
> **Date:** 2026-06-10

## Decision 1 — Providers: Anthropic first-class + OpenRouter via the OpenAI-compatible adapter

Two adapters ship: **`AnthropicAdapter`** (`BackendKind::Anthropic`) and **`OpenAiCompatibleAdapter`** (`BackendKind::OpenAiCompatible`). There is **no `OpenRouter` kind** — `proto/pools.proto`'s hosted-band comment already places OpenRouter under the OpenAI-compatible catch-all ("Cerebras, Groq, Together, OpenRouter, ..."), and honoring that buys the long tail for free: any OpenAI-shape provider registers with this kind today.

The OpenAI-compatible adapter parses the **base `/models` shape** (`data[] { id, ... }`) plus **opportunistic enrichment fields** OpenRouter returns and vanilla providers omit (all `Option`, serde allow-unknown):

| OpenRouter field | → phase-1 field |
|---|---|
| `context_length` | `model_facts.context_window` |
| `pricing.prompt` / `pricing.completion` (USD per token, strings) | `cost_vector.{input,output}_usd_per_mtok` (× 1e6) |
| `architecture.modality` | `model_facts.modality` (known values mapped; unknown → `Text`) |
| `name` | (display only; `model_variant_id` stays `id`) |

Free-tier models arrive with genuine zero cost vectors — phase-6's first cost-aware routing input, probe-derived. `free_tier_quota_tok` stays `None` (OpenRouter free tiers are request-rate-limited, not token-quota'd). Sovereignty at register: Anthropic → `HostedTrusted`; OpenRouter → **`HostedAggregator`** (its first consumer — the variant was built for exactly this).

Auth-header shape is **per-adapter** (the resolver hands plaintext; the adapter owns the header): Anthropic = `x-api-key` + `anthropic-version`; OpenAI-compatible = `Authorization: Bearer`.

Google and OpenAI-direct adapters are v1.x fast-follows on the same trait; their `BackendKind` variants already exist.

## Decision 2 — The credential model

### What already exists (grounded; phase-5 builds on, not around)

| Surface | As-built |
|---|---|
| `Credential` | metadata-only row (`id`, `owner_user`, `provider`, `kind`, **`label`** unique per (owner, provider), `scopes`, expiry); secret bytes live in the storage backend (OS keychain in production) |
| Spec-side injection | `EnvValue::Credential { handle_id, operation }`; the supervisor resolves at spawn via the broker, injects pre-exec, drops (zeroize); audit records the handle id, never bytes — **live-proven both platforms (foundation 4.9)** |
| Handles | per-credential, session/task-scoped rows with use counts; `handle.{issued,revoked,used,use_denied}` audit kinds |
| `SandboxCreateRequest` | **carries no credential field** — credentials ride the spec's env entries |

### Probe-side resolution (new — the 5.2 design)

The probe is not a sandbox, so `use_handle_from_sandbox` is the wrong door. 5.2 adds a daemon-internal resolver:

- `BackendConfig.credential: Option<CredentialId>` (UUID, matching the `CredentialHandleRef` precedent). The CLI offers `--credential <label>` resolving label→id client-side via the list RPC.
- A broker method (working name `resolve_for_daemon(credential_id, consumer)`) returns the `Secret`; **one new audit kind `credential.resolved`** (39 → 40), payload `{ credential_id, consumer, backend_id }`, with `consumer` an append-only discriminant set starting at `"backend_probe"`. Audited **per resolution, not per probe** — the chain shows when plaintext left the store, without a 30-second drumbeat.
- The resolver caches per credential id in `Zeroizing` containers (zeroize is already a workspace dep). Invalidation: an API-side `401` forces re-resolution; revocation/rotation discovered at the next resolve attempt fails the probe (below). The exact rotation-detection hook is grounded by the 5.2 executor against the rotate path's real shape — **stop-and-ask if rotation is not detectably surfaced**.
- **Failure isolation (the phase-2 rule, extended):** missing / revoked / `401` → `record_backend_probe(_, false, None, None)` (fresh `last_probed_at`, transition-only audit) + a log line distinguishing credential-failure from network-unreachable. Never a probe-loop abort; no new reachability state — "not routable" is what matters.
- **Owner-scoping note (recorded, not solved):** credentials never cross users, but the backend registry is global infrastructure. v1's single owner makes this moot operationally; the resolver acts as the daemon reading the enrolling owner's credential. Multi-user (system-owned credentials vs per-user backend views) is a v2 design question.

### The subscription-token exclusion (policy-grounded)

Anthropic's consumer terms, clarified Feb 19 2026 and enforced from Jan 9 / Apr 4 2026, prohibit subscription OAuth tokens in any non-official product or service — and the prohibited-pattern list explicitly includes extracting tokens from keychains/credential files for reuse, which is mechanically what brokering is. Therefore:

- **The broker never stores or injects a subscription OAuth token.** Enrollment **hard-refuses** secrets matching the `sk-ant-oat` prefix, with an error naming the runbook's mount pattern. (Narrow, documented, removable if prefixes change.)
- The compliant pattern is the **mount-based recipe** (decision 3): the official binary inside the sandbox manages its own OAuth state from its own mounted config; Proxenos never reads the token, and CONNECT tunneling means the egress proxy never even sees it. Subscription auth is **interactive-recipe-only, never strategos/automation-driven** — flat-rate tokens driving automated loops is precisely the arbitrage pattern the enforcement targets.
- The runbook section date-stamps itself (the policy messaging has been volatile through H1 2026).

## Decision 3 — The recipe arc (and a grounding-forced revision)

"Local+API" is not a recipe configuration — it is **routing**, i.e. the phase-7 brokered endpoint. The transitional arc:

| Recipe | Status | Auth |
|---|---|---|
| `claude-code-local` | **rename of the seeded recipe** (seed-name change; no persistent dev DBs exist, so no migration — a long-lived DB simply gains the new row and the old is CLI-removable) | none (keyless local oMLX) |
| `claude-code-api` | **documented one-liner + registered programmatically by the 5.5 live e2e — NOT seeded.** Revision forced by grounding: `CredentialHandleRef` is UUID-based, so a seed row cannot carry a valid ref; a half-broken seed is worse than one documented `recipe register` command (enroll → label→id → register). | brokered API key via handle |
| `claude-code-subscription` | runbook mount pattern only: config-dir mount + OAuth/refresh hosts in the egress allow-list; **no `credential_handles`** | Claude Code's own OAuth, untouched |

At phase-7, plain `claude-code` arrives pointed at the brokered endpoint and the distinction dissolves into policy.

## Decision 4 — `model_filter`

`BackendConfig.model_filter: Vec<String>` — case-sensitive **prefix** match against `model_variant_id`; empty = no filter. Applied by the **reconcile** (the adapter stays filter-unaware) before upsert; a filtered-out model is indistinguishable from an unserved one, so **narrowing the filter removes existing pools on the next pass** (`pool.removed`, `probe_unserved`) — correct and documented. Motivation: OpenRouter's ~300-model catalog vs a registry designed for tens of pools; generic enough that an oMLX operator can use it too.

## Decision 5 — Hosted pool semantics

- **`PAGING_POLICY_HOSTED`** (proto tag 4, `PagingPolicy::Hosted`, discriminant `"hosted"`): the provider keeps everything resident; nothing is faulted in or evicted by anyone in this system. Amendment 07 gains the variant note. Hosted pools' residency is **always `Resident`**; hosted backends never emit residency churn.
- `backend_version`: hosted APIs report none → `None` (and the register-time `None` is preserved — see below).
- **The phase-2 `None`-boundary no-bite claim is verified by test, not assumed:** hosted registers ceiling-`None`, probes report `None`, preserved-`None` = `None`; the design-notes watch-item language stands for any future backend with a reachable-but-legitimately-mutable-`None` field.
- Cost vectors: probe-derived where the API offers them (OpenRouter), zeros where it doesn't (Anthropic). No static price tables (they rot); no operator price surface (phase-6 decides if it wants one).
- Probe cadence: the shared 30s interval; both probes are one cheap authenticated GET. Anthropic's `/v1/models` paginates — the adapter must follow pages (or set the max page size) so the catalog is complete.
