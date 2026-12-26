# gortyn/phase-4 threat-model review — 2026-09-17

> **Status:** recorded. A LIGHT, design-level pass over the first full draft
> of the [gortyn/phase-4 PRD](phase-4-mesh-agent-forwarding.md), run **before
> the `proxenos/agent/1` wire froze** — nothing in the phase is built. Eight
> independent read-only reviewers, single-vote, no refutation round (the
> review-conduct rule: light at design, heavy once at code-complete — the
> heavy review is gortyn/4.2's ship gate). Four structural lenses: **(a)** the
> key-holding seat, **(b)** the dialing seat, **(c)** the wire, **(d)** the
> approval surface, disclosure, the hard-requirement blocks and
> organization-ceiling compatibility. Four attacker lenses: **(e)** a
> compromised dialing seat that is a named requester, **(f)** a hostile
> sandbox on an honest dialing seat, **(g)** a malicious relay or on-path
> party, **(h)** a fleet member that is not a named requester, and a same-uid
> process at the host door. Every finding carried a concrete scenario and the
> smallest change that closes it; each is dispositioned below and the PRD text
> now carries the result. Four findings reached the operator because they
> touched text he had ratified; his rulings are recorded with them.
>
> **Process note, stated rather than hidden:** lenses (e) and (f) first read
> the STALE 217-line carve-out from the main checkout instead of the draft in
> the docs worktree (a relative path resolved against the wrong tree). Their
> first reports largely re-derived decisions the draft already made — which is
> corroboration, not review — so both were re-run with the path pinned; the
> findings cited below as (e) and (f) are from the re-runs unless marked
> *(first run)*.

## What holds

Confirmed independently, several times over: the requester is structurally
from the connection and no wire field reaches it; an empty or ambiguous
resolution fails closed; `self_dial` is refused before any verdict and the
rig grant with `allow_self_requester = true` genuinely discriminates the
guard; a counted spend is exactly-once and cancellation-proof (the signing
producer's one-detached-task ownership); retention asking `covered` rather
than `verify` is right, and key-granular retention with the write-site guard
is the right shape — walked against a stale set, an expired record, a
class-window excess, a prompt-marked record, an exhausted budget, a partial
omission and another requester's record, no disagreement between the sweep
and the per-request verdict releases a signature beyond the PRD's stated
residuals; there is no posture inversion in retention (records are written
only on ALLOW, so the ssh door's `audit`-harsher-than-`on` case cannot arise);
opening a fresh connection per request, or touching only never-recorded keys,
buys a revoked requester nothing; a sandbox without tag 29 has no path to the
mesh at all; the open frame's daemon-filled fields are canonical-form checked,
so no control or bidi text crosses that way; the flags word cannot force a
SHA-1 signature; the frame-cap arithmetic is right (a maximal request is
262,152 bytes); the audit appends collide with nothing; the QUIC Initial does
expose the ALPN; framed-not-raw is what makes a typed refusal and a progress
arm possible at all; 0-RTT stays banned; the template's composer, diff and
naming questions are sound.

## Findings that changed the design

Severity is the reviewer's; every one is FOLDED unless marked otherwise.

| # | Lens | Sev. | Finding | Disposition in the PRD |
|---|---|---|---|---|
| 1 | a, h, e | High | **Four local posture behaviours at five code sites need separating.** `signing_verdict` signs unevaluated at `off` and signs on an advisory denial at `audit`; the door's `keys()` is empty when the posture does not evaluate; `Coverage.advisory` is set separately before `driver.next` and at `pending.answer`. The empty key set alone fails closed under enforcement; the two advisory inputs bypass the sign pre-check and identities filter respectively. `off` is the fleet default, where fail-open makes G5 GREENER | Decision 4: enforcement is a property of the requester TYPE; P4-16/17 discriminate the two verdict branches with a covered key and disallowed context, the sign pre-check, and the empty-versus-unfiltered identities faults independently; P4-55's `off` leg asserts a non-requester refusal |
| 2 | g | High | **A forced re-stream strips the destination proof.** The proved destination is per-CONNECTION state; the inherited dial-leg discipline re-opens a stream within one request; a fresh stream reaches K with no verified bind, so a request bound to a refused destination is judged UNBOUND and allowed under `allow_unbound_destination` | Decision 2: one local connection ↔ one stream FOR LIFE, a dead stream closes the local connection, never re-streamed; stale fall-through only when opening a stream for a NEW local connection (P4-39, P4-44) |
| 3 | b, f | High | **Session-binds never crossed.** The untouched driver answers a bind locally, so K's bind state would be permanently empty, the destination dimension vacuous across the tenant, and `git push` (the session-bind channel) servable only under `allow_unbound_destination` — the opposite of the operator guidance | Decision 5 + P4-37: the crossing set is explicit (identities, sign, session-bind), K's reply is the client's reply; decision 6 reworded (what never serves is an `is_forwarding` bind); P4-19 pins a destination-bound record with `allow_unbound_destination = false` serving that flow |
| 4 | e, f *(first run)* | High | The wire was not LOCKED to raw bytes + re-parse at K; a latency-driven build could forward parsed context, and nothing NUMBERED made K re-run the protocol hygiene | Decision 2 ("only raw agent-protocol messages cross") and P4-19: K runs its own phase-3 connection state per stream; three pins, including an unverifiable bind refusing at K and `bind_session_mismatch` at K whatever the dialer did |
| 5 | b | High | **The forward target was never required to be inside the checked capability's set**, and the empty set is the lattice bottom — a check written with an empty requested set passes against ANY held forward capability, so a K1 capability could open a door to K2 | Decision 5, P4-34/35: the checked value is exactly `AgentForward{[the target]}`, at create and per request; the K1/K2 refusal is pinned at both |
| 6 | b | High | **Startup re-issuance silently undoes a revocation** of the host door's capabilities, and grows `capability.issued` per boot | DISSOLVED by the Codex-round ruling Q04 (2026-09-17): no daemon issuance — the owner arms the door with a User-bound pair through the ordinary issue door; nothing re-mints, so a revocation holds across restarts by construction (decision 14, P4-49) |
| 7 | b | Med-High | "Owner-bound" has no owner on a fresh seat; creating one from the daemon is a documented trap and refusing startup deadlocks | DISSOLVED by ruling Q04: the owner must exist to arm, so no daemon path ever needs an owner at startup; an unarmed door refuses `capability_denied` with a WARN naming the arm step (P4-49) |
| 8 | c | High | "Strictly sequential" was a property, not an enforced rule, and the broker's bind/taint state is order-dependent | The state-machine paragraph + P4-4: a `request` while one is pending ends the stream before a verdict for that SECOND request; any spend already made for the first remains spent |
| 9 | c | Med | `AgentFrame` mixed both directions with no legality rule; an unknown `oneof` arm decodes as ABSENT under prost, so making it fatal foreclosed every future frame type | Arms annotated by direction and state; progress is legal both idle and pending after acceptance; an unrecognized body after acceptance is ignored and resets no timer; an absent decision body is fatal. The open has no oneof body: its missing/invalid correlation id refuses `malformed` |
| 10 | c, h | Med | The shared `coord` reader's cap is a fixed 4 MiB constant, and the open frame — reached by ANY member before membership is resolved — shared the 256 KiB cap | The agent module's own reader; `AGENT_OPEN_MAX_LEN` 1 KiB on the first frame (P4-3) |
| 11 | c, h, a | Med | The "per-peer" bound was per-connection in practice, connections per peer are uncapped, and no daemon-wide bound existed (nine peers multiply any per-peer cap into the operator's key custody) | Decision 2 "bounds before any verdict"; P4-7 (per PEER, across connections, plus a serving-connection cap), P4-26 (a daemon-wide pending-sign cap), P4-45 (a per-door cap on the dialing seat) |
| 12 | c | Med | An accepted-but-idle stream was unspecified; keepalive pingers exist only on presence connections and the idle timeout is per CONNECTION, so "open early, sign late" would not survive the mesh | Progress runs from ACCEPTANCE until the stream ends (P4-8); the "which comment is wrong" premise corrected — both may be locally true |
| 13 | h, e, f | Med | **Refusal rows are a remote-rate write into an append-only chain** (one process-wide writer): ~40 wire bytes per permanent row at open, and unlimited no-spend refusals inside one accepted stream; the stale-set suppression's own rationale assumed every caller was local | Decision 8 + P4-27: a per-(peer, reason) budget with `suppressed` rolled up and explicit scalar presence; the test holds both bucket keys fixed. Never an ALLOW, never a row for a request that spent a use |
| 14 | a, h | Med | The drafted open-time gate used `covered_signing_keys`, which is EMPTY for a requester whose only record is prompt-marked — refusing its open, hiding the `identities_withheld` signal, and foreclosing the cross-seat prompt decision 1 exists to enable | P4-15: refused iff NO record names the requester, prompt-marked included; seat faults under their own reasons. RATIFIED by the operator with this predicate |
| 15 | a | Med-High | The seam did not make cached authority inexpressible (`request` took no `peer`); `covered_signing_keys` reads the LIVE handle and `verify_against` pins membership only | The seam takes `peer` per request; "the session holds no resolved requester"; the `_against` sibling named; decision 3 says which set is pinned |
| 16 | a | Med | One upstream agent connection per stream was not normative, and descriptor pressure is the incentive to pool — OpenSSH keeps bind state per agent connection | Decision 2 + P4-22 |
| 17 | e | High | Revocation by NARROWING a record is never swept (retention ignores kind, user and destination), and the in-flight residual was N-fold at a prompting upstream | One pending upstream sign per requester seat (P4-26); decision 7 residual iv restated; the disclosure says narrowing closes nothing |
| 18 | e | Med | Unbounded — and up to 64 concurrent — human prompts at K's upstream from one named requester | Decision 12: proxd sign requests reach the upstream singly per requester seat (an upstream's own prompt may outlive the request that raised it — a stated residual); a counted record bounds the total (a declined prompt spent its use); the local off switch is named; the back-off is a NAMED deferral with phase 3's G8 |
| 19 | g | Med | A counted budget burns from an UNAUTHENTICATED network position (drop the uniquely-sized progress frames → gap timeout → retries spend), and the dialer would have blamed K's upstream | Decision 11 ("a budget bounds what can be signed, never availability"); `peer_unreachable` / `stream_lost` instead of `upstream_*` (P4-42) |
| 20 | g | Med | A relay can make G5 pass or fail falsely — the subtracted RTT is advisory telemetry, and a forced relay path starves the sample | Evidence plan: direct-path samples, an independent RTT cross-check, instrument fault ≠ ruling |
| 21 | d | Med | The approval-surface block answered "no signed format changed" and skipped "changes what a human authorizes": a requester row renders a seat name only, and the cited "any principal" text is the SUBJECT row | The block rewritten as a NAMED ACCEPTED GAP with its closure and three carrying duties |
| 22 | d | Med | Release-note disclosure of inert→live requester rows has no instrument | P4-28: `serve_agent` WARNs the rows going live at startup and on changing installs |
| 23 | d | Med | Five streams or steps had no inventory row (the host door's capability rows, the supervisor's served-key records, the config values, key comments' custody, daemon logs) | Data inventory and custody table extended; the "never payloads" promise extended to logs |
| 24 | d | Med | The first daemon-initiated issuance did not name its requestor | Superseded by ruling Q04: issuance is the owner's session's; the one attribution that remains kernel-side is the door's per-request CHECK with no calling session (`Requestor::Kernel` on that row) |
| 25 | b, h | Med | 0600 alone is not the uid boundary (bind-then-chmod window; no peer-uid check; parent directory; stale and leftover sockets; a silent `AddrInUse` clear) | Decision 14 socket hygiene; P4-48, P4-51 |
| 26 | b, h | Med | `enable --identity-agent` had no tie to the door; a live line REPLACES the operator's agent for `.mesh` hosts; a same-uid process can turn the door on | The flag refuses unless the forward key is set; the replacement and the config-write trust statement are in decision 14, the docs item and the disclosure |
| 27 | f | High→Med | A forwarding sandbox has a write channel into ANOTHER seat's fleet-readable chain (`user`, `namespace`), and the agent-forward door is an off-box path that is not egress | Threat model and Audit name both: the strings are requester-chosen, not proved identities. Their per-value size is bounded; the refusal-row budget limits no-spend refusals, not ALLOW or spent-request rows, so it is not an overall channel-rate bound — a named requester's served rows and the close rows of its request-carrying streams are an unbudgeted append path by decision 8's stated concession. The invariants delta gives both the CLAUDE.md egress headline and the full invariant their one exception |
| 28 | f | Med | Tag 29 scopes which SEAT, not which keys — decision 10's "per-sandbox control" overstated it | Decision 5 reworded; a key axis is a named deferral on the `allow_writable_binds` precedent |
| 29 | f | Med | The sweep is connection-granular and a dialing seat's doors share one cached connection — revoking one key drops siblings' streams | Decision 7 residual vi, stated (the `proxenos/ssh/1` precedent) |
| 30 | a, d, e | Low-Med | The slot: cross-SEAT misattribution under fleet-readable rows; the must-ignore argument named the wrong mechanism; an absent slot had no meaning under a future principal-bearing profile; absence was overloaded | Decision 9: `peer_attested_*`, scoped by the row's own peer uuid, never joined across seats; the record's fail-open rule cited; the forward rule for an absent slot; sandbox doors always send it (P4-37) |
| 31 | b, f | Med | Dialed rows would report a verdict that never ran (`advisory = true`, `key_covered = false` on served signs) — or, under the other reading, every forwarded sign would refuse locally on a seat at `on` | P4-36, pinned on a dialing seat at `on`; the three fields empty on dialed rows |
| 32 | c, e | Low | `correlation_id` did not support "joins are exact"; a `malformed` row could carry attacker bytes | Record only canonical ids. Normalize requester R and serving seat K from audit-source identity plus direction, then match candidate request rows on (R, K, correlation id, `request_index`); raw peer fields name opposite seats. Reused correlation ids still make matches ambiguous: uniqueness is not required by the wire |
| 33 | c | Low | Inner-message faults are connection-fatal in the local driver; on the mesh that would take a peer's other streams down | State machine + P4-6 |
| 34 | c | Low | "No code path offers 0-RTT" was not observable from a test | P4-9 names the mechanism (a source scrape over the transport crate) |
| 35 | a | Low | TTL expiry's in-flight bound is a full tick; `retains_key` for an unresolvable peer was unspecified | Decision 7 residual iii; the seam doc; P4-23 records the measured tick |
| 36 | g, h, d, e | Low-Med | The metadata concession understated: a per-request allow/deny oracle, the signature algorithm, a coverage census, prompt detection, coverage existence; and refusing a directory string does not hide the map from a probing MEMBER or from fleet-readable rows; a named requester can poll the operator's agent state | Threat model: all stated; a pad field is an appended `/1` field if ever wanted |
| 37 | b | Low | Tag-28 and tag-29 denials were indistinguishable in the row | `forward_capability = 32` |
| 38 | d | Low | Disclosure omissions ("no runtime change" contradicted its own list; `enable` rewrites its block; withheld keys read as "my key vanished"; the new `capability.issued` producer) | Disclosure rewritten |

## Operator rulings (2026-09-17)

1. **A serving-side discriminant (finding from lens d).** An organization
   ceiling (ADR 0035 decision 6) cannot forbid a seat from SERVING without
   forbidding class 2 entirely — the same argument decision 5 makes for tag 29,
   unapplied to the serving side. *Ruled: not built; named.* A serving-side
   capability would be owner-armed like the host door's pair, so retrofitting
   it costs operators one arm step, and ADR 0035 is Draft — it carries a dated
   design-input note.
2. **G6's wording (lens g).** "A signature in flight is not delivered" is not
   achievable against an on-path party, who owns the delivery of bytes already
   on the wire. *Ruled:* the key-holding seat RELEASES no signature after the
   revocation installs; the rig assertion is an honest-path one. The two
   triggers keep their existing transport reason bytes: `grant-revoked` for
   grant omission, `revoked` for device detach. Key-record/grant-clause
   mutations discriminate omission; membership teardown is independently
   effective on detach, including connections with no recorded keys.

   > **Errata (2026-11-30, `docs/future/0120`).** Ruling 2's reason bytes
   > stand. Since e02de1da a key-holding seat that is itself not a member at
   > its own clock (its certificate lapsed, or the installed set no longer
   > binds it) labels the closes its agent clause makes `revoked`, a membership
   > loss on its own side, even where a record was also omitted. Left beside
   > the unedited ruling because editing a closed review rewrites the record of
   > what that phase believed.

   > **Errata (2026-12-25, coordinator-roles part 1).** `revoked` now also
   > stands for a lost capability key, the key-holding seat's own or the dialing
   > seat's. Neither is a detach; the closing seat's log says
   > `keyless(local)` or `keyless(peer)`.

3. **Device detach is delivery-bound, and membership is time-blind between
   installs (lens g; verified in the tree).** *Ruled:* stated in G6; the
   key-holding seat checks the requester's cert expiry per request from the
   same snapshot (`peer_not_member`). This bounds admission of new requests,
   not completion of a sign admitted before expiry; the shared membership path is
   [`future/0120`](../../future/0120-membership-is-time-blind-between-snapshot-installs.md).

   > **Errata (2026-12-16, coordinator-roles part 1,
   > `rr-coord-roles-refusal-log-1`).** Ruling 3's bound stands. The mesh
   > layer now makes the expiry check first, at open and per request, so an
   > expired requester gets no answer in place of `peer_not_member`, with no
   > refusal row and one WARN per connection. The key-holding seat's own check
   > stands behind it. Left beside the unedited ruling because editing a
   > closed review rewrites the record of what that phase believed.

4. **The open-time coverage gate (lenses a, h; lens g called it strictly
   good).** *Ruled:* ratified with the corrected predicate (finding 14).

## Rulings from the Codex correctness round (2026-09-17, PR #333)

The cross-model round (GPT-6, seven correction commits, thirteen questions —
`.claude/codex-{report,questions}-333.md`, gitignored) ended BLOCK on the
questions. Five were completions the tree or an existing rule dictates and
are written into the PRD without a ruling (Q03 the prompt-only key's two
coverage inputs, P4-18; Q06 the terminal-action table and the `ended` seam;
Q10 G5's same-request subtraction and two-part instrument proof; Q11 the
target-aware create gate, P4-33; Q13 the dial leg's and the runbook step's
gate ownership). The operator ruled the rest, each as recommended:

5. **Q04/Q05 — the host door is OWNER-ARMED, not daemon-minted.** The engine
   needs an issuing session and the store's issuer column is `NOT NULL`, so
   daemon issuance meant a rebuild migration, an issuer kind and invented
   pair semantics. Decision 14 now: the owner issues the User-bound pair
   through the ordinary issue door; the config key declares the socket; the
   door checks both halves per request with no calling session; revocation
   is the ordinary one and sticky by construction. Findings 6, 7 and 24
   dissolve rather than mitigate.
6. **Q01 — `served()` acknowledges the RECORD, not the enqueue:** it resolves
   after the supervisor recorded and re-checked the key; `ConnectionGone`
   ends the stream before any upstream contact (decision 7, P4-21). The
   round-1 follow-up showed the acknowledgment does not linearize the
   re-check's set read with an install that lands concurrently (the set is
   swapped outside the supervisor and the wake queued after), so residual
   (ii) is stated as the install→effective-sweep interval, not as
   "acknowledged before the install"; the acknowledgment wait is bounded by
   the supervisor loop's liveness alone, which every tenant shares.
7. **Q02 — the requester's turn precedes the verdict:** queue → turn →
   snapshot → verdict → upstream → reply → release; a queued request holds no
   snapshot and spends nothing, which is what makes residual (iv) one
   signature (decision 12, P4-26). Stated residual: dropping the upstream
   connection proves nothing about an upstream's own prompt. The round-1
   follow-up placed the turn: it is the MESH layer's per-peer permit, taken
   before the stream task snapshots `set` and released after it writes the
   reply or refused frame, so the handler never queues and never holds a
   snapshot it should not.
8. **Q07 — the per-peer CONNECTION bound closes at registration** with
   `CLOSE_PROTOCOL_ERROR` / `agent-connection-limit`; `peer_stream_limit`
   stays the stream bound's typed refusal (P4-7).
9. **Q08 — a cancelled forward inherits the local door's rows:** the spend
   and `grant.allowed`, the close row, and no `agent.request` for a forward
   cancelled while the upstream is awaited — an outcome row already handed
   to its detached writer (before the reply write) stands (P4-25).
10. **Q09 — the budget's rows:** one row per open-time refusal; a
    `grant.denied` + `agent.request` pair debits one unit (the unit is an
    EVENT, so a budget of B admits at most 2B rows); no close row for a
    stream that carried no request (decision 8, P4-27). The round-1
    follow-up showed a named requester keeps an unbudgeted append path
    either way — served rows are exempt by ruling, and an identities request
    is served — so close rows of request-carrying streams are NOT budgeted
    and the concession is stated in decision 8 rather than papered over.
11. **Q12 — compound items close with one line per sub-obligation** in the
    close text (`P4-1a`, …); the numbers do not change.

Three read-only follow-ups followed (2026-09-17): round 1 BLOCK (nine
completions the tree dictated — the mesh-owned turn, residual (ii) as the
install→effective-sweep interval, the terminal table re-derived from the
core, the handler's terminal outcomes, the budget's event unit and its
stated concession, the set-of-halves door), round 2 BLOCK (the naming gate
re-applied per request; the denied payload's fields; the reset rule), round
3 **CLEAR** with one note: already-accepted request-carrying streams still
write their final close rows after an omission — a finite tail bounded by
P4-7, outside the refusal budget by decision 8.

## Declined, with the reason

- **An idle ceiling on a stream with no request pending** (lenses f, g). It
  would reverse phase 3's recorded no-idle-deadline decision for clients that
  open early and sign late. A relay cannot selectively drop a FIN inside
  encrypted packets; a dead dialer is reaped by the QUIC idle timeout; a live
  hostile one is bounded by count; and the stream now opens lazily, at the
  first forwarded message.
- **A per-request sequence number on the wire** (lens c). Both seats count
  forwarded requests for themselves (`request_index`), so within a matched
  stream no forever-wire sequence field is needed. Identifying the stream
  still requires direction-aware correlation, and a reused correlation id
  can make that match ambiguous; the wire does not promise exact joins.
- **A negotiated progress interval in the acceptance** (lens c). A faster
  cadence is always compatible with the fixed 60 s gap, and the acceptance is
  an extensible message.
- **Closing the CONNECTION after k consecutive refusals** (lens e). It would
  hand a peer a way to drop its own live streams, against the refusal-ends-
  the-stream rule; the row budget bounds the refusal cost, and a NAMED
  requester's remaining permanent-append path (served rows, close rows of
  request-carrying streams) is decision 8's stated concession, cut by
  omission at the next request (the naming gate runs per request,
  P4-15 — the round-2 follow-up found the sweep alone spares an
  identities-only stream).
- **Stream-granular teardown** (lens f). More supervisor machinery for an
  availability blip on a rare, operator-initiated event; the residual is
  stated instead.
- **A key (or destination) axis on tag 29 now** (lens f). It can be appended
  later with absent ⇒ unrestricted (the `allow_writable_binds` precedent), so
  it is a two-way door; per-principal key scoping is signing-v2's job.
- **A per-peer back-off after an upstream failure** (lens e). It needs a
  measured number, and a decline and a failure are the same byte; it stays
  with phase 3's prompt-fatigue gate (G8).

## Not covered by this review

No code exists, so nothing here is a code audit: the heavy code-complete
review is gortyn/4.2's ship gate. The numbers (the per-peer bounds, the
pending-sign cap, the refusal-row budget) are unmeasured by design. No
refutation round ran, so a finding's severity is one reviewer's estimate.
OpenSSH client behaviours the design leans on are probed at 4.4, not here. A
cross-model correctness round on the amended PRD followed this record — its
rulings are the section above.
