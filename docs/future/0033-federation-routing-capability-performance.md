# future/0033 — Federation routing, capability, and performance (the v2 mesh data-plane)

> **Status:** Open
> **Kind:** design-input
> **Blocking:** Not blocking; the v2 mesh data-plane design — lands as a v2
> routing-phase PRD
> **Note:** Deferred feature (v2.0 mesh). **Designed-on-paper and
> pressure-tested here; not built.** Mesh is v2.0 (ADR-0005); the
> trust/identity/boundary layer it rides on is settled (ADRs 0010, 0011, 0012,
> 0014). The implementation lands as a v2 routing-phase PRD built against this
> note. This is the federation *data plane* — the half the "every daemon offers
> every endpoint" thesis actually lives in, and the thinnest part of the design
> before this note.
> **Related:** ADRs [0010](../decisions/0010-coordinator-open-closed.md),
> [0011](../decisions/0011-device-cert-format-and-trust-chain.md),
> [0012](../decisions/0012-zero-knowledge-boundary.md),
> [0014](../decisions/0014-trust-posture-and-recovery-reservation.md),
> [0015](../decisions/0015-mesh-transport-iroh.md)
> (trust/identity/boundary),
> [`future/0022`](0022-cross-host-capability-token.md) (the cross-host
> capability token — the capability primitive this consumes),
> [`future/0023`](0023-endpoint-snapshot-cache-and-dispatch-split.md) (the
> snapshot cache — its deferred Part A becomes relevant at the
> mesh/multi-client scale), [`future/0017`](0017-wasm-component-host.md) (the
> `RouteScorer` seam — where a federation-aware policy installs),
> [`future/0034`](0034-ee-tier-and-scale-storage.md) (the analytical/scale
> storage this note defers to), the federation architecture threads.
> **Note (2026-07-01):** ADR 0015 resolved the mesh transport to **iroh**
> (QUIC/TLS 1.3, dial-by-`EndpointId`); read "WireGuard" below as the encrypted
> iroh mesh transport. The routing/capability/performance design in this note
> is transport-independent and unaffected.

---

## 1. The model

