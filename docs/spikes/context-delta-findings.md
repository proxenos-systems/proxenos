# Context-delta spike — findings memo and the kill/keep call

**The call: KEEP — recorded 2026-07-14.** The PRD's decision date is 2026-07-31
([`context-delta-transport.md`](context-delta-transport.md)); the evidence completed
seventeen days early and the remaining runway is buffer. Every numeric graduation
gate PASSED with the margins tabulated below; no kill criterion fired or came close.
Graduation (the canon crate to `crates/`, the drafted capability into review) and any
trunk merge follow operator sign-off of [ADR 0022
(Draft)](../decisions/0022-context-delta-transport.md) — nothing binds from this
memo. The drafted spec section is
[`context-delta-spec-draft.md`](context-delta-spec-draft.md).

This memo is deliverable 4: the evidence→gate map (verified against
`spikes/context-delta/results/*.jsonl`, not restated from commit messages), the
honest residuals, the open-question resolutions, and the operator-requested
competitive-landscape section.

## Evidence → gates

| Gate | Criterion | Result | Evidence |
|---|---|---|---|
| **G1 root** (H1) | scripted reference ≥99% steady-state anchor hits | **PASS** — 48/48 steady-state, echo-match 1.000; owui-api 0.992 overall | `M2.jsonl` (final RunRecord) |
| **G1 GUI tier** (H1) | ≥2 of ≥3 GUI clients ≥90% | **PASS** (3/3 captured 2026-07-15; owui **1.000**, Cumbersome **0.950**, Liquid Apollo **0.526** — Apollo below-threshold, cataloged: a sliding context window; ≥2/3 clears) | `M2.jsonl` (`g1_gui_tier_ge_90_for_2_of_3`, PASS) |
| **G2** (H2) | steady-state wire ≤5% of stateless at ≥32K, relay-forced; repeat-attachment ≤1% | **PASS** — ratio **0.0067 @32K** (7× under the gate), **0.0022 @100K**, repeat-attachment worst **0.00059** (a 1.5 MB re-attached image → a 32-byte ref, no re-push) | `M5.jsonl` (final RunRecord), `M5-turns.jsonl` |
| **G3** (H3) | 100% convergence, zero divergence, six scenarios × ≥20 trials, verification oracle | **PASS** — **140/140** mock trials (7 scenarios × 20, incl. a bonus node-restart scenario) + **7/7** live spot-checks, ZERO divergence, under the most aggressive cadence (verify-every-1) | `M4.jsonl`, `M4-faults.jsonl`, `M4-live-faults.jsonl` |
| **G4** (H4) | initiator state ≤100 B/tracked message; eviction degrades to resend, never errors | **PASS** — ≤100 B/msg effective (56 B/entry accounted); capped index (8 entries over 24 turns + a rewind to a long-evicted prefix): every turn served, 606 evictions, zero errors | `M4.jsonl` (`g4_*`) |
| **G5** (H5) | median TTFT gain ≥500 ms @32K on the cellular relay profile; gain ≥ prediction − 25% | **PASS** — **+900 ms @32K** (baseline 1514 → delta 621 ms; naive prediction 569 ms — measured EXCEEDS it); +2844 ms @100K recorded (prediction 1767 ms). Prediction check recast one-sided — see residuals | `M5.jsonl` |
| **G6** (H6, observational) | report backend prefill deltas | backend prefill **2203 → 54 ms** on a byte-identical replay (LM Studio KV prefix reuse — the H6 hypothesis, live) | `M5.jsonl` |

Milestone verdicts: M0 PASS · M1 done · M2 **PASS** (G1 root PASS; the GUI tier
completed to PASS on 2026-07-15 — see "The GUI corpus" below) · M3 PASS (21/21; live
48/48 steady-state anchors, spec-hit 66/66) · M4 PASS (both RunRecords, 21 criteria
each) · M5 **PASS on all 18 criteria of the final RunRecord, zero deferrals**.

**Kill criteria:** none fired. The G1-root kill point (the cheap early one) was
survived decisively at M2; no quirk table exists for ANY client (the majority-rider
never came into play); every G3 divergence count is zero; G5 realized latency, not
just bytes.

## The GUI corpus (G1 tier completed 2026-07-15)

The GUI tier was a PARTIAL deferral at the M6 close (1/3 clients — `open-webui-api`
0.992). Three GUI clients are now captured over the OpenAI-compatible loopback tap
(operator-driven, iOS on LAN), and the tier **PASSES**: 2 of 3 clear ≥90% (owui
1.000, Cumbersome 0.950; Apollo 0.526 below-threshold, cataloged). The per-client
behavior catalog — each a real mutation-class datum for the binding phase:

