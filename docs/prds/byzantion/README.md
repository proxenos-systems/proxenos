# Byzantion — mesh phase plan (the second product generation)

> **Status:** Active — phase-1 CLOSED (2026-07-04, `0.13.0`); phase-2 CLOSED
> (2026-07-06, `0.14.0`); phase-3 CLOSED (2026-07-07, `0.15.0`); phases 4–6
> are sketches.
> **Related:** [decisions/0005-defer-mesh-to-v2.md](../../decisions/0005-defer-mesh-to-v2.md),
> [decisions/0010-coordinator-open-closed.md](../../decisions/0010-coordinator-open-closed.md),
> [decisions/0011-device-cert-format-and-trust-chain.md](../../decisions/0011-device-cert-format-and-trust-chain.md),
> [decisions/0012-zero-knowledge-boundary.md](../../decisions/0012-zero-knowledge-boundary.md),
> [decisions/0014-trust-posture-and-recovery-reservation.md](../../decisions/0014-trust-posture-and-recovery-reservation.md),
> [decisions/0015-mesh-transport-iroh.md](../../decisions/0015-mesh-transport-iroh.md),
> [architecture/amendments/03-fleet-product-v1.md](../../architecture/amendments/03-fleet-product-v1.md)

**Byzantion** (Βυζάντιον — generation Β; poleis codenames per
[`docs/naming.md`](../../naming.md); the generation earlier docs label "v2.0") adds
multi-machine inference distribution over a direct mesh, with paid tiers tied to mesh
infrastructure costs (ADR 0005). The transport decision the v1.0 README's sketch left
open ("WireGuard vs Noise") is **resolved: QUIC/TLS 1.3 via iroh,
dial-by-`EndpointId`** (ADR 0015, Accepted 2026-07-01, with the substrate already
graduated into `crates/`).

Roadmap↔SemVer: Byzantion ships as `2.0.0`, after `1.0.0`/`1.1.0`/`1.2.0` in SemVer
order — but the *work* proceeds pre-1.0 deliberately (mesh groundwork parallelizes the
v1.x extension phases; the phase-11 precedent). Pre-1.0, a phase close bumps the next
`0.x` minor — a monotonic marker, not a phase index
([`docs/versioning.md`](../../versioning.md)).

## Phase plan

Phase-1 is the serialized trunk (the transport one-way doors); phases 2–4 build on it
in order; 5 and 6 ride the product layer. Detailed PRDs land per-phase as each opens.

### byzantion/phase-1 — Mesh transport — **CLOSED 2026-07-04, `0.13.0`** ([PRD](phase-1-mesh-transport.md))

The iroh substrate made a proven transport layer: the self-hosted Custom-relay
round-trip (the promoted **ENTRY gate** — no relay traversal was demonstrated in the
spike), cert-format-freeze completion (cert-hash revocation decision, snapshot-scoped
epoch, symmetric admission enforced), the daemon-side connection supervisor
(revoked-live-connection teardown + presence/keepalive — the H8/H9 halves the seam
doesn't own), then the hardware-gated evidence (fleet H2/H4-measured/H3b-NAT; iOS H6
Secure-Enclave root) as discrete end-of-phase milestones.

### byzantion/phase-2 — Fleet coordination — **CLOSED 2026-07-06, `0.14.0`** ([PRD](phase-2-fleet-coordination.md))

The base coordinator **agora** (`proxenos-agora` — ADR 0010's one component:
cert distribution + discovery + relay, the spike relay graduated into the
workspace), membership distribution over the frozen snapshot format via
`proxenos/coord/1` (push-on-change + poll backstop + bidirectional epoch
reconciliation), the advisory NodeAddr directory (per-service capability flags —
the phase-1 forward requirement; no member IPs), a RAM-only Zero-Data-Retention
posture, the first mesh audit kinds (43 → 46), `ee/` scaffolding, and the
Proxenos Root epoch>1 ceremony — closing with the capstone: the M1.5 SE root
signing new epochs distributed by agora and fsn1 graduating to SE + `Production`
permanently. Four milestones; close version `0.14.0`. All seven planning forks
operator-ratified 2026-07-04 (the PRD's resolved-decisions ledger).

### byzantion/phase-3 — Cross-machine identity and audit — **CLOSED 2026-07-07, `0.15.0`** ([PRD](phase-3-cross-machine-identity.md))

`Requestor::FleetPeer` made real: the signed cross-host capability envelope
(`future/0022` — a new domain-separated signed artifact under the DeviceCert's
third distinct key slot, golden-vectored from birth), the typed `Requestor`
(`future/0040`'s named trigger fires), and the mesh ingress into dispatch —
`proxenos/a2a/1` bound with the first cross-node operation, an envelope-gated
cross-node audit read wrapping the SAME grant the local gate demands (the
v1.0/8r seat-boundary rule discharged from paper: per-principal auth is the
mesh ingress, never the host listener). The fleet re-keys at epoch 4 (ceremony
request v2 — capability keys required per member); the m34 capstone records the
cross-node call under `Production` + the SE root with FleetPeer attribution on
the serving seat's chain. Audit kinds 46 → 49 at the 3.2 code commit. Four
milestones; close version `0.15.0`. All six planning forks operator-ratified
2026-07-05 (the PRD's resolved-decisions ledger).

### byzantion/phase-4 — Fleet-aware routing (sketch)

The routing engine generalizes off `host = local`: cross-node pool visibility
(`CrossNodeBackendView` — `endpoint_url` never crosses a node boundary), mesh presence
as an advisory routing input, locality scoring made real.

### byzantion/phase-5 — Fleet UI (sketch)

The control-plane app's fleet-management surface. Recorded input: the
relay-selection UX — which authorized regions/providers a fleet enables — is
mutable policy under the phone-signed relay ceiling
([`future/0043`](../../future/0043-authorized-relay-set-and-relay-entitlement.md)).

### byzantion/phase-6 — Billing and subscription (sketch)

Paid tiers tied to the real mesh infrastructure costs (relay egress — phase-1's H3c
cost model is the input; ADR 0005's pricing precondition). Recorded direction:
relay entitlement with zero customer identity — Apple receipt → a signed voucher
bound to the mesh `root_pub_hash`, validated offline relay-side; the gate
mechanism stays AGPL, the entitlement source is `ee/`
([`future/0043`](../../future/0043-authorized-relay-set-and-relay-entitlement.md)).
