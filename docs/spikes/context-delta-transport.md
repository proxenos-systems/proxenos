# Spike: hash-anchored context-delta transport for mesh inference

**Status:** M0–M6 COMPLETE — **KEEP, called 2026-07-14** (the PRD's decision date
2026-07-31 stands as the ratification deadline; evidence completed seventeen days
early, the runway is buffer). Every numeric gate PASSED — G2 wire ratio 0.0067 @32K /
0.0022 @100K / 0.00059 repeat-attachment (relay-forced, cellular profile); G3 140/140
mock + 7/7 live fault trials, ZERO divergence; G4 ≤100 B/msg, degrades-never-errors;
G5 TTFT +900 ms @32K (prediction check recast one-sided, operator-ratified — the
findings memo carries the flag); G6 prefill 2203→54 ms on KV reuse. **G1's GUI tier
COMPLETED to PASS 2026-07-15** (3/3 GUI clients: owui 1.000, Cumbersome 0.950; Liquid
Apollo 0.526 below-threshold, cataloged as a sliding-window client; Chatbox excluded
as Ollama-only — the per-client catalog + the `analyze` long-text-metric fix are in the
findings memo). No residual gate remains; no kill criterion fired.
**Close deliverables:** the findings memo
([`context-delta-findings.md`](context-delta-findings.md)), the drafted inference/1
delta-capability spec section
([`context-delta-spec-draft.md`](context-delta-spec-draft.md)), and
[ADR 0022 (Draft, recommendation ADOPT)](../decisions/0022-context-delta-transport.md).
Graduation + any trunk merge follow operator ratification of the ADR; the spike
workspace stays quarantined until then. (PRD authored 2026-07-13 on
`docs/spike-context-delta-prd`; substrate pinned at main `b18b92f` / workspace
`0.18.1` — byzantion phases 1–6 CLOSED, `proxenos/inference/1` **BOUND** since
byzantion/4.3, the live fleet at epoch 13 and untouched by this spike, start to
finish). Template lineage: the iroh vetting pattern
(`docs/spikes/iroh-mesh-transport.md` → ADR 0015) applied exactly — quarantined spike
workspace → instrumented implementation → JSONL evidence against numeric graduation
gates → dated kill/keep decision → terminal ADR draft recommending adopt/park/reject.
**Kill/keep decision date: 2026-07-31** (call recorded early, above).
**Scope class:** evidence-gathering spike, NOT a phase — no version bump, no trunk
edits, no audit-kind/IPC/proto/migration change; the spike's output is a *design
input* to the bound `proxenos/inference/1` (a proposed ADDITIVE, NEGOTIATED delta
capability); binding anything remains trunk byzantion work in a future phase.
**Read first (verify against the tree — don't trust this PRD's summaries):**
`docs/spikes/iroh-mesh-transport.md` (the template + the M1.1 stage-A/B relay
lessons, also in `spikes/iroh-mesh/README.md`),
[ADR 0017](../decisions/0017-fleet-inference-data-plane.md) (the bound data plane
this spike's output would extend; its "proto tag 18" is stale planning text — the
as-built `MeshInference` tag is **25**, correction recorded at
`docs/prds/byzantion/phase-4-fleet-aware-routing.md` ledger entry 5),
[ADR 0018](../decisions/0018-cross-node-model-namespace.md) (the namespace this
spike must not touch), `crates/proxenos-mesh/src/lib.rs` (the authoritative ALPN
registry — NOT the crate README, whose line 31 is byzantion/1.3-stale),
`invariants.md` "Mesh coordinator & device identity" (the three-keys rule + the
format freeze/v2 record), `docs/future/0046` (relay tiering — the economics this
spike's evidence feeds), `docs/future/0041` (Track B = the phone NE track; the
Ollama-flavor deferral this spike's corpus exclusions feed), `docs/future/0031`
(Lemonade — reserved variant only; the H6 extension trigger).

## Context

Every mesh inference request today carries the full transcript: the requester
forwards the client body verbatim over `proxenos/inference/1` (the ONE model rewrite
happens on the serving seat), so a chat's wire cost grows linearly with its history.
This spike implements and evaluates **hash-anchored context-delta transport**: the
initiator sends a content-addressed anchor for the transcript prefix the serving
node already holds, plus only the new suffix. Full-body stateless remains a valid
request forever; delta is a negotiated optimization layered above it.

**Why the phone economics make this worth a spike.** Phone→mesh traffic is expected
to dominate forced-relay volume: cellular CGNAT hole-punches worst of any node
class, and the relay-forced condition (away from home, on cellular) coincides with
peak phone-chat usage — the phone *is* the CGNAT cost tail already identified in the
relay cost model (the iroh spike's H3c: the per-client-pair relay websocket is the
serialization point, egress the cost line). Stateless resend of a 32K-token
conversation is ~150–250 KB per turn (~4 bytes/token plus JSON overhead); at 100K
tokens, 400–800 KB. Delta steady state is the new user message plus ~100 bytes of
anchor overhead. A deterministic reconstructed prefix is simultaneously fewer relay
bytes and a backend prompt-cache hit — one optimization at two layers. The backend
half of that claim is already on record: *"Claude Code's first-turn prefill (65–77s
on a 30B) is the real UX bottleneck, not decode — KV-cache slot reuse across agentic
turns is load-bearing for the Claude-Code-through-proxd path"*
(`docs/future/0031:253-254`; same note at the phase-12 PRD M12.7).

**Where the evidence lands (recorded framing, operator-ratified 2026-07-13).** The
H2/H5 numbers are direct input to `docs/future/0046`'s revisit (hosted relay
tiering: free NAT-traversal for every mesh, paid sustained relayed fallback — with
the iroh spike's H3c cost model and H4 relay-ratio telemetry as its named inputs;
the billing phase is now **byzantion/phase-8**, the Windows seat having taken
phase-7 — the same 2026-07-13 ratification; CLAUDE.md's phase table and
`docs/prds/byzantion/README.md` still show the pre-ratification layout until the
byzantion/phase-7 PRD merges from its sibling branch, and they, not this aside,
are where the table gets corrected). The operator's product hypothesis: if delta transport collapses
steady-state relay bytes, the paywall can move off relay fallback onto the endpoint
feature (free hosted relays; a low-priced subscription gates the phone-endpoint
capability through the Proxenos app). This PRD records that as **evidence feeding
`future/0046`'s revisit — never as a decision the spike makes.**

### What authoring-time verification settled

