# ADR 0022 — Hash-anchored context-delta transport as a negotiated `proxenos/inference/1` capability

> **Status:** Draft
> **Date:** 2026-07-14
> **Recommendation:** **ADOPT** — drafted 2026-07-14 on
> `spike/context-delta` against the recorded spike evidence
> (`docs/spikes/context-delta-transport.md`; KEEP called 2026-07-14, the PRD's
> decision date 2026-07-31). Ratification is operator review of the evidence +
> the findings memo; **binding the capability remains trunk byzantion work in a
> future phase** — accepting this ADR adopts the design and graduates the canon
> crate, it does not touch the bound wire. The number (0022) was verified free
> at draft time against origin/main and every live branch; the cross-directory
> `docs/future/0022` filename collision is recorded as acceptable (PRD rider).
> **Amends:** — (none; the capability is additive on append-only registries)
> **References:**
> [ADR 0017](0017-fleet-inference-data-plane.md) (the bound data plane this
> extends; its invariants are untouched downstream of reconstruction),
> [ADR 0018](0018-cross-node-model-namespace.md) (untouched — the spike ran
> single-upstream passthrough, native model IDs verbatim),
> [ADR 0015](0015-mesh-transport-iroh.md) (the spike-vetting template this
> followed), `docs/spikes/context-delta-transport.md` (the PRD + gates),
> [`docs/spikes/context-delta-findings.md`](../spikes/context-delta-findings.md)
> (the evidence→gate map + residuals),
> [`docs/spikes/context-delta-spec-draft.md`](../spikes/context-delta-spec-draft.md)
> (the drafted capability section a binding phase ratifies),
> `docs/future/0046` (relay tiering — the economics this evidence feeds),
> `docs/future/0041` Track B (the phone NE track that consumes the canon crate).

## Context

Every mesh inference request today carries the full transcript verbatim over
`proxenos/inference/1`, so a chat's wire cost grows linearly with its history —
~150–250 KB per turn at 32K tokens of context, 400–800 KB at 100K. The cost
concentrates exactly where the product hurts most: phone→mesh traffic on the
relay-forced path (cellular CGNAT — the cost tail the iroh spike's H3c model
already named). A deterministic reconstructed prefix is simultaneously fewer
relay bytes and a backend prompt-cache hit — one optimization at two layers.

A quarantined spike (`spikes/context-delta/`, its own workspace, the iroh
vetting pattern applied exactly) implemented and measured **hash-anchored
context-delta transport**: the initiator sends a content-addressed anchor for
the transcript prefix the serving node already holds plus only the new suffix;
the node reconstructs, forwards to its backend unchanged, and acks the new
chain head. Full-body stateless remains a valid request forever.

The recorded evidence (all under `spikes/context-delta/results/`, headers
carrying the exact link conditioning, quinn windows, and forced-relay
mechanism; measured on a real EU relay + netem cellular profile between two
real hosts):