"Every daemon offers every endpoint" needs one distinction up front, because the
naive reading is a security hole: **discovery is broad, use is bounded.** Every
daemon *sees* the union of mesh backends (via the coordinator's netmap); a daemon may
*route to* only the backends it holds a `future/0022` capability for. So federation
extends the routing engine's candidate set from `{local pools}` to
`{local pools ∪ remote pools the holder is permitted to use}`, the data path stays
**direct P2P over WireGuard** (per the ADR 0012 boundary — the coordinator brokers
trust and naming, never bytes), and **capability enters the routing pipeline as a
hard filter, not a score** — structurally the same stage as the existing
`allow_hosted` gate. A remote pool with no valid grant is filtered out before
scoring, with a near-miss explanation naming the missing capability (mirroring the
hosted-gate near-miss).

This is the load-bearing shape: capability is a hard filter; the new federation
signals are scorer factors; the data path never touches the coordinator.

## 2. Capability layer (consumes `future/0022`)

`future/0022` defines the primitive — an Ed25519-signed envelope
`sign(node_key, {grant_payload, issuing_node_id, audience_peer, issuance_metadata})`
that makes a `Requestor::FleetPeer` attribution non-forgeable and binds the token to
a specific audience so a leaked token is not a universal bearer credential. The
federation design adds the *policy and lifecycle* around it:

- **Discovery-broad / use-bounded is an explicit owner choice, never a silent
  default.** A compromised node holding grants for B, C, D can abuse all of them
  (federation generalizes the "phone compromise is total mesh compromise" property).
  For a single-owner prosumer mesh, blanket intra-mesh grants are a legitimate
  convenience the owner *may* choose, accepting the blast radius (it is all their own
  hardware); the org tier MUST be least-privilege (the attenuation the local
  capability lattice already encodes — `future/0022` wraps the attenuated grant, so
  the cross-host token inherits it). The blanket-vs-least-privilege choice must be
  visible and explicit — the same posture-labeling discipline ADR 0014 applied to
  recovery (don't let the convenient option masquerade as the safe one).
- **Token lifetime is the revocation dial, and it trades against session
  continuity.** The unsolved withholding-delivery problem (a coordinator that never
  delivers a revocation, inherited by `future/0035`) applies here: a serving node
  learns of a peer's revocation via the coordinator's revocation list, which the
  coordinator could withhold. The mitigation is short token validity + re-issuance —
  revocation becomes "stop re-issuing," bounding the withholding window to the token
  lifetime. **But** a token expiring mid-agentic-session costs a re-issuance
  round-trip (the issuer — the phone, in the prosumer model — must be reachable). So
  lifetime is a genuine three-way dial: short (good revocation latency) vs long (good
  session continuity, less issuer-availability coupling). Lean: **lifetime longer
  than a typical session with seamless background renewal**, accepting the longer
  withholding window as the cost — but pin it rather than discover it.
- **Cross-host re-delegation is off by default.** A holds B's grant; can A mint a
  sub-grant letting C use B's backend? Capability attenuation supports delegation,
  but cross-host that is a confused-deputy amplifier (B granted A, not C). Default-deny
  (an explicit `delegatable` scope, off unless the owner sets it).

## 3. Routing layer (extends the `proxenos-routing` engine)

The engine is pure (`decide(request, snapshot, router_state, scorer, preset)`,
owned snapshot, no I/O) and scores six within-candidate-normalized factors. Federation
requires three changes:

- **Split the `locality` factor into *sovereignty* and *network-distance*.** Today
  `locality` is keyed off `SovereigntyClass` (Local 1.0 · HostedTrusted 0.5 ·
  HostedAggregator 0.25) — one axis doing double duty, which holds only while "local"
  means both "in my trust domain" and "zero network hops." A mesh peer breaks that: it
  is **sovereignty-equivalent to Local** (your own/your org's hardware — data never
  leaves the trust domain) but **network-distant** (a WireGuard hop). Scoring it as
  HostedTrusted wrongly penalizes its sovereignty; scoring it Local wrongly ignores its
  latency. So federation needs a sovereignty factor (Local ≈ MeshPeer > HostedTrusted >
  HostedAggregator) and a separate network-distance factor (Local > MeshPeer; Hosted
  variable) — and the network-distance weight must be **request-shape-dependent**: RTT
  dominates a short interactive request while per-token throughput dominates a long
  generation. "Fastest backend wins" routes a tiny request across a slow link and
  regresses.
- **Add a session/cache-affinity factor (§4) — the most important factor for the
  target workload, and absent today.**
- **Stale remote state forces a fast-reject protocol on the serving node.** A remote
  candidate's residency/load is the peer's local state, known to the router only
  through periodic netmap advertisement — staler than the local SQLite it reads now.
  The engine already treats stale residency as "a latency miss, not an error," and the
  ranked fallback chain is the mitigation — but remote failover is expensive (the
  network round-trip is already spent). So the serving node must **fast-reject when
  saturated rather than queue**, so the requester fails over quickly down the chain
  instead of blocking on an optimistic-but-wrong choice. This is a protocol requirement
  on the serving side, not a scoring tweak.

## 4. The session/cache-affinity model (the pressure-tested core)

**The single most failure-prone part, and the first stateful element in a deliberately
stateless engine.** KV-cache slot reuse across agentic turns is load-bearing for the
flagship workload (Claude Code through proxd) — first-turn prefill is the real latency
bottleneck, not decode. A stateless engine that re-ranks turn 2 from scratch and routes
it to a *different* backend throws away the cache and pays a full re-prefill; **across
the mesh that is catastrophic** (a different node has neither the cache nor the prior
context — re-prefill *and* re-upload). So affinity is mandatory, not an optimization.

**The key realization: the affinity binding IS proxd's estimate of cache locality.**
proxd cannot see the backend's KV-cache (it lives inside vLLM/oMLX), so "node B served
this session last" is its best proxy for "B holds the warm prefix." This collapses
session-affinity and cache-affinity into one factor and makes it honestly
*probabilistic*.

### 4.1 Structural fit (preserves the pure engine)

Statefulness lives where state already lives — the kernel already mutates
`RouterState.in_flight` after dispatch. Three changes keep `decide()` pure and
table-testable:

1. **`RouteRequest` gains `affinity_key: Option<AffinityKey>`**, derived *upstream*
   (kernel), not in the engine — so the engine is agnostic to the derivation strategy
   and any I/O it needs stays out of the pure layer.
2. **`RouterState` gains `affinity: Map<AffinityKey, AffinityBinding>`**, a binding
   `{node, backend, last_seen}`. `decide()` *reads* it and computes an affinity factor:
   **absolute, not within-candidate-normalized** — `1.0` for the bound `(node,
   backend)`, a neutral baseline otherwise. It self-gates: a one-shot request carries no
   key, so the factor is neutral across all candidates and affinity vanishes for
   non-agentic traffic.
3. **The kernel owns the lifecycle** — bind/rebind/expire on the existing post-dispatch
   `RouterState` update path.

Table-testability survives: construct a `RouterState` with a given affinity map + a
request carrying a key, call `decide()`, assert the ranking; test the lifecycle
separately at the kernel level.

### 4.2 The affinity key (the genuinely hard, evolvable part)

The wire formats (OpenAI/Anthropic) carry no session ID, so proxd must *derive* the
key. The key should approximate "which warm prefix cache do I want" — a hash of a
stable request prefix (system-prompt-plus-head, invariant across a session's turns
while the tail grows). Two opposite failure modes:

- **False negative (the expensive one): a continuation whose key changed.** Agentic
  tools *compact* context (Claude Code truncates/summarizes mid-session); the moment the
  head changes, a head-hash key changes, affinity breaks, and the full cliff is paid on
  a request that *was* a continuation — the exact cost the feature exists to prevent.
  Mitigations: longest-prefix match against recent sessions (robust to tail edits, more
  state); an explicit session ID when the client offers one (cannot be *relied* on). A
  separate optimization tracked outside this open-core note can strengthen the key where
  present, but the open-core key cannot depend on it, and it is LAN-irrelevant.
- **False positive (the cheap one): two sessions sharing a system prompt hash to one
  key.** They co-route to one node — a *load* concentration, not a correctness bug (both
  servable there; the shared prefix even partially helps). Bounded by mixing the
  requestor principal into the key.

**Tune for false-negative avoidance even at the cost of false positives** (re-prefill ≫
load skew). The derivation is deliberately *upstream of the pure engine* so it can
evolve (content-hash → longest-prefix match → explicit session ID) without touching
`decide()`.

### 4.3 Bind / rebind / expire, attacked

- **Bind** on *successful serve*, to the node that *actually served* (the chain may try
  B, have B fast-reject, fall over to C — bind to C). A post-dispatch event keyed on the
  serving node, not a pre-dispatch event keyed on the decision.
- **Prefer** is the soft factor — with a **flapping** hazard: two near-saturated nodes
  can bounce a session B→C→B, a cliff each turn, strictly worse than picking one.
  **Hysteresis via a high affinity weight**: the bound node keeps a large boost, so
  rebind happens only when B is *clearly* unable to serve, not on marginal load.
- **Rebind** on failure/saturation pays the **expensive cross-host cliff** (C has
  neither cache nor context — re-prefill *and* re-upload, i.e. first-turn cost
  mid-session; the cliff is inherent — a fresh node is a fresh upload regardless). The goal
  is making rebinds *rare* (node stability + hysteresis), not cheap.
- **Expire** holds two quieter bugs. The TTL approximates the backend's cache-retention
  window, which proxd *does not know* (backend-internal, varies with memory pressure):
  too long → routes to a believed-warm-but-evicted cache (a re-prefill, but no worse
  than any node — neutral); too short → drops a still-warm binding (a lost hit). And the
  map grows per session → **TTL + LRU GC** or it is an unbounded-memory leak at
  mesh/multi-client scale (negligible at single-operator scale). Affinity is **soft
  in-memory state, lost on proxd restart** (one-time rebind per active session) — fine,
  because the backend's cache does not survive a backend restart either, so there is
  nothing persistable that would still be true.

### 4.4 Affinity vs load — a single weight ratio, exposed at the scorer seam

The tension resolves to **affinity vs headroom**. Set affinity high enough that a cache
hit beats *marginal* load (a 100K-token re-prefill is large — a warm node should win
comfortably), but let a genuinely saturating node's collapsing headroom overcome it.
The adversarial case is the **hot-session monopoly** (a warm session sticking to B while
B saturates against other traffic) — a fairness-vs-latency *policy* call, not a fixed
truth, so it belongs at the **`RouteScorer` seam (`future/0017`, strategos)**: the
affinity/headroom ratio is part of the policy preset, so a federation-aware policy runs
affinity hot for agentic sessions and flat for one-shot fan-out, and tunes the monopoly
threshold per deployment. The pure engine stays the mechanism; the ratio is policy.

### 4.5 Affinity is strictly advisory — never a correctness input

This adds the first stateful, cross-request element to a stateless engine, and the
affinity map is **soft, lossy, and probabilistic by design** — a performance heuristic,
never a correctness input, exactly as `residency` already is. The day someone treats a
binding as authoritative ("route here, the cache is *guaranteed*") is the day a silently
evicted cache becomes a correctness bug instead of a latency miss. This invariant must be
explicit in the code and the eventual phase PRD.

## 5. Performance — flat per-turn latency needs two orthogonal things

Under stateless upload, per-turn latency grows linearly with session depth (turn N ships
N turns of context); with a held KV-cache, only the *new* tokens prefill. So **prefix
caching keeps prefill flat — and proxd's affinity routing is what enables it, by routing
to the cache-holder.** Keeping the per-turn *upload* flat on a long session is a
*separate* concern on a different hop (the client→host link), addressed by a separate
optimization that is out of scope for this note, does not touch the routing model, and is
LAN-irrelevant. So for prosumer-devices-at-home (LAN), affinity routing is the whole
performance story; on phone-on-cellular or remote-WAN links the upload concern also
applies, handled separately.

- **Failover is a latency cliff back to first-turn cost, and that is inherent** (the new
  node has neither cache nor context). The design goal is making it *rare*, not cheap.
- **Federation is a capability-and-capacity expander, not a universal speedup.** It earns
  its network cost in two cases — *access* (a model not available locally; the remote is
  the only candidate) and *overflow* (the local backend is saturated; offload). For a
  request the local backend serves adequately, a marginally-faster remote is usually a
  net *regression* once RTT + upload are counted. The router must be **local-preferred
  unless the remote is meaningfully better or locally unavailable** — which the
  network-distance factor (§3) delivers only if weighted heavily enough for short
  requests. Over-preferring remote on raw throughput is the trap.

## 6. Storage

- **Affinity state is in-memory on `RouterState`, never persisted.** Persisting it would
  put a **write on the pre-first-byte hot path** (every dispatch updates the binding),
  the exact latency cost to avoid; and a binding is only valuable while the backend cache
  is warm, which does not survive a backend restart — so a persisted binding points at a
  likely-cold cache, buying nothing. In-memory is the correct and faster choice, not a
  durability compromise. (Stated here so nobody "improves" it into the DB later.)
- **The routing snapshot stays SQLite + the deferred `future/0023` in-memory
  generation-counter cache** — small relational config (tens-to-hundreds of pools even
  at mesh scale), point-lookups + joins; columnar buys nothing.
- **Analytical/observability storage and the multi-tenant transactional question are a
  separate, deferred `ee/`-tier concern** — see `future/0034`. They must not entangle
  with this hot path.

## 7. Decisions captured here (evolvable until the phase PRD)

- Discovery-broad / **use-bounded**; capability is a **hard filter**, not a score.
- Blanket-vs-least-privilege grant scope is an **explicit, visible owner choice**.
- Cross-host **re-delegation off by default**; token **lifetime > session length** with
  background renewal (the revocation-vs-continuity dial).
- Split **`locality` → sovereignty + network-distance**; network-distance weight is
  **request-shape-dependent**.
- **Session/cache-affinity is one factor**, the binding being proxd's cache-locality
  proxy; **absolute** (not normalized), **self-gating**, **strictly advisory**.
- Affinity is **`RouterState` (in-memory), read by the pure engine, written by the
  kernel**; the **key derivation is upstream** of the engine so it can evolve.
- Serving nodes **fast-reject when saturated** (for fast failover).
- Affinity routing keeps **prefill** flat (the open-core contribution); per-turn
  **upload** on constrained links is a separate, out-of-scope concern; federation is a
  **capacity/capability expander, local-preferred**.

## 8. Open / evolvable

- The **affinity key derivation** under context compaction (the false-negative risk) —
  the genuinely hard part, deliberately isolated upstream of `decide()`.
- The **affinity/headroom ratio** and the **monopoly threshold** — policy, at the
  strategos seam.
- Per-turn **upload** reduction on constrained/metered links — a separate optimization
  tracked outside this open-core note; out of scope here and LAN-irrelevant.
- The **token-lifetime value** — pin against a measured typical session length when the
  coordinator phase exists.
