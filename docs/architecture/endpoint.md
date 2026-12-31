# Unified inference endpoint

The [`proxenos-endpoint`](../../crates/proxenos-endpoint/src/lib.rs) crate +
its daemon/backend wiring (v1.0/phase-7): the daemon's **inference HTTP
surface**. Harness traffic terminates at the daemon — never at a raw backend —
where it is routed through the [phase-6 engine](routing.md), the `model` field
is rewritten to the selected pool, backend credentials attach via the
[phase-5 resolver](credentials.md), and the response BODY passes back
byte-for-byte (SSE streams included; of the upstream response headers only
`Content-Type` is exposed). This is the phase that resolved
[`future/0016`](../future/0016-in-sandbox-plain-http-inference.md) for the
brokered path and proved the project's founding goal live on 2026-06-12, on
macOS and in the Linux container sandbox, which has since been removed:
**in-sandbox Claude Code → the daemon → local oMLX**, from the seeded
`claude-code` recipe unedited, with zero operator action on a fresh install.
Later runs, on Windows too:
[Where each agent has answered](harness-recipes.md#where-each-agent-has-answered).

The locked decision record is
[`prds/v1.0/phase-7-design-notes.md`](../prds/v1.0/phase-7-design-notes.md)
(eight decisions; decision 7 amended as-built — see the alias section below).
This doc describes the system as built.

## The surface

An `axum` router (`router()` over `EndpointState`):

| Route | Behavior |
|---|---|
| `POST /v1/messages` | Anthropic flavor — dispatch (below) |
| `POST /v1/chat/completions` | OpenAI flavor — dispatch |
| `GET /v1/models` | OpenAI list shape: **aliases first** (the recommended names), then deduped routable `model_variant_id`s; answers with no pools registered (the operator smoke-test surface) |
| `POST /v1/embeddings` | Typed not-supported (flavor-correct error; pools are generative-only per the phase-2 filter) |
| `GET /healthz` | Liveness |

The two flavors map 1:1 onto `ApiFlavor` and become a **routing hard-filter**
(`flavor_admits_kind`): the local engines (`Mlx`, `LmStudio`, `Vllm`,
`LlamaCpp`) are admitted on both; `/v1/messages` adds `Anthropic`, and
`/v1/chat/completions` adds `OpenAiCompatible` + `OpenAi`. There is
**no cross-flavor translation in v1** (recorded v1.x): translating streaming
deltas faithfully is hard, and a half-faithful layer is worse than an honest
flavor near-miss (`FilterStage::Flavor`).

Error bodies are flavor-correct everywhere (`EndpointError` is the single
source: OpenAI `{"error":{...}}` vs Anthropic `{"type":"error",...}`), and a
`NoEligiblePool` whose near-misses include hosted pools names the
`allow_hosted` escape (single-operator v1: topology disclosure to the
operator's own sandboxes is acceptable and useful). A model whose only
eligible pools sit on mesh peers that are gone or stale
(`FilterStage::PeerUnreachable`) is a `503` naming those peers, not a `404`:
the condition clears when the peer reconnects, and clients retry a 5xx.
A model whose backend is known but down (a local backend whose probe failed,
or a peer backend whose view reads `Unreachable`) is likewise a 503, with
`Retry-After: 60` (future/0194); a removed or never-registered model stays a
404. That covers an exact model, an alias to one and an `Any` alias; a class
alias keeps the 404 (owed/release-readiness/t13/33), and an `Any` alias ignores
a down backend on a peer that is unreachable.

## Two ingress sources, one seam

`serve_connections(listener, attribution, state, shutdown)` is generic over
`axum::serve::Listener` — the connection-source-agnostic seam. Both ingress
sources serve the **same router**, differing in the
[`Attribution`](#attribution-is-structural) injected and in the limits that only
the second has:

1. **The host listener** (`PROXENOS_HTTP_LISTEN`): loopback-only, refused
   otherwise — validated at daemon startup (fail-fast), again at bind, and a
   third time by an accept-time loopback filter (`LoopbackOnly`). No TLS, no
   off-box exposure in v1. Tagged `Attribution::HostLoopback`. It is
   **enabled-and-visible by default** for packaged installs (the launchd flow
   writes `http_listen`; the Settings pane discloses it with an OFF switch —
   v1.0/8r, Finding A). It has two access controls: an **Origin/Host
   allow-list** (`host_loopback_guard`, scoped to this path): any request
   carrying a browser `Origin`, or a non-loopback `Host`, is `403`'d before
   dispatch, which closes the DNS-rebinding-via-browser vector while leaving
   CLI/SDK harness clients (which send neither a browser `Origin` nor a foreign
   `Host`) served; then **one key**, on by default, on every route but
   `/healthz` (`docs/future/0179`). The key proves "the local operator", never a
   seat; per-principal auth is the v2 mesh ingress (`docs/future/0021`). The
   operator-facing guide to connecting apps is
   [`docs/user/local-endpoint.md`](../user/local-endpoint.md).
2. **The per-sandbox inference channel** (below): each sandbox's accepted
   connections are served through a `ChannelListener` — an
   `axum::serve::Listener` over an mpsc of already-accepted byte streams —
   tagged `Attribution::Sandbox(id)`. When the sender side drops (sandbox
   destroyed, accept loop ended) the listener cancels its shutdown token and
   the server drains gracefully. It speaks HTTP/1 only, and it has limits on
   open requests, request bodies and connections (`admission.rs`, `http1.rs`):
   [`invariants.md`](invariants.md), "One sandbox's inference channel is bounded".

## The per-sandbox channel

The daemon reaches guests through **dedicated per-sandbox plumbing, never the
egress proxy** (decision 1 — the CONNECT-only posture is untouched; the entire
phase carries an empty egress-proxy diff). The spec-level directive is
`Mount::InferenceSocket` (proto tag 4), injected by `resolve_launch` **iff the
recipe's `endpoint_config` targets the broker** — platform plumbing, never
recipe content (the fix-#6 placement). Possession of the channel *is* the
grant in v1 (no `LlmInference` capability; a first-class inference capability
is a recorded v2 multi-principal question).

Per platform:

- **Linux (Firecracker):** the per-VM mux socket `v.sock_52002`, bound before the
  VM starts. Its accept loop serves the inference service when the recipe's
  channel is wired and drops each connection when it is not. Like egress it has
  no nonce handshake: the listener belongs to one VM, and that is the
  attribution. The socket goes with the VM's folder.
- **macOS (AVF):** a **third per-VM vsock listener** on
  `INFERENCE_VSOCK_PORT = 52002`, beside control (52000) and egress (52001) —
  the established per-VM port pattern's third instance, and like egress a
  **data-plane** port with **no nonce handshake**: the guest never asserts an
  identity on it; the per-VM listener is the attribution.
- **In-guest:** the agent entrypoint's `start_relays` spawns the **inference
  pump** — a dumb byte pump listening on guest-loopback `127.0.0.1:52002`
  (one well-known constant, `proxenos_sandbox::inference::INFERENCE_PORT`,
  shared by the vsock port and the guest TCP port), splicing each accepted
  connection to the channel (vsock, or HvSocket on Windows) thread-per-connection. Gated and
  addressed by the backend-injected `PROXENOS_INFERENCE_LISTEN` env (the
  `PROXENOS_EGRESS_PROXY` precedent); dies with the agent, no lifecycle of its
  own. The egress relay and the pump share one `lo` bring-up; in the
  Firecracker guest the entrypoint drops every capability after it.

Daemon-side composition mirrors the egress injection: each backend takes an
`Option<Arc<dyn InferenceConnectionSink>>` at construction; `proxd` implements
it by spawning one endpoint server per sandbox over the `ChannelListener`.
The accept loop owns the per-sandbox `InferenceChannelHandle` — when the loop
ends, the handle drops and the server drains.

**NO_PROXY is injected, not assumed** (live-found at the 7.4 AVF flagship):
proxy-aware clients — Claude Code included — honor `http_proxy` even for
`127.0.0.1`, which would send the brokered request through the egress relay as
absolute-form plain HTTP into the CONNECT-only proxy's bodyless 400. Whenever
the egress proxy vars are injected, `NO_PROXY`/`no_proxy=localhost,127.0.0.1,::1`
ride beside them, so guest-loopback targets (the pump) always bypass the
relay. `NODE_USE_ENV_PROXY=1` rides there too (Node's built-in `fetch` reads
the proxy vars only under it, and honours `NO_PROXY` when it does), so a Node
client's loopback request still reaches the pump directly.

## Dispatch

Per request (`dispatch.rs`):

1. **Ingress strip, before dispatch can observe the headers** (decision 4):
   client-supplied auth (`authorization` / `x-api-key`) is removed — never
   logged, never forwarded. Nothing compares it but the host listener's key
   check, which runs before the strip (`docs/future/0179`). Hop-by-hop/entity
   headers go too. Attribution comes from the channel or the listener, never
   from a header; on a sandbox's channel the key header is
   client-must-have-a-value ceremony (usually the recipe-injected keyless
   placeholder).
2. **Lenient parse** — exactly `{model, stream}` is read; the body is
   otherwise opaque. It is checked as JSON whole, but only its top level is
   kept, never a tree of it (`body.rs`), and each sandbox, the host listener
   and each mesh member has one body read at a time. One key is refused
   wherever it stands, `$serde_json::private::RawValue`: serde_json keeps it
   for itself (RUSTSEC-2026-0650). A `model` over 4,096 bytes is a 400
   here: it is not routed, and leaves no audit row.
3. **Route** — `RouteRequest` with the path's flavor as a hard filter;
   `allow_hosted` comes **from the alias only** (no request-level widening
   surface exists over HTTP in v1, deliberately). A fresh registry snapshot
   per request.
4. **`route.decided`** per request that reaches routing (warn-and-continue),
   carrying the append-only `requestor_context` payload field and
   `actor_sandbox` on the envelope (kinds stay 43 — a payload field, not a kind).
5. **The model rewrite — the only body mutation.** `model` becomes the
   selected pool's `model_variant_id`; everything else forwards verbatim. The
   body must be a JSON **object** (`[]`/`1`/`"x"`/`true`/`null` all parse and
   are all `malformed`), and the rewrite is total: a body that is
   no object is an error, never a panic. Below the top level every byte goes out
   as it came.
6. **Forward**: the surviving client headers forward verbatim (live-found at
   the hosted run: Claude Code's `anthropic-beta` headers gate fields it also
   puts in the body — dropping them 400s a valid request at the real API);
   the backend's **bind-time credential** attaches per backend kind via the
   resolver (consumer `"endpoint_dispatch"`, the third member of the
   append-only set), and `anthropic-version` defaults only when the client
   sent none. The forward URL is built by `inference_url` — strip one
   trailing `/v1` from the stored endpoint, append the flavor's canonical
   path (the translate-never-concatenate rule).
7. **Failover, before-first-byte only** (decision 6): a connection failure
   before the first response byte moves down the ranked chain (counters
   re-balanced per hop); once a response has begun — any status, mid-stream
   included — it is returned verbatim. No correct generic recovery exists
   after the first byte.
8. **Streaming** (`stream: true`): the backend's SSE bytes forward as a byte
   stream — no SSE parsing, no buffering beyond transport chunks. Client
   disconnect drops the body → the reqwest request aborts → the backend sees
   cancellation. `RouterState` increments before the forward (for a mesh
   peer's request before a cold model's load, in one step with the look at the
   backend's budget) and decrements on **every** exit path (completion, cancel,
   error, each failover hop) via an RAII guard.

`RouterState` (the per-backend in-flight counters the scorer weighs as
headroom) is **fed by this dispatch path** since 7.2 — the 6.3 bare-`Arc`
comment cashed in.

## What a body costs in memory

A body is read as text and not as a tree, because the tree costs many times the
bytes it is read from. Measured on 2026-12-24 on macOS with serde_json 1.0.157
and bodies of 64 MiB. The body itself is in neither column:

| Body | As a tree | The check now |
|---|---|---|
| `{"a":0}` repeated | 10,736 MiB | next to nothing |
| zeros | 2,240 MiB | next to nothing |
| chat messages of 2 KB | 360 MiB | next to nothing |
| one string full of escapes | not measured | 48 MiB |

"As a tree" is what the endpoint did before #1069: read the body into a
`serde_json::Value`, copy it with another `model`, and write the copy out. The
second column is the check alone, which took at most 0.16 s; what is then
written out for the backend takes the body's size once more. The top level's
keys cost more than their bytes: 200,000 short ones took 15.8 MB, about seven
times what they are as text.

How it was measured: a program of its own, whose global allocator passes each
call on to the system's and counts the live bytes and their highest value. For
each body it notes the live bytes, runs the step, and prints how far the highest
value rose above them. Each body is an object with a `model` and one more field,
an array (or, in the last row, a string) filled with the item up to 64 MiB. A
chat message there is a `role` and a `content` of 2,000 characters.

## Attribution is structural

The channel is per-sandbox, so identity needs no protocol: requests on sandbox
S's channel are `sandbox:<S>`; requests on the host listener are
`host-loopback`. `route.decided.requestor_context` carries it, and the audit
envelope's `actor_sandbox` is set for channel requests (Principle 14 with zero
trust placed in request contents). The flagship asserts this end-to-end: the
live `claude -p` reply is provably *through the daemon* because the
sandbox-attributed `route.decided` names the selected local pool.

## `proxenos://broker` and the recipe re-convergence

`endpoint_config.base_url` recognizes the sentinel **`proxenos://broker`** —
validated at registration by **exact match** (a typo'd sentinel fails loudly
at registration, never resolves to a dead URL at launch), translated at launch
to the in-guest pump address with the flavor's `/v1`-suffix convention
applied: anthropic → `http://127.0.0.1:52002` (host root — the SDK appends),
openai → `http://127.0.0.1:52002/v1`. The convention's **fourth** translation
site (the two adapter probes, 7.2's `inference_url`, and this); the sentinel
string itself never reaches the guest.

The seeded recipe arc completes:

- **`claude-code`** (seeded, the only seeded default): broker sentinel,
  anthropic flavor, `model_override: "proxenos/default"`, setup+git egress
  only (the channel is not egress, so no inference destination exists in the
  policy).
- **`claude-code-api`** (operator-registered via `claude_code_variant`, NOT
  seeded): a direct-to-HTTPS-backend escape hatch with a launch-issued key.
  There is no `claude-code-local` recipe as of v1.0/0.10.5 — a direct recipe to
  a host-local *plain-HTTP* backend is non-functional in-sandbox (0016's
  direct-path posture), so it is no longer shipped; the brokered `claude-code`
  is the path to a local model.
- A broker-targeted `claude_code_variant` derives **no** egress destination
  and **refuses a credential** (the endpoint strips client auth at ingress; a
  launch-issued key would be pointless exposure in the guest env).
- **The one scoped exception** (v1.0/0.10.5, `claude_code_interactive_broker_variant`
  / `recipe register --interactive`, `docs/future/0030`): an interactive-broker
  recipe DOES attach an `sk-ant-api` credential to a `proxenos://broker`
  endpoint plus `api.anthropic.com`/`platform.claude.com` egress. This does
  **not** contradict the strips-client-auth rule — the key authenticates
  *interactive* `claude`'s OWN hardcoded startup preflight + auth gate (which
  ignore `ANTHROPIC_BASE_URL`), not the inference hop. The inference request is
  still keyless at ingress and still routes to a local pool via
  `proxenos/default`; the credential never reaches the broker dispatch path.
  `claude_code_variant`'s refusal stands for every other brokered recipe.

### `proxenos/default` and `AliasTarget::Any`

The original decision 7 pointed the seed at the `proxenos/small` **class
floor** — which the Amendment 07 conservative rule (correctly) makes resolve
to nothing on a fresh install: no current adapter reports parameter counts, so
probed pools are unclassified, and unclassified never matches a class floor.
The as-built correction (planner-approved) changes **what the seed targets,
not what floors admit**: `AliasTarget::Any` (`target_kind = "any"`,
append-only) declares **no floor at all** — a *policy* statement ("my best
available"), not a capability claim — so every routable pool is
target-eligible while flavor/context/modality, the fail-closed hosted gate,
and the scorer's ranking (unclassified scores at the capability floor) apply
unchanged. The fifth seeded alias **`proxenos/default`** is this kind, seeded
behind its own generation sentinel so phase-6-era installs gain it exactly
once while operator removals keep surviving restarts.

Two operator notes that came out of the live runs (the recipe-side runbooks
live in [`harness-recipes.md`](harness-recipes.md)):

- **Alias names are harness-visible.** The alias rides `$ANTHROPIC_MODEL`,
  and Claude Code derives request feature flags from the model *name* — an
  opaque alias name made it send the `effort` parameter, which the strict
  hosted API 400s for haiku. Name hosted-facing aliases something the harness
  understands (e.g. an alias literally named `claude-haiku-4-5` targeting the
  dated catalog id — also a worked example of the documented alias ▸
  exact-model shadowing).
- **Classification is graduation, not onboarding.** `set_class_override` is
  how an operator moves from "default = best available" to meaningful
  `proxenos/<class>` floors; the floors are the destination, not the starting
  requirement.

## Invariants

The full normative text lives in
[`invariants.md`](invariants.md#inference-endpoint-v10phase-7); the headlines:
the egress proxy is not on the inference path and is never modified for
inference (the proxy's own egress features do change it — invariants.md's
dated scoping note); client
auth dies at ingress (backend auth only via the bind-time resolver narrowing,
consumer set append-only at three); the model rewrite is the only BODY
mutation — bodies otherwise verbatim both directions, while headers are
filtered in both (the request-side ingress + hop-by-hop strip, the
response-side `Content-Type`-only exposure); no mid-stream failover; attribution is structural; counters balance on every exit; the
channel exists iff the recipe targets the broker; NO_PROXY is injected, not
assumed; the `/v1`-suffix convention now has four translate-never-concatenate
sites.

## Testing

Wiremock is the center of mass (both flavors × success/streaming/failover/
cancel/exhaustion; the rewrite, the ingress strip, and the header forwarding
asserted **at the mock**); the channel has a hermetic e2e (HTTP/1.1 driven
over in-memory duplex streams through `ChannelListener`, `sandbox:<id>`
asserted in `route.decided`); the flavor filter and the `Any` target have
scenario-table rows; counter balance is asserted via wiremock exit paths; the
host listener is e2e'd in CI (it needs no guest).

The channel transports are proven by the **live flagship suites** (the only
honest test of guest plumbing — the 4.7 lesson), recorded 2026-06-12 on
macOS (AVF: the flagship + the hosted-bound variant in one pass) and in the Linux
container sandbox, which has since been removed (youki: against oMLX over LAN). Four live-found bugs, each fix + pinned test, are
recorded in the `ce4a492` commit body.

## What's deferred

Cross-flavor translation (v1.x); embeddings/`pool_kind` routing; an
`LlmInference` capability (v2); TLS / non-loopback host listening; request
content inspection / token accounting (phase-8 concerns); the `future/0018`
async-status pattern (phase-8 trigger); the 0016 *direct* plain-HTTP path
stays refused **by design**.
