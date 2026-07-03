# PRD: byzantion/phase-1 — Mesh transport (iroh substrate, relay, cert freeze, daemon presence)

> **Status:** OPEN (opened 2026-07-01, on the iroh graduation — ADR 0015 Accepted,
> PR #47 merge `c478e84`). The substrate this phase builds on is already in-tree:
> the `MeshTransport` seam + H1 `AdmissionHook` in `crates/proxenos-ipc` (behind the
> OFF-by-default `mesh` cargo feature) and the DeviceCert/`AuthorizedSet` in
> `crates/proxenos-mesh-cert`, with the spike retained at `spikes/iroh-mesh/` as the
> recorded-evidence vehicle.
> **Read first (verify against the tree — don't trust this PRD's summaries):**
> [ADR 0015](../../decisions/0015-mesh-transport-iroh.md) — its Consequences section
> is the ledger this milestone set is seeded from (the promoted ENTRY gate, the
> format-freeze checklist — five items there, extended to SEVEN by
> [ADR 0016](../../decisions/0016-cert-format-multi-authority-reservations.md) —
> the honest-costs bullets, the deferred items);
> the spike plan + evidence (`docs/spikes/iroh-mesh-transport.md`,
> `spikes/iroh-mesh/results/`); `crates/proxenos-mesh-cert/README.md` + `src/lib.rs`;
> `crates/proxenos-ipc/src/transport.rs`; `invariants.md` "Mesh coordinator & device
> identity"; ADRs [0010](../../decisions/0010-coordinator-open-closed.md) /
> [0011](../../decisions/0011-device-cert-format-and-trust-chain.md) /
> [0012](../../decisions/0012-zero-knowledge-boundary.md) /
> [0014](../../decisions/0014-trust-posture-and-recovery-reservation.md);
> `future/0022` (the capability envelope this phase does NOT build) and
> `future/0033` (the v2 data-plane note 0015 rewrote onto iroh).
> **Entry gate (inherited, front-loaded, discharged first):** the self-hosted
> **`RelayMode::Custom` relay round-trip** (M1.1). The spike demonstrated NO relay
> traversal (H3a ran `RelayMode::Disabled`; H3b proved only that the n0 preset
> binds), and the n0 hosted relay is architecturally prohibited for production — so
> the guaranteed-connectivity path behind hostile NATs is unproven until this gate
> passes. Promoted by ADR 0015 from the H3c cost item; the phase-9→10 inherited-gate
> pattern.
> **M1.1 status: DISCHARGED 2026-07-03** (Stage A LAN de-risk committed `06d7914`;
> Stage B recorded `results/M1.1.jsonl` latest entry — **PASS 18/18, zero
> deferrals**). See the M1.1 milestone section below for the honest
> proven-vs-deferred close text.
> **Sequencing:** M1.1 (entry gate) → M1.2 (format freeze) → M1.3 (daemon layer) as
> the serialized trunk — M1.2's snapshot epoch is M1.3's teardown trigger, so the
> order is load-bearing. M1.4 (fleet) and M1.5 (iOS) are hardware-gated, discrete,
> end-of-phase (the repo's platform-milestone convention), and depend on the trunk
> but not on each other.
> **Version:** NO bump during the phase (bump-at-close only). Close version:
> **`0.13.0`** — RESOLVED (owner call, 2026-07-02): the 0.x minor is a pure
> progress ledger across phase *tracks*, Byzantion phases included; the CLAUDE.md
> versioning text carries the clause.

## Phase summary

ADR 0015 adopted iroh (QUIC/TLS 1.3, dial-by-`EndpointId`) as the mesh transport
substrate and graduated the spike's durable artifacts: the trait seam, the admission
gate, and the `mesh_ip`-free phone-rooted DeviceCert. What graduated is a *substrate*,
not a working mesh: no relay traversal has ever been demonstrated, two of the five
format-freeze checklist items are undecided/unenforced, and the daemon owns two
responsibilities the seam deliberately does not — tearing down live connections on
revocation (H9's daemon half) and presence/keepalive (H8's finding: iroh does no
liveness detection).

This phase turns the substrate into a proven transport layer: discharge the relay
entry gate on self-hosted infrastructure, complete and freeze the cert format, build
the daemon-side connection supervisor, and then discharge the deferred
hardware-gated evidence (fleet NAT numbers, iOS Secure-Enclave root). It ends where
the coordinator begins: membership distribution, discovery, and cross-node
attribution are byzantion/phase-2+.

## Goals

1. **Discharge the entry gate**: a self-hosted, access-controlled `iroh-relay`
   carrying a real proxd-frame round-trip under `RelayMode::Custom`, with a
   zero-n0 pcap — recorded evidence, same JSONL discipline as the spike.
2. **Freeze the cert format**: all five ADR 0015 checklist items decided and (where
   code-bearing) enforced — the two landed-open items are the cert-hash-revocation
   decision and the snapshot-scoped epoch; symmetric admission moves from
   documented to structurally enforced.
3. **Build the daemon layer the seam doesn't own**: a proxd mesh-connection
   supervisor (behind the `mesh` feature) owning revoked-live-connection teardown
   and presence/keepalive above iroh.
4. **Discharge the deferred hardware evidence**: fleet H2/H4-measured/H3b-NAT and
   iOS H6, as discrete end-of-phase milestones with honest proven-vs-deferred close
   text.

## Non-goals

- **The coordinator** (membership/discovery distribution service, ADR 0010/0014) —
  byzantion/phase-2. M1.2's snapshot format is designed *for* the coordinator, but the
  serving/distribution side is out; this phase's AuthorizedSet updates arrive by
  the spike's mechanism (a signed local snapshot), not a network service.
- **`Requestor::FleetPeer` / the cross-host capability envelope** (`future/0022`) —
  mesh *ingress* into the dispatch/attribution path is the coordinator-era work.
  This phase's daemon layer manages connections; it does not route RPCs over them.
- **Routing over the mesh** (byzantion/phase-4), the fleet UI (phase-5), billing
  (phase-6), `ee/` (a later mesh phase per ADR 0010).
- **A TUN adapter / IP-interface presentation** — foreclosed deliberately by
  removing `mesh_ip` (ADR 0015 honest-costs c).
- **PQC** — `format_version` is the sole migration hook; a P-256+PQC hybrid is a
  future version (ADR 0011/0015). H7 stays informational.

## Background

The graduated substrate (read the code; summaries here are orientation only):

- `crates/proxenos-mesh-cert` — pure trust logic, iroh-free, always built:
  `CertPayload` (type-tagged `transport_key_kind` = Ed25519-iroh, `not_before_unix`,
  the three-keys rule enforced at `mint`/`verify`), `DeviceCert`, `RevocationList`
  (device-UUID-scoped, monotonic `seq`), `AuthorizedSet::from_state` (validates
  certs against the root + revocation into a membership set).
- `crates/proxenos-ipc/src/transport.rs` (behind `mesh`) — the
  `MeshTransport`/`MeshConn`/`MeshStream` seam, `IrohTransport`/`IrohConn`, and the
  H1 `AdmissionHook`: iroh's `after_handshake` refuses a peer whose `EndpointId` is
  not in the shared `Arc<RwLock<AuthorizedSet>>`, before any application data.
  `Connection::from_iroh_stream` bridges an iroh bi-stream into the existing framed
  IPC (`H5`).
- The spike (`spikes/iroh-mesh/`) — the recorded evidence + the runnable probe
  harness. `src/bin/relay_deploy.rs` is a **stub** that prints the
  N0-defaults-disabled endpoint-config shape (`presets::Empty`,
  `RelayMode::Custom`, explicit crypto provider). **The
  `scripts/hetzner-cloud-init.sh` + `relay-config.toml.tmpl` named in the spike
  doc's build-order were never authored** — M1.1 authors them; the honest starting
  point is the stub plus the H3a local-relay flow.
- iroh 1.0.1 API facts already paid for (carried in the graduation commit body +
  memory): `Incoming` is IntoFuture (box it); `EndpointHooks: Debug`; dropping a
  `SendStream` sends RESET (finish explicitly); serial accept is a HOL-DoS
  (bounded `FuturesUnordered` in `IrohTransport::accept`).

## Architecture

No new architectural decisions are expected in this phase — it executes ADR 0015's
ledger. The shape:

```
            phone-rooted P-256 MeshRoot (unchanged, ADR 0011)
                          │ signs
            DeviceCert{ endpoint_id, transport_key_kind, not_before/after,
                        role, chain_depth, allowed_routes, capability_pubkey }
                          │ validated into
            AuthorizedSet ◄─── snapshot{ epoch, certs, revocation }   (M1.2)
                          │ shared Arc<RwLock<_>>
      ┌───────────────────┼─────────────────────┐
      │ AdmissionHook (after_handshake, BOTH     │
      │ directions — symmetric, M1.2)            │
      │                                          │
   IrohTransport ──dial/accept──► IrohConn ──► Connection::from_iroh_stream
      │                              ▲
      │ RelayMode::Custom            │ supervised by
      ▼                              │
   self-hosted iroh-relay (M1.1)   proxd mesh supervisor (M1.3):
   access-controlled, never open   revocation teardown + presence/keepalive
```

## Implementation plan (milestones — the executor refines each into a step plan)

**M1.1 — the ENTRY GATE: self-hosted Custom-relay round-trip (first; discharge the
inherited debt).** Deploy `iroh-relay` on a real internet box (Hetzner, per the
spike's H3c plan). Peers on the `presets::Empty` endpoint config (no n0 relay, no
n0 DNS), `RelayMode::Custom` pointed at the box. Wire **iroh-relay's access-control
surface** (`on_connect`/`on_disconnect` + proactive per-`ConnectionId` disconnect on
revocation — the relay-side complement of H9's daemon-side teardown; **never an
open relay**). Authors the deploy artifacts the spike doc promised but never
authored: the cloud-init script + relay config template (+ TLS/domain setup),
starting from the `relay_deploy.rs` stub. Falsifiable pass criteria (recorded as
JSONL in `spikes/iroh-mesh/results/`, the established runtime-computed-pass
discipline):
- a proxd-frame round-trip completes between two peers with the direct path
  blocked (relay-forced), `RelayMode::Custom` only;
- pcap over the full run shows **zero packets to any n0 endpoint**
  (`relay.iroh.network` / `*.iroh.link` / n0 DNS);
- an endpoint *not* in the `AuthorizedSet` is refused at the relay; a revoked
  endpoint's relay connection is proactively disconnected;
- H3c recorded as an output of the same box: relay CPU/mem/egress under synthetic
  load → the cost/latency one-box model.
Verify the iroh-relay access-control API against current docs at milestone start —
don't assert it from memory (the spike's first-hour-verify lesson). If the gate
FAILS (no access-controlled self-hosted relay path exists), stop: that reopens
ADR 0015's relay posture at the ADR level before any further mesh work.

> **M1.1 DISCHARGED 2026-07-03.** All four pass criteria recorded green in one run
> (`results/M1.1.jsonl` latest entry: **PASS, 18/18 evaluated, zero deferrals**;
> the same run discharged the spike's deferred H3a pcap criterion).
> **What's proven:** a real `ClientFrame`/`ServerFrame` round-trip on the GRADUATED
> seam (`IrohTransport::bind`, `RelayMode::Custom` only) across the real internet —
> relay `relay.proxenos.systems` (since renamed `fsn1.relay.proxenos.systems` —
> region-qualified relay names; Hetzner fsn1, embedded iroh-relay 1.0.1 behind
> `MeshAccessControl`, Let's Encrypt TLS-ALPN-01), echo peer on a Hetzner hel1 box
> behind a **dual-stack** all-UDP-except-DNS firewall (direct QUIC physically
> impossible), dialers on US home NAT; selected path = relay, 0 open IP paths;
> stranger refused at the relay; mid-run revocation swap proactively disconnected
> the revoked peer's live relay connection (`found_live_conn=true`) and its redial
> was refused, with the unrevoked peer unaffected; the negative control (relay
> stopped → traffic stops) held; the Mac-side pcap over the full run shows zero n0
> tokens (name-based scan, 446k-line non-vacuous capture). H3c recorded from the
> same relay: DC-driven 32-stream load → 10.6 MB/s aggregate echo payload at relay
> max 44% CPU / 19.6 MB RSS / 1.13 GB egress (per-client-pair websocket is the
> serialization point; a Mac-driven run recorded the home-uplink-capped 2.09 MB/s
> datapoint honestly).
> **Findings worth carrying:** (1) the committed `block-udp` was IPv4-only — on
> dual-stack boxes the direct path escaped over IPv6 (caught by arithmetic:
> 279 MB/s at 1% relay CPU is physically impossible through the relay); the script
> now blocks v4+v6 and the forcing claim depends on it. (2) sslip.io was dropped
> for the relay name: it is not on the Public Suffix List, so all users share one
> Let's Encrypt rate-limit bucket (exhausted as recently as 2026-02) — a real
> subdomain is the reliable posture for standing infra.
> **What's NOT proven here:** daemon-side revoked-connection teardown (the echo
> peer deliberately kept the pre-revocation set — M1.3's job), NAT hole-punch /
> direct-path ratios (M1.4 fleet), and any load beyond the one-box synthetic model.
> **Standing infra:** the fsn1 relay box stays up for M1.3/M1.4 (~€4/mo,
> membership restored to the un-revoked snapshot post-run).

**M1.2 — cert-format freeze completion.** Checklist items ①–③ landed at
graduation (type-tagged slot, device-scoped revocation, `not_before`). ADR 0016
(Accepted 2026-07-03, during M1.1) extended the checklist to **seven** items —
⑥ the closed-enum key-provenance field (v1 writes `se`|`strongbox`,
`dev_software` dev/test-only; verifiers reject unknown, fail closed) and ⑦
issuer-chain structure (v1 writes depth-1 self-rooted; verifiers walk the
chain) — and tightened ⑤ to authority-scoped epochs. This milestone closes the
rest and declares the freeze:
- **Decide cert-hash-scoped revocation** (the recorded open item on ②):
  device-scoped revocation is authoritative; the question is whether a
  cert-hash-scoped entry is *added* for single-cert rotation hygiene. Decision
  recorded in `proxenos-mesh-cert` + invariants.md, whichever way it goes.
- **⑤ Snapshot-scoped epoch, authority-scoped (ADR 0016):** one monotonic epoch
  over {certs, revocation} delivered atomically (0014's reserved counter lands at
  snapshot scope, not revocation scope), so provisioning is never hostage to
  revocation-list delivery — keyed by issuing authority, not globally (v1 has
  exactly one authority per mesh, so behavior is unchanged). Reshapes
  `AuthorizedSet::from_state`'s input into a signed snapshot; rollback resistance
  moves from `RevocationList.seq` to the snapshot epoch.
- **④ Symmetric admission, enforced:** every production endpoint installs the
  `AdmissionHook` — iroh runs `after_handshake` on outgoing connections too, and a
  revoked-but-live peer must not keep receiving frames from healthy dialers off a
  stale `name→EndpointId` map. Move from "documented" to structural: the only
  constructor path to a mesh-enabled `IrohTransport` takes the hook (or a
  `compile_fail`/unit guard proving a hookless endpoint can't be built).
- **⑥ Key-provenance field + ⑦ issuer-chain structure (ADR 0016):** the
  closed-enum provenance tag (v1 writes `se`|`strongbox`; reject-unknown, fail
  closed) and the issuer reference + chain walk (v1 writes depth-1 self-rooted;
  the walk is exercised trivially at depth 1) land in `proxenos-mesh-cert`.
After M1.2 the format is **FROZEN** — all seven items decided (ADR 0015's five,
extended and tightened by ADR 0016); fielded certs may exist from this point
(H6 depends on byte-identical stability).

**M1.3 — daemon layer: revoked-live-connection teardown + presence/keepalive.**
The two halves the seam deliberately does not own, built as a proxd-side mesh
connection supervisor behind the `mesh` feature:
- **Teardown (H9's daemon half):** on snapshot-epoch advance, connections whose
  peer left the `AuthorizedSet` are closed by the daemon — admission gates new
  connections; the supervisor kills existing ones. Both directions (we-dialed and
  they-dialed).
- **Presence/keepalive (H8):** iroh does no liveness detection — a graceful close
  is fast and informative, an abrupt endpoint loss is not surfaced. The supervisor
  owns an application-level keepalive and a presence state machine
  (up/degraded/gone with observation-based reasons — the `TerminationReason`
  idiom), surfacing `PathMetrics` (direct vs relay, RTT) as advisory liveness in
  the pool-registry sense (advisory, never ground truth).
Scoped hard: the supervisor manages connections. It does NOT feed dispatch, mint
sessions, or attribute requests (`future/0022` / coordinator-era). Audit: reuse the
existing kind set if possible; if mesh lifecycle needs new kinds, they follow the
append-only registration discipline and rev the registered-kind count deliberately.

**M1.4 — fleet validation (hardware-gated, discrete).** H2: 5-node fleet
convergence, hole-punch success, direct-connection ratio across real NAT /
cellular / CGNAT (target ratio set at milestone start, per-pair). H4-measured:
real metadata/latency numbers under NAT/relay, reconciled against the
zero-knowledge framing (the go-with-mitigations posture: coordinator-mediated
private discovery by default — verify the defaults actually configured). H3b:
real-NAT relay-fallback numbers. Honest close text: what's proven on which
hardware, per the repo convention.

**M1.5 — iOS Secure-Enclave root (hardware-gated, discrete).** H6: the `mesh-root`
iOS variant signs the **byte-identical** DeviceCert with a real Secure-Enclave
P-256 key; admission behaves identically to the software-key path. Gated on M1.2
(the frozen format is what must be byte-identical). This is the phone-root story
becoming real hardware for the first time.

## Normative invariants (what reviewers must protect)

The full text lives in `invariants.md` "Mesh coordinator & device identity"; the
load-bearing ones for this phase:

- The mesh address IS the Ed25519 iroh `EndpointId`; a binding is authoritative
  ONLY via the phone-rooted chain signature. The coordinator may publish a
  `name→EndpointId` map but never signs the binding.
- Admission = the `after_handshake` membership gate, enforced **symmetrically**
  (dial-side too). Presence is proxd's, not iroh's.
- Relays are self-hosted + access-controlled; **n0 is never a production path**.
- Three keys, kept distinct (P-256 enclave root · Ed25519 iroh transport ·
  `future/0022` capability); unknown `transport_key_kind`/`format_version` is
  rejected, never silently ignored.
- No plaintext mode; backends localhost-only, reached through the encrypted mesh.
- `mesh` stays an OFF-by-default feature until a phase decides otherwise; the
  default `--workspace` gate must not grow an iroh dependency.
- Append-only rules (audit kinds, IPC tags, migrations) apply to any daemon-side
  additions in M1.3, as everywhere.

## Testing strategy

- Hermetic: `proxenos-mesh-cert` unit tests grow with M1.2 (snapshot epoch,
  freeze-decision guards); the mesh-feature admission/transport tests run in CI
  (`cargo nextest run -p proxenos-ipc --features mesh`, already wired). M1.3's
  supervisor gets in-process iroh endpoint-pair tests (the H1 test's localhost
  pattern) for teardown-on-epoch-advance and keepalive timeout.
- Live/recorded: M1.1 and M1.4/M1.5 are operator-recorded evidence (JSONL in
  `spikes/iroh-mesh/results/`, runtime-computed pass, deferred-never-masks-pass) —
  the spike's evidence discipline continues as the phase's live-proof vehicle.
- The gate: `scripts/gate.sh` green on every commit; the mesh feature is
  additionally exercised by the CI step above.

## Acceptance criteria

1. **[entry gate]** The self-hosted Custom-relay round-trip is recorded green:
   relay-forced proxd-frame round-trip, zero-n0 pcap, relay-side access control
   (unauthorized refused; revoked disconnected), H3c cost model captured.
2. The cert format is **frozen**: all seven checklist items decided (ADR 0015's
   five + ADR 0016's provenance/issuer-chain, ⑤ authority-scoped); cert-hash
   revocation decision recorded; snapshot-scoped epoch implemented; symmetric
   admission structurally enforced. invariants.md + ADRs 0015/0016 annotated to
   match.
3. proxd owns the H8/H9 daemon halves: revocation tears down live connections
   (both directions, epoch-driven); presence/keepalive produces observation-based
   liveness. Proven by hermetic tests + at least one recorded live run.
4. Fleet numbers recorded (H2 direct-ratio vs target, H4-measured vs the
   sovereignty claim, H3b real-NAT) — or honestly named-deferred with the next
   phase's gate carrying them.
5. iOS Secure-Enclave-signed byte-identical cert admits (H6) — same honest-deferral
   rule.
6. The gate stays green throughout; no version bump before close; close bumps to
   **`0.13.0`** (the cross-track progress-ledger convention, resolved 2026-07-02).

## Risks and open questions

- **Close-version convention** — RESOLVED (owner call, 2026-07-02): the phase
  closes at `0.13.0`; the 0.x minor is a cross-track phase-close ledger (the
  "v1.0 phase number" reading of the minor digit is retired; CLAUDE.md updated).
- **iroh-relay's access-control API surface** — verified against docs at M1.1
  start, not asserted from memory. If the surface can't do proactive
  per-`ConnectionId` disconnect, the relay-side revocation complement needs a
  different mechanism (or the ADR's relay posture reopens).
- **Relay ops ownership**: domain, TLS cert, monitoring for the Hetzner box —
  small but real standing infrastructure; the H3c cost model is the input to the
  Byzantion pricing story (ADR 0005's precondition). Naming decision (2026-07-03):
  relay hostnames are **region-qualified** (`fsn1.relay.proxenos.systems` — the
  pattern scales to more relays without renames), and relay names reach clients as
  **configuration** (the app/daemon ship them in config, never compiled in), so the
  set stays operator-flexible.
- **Presence↔pool-registry integration depth** in M1.3: advisory-liveness
  surfacing is in; anything that makes routing decisions off mesh presence is
  phase-4 territory. Keep the line.
- **Fleet direct-ratio target** (M1.4): set empirically at milestone start;
  CGNAT/cellular may force relay-heavy ratios — that's a finding to record, not a
  failure to hide.

## What this phase does NOT cover

The coordinator service (byzantion/phase-2 — membership/discovery distribution,
ADR 0010/0014, where `ee/` eventually enters); cross-machine identity/attribution
(`future/0022`, byzantion/phase-3); fleet-aware routing (byzantion/phase-4); the fleet UI
(byzantion/phase-5); billing (byzantion/phase-6); TUN/IP presentation; PQC beyond the
`format_version` hook; any change to the v1.0 single-machine surfaces.