The generation brief predates the current ledger; these corrections are recorded so
the spike never chases a phantom (the operator-ratified addendum of 2026-07-13
resolves the substrate items; the rest were verified against the tree at authoring):

- **`PRD-mesh-updates.md` does not exist** — house style is mirrored from the
  byzantion phase-4/phase-5 PRDs and the iroh spike doc instead.
- **`proxenos/inference/1` is BOUND** (byzantion/4.3, ADR 0017), not reserved — the
  spike's keep-outcome deliverable is recast as an additive negotiated capability
  extension (see "Relationship to the bound `proxenos/inference/1`").
- **No Lemonade adapter or "Lemonade backend notes" exist** — `BackendKind::Lemonade`
  is a reserved enum variant only (`docs/future/0031`); H6 is recast onto LM
  Studio/oMLX (ledger entry 11).
- **`iroh-blobs` is not in the tree** (neither `Cargo.toml` nor `Cargo.lock`) — the
  brief's "existing iroh-blobs machinery" is corrected to an in-protocol blob push
  (delegated pick D4); adopting iroh-blobs is a binding-time question, not a spike
  build.
- **`zstd` is already a workspace dependency** (`Cargo.toml:147`, 0.13,
  default-features off) — graduation flags only **blake3** as new (present today
  only transitively via iroh, at 1.8.5).
- **No standing quinn flow-control guidance exists in the repo** — the window
  numbers in "Topology & harness structure" originate with this spike's brief and
  are recorded in every evidence header so the spike establishes them as measured
  fact, not inherited lore.
- **The iroh 1.x relay-only knob is real but unstable**: `PathSelector` via
  `Endpoint::builder().path_selector(...)` behind `unstable-custom-transports` —
  exactly the iroh spike's Stage-A posture (spike-only feature, never the
  workspace). The proven fallback is the firewall UDP block, **v4 AND v6** (the
  recorded M1.1 lesson: an IPv4-only block let the direct path escape over IPv6).
- **LM Studio exposes per-request TTFT/tokens-per-second stats upstream, and
  nothing in the repo captures them** (`docs/prds/v1.0/phase-9-lmstudio-design-notes.md:59`;
  the generic calibrator is the recorded follow-up `future/0027`) — the spike's
  `backend_prefill_ms` capture is new, spike-local instrumentation.

## Goals

1. **Falsify or confirm the six hypotheses (H1–H6)** with recorded JSONL evidence
   against the numeric gates G1–G5 (G6 observational), on a forced-relay,
   link-conditioned path between two real hosts.
2. **Produce the canonicalization artifact** — `proxenos-context-canon`
   (canonical semantic form + BLAKE3 chain hashing, zero protocol dependencies,
   property-tested), the shared crate the phone NE track (Track B, `future/0041`)
   and the eventual inference/1 capability both consume; it graduates to `crates/`
   on a keep decision, on its own merits.
3. **Build the client-serialization corpus** — per-client mutation-class evidence
   (field reordering, system-prompt mutation, ID synthesis, image re-encoding, …)
   that resolves the semantic-field-set and system-prompt open questions and is
   reusable beyond this spike.
4. **Reach a dated kill/keep decision (2026-07-31)** — keep: draft the
   inference/1 delta-capability spec section + an ADR draft (adopt); kill: park the
   design with the evidence attached (park/reject), per the iroh precedent.

## Non-goals (each with its recorded trigger)

- **Phone/NE code of any kind** — Track B (`future/0041` § Track B) proceeds
  independently; its test 3 stays plain passthrough per its standing scoping rule.
  Trigger: Track B integration after a keep decision consumes the canon crate.
- **Binding `proxenos/inference/1` or any wire change to it** — the bound protocol
  is untouched; the spike runs its own ALPN. Trigger: a keep decision + a future
  byzantion phase adopting the drafted capability section (never this spike).
- **Cross-node model namespace** — ADR 0018 stands; the spike is single-upstream
  passthrough with native model IDs verbatim (locked decision 4). Trigger: none
  from here; if the spike finds itself wanting a namespace, that is a finding to
  record, not a thing to build.
- **Seat/auth/RBAC beyond the existing admission gate** — the host listener gains
  nothing (the standing v1.0/8r rule); mesh authority stays the envelope. Trigger:
  none from here.
- **Response-path resume / SSE reconnect sequencing** — request-path only.
  Trigger: reconnect-resume demand or phone NE integration (deferred ledger 1).
- **Multi-node anchor stores / conversation affinity** — single-node scope only.
  Trigger: the inference/1 cross-node routing design that binds the capability
  (deferred ledger 2; the affinity design parked at `future/0033` §4 is adjacent).
- **Ollama-native API flavor / port 11434** — excluded clients are recorded as
  evidence for that deferral, not worked around. Trigger: the `future/0041`
  Track-C beta decision (its own recorded owner).
- **Prompt templating, tokenizers, retrieval, embeddings** — nothing
  model-semantic ever runs on the initiator; canonicalization is serialization
  normalization, not NLP. Trigger: none — a structural boundary, not a deferral.
- **Certificate-format interaction of any kind** — see the contract below; any
  discovered coupling is a stop-and-ask event. Trigger: none; the format is frozen
  (v2 at byzantion/5.1) and any revisit is a `format_version`/ADR event.

## The resolved decisions ledger (operator sign-off 2026-07-13)

Entries 1–8 are the generation brief's locked decisions, restated here unchanged —
the spike does not reopen them. Entries 9–15 are the operator-ratified addendum
recasts (same sign-off date) resolving the brief's drift against the moved ledger.
Recorded with rationale so the spike sessions never re-derive them.

**1 — Full-body stateless is the mandatory baseline, forever.** Delta is a
negotiated optional capability. Heterogeneous fleets and downgrade paths depend on
this; it is the capability-negotiation analogue of the append-only discipline
elsewhere. No negotiation shape that could make delta mandatory is ever drafted.

**2 — Initiator stores hashes, node stores bytes.** The droppable-cache invariant
(stated verbatim in the design section) is design law, not a tuning choice. The
asymmetry is the phone deploy target speaking: the initiator side must survive
jetsam-class eviction with zero correctness cost.

**3 — Anchors are content hashes and nothing else.** No session identifiers, no app
identifiers, no per-app anything on the wire. Content-addressing is what keeps the
delta layer clean of attribution creep; the seat remains the device, and the host
listener gains no token/seat/RBAC logic beyond the existing admission gate.

