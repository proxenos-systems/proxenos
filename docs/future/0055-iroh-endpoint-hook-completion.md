# future/0055 — iroh endpoint-hook completion: dial-side before_connect + path-event telemetry

> **Status:** Open
> **Kind:** deferred-feature
> **Severity:** low
> **Blocking:** Not blocking — `after_handshake` already enforces admission
> symmetrically (dial-side included) and `path_report` flows without migration
> counts. Fix = implement `before_connect` on `AdmissionHook` (same `admits()`
> predicate, refuses non-member dials before any packet, typed
> `MeshError::DialRefused`) + consume `Connection::path_events()` via a
> `MeshConn` seam method into a supervisor-owned per-connection transition
> counter.

## Background

The 2026-07-23 endpoint-hooks review found two unused hook-adjacent iroh APIs
beside the shipped admission gate (`AdmissionHook` in
`crates/proxenos-ipc/src/transport.rs`, installed as a required `bind`
parameter since byzantion/1.2, widened by the `MembershipView` seam at
byzantion/10.2):

- **`EndpointHooks::before_connect`** — a pre-handshake dial gate. Today a
  dial to a non-member burns a full QUIC/TLS handshake before the symmetric
  `after_handshake` check refuses it (dial-side). Implementing
  `before_connect` on the same `MembershipView::admits()` predicate refuses
  locally, before any packet leaves the box: structural coverage of ALL dial
  sites, defense-in-depth, zero policy change.
- **`Connection::path_events()`** — a per-connection path-transition stream.
  `path_report` polls `Connection::paths()` per keepalive tick and hardcodes
  `path_changes: 0` (`transport.rs:588-590`); the byzantion/1.4 close text
  recorded the trigger as "the first in-process consumer". Consuming the
  stream makes the migration signal real.

Scoped at review time as ONE focused commit (both scopes + tests + the
invariants/CLAUDE.md as-built recasts); deferred 2026-07-24 in favor of this
note. The design below was verified first-hand against the pinned iroh
registry source and adversarially red-teamed against the tree. **Line numbers
cite HEAD `2531978` (byzantion/10.3) and will drift — symbols are the stable
reference.**

## Verified upstream facts (iroh 1.0.1, the pinned release — no dep move)

- `EndpointHooks::before_connect(&self, remote_addr: &EndpointAddr, alpn: &[u8])
  -> BeforeConnectOutcome{Accept,Reject}` exists with a default-Accept body
  (`src/endpoint/hooks.rs:79-85`), so adding it to our existing impl is
  additive. `EndpointAddr.id` is a pub field.
- On Reject the dialer's `connect()` fails **before any packet is sent** and
  before iroh's SelfConnect check (`src/endpoint.rs:1105-1112`). The match
  shape is iroh's own test pattern:
  `ConnectError::Connect { source: ConnectWithOptsError::LocallyRejected { .. }, .. }`.
- A SECOND dial-local refusal variant exists: when the dialer's own
  `after_handshake` fires inside the before_connect→handshake TOCTOU window,
  the error is `ConnectError::Connecting { source:
  ConnectingError::LocallyRejected { .. }, .. }`. Map BOTH variants to the
  typed refusal, via one shared `map_connect_err(ConnectError) -> MeshError`
  helper used by both dial sites.
- TLS pins the dialed key (cert SPKI == the `EndpointId` in the SNI —
  `src/tls/verifier.rs`), so `before_connect` (claimed id) and dial-side
  `after_handshake` (TLS-verified id) refuse IDENTICAL outgoing sets — the
  no-policy-change argument is airtight; `after_handshake` stays the
  authoritative recheck on the live view.
- `path_events() -> PathEventStream`: `Stream<Item = PathEvent>`, `'static`
  (movable into a task), ends at conn close; one shared capacity-8 broadcast
  ring per connection, no spawned task, no unbounded buffering;
  `Lagged{missed}` is folded in as an ITEM (the stream never errors or ends on
  lag); an unpolled receiver costs O(1). `PathEvent` is `#[non_exhaustive]`
  (`Opened`/`Closed`/`Selected`/`Lagged`) ⇒ wildcard arm.

