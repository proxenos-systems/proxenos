# DRAFT — `proxenos/inference/1` delta-capability spec section

**Status: DRAFT — nothing here binds.** This is deliverable 5 of the context-delta
spike (`context-delta-transport.md`, KEEP called 2026-07-14 — the findings memo is
[`context-delta-findings.md`](context-delta-findings.md), the adoption recommendation
is [ADR 0022](../decisions/0022-context-delta-transport.md), Draft). A future
byzantion phase decides whether to bind this capability; until that phase's PRD
ratifies this text against the then-current tree, every frame shape, field, tag
number, and reason string below is **indicative**. The semantics, however, are
**as-measured** — each section names the spike evidence that fixed it
(`spikes/context-delta/results/`), and a binding phase that changes a measured
semantic owes a reason.

Two rules from the resolved-decisions ledger are restated here because every other
paragraph depends on them:

1. **Full-body stateless is the mandatory baseline, forever** (ledger entry 1). Delta
   is a negotiated optional capability; a delta-capable peer MUST accept full-body
   requests forever, and no negotiation shape that could make delta mandatory is ever
   drafted — including here.
2. **Everything the initiator holds is a droppable cache whose loss costs bandwidth,
   never correctness** (ledger entry 2). The initiator stores hashes; the node stores
   bytes. This asymmetry is design law (the phone/jetsam deploy target), not tuning.

## 1. Canonical form (normative candidate)

The canonical form is the spike's `proxenos-context-canon` crate as-built
(`spikes/context-delta/canon/src/lib.rs`, graduating to `crates/` per the keep
outcome), with the domain strings **re-pinned `-v0` → `-v1`** per the PRD rider —
content hashes become wire-visible protocol the moment inference/1 binds them, so the
`-v1` pin is the one-way door this section exists to get right.

**Encoding: RFC 8785 JCS** (open question 1, closed by the corpus). Every hashed
structure serializes through one seam — JCS bytes of a `serde_json::Value`. The
corpus's mutation classes (field reordering, whitespace, base64 framing) all
collapsed under JCS with no need for deterministic CBOR's extra strictness; the
G1-root pass (48/48 steady-state, echo-match 1.000) is the evidence. Deterministic
CBOR remains the recorded alternative if a binding-phase reason emerges (smaller,
stricter); switching is a `-v2` event.

**Hashing (BLAKE3, 32 bytes, domain-separated):**

- Message hash: `b3("pxn-msg-v1" || JCS(canonical_msg))`.
- Chain step: `b3("pxn-chain-v1" || prev_chain || msg_hash)`.
- Genesis constant: `b3("pxn-chain-v1:genesis")` — a fixed 20-odd-byte derivation
  input that cannot collide with a 76-byte chain-step input.
- Chain heads are prefix-stable by construction: `heads[i]` anchors `msgs[..=i]`, and
  appending never changes an earlier head.