**4 — No namespace invention.** The spike is single-upstream passthrough with
native model IDs verbatim — the same scoping rule as Track B test 3
(`future/0041`: "single-upstream passthrough ONLY, native model IDs verbatim, no
aggregation"). The cross-node namespace is ADR 0018's; if the spike finds itself
wanting one, that is a finding to record, not a thing to build.

**5 — Spike ALPN, not the production protocol.** `proxenos/inference/1` is bound
and untouched. The exact form is resolved by the actual spike-ALPN precedent (the
brief's own "or the convention's exact form" clause): the iroh spike used dash-form
`proxenos-mesh-m11/0` (`spikes/iroh-mesh/src/m11.rs:68`), deliberately outside the
production `proxenos/<service>/<version>` namespace — so this spike's ALPN is
**`proxenos-spike-context-delta/0`** (the brief's slash-form
`proxenos/spike/context-delta/0` would intrude on the production prefix, which is
append-only and wire-visible forever).

**6 — Zero certificate interaction.** The delta layer rides entirely above
admission. Any discovered coupling to cert wire format, `key_provenance`, or
`transport_key_kind` is a stop-and-ask event, not a design opportunity — the format
froze at byzantion/1.2 (2026-07-03), was succeeded by v2 at byzantion/5.1 with
every freeze decision standing, and any revisit is a `format_version`/ADR event.

**7 — Authorization hygiene.** Bearer tokens are stripped at the listener (the
standing ingress rule — client auth dies at ingress, `endpoint.md`); they never
enter mesh frames, capture logs, or evidence files.

**8 — BLAKE3 as the working hash; the canonical-encoding choice is spike output.**
The hash function is a default the ADR ratifies, not a spike variable; the
*encoding* (JCS vs deterministic CBOR, open question 1) is the variable. (The
repo's frozen SHA-256 audit chain in `proxenos-audit` is unrelated and untouched.)

**9 — Substrate recast: the keep-outcome deliverable is a proposed ADDITIVE,
NEGOTIATED delta-capability extension to the bound `proxenos/inference/1`.** The
brief was written when `inference/1` was reserved; it is bound (byzantion/4.3,
ADR 0017), so the spike's output framing moves from "design input before binding"
to "additive capability on a live wire": full-body stateless remains the mandatory
baseline forever (entry 1 verbatim), the frame-tag and refusal-reason registries
are append-only from birth (so an additive capability is structurally possible
without a version bump), and binding the capability remains trunk byzantion work in
a future phase — this PRD never calls it byzantion/phase-4 work
(byzantion/phase-4 is closed).

**10 — Spike conventions: a quarantined separate cargo workspace, per the actual
iroh precedent.** "Track B spike conventions" in the brief resolves to the
conventions actually in force from the iroh vetting: a standalone workspace root
(own `Cargo.toml`/`Cargo.lock`, invisible to the main gate and root `cargo deny` —
the `seccomp-probe`/`spikes/iroh-mesh` pattern), spike-scoped ALPNs, and JSONL
evidence with reproducibility headers under `results/`. Spike code lives at
`spikes/context-delta/`; `proxenos-context-canon` lives THERE during the spike and
graduates to `crates/` on a keep decision (new-dep flagging applies at graduation,
not during the spike). The brief's "spike-delta feature in proxd" is superseded:
no trunk edits — the initiator and node are spike binaries.

**11 — Lemonade is a phantom; H6 recast onto LM Studio/oMLX.** No Lemonade adapter
or notes document exists (`future/0031`; `BackendKind::Lemonade` is a reserved
variant only). The serving backend is LM Studio (existing adapter; its native API
returns per-request TTFT/tok-s stats the spike can record) or oMLX (whose bench
fixture already carries `processing_tps`); `backend_prefill_ms` stays optional and
observational. Lemonade is recorded as the H6 extension trigger when `future/0031`
lands (deferred ledger 5).

**12 — Topology: the Mac + Odin (192.168.1.107).** The brief's "Strix Halo box" is
now Mjolnir, exclusively owned by the parallel Windows-seat phase — unavailable.
Odin already runs the dogfood selfhost daemon and LM Studio: spike daemons use
distinct state dirs/ports and per-daemon `XDG_RUNTIME_DIR` (the recorded m15
uid-scoped-socket collision, `spikes/iroh-mesh/src/bin/m15.rs:312-317`). Initiator
side and link conditioning are delegated pick D1.

**13 — Forced-relay: NEVER the production fsn1 relay, fleet membership, or
epochs.** fsn1 is Production + SE-root permanently; the live fleet is at epoch 13.
The spike stands up its own relay + software root under
`VerifierPolicy::AllowDevSoftware` (the M1.1 stage-B pattern). Relay host is
delegated pick D2; relay-only pinning per the authoring-time verification above
(unstable `PathSelector` spike-only, or the dual-stack UDP block).

**14 — Dependencies: blake3 (+ the spike's own zstd) enter as spike-workspace deps
only.** Quarantined, no main-gate impact. The graduation section flags that
promoting the canon crate adds **blake3** to `[workspace.dependencies]` (the
flag-new-deps convention); `zstd` is already registered at the workspace level
(authoring-time correction), so graduation adds no second dep.

**15 — Economics framing is recorded, not decided.** The Context section's
`future/0046` framing (free traversal / paid endpoint-feature) is evidence routing
only; the spike makes no pricing, tiering, or product decision, and the billing
phase (byzantion/phase-8) owns the revisit.

### Delegated picks (author-resolved at authoring, where the addendum says "the PRD decides")

**D1 — Initiator on Odin, netem conditioning; serving node on the Mac.** netem is
the brief's named tool and the precise, Linux-standard conditioner; putting the
initiator on Odin keeps conditioning on the initiator host as specified. The Mac
serves via LM Studio (macOS — the phase-9 flagship host; per-request stats for H6)
with oMLX as the fallback backend. The corpus capture is decoupled from the mesh
path (it needs no relay and no conditioning): the capture tap runs on the Mac,
where the GUI/iOS clients live; the gated measurement runs use the scripted
reference client on Odin. Alternative recorded: initiator on the Mac under
dummynet/pfctl with Odin serving gpt-oss-120b — rejected because macOS link
conditioning is the less-characterized tool on the gated path, and backend scale is
irrelevant to G2/G5 (synthetic transcripts; the backend term is controlled — see
the G5 method note).

**D2 — Disposable Hetzner cloud box as the spike relay.** Reuses the iroh spike's
scripts (`spikes/iroh-mesh/scripts/hetzner-cloud-init.sh`,
`relay-config.toml.tmpl`) and the M1.1 stage-B posture verbatim (real-WAN hop,
`verifier_policy = "allow-dev-software"`, real subdomain — never `sslip.io`, the
recorded Let's-Encrypt/PSL lesson); torn down at spike end. Alternative recorded: a
LAN relay host — rejected as unrepresentative (the relay hop is a WAN hop in every
deployment this spike models) and for wanting a third LAN box.

**D3 — Spike ALPN exact form: `proxenos-spike-context-delta/0`** (rationale in
ledger entry 5).

**D4 — Blob transfer is in-protocol.** The NACK carries the missing-blob hash
list; the initiator pushes blobs as length-prefixed frames on the spike ALPN.
iroh-blobs is not in the tree; adopting it (vs keeping in-protocol push) is
recorded as a binding-time design question (deferred ledger 6), not a spike build.

**D5 — Kill/keep decision date: 2026-07-31** (~2.5 weeks from kickoff, per the
brief's two-to-three-week scale; the date is load-bearing — the spike ends there
with whatever evidence exists).

*Riders — allocations pinned at authoring.* Hash domain strings:
`"pxn-msg-v0"` (message hash), `"pxn-chain-v0"` (chain accumulator), fixed genesis
constant pinned in the canon crate's committed test vectors (the `-v0` suffix is
the spike marker; a ratified canonical form re-pins them as `-v1` in the drafted
spec — content hashes are not wire-visible protocol until inference/1 binds them,
so `v0`→`v1` is free during the spike and one-way after). Evidence lands under
`spikes/context-delta/results/`. The keep-outcome ADR takes the next free number at
draft time (0022 at authoring; the `docs/future/0022` filename collision is
cross-directory and acceptable), `Amends:` chain empty — the capability is
additive.

## Design under test

The design as it enters the spike — the spike's job is to break it, not to admire
it.

**Canonicalization.** Each transcript message is reduced to a canonical semantic
form — role plus ordered content parts plus tool-call structure — independent of
the client's wire serialization (field order, whitespace, base64 framing are all
non-semantic). Each canonical message is hashed (BLAKE3, 32 bytes,
domain-separated: `b3("pxn-msg-v0" || enc(msg))`), and a chain hash accumulates
over the sequence (`b3("pxn-chain-v0" || prev_chain || msg_hash)`, fixed genesis
constant). Request-level parameters (model, temperature, max_tokens, stream flags)
are **not** part of the chain; they travel in a per-request envelope. Anchors are
therefore model-agnostic and content-addressed: switching models mid-conversation
reuses the same transcript anchor.

**Asymmetric state.** The initiator (ultimately the phone; in this spike, a
desktop daemon) stores only hash chains — ~32 bytes per message plus bounded index
overhead. The serving node stores transcript bytes keyed by chain hash, with
LRU + TTL eviction. Governing invariant, verbatim: **everything the initiator
holds is a droppable cache whose loss costs bandwidth, never correctness.**

**Request path.** The initiator computes the chain for the incoming request, finds
the longest prefix whose chain hash the node has previously acked, and sends
`{anchor: Option<ChainHash>, suffix: [CanonMsg], envelope}`. The node reconstructs
`anchored_transcript + suffix`, forwards to the backend, and acks the new chain
head on successful completion (ack ⇒ reconstructable). On anchor miss the node
NACKs with its last known chain (and any missing blob hashes); the initiator
retries with a fuller suffix, degrading to full-body. Full-body stateless remains
a valid request forever.

**Attachments.** Content parts carrying bytes (images, files) are
content-addressed: the canonical form embeds
`{type, blob: b3(decoded_bytes), media_type}`, never the bytes. Hash decoded
bytes, not base64 text, so encoding variants collapse. The node NACKs with the
missing-blob list and the initiator pushes the blobs in-protocol (pick D4). This
turns the worst payload class — a vision chat re-sending the same 1–2 MB image
every turn — into 32 bytes per turn after the first.

**Optional compression.** Small-window zstd (≤256 KB window) over the suffix
payload only. The spike measures whether it earns its memory on top of delta; it
is not load-bearing.

**Verification turns.** Under a debug flag, the initiator periodically sends full
body *and* anchor together; the node reconstructs from the anchor and
byte-compares canonical forms. Any divergence is an alarm event. This is the
cheap, continuous correctness oracle for gate G3.

## Relationship to the bound `proxenos/inference/1`

What the bound protocol does today (as-built, byzantion/4.3 / ADR 0017 — verify
against `invariants.md` "Mesh coordinator & device identity" and
`crates/proxenos-mesh/src/inference.rs`):

- A separate data-plane ALPN, offered fail-closed IFF the seat's serve opt-in is
  configured; stream START presents a `MeshInference`-wrapped signed capability
  envelope (grant tag **25**, model-pattern attenuation) through the five-clause
  serving gate; the epoch sweep governs stream life (`ConnKind::Inference`, both
  directions).
- The requester forwards the client body **verbatim**; the ONE model rewrite
  happens on the serving seat, which re-runs the ingress header strip and attaches
  only its own backend credential (`credential.resolved` consumer
  `mesh_dispatch`).
- Chunked-symmetric length-prefixed frames with progress heartbeats; **frame tags
  and refusal reasons are append-only from birth**; failover is
  before-`InfRespHeader` only — after it, verbatim, mid-stream death included.
- Audit kinds `mesh.inference_served` / `mesh.inference_denied` (the count stays
  51); the coordinator and directory learn nothing beyond the one `inference`
  service flag.

How delta would attach (the keep-outcome *proposal* — nothing here binds): delta
is a change to **what rides the wire between the seats, never to what reaches the
backend**. The serving seat reconstructs the full canonical transcript *before*
the existing dispatch path — the model rewrite, header strip, credential attach,
and failover semantics are untouched downstream of reconstruction. Negotiation is
additive on the append-only registries (a capability advertisement + ack/NACK
frames as new tags); a peer that never advertises delta sees exactly today's
protocol, and a delta-capable peer must accept full-body forever (ledger entry 1).
The drafted spec section (deliverable 5) specifies negotiation, frames, the
canonical form's normative text, ack/NACK semantics, and store-policy
recommendations; a future byzantion phase decides whether to bind it.

## The delta-transport contract (normative for the spike)

The ADR-0012 inventory pattern applied to the spike's flows — the checkable
contract the harness implements. Violating any clause is a spike bug, not a
finding.

**What the initiator holds:** hash chains and a bounded index — nothing else.
~32 bytes per message plus overhead, ≤100 bytes effective (H4). Everything the
initiator holds is a droppable cache whose loss costs bandwidth, never
correctness (ledger entry 2).

**What the serving node holds — a named NEW at-rest surface:** transcript bytes
keyed by chain hash (LRU + TTL). This is **plaintext user content at rest on a
node**, a surface no production Proxenos component holds today. The spike runs
synthetic conversations ONLY — no real conversation ever enters the store, the
capture tap, or an evidence file. Production posture (encryption at rest,
retention, TTL defaults, per-peer partitioning vs content-global dedup) is an
inference/1-binding design question (deferred ledger 4) — it must be resolved
before any non-synthetic content flows, and this PRD's job is to make sure it
cannot ship silently.

**What rides the wire:** `{anchor, suffix, envelope}` — the anchor is a content
hash and nothing else (ledger entry 3): no session IDs, no app IDs, no
per-client anything. Knowledge of a chain hash is knowledge of content already
seen; the spike adds no identity material to any frame.

**Token hygiene:** client bearer tokens die at the loopback ingress (the standing
strip — `authorization`/`x-api-key` removed before anything can observe them);
they never enter mesh frames, the capture tap's output, the transcript store, or
evidence files (ledger entry 7). The capture tap strips `Authorization` before
writing any corpus record.

**Above admission, zero certificate interaction:** the delta layer rides entirely
above the mesh admission gate. It reads nothing from and writes nothing to cert
wire format, `key_provenance`, or `transport_key_kind`; the three-keys rule
(P-256 enclave root · Ed25519 transport identity · Ed25519 capability-envelope
signer, kept distinct — `invariants.md`) is untouched. The format froze at
byzantion/1.2 and moved to v2 at byzantion/5.1 with every freeze decision
standing; any discovered coupling is a stop-and-ask event (ledger entry 6).

**Fleet isolation:** the spike touches NO production surface — its own ALPN
(`proxenos-spike-context-delta/0`), its own disposable relay, its own software
root under `VerifierPolicy::AllowDevSoftware`, its own membership snapshots.
Never fsn1, never the live fleet's membership or epochs (the fleet is at
epoch 13 and stays there as far as this spike is concerned). Co-located spike
daemons on Odin use distinct state dirs and per-daemon `XDG_RUNTIME_DIR`
(ledger entry 12).

## Hypotheses

The spike is framed as falsification of six hypotheses. Each names its measurement
and the JSONL fields that carry it (schemas in "Instrumentation and evidence
discipline").

1. **H1 — Canonical stability.** Real chat clients re-serialize history with
   enough volatility that raw-byte hashing fails, but a canonical semantic form
   yields stable prefixes turn-over-turn. Measured as anchor-hit rate per client
   across scripted multi-turn conversations. Fields: `turn.client`,
   `turn.anchor_sent`, `turn.anchor_hit`, `turn.canon_notes[]`;
   `corpus.mutation_classes[]`.
2. **H2 — Wire savings.** Steady-state delta turns transmit ≤5% of the
   stateless-equivalent bytes at ≥32K-token context, and repeat-attachment turns
   ≤1%. Measured at the mesh stream layer, both directions, on the forced-relay
   path. Fields: `turn.bytes_wire_sent`, `turn.bytes_wire_recv`,
   `turn.bytes_body_stateless_equiv`, `turn.blobs_reffed`, `turn.path`.
3. **H3 — Fallback correctness.** Across the six-scenario fault matrix (node
   store flush, initiator restart, mid-stream disconnect, edited history,
   regenerate-from-turn-N, blob-store miss), the protocol converges to a correct
   transcript with zero divergence, verified by the verification-turn oracle.
   Fields: `fault.scenario`, `fault.recovery_path`, `fault.turns_to_converge`,
   `fault.divergence`.
4. **H4 — State budget.** Initiator-side delta state is linear at ≤100 bytes per
   tracked message effective (including index overhead), with LRU eviction at a
   configurable cap that degrades to full-resend, never to error. The budget is
   set by the phone deploy target and the jetsam regime — it is not relaxed
   because desktop has headroom. Fields: `turn.state_bytes`,
   `turn.state_msgs_tracked` (schema addition at authoring — H4 needs a carrier).
5. **H5 — Latency realization.** Byte savings materialize as time-to-first-token
   improvement on a cellular-profile relay path — median TTFT improvement
   ≥500 ms at 32K context on a 2 Mbps-up / 70 ms-RTT link profile, and within
   ±25% of the `bytes_saved / link_rate` prediction. If bytes drop but TTFT
   doesn't, the bottleneck is elsewhere and delta is premature. Fields:
   `turn.ttft_ms`, `turn.e2e_ms`, `turn.link_profile`, `turn.delta_enabled`
   (baseline pairing).
6. **H6 — Backend cache interaction (observational, non-gating).** A stable
   reconstructed prefix produces measurable backend prefill reduction via
   KV-cache reuse (the recorded Claude-Code-through-proxd observation; ledger
   entry 11). Recorded where the backend exposes it (LM Studio per-request
   stats; oMLX `processing_tps`); report, do not gate. Fields:
   `turn.backend_prefill_ms?`.

## Open questions the spike resolves (investigation items)

Each appears exactly once, here, paired with the evidence that closes it.

**1 — Canonical encoding: RFC 8785 JCS vs RFC 8949 §4.2 deterministic CBOR.**
JCS is human-debuggable, maps trivially from the OpenAI wire form, and stays in
serde_json territory; deterministic CBOR is smaller and stricter. Prototype JCS
first; switch only on evidence. **This is the spike's highest-stakes output**:
the resolved encoding plus the exact semantic field set becomes the draft spec's
normative core — model IDs already got one-way-door treatment because they escape
into client configs (ADR 0018); canonical form deserves the same treatment
because it becomes protocol the moment inference/1 binds it. *Closed by:* corpus
analysis (encoding-sensitivity of the mutation classes) + the canon crate's
property tests + G1 results under the chosen encoding.

**2 — The semantic field set.** In the hash: role; ordered content parts;
tool-call structure (name, arguments in canonical encoding); tool-result linkage.
Normalized out: whitespace, field order, base64 framing. Genuinely ambiguous and
needing corpus evidence: `name` fields, client-synthesized message IDs, and
**tool-call IDs** — verify whether IDs are stable within transcripts across
corpus clients; if volatile, normalize them out with positional mapping. Flagged
as the likeliest canonicalization landmine after question 3. *Closed by:* the
corpus's per-client mutation-class catalog (`corpus.mutation_classes[]`) across
the scripted conversation set.

**3 — System-prompt volatility.** Some clients inject or rewrite the system
message per turn (timestamps, dynamic instructions); a mutated `msg[0]`
invalidates the entire chain — full resend every turn, delta dead for that
client. Design option under evaluation: exclude the system message from the
chain and carry it envelope-side (small, volatile, semantically configuration);
the node splices `envelope.system + reconstructed_history`. *Closed by:* corpus
measurement of how many clients mutate `msg[0]` turn-over-turn — decided on that
evidence, not on taste.

**4 — Ack/NACK mechanics.** Ack piggybacked on response completion vs an
explicit frame; NACK payload (last-known chain, missing blobs); the retry ladder
(fuller suffix → full body → blob push). Includes whether the node
speculatively extends the acked chain with its own completed response —
steady-state suffix shrinks to just the new user message IFF the client's echo
of the assistant message canonicalizes identically to what the node sent (an H1
corpus question). Single-node scope only — multi-node anchor stores and
conversation affinity are deferred ledger 2, not designed here. *Closed by:* the
fault-matrix runs (G3) + the wire-efficiency delta between ladder variants in
the turn records.

**5 — Node transcript-store policy.** LRU + TTL parameters; behavior at cap;
per-peer partitioning vs content-global dedup; and the at-rest posture named in
the contract above. The spike measures hit rates and eviction behavior on
synthetic load and records a recommendation; the production posture itself is
deferred ledger 4 (must resolve before any non-synthetic content flows).
*Closed by:* store-behavior counters across the measurement runs + the fault
matrix's store-flush scenario; posture recommendation recorded in the findings
memo.

**6 — zstd earn-in.** Does ≤256 KB-window zstd on the suffix buy enough over
delta alone to justify its memory on the initiator? *Closed by:* A/B series in
the measurement runs (`turn.zstd` on|off over identical replays); default off if
marginal.

**7 — Verification-turn cadence.** Fixed interval, probabilistic, or debug-only
in production? The spike runs it aggressively (every N≤5 turns) to feed G3.
*Closed by:* divergence yield vs overhead across the measurement runs; the PRD's
recommendation lands in the findings memo and the drafted spec section.

## Topology & harness structure

```
   Mac (serving node)                          Odin (initiator, 192.168.1.107)
  ┌────────────────────────────┐              ┌─────────────────────────────────┐
  │ spike node bin             │              │ spike initiator bin             │
  │  transcript store (RAM/LRU)│   spike ALPN │  chain index (hashes only)      │
  │  reconstruct → backend ────┼──── relay ───┼─ anchor+suffix; scripted client │
  │ LM Studio (H6 stats)       │      ▲       │  netem: 2 Mbps up / 70 ms RTT   │
  │  (oMLX fallback)           │      │       │  (dual-stack UDP block ⇒       │
  └────────────────────────────┘      │       │   relay-forced)                 │
                                      │       └─────────────────────────────────┘
                       disposable Hetzner box
                       (spike relay; software root,
                        AllowDevSoftware; never fsn1)

   Corpus capture (separate, unconditioned): GUI/iOS clients → capture tap on
   the Mac → corpus JSONL. No relay, no netem — capture is about client bytes.
```

**Workspace** (ledger entry 10 — standalone root, own lock, invisible to the main
gate and root `cargo deny`; the workspace gate must never see it):

```
spikes/context-delta/
  Cargo.toml                 # standalone workspace root; publish = false throughout
  README.md                  # what/why/how-to-run + quarantine rationale
  canon/                     # proxenos-context-canon — THE GRADUATING ARTIFACT
    src/lib.rs               #   canonical form + msg/chain hashing; zero protocol deps
    tests/                   #   proptest: round-trip stability, order-insensitivity
                             #   where specified, base64-variant collapse,
                             #   domain-separation vectors (committed)
  harness/                   # spike-only, retires at decision
    src/bin/initiator.rs     #   loopback OpenAI-compatible listener → delta engine → mesh
    src/bin/node.rs          #   spike ALPN handler → store → reconstruct → backend fwd
    src/bin/capture.rs       #   the corpus tap (Authorization stripped at write)
    src/bin/replay.rs        #   scripted-conversation driver + fault injector + analysis
  scripts/                   # netem profile; relay reuse of spikes/iroh-mesh/scripts/*
  results/                   # turn/fault/corpus JSONL + summary
```

Deps (spike-workspace only; indicative): canon — `serde`/`serde_json`, `blake3`,
`base64`, `proptest` (dev); harness — `iroh = "1"`
(+ `unstable-custom-transports` HERE ONLY, for the relay-only `PathSelector`),
`tokio`, `zstd`, `reqwest` (backend forward), an HTTP listener for the
tap/initiator, and path-deps on `proxenos-mesh-cert` / `proxenos-mesh` (feature
`mesh`) for the software-root admission plumbing — the iroh-spike cross-workspace
path-dep precedent.

**Forced-relay condition.** Every gated measurement runs relay-forced; the
direct-path condition runs as a comparison series. Pinning: the iroh 1.x
`PathSelector` knob (unstable feature, spike-only) de-risks locally; the
discharging mechanism is the firewall UDP block between the two hosts —
**dual-stack, v4 AND v6** (the recorded M1.1 lesson). The mechanism used is
recorded per run (`direct_block_mechanism`, the M1.1 field precedent).

**Link conditioning.** Cellular profile via netem on Odin (the initiator host):
2 Mbps up, 70 ms RTT, modest jitter; the exact `tc` invocation is recorded in the
evidence header and `turn.link_profile` on every record. Baseline runs replay the
identical conversation with delta negotiated off, through the identical relay +
link condition.

**Quinn tuning note.** Starting flow-control posture, recorded here as
spike-established (no repo precedent exists): stream receive windows in the tens
of KB, connection windows in the low hundreds of KB. Token streams need a few
KB/s; the full-resend fallback taking a couple extra RTTs is exactly the case
where nobody cares. Window settings go in every evidence header so the numbers
are reproducible.

## Client corpus: applications that can hook in today

The initiator's loopback listener is OpenAI-compatible
(`POST /v1/chat/completions`, SSE streaming — the endpoint's existing flavor
surface), so the eligible population is any client with a custom base-URL +
API-key field and SSE streaming.

**Selection criteria (normative — the roster is not):** custom OpenAI-compatible
base URL; custom API-key header; SSE streaming; at least one multimodal-capable
client (exercises blob refs); coverage across ≥2 platforms.

**Roster (verified 2026-07-13 against current listings; adjust freely if
capabilities churn):**

| Client | Platform | Verified capabilities | Role |
|---|---|---|---|
| **openai Python SDK** | scripted, any | deterministic serialization; full param control | **The mandatory scripted reference** — anchors G1; separates "canonicalization is unsound" from "this client is weird" |
| **Cumbersome** | iOS/macOS | OpenAI-compatible custom endpoints incl. self-hosted; attachments; editable conversations (App Store id 6753016821; folding-sky.com) | GUI; multimodal + edited-history cases |
| **Chatbox** | cross-platform desktop (+mobile) | unlimited custom OpenAI-compatible providers (default path `/v1/chat/completions`); streaming; per-model vision toggle (docs.chatboxai.app, updated 2026-06) | GUI; vision case. Known upstream iOS bug (chatbox#3516: custom-endpoint API-key auth fails on iOS) is moot here — the loopback listener does no caller auth |
| **Open WebUI** | self-hosted web (Linux) | OpenAI-compatible connections (base URL + key); images; the most scriptable GUI option | GUI; scripted corpus collection on Odin |
| **Pal Chat** | iOS | custom OpenAI-compatible endpoints (App Store id 6447545085) | Alternate/4th GUI client if one above falls through |

Minimum corpus: the scripted reference plus three GUI clients.
**Ollama-native-only clients (Enchanted, Reins) are excluded**, and that
exclusion is recorded as evidence feeding the deferred Ollama-flavor/port-11434
decision (`future/0041:144-147`, the Track-C beta trigger) — the roster
shortfall, if any, is exactly the data that decision wants.

**Corpus methodology.** For each client, a scripted-where-possible multi-turn
conversation set: long text-only (50 turns — the G1 window); multimodal with a
repeated image; an edited-history case; a regenerate case; a system-prompt-edit
case. The capture tap logs raw request bodies as JSONL at the loopback listener —
Authorization stripped at write, synthetic content only, no real conversations
ever. iOS clients reach the tap via a LAN-bound spike listener on the Mac
(spike-local posture, synthetic-only; the production loopback-only invariant is
not in play — the tap is a spike binary, not proxd). Offline analysis computes
canonical forms and catalogs mutation classes per client per turn: field
reordering, whitespace, system-prompt injection/mutation, history edits,
truncation strategy, ID synthesis, image re-encoding. This corpus is
Deliverable 1 and directly resolves open questions 2 and 3.

## Instrumentation and evidence discipline

All evidence is append-only JSONL under `spikes/context-delta/results/`, one
record per event, mirroring the iroh spike's `results.rs` discipline: pass
computed **at runtime from observed values**; a deferred criterion is
`{pass: null, status: "deferred", gate: "<name>"}` and never masks as pass
(verdict `PARTIAL`); the one-liner check is
`jq -e 'all(.criteria[]; .pass==true)'`.

**Header record** (first line of every evidence file):

```json
{"record":"header","branch_commit":"<sha>","iroh_version":"1.0.1",
 "quinn_windows":{"stream_rx":"<bytes>","conn_rx":"<bytes>"},
 "relay":"<spike relay identity>","link_profile":"<exact tc/netem invocation>",
 "backend":{"kind":"lmstudio|omlx","version":"<pinned>"},
 "corpus_clients":[{"client":"...","version":"..."}]}
```

**`turn`** (one per inference turn):

```json
{"record":"turn","ts":"...","session":"...","turn_idx":0,"client":"...",
 "path":"direct|relay","link_profile":"...","delta_enabled":true,
 "anchor_sent":true,"anchor_hit":true,"prefix_msgs":0,"suffix_msgs":0,
 "bytes_body_stateless_equiv":0,"bytes_wire_sent":0,"bytes_wire_recv":0,
 "blobs_sent":0,"blobs_reffed":0,"zstd":"on|off",
 "state_bytes":0,"state_msgs_tracked":0,
 "ttft_ms":0,"e2e_ms":0,"backend_prefill_ms":null,"canon_notes":[]}
```

`bytes_wire_*` are measured at the mesh stream layer (bytes actually
written/read on the QUIC stream), not estimated from body sizes.
`state_bytes`/`state_msgs_tracked` are the H4 carrier (authoring addition).

**`fault`** (one per fault-matrix trial):

```json
{"record":"fault","ts":"...","scenario":"...","injected_at_turn":0,
 "recovery_path":"...","turns_to_converge":0,"divergence":false,"notes":"..."}
```

**`corpus`** (one per captured request):

```json
{"record":"corpus","client":"...","client_version":"...","platform":"...",
 "turn_idx":0,"mutation_classes":[],"raw_ref":"..."}
```

## Graduation gates, kill criteria, decision date

Hypothesis → gate traceability (gates numeric; each maps to exactly one
hypothesis):

| Gate | Hypothesis | Numeric criterion | Evidence |
|---|---|---|---|
| **G1** | H1 | Scripted reference ≥99% anchor-hit steady state (turns 3+ over a 50-turn conversation); ≥2 of the ≥3 GUI clients ≥90% steady-state. Below-threshold clients cataloged with mutation-class diagnosis — non-blocking, **but** if hitting 90% would require per-client quirk tables for the majority of the corpus, that is a kill signal (complexity), not a mitigation backlog | `turn.anchor_hit` per client; `corpus.mutation_classes[]` |
| **G2** | H2 | Steady-state turn wire bytes ≤5% of stateless baseline at ≥32K-token context on the forced-relay path; repeat-attachment turn ≤1% | `turn.bytes_wire_*` vs `turn.bytes_body_stateless_equiv`, `path="relay"` |
| **G3** | H3 | 100% convergence, zero divergence, across the six-scenario fault matrix at ≥20 trials each, under the verification-turn oracle | `fault.*` |
| **G4** | H4 | Initiator delta state ≤100 bytes per tracked message effective including overhead; eviction at cap degrades to full-resend and converges | `turn.state_bytes / turn.state_msgs_tracked`; a capped-eviction fault trial |
| **G5** | H5 | Median TTFT improvement ≥500 ms at 32K context on the cellular profile, AND within ±25% of the `bytes_saved / link_rate` prediction | `turn.ttft_ms` delta-vs-baseline pairs |
| **G6** | H6 | Observational only — report backend prefill deltas; no threshold | `turn.backend_prefill_ms` |

**G5 method note (confound control):** the delta and baseline arms run
cache-symmetric — backend state reset between arms over identical replays — so
the backend prefill term cancels and the TTFT delta isolates the wire term the
±25% prediction models. Backend KV-cache reuse is measured as its own warm-cache
series (H6/G6) and never mixed into a G5 pair.

**Kill criteria (any one suffices):**
- G1 fails on the scripted reference — canonicalization unsound at the root.
- Majority-of-corpus quirk-table dependence (G1's rider).
- G3 divergence not root-caused and fixed within the spike window.
- G5 shows byte savings without latency realization — the bottleneck is
  elsewhere; park the design with the evidence attached.

**Keep outcome:** draft the `proxenos/inference/1` delta-capability spec section
(negotiation, frames, canonical form normative text, ack/NACK semantics, store
policy recommendations) + an ADR draft recommending adoption (number allocated
per convention at draft time; `Amends:` chain empty — additive).

**Kill outcome:** a parked-with-evidence memo (the design + the JSONL that
killed it), per the park/reject arms of the template.

**Decision date: 2026-07-31.** The decision is taken on that date with whatever
evidence exists; an incomplete gate is a `PARTIAL` verdict and argues for park,
never for silent extension.

## Build order + milestones

Runnable in sequence; the cheap kill point is deliberately early:

0. **Scaffold** — the spike workspace, canon crate skeleton, results harness
   (RunRecord mirror). First-hour verify: the iroh 1.x `PathSelector` surface
   against docs.rs (don't assert from memory) and the LM Studio per-request
   stats shape against a live instance.
1. **Canon + capture** — `proxenos-context-canon` (JCS-first canonical form,
   msg/chain hashing, committed domain-separation vectors, property tests) +
   the capture tap.
2. **Corpus** — the five scripted cases across the roster; offline
   mutation-class analysis. **Kill point: if the scripted reference client
   cannot hold stable canonical prefixes here, G1's root kill criterion is
   already decided — record and stop.** Resolves open questions 2 and 3;
   informs 1.
3. **Delta protocol** — initiator + node bins on the spike ALPN: anchor/suffix,
   ack/NACK + retry ladder, in-protocol blob push, verification turns, the
   transcript store (LRU + TTL). Local (direct-path) correctness first.
4. **Fault matrix** — the six scenarios × ≥20 trials (G3), the eviction-cap
   trial (G4), under the aggressive verification-turn cadence.
5. **Measurement** — the disposable relay up (M1.1 stage-B pattern); dual-stack
   UDP block; netem profile on; baseline/delta paired replays at 32K and 100K
   context; repeat-attachment series; zstd A/B (question 6); direct-path
   comparison series; warm-cache H6 series. Gates G2/G5/G6.
6. **Decision + report** — findings memo mapping evidence → gates; the dated
   kill/keep call; keep ⇒ drafted spec section + ADR draft; kill ⇒
   parked-with-evidence memo. Relay torn down either way.

## Graduation path (keep outcome, decision-gated)

- **`proxenos-context-canon` graduates to `crates/`** on its own merits: the
  crate moves under the root workspace, SPDX headers + `version.workspace`,
  property tests intact; **blake3 enters `[workspace.dependencies]` at this
  point and is flagged as a new dep per convention** (zstd is already
  registered; no second flag). The canonical form's domain strings re-pin
  `-v0` → `-v1` in the drafted spec (rider, above).
- **The drafted inference/1 delta-capability section + ADR** enter review; a
  future byzantion phase decides binding. Nothing merges to trunk from the
  spike harness — initiator/node/capture/replay retire or demote to fixtures
  (the iroh-spike precedent: the real work starts fresh from the evidence).
- **The spike workspace stays quarantined until then** — the main gate never
  sees it.

## Deliverables

1. Client-serialization corpus (JSONL) with per-client mutation-class analysis.
2. `proxenos-context-canon` with property tests and normative-candidate
   documentation of the canonical form.
3. The spike protocol implementation in the quarantined workspace.
4. Evidence set (turn/fault JSONL) with reproducibility headers + a findings
   memo mapping evidence → gates.
5. Draft inference/1 delta-capability spec section (keep) or a
   parked-with-evidence memo (kill).
6. ADR draft (adopt/park/reject).
7. The deferred-ledger entries below, carried into `docs/future/` as needed at
   decision time.

## Deferred ledger (named reopening conditions)

1. **SSE response-path resume sequencing** — trigger: reconnect-resume demand
   or phone NE integration.
2. **Multi-node anchor stores / conversation affinity** — trigger: the
   inference/1 cross-node routing design that binds the delta capability
   (adjacent: `future/0033` §4's parked affinity design).
3. **Per-client quirk handling** — trigger: a strategically important client
   failing G1 thresholds (a quirk table is a deliberate, named exception —
   never a silent accumulation; G1's majority-rider is the kill boundary).
4. **Node transcript-store at-rest posture** (encryption at rest, retention,
   TTL defaults, per-peer partitioning) — trigger: inference/1 binding; **must
   resolve before any non-synthetic content flows.**
5. **Lemonade as an H6 backend** — trigger: `future/0031` lands an adapter
   (the KV slot-reuse observation that motivated H6 is Lemonade-recorded;
   re-run the H6 series there).
6. **iroh-blobs adoption for blob transfer** — trigger: the binding-time design
   (the spike's in-protocol push is deliberately minimal; iroh-blobs would be
   a new dep decision).

## Hard out-of-scope

Phone/NE code of any kind; cross-node model namespace; binding
`proxenos/inference/1`; seat/auth/RBAC beyond the existing admission gate;
response-path resume; multi-node routing; prompt templating, tokenizers,
retrieval, or embeddings anywhere near the initiator; Ollama-native API flavor;
any certificate-format interaction; any capability negotiation that would let
delta become mandatory.

## Verification (end-to-end)

- `cd spikes/context-delta && cargo build && cargo test` — compiles and tests
  outside the workspace gate (own root); the canon crate's property tests and
  committed domain-separation vectors pass.
- The workspace gate (`scripts/gate.sh`) stays green and **must not** see the
  spike: `cargo build --workspace` does not build `spikes/context-delta/`.
- Each milestone's `results/*.jsonl` shows its criteria computed at runtime;
  the gated measurement files carry the full reproducibility header; no
  evidence file contains an `Authorization` header or non-synthetic content
  (grep is part of the run script).
- The live fleet is untouched: no fsn1 config change, no membership/epoch
  change (the phone baseline stays `last_signed=13`), no production ALPN
  spoken by any spike binary.