- **G1 (canonical stability) — root PASS.** The scripted reference held 48/48
  steady-state anchor hits over a 50-turn conversation (echo-match 1.000); the
  one captured GUI client (Open WebUI's API path) hit 0.992. No per-client
  quirk table exists. The GUI tier (≥2 of ≥3 GUI clients) is the spike's one
  PARTIAL — 1/3 captured — and is dispositioned as a bind-time
  client-qualification gate, not a soundness question (the reference criterion
  is what separates unsound canonicalization from a weird client).
- **G2 (wire savings) — PASS with an order of magnitude to spare.**
  Steady-state wire ratio **0.0067 @32K** (gate ≤0.05), **0.0022 @100K**;
  repeat-attachment worst **0.00059** (gate ≤0.01) — a 1.5 MB re-attached
  image collapses to a 32-byte ref.
- **G3 (fallback correctness) — PASS.** 140/140 mock + 7/7 live fault trials
  across seven scenarios (the PRD's six + a node-restart bonus) converged with
  ZERO divergence under a verify-every-turn oracle.
- **G4 (state budget) — PASS.** Initiator delta state ≤100 bytes per tracked
  message effective; a capped index degrades to fuller/full resend, never to
  error (606 evictions, every turn served).
- **G5 (latency realization) — PASS.** Median TTFT gain **+900 ms @32K**
  (1514→621 ms; gate ≥500) and +2844 ms @100K on the 2 Mbps / 70 ms cellular
  relay profile, cache-symmetric arms. **As-built recast, flagged per the
  as-built-beats-staged rule:** the staged two-sided ±25% prediction band was
  recast ONE-SIDED (gain ≥ prediction − 25%), operator-ratified 2026-07-14 —
  the two-sided band mis-fires when TCP slow-start makes delta OVER-deliver,
  and the check's stated intent was to catch under-realization. The first M5
  RunRecord retains the two-sided FAIL as append-only history.
- **G6 (backend cache interaction, observational).** Backend prefill
  **2203 → 54 ms** on a byte-identical replay (LM Studio KV prefix reuse —
  the recorded Claude-Code-through-proxd motivation, now live).
- **zstd earn-in: none** (0.997x on ~1 KB steady suffixes) — default OFF.

No kill criterion fired. The relay-tax comparison (621 ms relayed vs 329 ms
direct) is recorded as worst-case-ish (EU relay, US-LAN seats).

## Decision (recommended)

1. **Adopt hash-anchored context-delta transport as an ADDITIVE, NEGOTIATED
   capability of the bound `proxenos/inference/1`** — new frame arms + one
   appended field on the append-only registries, advertisement over the
   existing peer-to-peer descriptor replication, per the drafted spec section
   (`context-delta-spec-draft.md`, indicative shapes; measured semantics). A
   future byzantion phase binds it; nothing binds at acceptance. Delta changes
   what rides the wire between seats, never what reaches the backend: the
   serving seat reconstructs the full canonical transcript BEFORE the existing
   dispatch path, and the model rewrite, ingress header strip, credential
   attach, and before-first-byte-only failover are untouched downstream
   (ADR 0017's invariants extend verbatim).
2. **Full-body stateless is the mandatory baseline, forever.** A delta-capable
   peer accepts full-body forever; no negotiation shape that could make delta
   mandatory is ever drafted. (The spike's ledger entry 1, promoted to the
   ADR.)
3. **The asymmetric-state law is design law:** the initiator holds hashes and
   a bounded index only — a droppable cache whose loss costs bandwidth, never
   correctness (proven at process-kill level: the initiator-restart and
   store-flush fault arms). The node holds transcript bytes keyed by chain
   hash. The budget (≤100 B/tracked message) is set by the phone deploy
   target and is not relaxed because desktop has headroom.
4. **Anchors are content hashes and nothing else.** No session, app, or
   per-client identifiers on any delta frame; the bi-stream is the
   correlation. Knowledge of a chain hash is knowledge of content already
   seen — which also decides the store recommendation: per-peer partitioning,
   not content-global dedup.
5. **The canonical form is the spike's canon crate under RFC 8785 JCS**, with
   the domain strings re-pinned `-v0`→`-v1` at graduation (the one-way pin;
   content hashes become wire-visible protocol when a binding phase ships
   them). The system prompt stays in-chain by default; the measured
   envelope-side "sysout" variant is the recorded alternative a binding phase
   decides on its own corpus (a canonical-form event — decide AT binding).
6. **`proxenos-context-canon` graduates to `crates/`** on acceptance, on its
   own merits (the phone NE track consumes it independently of binding):
   SPDX headers, `version.workspace`, property tests + committed vectors
   intact; **blake3 enters `[workspace.dependencies]` — flagged as the one
   new root dep** (zstd is already registered). The spike harness retires;
   the main gate never saw the spike workspace and still doesn't.

## Consequences

- **Bind-time preconditions, named so they cannot ship silently:**
  1. **The at-rest store posture** (deferred ledger 4): the node transcript
     store is plaintext user content at rest — a surface no production
     component holds today. Encryption at rest, retention, TTL defaults, and
     partitioning MUST be resolved before any non-synthetic content flows.
     Binding without it is a spec violation.
  2. **The G1 GUI tier** completes as a client-qualification gate (the corpus
     runbook stands; `analyze` re-evaluates at 3 clients).
  3. **iroh-blobs vs in-protocol blob push** (deferred ledger 6) is a
     binding-time design + new-dep decision; the measured in-protocol push is
     sufficient evidence-wise.
- **Registry footprint at binding** (indicative): three new `InfFrame` body
  arms (delta header, blob push, NACK), one appended optional ack field on
  the response `End` frame, one appended refusal reason, one capability
  string on the descriptor replication. All append-only surfaces; no version
  bump, no migration, no audit-kind change is implied by the design (the
  binding phase confirms against its tree).
- **The deferred ledger carries forward by name:** SSE response-path resume;
  multi-node anchor stores / conversation affinity (adjacent to
  `future/0033` §4); per-client quirk handling (none exists today; a quirk
  table is a deliberate named exception, never silent accumulation);
  Lemonade as an H6 backend when `future/0031` lands.
- **The evidence feeds `future/0046`** (relay tiering / phone economics) as
  recorded input — the G2/G5 numbers are exactly the steady-state-relay-bytes
  collapse the product hypothesis wanted; the pricing/tiering decision stays
  with byzantion/phase-8.
- **Verification cadence in production: off by default** (debug flag +
  client qualification only); the per-turn `request_head` recompute is the
  always-on integrity check. Zero true divergences were ever observed.
- **If ratification declines** (park/reject): the evidence and this design
  stay attached to the spike docs (the park-with-evidence arm); the canon
  crate does not graduate; `proxenos/inference/1` is untouched either way.

## Tentative integration proposal (non-binding)

**This section sizes the binding work; it does not schedule or scope it.** The
owning byzantion phase writes the real PRD and re-scopes against its tree; the
milestone shape below is a planning estimate, not a commitment, and the numbers
are the spike's, not a phase's.

**Size: a full byzantion phase, sibling-scale to phase-4** (the phase that BOUND
`proxenos/inference/1`) — roughly five to six milestones. It is not a bolt-on, but
the design risk is retired (that was the spike's whole purpose), so it is a
well-scoped medium phase rather than a research-heavy one. The load-bearing seam
is favorable: **delta *brackets* the existing verbatim body transfer** and touches
neither dispatch nor the serve-core. Verified against the tree —

- **Requester side** hooks at the `serve_remote` pump
  (`crates/proxenos-mesh/src/inference.rs`), where `RemoteInferenceRequest.body`
  is chunked verbatim after `InfHeader`. Delta is a pre-pump encode there, fed by a
  per-seat initiator index (the spike's `AckedState`: hashes only, LRU).
- **Serving side** reconstructs the full canonical body *before* the injected
  `InferenceHandler` is called — a pre-handler transform, so the handler and the
  endpoint serve-core stay byte-for-byte the path they are today. The ADR-0017
  invariants (one model rewrite, ingress strip, credential attach,
  before-first-byte failover) all sit downstream of reconstruction, untouched.

**Indicative milestones:**

1. **Canon-crate graduation** — the cheap, independent first step (a move +
   rename + `blake3` into `[workspace.dependencies]` + the `-v0`→`-v1` re-pin and
   one vector regen; property tests intact). Days, not weeks; unlocks the phone NE
   track (`future/0041`) independent of the rest.
2. **Requester delta engine** — canonicalize + the initiator index + anchor/suffix
   selection at the `serve_remote` seam; the spike's `protocol.rs` is the
   reference.
3. **Serving store + reconstruction** — the parent-pointer transcript store + blob
   store (LRU/TTL), reconstruct, ack/NACK, speculative extension.
4. **Wire negotiation** — the new `InfFrame` arms + the appended `InfEnd` ack field
   + a refusal reason + capability advertisement on the peer-to-peer descriptor
   replication + the fail-loud downgrade backstop. Each new tag/string is an
   append-only one-way door and reviews as one.
5. **At-rest store posture** (likely its own milestone or a precondition ADR) —
   **the gate that is design, not code.** The transcript store is plaintext user
   content at rest, a surface Proxenos has never held; encryption-at-rest,
   retention, TTL, and per-peer-partition-vs-content-global-dedup MUST resolve
   before any non-synthetic content flows (deferred ledger 4). This is the item
   most likely to add calendar time.
6. **Capstone** — re-prove G2/G3/G5 on the *real* wire cross-machine, plus the
   epoch-sweep interaction (a revoked peer's in-flight delta stream dies during
   reconstruction).

**Two scope risks the owning phase must weigh:**

- **Cross-node conversation affinity** — the single-node spike never faced it.
  Fleet routing may send consecutive turns to different serving seats; a seat that
  lacks the anchor NACKs to full-resend, so correctness is never at risk, but the
  wire *savings* are only realized if the router pins a conversation to its node.
  This can stay "best-effort, accept the bounce" (cheap) or grow into a
  routing-design sub-project (deferred ledger 2, adjacent to `future/0033` §4).
- **The append-only wire reviews** land with the same scrutiny as the original
  `inference/1` binding — the strings are permanent.

Nothing here binds; the owning phase (a future byzantion phase, never this spike)
decides whether and how.