- **Cumbersome (iOS 1.57.0) — the anchor-friendly full-history client.**
  Long-text steady-state **0.950** (one miss: an auto-title-generation interstitial
  request the app fires on a new chat — a catalogable GUI behavior). Full transcript
  growth, so anchoring works turn-over-turn. Edit **rebuilds a longer tail** (edit at
  msg 4, tail regenerated); image re-attach **collapsed to 1 blob across 5
  occurrences**; system-prompt edit changed the chain mid-conversation (v0 breaks,
  the sysout variant survives — the open-question-3 datum on a real client). **No
  regenerate affordance** (edit doesn't re-send; "Ghost/Write" *synthesizes a user
  message* — a distinct mutation class, and it produced an anomalous back-to-back
  `assistant, assistant` pair).
- **Liquid Apollo (iOS 2.2.3) — the sliding-window client (the one below threshold).**
  Pins a system prompt at msg 0 and runs a **~24-message sliding context window**:
  once full (~turn 12) only the system prefix anchors, so long-text steady-state is
  **0.526** (auto-tagged `prefix_break`). **This is why delta being ineffective for
  Apollo is fine — it is also unnecessary:** a windowed client caps its transcript
  size and never sends the large, unbounded histories delta targets. The population
  that benefits from delta is exactly the full-history clients (Cumbersome, owui, the
  reference). Apollo's edit **truncates and replays** (the opposite of Cumbersome's
  rebuild — a clean cross-client contrast); it has **no regenerate** ("forking" keeps
  the latest response); its system-prompt edit changed mid-conversation cleanly; and
  it **cannot forward attachments** over the OpenAI endpoint (photos unsupported,
  PDF bytes dropped from the request body — a per-client limitation).
- **Chatbox (iOS) — excluded, recorded.** Chatbox only offers **Ollama** for
  arbitrary IP:port endpoints, so it is an Ollama-native client for our purposes —
  **out of scope** for the OpenAI-compatible corpus and **not worked around** (a named
  spike non-goal). This exclusion is exactly the evidence the deferred Ollama-flavor /
  port-11434 decision wants (`future/0041` Track-C): a concrete data point that a
  mainstream iOS GUI client forces Ollama for custom endpoints.

