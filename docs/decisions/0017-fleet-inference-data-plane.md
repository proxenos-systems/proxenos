# ADR 0017 — The fleet inference data plane (`proxenos/inference/1`)

> **Status:** Accepted
> **Date:** 2026-07-07
> **Ratified:** 2026-07-07 — with the byzantion/phase-4 PRD
> ([`phase-4-fleet-aware-routing.md`](../prds/byzantion/phase-4-fleet-aware-routing.md)
> — the milestone specs implement this ADR; the PRD's contract section is
> the normative inventory).
> **References:** [ADR 0012](0012-zero-knowledge-boundary.md) §5 (the
> commitment this realizes; the data-inventory pattern),
> [ADR 0015](0015-mesh-transport-iroh.md) (transport; symmetric admission),
> [`future/0033`](../future/0033-federation-routing-capability-performance.md)
> (the federation data-plane design this consumes),
> [`future/0022`](../future/0022-cross-host-capability-token.md) (the
> envelope primitive, discharged byzantion/3.1–3.2),
> [ADR 0018](0018-cross-node-model-namespace.md) (the namespace decided
> beside this), Amendment 03 ("remote pool descriptors replicated from
> peers").
>
> **Note (2026-11-26):** the fleet operations this ADR calls the a2a control
> ALPN (`proxenos/a2a/1`, four mentions in the body) moved to
> `proxenos/stoa/1` at release-readiness t13/104, with their frames, envelope
> and gates unchanged; read "a2a" in this ADR as that channel. The inference
> data plane it decides is unchanged.

## Context

ADR 0012 §5 commits to "backends localhost-only, reached *through* the
encrypted mesh" — cross-host access is daemon-to-daemon over the mesh,
proxying to a localhost backend. byzantion/phase-3 built the authority
primitive (the signed capability envelope; the five-clause serving gate on
`proxenos/a2a/1`; `Requestor::FleetPeer`), but the mesh moves no product
bytes: `proxenos/inference/1` has been a RESERVED ALPN since byzantion/1.3.
Consuming a reserved ALPN is a one-way door (the string is wire-visible
forever), and `future/0033` pressure-tested the data-plane design this
binding must realize. This ADR records the consumption and the posture; the
byzantion/phase-4 PRD carries the executable milestone specs.

## Decision

1. **`proxenos/inference/1` is BOUND as the fleet inference data plane** —
   a separate data-plane ALPN, never a new op on the a2a control ALPN (the
   recorded control-vs-data-plane precedent: the macOS vsock 52000/52001/
   52002 split, where each data-plane port is a documented design
   decision). Offered IFF the seat's `serve_inference` opt-in is configured
   — fail-closed, the a2a-handler precedent. Stream/frame semantics
   (chunked-symmetric length-prefixed frames with progress heartbeats) are
   a two-way door behind the ALPN version; frame tags and refusal reasons
   are append-only from birth.
2. **Every stream is envelope-gated at start and sweep-governed for
   life.** Stream START presents a `MeshInference`-wrapped envelope
   (the new grant kind, model-pattern-attenuable) verified under the
   standing five-clause contract at a short per-op TTL; stream LIFE is
   governed by the membership epoch sweep — inference connections register
   in the supervisor registry both directions, so a revoked peer's
   in-flight generation dies mid-stream. The envelope authorizes starting;
   the sweep governs living.
3. **Pool visibility is peer-to-peer, never coordinator-mediated.** Pool
   descriptors replicate directly between peers over the a2a control ALPN
   (Amendment 03's "replicated from peers"); nothing pool- or model-shaped
   enters the coordinator or the advisory directory — the directory gains
   exactly one service flag string (`inference`). The coordinator's ADR-0012
   data inventory is unchanged by this plane.
4. **`endpoint_url` never crosses a node boundary** (the standing pool
   invariant, now exercised): the only cross-node projection is
   `CrossNodeBackendView`, and remote inference routes through the owning
   daemon — the requester dials a *peer*, never a backend URL.
5. **Hosted pools are never offered cross-node** (this era): serving a
   hosted pool to a peer spends the serving seat's provider credential on
   the peer's behalf — a credential-spend policy with no design behind it.
   Fail-closed on both sides (projection excludes; ingest rejects).
   Revisit trigger: a real remote-hosted need + a spend-policy design.
6. **The trust concession, stated:** the serving seat sees the prompt
   content it serves (RAM-only, request-scoped, forwarded to its own
   localhost backend) — trust-domain-internal by construction in the
   single-owner phone-signed fleet; the org/least-privilege tier is the
   recorded `ee/`-era refinement. No credential crosses (the serving seat
   attaches its OWN backend credential under the appended
   `credential.resolved` consumer `mesh_dispatch`); the requester's client
   is never visible to the serving seat.

## Consequences

- The ALPN string, frame tags, refusal reasons, the `MeshInference` grant
  discriminant (proto tag 18), and the directory flag string are permanent
  wire/registry surface (all append-only).
- The endpoint crate grows a public serve-core seam so the mesh handler and
  the axum handlers share one dispatch body — a behavior-preserving
  refactor gated by the existing endpoint suites.
- The standing endpoint invariants extend verbatim to the mesh hop: one
  model rewrite total (on the serving seat), ingress header strip re-run at
  the mesh ingress, before-first-byte-only failover (before the response
  header frame), no mid-stream retry ever.
- Revisit triggers: cross-node hosted serving (item 5); a detached-envelope
  consumer (the mint-per-call posture, phase-4 ledger entry 8); any change
  that would touch the cert/snapshot/envelope wire formats is an ADR event
  (`future/0042` rides it).
