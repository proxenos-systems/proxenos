# proxenos-endpoint

The daemon's unified inference HTTP endpoint (v1.0/phase-7).

The endpoint serves both inference API flavors — Anthropic Messages
(`POST /v1/messages`) and OpenAI Chat Completions (`POST /v1/chat/completions`) —
plus a listable `GET /v1/models`, a typed-not-supported `POST /v1/embeddings`
(Proxenos routes generative pools only), and a `GET /healthz` liveness route.
Requests route through the phase-6 engine; the selected pool's id is the only
body mutation; responses pass through byte-for-byte (streaming included).

The crate is **connection-source agnostic**: [`router`](src/lib.rs) is served
over any accepted-connection source via [`serve_connections`](src/lib.rs),
differing in the [`Attribution`](src/attribution.rs) injected — `host-loopback`
for the opt-in host listener, `sandbox:<id>` for a per-sandbox inference channel —
and in the limits that only the second has ([`admission.rs`](src/admission.rs)).
Attribution is **structural** (the ingress source, never request contents).

## Milestone status

- **7.1 (this code) — server skeleton.** The router, both ingress shapes (the
  loopback-only host listener `serve_host_listener` + the `serve_connections`
  seam), `/v1/models` (aliases first, then deduped routable model ids),
  embeddings-not-supported, flavor-correct error bodies ([`EndpointError`](src/error.rs)),
  and the attribution plumbing. The two flavor surfaces are stubs returning
  flavor-correct `503`s; live dispatch lands in 7.2.
- **7.2 — non-streaming dispatch.** The flavor routing hard-filter, the model
  rewrite, the bind-time credential attach, `route.decided` per request, failover.
- **7.3 — streaming.** Byte-level SSE pass-through, cancellation, balanced
  `RouterState` counters.
- **7.4 — the per-sandbox channel + the flagship live validation.** The Linux
  inference-socket mount / AVF vsock port / in-guest pump, the `proxenos://broker`
  sentinel, the seeded `claude-code` recipe, and in-sandbox `claude` → daemon →
  local oMLX on both backends.

## Wiring

The daemon builds [`EndpointState`](src/state.rs) from the kernel's pool- and
route-alias-registry handles and spawns `serve_host_listener` as a background task
when `PROXENOS_HTTP_LISTEN` is set (default off; loopback-only — a non-loopback
address is a startup error; asks for a key by default). The dependency arrow is
`endpoint → {pools, routing}`,
never `endpoint → kernel`.