## Design — Scope A: `before_connect` on `AdmissionHook`

In `impl EndpointHooks for AdmissionHook` (transport.rs:257-278, currently
after_handshake-only): extract `*remote_addr.id.as_bytes()`, run
`self.view.admits(&id)` synchronously BEFORE the async block
(after_handshake's exact shape — no lock across await; poisoned lock denies),
ALPN unused (admission has never been ALPN-scoped), nothing stored on the hook
(upstream caveat). New `MeshError::DialRefused`; both seam dial sites
(`MeshTransport::dial`, `dial_with_relay`) map through the shared helper.
Docstring updates: `AdmissionHook` (:214-232), `MembershipView::admits`
(:199-202), `MeshError::Dial` (:50-53 — "includes an after_handshake rejection
by the remote" gains the DialRefused counterpart).

Orderings confirmed safe against the tree:

- **Epoch-0 bootstrap:** `empty_authorized_set_denies_all_dials` proves an
  empty-set seat's dials are ALREADY refused dial-side today — no new
  bootstrap constraint. First-snapshot install is file-side before bind.
- **Static `[[mesh.coordinators]]` bootstrap dial** (the one un-pre-filtered
  production dial): a non-member coordinator already fails at handshake; it now
  fails earlier + locally. The client retry loop sleeps a ≥1 s jittered
  `backoff_delay(attempt)` at loop head regardless of failure speed — no hot
  spin; nothing anywhere branches on error variant or latency.
- **agora never dials through its transports** (accept-only; the relay-client
  attachment is not `Endpoint::connect`) — `before_connect` never gates the
  hosted relay half.
- Cosmetic: `before_connect` runs before iroh's SelfConnect check, so a
  dial-to-self while self is absent from the view yields DialRefused instead
  of SelfConnect. No in-tree caller dials self; note in the commit body.

## Design — Scope B: `path_events()` → real `path_changes`

- **Seam** (`MeshConn`, transport.rs): add
  `async fn next_path_transition(&self) -> Option<PathTransition>` with a
  DEFAULT body `std::future::pending().await` ("no path telemetry") — the
  `StubConn` mock (supervisor.rs `mod tests`) compiles unchanged; exactly two
  impls exist. An async method, NOT a `BoxStream`: proxenos-mesh has no
  futures dep and must not gain one. New transport-neutral
  `pub enum PathTransition { Opened{..}, Closed{..}, Selected{..},
  Lagged{missed} }` mapped from iroh's `PathEvent` (wildcard arm); the
  yield→map path must stay synchronous (cancel-safety: Ready propagates in the
  same poll). `IrohConn` holds `tokio::sync::Mutex<PathEventStream>`
  subscribed at construction (4 `IrohConn { conn }` literal sites → one small
  constructor).
- **Watcher** (`keepalive.rs::watcher`, currently `closed().await` only):
  loop-`select!` over the once-created boxed `closed()` future (`&mut`;
  BoxFuture is Unpin) and `next_path_transition()` (branch disabled via a flag
  once it yields None); forward each as a new supervisor
  `Event::PathTransition{key, transition}`; `Event::Closed` exactly as today.
  This honors the module contract (keepalive.rs:12-17): task fns are pure IO
  adapters, ALL counting lives above. Benign known loss window: at close the
  final transitions race `closed()` — never assert exact counts. Update the
  watcher's "the ONE task that turns closed() into Event::Closed" doc.
- **Supervisor**: `SupervisedConn` gains the counter (precedent: the advisory
  `last_rtt` field). **Counting rule:** count EVERY observed `Selected`
  (deterministic, ≤+1 bias) — the initial handshake `Selected` is usually
  emitted BEFORE the subscription exists, so a "Selected-beyond-first" rule is
  race-dependent (0-or-1 for identical physical behavior). If exactness ever
  matters, use iroh's subscribe-then-snapshot idiom: initialize from whether
  `conn.path()` already reports a selected path at `register()`.
  `Lagged`/`Opened`/`Closed` logged, never counted. Debug-log every transition
  as the new append-only registry event `path_transition` (target `mesh`,
  DEBUG — the registry is `crates/proxenos-mesh/src/lib.rs:57-100`; also grow
  the `path_report{…}` field list with `path_changes`, additive field growth
  is explicitly allowed). `emit_path_report` logs the counter beside the
  existing fields; a late `Event::PathTransition` for a removed key drops
  silently (mirror the `with_entry` miss in `emit_path_report`).
  `peer_statuses` folds the counter max **keeping the `ConnKind::Presence`
  filter** — watchers run for ALL ConnKinds (a2a/coord/inference), so an
  unfiltered fold silently widens the surface.
- **REMOVE `PathMetrics.path_changes`** (transport.rs:88-98): the stateless
  snapshot can't honestly fill it; the hardcoded 0 (:588-590) is deleted and
  the counter has ONE owner. `PeerStatus.path_changes` stays and becomes real
  — note it has NO production reader today (`fleet.rs` consumes only
  present/rtt_ms/advertises_inference/device_uuid; only tests read it), and it
  crosses no proto: `MeshPeerProto` (tag 98) and the tag-97 fleet-view
  messages carry no path_changes field. NO proto change with this item; a
  later `uint32 path_changes` append to `MeshPeerProto` stays legal.

## Ripple inventory (adversarially verified complete at HEAD 2531978)

- `PathMetrics` literals: transport.rs:97, :590; supervisor.rs:4137
  (relay-deauth sweep test — easy to miss), :4717, :4940.
- Doc sites: supervisor.rs:455 — the `PeerStatus.path_changes` docstring's
  intra-doc link `[proxenos_ipc::PathMetrics::path_changes]` **breaks `cargo
  doc -D warnings` (a CI hard gate) if the field is removed without it**;
  :1742 and :4644 prose; lib.rs:99 registry line.
- `TapEvent::PathReport` full-equality assert (supervisor.rs:4947-4953) gains
  the field; the `..` matcher at :4838 is unaffected.
- `crates/proxenos-ipc/src/lib.rs:80-84`: the mesh re-export list gains
  `PathTransition`.
- No exhaustive `match` on `MeshError` exists anywhere — adding the variant is
  safe. app/, ee/, spikes/: zero hits for the touched types.

## Tests to write

- **Scope A** (transport.rs test mod, existing live-pair helpers): non-member
  dial ⇒ `MeshError::DialRefused` immediately, with the stranger's raw
  endpoint `accept()` never firing in a short window (zero handshake on the
  wire); a `with_view` variant via a local test `MembershipView` impl
  (proxenos-ipc cannot dep on agora — the one-way edge); **accept-side
  empty-set coverage** — once before_connect lands,
  `empty_authorized_set_denies_all_dials` silently stops exercising the
  accept-side deny-all boot posture (the refusal moves to the dialer), so add
  a raw-stranger-dials-empty-set-server case.
- **Scope B**: pure supervisor counting tests on the deterministic step-method
  surface (Selected counted, Lagged/Opened/Closed not, fold max presence-only;
  rewrite the `peer_statuses_report_…` test to drive `Event::PathTransition`
  through the loop instead of feeding the mock's `PathMetrics`); a live
  two-endpoint test asserting `Event::Closed` still delivered with the stream
  consumed (no exact-count asserts — localhost churn is nondeterministic).

## Constraints (stand at implementation time)

Audit kinds stay at their current count — this is tracing-only telemetry
(`MeshEvent` does NOT grow; served relay traffic stays unobserved, the ADR
0020 ZDR posture holds structurally since agora never runs the seat's
keepalive/supervisor). No new IPC tag, proto field, migration, or dep (iroh
stays 1.0.1; no futures-util spread). `path_report` stays advisory — never a
presence or admission input. The supervisor keeps strong `Arc<dyn MeshConn>`
handles (it owns lifecycle; the upstream weak-handle guidance is for passive
observers). The implementing commit recasts the invariants.md clause-④
symmetric-admission text and the byzantion/1.4 `path_report` sentence to the
as-built shape, plus the CLAUDE.md mesh checklist line and the lib.rs event
registry, in the same commit.

## Trigger

Implement when mesh hardening work next opens, or when a path-stability
routing input (the original byzantion/phase-4 candidate consumer) revives the
counter's downstream use. The design above is execution-ready.