**A measurement correction, flagged (as-built-beats-staged).** Completing the tier
surfaced a methodology inconsistency in the `analyze` bin: it computed each GUI
client's "steady-state rate" by folding over **all** cases — including
`edited-history`, `regenerate`, and `system-prompt-edit`, which are *designed* to break
the chain and are already scored by their own criteria — while the reference G1-root
rate uses the **long-text** case only (the PRD's "turns 3+ over a 50-turn
conversation"). The fold mis-defined "steady state" and penalized clients with rich
mutation captures (Cumbersome's flawless long-text 1.000 read as 0.838). The bin now
computes the GUI rate on long-text, consistent with the reference and the PRD; Apollo
still fails (0.526 — the sliding window is real, not a metric artifact), confirming the
fix corrects the measurement rather than forcing green.

**Synthetic-only hygiene, enforced.** Two multimodal captures used real content (an
Apollo condo PDF, a Cumbersome camera-roll photo). Both were **purged** from the
evidence (structural findings — the blob-collapse — were extracted first and recorded
above; no real content remains; `check_evidence.sh` clean). GUI multimodal evidence
should use a synthetic image; the blob-collapse property is nonetheless established
(Cumbersome, before purge; the scripted reference and M5 attachment series).

## Honest residuals

- **The G5 prediction check was recast ONE-SIDED (operator-ratified 2026-07-14).**
  The staged two-sided ±25% band mis-fires exactly when TCP slow-start rounds make
  delta OVER-deliver (the ~150 KB baseline uploads pay slow-start rounds over the
  70 ms-RTT path that the serialization-only `bytes_saved / link_rate` model
  doesn't count). The recast check (`g5_gain_ge_prediction_minus_25pct`) guards
  what the PRD's stated intent was — under-realization ("if bytes drop but TTFT
  doesn't, the bottleneck is elsewhere"). **The first M5 RunRecord retains the
  two-sided FAIL as append-only history**; the recast is flagged again in ADR 0022
  per the as-built-beats-staged rule.
- **The relay tax is worst-case-ish.** Steady-state relayed TTFT 621 ms vs 329 ms
  direct under identical shaping — but the spike relay was EU (fsn1-region) with
  both seats US-LAN; a region-local relay shrinks the gap. Recorded in the eval
  notes; do not read the 621/329 split as the product's relay overhead.
- **M4 ran seven scenarios, not six** — the PRD's six plus a node-restart bonus
  (redial + fresh store ⇒ NACK ⇒ full resend; exercises dead-connection detection
  none of the six covers).
- **A handful of early mislabeled/failed turn records remain in the evidence
  files** as append-only history (the M5 label-shadowing driver bug and the M2
  first-pass criteria encoding wrong protocol expectations — both explained in the
  respective commit bodies). Same for `M5.jsonl`'s first RunRecord (the two-sided
  FAIL) and `M2.jsonl`'s two early FAIL records.
- **A count slip in the M5 commit subject:** it says "PASS on all 19"; the final
  RunRecord evaluates **18** criteria (20 distinct criterion IDs exist across the
  two RunRecords, counting the retired two-sided band and a renamed G6 carrier).
  The evidence file is authoritative; the commit subject stays as history.

## Open questions — how each resolved

1. **Canonical encoding: RFC 8785 JCS.** Every corpus mutation class collapsed
   under JCS; CBOR's strictness bought nothing the evidence needed. The encoding +
   field set are the spec draft's normative core (its §1), domain strings
   re-pinned `-v1` per the rider.
2. **Semantic field set:** as the canon crate's v0 posture, now evidence-backed —
   IDs (message and tool-call) are volatile and normalize out positionally;
   `reasoning_content` exclusion is load-bearing (verbatim hashing died 0/8 and
   0/48 where reasoning appeared; the canonical form held).
3. **System-prompt volatility:** a system edit kills the in-chain (v0) chain
   (lcp 0) while the envelope-side "sysout" variant held. The corpus found
   per-turn `msg[0]` mutation NOT to be the norm, so in-chain stays the default;
   the sysout variant is a measured, implemented option the binding phase decides
   with its wider corpus (spec draft §1 presents both with the data).
4. **Ack/NACK mechanics** — the spike's biggest design output beyond the PRD:
   `candidate_anchors` (~8 exponentially-spaced acked heads) in every request
   header, because ancestry is NOT derivable from opaque digests — without
   initiator-named fallbacks a NACK could only say "resend everything";
   `request_head` on EVERY turn (a 32-byte end-to-end integrity check; verification
   turns only localize); acks NAME `{request_head, speculative_head,
   stored_blobs}`; the initiator marks ALL prefix heads acked (rewinds need the
   intermediates); the terminal ladder rung is full suffix + push of EVERY
   transcript blob (full-body is never self-contained — the canonical form carries
   hashes, never bytes). Speculative extension works live: the reference client's
   echo matched at 1.000, collapsing steady state to just-the-new-message.
5. **Node store policy:** parent-pointer store keyed by chain head (any
   acked-prefix anchor servable by construction — GUI edits and regenerates come
   free; interior eviction can't silently break hot chains), LRU + TTL on both
   stores. Recommendation, incl. per-peer partitioning over content-global dedup
   and the at-rest bind-time precondition: spec draft §5.
6. **zstd: default OFF.** 0.997x on ~1 KB steady-state suffixes — below
   compression's useful floor. The knob survives for bulk-resend paths.
7. **Verification cadence:** off in production, on under a debug flag and during
   client qualification. Zero true divergences across 140 mock + 7 live trials and
   every measurement run at cadences 1–3; the per-turn `request_head` check is the
   always-on integrity guard.

**The bind-time precondition, restated loudly (deferred ledger 4):** the node
transcript store is plaintext user content at rest — a surface no production
Proxenos component holds today. At-rest posture (encryption, retention, TTL,
partitioning) MUST be resolved before any non-synthetic content flows. The spec
draft carries this as a spec-violation-if-skipped clause, not a recommendation.

## Competitive landscape (cursory, 2026-07-14)

Operator-requested: is hash-anchored context-delta transport currently done — or
structurally cheap — for the two products closest to Proxenos's mesh functionality?
Cursory web pass (official docs/blogs, dated citations); depth caveats at the end.

**LM Link + LM Studio.** LM Link (LM Studio 0.4.16, 2026-06-04, request-gated
preview) is LM Studio's remote-access mesh — and it is literally built on Tailscale
(`tsnet` userspace WireGuard; per-user mesh; LM Studio's hub does discovery only).
Its advertised integration surface is the stateless OpenAI-compatible local server:
full transcript re-sent every turn, images inline base64; no delta, dedup, or
content-addressing appears anywhere in the LM Link material. **The important
landscape fact sits one layer down:** LM Studio already ships server-held
conversation state at the API layer — `/v1/responses` with `previous_response_id`
(0.3.29), Open Responses compliance with cached-vs-new token counts in `usage`
(2026-01), and a native stateful-by-default `/api/v1/chat` (0.4.0, 2026-01-28: the
server stores the thread, the client continues by ID with only the new message).
That is the OpenAI-Responses model, not the hash-anchored model: anchors are
**server-assigned opaque IDs**, not client-computed content hashes — no verifiable
resync contract, no full-resend-fallback story, undocumented retention, and no
content-addressed attachments. Whether LM Link routes remote-model traffic through
those stateful semantics (which would already make its mesh leg suffix-only) is
undocumented — the one genuinely open question a deeper pass could answer. They
control both ends of their link, so upgrading opaque IDs to content-derived anchors
would be an incremental schema change to an API they own: structurally cheap, but
every product signal says their statefulness exists for developer ergonomics and
KV-cache reuse, not wire or integrity properties.

**Aperture by Tailscale.** Aperture (public beta 2026-04-23) is Tailscale's AI
gateway: a tailnet-only reverse proxy between LLM clients and hosted providers,
whose value is governance — identity instead of API keys, spend quotas, logging,
PII hooks. On the wire it is a minimal-mutation pass-through (parses the model
name, injects provider auth, reconstructs SSE only for metrics); it holds no
conversation state and does **no** caching, dedup, delta, or content-addressing of
LLM payloads. One suggestive detail: it already computes "conversation
fingerprints" to group agent turns for observability — it recognizes the
repeated-prefix structure of the traffic, and uses that knowledge for debugging
only. Structurally, a proxy-side transcript store would be easy on their server
end, but their clients speak stock provider protocols (their new CLI wrapper is
the embryo of an owned client), and a delta win would be confined to the
client→gateway leg since the upstream provider still needs full bodies. Every
observable signal points at governance, not transfer efficiency.

**The wider pattern.** No mainstream LLM API layer ships client-computed,
content-hash-anchored transcript deltas with a full-resend fallback. What ships
falls into three buckets: server-side compute caching (Anthropic `cache_control`,
OpenAI automatic prompt caching — cuts prefill cost, wire bytes unchanged);
server-held conversation state (OpenAI Responses, LM Studio above — removes
re-transmission by changing the API contract to opaque server handles, with no
content verification or principled resync); and server-held referenced resources
(Gemini `cachedContents`, Files APIs — server-minted IDs for static blobs, not a
growing verified chain). The distinction the spike's design occupies — the wire
transfer is verifiable, content-addressed, client-anchored, and degrades to
stateless with zero correctness cost — is empty in shipped product as far as a
cursory pass can see. (Sources and dated citations: the research notes behind this
section; key ones — lmstudio.ai/docs/lmlink + /docs/developer/rest/stateful-chats +
/blog/0.4.0; tailscale.com/docs/aperture/how-aperture-works +
/blog/aperture-public-beta; ai.google.dev/gemini-api/docs/caching.)

**Depth caveat:** this is a cursory documentation pass, not a protocol audit —
nobody's wire traffic was captured and no source was read beyond public docs. The
one question worth a deeper session if the landscape matters to a product decision:
where LM Link's thread state lives when the serving model is remote.

## What KEEP means (decision-gated, per the PRD's graduation path)

- **`proxenos-context-canon` graduates to `crates/`** on its own merits: root
  workspace membership, SPDX headers, `version.workspace`, property tests intact;
  **blake3 enters `[workspace.dependencies]` at that point** (flagged as a new dep
  per convention; zstd is already registered); domain strings re-pin `-v0`→`-v1`
  with a one-time vector regeneration.
- **The drafted spec section + ADR 0022 enter review**; a future byzantion phase
  decides binding. Nothing merges to trunk from the spike harness — initiator /
  node / capture / replay retire or demote to fixtures.
- **The spike workspace stays quarantined until then**; the main gate never sees
  it.
- **The deferred ledger carries forward by name**: (1) SSE response-path resume;
  (2) multi-node anchor stores / conversation affinity; (3) per-client quirk
  handling (trigger: a strategically important client failing G1 — no quirk table
  exists today); (4) **the at-rest store posture — the bind-time precondition**;
  (5) Lemonade as an H6 backend; (6) iroh-blobs for blob transfer. (The G1 GUI tier,
  a bind-time qualification gate at the M6 close, is now DISCHARGED — 3/3 captured,
  PASS; see "The GUI corpus" above. The binding phase inherits the per-client
  behavior catalog, not an open gate.)
- The H2/H5 numbers feed `future/0046`'s relay-tiering revisit as recorded
  evidence (the economics framing stays recorded-not-decided; byzantion/phase-8
  owns it).

Infra: the disposable relay (`delta-spike.relay.proxenos.systems`, Hetzner, spike
software root under `AllowDevSoftware`) was created, served the M5 window, and was
TORN DOWN within the milestone; its DNS record was removed 2026-07-14 — nothing of
the spike's infrastructure remains. The production fleet was never touched (epoch 13
throughout; never fsn1).