Committed test vectors pin all three (the canon crate's `tests/vectors/`); a vector
change is a canonical-form change and reviews as one. Re-pinning to `-v1` regenerates
the vectors once, at graduation.

**The canonical message** (`CanonMsg`): `role` + ordered content `parts` + tool-call
structure + positional tool-result linkage + `name` (verbatim when present).
Field-omission rules are part of the form: empty parts / empty tool_calls / absent
tool_ref / absent name are OMITTED — absent and empty are canonically the same thing.

**In the hash:**

- `role` (string, verbatim).
- Ordered content parts, each one of:
  - `{"t":"text","text":…}` — non-empty text verbatim.
  - `{"t":"blob","media_type":…,"blob":"<hex>"}` — a bytes-bearing part,
    content-addressed: `blob` is BLAKE3 of the **decoded** bytes, never the base64
    text, so encoding variants (padding, line wraps) collapse to one hash. Base64 is
    decoded leniently (padding optional, embedded ASCII whitespace stripped).
  - `{"t":"url","url":…}` — a remote reference, kept verbatim; the canonicalizer
    never fetches (structural rule, not a deferral).
  - `{"t":"opaque","raw":…}` — an unrecognized part type carried verbatim
    (JCS-normalized) so the chain stays computable; leniency notes catalog it.
- Tool calls as `{name, arguments}` with the wire's JSON-string framing removed
  (arguments parse and re-encode via JCS).
- Tool-result linkage as `tool_ref`: the **global ordinal** (transcript order,
  zero-based) of the tool call a `role:"tool"` message answers — the positional
  replacement for the wire's volatile `tool_call_id`.

**Normalized out:** whitespace, field order (JCS), base64 framing (decoded-bytes
hashing), client-synthesized message IDs and tool-call IDs (positional mapping),
`reasoning_content` and every other non-semantic field, and the
empty-vs-null-vs-missing content distinction (all collapse to "no parts"). The
`reasoning_content` exclusion is load-bearing and measured: wherever the backend
emitted reasoning, whole-message (verbatim) hashing died — reference system-edit
case 0/8, first owui long-text 0/48 — while this canonical form held; clients never
echo reasoning (M2, the H1 verbatim counterfactual).

**Envelope-side, never chained:** everything in the request body except `messages`
(model, temperature, max_tokens, stream flags, tool definitions, …). Anchors are
therefore model-agnostic: switching models mid-conversation reuses the same
transcript anchor.

**The system prompt — one open design choice, presented with its data.** The spike's
v0 posture keeps the system message IN the chain. The measured consequence (M2,
`system_edit_*` criteria): a client that mutates or edits `msg[0]` kills the entire
chain (longest common prefix 0 — full resend every turn for that client), while the
recorded **"sysout" variant** (system message excluded from the chain, carried
envelope-side; the node splices `envelope.system + reconstructed_history`) sailed
through the same case. The corpus found per-turn system-prompt mutation NOT to be
the norm (the reference and owui hold stable prefixes with the system message
in-chain), so in-chain is the safe default posture — but the sysout variant is the
better shape **if** the binding phase's wider client population mutates `msg[0]`
routinely. The binding phase decides on its corpus; both variants are
implemented-and-measured, and the choice is a canonical-form (`-v2`) event after
binding, so it must be made AT binding.

## 2. Negotiation

- **Advertisement, not probing.** A seat advertises the delta capability as an
  append-only string (indicatively `"pxn-delta/1"`) alongside its existing
  peer-to-peer pool-descriptor replication on the a2a control plane (ADR 0017
  decision 3 — pool visibility is peer-to-peer; nothing new enters the coordinator
  or the directory). A requester MUST NOT send delta frames to a peer that has not
  advertised.
- **Fail-loud backstop.** The delta request opener is a NEW `InfFrame` body arm
  (§3). A non-delta peer decodes an unknown oneof arm as an absent body — already a
  protocol error on the bound wire ("absent = protocol error",
  `crates/proxenos-mesh/src/inference.rs`) — so a mis-negotiated delta request fails
  loudly and the requester falls back to full-body. It can never be silently
  misread as a full body.
- **Downgrade is always live.** A delta-capable server accepts full-body forever
  (rule 1); a requester may stop using delta at any time with no handshake. The
  capability advertisement adds no obligation in either direction.
- **No version agility inside the capability.** `pxn-delta/1` names this whole
  section (frames + canonical form `-v1` + semantics); an incompatible change is
  `pxn-delta/2`, advertised beside it. The registry is append-only from birth, like
  every registry on this wire.

## 3. Frames (indicative mapping onto the bound `InfFrame`)

The bound `proxenos/inference/1` carries one prost `InfFrame` oneof per message,
tags 1–6 (`Header`, `Chunk`, `End`, `Progress`, `Refused`, `RespHeader`),
append-only from birth. Delta attaches as **new body arms + one appended field**,
never a change to an existing arm's meaning. Numbers below are indicative; the
binding phase assigns them against the then-current registry.

| Arm / field | Carries | Spike as-built it maps from |
|---|---|---|
| `DeltaHeader` (new arm, ~tag 7) | `{anchor?, request_head, candidate_anchors[], suffix_count, blob_pushes, zstd, verify}` — sent AFTER `InfHeader` (the envelope/pool/flavor header is unchanged and still gates the stream) | `TAG_REQ_HEADER` |
| Suffix payload | JCS bytes of `{envelope, suffix: [CanonMsg]}` — the canonical replacement for the HTTP body, riding the existing `Chunk*·End` request-body slot; the ONLY payload zstd may apply to | `TAG_SUFFIX` |
| `DeltaBlobPush` (new arm, ~tag 8) | `32-byte hash + media type + raw bytes`, binary, never compressed, `blob_pushes` of them following the suffix | `TAG_BLOB_PUSH` |
| `DeltaNack` (new arm, ~tag 9) | `{known_anchor?, missing_blobs[]}` — served INSTEAD of `RespHeader`, always before-first-byte | `TAG_NACK` |
| Ack (appended optional field on `InfEnd`, server→requester) | `{request_head, speculative_head?, stored_blobs[]}` | `TAG_RESP_END`'s `AckMsg` |
| Verification payload | full canonical transcript, uncompressed, following the suffix when `verify` is set | `TAG_VERIFY` |
| Divergence alarm | a new append-only refusal reason (indicatively `delta_divergence`) on the existing `Refused` arm — fail-loud, before-first-byte, never acked | `TAG_ALARM` |

Notes that ARE semantics (measured, not indicative):

- **The response path is untouched.** `RespHeader`/`Chunk`/`End` carry the backend
  response verbatim exactly as today; delta changes what rides requester→server,
  never server→backend or server→requester. Reconstruction happens BEFORE the
  existing dispatch path — the model rewrite, ingress header strip, credential
  attach, and before-first-byte-only failover are untouched downstream of it
  (the ADR 0017 invariants extend verbatim).
- **The ack rides the response `End` frame** so "ack ⇒ reconstructable" is granted
  only on successful completion — a non-success backend outcome carries no ack
  (M3 as-built). An old requester skips the unknown appended field harmlessly and
  simply never learns the ack (permanent full-body — correct, just unoptimized).
- **No request/session/app identifiers on any frame** (ledger entry 3). The
  bi-stream is the correlation. Anchors and candidates are content chain-hashes and
  nothing else; knowledge of a chain hash is knowledge of content already seen.
- **zstd applies to the suffix payload only and defaults OFF** (open question 6,
  closed: 0.997x on ~1 KB steady-state suffixes — below compression's useful floor;
  the knob exists for bulk resend paths, with the spike's small-window posture:
  window-log 18, decompress cap, level 3).
- Frame caps: the spike ran 16 MiB/frame + a 64 MiB decompressed-suffix bomb guard;
  the bound wire's existing 1 MiB chunking + 64 MiB collected-body cap subsume
  these at binding.

## 4. Request path, acks, and the retry ladder (as-measured)

**Anchor selection (initiator).** The initiator computes chain heads for the
outgoing request, picks the LONGEST acked prefix as `anchor` (none ⇒ full body),
and names `candidate_anchors`: ~8 exponentially-spaced acked heads below the anchor,
newest-first (~256 B). The candidates are what make a NACK's "last known chain"
computable at all — **ancestry is NOT derivable from opaque digests**, so without
initiator-named fallbacks the node could only ever answer "unknown anchor, resend
everything" (M3 as-built; the resolution of the PRD's open question 4).

**Per-turn integrity.** `request_head` (the chain head over the FULL request
transcript) rides EVERY turn; the node recomputes the chain over
`reconstructed_prefix + suffix` and refuses on mismatch — a 32-byte end-to-end
integrity check on every turn. Verification turns then only LOCALIZE divergence;
they never carry the integrity burden.

**Ack semantics.** An ack NAMES its heads: `{request_head, speculative_head?,
stored_blobs[]}`. On ack the initiator marks **every prefix head** of the served
request acked (the node stored the whole transcript, so every prefix is
reconstructable — and edited-history rewinds NEED the intermediate anchors), plus
the speculative head, and feeds `stored_blobs` into its acked-blob LRU. Hashes
only, throughout.

**Speculative extension.** The node extends the acked chain with its own completed
assistant response and names that head in the ack. IFF the client's echo of the
assistant message canonicalizes identically to what the node sent (echo-match
1.000 on the scripted reference; a mismatching client simply never matches and
degrades cleanly to `request_head`), the steady-state suffix shrinks to just the
new user message. This is where the 0.0067@32K wire ratio comes from.

**The retry ladder** (a pure state machine; M3/M4 as-built):

1. anchor + suffix → served, or
2. `DeltaNack{known_anchor}` → re-split at the node's named anchor → fuller
   suffix, or
3. `DeltaNack{known_anchor: none}` → full body, and
4. the **terminal rung: full suffix + proactive push of EVERY transcript blob** —
   "full body" is never self-contained, because the canonical form carries blob
   hashes, never bytes. The terminal rung cannot NACK.

`missing_blobs` at any rung adds those pushes to the next attempt. **Anchor + EMPTY
suffix is valid** (regenerate is an exact replay of the previous request — M2-bound,
M4-proven as `exact_replay_empty_suffix`). **Any acked-prefix anchor is servable**
(a GUI edit truncates + replays; the parent-pointer store gives it free — M4
`edited_history` 20/20).

**Fault transparency window.** A stream reset BEFORE the first response byte is
retried transparently by the initiator's pre-response ladder — the client never
sees it (exactly the endpoint philosophy's before-first-byte failover window,
which this capability inherits rather than reinvents). A genuine mid-stream fault
truncates client-visibly and recovers via the client's own retry — which is an
exact replay, i.e. anchor + empty suffix, converging in one turn (M4,
`mid_stream_disconnect` 20/20 + the three-chunk live leg).

## 5. Store policy (recommendations, with the bind-time precondition)

**Node transcript store.** Parent-pointer nodes keyed by chain head (each entry:
canonical message bytes + parent head), so any acked-prefix anchor is servable by
construction and a regenerate/edit's second child coexists with the first.
Reconstruction touches every ancestor, so interior LRU eviction cannot silently
break a hot chain. LRU + TTL on both the transcript and blob stores. Behavior at
cap and on flush is the measured NACK → ladder path (M4 `node_store_flush`
20/20): eviction degrades to resend, never to error.

**Initiator index.** Acked chain-heads + acked-blob hashes with LRU order and a
configurable cap — ≤100 bytes per tracked message effective, the measured G4
budget (the spike's accounting: 32-byte hash + 8-byte sequence + ~16 bytes map
overhead = 56 B/entry). At cap, eviction degrades to fuller/full resend
(M4/G4: a 24-turn conversation over an 8-entry cap + a rewind to a long-evicted
prefix — every turn served, 606 evictions, zero errors). The budget is set by the
phone deploy target and is not relaxed because desktop has headroom.

**Recommended defaults at binding** (from the measured runs; the binding phase
re-derives numbers for its hardware):

- Node stores: LRU + TTL, sized so a steady multi-conversation working set stays
  resident across a session (the spike never pressured a realistic multi-tenant
  size — single-node scope); TTL conservative (hours, not days) until the at-rest
  posture below is resolved.
- **Per-peer partitioning, not content-global dedup.** Knowledge of a chain hash is
  knowledge of content already seen; a content-global store would let one peer's
  anchor hit confirm another peer's content. Nothing measured requires the dedup;
  partition by requesting peer until a real need argues otherwise.
- Verification-turn cadence (open question 7): **off in production, on under a
  debug flag and during client qualification.** The per-turn `request_head` check
  is the always-on integrity guard (32 bytes, every turn); the full verification
  turn (a complete transcript upload) earned zero true divergences across 140
  mock + 7 live fault trials and every measurement run at cadences 1–3 — it is a
  qualification oracle, not a runtime necessity.

**The bind-time precondition (deferred ledger 4 — MUST resolve before any
non-synthetic content flows).** The node transcript store is **plaintext user
content at rest on a node** — a surface no production Proxenos component holds
today. The spike ran synthetic conversations only. Encryption at rest, retention,
TTL defaults, and the partitioning decision above are an inference/1-binding
design question that this draft names loudly so it cannot ship silently: **binding
the delta capability without resolving the at-rest posture is a spec violation,
not an oversight.**

**Blob transfer (deferred ledger 6).** The spike's in-protocol push is deliberately
minimal and measured-sufficient (a 1.5 MB re-attached image collapses to a 32-byte
ref, worst ratio 0.00059). Adopting `iroh-blobs` instead is a binding-time design
question and a new-dep decision; nothing here presumes it.

## 6. Engineering notes for the binding phase (run-surfaced)

- **A custom quinn transport config does NOT inherit iroh's default keep-alive** —
  long LLM prefill silences an idle connection into a kill. Set keep-alive
  explicitly (the spike rode 2 s) whenever windows are customized (M5
  run-surfaced fix).
- The spike's flow-control posture (stream rx 64 KB / conn rx 256 KB) is recorded
  in every evidence header and worked under all series; token streams need a few
  KB/s, and the full-resend fallback taking extra RTTs is exactly the case where
  nobody cares.
- Loopback body caps bite before mesh caps: a 2 MiB default HTTP body cap 413'd a
  two-image multimodal history in rehearsal (raised to 64 MiB in the spike; align
  the ingress cap with the mesh collected-body cap at binding).
- Evidence/telemetry labels derived from content hashes, never identifiers — the
  spike labeled sessions by first-message hash prefix; the discipline carries.
