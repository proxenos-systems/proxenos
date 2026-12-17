# PRD: byzantion/phase-4 — Fleet-aware routing (cross-node pools + the mesh inference data plane)

> **Status: CLOSED 2026-07-09 at `0.16.0`** (the byzantion/4.4 close IS the
> phase close — the close text is the 4.4 milestone section's blockquote).
> Spec was ratified in the phase-planning session (operator sign-off on all
> nine forks, 2026-07-07 — the resolved-decisions ledger below); four
> milestones, the executable-spec pattern (each milestone section IS the
> spec the implementation session executes; the `5d90608` precedent). Two ADRs ride this PRD and were ratified with it:
> [ADR 0017](../../decisions/0017-fleet-inference-data-plane.md) (the
> inference data plane — the `proxenos/inference/1` one-way door) and
> [ADR 0018](../../decisions/0018-cross-node-model-namespace.md) (the
> cross-node model namespace — `future/0041` Track A's quasi-freeze
> discharged before any external exposure).
> **Read first (verify against the tree — don't trust this PRD's summaries):**
> `future/0033` (the pressure-tested federation data plane — this phase is
> the "v2 routing-phase PRD built against this note" it names),
> `future/0043` §1–§4 + §7 (READ at this kickoff as instructed; re-deferred
> to byzantion/phase-5 — ledger entry 1), `future/0041` Track A (the
> namespace quasi-freeze + the September splice this phase's ALPN binding
> feeds), `future/0022` (discharged at byzantion/3.1–3.2; its mid-v2
> local-row note stays open — non-goals), `future/0040` (the typed
> requestor), [Amendment 03](../../architecture/amendments/03-fleet-product-v1.md)
> ("remote pool descriptors replicated from peers"; Principle 14),
> [ADR 0012](../../decisions/0012-zero-knowledge-boundary.md) §5 ("backends
> localhost-only, reached through the encrypted mesh, daemon-to-daemon" —
> the commitment this phase realizes; the data-inventory pattern the new
> ingress extends), [ADR 0015](../../decisions/0015-mesh-transport-iroh.md) /
> [ADR 0016](../../decisions/0016-cert-format-multi-authority-reservations.md)
> (frozen formats; symmetric admission), `invariants.md` "Routing",
> "Inference endpoint", "Pool-registry contract", and the mesh block (the
> presence/`path_report` "never a routing input until byzantion/phase-4"
> sentences this phase discharges), `crates/proxenos-routing` (the pure
> `decide()`, `RouteScorer`, `RegistrySnapshot`), `crates/proxenos-pools`
> (`CrossNodeBackendView` — dormant, proto-ready, structurally
> `endpoint_url`-free), `crates/proxenos-endpoint/src/dispatch.rs`
> (`forward_chain` — the divert site; every reused invariant),
> `crates/proxenos-mesh` (supervisor, `a2a.rs` — the tag-96 pattern every
> new op follows; the ALPN registry), `crates/proxenos-daemon/src/a2a.rs`
> (the five-clause serving gate every new op clones).
> **Sequencing:** byzantion/4.1 → 4.2 → 4.3 are the serialized trunk (4.2's
> wire op fills the projection 4.1's engine defines; 4.3 consumes both);
> 4.4 is the capstone (depends on 4.3) and its close IS the phase close.
> **Version:** NO bump during the phase (bump-at-close only). Close version:
> **`0.16.0`** — the next `0.x` minor (`docs/versioning.md`; the row is
> pre-written marked PLANNED; the close drops the marker). Audit kinds move
> 49 → **51** at the byzantion/4.3 code commit (CI-lockstep counts), never
> before.
>
> **Note (2026-11-26):** the fleet operations this phase built on
> `proxenos/a2a/1` (and its `a2a` service string and `mesh.a2a_*` audit kinds)
> moved to `proxenos/stoa/1`, `stoa` and `mesh.stoa_*` at release-readiness
> t13/104. This record is left as written.

## Phase summary

byzantion/phase-3 made per-principal authority cross nodes as a signed
envelope — but the mesh still moves no product bytes: the only cross-node
operation is an audit read, every pool the routing engine sees is local, and
the `locality` factor is a pure function of `SovereigntyClass` with no
concept of a network hop. Three standing commitments define this phase:

1. **ADR 0012 §5's data-plane commitment**: "backends stay localhost-only,
   reached *through* the encrypted mesh" — cross-host access is
   daemon-to-daemon over the mesh proxying to a *localhost* backend. The
   commitment exists on paper; no inference byte has ever crossed the mesh.
2. **`future/0033` is the design**: discovery-broad / use-bounded; capability
   as a hard filter, never a score; locality split into sovereignty +
   network-distance; serving nodes fast-reject when saturated; the router
   local-preferred; the data path P2P, never through the coordinator. This
   phase is the "v2 routing-phase PRD built against this note" that 0033
   names as its own resolution.
3. **The tree's own reservations fire**: `proxenos/inference/1` ("RESERVED —
   no implementation (byzantion/phase-4)"), the unpublished `inference`
   directory slot, presence "never a routing input until byzantion/phase-4",
   `path_report` awaiting its in-process consumer, and the `future/0041`
   Track A cross-node model namespace ("its own ADR BEFORE any beta
   exposure").

This phase makes the fleet one inference surface: peers exchange **pool
descriptors P2P over the mesh** (a new envelope-gated a2a operation; the
dormant `CrossNodeBackendView` finally constructed — `endpoint_url`
structurally never crosses), the pure `decide()` engine **ranks remote
candidates** (locality split per 0033 §3; presence and path RTT as ADVISORY
inputs; a byte-identical neutrality property for every no-mesh candidate
set), and **`proxenos/inference/1` is consumed** so a ranked remote candidate
is actually dispatchable: Claude Code in a sandbox on one seat, transparently
served by another seat's local engine through the encrypted mesh,
envelope-gated under a new purpose-built grant kind, FleetPeer-attributed on
the serving chain, with the epoch sweep able to kill a generation
mid-stream. The capstone records all of it live on the graduated fleet under
`Production` and the SE root.

## Goals

1. **The routing engine generalizes off `host = local`** (byzantion/4.1):
   remote candidates enter the pure engine through a snapshot-side remote-view
   map; the `locality` factor splits into sovereignty + network-distance
   (append-only explanation/payload growth); capability and peer-presence
   enter as hard filters with near-miss explanations; the **neutrality
   property** — any candidate set containing no mesh peer (hosted included)
   ranks byte-identically to the pre-fleet engine — is table-pinned.
2. **Cross-node pool visibility, P2P** (byzantion/4.2): the `query_pools` a2a
   op (the envelope wraps `PoolManage`, the same grant the local pool-read
   gate demands); the RAM-only, `device_uuid`-keyed fleet view; presence +
   path RTT surfaced from the supervisor as advisory routing inputs; the
   `inference` directory service flag; model IDs never enter the directory.
3. **Inference over the mesh** (byzantion/4.3, rides ADR 0017): binding
   `proxenos/inference/1` fail-closed behind the serve opt-in; the
   chunked-symmetric frame protocol with progress heartbeats; the
   `MeshInference` grant kind + the five-clause gate; serve-through-load +
   fast-reject-when-saturated; sweep coverage of in-flight streams; the two
   new audit kinds (49 → 51) and structural node attribution on
   `route.decided`.
4. **The fleet namespace, frozen deliberately** (ADR 0018, enforced at 4.3):
   native `model_variant_id` strings verbatim, union-merged; no node
   qualifiers, no synthetic aggregation IDs; aliases are the cross-engine
   equivalence surface — decided by ADR before any external client reads a
   fleet-merged `/v1/models`.
5. **Recorded-live proof (m44)**: the brokered flagship served cross-node on
   the real fleet under `Production` + the SE root — access, locality,
   refusal, presence, fast-reject, mid-generation-revocation, and
   serving-node-rewrite arms, every claim naming its enforcing component.

## Non-goals (each with its recorded trigger)

- **`future/0043` §1–§4 (discovery, the signed relay-set ceiling) and §7
  (coordinator-half-into-proxd) — re-deferred to byzantion/phase-5** (ledger
  entry 1; the README restructure lands with this PRD). §1–§4 WERE read at
  this kickoff as phase-3 instructed. The daemon accepts NO inbound
  `proxenos/coord/1` streams in this phase; binding `inference/1` does not
  touch that prohibition (the `register()` tripwire stands).
- **Session/cache affinity (`future/0033` §4)** — deferred with its design
  intact (ledger entry 7). Trigger: the overflow routing case going live /
  the first observed mid-session cross-node rebind — the moment the
  affinity/headroom ratio can be pinned against measurement.
- **Envelope renewal machinery / detached envelopes** — the phase-3 re-pin
  lands as mint-per-call (ledger entry 8); renewal is re-deferred. Trigger:
  the first consumer that must hold an envelope across time (an orchestrator
  holding envelopes across restarts; a raw mint-envelope RPC stays
  non-existent).
- **Hosted pools cross-node** — never offered this phase (ledger entry 6;
  fail-closed both sides). Trigger: a real remote-hosted need + a
  credential-spend policy design.
- **`PoolObserve` (the read-only pool-grant split)** — `query_pools` wraps
  `PoolManage` with a short mint TTL instead (ledger entry 3). Trigger: the
  org/least-privilege tier (`ee/`-era; `gate_pool_read` already documents
  the split point).
- **Seeding `a2a_task` / `a2a_peer_manage`** — unchanged from phase-3; the
  new `MeshInference` grant is purpose-built (ledger entry 5). Trigger: a
  multi-op a2a task catalog / resident orchestrators (`future/0017`-era).
- **`capabilities`-row persistence for foreign principals** (`future/0022`
  mid-v2 note) — still open, deliberately: every phase-4 op verifies
  per-request against the current installed set and persists nothing.
  Trigger: the first phase that persists envelope-derived state.
- **Dial topology / directory pagination** — full mesh stands (five seats);
  the coord.rs pagination non-need is re-pointed at fleet-scale topology
  work (byzantion/phase-5+). Trigger: fleet-scale pain.
- **Issue authority over the mesh; re-delegation** — unchanged (envelopes
  never wrap `CapabilityIssue`; default-deny re-delegation;
  `future/0006`/`0033` triggers stand).
- **The fleet UI** — byzantion/phase-6 (was 5; the README restructure).
  **Billing/entitlement** — byzantion/phase-7 (was 6; 0043 §5).
- **The phone-adapter splice onto `inference/1`** (`future/0041` Track C) —
  this phase provides the bound ALPN + the ADR-0018 namespace it splices
  onto; the splice itself is 0041's own scheduled September work.
- **A Windows mesh seat** — unchanged (`future/0036` custody gates it).
- **Any trust-affecting wire change to the cert/snapshot/envelope formats.**
  All three are FROZEN. The envelope's `on_behalf_of_session` carries the
  nil-UUID sentinel for daemon-initiated ops (ledger entry 5) — an
  interpretation, not a format change. If any step appears to force a
  `format_version` bump, STOP — that is an ADR event (`future/0042` rides
  the same bump), never a phase detail.

## The resolved decisions ledger (operator sign-off 2026-07-07)

Nine forks were resolved in the planning session; the milestone specs below
apply them. Recorded here with rationale so the implementation sessions never
re-derive them.

**1 — Scope: routing only; 0043 §1–§4 + §7 re-deferred to a new
byzantion/phase-5, loudly.** phase-3's non-goals textually placed the 0043
discovery work and the coordinator-half-into-proxd plan of record in
"byzantion/phase-4"; taking them in beside the routing work makes a
7–9-milestone phase — the kickoff's own scope tripwire fires (discovery +
embed is 2–3 milestones alone, and the §2 signed relay-set is a possible
`SNAPSHOT_FORMAT_VERSION` bump — its own ADR event that `future/0042` rides).
Fleet routing verifiably does not depend on discovery: derived dialing
(membership ∩ directory) + static peers already address every fleet peer, and
inference dialing reuses that machinery unchanged. §7 travels with §2 by its
own text ("an embedded coordinator you cannot discover transparently isn't
worth embedding"). The re-placement: a NEW **byzantion/phase-5 "fleet
discovery & the embedded coordinator"** (0043 §1–§4 + §7), shifting the fleet
UI to phase-6 and billing to phase-7 (both were sketches; the README
restructure lands with this PRD, and the stale `future/0043 §7 —
byzantion/phase-4` pointers in `invariants.md` and the mesh crate docs are
retargeted in the same commit). The phase-3 PRD's non-goal texts are
historical records and are NOT rewritten.

**2 — `proxenos/inference/1` is consumed this phase, as a separate
data-plane ALPN, under ADR 0017.** The one-way door, taken deliberately:
without the data plane, "fleet-aware routing" ranks pools it cannot dispatch
to — no product outcome and no honest capstone. The tree reserves the name
for exactly this phase, and ADR 0012 §5 already commits to the shape. A
separate ALPN (not a new a2a op) follows the recorded control-vs-data-plane
precedent (the macOS vsock split: each data-plane port a documented design
decision) — inference bytes never ride the a2a control ALPN. The stream/frame
semantics are a two-way door behind the ALPN version; the ALPN string is
wire-visible forever. The binding is **fail-closed**: offered IFF the seat's
serve opt-in is configured (the a2a-handler precedent). Alternatives
recorded: tunneling over a2a (rejected — mixes data plane into control,
against the vsock-split precedent); deferring the binding to a later phase
(rejected — a routing phase with no dispatch is scaffolding, and the
`future/0041` September splice needs the bound ALPN).

**3 — Pool visibility is P2P pull over a2a; never via agora; `PoolManage`
wrapped with a SHORT per-op mint TTL; coalesced serving audit.** Amendment 03
says "remote pool descriptors replicated from peers"; routing pool/model
metadata through agora would extend the coordinator's conceded ADR-0012
metadata envelope for zero gain — the coordinator sees NOTHING new this
phase, and model IDs never enter the directory (ADR 0018; the directory
gains only the `inference` service flag, parity with `a2a`). Pull-based on a
probe-cadence kernel task for present peers advertising the flag; push is a
later latency optimization (parity: "push never the only path"). The wrapped
grant is `PoolManage` — the same grant the local pool-read gate demands (the
phase-3 same-grant principle) — but the mint TTL is per-op and SHORT
(`FLEET_VIEW_ENVELOPE_TTL_SECS`, ~2× the pull cadence): a write-capable grant
inside a bearer envelope minted on a timer at the 24 h default would be a
standing over-delegation (the m34 run proved envelopes are
presenter-independent among members within their windows). `PoolObserve` is
recorded as the org-tier trigger, not built. Serving-side audit is
**coalesced**: one `mesh.a2a_served { op: query_pools }` per (peer, daemon
boot) — the boundary crossing lands on the chain without a 30-second
heartbeat spamming it; denials always audit (`mesh.envelope_denied`,
per-event). Requester-side: `mesh.a2a_requested { op: query_pools }`
coalesced the same way, kernel-initiated (all-`None` actors BY DESIGN — the
puller is kernel work, the `mesh.snapshot_*` precedent; the tag-96
real-actors rule is unchanged for session-initiated ops).

> **Errata (2026-12-16, coordinator-roles part 1,
> `rr-coord-roles-refusal-log-1`).** "Denials always audit" holds for a
> request the serving seat judges. A request carried by a peer that has been
> removed, whose certificate has lapsed, or that holds no capability key is
> not judged: no answer, no `mesh.envelope_denied` or `mesh.inference_denied`,
> and one WARN per connection in the daemon's log.

**4 — Remote state is RAM-only, keyed by `device_uuid`; the registry gains
no rows.** The fleet view lives in memory (the agora-ZDR posture:
verify-on-ingest, lost on restart, re-pulled on the next cadence) as a
**mesh-free type in the pools layer** — both consumers (endpoint
`build_snapshot`, kernel `route_dry_run`) sit below the mesh crate in the
dependency graph. Persisting remote pools would create a second pool write
surface (corrupting the probe-only invariant), point at likely-stale state
after any restart, and put foreign state in the durable store for no
consumer. The `nodes` table stays unbuilt. **Mesh identity is
`device_uuid`** — the peer's self-reported `NodeId` is a hostname-derived pin
that is NOT fleet-unique (two default-hostname seats collide legitimately)
and arrives untrusted; it is display-only everywhere. The named restart
consequence: after a requester restart, remote-only models are unroutable
until the first pull completes (~one cadence) — advisory state, honestly
lossy.

**5 — Authority: the NEW `MeshInference` grant kind (proto tag 25;
model-pattern attenuation only); the daemon-initiated mint is ratified
explicitly.** *(Tag corrected 18→25 at 4.3 implementation: the grant oneof
already ran 1–24 with `checkpoint = 18` — append-only means next-free, and
the planning text had miscounted from the a2a grants at 16/17.)* Cross-node inference has no local grant to mirror — the host
listener is no-auth by design and sandbox authority is recipe pre-issuance —
so the same-grant principle cannot apply and a purpose-built kind is minted:
`MeshInference { model_patterns }`, deliberately minimal (the envelope's
audience already scopes the peer; unused attenuation axes are lattice
liability). `A2ATask`/`A2APeerManage` stay unseeded with their orchestrator
trigger. The recorded deviation from phase-3's "the session holds the wrapped
grant": endpoint dispatch has no session (the nil-UUID convenience), so the
requester-side authorization source is the **operator config opt-in**
(`[mesh]` fleet-inference keys — `future/0033` §2's "explicit, visible owner
choice" doing double duty as the blanket-grant election and the local
authorization), the mint is daemon-initiated inside the supervisor loop, and
`on_behalf_of_session` carries the **nil-UUID sentinel** with real
attribution living on the requester's chain (`route.decided`'s
requestor/attribution context, per request). The serving seat's five-clause
gate remains the authorization boundary; the same daemon-initiated rule
covers the `query_pools` puller. `credential.resolved` gains a fourth
append-only consumer, **`mesh_dispatch`** — a mesh-origin backend resolve is
forensically distinguishable from a host-listener one.

**6 — Hosted pools are NEVER offered cross-node this phase.** Serving a
hosted pool to a peer spends the serving seat's provider credential on the
peer's behalf — a credential-spend policy question with no design behind it.
Enforced fail-closed on BOTH sides: the serving seat's view projection
excludes non-`Local`-sovereignty backends structurally, and the requester's
ingest REJECTS any view row claiming non-`Local` sovereignty
(belt-and-suspenders). Trigger: a real remote-hosted need + a spend-policy
design.

**7 — Session/cache affinity is DEFERRED, design intact.** `future/0033` §4
is the pressure-tested design and stays the plan of record — but on this
fleet under `PreferLocal` every capstone arm for it is dishonest: the access
case is a single-candidate chain (affinity is a no-op) and the locality case
is deterministically local-won (trivially true); a real proof requires
staged saturation, which would make it the first capstone arm whose
"live-ness" is synthetic — against the recorded-evidence discipline.
Deferral costs nothing structurally (0033 §4.1 isolates every seam: key
derivation upstream of the pure engine, the map on the existing
`RouterState`, kernel-owned lifecycle). Trigger: the overflow routing case
going live / the first observed mid-session cross-node rebind — exactly when
the hysteresis ratio can be pinned against measurement instead of guessed.

**8 — The envelope TTL re-pin (phase-3's promised re-pin): mint-per-call
dissolves the renewal dial.** Minting is daemon-internal at the point of the
call (the supervisor loop; no wire surface hands out envelopes), so a fresh
envelope per call costs microseconds and `future/0033`'s
lifetime-vs-revocation dial dissolves: no holder, no renewal machinery,
revocation stays epoch-scoped (the sweep). Per-op TTL table (constants in
`proxenos-mesh-cert` beside the existing ones, freeze-table-pinned):
`query_pools` → `FLEET_VIEW_ENVELOPE_TTL_SECS = 120`; inference →
`INFERENCE_ENVELOPE_TTL_SECS = 300` (verified ONCE at stream start; a
generation outliving the envelope is fine — mid-stream revocation is the
sweep's job via the registered connection, never the envelope's);
`query_peer_audit` keeps `ENVELOPE_DEFAULT_TTL_SECS = 86_400` and the 7 d
hard max stands. Renewal re-deferred (non-goals).

**9 — Presence + path RTT become ADVISORY routing inputs; absent peers
filter with a near-miss, never silently vanish; the locality split is
neutrality-pinned.** The supervisor grows presence + per-peer-RTT surfaces
(the recorded `PathMetrics` in-process consumer arrives). A `Gone` peer's
pools STAY in the snapshot and are filtered at the new
`FilterStage::PeerUnreachable` — "advisory" is better honored by a visible
filter-with-explanation than by silent absence, and the capstone presence
arm needs the near-miss. Authorization is untouched: the envelope at serve
time and membership at admission remain the only gates (presence gates
nothing but candidacy). The locality factor splits per 0033 §3: `locality`
keeps its name and its exact per-sovereignty values (it IS the sovereignty
factor; a mesh peer's `Local` sovereignty scores as Local — your hardware,
your trust domain); `network_distance` is APPENDED (`RouteExplanation` +
`route.decided` payload grow append-only, never rename), valued 1.0 for
local candidates, RTT-and-request-shape-derived for mesh peers, and pinned
to the candidate's `locality` value for hosted candidates — which makes the
**neutrality property** hold by construction: any candidate set containing
no mesh peer (hosted included) produces byte-identical totals and ranking to
the pre-fleet engine (table-pinned regression suite). Request-shape scaling
happens factor-value-side (the weight tables stay static); the request byte
size joins `RouteRequest` additively (only dispatch sees the body).

**Rider — the two audit kinds (49 → 51, at the 4.3 code commit).**
`mesh.inference_served { issuer_device_uuid, issuer_endpoint_id,
on_behalf_of_session, pool_id, model_variant_id, streamed }` (serving side;
actor columns all-`None` BY DESIGN — FleetPeer rides the payload, the
`mesh.a2a_served` shape) and `mesh.inference_denied { reason,
presenting_endpoint_id, issuer_device_uuid? }` (reason vocabulary = the 12
envelope strings + the fast-reject additions, append-only from birth). The
requester side deliberately adds NO kind: `route.decided` already fires per
request and gains the append-only node-attribution fields (`remote_device_
uuid`, `remote_node_name` — UUID canonical, name decorative). `query_pools`
adds NO kind (it rides `mesh.a2a_requested`/`mesh.a2a_served` with the
append-only `op` vocabulary growing `query_pools`). Doc count citations move
IN THE SAME COMMIT as the 4.3 code (`docs_cite_current_*` lockstep).

**Rider — wire/tag allocations (all append-only).** a2a request `op` oneof:
`query_pools = 3` (+ response body `query_pools = 3`); IPC `oneof body`:
`query_fleet_view = 97` (the operator/CLI read of the RAM view,
`PoolManage`-session-gated — the same grant the local pool read demands);
capability grant oneof: `mesh_inference = 25`; `CrossNodeBackendViewProto`
appends `concurrency_budget` (next free tag) — without it a remote candidate
scores permanent-max headroom (`budget == 0` = unbounded); `RouteRequest`
appends the request byte-size input; `RouteDecidedPayload` appends the two
attribution fields; the inference frame protocol's tags are append-only from
birth. `ExecCommandProto`/`ExecutionReportProto` and every other registry:
untouched.

**Rider — config keys (`[mesh]`, file-only, `deny_unknown_fields`).**
`serve_inference = false` (default; true ⇒ serve `query_pools`, publish the
`inference` directory flag, and — from 4.3 — bind `proxenos/inference/1`),
`use_fleet_inference = false` (default; true ⇒ run the puller, merge the
fleet view into routing snapshots, permit the remote divert),
`fleet_view_poll_secs = 30` (min-clamped like `snapshot_poll_secs`). Because
`MeshFileConfig` refuses unknown keys at startup, the fleet rollout is
**binary-before-config** — deploy the 4.x proxd everywhere BEFORE writing
the new keys into any seat's `config.toml` (the runbook states this; a
config-first seat refuses to boot, loudly).

**Rider — the namespace (ADR 0018, summarized).** The fleet model namespace
is the union of native `model_variant_id` strings, verbatim: no node
qualifiers, no synthetic aggregation IDs, no proxenos-invented delimiters.
The same string on N nodes = N candidates for one model (the engine ranks);
different engines' IDs for the "same" weights are DIFFERENT models to the
namespace — cross-engine equivalence is operator-expressed via aliases/class
targets, the stable surface. `/v1/models` lists the flag-gated union
(dedup by exact string). Quasi-frozen from the first external read
(`future/0041` Track A) — which is why the ADR lands now, before the
capstone or any splice exposes it.

## Architecture

```
      SEAT A (requester)                          SEAT B (serving)
┌──────────────────────────────────┐    ┌──────────────────────────────────┐
│ Claude Code (sandbox) ──► broker │    │ [mesh] serve_inference = true    │
│   │ /v1/messages                 │    │   ├─ a2a/1: query_pools op ──►   │
│   ▼                              │    │   │   allowlist projection       │
│ dispatch: decide() over          │    │   │   (CrossNodeBackendView —    │
│  local pools ∪ fleet view        │    │   │    NO endpoint_url; hosted   │
│  (RAM-only, device_uuid-keyed,   │◄───┼───┘    excluded; PoolManage      │
│   presence+RTT advisory;         │    │        wrapped, TTL 120 s)       │
│   PeerUnreachable/CapabilityGate │    │                                  │
│   near-misses)                   │    │   └─ inference/1 (bound IFF      │
│   │ chain[i].backend is REMOTE   │    │      serving; envelope-gated):   │
│   ▼ (structural origin, not name)│    │      5-clause gate, required =   │
│ mint MeshInference envelope      │    │      MeshInference{model} ────►  │
│  (supervisor loop; audience = B; │    │      validate pool local+routable│
│   on_behalf_of = nil sentinel;   │────┼───►  fast-reject IF saturated    │
│   TTL 300 s) · route.decided     │    │      else serve-through-load:    │
│  carries remote_device_uuid      │    │      re-strip headers → ONE model│
│   │ frames: Header(envelope,     │    │      rewrite → credential attach │
│   │  pool, flavor, stream,       │    │      (consumer "mesh_dispatch")  │
│   │  headers) Chunk* End         │    │      → local backend (localhost) │
│   ▼                              │    │      Progress* RespHeader Chunk* │
│ bytes verbatim to the client ◄───┼────┼───── End  · AUDITED: mesh.       │
│ (before-RespHeader-only failover;│    │      inference_served (FleetPeer │
│  after: verbatim incl. death)    │    │      payload) / _denied (reason) │
└──────────────────────────────────┘    └──────────────────────────────────┘
   Both conns: admission-gated, supervisor-registered (ConnKind::Inference),
   epoch-sweep-covered (a revoked peer's in-flight generation DIES mid-stream).
   agora sees NOTHING new: pool metadata and inference bytes travel P2P only;
   the directory gains one service flag string.
```

## The fleet-inference data-plane contract (normative for the trust claim)

The ADR-0012 inventory pattern applied to the phase's two new flows — the
checkable contract the milestone specs implement.

**What the serving seat holds, per request (RAM-only, request-scoped):** the
envelope bytes; the decoded frame header (pool id, flavor, stream flag, the
requester's post-strip headers); the request body — which IS prompt content
from the peer — held only to forward to its own localhost backend; the
response bytes in transit. It never persists any of it beyond its normal
backend forwarding, never caches authority across requests (every stream
start re-verifies against the CURRENT installed set), never learns the
requester's credentials (none cross — the serving seat attaches its OWN
backend credential under the `mesh_dispatch` consumer), and never sees the
requester's client. Prompt content crossing seats is **trust-domain-internal
by construction**: both seats are the same owner's phone-signed fleet
(single-owner blanket posture, ledger entry 5); the org/least-privilege
tier is the recorded `ee/`-era refinement.

**What the requester learns about a peer:** pool descriptors (model IDs,
facts, cost vectors, residency/throughput hints) and the
`CrossNodeBackendView` projection — structurally WITHOUT `endpoint_url` or
memory ceilings; advisory presence/RTT. Remote inference routes through the
owning daemon, never a leaked URL (the standing invariant, now exercised).

**What agora/the coordinator sees:** nothing new. Pool metadata and
inference bytes travel peer-to-peer on a2a/1 and inference/1; the directory
gains exactly one service flag string (`inference`); no model IDs, no
namespace strings, no pool counts enter the coord protocol or the directory
(ADR 0018 rider).

**Serving gate (every inference stream, in order, fail-closed):** envelope
clauses 1–4 via `verify_envelope` (audience = the serving seat, the
clause-4 semantics unchanged); clause 5 = the wrapped grant decodes, is not
`CapabilityIssue`, and `MeshInference` with a pattern admitting the target
pool's `model_variant_id` is `≤` it under the canonical `Attenuable` order;
then pool validation (exists locally, routable) and the saturation check.
Refusal vocabulary: the 12 envelope strings + `unknown_pool`,
`not_routable`, `saturated`, `hosted_excluded` — append-only from birth
(the `mesh.inference_denied` payload vocabulary). Fast-reject applies ONLY
to saturation and validation; a cold-but-routable pool is served THROUGH the
load under progress heartbeats (the access case is Evictable-cold by
construction — fast-rejecting cold would kill the flagship).

**Failover composition (the requester):** `Refused` frames and
gap-timeouts BEFORE the response header are before-first-byte — the chain
walks on, the standing endpoint invariant unbroken. After the response
header, everything returns verbatim — mid-stream death included (truncation
surfaces; no retry, no splice). NO mid-stream failover, ever.

**Revocation:** inference connections register in the supervisor registry
BOTH directions (`ConnKind::Inference`); the epoch sweep tears down a
revoked peer's in-flight streams like any other connection — this is what
makes the short-TTL-at-verify posture honest (the envelope authorizes stream
START; the sweep governs stream LIFE).

## Implementation plan (milestones — each section is the executable spec)

**byzantion/4.1 — routing generalization (the trunk head; pure-engine,
hermetic, iroh-free).**

> **Status: CLOSED 2026-07-06** (commits on
> `feat/byzantion-4.1-routing-generalization`; the default `--workspace` gate
> green, kinds 49 everywhere, no version bump). Landed as specced; the
> executor-refined shapes, recorded:
> the **neutrality construction is arithmetic, not approximate** — each
> preset's locality weight is split EXACTLY IN HALF between `locality`
> (sovereignty) and `network_distance`, and the scorer sums the pair FIRST;
> with the hosted pin (`s_nd = s_locality` for every non-mesh candidate),
> `w/2` being a power-of-two division makes the pair reproduce the pre-split
> contribution `fl(w·x)` bit-for-bit, so the neutrality suite compares
> `f64::to_bits` (a frozen `OldReferenceScorer` — the pre-4.1 scorer
> verbatim, installed through the `RouteScorer` seam — is the "old engine";
> `neutrality_table` + `neutrality_proptest`, 1024 arbitrary no-mesh
> snapshots, plus `remote_table` for the new behavior). A 50/50 re-tune
> re-derives the argument, never just the literals. **Filter order**:
> TargetMatch → Flavor → ContextWindow → Modality → PeerUnreachable →
> CapabilityGate → HostedGate (request-shape filters first — the more
> informative attribution; absence beats scope for a dead peer; the hosted
> gate keeps its "but for the flag" last position — no-mesh near-miss
> reports are byte-identical too). **Structural origin**: the snapshot's
> `remote_backends` map (`RemoteBackendEntry` = view + `origin_device_uuid`
> + advisory `rtt_ms`/`present`) behind an internal `BackendRef`;
> `backend_for` stays LOCAL-only (the 4.3 divert seam) and
> `RouteCandidate.origin` carries the attribution the codec reads. The
> fleet-use scope is a snapshot input (`fleet_use_patterns`,
> `model_filter`-idiom prefixes; `None` = blanket — `CapabilityGate` never
> fires until an operator scopes it; the config key that feeds it is 4.2+
> material). The mesh-peer distance value is `REF/(REF + rtt/shape)` with a
> log₂ body-size `shape` — constants non-normative (the normative properties
> — monotone in RTT, monotone in body size, 0.5-neutral on unmeasured RTT —
> are table-pinned). Wire appends as allocated:
> `CrossNodeBackendViewProto.concurrency_budget = 8` (0 = unbounded, NOT an
> Option sentinel — a pre-4.1 peer's view honestly decodes "no stated
> bound"), `FilterStageProto` 6/7, `RouteExplanationProto.network_distance
> = 8`, `RouteCandidateProto` 4/5, `RouteDecidedPayload` 9/10 (+ the
> payload-shape tests). The serving-side projection fn landed as
> `BackendInstance::cross_node_view() -> Option<…>` (field-by-field;
> non-`Local` sovereignty → `None` — ledger entry 6's serving half,
> wire-consumed at 4.2). The app's dry-run pane stays faithful
> (`RouteFactors.network_distance` + regenerated bindings + the two stage
> strings; both proto-enum render sites are compile-forced matches).

*What lands where:* `proxenos-routing` — the snapshot's remote-view side,
the locality split, the two new filter stages, the neutrality suite;
`proxenos-pools` — the `CrossNodeBackendViewProto` `concurrency_budget`
append + the explicit serving-side projection fn (constructed here,
wire-consumed at 4.2); `proxenos-kernel`/`proxenos-endpoint` —
`route_dry_run` and `route.decided` payload appends (fields exist from 4.1;
populated by real remote candidates from 4.2). NO mesh change, NO wire op,
NO audit kinds, NO config keys.

*Resolved shapes (the executor refines into a step plan, verifying seams
against the tree first; shapes indicative, semantics normative):*

- **The snapshot's remote side**: `RegistrySnapshot` grows a remote-backend
  map (`BackendInstanceId → { view: CrossNodeBackendView, origin_device_uuid,
  rtt_ms: Option<u32>, present: bool }`-shaped) beside the existing local
  map; remote pools merge into `pools` (a `Pool` already carries `node` and
  no `endpoint_url`; its `backend_instance` resolves in the remote map). The
  engine gains an internal backend abstraction over the two maps (kind /
  sovereignty / concurrency budget / origin) — a `CrossNodeBackendView` can
  NEVER be widened into a `BackendInstance` (no `endpoint_url` to invent;
  the compiler-enforced omission is the point). The engine's
  silently-drop-poolless-backends behavior now consults both maps.
- **The locality split** (ledger entry 9, the normative construction):
  `locality` keeps its name, weights, and per-sovereignty values —
  documented as the SOVEREIGNTY factor; a mesh peer's pools arrive
  sovereignty-`Local` and score as Local. `network_distance` appends:
  local = 1.0; hosted = the candidate's own `locality` value (the neutrality
  pin); mesh peer = derived from advisory RTT scaled by request shape (the
  new `RouteRequest` byte-size input; big-prefill requests tolerate distance,
  short interactive ones don't — `future/0033` §3). Weight tables re-derived
  with the neutrality property as the acceptance bar: **any candidate set
  containing no mesh peer produces byte-identical `RouteExplanation` totals
  and ranking to the pre-phase engine** — pinned by porting a representative
  slice of the existing scorer/engine expectations into a before/after table.
  `ROUTE_SCORER_IDS` stays `["default_v1"]` (behavior-identical where the
  old engine was defined; the new factor only discriminates where the old
  engine had no opinion).
- **The two filter stages** (`FilterStage` is `#[non_exhaustive]` — append):
  `PeerUnreachable` (the pool's origin peer is `Gone`/view-stale — presence
  as candidacy, never authorization) and `CapabilityGate` (the pool's model
  is outside the operator's configured fleet-use scope — with the blanket
  default this never fires; it exists so scoped configs explain themselves,
  the hosted-gate near-miss parity `future/0033` §1 requires). Stage order
  relative to the existing five: executor-refined, documented in rustdoc
  (near-miss attribution goes to the FIRST failing stage; unreachable-peer
  attribution should win over capability attribution for a dead peer).
- **`route_dry_run` + `route.decided`**: the dry-run response and the audit
  payload gain the append-only remote-attribution fields
  (`remote_device_uuid`, `remote_node_name` — empty/absent for local
  selections). Near-miss rendering gains the two new stage names.

*Test matrix (hermetic, default gate):* the neutrality before/after table
(no-mesh sets: all-local, local+hosted gate-closed, local+hosted gate-open —
byte-identical totals + ranking); remote-candidate scenario tables (access:
remote-only model resolves and wins; locality: local wins under PreferLocal
with both routable; distance discrimination: near vs far peer; PeerUnreachable
and CapabilityGate near-misses named; `Any`/class targets admit remote pools;
unclassified-vs-floor unchanged for remote pools); proptest sibling
(arbitrary no-mesh snapshots: new engine ≡ old engine — the property
formulation of neutrality); `budget == 0` remote candidates score headroom
1.0 only when the view says unbounded (the appended field defaulting proven).

*Milestone non-goals:* no wire op, no fleet view feed (synthetic snapshots
only), no dispatch divert, no mesh/config change.

*Exit:* default `--workspace` gate green; the neutrality suite green and
committed as the standing regression bar; kinds still 49 everywhere; the
`route.decided` proto append lands with its payload-shape test.

**byzantion/4.2 — fleet pool visibility (the wire; hermetic + the CI mesh
lane).**

> **Status: CLOSED 2026-07-07** (three part-commits + this close on
> `feat/byzantion-phase-4`; the default `--workspace` gate green WITHOUT
> iroh, the mesh lanes (mesh/daemon/agora, tests + clippy + docs) green,
> kinds 49 everywhere, no version bump). Landed as specced; the
> executor-refined shapes, recorded: the **supervisor seam** landed as
> request-response over the existing loop channel (`Event::PeerStatuses` →
> `PeerStatus { device_uuid (set-resolved, fail-closed omit), endpoint_id,
> present (Up|Degraded over PRESENCE conns), rtt_ms (transport-smoothed via
> `conn.path()`), path_changes, advertises_inference }` behind
> `MeshSupervisor::peer_status_client()`) — NOT a `MeshEvent` append: that
> feed is 1:1 audit-bound in the daemon pump, and presence ticks must never
> spam the chain; loop-owned state leaves only as point-in-time snapshots.
> The **serving gate reordered op-match before clause 5** (spec-forced:
> the required grant is per-op — query_audit → `SystemMetadata`,
> query_pools → `PoolManage`; every pinned refusal arm is
> order-insensitive), and a `serve_inference = false` seat refuses the
> pools op as `unexpected_op` — an unserved op IS unexpected on that seat;
> the denial-reason vocabulary gained nothing. The **per-op TTL table
> lives in the typed `A2aClient` methods** (`query_peer_pools` pins
> `FLEET_VIEW_ENVELOPE_TTL_SECS`; callers cannot mismatch an op and a
> window); the nil-UUID `on_behalf_of` needed NO serving-side change (it
> parses as a session UUID — the interpretation, not a format change).
> The **pools projection** landed as `pool_cross_node_proto` (an
> exhaustive destructure — a future `Pool` field is a compile error at the
> projection until a crossing decision is made) producing the existing
> `PoolProto`; ingest validation lives in `FleetView::ingest` (non-`Local`
> rows reject row-wise, orphaned pools drop, counts surfaced via
> `IngestOutcome`) with the origin check in the puller; presence loss
> propagates ≤ one pass (`sync_presence`, never deleting) with the
> 2×-cadence staleness fold as the backstop. The **puller** split
> `pass()`/`pass_over()` (the two-seat harness has no coordinator, so the
> real enumeration path never sees a directory `inference` flag there —
> the core is driven directly; the enumeration path is covered by the
> supervisor's deterministic status test + the presence-loss arm).
> `MeshA2aServedPayload` appended `views_returned = 6` /
> `pools_returned = 7`; the op-string vocabulary moved to consts in
> `proxenos-kernel::a2a` with its append pin. The **`FleetView` is
> constructed unconditionally** (tag 97 always answers; only the puller +
> the two snapshot merges are config-gated), and each config key landed
> beside its consumer (`serve_inference` with the serving arm;
> `use_fleet_inference` + `fleet_view_poll_secs` with the puller — the one
> commit-split deviation, gate-hygiene-motivated). Wire as allocated: a2a
> op/body tag 3, IPC tag 97, `FleetPeerSliceProto`. The directory flag now
> advertises the VISIBILITY half only until the 4.3 binding (the recorded
> intra-phase state).

*What lands where:* `proxenos-mesh` — a2a op tag 3 (`query_pools`), the
supervisor presence + per-peer-RTT surfaces, the `inference` directory
service string; `proxenos-pools` — the mesh-free `FleetView` store (RAM-only,
`device_uuid`-keyed) + the ingest validation; `proxenos-daemon` — the
periodic puller, the serving-side op handler arm (allowlist projection), the
`[mesh]` config keys; `proxenos-kernel` — IPC tag 97 (`query_fleet_view`) +
the snapshot-merge into `build_snapshot`/dry-run when `use_fleet_inference`;
the CLI subcommand. NO new audit kinds (the a2a `op` vocabulary grows).

*Resolved shapes:*

- **The op** (the tag-96/tag-3 pattern verbatim): request
  `query_pools {}` → response `{ origin_device_uuid, views:
  repeated CrossNodeBackendViewProto, pools: repeated PoolProto }`. The
  serving arm runs the five-clause gate (required = `PoolManage`, the local
  pool-read gate's grant), then the **explicit allowlist projection**: only
  `Local`-sovereignty backends project (hosted excluded structurally,
  ledger entry 6); pools project field-by-field through a documented
  projection (never a reflexive `encode(pool)` — a future `Pool` field
  requires a deliberate projection decision to cross a node boundary);
  `endpoint_url` and memory ceilings cannot cross (the view type). Serving
  audit: coalesced `mesh.a2a_served { op: query_pools }` per (peer, boot);
  denials per-event.
- **The puller**: a daemon periodic task (`fleet_view_poll_secs`, default
  30 s, immediate first tick — the `reconcile_pools` idiom), iterating
  present peers whose directory entry advertises `inference`; outbound mint
  inside the supervisor loop wrapping a canonical `PoolManage` encoding with
  `FLEET_VIEW_ENVELOPE_TTL_SECS = 120`; kernel-initiated
  (`Requestor::Kernel`), coalesced `mesh.a2a_requested` (all-`None` actors
  BY DESIGN — ledger entry 3). Failure-isolated per peer (one dead peer
  never stalls the pass). Ingest: verify origin against the conn peer,
  REJECT non-`Local` sovereignty rows, stamp `fetched_at`, replace that
  peer's slice wholesale.
- **The `FleetView` store**: `proxenos-pools`, no mesh dependency —
  `device_uuid → { views, pools, fetched_at, present, rtt_ms }` behind the
  shared handle both `build_snapshot` sites read; a peer's slice drops to
  not-present (NOT deleted) on presence loss — the pools stay visible to the
  engine and near-miss as `PeerUnreachable` (ledger entry 9); a slice
  staler than `2× poll` is treated as not-present (staleness = a latency
  miss, the standing advisory contract). Lost on restart by design.
- **The supervisor surfaces**: presence transitions + per-peer smoothed RTT
  exposed to the daemon (the executor picks the seam — extend the
  `MeshEvent` feed (append-only registry) or an accessor handle beside
  `a2a_client()`; semantic bar: the puller/view learns transitions without
  reaching into supervisor internals, and `PathMetrics.path_changes` gains
  its recorded in-process consumer). The directory `services` string
  registry grows **`inference`** (append-only; self-published IFF
  `serve_inference`; advisory reachability only — consumers still gate
  nothing on directory content). Between the 4.2 and 4.3 closes the flag
  advertises the visibility half only; final semantics land with the 4.3
  binding (intra-phase state, recorded here).
- **Tag 97 (`query_fleet_view`)**: session-gated
  `require_session_grant(…, PoolManage, …)` (the same grant the local pool
  read demands), returns the RAM view origin-tagged + staleness-stamped —
  the operator/CLI/m44 introspection surface. The CLI subcommand renders
  per-peer pools with presence/staleness (executor verifies the client
  binary's conventions).
- **Config**: the three keys (rider) — `serve_inference` gates the op
  handler + the flag; `use_fleet_inference` gates the puller + the merge;
  neither default changes any existing behavior (both false ⇒ the phase-4.2
  daemon is byte-identical in observable behavior to 4.1's).

*Test matrix:* hermetic — projection allowlist (hosted excluded; a synthetic
extra field never crosses without a projection edit), ingest rejection
(non-Local sovereignty, origin mismatch), staleness/presence transitions in
the view, tag-97 gate refusals; mesh lane (the two-daemon pair, software
certs + capability keys, `AllowDevSoftware` stated) — the pull round-trip
end-to-end (views + pools land, endpoint_url absent BY TYPE), the coalesced
audit shape (exactly one served/requested pair per peer per boot, denials
per-event), envelope TTL enforced (an expired short-TTL envelope refuses
`expired`), presence loss → view not-present → (with 4.1) `PeerUnreachable`
near-miss in a real dry-run.

*Milestone non-goals:* no inference dispatch, no ALPN binding, no divert; no
directory content beyond the flag string.

*Exit:* default gate green WITHOUT iroh; the mesh lane green; kinds still 49
(the `op` vocabulary growth has its append test); the 4.2 staged annotations
applied at close.

**byzantion/4.3 — inference over the mesh (the one-way door; rides ADR
0017; kinds 49 → 51 in THIS commit).**

> **Status: CLOSED 2026-07-07** (three part-commits + this close on
> `feat/byzantion-phase-4`; the default `--workspace` gate green WITHOUT
> iroh, the mesh lanes (mesh/daemon/ipc/agora, tests + clippy + docs)
> green, kinds 51 with the doc citations moved IN the part-3 code commit,
> the endpoint host-listener + egress-proxy diffs verified EMPTY vs the
> 4.2 close, no version bump). Landed as specced with the
> executor-refined shapes, recorded: the **grant tag corrected 18 → 25**
> (operator-ruled at kickoff: the oneof already ran 1–24 with
> `checkpoint = 18`; append-only means next-free — the ledger, riders,
> and staged texts carry the correction). The **serve-core split in two
> layers** (spec-forced: clause 5b needs the RESOLVED `model_variant_id`,
> and the endpoint crate cannot run clause 5 — it never depends on the
> kernel): public `resolve_serve_target` (LIVE reads; unknown_pool /
> not_routable / hosted_excluded) + `serve_target` (`saturated`
> pre-enter, `malformed` parse) over the crate-private `serve_resolved`
> engine the LOCAL axum path enters with SNAPSHOT objects — no
> frozen-snapshot→live-read drift, no double reads, zero admission
> checks on the local path (the 43 pre-existing endpoint tests passed
> untouched before the new ones were added). **Clause 5 is two-phase**
> (the contract's "clause 5 then pool validation" is literally
> unsatisfiable — the pattern needs the pool): 5a decodes + kind-gates
> BEFORE the lookup (a `PoolManage` wrap refuses `insufficient_grant`
> without learning whether the pool exists), 5b pattern-checks after it.
> The **serving relay always streams** (`serve_target(stream: true)`;
> buffering happens once, at the requester's edge, so a began-response
> death is the same 502 local or remote and `UpstreamBodyRead` stays
> local-path-only); `InfHeader.stream` is the AUDITED value. The
> **three-hop cancel needed three reset-awareness points** (the
> disconnect test found the gap live): the requester's post-header
> reader selects on receiver-closure, the serving relay holds a
> split-stream read probe (post-`InfEnd`, ANY inbound completion is
> reset/violation), and the daemon's relay feeder selects on
> channel-closure — without them every hop only noticed the peer at its
> next write and the cancel stalled to the idle timeout. `register()`
> now takes `Arc<dyn MeshConn>` and the dial leg funnels its connection
> back through `Event::InferenceOutbound` into the SAME ALPN ladder
> (insert-then-check covers the mid-dial revocation race);
> `mint_for_peer` is the extracted `handle_a2a_call` mint block (two
> callers now). Shape errors reuse `malformed` (unparseable body /
> pool-id / flavor / headers, and the 64 MiB collected-body sanity cap);
> the flavor crosses as append-only strings. Idle registered inference
> connections die to the untouched QUIC idle timeout and deregister via
> their watcher (no keepalive pinger — `InfProgress` is the liveness
> story; the requester dials per request). The heartbeat proof is
> hermetic: a backend silent for 35 s served through the heartbeats PAST
> the real, untouched ~30 s idle timeout (the deliberate slow test in
> the mesh lane).

*What lands where:* `proxenos-mesh` — `INFERENCE_ALPN` bound fail-closed,
the frame protocol module, `ConnKind::Inference` registration both
directions, the outbound dial/mint supervisor arm; `proxenos-endpoint` — the
serve-core extraction (public, axum-free) + the `MeshInferenceDialer` seam +
the structural-origin divert in `forward_chain` + the `/v1/models`
fleet-merge; `proxenos-capabilities` — `MeshInference` (grant tag 25, kind
string `mesh_inference`, pattern-subset attenuation arm + table/proptest
pairs); `proxenos-daemon` — the serving-side inference handler (the
`KernelA2aHandler` clone), config wiring; `proxenos-audit` — the two kinds
(49 → 51; doc citations in this commit); `proxenos-mesh-cert` — the two TTL
constants (freeze-table-pinned). The egress proxy and the host listener are
UNTOUCHED (the standing structural expectation: both diffs empty).

*Resolved shapes:*

- **The frame protocol** (new module, the coord.rs length-prefixed prost
  idiom, per-frame cap kept at the existing `MAX_FRAME_LEN`; tags
  append-only from birth; chunked-SYMMETRIC because request bodies — vision
  payloads — routinely exceed one frame): request
  `InfHeader { envelope, pool_id, flavor, stream, headers } · InfChunk*
  · InfEnd`; response `InfProgress* · (InfRefused { reason } |
  InfRespHeader { status, headers } · InfChunk* · InfEnd)`. One request per
  bidi stream; the connection may carry sequential streams. The two-way
  door: stream semantics live behind the ALPN version.
- **Timeouts + heartbeats** (the iroh ~30 s QUIC idle timeout is NOT
  overridden and keepalive pingers exist only on presence connections —
  model load and long prefill are silent windows that WILL kill a naive
  stream): the serving side emits `InfProgress` on a ~10 s cadence from
  accept until `InfRespHeader`; the requester uses dial+first-frame ≈ 30 s
  (the a2a parity) then a per-frame GAP timeout ≈ 60 s reset by any frame,
  `InfProgress` included. `InfRefused` and a pre-header gap-timeout are
  before-first-byte (fail over down the chain); after `InfRespHeader`
  everything is verbatim — mid-stream death surfaces as truncation, never a
  retry (the standing no-mid-stream-failover invariant, extended verbatim to
  the mesh hop).
- **Serve-through-load vs fast-reject** (the contract section): fast-reject
  ONLY for `saturated` (in_flight ≥ budget with budget > 0 — an
  unbounded-budget backend NEVER fast-rejects), `unknown_pool`,
  `not_routable`, `hosted_excluded`; a cold-but-routable pool serves THROUGH
  `ensure_loaded` under heartbeats. Reasons append-only from birth.
- **The serve-core extraction** (the load-bearing refactor,
  behavior-preserving for the local path — the existing endpoint suites are
  the regression bar): a public axum-free core in `proxenos-endpoint`,
  "serve ONE named local pool": `(pool_id, flavor, stream, headers, body
  stream, credential-consumer discriminant) → { status, headers, byte
  stream, InFlightGuard }` — skips routing (the requester decided),
  validates local+routable, re-runs `strip_ingress_headers` (defense in
  depth: a peer must NEVER inject `authorization`/`x-api-key` under the
  serving seat's credential attach), does the ONE model rewrite (the
  serving seat's rewrite — the requester forwards the body VERBATIM,
  preserving one-rewrite-total across the fleet), runs `ensure_loaded`, the
  bind-time credential attach under the caller's consumer discriminant
  (`endpoint_dispatch` from the axum handlers, **`mesh_dispatch`** from the
  mesh handler — the appended fourth member), and `RouterState::enter` (mesh
  serves feed the serving seat's own headroom — ALSO the fast-reject input).
  The axum handlers wrap it; the mesh handler pumps it into frames.
- **The divert** (`forward_chain`): a candidate whose backend resolves in
  the snapshot's REMOTE map (structural origin — never a NodeId comparison;
  ledger entry 4) routes through the `MeshInferenceDialer` seam
  (`Option<Arc<dyn …>>` on the endpoint state, trait endpoint-side,
  implemented daemon-side over the supervisor — the `Kernel.peer_audit`
  OnceLock precedent; `None` ⇒ remote candidates never entered the snapshot,
  the arm is structurally dead in mesh-less builds). The requester counts
  the remote flight in its own `RouterState` under the remote
  `BackendInstanceId` (advisory self-throttle; the serving seat's counter is
  the authoritative one).
- **The outbound leg runs supervisor-side**: an `Event` arm mints
  (`INFERENCE_ENVELOPE_TTL_SECS = 300`, audience = the origin peer,
  `on_behalf_of` = the nil sentinel), dials `INFERENCE_ALPN`, REGISTERS the
  connection (`ConnKind::Inference` — sweep-covered), and hands the stream
  to the dialer's pump task via oneshot; **the supervisor loop never pumps
  inference bytes** (a structural invariant — the loop stays anemic).
  Inbound: accepted inference conns register the same way. The sweep
  section's kill covers both (a revoked peer's generation dies mid-stream —
  the capstone arm).
- **The serving handler** (daemon-side, the `KernelA2aHandler` clone): the
  contract section's gate order; on pass builds `Requestor::FleetPeer`
  (nil `on_behalf_of` accepted — ledger entry 5, documented at the type)
  and audits `mesh.inference_served` per stream (fail-closed, the a2a
  idiom) or `mesh.inference_denied` with the named reason. Internal faults
  refuse `internal` on the wire WITHOUT `mesh.inference_denied` (the
  phase-3 rule).
- **`/v1/models`**: with `use_fleet_inference`, the union per ADR 0018
  (dedup by exact string); flag off ⇒ byte-identical to today.
- **The inventory rows**: the contract section IS the inventory (the
  ADR-0012 pattern); the 4.3 commit body cites it.

*Test matrix:* hermetic — grant attenuation tables (pattern subset;
`MeshInference ≰ PoolManage` and vice versa; clause-5 sufficiency/refusal);
serve-core behavior-preservation (the existing endpoint suites green
untouched + direct core tests: re-strip, rewrite, consumer threading, guard
balance on every exit incl. mid-body drop); frame codec tables + proptest;
mesh lane (two-daemon) — the streamed end-to-end (SSE bytes byte-identical
through the mesh hop), serve-through-load under heartbeats (a slow-fixture
backend loading >30 s with the QUIC idle timeout UNTOUCHED — the heartbeat
proof), every refusal arm (`saturated` with budget=1 + a parked stream;
`unknown_pool`; `not_routable`; `hosted_excluded`; the envelope arms
expired/audience/insufficient — a `PoolManage`-wrapped envelope REFUSES the
inference gate), three-hop client-disconnect propagation (axum drop → frame
reset → upstream abort → both guards balanced), sweep-kills-in-flight
(epoch advance mid-stream → `CLOSE_REVOKED`, truncation surfaces, redial
refused), `budget == 0` never fast-rejects.

*Milestone non-goals:* no affinity; no phone/app work; no live fleet run;
no relay/discovery/coordinator change; the a2a audit-read path untouched.

*Exit:* default gate green WITHOUT iroh; the mesh lane green; kinds = 51
with doc lockstep IN THIS COMMIT; the endpoint host-listener + egress-proxy
diffs EMPTY (checked); the 4.3 staged annotations applied at close.

**byzantion/4.4 — the m44 capstone: the fleet serves the flagship
(recorded-live; the close IS the phase close at `0.16.0`).**

> **Status: CLOSED 2026-07-09** (run + close on the phase-long
> `feat/byzantion-phase-4`; ONE PR for the whole phase — the phase close at
> `0.16.0`). Exit verified: `results/M4.4.jsonl` PASS on every gating
> criterion, zero deferrals (policy + hardware named per run; proxd
> `a9008fd` on all four seats; the fingerprint recipe `9ed016bec53df028`
> both passes): the AVF brokered flagship (Claude Code in a real AVF
> sandbox on mac, `requestor_context = sandbox:<id>`) served by odin's
> LM Studio cross-node over `proxenos/inference/1` (reply "proxenos", SSE
> intact end-to-end; the host-loopback corroboration recorded beside it);
> ONE rewrite on the serving seat (request `m44/flagship` → served AND
> response `openai/gpt-oss-120b`); FleetPeer attribution on odin's
> `mesh.inference_served` (all-None actor columns, payload-borne issuer,
> the nil `on_behalf_of` sentinel) beside mac's attributed `route.decided`;
> locality `chain[0]` local under PreferLocal (a 36-candidate alias
> dry-run); the refusal arms live on odin's chain (`insufficient_grant` ·
> `expired` · `unknown_pool` · `saturated` with mac's failover walking on,
> `candidate_count ≥ 2`); the presence near-miss `peer_unreachable` naming
> frigg's pool (named, not vanished; candidates returned on restart); the
> revocation arm — the throwaway's in-flight generation DIED on the
> epoch-8 install (survivor teardowns 0.53–0.59 s `reason=revoked` on all
> three seats, 62 code-1 refused redials + the relay
> `revocation_disconnect`, no re-registration, an 8.8 h observation span);
> the phone's monotonic guard held (the epoch-6 AND epoch-7 byte-identical
> replays refused on-device; every epoch signed exactly `last_signed + 1`);
> the coordinator learned NOTHING (zero inference/pool/model/endpoint_url
> strings across its journal + relay events; the boot file byte-equal to
> the epoch-5 export for the whole arms window, refreshed 5→8 only at the
> graduation, probe `fetch newer epoch=8 verified=true`).
> **Honest-descope (named, none masking the PASS):** (1) epoch 7 was
> signed on-device but its snapshot export was LOST to a replay-import
> (`docs/future/0044`) — the run advanced to epoch **8** for the
> revocation (`INFERENCE_EPOCHS = (6, 8)`; the guard intact, 7 = the
> phantom); the end state is the durable five at epoch **8**, not 7.
> (2) The revocation severance landed in the BEFORE-first-byte window —
> the cold 120B prefill outran the pre-publish hold, so the client-side
> evidence is the dispatch-failover error body (mac's endpoint WARN names
> the severed dispatch), not cut content bytes; the sweep teardown of the
> live in-flight generation is fully recorded, and the mid-CONTENT
> sub-flavor stays covered by the 4.3 mesh-lane sweep-kills-in-flight
> test. (3) `no_new_coordinator_knowledge` was RESTRUCTURED at aggregate
> time: the directory before/after diff was unsatisfiable as choreographed
> (agora exposes no directory dump carrying the flag — itself evidence of
> the floor); the recorded fold is the STRONGER negative assertion over
> everything agora persists, plus the boot-file byte-equality. (4) The
> query_pools coalescing fold was recalibrated to the actual
> per-(server-boot, peer) semantics (2 rows = 1 odin boot × 2 pollers
> across hours of 10 s pulls; the coalesced rows sample the FIRST pull,
> which preceded odin's pool probe — counts 0 there, the view content
> proven consumer-side). Run notes: the run resumed across an operator
> break with the fleet live (the 8.8 h span is the honest window);
> saturation used the external `pub`-park lever (per-backend headroom, the
> scorer's locality untouched); the mac seat restarted once mid-run
> (config keys appended). End state: the durable five at epoch 8, fleet
> inference live (seat keys retained), odin's budget restored, mac's pool
> re-enabled, the throwaway revoked + removed. No workspace code change;
> kinds stay **51**.

> Sequencing within the run: rollout (binary-before-config, all seats on
> the 4.3 proxd; frigg provisioned with a real local engine; odin's
> `concurrency_budget` pinned low for the saturation arm; the locality
> alias in place) → epoch 6 adds a THROWAWAY serving seat (co-located, the
> m34 `XDG_RUNTIME_DIR` idiom, sharing a real backend) → the positive arms
> → the refusal arms → epoch 7 omits the throwaway MID-GENERATION (the
> revocation arm) → end state: the durable five-member fleet at epoch 7.
> Phone choreography: two passes of the standing seven-step runbook
> (baseline `last_signed = 5`; the m24/m34 pipeline).

*What lands where:* the `m44` runner in the spike workspace (the m3x
machinery reused; JSONL, runtime-computed pass, deferred-never-masks-pass;
strip-ANSI before key=value matching); `results/M4.4.jsonl`; the close
annotations; the close commit bumps `0.16.0` + the CLAUDE.md citation in the
same commit (after `cargo clean` — the version-bump rebuild rule).

*Resolved shapes — falsifiable criteria (gating, runtime-computed; policy +
hardware named per run; `production_policy_named` on every `mesh_started`
line; `same_root_as_m15` — the fingerprint recipe `9ed016bec53df028`):*

- `fleet_view_live` — mac's tag-97 view shows odin's (and frigg's) pools
  origin-tagged, `endpoint_url` absent; odin's chain carries the coalesced
  `mesh.a2a_served { op: query_pools }` (exactly one per boot).
- `access_arm` — Claude Code in a sandbox on mac (the brokered flagship
  posture) targets an odin-only model; `route.decided` on mac's chain
  carries `remote_device_uuid` = odin; the reply streams back through
  `proxenos/inference/1`; the SSE byte stream is intact end-to-end.
- `serving_rewrite_arm` — the requester forwarded the body VERBATIM (no
  local rewrite on the remote hop); odin's `mesh.inference_served` names the
  pool + `model_variant_id`, and the response body's `model` field is odin's
  variant id — one rewrite total, on the serving seat.
- `fleetpeer_attribution` — odin's chain: `mesh.inference_served` with
  all-`None` actor columns and payload-borne issuer (mac's device UUID) +
  the nil `on_behalf_of` sentinel; mac's chain: `route.decided` per request
  with the attribution context.
- `locality_arm` — a class/`Any` alias both seats can serve: `chain[0]` is
  local on mac (PreferLocal; the local-preferred thesis) — asserted via
  `route_dry_run` (the `ExactModel` two-node set is unrepresentable
  cross-engine BY the ADR-0018 namespace; the alias IS the cross-engine
  surface, so the arm exercises the namespace decision too).
- Refusal arms, each producing `mesh.inference_denied` with the named
  reason on odin's chain: `insufficient_grant` (a `PoolManage`-wrapped
  envelope presented to the inference gate — the raw-arms spike, the m34
  `pub` presenter idiom), `expired` (a min-TTL envelope presented after
  expiry), `saturated` (odin's budget pinned to 1 + a parked long
  generation; the fast-reject arrives pre-header and mac's chain shows the
  failover walking on), `unknown_pool`.
- `presence_arm` — frigg's proxd stopped; within the staleness window mac's
  `route_dry_run` shows frigg's pools as `PeerUnreachable` NEAR-MISSES
  (named, not vanished); restart → candidates return on the next pull.
- `revocation_arm` — the throwaway serving seat's long generation, started
  under epoch 6, DIES mid-stream on the epoch-7 install (sweep teardown
  `reason=revoked`; truncation surfaces on the client; redial refused at
  admission) — the first long-lived-connection-class proof of the standing
  sweep invariant.
- `phone_monotonic_guard_held` — epochs 6 and 7 sign exactly
  `last_signed + 1` each; the replay re-import refuses on-device.
- `no_new_coordinator_knowledge` — agora's boot state untouched during the
  inference arms; the directory diff is exactly the `inference` flag
  strings (asserted from the directory listing).

*Milestone non-goals:* no affinity arm (deferred, ledger entry 7); no
hosted-cross-node arm (never offered); no discovery/relay change; no new
durable seats.

*Exit:* `results/M4.4.jsonl` PASS on every gating criterion; the staged 4.4
close annotations applied verbatim; the close commit bumps **`0.16.0`** +
CLAUDE.md citations in the same commit; the byzantion README marks phase-4
closed; the versioning row drops PLANNED.

## The fleet rollout runbook (byzantion/4.4 prerequisites)

1. **Binary before config** (the `deny_unknown_fields` rule): deploy the
   4.3-era proxd to mac/odin/frigg BEFORE writing `serve_inference`/
   `use_fleet_inference`/`fleet_view_poll_secs` into any seat's
   `config.toml`. A config-first seat refuses to boot naming the key.
2. Provision frigg with a real local engine serving ≥1 pool (the odin
   LM Studio recipe; `project_omlx_over_lan_from_devbox` gotchas apply).
3. Pin odin's backend `concurrency_budget` low (1) for the saturation arm;
   restore after the run.
4. Set the locality-arm alias (a class/`Any` target both mac and odin
   serve); record the alias in the run log.
5. The throwaway serving seat: co-located proxd (isolated
   `XDG_RUNTIME_DIR`), registered against an existing local engine, added
   in epoch 6, omitted in epoch 7 — two passes of the standing ceremony
   runbook (step 5 fingerprint comparison MANDATORY each pass).

## Staged annotations (applied at the named close, verbatim; nothing lands before the code/run it describes — EXCEPT the audit-kind counts, which are CI-lockstep with the 4.3 code commit)

*At byzantion/4.1 close — invariants.md, the Routing block ADDs:*

> **The scorer factor set grew `network_distance` at byzantion/4.1**
> (append-only growth: `locality` keeps its name as the SOVEREIGNTY
> contribution with its original values; `RouteExplanation` and the
> `route.decided` payload append fields, never rename). The **neutrality
> property is normative**: any candidate set containing no mesh peer —
> hosted included — ranks byte-identically to the pre-fleet engine
> (table-pinned; the regression suite is the standing bar). Remote
> candidates enter `decide()` only through the snapshot's remote-view side
> (`CrossNodeBackendView`-typed — `endpoint_url` structurally absent; a
> view is never widened into a `BackendInstance`). `FilterStage` gained
> `PeerUnreachable` + `CapabilityGate` (append-only): presence gates
> CANDIDACY with a named near-miss, never authorization.

*At byzantion/4.2 close — invariants.md, the mesh block: the sentence
"Presence (up/degraded/gone) is observation-based (the `TerminationReason`
idiom) and ADVISORY — never a routing input until byzantion/phase-4." is
REPLACED by:*

> Presence (up/degraded/gone) is observation-based (the `TerminationReason`
> idiom) and ADVISORY — a ROUTING INPUT as of byzantion/4.2 (candidacy +
> near-miss only, never authorization: the envelope at serve time and
> membership at admission stay the only gates). Cross-node pool visibility
> is P2P over a2a (`query_pools`, the `op` vocabulary append): the fleet
> view is RAM-ONLY, `device_uuid`-keyed (the peer's `NodeId` is
> display-only — it is NOT fleet-unique), verify-on-ingest
> (`Local`-sovereignty rows only), lost on restart by design; pool/model
> metadata NEVER transits the coordinator or the directory. `query_pools`
> serving/requesting audits are COALESCED per (peer, boot) — the
> kernel-initiated puller rides all-`None` actors BY DESIGN (the
> `mesh.snapshot_*` precedent; tag-96's real-actors rule is unchanged for
> session-initiated ops); denials audit per-event. Its envelope wraps
> `PoolManage` (the local pool-read gate's grant) at the SHORT per-op TTL
> (`FLEET_VIEW_ENVELOPE_TTL_SECS`); `PoolObserve` is the recorded org-tier
> split.

*At byzantion/4.2 close — invariants.md, the `path_report` sentence "…;
`PathMetrics.path_changes` stays a stateless 0 until an in-process consumer
arrives (byzantion/phase-4)." is REPLACED by:*

> …; the in-process consumer arrived at byzantion/4.2: per-peer smoothed RTT
> feeds the fleet view as the ADVISORY `network_distance` input (telemetry
> semantics unchanged — advisory, never a state or authorization input).

*At byzantion/4.2 close — invariants.md, the directory service-string
sentence gains:* "…; `inference` joined at byzantion/4.2 (self-published IFF
the seat serves fleet inference; advisory only — NO model IDs or namespace
strings ever enter the directory, ADR 0018)."

*At byzantion/4.3 close — invariants.md, the ALPN registry line: the entry
"`proxenos/inference/1` (reserved — wire-visible forever; reservation ≠
binding)" is REPLACED by:*

> `proxenos/inference/1` (BOUND, byzantion/4.3 — the envelope-gated fleet
> inference data plane, ADR 0017; offered IFF `serve_inference` is
> configured, fail-closed; chunked-symmetric framed streams with progress
> heartbeats; the stream semantics stay a two-way door behind the ALPN
> version)

*At byzantion/4.3 close — invariants.md, the mesh block ADDs:*

> **The fleet inference data plane is envelope-gated and
> sweep-covered (byzantion/4.3, ADR 0017).** Every inference stream
> presents a `MeshInference`-wrapped envelope (grant tag 25,
> model-pattern-attenuable) verified under the five-clause contract at
> stream START (per-op TTL `INFERENCE_ENVELOPE_TTL_SECS`); stream LIFE is
> governed by the sweep — inference connections register in the supervisor
> registry BOTH directions (`ConnKind::Inference`) and a revoked peer's
> in-flight generation dies mid-stream. The requester forwards the body
> VERBATIM (the ONE model rewrite happens on the serving seat); the serving
> seat RE-RUNS the ingress header strip and attaches only its OWN backend
> credential under the appended `credential.resolved` consumer
> `mesh_dispatch`; hosted pools are never offered cross-node (fail-closed
> both sides); fast-reject covers saturation/validation ONLY (a cold pool
> serves through the load under heartbeats); refusal reasons and frame tags
> are append-only from birth; before-first-byte failover means
> before-`InfRespHeader` — after it, verbatim, mid-stream death included.
> The supervisor loop never pumps inference bytes. Daemon-initiated mints
> (`query_pools`, inference) carry the nil-UUID `on_behalf_of` sentinel —
> an interpretation of the FROZEN envelope format, never a change to it.
> The fleet model namespace is native `model_variant_id` strings verbatim,
> union-merged, alias-mediated (ADR 0018 — no node qualifiers, no synthetic
> IDs).

*At byzantion/4.3 close — invariants.md, the credential-consumer sentence:
`["backend_probe", "pool_calibrate", "endpoint_dispatch"]` becomes
`["backend_probe", "pool_calibrate", "endpoint_dispatch", "mesh_dispatch"]`
(append-only, tripwired), with the note "the fourth member is the mesh
serving path's bind-time attach (byzantion/4.3)."*

*At byzantion/4.4 close (= the phase close):* CLAUDE.md — the phase-4 status
entry (SHORT closed form), `workspace version **0.16.0**` and `kinds total
**51**` citations in the same commit as the bump; `docs/versioning.md` — the
`0.16.0` row drops PLANNED; this PRD's Status → CLOSED with the close text
in the 4.4 milestone section; the byzantion README marks phase-4 closed;
invariants.md ADDs the graduation line:

> **Fleet-aware routing is recorded-live as of byzantion/4.4**
> (`results/M4.4.jsonl`): the brokered flagship served cross-node under
> `Production` + the durable SE root — remote candidates ranked by the
> neutrality-pinned engine, dispatched over `proxenos/inference/1` with
> FleetPeer attribution on the serving chain, the epoch sweep killing a
> revoked peer's generation mid-stream, and the coordinator learning
> nothing. The host listener gained nothing; the egress proxy is untouched;
> `endpoint_url` never crossed a node boundary.

## Testing strategy

- **Hermetic (the default gate — stays iroh-free):** the entire 4.1 engine
  milestone (the neutrality suite is the phase's standing regression bar);
  the grant lattice tables + proptest; the serve-core extraction under the
  existing endpoint suites (behavior-preservation is the bar) + direct core
  tests; the frame codec; the `FleetView` store semantics; projection
  allowlist + ingest rejection; tag-97/config gate refusals.
- **The CI mesh lane (grows):** the two-daemon pair per milestone — the
  pull round-trip (4.2); the streamed inference end-to-end, heartbeat
  survival past the untouched QUIC idle timeout, every refusal arm,
  three-hop disconnect propagation, sweep-kills-in-flight (4.3). Software
  certs WITH capability keys, `AllowDevSoftware` stated per run.
- **Recorded-live:** m44 (JSONL, runtime-computed pass,
  deferred-never-masks-pass; policy + hardware named; every claim names its
  enforcing component — the criterion list in 4.4).
- Property tests follow the standing convention (`*_proptest.rs` +
  sibling `*_table.rs`, `ProptestConfig::cases` in code).

## Acceptance criteria

1. Remote candidates rank in the pure engine with the split factors and
   near-miss vocabulary; the neutrality property holds byte-identically on
   every no-mesh candidate set. (4.1; evidence: the before/after suite +
   proptest.)
2. Pool descriptors cross ONLY P2P, envelope-gated, `PoolManage`-wrapped at
   the short TTL; the view is RAM-only and `device_uuid`-keyed;
   `endpoint_url` and hosted pools structurally cannot cross; the
   coordinator and directory learn nothing but the `inference` flag. (4.2;
   evidence: the projection/ingest tests + the mesh-lane round-trip.)
3. Presence + RTT are advisory routing inputs: a `Gone` peer's pools
   near-miss as `PeerUnreachable`, never silently vanish, and never gate
   authorization. (4.1 + 4.2; evidence: the dry-run transition test.)
4. `proxenos/inference/1` is BOUND fail-closed; streams are envelope-gated
   at start under `MeshInference` (tag 25) and sweep-governed for life;
   heartbeats keep silent windows alive past the untouched QUIC idle
   timeout; fast-reject covers saturation/validation only; failover is
   before-`InfRespHeader` only. (4.3; evidence: the mesh-lane matrix.)
5. The serving seat re-strips ingress headers, performs the ONE model
   rewrite, and attaches only its own credential under `mesh_dispatch`
   (appended, tripwired); the requester forwards verbatim. (4.3; evidence:
   the serve-core tests + the m44 rewrite arm.)
6. Kinds are 51 with doc citations moved in the same commit; the new
   payloads' reasons/fields and every touched registry (ALPN, op, service
   strings, frame tags, filter stages, consumer set) grow append-only. (4.3;
   evidence: the lockstep + append tests.)
7. The fleet namespace ships per ADR 0018 (native IDs verbatim,
   alias-mediated) and `/v1/models` exposes it only under the use flag.
   (4.3; evidence: the merge tests + the m44 locality arm.)
8. `results/M4.4.jsonl` PASS on every gating criterion, `Production` + the
   SE root named, the revocation arm killing a mid-stream generation. (4.4.)
9. The host listener, the egress proxy, and the cert/snapshot/envelope wire
   formats are byte-untouched by this phase (the structural expectations;
   the nil-sentinel is an interpretation, not a format change). (Evidence:
   the diffs + the standing freeze tests.)
10. The gate stays green throughout; NO version bump before close; the
    close bumps to **`0.16.0`** with the CLAUDE.md citation in the same
    commit (after `cargo clean`).

## Risks and open questions

- **The serve-core extraction is the largest touch to a v1.0-frozen surface
  since phase 7.** Mitigation: behavior-preserving refactor gated by the
  existing endpoint suites untouched-and-green plus the neutrality suite;
  the host-listener/egress diffs are asserted empty at 4.3 exit.
- **The QUIC idle timeout interaction is live-risky** (model load + long
  prefill on odin's big models). Mitigation: the heartbeat protocol is
  designed for it and the mesh lane proves it hermetically with a
  slow-fixture backend BEFORE the capstone; the timeout itself is
  deliberately not touched.
- **LM Studio's Anthropic-flavor parity on odin** (the access arm streams
  `/v1/messages` cross-node). Mitigation: `flavor_admits_kind` admits
  LmStudio on both arms (the phase-9 dual-flavor invariant) and the m44
  runbook re-verifies live before the arms run.
- **Two ceremonies in one run** (epochs 6 + 7, the throwaway serving seat).
  Mitigation: two passes of the standing seven-step runbook; the m34
  precedent ran exactly this shape; baseline `last_signed = 5`.
- **Cross-engine ID mismatch limits `ExactModel` fleet routing** (the same
  weights under different engines are different namespace entries — ADR
  0018's deliberate outcome). The alias layer is the operator surface;
  recorded as a property, not a defect. Trigger for revisiting: a real
  cross-engine same-ID collision naming DIFFERENT models.
- **Two-generation staleness** (the view poll over the peer's own probe
  cadence). The advisory contract absorbs it (stale = a latency miss;
  fast-reject is the honest backstop) — stated, not solved.
- **Scope-creep tripwire:** any pull toward relay policy, discovery,
  coordinator-in-proxd, affinity, or hosted-cross-node is
  byzantion/phase-5+ / recorded-trigger material — STOP and defer (the
  non-goals name every trigger). Any apparent need to change a frozen wire
  format is an ADR event (`future/0042` rides it).
- **Open (deliberately deferred, recorded):** the affinity key derivation
  under context compaction (`future/0033` §8 — deferred with the feature);
  the `PoolObserve` lattice split (org tier); `future/0022`'s local-row
  interpretation rule (nothing here persists envelope-derived state).

## What this phase does NOT cover

Discovery, the signed relay-set ceiling, and the embedded coordinator
(byzantion/phase-5 — `future/0043` §1–§4 + §7, re-placed by ledger entry 1);
the fleet UI incl. the foreign-audit surface (byzantion/phase-6); billing/
entitlement (byzantion/phase-7, 0043 §5); session/cache affinity
(`future/0033` §4 — trigger recorded); envelope renewal / detached
envelopes; hosted pools cross-node; `PoolObserve`; a2a task semantics (the
two-way door stays open; `A2ATask` unseeded); remote issuance + delegation
bounding (`future/0006`); re-delegation (default-deny stands); the
phone-adapter splice (`future/0041` Track C — rides this phase's ALPN +
namespace, lands on 0041's own schedule); Windows seats (`future/0036`);
multi-authority roots (`future/0038`); the revocation ceremony (trigger
unchanged — omission still expresses retirement).
