# future/0046 — Hosted relay tiering: free peer-to-peer, paid fallback

> **Status:** Resolved
> **Resolved:** byzantion/phase-10 kickoff (2026-07-22) — promoted to
> [ADR 0028](../decisions/0028-relay-entitlement-and-subscription-tiering.md);
> the ratified subscription-or-nothing model DESCOPES §2–§4 (the free-tier
> grace/token-bucket/CGNAT machinery — preserved below as the recorded
> fallback if a free tier is ever added), while §5 (voucher presentation +
> hosted multi-tenancy) and §6 (the UI signal) carry into the
> byzantion/phase-10 PRD as build inputs. Billing landed as **phase-10**
> after the fourth shift — the phase-8/phase-9 labels below are the era's,
> left as recorded. §11's open questions discharge as: Q1 (CGNAT) answered
> "LAN-only or BYO" by the tier model; Q2 (IAP surface) resolved as the
> bounded StoreKit exception in Proxenos Root (with `future/0041` §1); Q3
> mitigated by the full-key fetch POST; Q4/Q5 resolved in the PRD (the
> bounded warming window; the {7 d validity / daily refresh / 24 h slack}
> triple); Q6 decoupled (the binary gate needs no upstream ask).
> **Taken up:** 2026-10-01, proposed — the §2–§4 fallback is being taken up
> by [ADR 0028](../decisions/0028-relay-entitlement-and-subscription-tiering.md)'s
> amendment (ratification pending): a free relay tier on separate,
> relay-only boxes, admitted statelessly on a FREE voucher (§5's
> `tier=free`, a proposed change to the signed voucher format) plus the
> seat's DeviceCert. The design input is
> [`future/0190`](0190-a-free-relay-tier-design-input.md); nothing below is
> edited.
> **Kind:** design-input
> **Blocking:** Not blocking; the product build-out of `0043` §5 — "free
> peer-to-peer, paid fallback": hosted relays assist connection
> establishment for every mesh free, sustained relayed-fallback transport is
> the paid tier. Records the free-tier gate mechanism with implementability
> verdicts against the pinned iroh-relay 1.0.1 (time-shaped
> grace-then-disconnect buildable today; byte-shaped + trickle are named
> upstream asks), the voucher-as-registration multi-tenant hosted agora, the
> tag-98 UI signal (tier is mesh-side knowledge; audit kinds stay 51), and
> the licensing/ZK placement (gate AGPL, entitlement source `ee/`, the ADR
> 0012 conceded row spelled). CGNAT policy + the IAP surface deliberately
> open. Trigger for the ADR: the byzantion/phase-9 (billing; 8 → 9 at the
> phase-8 Firecracker kickoff) kickoff or the first billed hosted-relay
> deployment.
> **Note:** Recorded design direction — operator-stated at the
> byzantion/phase-6 kickoff (2026-07-10). The build-out of `future/0043` §5;
> feeds byzantion/phase-9 (billing; shifted 7 → 8 at the 2026-07-13 phase-7
> kickoff, 8 → 9 at the 2026-07-16 phase-8 "Windows seat" kickoff). The
> mechanism options below are verified against the pinned iroh-relay 1.0.1
> sources; nothing here is implemented; nothing here is a defect. (Original
> Severity:) none — design input (product/architecture direction).
> **Date:** 2026-07-10.
> **Related:** `0043-authorized-relay-set-and-relay-entitlement.md` §5 (the
> voucher design this builds out), `0039-ee-entitlement-gate.md` (the `ee/`
> entitlement machinery), `0041-phone-app-packaging-and-third-party-surfacing.md`
> (the one-app-or-two decision §7 defers into),
> `0045-live-relay-selection-reload.md` (the phase-6 selection plumbing the §6
> signal lands beside), ADR 0005 (paid tiers map to genuine infrastructure
> costs), ADR 0010 (the zero-knowledge licensing line), ADR 0012 (the metadata
> inventory §8 extends), ADR 0015 (iroh), ADR 0019 decision 2 (entitlement
> never rides the snapshot — upheld here), ADR 0020 (the RAM-only /
> no-durable-served-traffic posture), ADR 0021 + the phase-6 PRD (tag 98
> `QueryMeshStatus`, the §6 signal's carrier).

## Context

`future/0043` §5 recorded the entitlement *plumbing* for Proxenos-operated
relays: Apple receipt → a signed voucher binding `{root_pub_hash, tier,
expiry}`, validated offline relay-side, no customer identity. This note
records the *product split* that plumbing should enforce, and the verified
mechanism for it: **hosted relays serve every mesh for what costs
approximately nothing (NAT-traversal assistance and connection
establishment) and gate what costs real money (sustained relayed-fallback
transport — the egress line item phase-1's H3c cost model prices).** Free
meshes get the full peer-to-peer product wherever a direct path can form;
paid meshes get the relay as a transport of last resort; self-hosted relays
stay entirely outside the scheme (§9). The gate mechanism was checked
against the actual iroh-relay 1.0.1 API (appendix) so the billing phase inherits
implementability verdicts, not guesses.

## 1. Product shape and the pricing frame

A relay performs two separable roles: it brokers the address exchange and
carries the brief bootstrap traffic that lets two endpoints attempt a direct
P2P connection, and it serves as the encrypted fallback transport when no
direct path forms. The first is a coordination burst; the second is
sustained bandwidth. The COGS lives almost entirely in the second, so the
paywall lands on a real architectural seam, not a contrived one:

- **Free (any mesh):** hosted relays assist connection establishment —
  traversal signaling and the bootstrap window — without limit. Every pair
  that *can* hole-punch gets full, unmetered, direct connectivity.
- **Paid (voucher `tier=paid`):** hosted relays additionally carry sustained
  relayed-fallback transport, indefinitely.
- **Self-hosted (any provider):** no gate at all (§9).

The pricing copy must state the split as the cost structure it is —
**"direct-path connectivity is free and unlimited; running your traffic
through Proxenos relays as fallback is the paid feature"** — and never as
"free relays, but…". This matches Amendment 03's recorded shape ("LAN-only
or direct-peer cheap or free, hosted-relayed more expensive or metered") and
ADR 0005's principle that paid tiers correspond to genuine infrastructure
costs. No published promise constrains the choice: the repo ships no FAQ,
and the README deliberately records the hard CGNAT↔NAT pairing as
*relay-carried, not direct* — hedged, never "add a relay and everything is
free."

## 2. The constraint that shapes the gate: establishment and transport are entangled

In iroh, relayed data is the *default early state* of a healthy connection,
not a post-failure fallback: the initial bytes of essentially every
connection flow over the home relay while the direct path is negotiated in
parallel, and the connection migrates to direct once hole-punching
succeeds. A gate that refuses to carry free-tier traffic outright would not
degrade free meshes to direct-only — it would break the bootstrap that
direct connections themselves depend on, severing the very pairs the free
tier promises to serve. **The gate must therefore be time- or volume-shaped
(admit, carry the bootstrap generously, then act), never carry-nothing.**
The grace window is the whole tuning problem: too tight severs slow-NAT
direct negotiations mid-flight; too loose gives away meaningful sustained
fallback. It wants dialing in against real time-to-direct distributions
across NAT types — exactly the JSONL-evidence discipline the fleet
milestones already use (the phase-1 H4 direct-vs-relay ratio measurement is
the natural input).

## 3. The CGNAT question — presented, deliberately open

Some pairs can never hole-punch (both endpoints behind CGNAT or symmetric
NAT). For them, "gate sustained fallback" means "no durable connectivity on
the free tier." Two policies, both kept live; **the decision is deferred to
byzantion/phase-8** (it is a pricing-posture call that wants the H4-style
relay-ratio telemetry and the H3c cost data in hand):

- **Hard gate after grace.** Free sessions still relaying past the grace
  window are closed (endpoints keep retrying direct freely). Legible, maps
  exactly to cost, implementable today (§4 variant A), and the upsell is
  honest: permanent-relay topologies are the paid feature. Harsher funnel
  for residential/cellular users.
- **Indefinite trickle.** Free meshes keep a throttled-but-usable fallback;
  paid unlocks full rate. Kinder ("faster", not "at all"), preserves free
  usability for the CGNAT slice — but it is NOT implementable against stock
  iroh-relay 1.0.1 (§4 variant B), it blurs the paid proposition
  (permanently usable slow transport), and a mystery-slow network is itself
  the illegible failure mode §6 exists to prevent, so a trickle would still
  need the full signal work.

Recorded leaning, not a decision: start hard-gate-with-generous-grace (the
reversible direction — a trickle can be *added* later if the upstream
rate-limit hook lands, whereas walking back a free allowance is a
taking-away), revisit when the telemetry says what the CGNAT slice actually
is.

## 4. The free-tier gate mechanism (verified against iroh-relay 1.0.1)

The gate lives where `future/0043` §5 put entitlement: the relay-side
access-control hook — `MeshAccessControl` in `crates/proxenos-agora`
(`src/access.rs`), the same struct that today enforces membership admission
and the proactive revocation `sweep()`. The accounting home (both variants):
grow the gate's live-connection registry from a bare
`endpoint → connection-id set` to per-connection records
`{connection_id, connected_at: Instant, root_pub_hash, tier}`, populated in
`on_connect` (tier from the presented voucher, §5), pruned in
`on_disconnect`. RAM-only, monotonic-clock, zero persistence — conformant
with ADR 0020 (per-mesh *durable* usage records at the relay remain the
recorded future `ee/`-adjacent trigger, deliberately not built here). The
relay's JSONL event stream gains `grace_disconnect` / `grace_deny` kinds
beside `revocation_disconnect`.

**Variant A — admit → grace window → disconnect (implementable today,
time-shaped).** A sibling to the revocation sweep: on every tick,
`overstayed_live()` collects free-tier connections older than the grace
window and calls `Clients::disconnect(endpoint, Some(connection_id))` —
per-connection targeting, graceful flush, same idempotent
retry-until-`on_disconnect` discipline as the existing sweep. Reconnect
churn (reconnect to reset the window) is bounded by a RAM-only per-mesh
token bucket (N grace sessions per hour, burst B); an exhausted bucket
answers `Access::Deny { reason }` — and that reason string reaches the seat
typed (appendix, finding d), which is what makes §6's UX truthful. Bucket
state evaporates on relay restart: acceptable, it is an abuse bound, not
billing evidence.

*Honesty caveat:* the 1.0.1 embedder API exposes no per-connection traffic
counters (appendix, finding b), so time-shaped A cannot distinguish an
idle-but-listening free seat from one pumping traffic — and a hard session
TTL periodically drops a free seat's relay presence, which is also its
*inbound reachability* for being dialed. Generous windows and budgets
approximate the intent; the precise form is:

**Variant A′ — byte-shaped grace (the target end-state; needs a small
upstream PR).** With per-connection relayed-byte counters, the predicate
becomes `bytes_relayed_past_bootstrap > quota`: idle listeners are never
killed, free-seat inbound reachability is fully preserved, and the gate
meters exactly the thing that costs money. The upstream ask is small and
embedder-motivated: per-connection byte counters keyed by the
`ConnectionId` the access hooks already receive (or an
`on_traffic(endpoint, connection, bytes)` default-noop on the
`AccessControl` trait).

**Variant B — indefinite per-tier throttle (NOT implementable on stock
1.0.1).** The only rate limit is one static, global `Limits.client_rx`
installed by wrapping the raw stream *before* the handshake — before the
endpoint (hence mesh, hence tier) is knowable. A tier-conditional trickle
needs a post-handshake, per-connection limit chosen by the access hook
(e.g. an `Access::AllowLimited { rx }` variant) — a materially larger
upstream change touching the accept path. Recorded as the CGNAT-mitigation
option (§3), not the plan of record.

**Named upstream iroh-relay asks** (each independently useful; outcomes are
inputs to phase-8, not gates on it): (1) per-connection byte counters →
A′; (2) a public typed server→client `Status` on disconnect (the wire
protocol's `Status::Unknown(u8)` forward-compat means a new discriminant is
a non-breaking append; today a gate-kill is a reasonless clean close and the
typed reason only arrives on the reconnect's `Deny`); (3) per-connection
rate limits → B.

## 5. Voucher presentation and hosted multi-tenancy

`future/0043` §5 fixed the voucher (`{root_pub_hash, tier, expiry}`, signed
by the entitlement service, validated offline against a pinned issuer key);
what it left open is how a voucher reaches a relay serving *many* meshes,
and how that relay holds many memberships. Recommended shape:

- **Connect-time Bearer voucher, seat-presented.** iroh-relay 1.0.1 already
  carries an auth token end-to-end (appendix, finding e): the seat attaches
  the voucher (~150 bytes base64url — comfortably a header value) via the
  client relay config, and the gate reads it in `on_connect` from
  `ClientRequest::auth_token()`. Refresh needs no rebind: the endpoint's
  runtime `insert_relay` has replace semantics and rides the supervisor's
  existing `RelayOp::Insert` reconcile plumbing. Rejected alternatives,
  recorded: out-of-band voucher push to relays (makes the relay stateful and
  needs a registration channel — against the restart story below); bundling
  the voucher into the membership snapshot (violates ADR 0019 decision 2,
  reaffirmed by the phase-6 PRD: the voucher never reads — or rides — the
  snapshot).
- **Multi-tenant agora: a per-root slot registry.** Hosted mode generalizes
  agora's single installed slot to `root_pub_hash → MeshSlot { authorized,
  grace_bucket, tier }`, switched on by a `[relay.entitlement]` config
  section carrying the issuer pubkey (absent = today's single-mesh
  self-hosted behavior, unchanged). A slot is created lazily on the first
  valid voucher naming a new root — **the voucher IS the registration**; no
  separate signup channel. The slot's membership arrives through the
  existing byzantion/5.4 Publish ingest (verify-on-ingest,
  install-iff-greater, run per-slot against that slot's root), re-fed by
  seats on reconnect exactly as the coordinator protocol already does after
  a stale restart.
- **Admission = voucher AND membership.** `on_connect` verifies the voucher
  offline, resolves the slot, then requires `endpoint_id ∈` that root's
  verified `AuthorizedSet`. Membership-binding makes voucher theft useless
  to non-members, so vouchers can be treated as non-secret. The
  never-an-open-relay invariant is *recast, not weakened*: hosted-free mode
  deliberately widens admission from "the one configured mesh" to "any
  registered mesh," but no endpoint is ever admitted without a valid voucher
  naming a phone-rooted mesh AND proof of membership in that mesh's verified
  snapshot. Free meshes carry a `tier=free` voucher minted the same way.
- **Restart story (ADR 0020-conformant): the relay persists nothing
  per-mesh.** On restart, reconnecting seats re-present vouchers (slots
  re-create) and re-publish membership (slots re-fill). Cold-start ordering
  nuance: a voucher-valid seat may connect before any member has
  re-published its snapshot — recommend a short bounded **slot-warming
  window** (admit voucher-valid connections while the slot's membership is
  still empty, for one publish interval) rather than a publish-first
  ordering requirement on seats. Open question (§11).
- **Which relays get the voucher:** attach only to Proxenos-operated relay
  URLs (a seat-side domain match with a config default, e.g.
  `*.relay.proxenos.systems`), not to every relay in the ceiling —
  presenting the voucher to an authorized BYO relay would leak the mesh's
  paid status to that operator for no benefit. (Attach-everywhere is the
  simpler fallback; the voucher is non-secret and the leak is small — decide
  at build time.)

## 6. The UI signal: tier is mesh-side knowledge

The operator requirement is that a gated free mesh sees WHY in the phone /
desktop app — never a mystery network failure. The design principle that
makes this cheap: **the seat holds the voucher, so entitlement state is
known mesh-side** — UIs render tier proactively; wire-level failures are
corroboration, not discovery.

- **Supervisor state (RAM-only):** a per-effective-relay `RelayHealth` in
  `SupervisorCore`, fed by (1) the voucher cache (tier, expiry, refresh
  status) and (2) a watcher on iroh's `Endpoint::home_relay_status()`, whose
  `RelayStatus::last_error()` surfaces the typed connect-time
  `ServerDeniedAuth { reason }` (appendix, finding d) — give the gate's deny
  reasons a stable machine-readable prefix (e.g. `entitlement:` vs
  `unauthorized:`) so the seat classifies without new wire types. A
  gate-killed session then reads as: close → immediate reconnect → re-admit
  (budget left) or `Deny { entitlement: … }` → classified `RelayGated`.
- **IPC: no new frame.** Append-only fields on phase-6's tag-98
  `QueryMeshStatus` reply (the relay-status section it already carries):
  per-relay `{gated, gate_reason, tier, tier_expiry}` beside
  `{url, connected}`. Landing mid-phase-6 means coordinating field tags with
  the 6.1 messages; landing after is a pure proto3 append. Nothing changes
  on tag 97.
- **No `MeshEvent` variant, audit kinds stay 51.** `MeshEvent` drains into
  the durable audit chain; entitlement transitions as audit entries would
  durably record subscription posture per tick — against the ADR 0020
  retention-minimization grain and the phase-6 PRD's deliberate
  no-served-traffic-observability posture. RAM status (+ optionally a
  `TapEvent` for tests, the `path_report` precedent) is the whole surface.
- **Desktop (the phase-6 Fleet pane):** relay rows gain a tier badge; a
  gated hosted relay renders, in substance: *"Relay fallback paused — free
  meshes use Proxenos relays for connection setup only. Subscribe on your
  phone, or use your own relay."* Rendered proactively from the voucher;
  `gate_reason` corroborates live.
- **Phone:** renders purchase state from StoreKit locally plus the
  root-binding it holds — *"relay fallback active until <date>"* / *"free —
  peer-to-peer only."* No new ceremony artifact types; display needs no
  network.

## 7. The IAP surface — presented, deliberately open

`future/0043` §5 assumed "the phone app holds BOTH the mesh root and the
StoreKit transaction." The tension, stated plainly: **Proxenos Root is fully
air-gapped today — zero networking, zero StoreKit — and that smallness is
its strongest security property** (recorded in `future/0041` §1 as the
reason one-app-or-two is a real decision). Voucher acquisition needs
StoreKit plus one HTTPS call to the entitlement service. Both options stay
live; **decided with `future/0041`'s packaging question, not here**:

- **A scoped exception in Proxenos Root:** the root↔transaction binding is
  native (the app that owns the SE root does the purchase); the posture cost
  is real and must be bounded explicitly — network egress ONLY to StoreKit
  and the entitlement service, the signing path untouched, the ceremony flow
  still offline.
- **A companion app / the future mesh-client app:** Root stays purely
  air-gapped; purchase + binding live in a second app that learns the root
  fingerprint via Root's existing QR display. Splits the UX and doubles
  distribution, but `future/0041` already leans toward keeping Root separate
  as the reversible direction.

Either way, steady-state voucher *refresh* does not need the phone: the
entitlement service re-checks Apple's subscription status server-side by
`root_pub_hash`, and seats fetch short-expiry vouchers directly — App Store
auto-renew never requires another phone interaction (the 0043 §5 short-expiry
/ refund-window mechanics stand).

## 8. Licensing and zero-knowledge placement

- **The gate mechanism is AGPL, in-workspace, forever** — it lives in the
  relay (`proxenos-agora`), which sits on the zero-knowledge floor
  (cert/discovery/relay) that ADR 0010 rules may never move into `ee/`.
- **The entitlement source is `ee/`/managed**: the validation service, the
  Apple linkage, subscription state — the `future/0039` gate machinery. The
  durable record `root_pub_hash ↔ Apple original_transaction_id` lives at
  the `ee/` service ONLY, never at the relay.
- **The ADR 0012 §2 conceded row, spelled precisely** (0043 §5 pre-flagged
  it): *"root X is paid" — the linkage of a mesh root hash to an Apple
  subscription, held by the entitlement service.* An additive metadata
  concession to record in the inventory when phase-8 opens; the hard
  boundary (no plaintext, no keys, no authoritative bindings, no trust
  decisions) is untouched. The relay itself learns only the voucher's
  `{root_pub_hash, tier, expiry}` — RAM-only, gone at disconnect.
- **ADR 0020 reaffirmed**: grace accounting is RAM-only; served traffic
  stays unaudited; durable per-mesh usage evidence at the relay remains the
  recorded future `ee/`-adjacent trigger, to be weighed against the ZDR
  posture deliberately, never slid into.

## 9. BYO / self-hosted relays are unaffected

A self-hosted agora (no `[relay.entitlement]` section) keeps today's exact
behavior: membership-only admission against its one configured mesh, no
voucher, no grace, no tier — the honest sovereign posture AGPL protects.
Anyone can run their relay on any provider and authorize it into the ceiling
by phone ceremony alone (live-proven at the m55 capstone: a second region
authorized then de-authorized with zero seat config edits). That includes
providers whose *compute* is cheap but whose *egress* is priced like a
hostage exchange — running your relay on Azure/AWS compute credits, or on
Hetzner/OCI for the bandwidth, is your call and your bill; the ceiling
machinery is indifferent.

## 10. Relation to prior records

- `future/0043` §5 — the voucher/entitlement plumbing; this note is its
  product build-out (the free/paid *split*, the gate mechanism, hosted
  multi-tenancy, the UI signal).
- byzantion/phase-8 sketch (`docs/prds/byzantion/README.md`) — the phase
  this feeds; H3c cost model + ADR 0005 as pricing inputs stand.
- ADR 0019 decision 2 — upheld: entitlement never rides the snapshot; the
  voucher is a parallel artifact presented at connect time.
- byzantion/phase-6 + ADR 0021 — tag 98 is the §6 signal's carrier; the
  Fleet pane is its rendering home; coordinate field tags if this lands
  mid-phase.
- `future/0041` — owns the §7 one-app-or-two decision.
- `future/0039` — the `ee/` entitlement-gate machinery §8 plugs into.

## 11. Open questions, and the trigger

Open (each named, none blocking the note):
1. **CGNAT policy** (§3): hard-gate vs trickle — decide at phase-8 with H4
   relay-ratio telemetry and H3c costs in hand.
2. **IAP surface** (§7): scoped exception in Root vs companion app — decide
   with `future/0041`.
3. **Voucher-fetch authentication**: seats fetch vouchers by
   `root_pub_hash` — does an unauthenticated GET leak paid-status to anyone
   holding a root hash, and does that matter (root hashes are semi-public by
   construction)? Cheap mitigations exist (require a member-cert signature
   on the fetch) if it does.
4. **Slot-warming vs publish-first** (§5) — recommend the bounded warming
   window; confirm against the coordinator re-feed timing when building.
5. **Grace parameters** (window, bucket N/burst B) — tunables pending real
   time-to-direct distributions; instrument first.
6. **Upstream PR outcomes** — counters (→ A′), typed disconnect status,
   per-connection limits (→ B); inputs, not gates.

**Trigger for promotion to an ADR: the byzantion/phase-8 kickoff, or the
first hosted-relay deployment with billing enabled — whichever comes
first.** The pattern is 0043 → ADR 0020: this note feeds the decision
record; it is not one.

## Appendix — iroh-relay 1.0.1 embedder API findings (verified 2026-07-10)

Registry sources: `iroh-relay-1.0.1` / `iroh-1.0.1` (crates.io, unpatched —
the workspace pins `iroh = "1"` / `iroh-relay = "1"`, Cargo.lock resolves
both to 1.0.1).

| # | Question | Finding |
|---|---|---|
| a | What does `ClientRequest` expose? | `endpoint_id()` (handshake-proven), `connection_id()` (same value the access hooks receive), `protocol_version()`, `uri()`, `query_pairs()`, `headers()`, and **`auth_token()`** (first `Authorization: Bearer`, falling back to `?token=`) — `iroh-relay-1.0.1/src/server.rs:189-277`. |
| b | Per-connection traffic counters / throttle hooks? | **None for embedders.** `Metrics` is process-global aggregate counters; `Limits.client_rx` is one static rate limit wrapped around the raw stream **pre-handshake** (before tier is knowable); the `AccessControl` trait sees only `on_connect`/`on_disconnect`; per-client queues are private. |
| c | `Clients::disconnect` semantics? | `(EndpointId, Option<ConnectionId>)` — `Some` targets one connection, `None` all for that endpoint; cancellation-token shutdown, pending frames flushed, then unregister. Graceful but **reasonless** (`src/server/clients.rs:172-197`). |
| d | Typed reason to the client? | **Connect-time yes**: `Access::Deny { reason }` → handshake `ServerDeniesAuth { reason }` → seat-visible via `Endpoint::home_relay_status()` / `RelayStatus::last_error()` (`iroh-1.0.1/src/endpoint.rs:1384,1915`). **Mid-session no**: the server→client `Status` frame exists on the wire (with an `Unknown(u8)` forward-compat arm) but its send path is `pub(super)` — unreachable from an embedder; a gate-kill is a clean close and the typed reason arrives on the reconnect's `Deny`. |
| e | Auth-token carriage, client side? | **End-to-end**: `client::ClientBuilder::auth_token()`; endpoint-side `RelayConfig::with_auth_token` / `RelayMap::with_auth_token`, consumed by the relay actor, with a live upstream test; runtime `Endpoint::insert_relay(url, config)` has **replace semantics** (+ `remove_relay`) — voucher attach/refresh without rebinding, riding proxenos-mesh's existing `RelayOp` reconcile. |

Consequences, restated: variant A (time-shaped) builds on (a)+(c) today;
A′ (byte-shaped) waits on the (b) counters ask; B (trickle) waits on a
per-connection limit hook; the §6 deny-reason UX builds on (d); the §5
voucher presentation builds on (e).
