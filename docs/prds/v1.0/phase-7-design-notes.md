# Phase-7 design notes — unified endpoint (locked)

> **Status:** Locked; **amended as-built at 7.5** (2026-06-12). Two amendments, both
> live-run-forced and planner-approved: decision 1's NO_PROXY assumption is corrected
> (injected, not assumed) and decision 7's seed target is corrected
> (`proxenos/default`/`AliasTarget::Any` replacing the `proxenos/small` class floor).
> The contract + decision record for [`phase-7-endpoint.md`](phase-7-endpoint.md).
> Captures the in-sandbox transport (the `future/0016` resolution), the dual-flavor
> surface, the model rewrite, credential handling at the endpoint, requestor
> attribution, failover, the recipe re-convergence, and the deliberate exclusions —
> each grounded against the as-built tree.
> **Date:** 2026-06-11

## Decision 1 — Transport: a per-sandbox inference channel; the CONNECT-only posture is untouched

The daemon serves the inference HTTP API. It reaches guests through a **dedicated per-sandbox channel**, never through the egress proxy:

- **Linux (youki):** a second UDS bind-mount — `Mount::InferenceSocket`, standardized at `/run/proxenos/inference.sock` (the `Mount::DaemonSocket` precedent exactly, including the fix-#6 principle: **platform plumbing injected by `resolve_launch`, not recipe content**).
- **macOS (AVF):** a **third per-VM vsock port** (the established two-port pattern — control + the 3.5 egress listener — gains its third instance).
- **In-guest:** the agent entrypoint spawns a **dumb byte pump** — a guest-loopback TCP listener (`127.0.0.1:<port>`, fixed default, one constant) forwarding raw bytes to the channel. No HTTP parsing, no TLS, no proxy awareness. Plain-HTTP clients work because the listener *is* loopback-local — the NO_PROXY bypass that broke 0016's direct path is exactly correct here.
  > **Amendment (7.5, as-built — live-found at the 7.4 flagship):** the NO_PROXY
  > bypass is **injected, not assumed**. This note treated client-default behavior as
  > a property of the design; in fact Claude Code honors `http_proxy` for `127.0.0.1`,
  > and the first flagship request went through the egress relay as absolute-form
  > plain HTTP into the CONNECT-only 400 (0016's prong, one layer deeper). Both
  > backends now inject `NO_PROXY`/`no_proxy=localhost,127.0.0.1,::1` beside the
  > proxy vars (oci_spec-pinned); the egress proxy itself was not touched — the
  > phase's egress diff is empty, as this decision requires.
- **Host-side (non-sandboxed callers):** an **opt-in** loopback listener, `PROXENOS_HTTP_LISTEN` (default **off**; loopback addresses only, refused otherwise).

Both 0016 prongs die structurally: no absolute-form-vs-CONNECT question (the proxy is not on the path) and no loopback-bypass problem (loopback is the design). The egress proxy, its allow-list semantics, and the CONNECT-only invariant are not modified by this phase in any way.

## Decision 2 — Dual flavor, same-flavor pass-through, no translation in v1

The endpoint serves **both** surfaces, mapping 1:1 onto `ApiFlavor`:

| Path | Flavor | Eligible backends (flavor hard-filter) |
|---|---|---|
| `/v1/messages` | `Anthropic` | `Mlx` (oMLX speaks messages natively), `Anthropic` |
| `/v1/chat/completions` | `OpenAiCompatible` | `Mlx`, `OpenAiCompatible` |

The flavor is a **new routing hard-filter stage** (a `RouteRequest` field; the filter pipeline gains one stage with its own `FilterStage` discriminant for near-miss attribution). Responses — status, the headers that matter, body, SSE stream — are **byte-level pass-through** of the backend's same-flavor response. **Cross-flavor translation is deliberately absent in v1** (recorded v1.x): translating non-streaming JSON is easy; translating streaming deltas faithfully is not, and a half-faithful translation layer is worse than an honest flavor filter. A request whose flavor no eligible pool speaks gets the standard `NoEligiblePool` treatment with the flavor near-miss visible.

## Decision 3 — The model rewrite is the only body mutation

The daemon parses the request body **leniently** for exactly two fields — `model` and `stream` — routes on `model` (aliases resolve here: `proxenos/small` is now a *usable model name* for any harness, which retires the `model_override`-names-a-served-model friction from 4.7), rewrites `model` to the selected pool's `model_variant_id`, and forwards everything else **verbatim**. No other field is read, validated, normalized, or rewritten. Unknown fields pass through untouched (the backend owns its own validation).

*Dated note (2026-12-24, the review of #1069):* since then one key is an exception: a body with the key `$serde_json::private::RawValue`, at any depth, is refused as if it were no valid JSON (`docs/architecture/invariants.md`, the bullet on the model rewrite). The text above stands as recorded.

## Decision 4 — Credentials at the endpoint: the client's key dies at the daemon

- Client-supplied auth (`x-api-key` / `Authorization` — the recipe-injected dummy placeholder, or anything else) is **stripped at ingress**: never logged, never forwarded, never compared. The channel/listener is the authorization (decision 5); the key header is Claude-Code-must-have-a-value ceremony.
  *(2026-12-24, rr-operator-http-key-1: the host listener now asks every caller for one key. The key names no caller. See `future/0179`.)*
- Backend-bound auth attaches the backend's **bind-time credential** via the phase-5 resolver — the calibrate narrowing extended verbatim: never caller-chosen, plaintext never returned to the caller, consumer discriminant **`"endpoint_dispatch"`** appended to the `credential.resolved` set (third member; tripwire updated).

## Decision 5 — Attribution is structural

The inference channel is per-sandbox, so identity needs no protocol: requests arriving on sandbox S's channel are attributed `sandbox:<S>`; requests on the host listener are `host-loopback`. `route.decided` gains an append-only requestor-context field carrying it (Principle 14 satisfied with zero trust placed in request contents). No `LlmInference` capability in v1 — the recipe's declared `endpoint_config` is what causes the channel to exist at all, so possession of the channel *is* the grant; a first-class inference capability is a v2 multi-principal question, recorded not built.

## Decision 6 — Failover: before-first-byte only

`decide()` already returns a ranked chain. The dispatcher tries candidate N; on **connection failure before the first response byte** it decrements N, increments N+1, and retries down the chain. After the first byte — including mid-stream — failures propagate to the client verbatim: a retry would duplicate tokens or splice streams, and no correct generic recovery exists. `NoEligiblePool` / chain exhaustion map to flavor-correct error bodies (the OpenAI/Anthropic error JSON shapes respectively), naming the `allow_hosted` flag when hosted near-misses exist (single-operator v1: topology disclosure to the operator's own sandboxes is acceptable and useful).

## Decision 7 — Recipe re-convergence: `proxenos://broker` and the seeded `claude-code`

- `endpoint_config.base_url` gains a recognized **sentinel scheme**: `proxenos://broker`. Validated at registration; **translated at launch** to the platform's in-guest loopback URL with the flavor's `/v1`-suffix convention applied (translate-never-concatenate — the 4.7 rule; as-built this is the **fourth** translation site: 7.2's dispatch `inference_url` was already the third). No proto change: it is a value, not a field.
- **Seeded:** plain **`claude-code`** — `proxenos://broker`, flavor `anthropic`, `model_override: "proxenos/small"` (the alias as the default model: the seeded recipe finally works out-of-box, because the alias always resolves to *something* the operator serves — the `model_override: None` 404 friction from 4.7 retires).
  > **Amendment (7.5, as-built — planner-approved at 7.4):** the seed's
  > `model_override` is **`"proxenos/default"`**, a new fifth seeded alias of a new
  > target kind **`AliasTarget::Any`** (`target_kind = "any"`, append-only). The
  > original target contradicted phase-6's own conservative invariant: no current
  > adapter reports parameter counts, so fresh-install pools are *unclassified*, and
  > unclassified never matches a class floor — `proxenos/small` resolved to nothing
  > exactly where the out-of-box promise needed it. The correction changes **what the
  > seed targets, not what floors admit**: `Any` declares no floor (a *policy*
  > statement — "my best available" — not a capability claim), so every routable pool
  > is target-eligible while flavor/context/modality, the fail-closed hosted gate,
  > and the scorer (unclassified at the capability floor) apply unchanged. The
  > `proxenos/<class>` floors become the *graduation* path (classify via the
  > override table); `proxenos/default` is seeded behind its own generation sentinel
  > so phase-6-era installs gain it once while operator removals survive restarts.
  > Live-proven: the recorded flagship runs on both backends route the unedited seed
  > to an unclassified pool with zero operator action. One operational discovery
  > rides with it (runbook'd at `harness-recipes.md`): **alias names are
  > harness-visible** — Claude Code derives request feature flags from the model
  > string, so hosted-facing aliases should carry names the harness understands.
- **Kept as documented variants:** `claude-code-local` (direct keyless oMLX — the broker-bypass escape hatch) and `claude-code-api` (direct hosted — ditto). The 5.x transitional naming arc completes exactly as designed: the local/API distinction dissolves into routing policy.
  - *Dated note (2026-11-03, the #786 review's F3):* the direct keyless-oMLX variant no longer reaches a host-loopback model server. Since #787 (future/0158, 2026-10-29) a direct recipe whose base URL is on the host's loopback is refused at registration (the write doors refuse a loopback destination), and a name that resolves to loopback is refused at dial by the address floor. The probe that once proved the direct path, `live_macos_recipe_launch_claude_code_against_omlx`, now asserts that refusal. A host engine is reached through the broker (`proxenos://broker`), or directly only when the model server is bound on the host's LAN address and the destination opts in to private addresses. The text above stands as recorded.

## Decision 8 — Deliberate exclusions and the remaining mechanics

- **`/v1/embeddings` → typed not-supported** (flavor-correct error body citing generative-only pools). The README sketch's embeddings mention predates the phase-2 generative filter; the as-built pass records the delta. Embedding routing arrives, if ever, with `pool_kind` (the phase-2 deferral).
- **`/v1/models`** serves the OpenAI list shape: **aliases first** (they are the recommended names), then routable `model_variant_id`s.
- **`RouterState` mutation** — the 6.3 bare-`Arc` comment cashes in: rework to interior mutability (lean: per-backend atomics; an `RwLock` wrapper is acceptable if simpler — executor's call, note which), increments/decrements **balanced on every exit path**: completion, cancellation, error, and each failover hop.
- **New dependency: `axum`** (the workspace's first HTTP *server*; `reqwest` remains the client side). Flagged as the phase's one new external dep.
- **Request lifecycle audit:** `route.decided` per request (the phase-6 kind, now at live volume); no new audit kinds anticipated (count stays **43** unless the requestor-context field forces a payload note — it is an append-only field on the existing payload, not a kind).
