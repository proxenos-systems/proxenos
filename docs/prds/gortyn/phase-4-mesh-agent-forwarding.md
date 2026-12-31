# PRD: gortyn/phase-4 — mesh agent forwarding

> **Status: CLOSED (2026-09-23 — gortyn/4.6, the real-fleet close; workspace
> `0.27.0`).** Decisions **LOCKED 2026-09-17** (this phase's planning
> session; each discussed and greenlit one at a time, reasoning recorded
> below). Built on the `gortyn/phase-4` feature branch (#337) as gortyn/4.1
> (the wire, inert — #336), 4.2 (the key-holding seat and its two-reviewer
> security round — #338), 4.3 (tag 29 and the forwarding door — #342, #343,
> #344), 4.3a (the referenced evidence schema — #345), 4.4 (the host door —
> #346, #347, #348, #357), a fleet-ops window that is not a milestone (the
> early ceremony of 2026-09-21, epoch 23 / grant seq 5, the first forwarding
> and counted records — #352), 4.5 (Windows unchanged on mjolnir — #353,
> #355), a whole-branch review (#359), then 4.6 (evaluate + close on the real
> fleet — #358, #361 and the close). Phase-closed at `0.27.0` on the real
> fleet: fourteen criteria, the eight hard ones all met, the one proposed
> bracket unmet — **G5 RETAINED** at `p95(added − path RTT) ≤ 5 ms`, measured
> 5,482 µs — **G6 MET** in both orderings for omission and detach, and the
> Checkpoint recorded (KEEP); verdict **FINDINGS** (`results/M4.6.jsonl`,
> `results/M4.6-real-fleet.md`, `results/transcripts/M4.6-*` — 145 files,
> content root `722bead9…`, re-derived by the `m46-evidence` suite in the
> panoptest `evidence` gate). Per-item close texts P4-1 … P4-54 and SR-1: the
> dated "Close texts" block of each milestone, 4.1 through 4.5, under
> §Numbered normative items; P4-55 … P4-60: the "Close texts (gortyn/4.6)"
> block, which also carries the G5–G6 rulings.
> Deferred, named (honest-close). **The certs lapse at ceremony B + 30 days —
> 2026-10-23T20:41:00Z** — because member-cert validity is a 30-day constant
> in the signer (`future/0130`); a certs-only ceremony is owed by 2026-10-16
> (B + 23 d), every ceremony re-mints every cert for another 30 days, and at
> `on` (mac-dev) a lapse is a silent git outage in sandboxes. **No forwarding
> record is installed and `serve_agent` is unset on every seat**: ceremony B
> omitted all four forwarding records by plan, so forwarding is a capability
> the fleet can turn on, not one it runs. **G5 is instrument-qualified**: one
> run, one host pair, and a path term that is the presence connection's
> smoothed RTT — `path_report` names no connection kind (`future/0138`).
> **The relayed-idle residual is answered, not open**: the demo's flipped
> phase read `relay` on both of R's connections and both survived. **The
> Checkpoint's N was scheduled, never organic**: all 134 forwarded signs of
> 4.6 belong to a scheduled leg. **Firecracker was not exercised for
> forwarding** (decision 13): the fleet legs cover the AVF and container
> dialing tiers and the host door. **Windows has no tier**: the tenant is not
> offered and both keys refuse startup (P4-54, observed on mjolnir). **The
> demo's literal-name rule stands**: the host door wins for a literal
> `<uuid>.mesh` name and loses to an operator's earlier `IdentityAgent` for a
> short alias (P4-52). **X's identity is tombstoned** (ADR 0030): the scratch
> seat `odin` (`7498fc38…`) cannot rejoin; `mac` stays the spare.
> **`future/0111` stays open** — the budget leg avoided it by sequencing (no
> set installed mid-leg), which is not a fix — and so does **`future/0084`**,
> the supervisor's own refusal-row budget. **The close texts are audited and
> re-pinned**: the all-sixty audit found one sub-obligation unpinned (P4-48's
> startup WARN), five pinned in part, and close lines that named a test
> without its splice (`future/0140`, resolved at this close by 142 recorded
> splices, `results/M4.6-pins.md`); the `crates/` diff since the fielded head
> is therefore TEST-ONLY, not empty. Tracked, each with its
> own doc: `future/0122` (the per-door stream cap), `0125`–`0129`, `0131` (the
> approval surface, extended at this close), `0132` (a pre-R39 Windows store
> refuses its owner — mjolnir's re-seat needs it), `0133`–`0137` (the
> whole-branch review's), and two filed at this close: `0138` and `0139`
> (`enable`'s relative `Include`); `0140`, also filed here, is resolved.
> Owner: DD.
> *Opened 2026-09-17 with gortyn/4.1.* Carved out of
> [gortyn/phase-3](phase-3-ssh-agent-brokering.md) on 2026-09-04: phase 3's
> Increment 2 (mesh agent forwarding, gates G5–G6) moved here verbatim,
> together with the joint demo
> [gortyn/phase-2](phase-2-ssh-stream-bridge.md) deferred at its close
> (2026-09-01, `0.25.0`). **Entry gate: MET.** Phase 3 CLOSED 2026-09-15 at
> `0.26.0` (verdict PASS); the sequencing decision against the
> live-factor-channel candidate phase was decided 2026-09-17 **on the
> architecture, not on volume** (locked decision 1) — 7 brokered sign
> operations and a zero second harvest are no sample. The five deferrals the
> phase-3 close handed over as LEADING entry items each have a position
> below: `Requester::Peer` inert (decision 3), the presence grant a
> `UnitGrant` (decision 5), counted budgets unexercised (decision 11), the
> prompt verdict refuses (decision 12), Firecracker without a fleet line and
> Windows/HCS without a tier (decision 13). Consumes phase 3's
> protocol core crate UNTOUCHED and its daemon door BEHAVIOUR-UNCHANGED for
> the local tiers, the `ssh-signing` class's `requester_device_uuids`
> dimension (a phase-1 v1 field), and phase 2's tenant, sweep and pin
> patterns. **Reviewed before the wire froze:** a design-level
> [threat-model review](phase-4-threat-model-review.md) ran on this PRD's
> first draft on 2026-09-17 (eight lenses, four of them attacker-side); its
> findings are folded into the text below and dispositioned in that record.
> **Framing:** `ForwardAgent yes` is the incumbent, and its classic failure
> is that remote root uses your agent silently and without granularity. This
> phase replaces it with the agent endpoint as an iroh ALPN tenant —
> `proxenos/agent/1` — so any fleet seat's sandboxes and shells reach the
> key-holding seat's upstream agent through the same policy plane, per
> signature, attributed and audited. Enforcement lives at the KEY-HOLDING
> seat (the mirror of phase 2's "admission authority lives on the target").
> A forwarded agent channel is never the vehicle — phase 3's forwarding
> taint stands; this structurally attributed path IS the legitimate
> cross-seat case.

## Thesis

Per-signature policy across the mesh: a signature made for a remote seat's
sandbox or shell is the same verdict phase 3 computes locally, with the
requester named by the connection. Revocation is grant-set omission or device
detach; it refuses the next sign request AND closes the affected connection,
and the key-holding seat releases no signature after the revocation
installs. The key never leaves the key-holding seat's upstream agent; the
remote seat, its sandboxes, and every relay on the path see messages and
signatures only.

Vocabulary used below: the **key-holding seat** (K) is the seat whose
upstream agent signs and whose grant verdict is the authority; the **dialing
seat** is the seat whose sandbox or host-side shell asks.

## Locked decisions (LOCKED 2026-09-17)

1. **Sequencing — this phase runs BEFORE the live factor channel.** Decided
   on the architecture. (a) Forwarding is the one case where the approver is
   not at the enforcing seat — the human is at the dialing seat, the verdict
   is at the key-holding seat — so ADR 0034's screenless tier cannot serve it
   (a touch at the key-holding seat has nobody present; a touch at the dialing
   seat is rendered by the seat under suspicion). Only the phone can approve a
   cross-seat ask, and what it must render is the REQUESTER, which this phase
   defines. Designing a prompt's approval surface first would repeat the
   gortyn/1.1 defect: freezing the surface before the authorization-bearing
   field is understood. (b) ADR 0034 decision 4 makes a runtime approval
   decrement a counted allowance; counted budgets have never spent on the
   fleet, and this phase's evidence is their first exercise (decision 11).
   (c) G6's in-flight ordering is the rule a pending prompt needs under
   revocation. (d) The reverse risk — a prompt surface frozen without the
   requester model — has no PRD-level fix, while the forward risk does, as
   five conditions this PRD makes normative: no per-request deadline, with a
   progress arm (P4-8); an open refusal vocabulary at the dialer (P4-41); the
   verdict stays the one async seam at the key-holding seat (decision 4);
   `human_in_loop` refuses across the tenant and no leg needs a prompt
   (decision 12); `/1` assumes nothing about the upstream — a phone-resident
   key is an upstream behind a seat's door, never a `/1` peer. No track
   reshape, so no ADR; recorded in the [track README](README.md).
2. **The ALPN tenant.** `proxenos/agent/1` joins the append-only ALPN
   registry and `ConnKind::Agent` the connection kinds, on the house pattern
   unchanged: the mesh crate carries the WIRE only (audit-free, grant-blind)
   and a daemon-injected handler runs the gate; offered iff a handler is
   configured (an unconfigured service is unreachable, not merely refused);
   membership gates the connection at accept; the client speaks first; a
   refusal ends the STREAM and the connection stands — teardown authority is
   the sweep's; tags append-only from birth.
   - *Serving key:* `[mesh].serve_agent`, absent = OFF, file-only, the
     binary-before-config rollout rider (`serve_ssh`'s). Set with no
     resolvable `ssh_agent_socket` ⇒ startup refusal naming both keys (an
     upstream that is configured but down stays a per-request
     `upstream_unavailable`). Set on Windows ⇒ startup refusal (decision 13).
   - *Only raw agent-protocol messages cross.* No field on the wire carries a
     parsed or policy-bearing fact — no key fingerprint, sign kind, user,
     destination, namespace or bind outcome. The key-holding seat is the SOLE
     authority parser: it runs phase 3's strict validators over the received
     bytes and derives every verdict input itself. This is what makes
     "a compromised dialing seat cannot widen its own scope" true, and it is
     why version skew between the two seats' broker crates cannot widen
     authority — only K's parse reaches the verdict.
   - *Stream model:* ONE bidi stream per local agent connection, FOR LIFE,
     opened at that connection's first forwarded message rather than at its
     accept (an idle client holds no stream at K — phase 3's upstream rule) —
     phase 3 keeps the session-bind state, the forwarding taint and the audit
     `connection_id` per connection, so the mapping is 1:1 and a dead stream
     CLOSES the local connection; it is never re-streamed (a fresh stream
     would arrive at K without the connection's verified bind, and a request
     bound to a refused destination would be judged as unbound). Each stream
     runs in its own task (long-lived by design — a client may open early and
     sign late); each stream has its OWN upstream agent connection, never
     pooled, closed with the stream (OpenSSH keeps bind state per agent
     connection); the QUIC connection is cached and reused for NEW local
     connections (the `proxenos/ssh/1` dial-leg discipline).
   - *Bounds before any verdict.* A small cap on the open frame; a per-PEER
     concurrent-stream bound counted across ALL that peer's agent
     connections, and a cap on serving agent connections per peer; a
     daemon-wide cap on pending signs (the `MAX_INFLIGHT_EGRESS` precedent —
     a per-peer bound cannot bound nine peers); on the dialing seat a per-door
     cap below the per-peer bound, so one sandbox cannot exhaust its seat's
     allowance. Every bound refuses typed; none hangs. *Amended 2026-09-23
     (the gortyn/4.6 whole-branch review, F-19; the operator's ruling):* the
     key-holding seat's daemon-wide cap on UPSTREAM agent connections
     (SR-1's 128) is shared FAIRLY WITH A RESERVE: a peer below its share of
     32 (the per-door cap) takes a free permit; a peer at or past its share
     takes one only if 32 permits stay free after the take, else
     `upstream_unavailable`. The predicate, its bound and its residual are
     stated under SR-1.
   - *No directory service string.* Publishing an `agent` flag would be a
     fleet-wide map of where the keys are, readable passively by every member
     and by a hosted coordinator, in an append-only registry, with zero
     consumers: the dialing seat names its key-holding seat by uuid, so a
     discovery hint adds nothing. The `serve_ssh` answer, for stronger
     reasons. (What this does NOT hide is in the threat model: a member can
     still probe which seats offer the ALPN, and audit rows name the pairs.)
   - *Framed throughout, never raw after the handshake.* `proxenos/ssh/1`
     goes raw because proxd never looks inside an ssh session; here the
     key-holding seat parses every message. The ssh-agent protocol's only
     failure reply is one reason-less byte, so a raw stream leaves no home
     for the progress arm, a relayed refusal reason, or any future append on a
     forever-wire. Frame cap is the broker's `MAX_FRAME_LEN` (256 KiB) plus
     framing allowance — not the shared 4 MiB.
   - *Never 0-RTT.* A replayed sign request would spend a counted budget;
     G5 is a latency gate and will tempt it.
   - *Liveness-bounded, never time-bounded.* A pending sign has no deadline
     (the upstream may prompt a human — mac-dev's does). The server emits a
     progress frame on a fixed cadence from a stream's ACCEPTANCE until it
     ends, and the dialer applies a gap timeout for the stream's whole life,
     reset only by a recognized frame (the `proxenos/inference/1` constants).
     Running the cadence on idle streams too is what keeps "open early, sign
     late" alive across the mesh: keepalive pingers exist only on presence
     connections, and iroh's ~30 s idle timeout is per CONNECTION. 4.1
     MEASURES that behaviour and corrects whichever of the tree's two
     comments (`inference.rs`, `ssh.rs`) the measurement shows wrong.
   - *Extensible by frames as well as by fields.* After acceptance, a frame
     whose body is absent or unrecognized is IGNORED and resets no timer
     (with prost an unknown `oneof` arm decodes as absent, so making it fatal
     would foreclose every future frame type on a forever-wire); an absent
     decision body is fatal. The open has no `body`: an absent or invalid
     `correlation_id` refuses `malformed` under its field rule.
   - *Version fallback is a redial* (`MeshTransport::dial` takes one ALPN),
     and a redial is attacker-forceable by dropping packets. It is safe
     because authority never depends on the ALPN version: a principal-bearing
     grant is v2-labelled and refuses `UnsupportedVersion` however the request
     arrived. `/2` is reserved for changes an old peer MUST understand.
   - *uuid-only addressing.* The daemon resolves only canonical device uuids
     (the `future/0065` doctrine — naming is operator/approver-side, never
     wire truth). A future naming layer resolves name→uuid on the dialing seat
     before the dial; neither `/1` nor any grant ever carries a name.
3. **The requester is resolved from the connection, never asserted.** On
   `proxenos/agent/1` the requester is `Requester::Peer(uuid)` where `uuid` is
   the enforcing seat's installed membership state's SOLE binding for the
   TLS-verified peer endpoint (`AuthorizedSet::sole_device_uuid_of` — the
   `proxenos/ssh/1` admission precedent). It is resolved by the key-holding
   seat **per request**: ONE membership snapshot, taken for that request,
   serves the requester resolution, the requester's cert-expiry check, the
   identities coverage and the verdict's membership (`verify_against`, the
   admission path — not the live `verify` the local door uses, whose own doc
   justifies it by "a SIGN_REQUEST arrives on an agent socket rather than on a
   mesh stream", which this phase makes untrue here). The GRANT set is the
   plane's installed set at verdict time. The session object holds NO
   resolved requester uuid — caching it at stream open is the regression:
   streams are long-lived, and a newer set that re-binds that uuid to a
   different endpoint would let the stale connection sign under the grant
   inside the install→sweep window. Nothing on the wire can name, hint or
   override the requester. Unresolvable ⇒ `peer_not_member`, audited with the
   presenting endpoint, no upstream contact; so is a requester whose cert, per
   that same snapshot, has EXPIRED — membership is otherwise time-blind
   between snapshot installs ([`future/0120`](../../future/0120-membership-is-time-blind-between-snapshot-installs.md)),
   and a path attacker can delay the snapshot that would detach a seat.
   **A seat dialing itself is a refusal on both ends** — only proxd holds the
   seat's transport key, the local door is strictly better (it keeps sandbox
   attribution), so the dialing side never dials self and the serving side
   refuses a resolved peer equal to itself before any verdict, spending
   nothing; `verify.rs`'s `Peer(local) ⇒ allow_self_requester` collapse stays
   as defense in depth. *Correction to the phase-3 close's wording:*
   `Requester::Peer` is inert at the DOOR only — the verdict seam
   (`grants/signing.rs` `signing_verdict`) is already peer-shaped and already
   writes `peer_device_uuid` into `grant.allowed`/`grant.denied`. "The door
   consumed unchanged" therefore means: the protocol-core crate is untouched
   and the local tiers behave identically (their tests pass unmodified).
   *Corrected 2026-12-16 (coordinator-roles part 1,
   `rr-coord-roles-refusal-log-1`):* the mesh layer now asks the installed set
   before an open reaches this handler, and again before each request. A
   requester that is not a member, whose cert has lapsed, or whose cert holds
   no capability key is refused there. Its stream ends with no answer and no
   refusal row, and a WARN in the daemon's log names the presenting endpoint
   and the reason, once per connection until the requester is admitted again.
   An accepted stream that carried a request still writes its close row.
   `peer_not_member`, with its row, is still this handler's answer when it
   cannot resolve a requester that check admitted: a cert that reaches its end
   between the two reads of the clock.
4. **The key-holding seat ENFORCES at every posture.** The local door's
   posture semantics — `off` serves unevaluated, `audit` records an advisory
   denial and signs anyway — are correct for a door the presence capability
   gates on the operator's own seat, and catastrophic if reached from the
   mesh: a key-holding seat at `off` or `audit` would hand every fleet member
   a signature from every upstream key, which is `ForwardAgent yes` to the
   whole fleet (and `off` is the fleet's default posture). The tenant is BORN
   GATED, like `proxenos/ssh/1` admission (whose verdict is computed and
   enforced at `off` and `on`), and goes further: it never advisory-serves a
   peer at `audit` either, because an advisory ssh admission is still
   backstopped by sshd's own authentication and an advisory signature has no
   second layer. **Enforcement is a property of the requester TYPE, not a
   posture read:** for `Requester::Peer(_)` the posture short-circuits are
   unreachable. Four local posture behaviours need separating at FIVE code
   sites: `grants/signing.rs` returns Sign unevaluated when the posture does
   not evaluate, and Sign on an advisory denial; `agent.rs`'s `keys()` returns
   empty when the posture does not evaluate; and `Coverage.advisory =
   posture != On` appears BOTH before `driver.next` and at `pending.answer`.
   The first advisory input bypasses the sign coverage pre-check; the second
   overrides the identities pending state and bypasses its filter. Empty
   keys alone fail CLOSED under enforced coverage — an availability defect,
   not an independent fail-open. (Grant sets install at every posture, `off`
   included, so the verdict has its inputs.) Audit mode's purpose — probing
   what is actually used before locking down to the curated set — is served by a
   **grant**, not a posture: the v1 binding has wildcard bits on exactly the
   context dimensions (`any_user`, `any_destination`,
   `allow_unbound_destination`) and none for requester or key, so the probe
   is a broad, short-lived, phone-approved record for (requester, key); the
   served rows already carry destination, user and binding channel. Same
   observation, no new verdict code, and the breadth is visible on the
   approval surface, time-boxed, and revocable by omission. A peer's
   identities answer is coverage-filtered for that requester at EVERY
   posture. Every refusal the key-holding seat makes crosses the tenant as a
   typed refusal with its reason; a bare agent-protocol FAILURE in a reply
   means the UPSTREAM answered failure.
   *Corrected 2026-12-16 (coordinator-roles part 1,
   `rr-coord-roles-refusal-log-1`):* a requester the mesh layer's carrier
   check refuses gets no typed refusal. Its stream ends with no answer (locked
   decision 3's correction).
5. **The dialing seat: capability-mediated, no grant verdict.** Grants are
   scoped to the ENFORCING seat, so the dialing seat's phase-3 verdict would
   deny every forwarded request `no_matching_grant`; and the dialing seat
   must never depend on reading another seat's grant records (per-seat-scoped
   sets are the likeliest enterprise ask). A forwarding door therefore runs
   NO grant verdict, ignores its own seat's posture, and drives the pure
   driver pass-through. Its filter is: the presence capability (tag 28) AND a
   NEW engine-plane grant, **`AgentForward` at tag 29** — target-uuid-set
   scoped, subset-attenuable, never template-seeded (the `ssh_dial = 27`
   mould; a separate discriminant from tag 27 because dialing a seat and
   using a seat's agent are different operations a ceiling must be able to
   separate). **The checked value is exactly `AgentForward{[the target]}`**,
   at sandbox create AND per request — never an empty requested set, which is
   the lattice bottom and would pass against any held forward capability.
   Both capabilities are checked per request at the door's ONE capability
   site before any mesh contact; then phase 3's protocol hygiene unchanged
   (the message allow-list, the to-be-signed parser, session-bind
   verification, the forwarding taint), so a forbidden, tainted or malformed
   message never leaves the seat and a local taint CLOSES the mesh stream.
   What crosses, in order, is every allow-listed client message that passed —
   identities requests, sign requests AND session-bind messages, so K proves
   destinations itself and keeps its own per-stream bind and taint state —
   and K's reply is the reply the client receives. **Either side may refuse;
   only the key-holding seat can allow.** A refusal is final for that local
   connection: the dialer never retries, rewrites, or falls back to a local
   upstream. Why tag 29 rather than forwarding under bare tag 28: an
   organization ceiling (ADR 0035 decision 6) is a subset over existing
   discriminants, so without its own discriminant forwarding could only be
   forbidden together with the local door; every other outbound cross-seat
   operation already has a target-aware dialing-side capability; and
   narrowing tag 28's meaning after ship would break every recipe that
   forwarded under it. Tag 29 is a DIALING-seat control — it never reaches an
   approver and it does not bound a compromised dialing seat — and it scopes
   WHICH SEAT a sandbox may forward to, not which keys: a sandbox holding it
   can use every key K covers for its seat, including one minted with the
   host door's human in mind. Per-principal key scoping is signing-v2's
   (decision 10); a key axis on tag 29 can be appended later on the
   `allow_writable_binds` precedent (absent ⇒ unrestricted) — a named
   deferral, not a door. Upstream
   selection is DIRECTIVE-level: the recipe's agent directive names ONE
   key-holding uuid and `recipe_launch` pre-issues exactly 28 + 29{[that
   uuid]}; absent = the local upstream (phase 3). One upstream per door in
   v1 — local XOR a seat. Granularity across the mesh is per SEAT (decision
   10). *Named limitation (organization ceilings):* SERVING has no
   discriminant of its own — a ceiling could forbid a seat from serving its
   agent only by forbidding class 2 entirely. Not built here: a serving-side
   capability would be owner-armed like the host door's pair, so retrofitting
   it costs operators one arm step, and ADR 0035 is still Draft; recorded
   there as a design input.
6. **No agent-forwarding (`is_forwarding`) binds, ever.** Ordinary
   session-binds DO cross the tenant (decision 5); what never serves is a
   bind marked as agent forwarding. Phase 3's forwarding taint is inherited
   and enforced on BOTH seats: the dialing door refuses locally and closes the
   stream; the key-holding seat, which sees every bind, taints independently.
7. **Revocation: the next request is refused, the connection closes, and no
   signature is released after the revocation installs.** Two mechanisms,
   stated separately because they protect different things. The per-request
   verdict (decision 3) refuses the next sign request after an omission or a
   detach with no sweep at all. The SWEEP closes the revoked requester's
   connection so a request IN FLIGHT at the revocation is not released — which
   matters most when the upstream prompts and a request stays in flight for
   many seconds. Retention is the phase-2 pattern at KEY granularity: on a
   verdict ALLOW, before any upstream contact, the connection records the key
   fingerprint (the write-site guard refusing a non-`Agent` entry is the
   load-bearing control — the gortyn/1.1 landmine lesson; the loop re-checks
   the current set when it processes the record, so an install that overtakes
   it cannot leave the connection unsweepable). *Ruled 2026-09-17 (Codex
   round, Q01):* the record is ACKNOWLEDGED, not merely enqueued — `served()`
   returns only after the supervisor has recorded the key and re-checked it
   under the current set, and returns `Err` when the entry has vanished or
   that re-check closed the connection, in which case the request ends with
   the stream and the upstream is never contacted (the `proxenos/ssh/1`
   admission awaits the send alone; one oneshot per allowed request buys the
   stronger order). The acknowledgment wait is bounded only by the
   supervisor loop's own liveness — the property every tenant already
   depends on (the `ssh/1` admission awaits the same loop, and the loop's
   snapshot-file read has no deadline) — and no timer is added for it; while
   it waits, the holder's stream keeps its progress cadence and its turn.
   The agent GRANT-COVERAGE
   clause closes a
   `ConnKind::Agent` + `TheyDialed` connection iff any recorded key ∉
   `covered_signing_keys(Peer(x))` under the CURRENT set — an existing
   predicate, sync, no I/O, that skips the ledger and staleness and never
   spends; an unresolvable peer retains nothing. Zero records ⇒ this clause
   spares the connection; the membership and relay-ceiling clauses still
   apply to every kind and direction. There is no advisory collapse (decision
   4). Triggers: omission, TTL expiry, membership loss; an exhausted budget
   is NOT one. *(2026-12-25, coordinator-roles part 1: a lost capability key,
   this seat's or the peer's, is one too.)* *Residuals,
   stated:* (i) the guarantee is RELEASE-side — bytes the key-holding seat
   already put on the wire are an on-path party's to deliver, before or after
   the close; (ii) the install→effective-sweep interval: a request whose
   record-time re-check read a set that an install then replaced — the
   installed set is swapped outside the supervisor (`grant_plane.rs`'s
   `install_if_greater`) and the sweep wake is queued after it, so the
   re-check can pass on the OLD set and be acknowledged AFTER the install —
   and whose upstream replies before that wake is processed, is released
   (install-woken, milliseconds; the acknowledgment proves the record was
   processed, not that the read, the install and the acknowledgment were
   linearized); (iii) nothing wakes the sweep at
   a TTL boundary, so expiry's in-flight bound is one poll tick; (iv) an
   in-flight request whose exact context lost coverage while its key stays
   covered — by another record, or by a NARROWED replacement of the same one —
   is released: retention is key-granular, so NARROWING a record closes
   nothing; only omitting the key's coverage, or a detach, does (with one
   pending sign per requester seat this is at most one signature); (v)
   device detach is DELIVERY-bound — the new snapshot must reach the
   key-holding seat and a
   path attacker can delay it — backstopped by the per-request cert-expiry
   check (decision 3) and the set staleness ceiling; (vi) teardown is
   CONNECTION-granular, and a dialing seat's doors share one cached
   connection, so revoking one key also drops that seat's other in-flight
   streams — their clients reconnect (the `proxenos/ssh/1` precedent closes
   covered streams too). Grant-set omission does not ride the path today
   (the file courier). *(2026-12-27, future/0102: a set also travels from seat to
   seat now, so a path attacker can delay it there; the file way stays.)*
   Rejected: requester-level retention (a partial revocation would release a
   long in-flight signature),
   full-context records (request metadata parked in the supervisor registry),
   a delivery-time re-check (the wake is milliseconds).
8. **Audit is metadata-only, on both seats, with peer attribution.** No new
   kind — registered kinds stay **60**. The key-holding seat's rows are the
   authority's record (all-`None` actors, attribution in-payload — the
   `ssh.stream_closed` served-row precedent); the dialing seat's rows are its
   sandbox's or host door's. `agent.request` and `agent.connection_closed`
   gain `peer_device_uuid` + `direction` (`served | dialed`, empty = local —
   the `ssh.stream_closed` vocabulary), a dialer-ASSERTED `correlation_id`
   (a canonical uuid; recorded only after it passes the canonical check — a
   `malformed` refusal records it empty). REQUEST rows additionally gain a
   `request_index` both seats count for themselves (the dialer over forwarded
   requests, the key-holding seat over received ones), and on served request
   rows the attested principal (decision 9). Cross-seat correlation first
   normalizes the two seats using the identified audit source and `direction`:
   a dialed row's source is R and peer is K; a served row's source is K and
   peer is R. Match candidate request rows on (R, K, `correlation_id`,
   `request_index`), not equality of the raw peer fields. This is not a
   guaranteed-unique join: the asserted correlation id may be reused, even
   on simultaneous streams. No new wire sequence or uniqueness requirement
   is added, and none of these fields is authority. Refusal reasons cross the
   tenant VERBATIM from registered vocabularies; the dialing seat records a
   remote reason only if it is in its OWN registered set AND is not one its own
   door authors, and otherwise records the one fixed string
   `unregistered_refusal_reason` — version skew stays visible, no
   remote-authored text enters the local chain (the `gate_reason` lesson), and
   no remote can write this seat's own verdict or its own account of the path.
   *Amended 2026-09-19 (gortyn/4.4 planning; the operator's ruling).* The
   clause was "only if it is in its OWN registered set"; the second conjunct is
   new, and it completes this decision's own next sentence in the mirror
   direction. A failure of the PATH is recorded as such
   (`peer_unreachable`, `stream_lost`), never as a fault of the key-holding
   seat's upstream agent. **Refusal rows are budgeted per peer.** A remote
   member now controls the rate of refusals, which the stale-set suppression's
   own rationale ("every other reason … is worth a row each time") assumed was
   local: on the key-holding seat, rows for refusals that spent nothing are
   budgeted per (peer or presenting endpoint, reason) per tick — the
   `mesh.snapshot_rejected` mould — with the withheld count rolled into the
   next written row's `suppressed`; an ALLOW, and any row for a request whose
   verdict spent a use, is never suppressed; the tracing WARN is unconditional.
   *Corrected 2026-12-16 (coordinator-roles part 1,
   `rr-coord-roles-refusal-log-1`):* A peer the mesh layer's carrier check
   refuses does not reach this door: this seat's log has one WARN for it per
   connection until it is admitted again.
   *Which rows (ruled 2026-09-17, Codex round Q09):* an open-time refusal
   writes exactly ONE row — `grant.denied` for a grant-plane reason,
   `agent.request` for a tenant reason — and it is budgeted; a request
   refusal that yields a `grant.denied` + `agent.request` PAIR debits one
   unit and both rows are written or withheld together; and
   `agent.connection_closed` is written only for an accepted stream that
   carried at least one request, so a stream opened and closed with nothing
   on it leaves no permanent row and needs no third `suppressed` field. The
   budget's UNIT is a refusal EVENT — one row, or a pair — so a budget of B
   admits B events, at most 2B rows, and `suppressed` counts EVENTS.
   *Stated concession (the round-1 follow-up):* the budget bounds what a
   member that is NOT a named requester can write (open-time refusals) and
   what refusal bursts write; a NAMED requester holds an unbudgeted
   permanent-append path by ruling — every served row (an identities request
   is served, spends nothing and is never suppressed) and every close row of
   a stream that carried a request — bounded only by its own stream and
   request rates, and cut by omission at the very next request, since the
   naming gate is re-applied per request (P4-15) and a sweep's key-record
   rule is not what cuts it. Budgeting close rows would not close that
   path, so they are not budgeted.
   The sandbox only ever sees the agent protocol's FAILURE byte. Logs obey the
   audit rule at every level: never to-be-signed payloads, signatures or
   protocol bodies.
9. **The attestation slot is named in `/1`.** ADR 0029 decision 2's
   scheduled duty. The slot lives in the open frame (one stream = one agent
   connection = one principal) and is MUST-IGNORE for authorization under
   every v1 profile. `/1` suffices because attestation can only NARROW: a
   verifier that ignores the slot also cannot honour a v2 grant
   (`UnsupportedVersion`). The binding constraint behind that argument is the
   grant record's own fail-open rule — prost drops an unknown tag, so a
   REQUIREMENT appended to the record fails open — which is why an
   attestation requirement may only ever arrive as a new per-class PROFILE (a
   binding dimension, v2-labelled), never as an appended record tag. *Forward
   rule:* under any future principal-bearing profile an ABSENT slot matches
   only a record that explicitly authorizes unattributed requests, never a
   principal-scoped one — otherwise the host door would be a standing bypass
   of per-principal narrowing. The slot is an append-only message with an open
   taxonomy — an agent uuid (ADR 0031) or a user principal (shared hosts under
   an organization) appends later. This phase POPULATES it with what exists:
   the dialing seat's `sandbox_id` and the sandbox's `recipe_content_hash`
   (persisted at birth since P3-14 for exactly this duty), canonical-form
   checked, a malformed slot refusing the open; absent = a host-side or
   unattributed request. *Amended 2026-09-20 (gortyn/4.4; the operator's
   socket-location ruling 1).* "Host-side" means a process that can reach the
   dialing daemon's runtime directory — the IPC listener's own reach. A
   sandbox is outside that trust domain by design, but an explicit bind that
   exposes the runtime directory also exposes the door: N12 WARNS at create,
   read-only included, and permits the bind. In that case an absent slot can
   come from a sandbox and does not establish an unsandboxed caller
   (`docs/future/0125` records the deferred namespace check). What the move
   removed is access through the routinely shared STATE directory: the daemon
   refuses startup when a configured door would live lexically at or under
   state (decision 14; N12's alias residual remains). *Amended 2026-12-26:*
   the guard still compares the two paths as written, so an alias of either is
   not seen. N12 itself now tests a bind's resolved path too; what it still
   misses is in `invariants.md`. Before the move a
   container-tier sandbox with a state-dir bind was admitted at the daemon's
   uid and its request carried the same absent slot. It is
   recorded on the key-holding seat's rows as `peer_attested_*` — an UNVERIFIED
   claim by whoever holds that connection, meaningful only scoped by the row's
   own `peer_device_uuid`, never joined
   across seats (rows are fleet-readable, so one seat can read and re-assert
   another's ids), never an authorization input. The honest limit, from ADR
   0029: it holds against a compromised sandbox under an honest seat, with the
   absent-slot runtime-bind exception above; under a compromised seat it is
   misattribution. Populated rather than merely
   reserved because a dead reserved field's semantics rot.
10. **Attribute to the SEAT (v1); not born at `ssh-signing-v2`.** Re-asked,
    not inherited. ADR 0031 (Draft) names its own decision 2 — the typed
    agent requestor — as the gate before which nothing else in it may be
    built, and none of it exists (`AgentId`, `Requestor::Agent`, ceremony
    schema v6, phone-allocated agent uuids); a v2 binding would name a
    dimension nothing can evaluate. `ssh-signing` was already born v1 at
    phase 3 and this phase adds no class — it consumes v1's
    `requester_device_uuids`. v2 later is ONE profile event serving the local
    door and the tenant. v1 semantics stay, knowingly, "any principal on the
    named requester seat" — every sandbox there holding tags 28 + 29 and, if
    that seat enables its host door, every process at its daemon's uid.
    Reopening trigger: ADR 0031 decision 2 ships.
11. **Counted budgets: exercise, never depend.** No safety claim in this
    phase rests on a budget — the controls are the binding, the requester
    named by the connection, and the sweep. The close exercises one on the
    real fleet as a HARD criterion (P4-57), because decision 1 leaned on it
    and ADR 0034 will build on it. A use is spent at the VERDICT, not at
    delivery: a connection lost after the verdict consumes it and a retry
    spends again. **A budget bounds what can be SIGNED, never availability**:
    an on-path party with no authority can exhaust one by dropping replies or
    progress frames, a listed requester can exhaust a shared one, and on a
    dialing seat the budget is shared by every forwarding door — drainable by
    the least-trusted of them. Recovery is a phone ceremony. Guidance: one
    counted record per requester seat, and count a record whose upstream
    prompts a human (decision 12). The tag-99 spent-count read stays deferred,
    re-homed to
    [`future/0119`](../../future/0119-amount-budgets-integer-money-and-the-spent-count-read.md)
    so the frozen ledger seam is widened once, for uses and amounts together.
12. **The prompt verdict refuses.** Across the tenant a `human_in_loop`
    record behaves exactly as locally: `prompt_unavailable`, the existing
    reason. Under `on` a key covered ONLY by a prompt-marked record is
    WITHHELD from the identities answer (the identities read applies the same
    standing-eligibility rule as the verdict), so a stock client never asks to
    sign with it and the demand shows as `identities_withheld`, not as a
    denial — the track README's live-channel entry gate is reworded
    accordingly. The UPSTREAM agent may itself prompt (Bitwarden on mac-dev):
    that is custody UX, not a proxd verdict, and no gate may assume it away —
    G5's instrument uses a non-prompting upstream. Cross-seat reachability
    makes upstream prompts attacker-triggerable: a named requester can ask
    again and again for a covered key. What bounds it here is structural —
    the daemon-wide pending-sign cap, the per-peer stream bound, and ONE
    pending sign per requester seat at a time, so prompts arrive singly,
    never as a burst — and a COUNTED record bounds their total, since
    a declined prompt spent its use at the verdict. A declined prompt CAN be
    re-raised at once on an uncounted record; the immediate remedy is local
    (unset `serve_agent` and restart), the durable one is omission. A per-peer
    back-off after an upstream failure was considered and stays with phase
    3's prompt-fatigue gate (G8) and the phone increment — it needs a measured
    number, and a decline and a failure are the same byte. *Ruled 2026-09-17
    (Codex round, Q02) — the requester's TURN precedes the verdict:* a sign
    request queues for its requester seat's turn FIRST, and only the holder
    of the turn takes the membership snapshot, computes the verdict (and
    spends), contacts the upstream and writes the reply or refusal, releasing
    the turn on that write or on the stream's end; a queued request holds no
    snapshot and has spent nothing, and a stream that ends while queued
    simply leaves the queue (no request row; the stream's close row follows
    decision 8's rule). *The turn is owned by the MESH layer, not the
    handler* (the round-1 follow-up): it is a per-PEER permit in the
    supervisor's registry entry — one peer is one requester seat, so per
    peer is per seat — that the stream task acquires BEFORE it snapshots
    `set` and calls `request`, and releases AFTER the reply or refused frame
    is written or the stream ends; `request` itself never waits for the
    turn (it does await the verdict, the record's acknowledgment and the
    upstream), and the handler never sees a queued request. The wait
    for the turn is bounded by the holder's own bounds — the acknowledgment
    wait (decision 7), the upstream's answer, the dialer's gap timeout on
    the holder's stream — never by a timer of its own. So at most one
    request per requester seat reaches `served()` or the upstream at a time,
    which is what makes decision 7's residual (iv) "at most one signature".
    *Amended 2026-09-23 (the gortyn/4.6 whole-branch review, F-21; the
    operator's ruling).* It read "at most one VERDICT per requester seat is
    in flight past any install", which the build does not deliver. The
    verdict runs in a DETACHED task, so that a cancelled request cannot lose
    the record of a use it spent (P4-25), and a FIN, a reset or a second
    frame cancels `request` and releases the turn while that task runs on;
    the next request's verdict can then run beside it. The turn still
    orders everything AFTER the verdict: a cancelled request has nobody left
    to call `served()` or to reach the upstream, and its detached verdict
    writes only its own spend and `grant.allowed`, so the one-signature
    claim stands. The resource side is bounded by moving the pending-sign
    permit INTO the detached verdict task. It is released when the verdict
    finishes, not when its request is cancelled, so detached verdicts stay
    inside the daemon-wide `AGENT_PENDING_SIGN_LIMIT` of 16 however many
    cancellations precede them.
    *Stated residual (the same review, F-22; ruled a residual, not a fix):*
    a LOCAL client that closes while its request is forwarded does not
    cancel the remote request. The dialing door awaits the crossing inline
    and does not watch its local socket meanwhile (`cross` in
    `agent/forward.rs`; the local door has the same shape). Until K's
    upstream answers, which may mean a human prompt, the door keeps its
    driven slot on R, and K keeps the pending request, the requester seat's
    turn, one of the 16 pending-sign permits and the stream's upstream
    connection. An orphaned prompt that is then approved is recorded
    `served` on both seats, for a signature written to a closed socket. A
    plain EOF watch is not the fix: a client may half-close its write side
    and still read the reply, so the watch has to tell a peer that left from
    one that half-closed (`docs/future/0133`). The turn bounds the residual:
    at most one such orphan per requester seat at a time. Stated
    residual: the bound is on proxd's pending requests — dropping the
    upstream connection does not prove an arbitrary upstream cancelled a
    human prompt it had raised. In place of
    proxd prompts the operator guidance is: forwarding grants
    destination-bound, short-lived, counted, one record per requester seat.
    *Ruled 2026-09-21 (gortyn/4.4's residuals, with the operator) — the
    Bitwarden prompt's own timeout is NOT a number this phase needs.* The
    configuration as the operator states it (stated, not measured): mac-dev's
    Bitwarden agent does not confirm per signature — approval is
    session-scoped with no timeout once the vault is unlocked, and a fresh
    confirmation is demanded only after a vault switch or a lock. While that
    confirmation is pending the agent lists its keys and refuses every
    signature rather than holding the request
    (`results/M3.4-real-fleet.md`, finding 7); how long the dialog itself
    stays up is UNMEASURED, by this ruling and not by omission — nothing
    here consumes it, and provoking it means switching vaults mid-session. On
    that seat the residual above is therefore confined to the window after a
    switch, where a request is refused, not held; it stays true of an
    arbitrary upstream. No deadline is added on proxd's side: it could not
    cancel a human prompt, and it would cut off a slow legitimate approval on
    another upstream — the structural bounds above remain the control. With
    the demo's seats as named (§Increments and gates: K = odin-dev) no gate
    of this phase has Bitwarden upstream; an attended window on mac-dev opens
    with the fleet's vault unlocked and sees no vault switch until it closes.
13. **Tiers and Windows.** Forwarding is tier-BLIND by construction — it
    consumes the door's output behind the listener — so this phase adds no
    per-tier LOGIC (each backend passes the mount's forward target through
    to the daemon's sink, one field, no decision — P4-33) and makes no new
    per-tier claim. Every "every tier"
    statement in this phase means: Linux-container and AVF on the fleet;
    Firecracker NOT exercised for forwarding (its door record stays the M3.3
    rig record); Windows/HCS no tier. Windows seats neither dial nor serve
    the tenant: the door and the upstream client are `cfg(unix)`; the mesh
    wire compiles everywhere, the daemon handler does not exist there, so the
    ALPN is never offered. A discrete end-of-phase milestone on mjolnir
    verifies that currently supported Windows behaviour is unchanged (4.5).
    Windows parity is a candidate later phase (track README).
    *(Amended 2026-10-22, gortyn/phase-8: Windows seats now dial and serve
    the tenant. The upstream client on the OpenSSH agent's pipe (8.1), the
    key-holding seat's serve site (8.2) and the host pipe door with
    `enable --identity-agent` (8.3) compile and run there, live in L3
    ([`results/M8.5-real-fleet.md`](results/M8.5-real-fleet.md)); the HCS
    sandbox tier still has no agent door. [phase-8 PRD](phase-8-windows-fleet-ssh.md)
    §The invariants delta.)*
14. **A config-declared host-side door.** `ssh <target>.mesh` is inherently
    host-side — the dial door is host IPC only and a sandbox never gets the
    host socket (ADR 0007 D1) — so the joint demo's "signature approved per
    phase-3 policy" needs a brokered agent door for a host-side shell, and so
    does the real `ForwardAgent` replacement (a shell on a keyless seat
    signing for any destination through a key-holding seat). Shape: a
    launch-default key in `<state_dir>/config.toml` names the key-holding
    uuid; proxd then serves the IPC socket's SIBLING — `<runtime dir>/
    proxenos-<uid>-agent.sock`, one derivation (`proxenos_ipc::
    agent_door_socket_path`) over the path the IPC listener actually bound —
    as a forwarding door through the same driver.
    *Amended 2026-09-20 (gortyn/4.4; the operator's socket-location rulings 1,
    2 and 4).* It read `<state_dir>/ssh/agent.sock`. The door's only gate is
    uid equality, and on the Linux container tier container-root IS the
    daemon's uid while a socket inode seen through a bind is the host's live
    listener — so a sandbox sharing the state dir (which N12 permits under an
    advisory WARN, read-only included) was ADMITTED and acted under the
    owner's pair with the honest host-side signature of decision 9. Measured
    2026-09-20 on odin through a READ-ONLY bind: the container-tier leg went
    RED at this location, and that red is the load-bearing observation (the
    4.4 block's M1 line). The
    rule: an owner-authority listener lives in the runtime directory, never
    the state dir, so its reach is never wider than the IPC listener's, on
    every tier and on macOS too (uniform — no `cfg`, one relation to hold;
    *2026-09-21:* OBSERVED on macOS by the forced `dirhelper` pass, M5's
    ruling in `results/M4.4-door-location.md` and the dated paragraph after
    the 4.4 close texts).
    Unset ⇒ the socket does not exist, and a socket left by an earlier run is
    unlinked at startup. Attribution is the daemon's owner user, host-side; the
    attestation slot is absent.
    *Principle 16:* the door checks tag 28 + tag 29{[that uuid]} per request,
    like any forwarding door — against capabilities **the OWNER issues**, not
    the daemon. *Ruled 2026-09-17 in the Codex round (question Q04), replacing
    the first draft's daemon-initiated issuance:* the capability engine
    requires an issuing session and the store's `issued_by_session` is
    `NOT NULL` with a session foreign key, so daemon minting meant a rebuild
    migration, a new issuer kind, and invented pair-identity semantics
    (partial mints, restart, A→B→A). Instead the owner ARMS the door through
    the existing `IssueCapability` RPC (owner-only `CapabilityIssue`,
    unbounded by ADR 0007 D2; `binding = user`): a User-bound
    `agent_brokering` (tag 28) and a User-bound `AgentForward{[the seat]}`
    (tag 29), label `ssh-agent-forward:<seat uuid>` — the label is display
    only, the door matches on grant content. The config key declares the
    SOCKET; the pair supplies the AUTHORITY: per request the door selects the
    owner's live User-bound capabilities of those two kinds (the tag-29 one
    must cover exactly `{the seat}`) and checks both at its single site with
    no calling session (`CheckContext.calling_session: Option<SessionId>`;
    a session-bound capability answers `binding_mismatch`). The attribution
    of those check rows is concrete, not a new representation: the
    `capability.checked` / `capability.denied` payloads carry an EMPTY
    `calling_session` and `calling_sandbox` (the checked payload's
    `operation_summary` names the host door; the denied payload has no
    summary field and gains none); the entry's actor columns are the owner
    user with NO session — the same owner-user, no-session shape P4-50
    gives the door's own `agent.*` rows. *Amended 2026-09-23 (the gortyn/4.6
    whole-branch review, F-86):* this sentence went on "and the shape the
    threaded `Requestor::Kernel { reason: "ssh_agent_forward_door" }` renders
    to". No `Requestor` is threaded here, and nothing in the tree renders one
    into actor columns: the row shape is the record (P4-49's close text
    dropped the clause at 4.4). No live pair ⇒ `capability_denied`
    and a startup or first-connection WARN naming the arm step. *The door's
    authority is the SET of the owner's live qualifying capabilities:*
    revocation is the ordinary `capability revoke`; the door refuses once no
    live `agent_brokering` or no live `AgentForward{[the seat]}` remains —
    with the one pair the arm step issues (it refuses to issue while a live
    pair exists), revoking either half is exactly that; a second pair issued
    deliberately keeps the door open until it too is revoked. A revoked row
    never serves again (nothing re-mints, rows persist across restarts), and
    re-arming is an explicit owner act — a live pair left in place serves
    again on its own when the config returns to its seat. No daemon-initiated
    issuance exists anywhere in the tree, and
    the seat's owner user must exist to arm, so the fresh-seat trap never
    arises. A ceiling that excludes tag 29 stops host-side forwarding too,
    provided ceilings are enforced at CHECK.
    *Socket hygiene:* the parent is the runtime directory — VERIFIED (a real
    directory, this uid's, no group or other bits), never created and never
    chmodded, and anything else REFUSES startup naming `XDG_RUNTIME_DIR` and
    leaves it byte-unchanged (the `/tmp` fallback is refused: a root daemon
    would otherwise chmod `/tmp`); that verified private parent is what keeps
    the socket unreachable before its mode is set; every accept checks the
    peer's uid (the IPC listener's precedent); a stale socket is classified,
    probed and unlinked with a WARN when something was answering there; and
    startup WARNs the configured seat and socket path. *Amended 2026-09-20
    (same ruling).* It read "the 0700 parent exists before the bind … a stale
    socket is unlinked under the daemon lock". The `StateLock` no longer
    covers the path: the door follows the IPC listener under the documented
    one-daemon-per-runtime-directory model, and the leftover unlink (unset
    key) runs AFTER the IPC bind, which proves this daemon owns the
    directory's name — not that a previous holder is dead
    (`docs/future/0020`, amended in the same commit to name the door: a
    second daemon sharing the runtime directory with its key unset unlinks a
    live neighbour's door). *Trust statement:* the host
    door extends the dialing seat's uid trust domain to that seat's forwarded
    grants, and its domain is never wider than the IPC listener's — the
    processes at this uid that can reach the daemon's runtime directory; a
    sandbox is not one. (Amended 2026-09-20, same ruling: the set this
    statement already described by its powers is now the admitted set by
    construction. It is strictly narrower in one case — the IPC listener will
    bind in a world-accessible `/tmp` fallback and the door refuses to.) Any
    same-uid process, un-sandboxed harnesses included, can ask,
    its requests are indistinguishable from the operator's own, and it can
    turn the door ON by editing the launch default, restarting the daemon and
    arming the pair through the owner's IPC authority it shares. "Hand-edited,
    not on the app's write surface" is a control against the app and IPC
    callers, not against that process; config write access and the owner's
    issue authority are both inside the door's trust domain, and the
    authority controls that stand outside it are the key-holding seat's
    requester row and an organization ceiling. `proxenos-ssh enable` rewrites its
    reserved comment and writes a LIVE `IdentityAgent` line only under an
    explicit opt-in flag that refuses unless the door's socket exists — a
    dangling `IdentityAgent` would hide the operator's normal agent keys for
    every `.mesh` host, and a live one REPLACES the operator's agent for hosts
    named `*.mesh` (only K's covered keys are offered) — and never on Windows.
    *Amended 2026-09-19/20 (R1 as ruled; MEASURED on OpenSSH 10.3p1).* It read
    "refuses unless the forward key is set" (P4-52's amendment says why that
    failed open) and "REPLACES the operator's agent for those hosts"
    unqualified. ssh keeps the FIRST value it obtains: the line wins a direct
    `<uuid>.mesh` name when the Include sits above the operator's `Host *`, and
    LOSES a short alias to an `IdentityAgent` the operator set earlier unless
    the alias's own block carries the line above it (P4-52's `ssh -G` table). Default
    off; narrow grants. Rejected: a per-connection socket created by
    `proxenos-ssh dial` (serves only `.mesh` destinations and depends on when
    OpenSSH opens the agent), a long-running client helper with a new IPC
    mode-switch door (more surface for the same trust domain), descoping
    host-side (the `ForwardAgent` replacement would stay unproven for the
    human case).
15. **The review ladder.** Light at design, heavy once at code-complete,
    never both at full scale: the design-level threat-model pass that ran on
    this text before the wire froze ([record](phase-4-threat-model-review.md))
    — the gortyn/1.1 approval-surface defect surfaced only because one ran
    pre-freeze; then a cross-model correctness round; the heavy code-complete
    security review is gortyn/4.2's ship gate (phase 3's 3.1 precedent), once
    for the phase; narrow one-lens adversarial passes on the G5 and G6 rigs at
    their design time.

## Producer dependency

Phase 3 (the protocol core crate untouched; the daemon door
behaviour-unchanged); phase 1 (`requester_device_uuids`, the
`allow_self_requester` rule — "any requester" is never the default — the
shared verify path, `covered_signing_keys`, the counted ledger); phase 2 (the
tenant, sweep, install-wake, dial-leg and pin patterns, and the loopback-only
seats the demo runs against); ADR 0031 (unbuilt — decision 10); ADR 0035
(Draft — decision 5 stays non-widening under its ceiling shape and names the
one limitation).

## The normative surface

Internal implementation shape is the builder's. What follows is normative;
every tag and string is append-only from birth. If one looks wrong at build
time, stop and ask.

### The `proxenos/agent/1` wire

Length-prefixed prost over one `MeshStream`: a `u32` big-endian byte length,
then the message. The agent module enforces ITS OWN caps on the length claim,
before allocation — the shared `coord` reader's cap is a fixed 4 MiB constant,
so it is parameterized or not used: `AGENT_OPEN_MAX_LEN` = 1,024 bytes on the
FIRST frame in EACH direction — the open the server reads and the decision
the dialer reads (the maximal encoding of the DEFINED open fields is 144
bytes — a 36-byte `correlation_id`, a 36-byte `sandbox_id` and a 64-byte
hash, plus 8 bytes of tags and lengths; permitted unknown fields can make
the encoding larger, still within the 1,024-byte cap — and any member
reaches this frame before membership is resolved); `AGENT_MAX_FRAME_LEN` =
the broker's `MAX_FRAME_LEN` (262,144) + 64 bytes thereafter (the COMPUTED
prost overhead of a maximal `AgentRequest` is 8 bytes — two tag bytes and
two 3-byte length varints).

```proto
// dialer → server: the ONE first frame of every stream.
message AgentOpenFrame {
  // Canonical lowercase hyphenated UUID, else the open refuses `malformed`.
  // Dialer-asserted; audit-only; never authority; uniqueness not required.
  string correlation_id = 1;
  // Absent = a host-side or unattributed request. MUST-IGNORE for
  // authorization under every v1 grant profile.
  AttestedPrincipal principal = 2;
}
message AttestedPrincipal {
  string sandbox_id = 1;            // canonical UUID, else the open refuses
  string recipe_content_hash = 2;   // 64 lowercase hex, or empty (a raw create has none)
}

// server → dialer: exactly one per stream, always ATTEMPTED.
message AgentDecision {
  oneof body { AgentAccepted accepted = 1; AgentRefused refused = 2; }
}
message AgentAccepted {}
message AgentRefused { string reason = 1; }   // append-only vocabulary, verbatim

// Every frame after an acceptance, both directions.
message AgentFrame {
  oneof body {
    AgentRequest request = 1;    // dialer → server ONLY
    AgentReply reply = 2;        // server → dialer ONLY, only while a request is pending
    AgentRefused refused = 3;    // server → dialer ONLY, only while a request is pending
    AgentProgress progress = 4;  // server → dialer ONLY, accepted-idle or request-pending
  }
}
// Exactly ONE ssh-agent protocol message: the type byte then its payload.
// The agent protocol's own length prefix is NOT carried (one length, one
// parser); 1 ≤ `message.len()` ≤ the broker's MAX_FRAME_LEN.
message AgentRequest { bytes message = 1; }
message AgentReply   { bytes message = 1; }
message AgentProgress {}
```

**State machine.** Requests on one stream are strictly sequential, and that
is ENFORCED: a `request` received while one is pending ends the stream before
any verdict, upstream contact or spend FOR THE SECOND REQUEST (the broker's
bind and taint state is order-dependent). A spend already made for the first
request remains spent (decision 11). Each arm is legal only in its annotated
direction and states; progress is legal both accepted-idle and request-pending.
A recognized arm that is illegal where it arrives ends the stream. After
acceptance an absent or unrecognized body is ignored and resets no timer; an
absent decision body is fatal. The open has no `body`: a missing or invalid
`correlation_id` refuses `malformed`. Unknown FIELDS are ignored everywhere.
Every inner-message fault is a per-request `refused` or a stream end, NEVER
a connection close (the local driver's socket-close maps to a stream end
here), so one stream cannot take a peer's other streams down. Which of the
two it is follows the untouched core's own classification where the core
has one, and the tenant's own rule where it does not; either way no
implementation chooses:

| Event on an accepted stream | Outcome | The key-holding seat's row |
|---|---|---|
| A frame that does not decode as its expected message; a length claim over the cap; a recognized arm in an illegal direction or state; a second `request` while one is pending; an inner `message` that is EMPTY or above the broker's `MAX_FRAME_LEN` (the core's framing treats both as fatal `FrameError`s and its encoder cannot even encode them, so there is no core reason to relay — the tenant checks them itself, before the core sees the bytes) | the stream ends (reset), nothing is replied | `agent.connection_closed{framing}` |
| An inner message the core REFUSES with a FAILURE reply and a refused record — a forbidden message type, a malformed to-be-signed blob, a bind it cannot verify | `refused{reason}` with the core's reason verbatim; the stream stays up | `agent.request{refused}` (budgeted) |
| An inner message the core treats as a FRAMING error on the re-framed bytes (`Connection::next` returns `Err`) | the handler answers `End`: the stream ends, no frame | `agent.connection_closed{framing}` |
| An upstream that ANSWERS, with its own `SSH_AGENT_FAILURE` / `EXTENSION_FAILURE` (added by the gortyn/4.2 security review, which found this row missing) | the core maps it to `Outcome::Refused{upstream_failed}` and the seat crosses it TYPED, discarding the byte; the stream stays up | `agent.request{refused, upstream_failed}` (budgeted) |
| An upstream I/O or framing fault on a request (the local driver's refuse-then-close) | the handler answers `RefusedThenEnd{reason}`: `refused{reason}` is written, then the stream ends | `agent.request{refused}` then `agent.connection_closed` with the local driver's own close reason for that fault — `io` or `framing` (`UpstreamError::close_reason`) |
| The supervisor is gone when the key record is reported (`SupervisorGone`) | the handler answers `End`; the request has no terminal outcome, as a cancellation (P4-25): the spend and the `grant.allowed` row stand | `agent.connection_closed{mesh_closed}`, no request row |
| Dialer FIN with no request pending | a clean end | `agent.connection_closed{eof}` |
| Dialer FIN or reset while a request is pending; a FIN inside a partial outer frame (which is a framing fault, and takes precedence over the clean-FIN row) | the request is CANCELLED: no reply is written, the stream's upstream connection closes, a use spent at the verdict stands (P4-25) | `agent.connection_closed{eof}` (FIN) or `{io}` (reset) or `{framing}` (partial frame) |
| A reset with no request pending; a gap timeout at the dialer; a dead carrying connection | the stream ends | `agent.connection_closed{io}` |
| The carrying connection closes under the seat's own hand — the sweep, shutdown | every accepted stream on it ends the same way | `agent.connection_closed{mesh_closed}` per stream |
| The decision frame cannot be written | the stream ends; a decision is ATTEMPTED, never guaranteed delivered | the open-time refusal row, if the decision was a refusal, stands; an acceptance that failed to write leaves no row |

The DIALER's side of the same faults: a `reply` or `refused` it cannot
decode, an empty or over-cap reply, an arm in an illegal direction or
state, or a partial frame at FIN is a wire violation the dialer answers by
ending the stream and its local connection — the pending request gets the
FAILURE byte and its row records `stream_lost` (whose definition includes
"or the reply violated the wire"), and the local `agent.connection_closed`
row records `framing`; the key-holding seat observes only a reset (`io`).
*Amended 2026-09-23 (the gortyn/4.6 whole-branch review, F-17; the
operator's ruling).* The same holds for a violation on the key-holding seat's
DECISION frame at open (an empty decision, an over-cap claim, bytes that do
not decode). The dialer's handshake RESETS the stream, the door records the
request row `peer_unreachable` (the row reason stays the path's), and it
closes the local connection `framing`, not `mesh_closed`. Before the fix the
handshake reported such a violation as an unreachable path, and the door
closed `mesh_closed`.
*Corrected 2026-12-16 (coordinator-roles part 1,
`rr-coord-roles-refusal-log-1`):* the table gains one event. When the mesh
layer's carrier check refuses the requester at a later request, the accepted
stream ends with no frame, and its row is
`agent.connection_closed{mesh_closed}` with no request row. The carrying
connection can still be open then; closing it is the sweep's. At open, a
requester that check refuses is sent no decision frame, so "exactly one per
stream, always ATTEMPTED" above holds for the opens it admits.

An unaccepted stream (refused at open, or timed out before its open) writes
no close row — its open-time refusal row is its whole record — and neither
does an accepted stream that carried no request (decision 8): `ended` is
still called, with `requests = 0`, and the session writes nothing.

**Open-time refusals**, in this order, none contacting the upstream:
`malformed` (the open frame); `peer_not_member` (unresolvable, or the
requester's cert expired); `self_dial`; `peer_stream_limit` (the per-peer
bounds); the seat's own faults under their own registered reasons
(`no_grant_set`, `grant_set_scope_mismatch`, `subject_seat_not_member`,
`subject_user_unknown`); and `no_matching_grant` iff NO `ssh-signing` record
names this requester — prompt-marked records INCLUDED, so a requester whose
only coverage needs a human still opens, sees its keys withheld and is told
`prompt_unavailable` per request. A member that is not a named requester
holds no stream open past one frame — and that holds for the stream's whole
life, not only at its open: the naming gate is re-applied PER REQUEST from
the request's own snapshot (the same read the sign pre-check's key list
comes from, P4-18), so a request from a requester NO record names any
longer is answered `RefusedThenEnd{no_matching_grant}` — refused, budgeted,
and the stream ends; the next open is refused the same way. Omission
therefore cuts an already-open stream at its next request, whatever the
request is and whether or not a key was ever recorded on the connection
(the round-2 follow-up: an identities-only stream has no key record for the
sweep to act on, so without this rule it would keep being served, empty,
until detach).
*Corrected 2026-12-16 (coordinator-roles part 1,
`rr-coord-roles-refusal-log-1`):* every refusal in this list, `malformed`
and `peer_stream_limit` included, is sent only to a requester the mesh
layer's carrier check admits. Any other requester gets no refusal, and its
open leaves no row at all (the log line is in locked decision 3's
correction).
*Amended 2026-09-23 (the gortyn/4.6 whole-branch review, F-37 with F-52;
the operator's ruling).* `grant_expired` joins this vocabulary, beside
`no_matching_grant`: a requester whom `ssh-signing` records DO name, but only
records whose window has CLOSED, is refused `grant_expired` rather than
`no_matching_grant`, at open and per request (`RefusedThenEnd{grant_expired}`
on an already-open stream). That is what this seat's local door already says
for the same lapse, and it is what the fleet will show at the 2026-12-20
grant lapse. The reason was already registered and is not one the dialing
door authors, so the dialing seat's relay gate records it verbatim (the 36
are unchanged). A record whose window has not OPENED yet (a scheduled grant)
is never `grant_expired`. The verdict first splits not-yet-valid from
expired (F-52, a `proxenos-grants` defect older than this phase), so a
requester named only by scheduled records names nobody at this instant and
is refused `no_matching_grant` until its window opens.

**Timers.** `FIRST_FRAME_TIMEOUT` 30 s on the open and decision frames (both
ends; ends the stream only); `AgentProgress` every 10 s from ACCEPTANCE until
the stream ends; a 60 s dialer gap timeout for the stream's whole life, reset
by any RECOGNIZED frame (the `proxenos/inference/1` constants). A gap timeout
ends the stream and therefore the local connection. Stream FIN from the
dialer is a clean end; a reset or a dead connection is not — and a wire
violation on EITHER side is answered with a RESET, never a FIN: today's
`MeshStream` exposes only read and write halves whose drop FINISHES the
send side (the pinned `noq` calls `finish` on drop), so 4.1 gives it an
explicit `reset()` and every "the stream ends" row that names a violation
uses it; a fake stream that treats drop as reset proves nothing (P4-6).
Close codes are
reused, none added: `CLOSE_REVOKED` with `grant-revoked` for grant-coverage
loss, or `revoked` for membership loss (the existing sweep runs membership
first); `CLOSE_PROTOCOL_ERROR` with `agent-not-served` for the no-handler
leg and with `agent-connection-limit` for a connection over the per-peer
connection bound (closed at registration, P4-7).
The corresponding supervisor `GoneReason` strings are `grant_revoked` and
`revoked`; these are distinct from the agent row's `mesh_closed` reason.
*(2026-12-25, coordinator-roles part 1: `revoked` also closes for a lost
capability key; the closing seat's own log then says `keyless(local)` for its
own key and `keyless(peer)` for the peer's.)*

### Registry, kind, handler seam

`pub const AGENT_ALPN: &[u8] = b"proxenos/agent/1";` · `ConnKind::Agent` ·
`MeshConfig::agent_handler: Option<Arc<dyn AgentHandler>>`. The cross-crate
seam (`proxenos-mesh` → `proxenos-daemon`):

```rust
pub struct AgentOpen { pub correlation_id: String, pub principal: Option<AttestedPrincipal> }
pub struct AttestedPrincipal { pub sandbox_id: String, pub recipe_content_hash: String }
pub enum AgentOpenVerdict { Accepted(Box<dyn AgentSession>), Refused { reason: String } }
pub enum AgentOutcome {
    Reply(Zeroizing<Vec<u8>>),
    Refused { reason: String },
    /// Write `refused{reason}`, then end the stream — the local driver's
    /// refuse-then-close for an upstream I/O or framing fault.
    RefusedThenEnd { reason: String },
    /// End the stream with no frame — the core's framing `Err` on the
    /// re-framed bytes, or a gone supervisor.
    End,
}

#[async_trait::async_trait]
pub trait AgentHandler: Send + Sync {
    /// Judge one stream's open against `set`, snapshotted for this call.
    async fn open(&self, peer: MeshId, set: AuthorizedSet, open: AgentOpen) -> AgentOpenVerdict;
    /// Sync, no I/O, never spends: may a connection served `key_fp` stay up?
    /// An unresolvable peer retains nothing.
    fn retains_key(&self, peer: MeshId, set: &AuthorizedSet, key_fp: &str) -> bool;
}
/// Why an accepted stream ended, as the mesh layer observed it: the daemon
/// owns the audit row, the mesh layer owns the transport fact. `Local`: the
/// handler's own `End` / `RefusedThenEnd` (it already knows why).
pub enum AgentStreamEnd { Fin, Framing, Io, MeshClosed, Local }

#[async_trait::async_trait]
pub trait AgentSession: Send {
    /// One request. `peer` and `set` arrive PER REQUEST — the session holds
    /// no resolved requester. An allowed signature's key is reported through
    /// `keys` BEFORE any upstream contact.
    async fn request(&mut self, peer: MeshId, set: AuthorizedSet, message: Zeroizing<Vec<u8>>,
                     keys: &dyn AgentKeySink) -> AgentOutcome;
    /// Exactly once, after the last `request` returned or was cancelled:
    /// the session writes its close row here (`Drop` cannot tell a clean
    /// FIN from a framing fault, and cannot await the audit log).
    async fn ended(self: Box<Self>, end: AgentStreamEnd, requests: u64);
}
pub enum AgentKeySinkError { SupervisorGone, ConnectionGone }
#[async_trait::async_trait]
pub trait AgentKeySink: Send + Sync {
    /// Resolves after the supervisor has RECORDED `key_fp` on this
    /// connection and re-checked it under the current set. `ConnectionGone`:
    /// the entry vanished or that re-check closed it — end the stream, never
    /// contact the upstream.
    async fn served(&self, key_fp: &str) -> Result<(), AgentKeySinkError>;
}
```

`GrantPlane::covered_signing_keys` reads the LIVE membership handle today, so
the per-request snapshot rule needs an `_against(set)` sibling (the
`verify` / `verify_against` pair's shape). The dial side mirrors `SshClient`:
`AgentClient::open(peer_device_uuid, AgentOpen) -> Result<AgentDialed,
A2aCallError>` (`stream`, `path_open`, `reused`), and a client stream whose
round trip consumes progress frames and applies the gap timeout; a dead
stream is a TERMINAL error — the client stream is never re-opened. The dial
leg registers the connection before first use, handler-free (the `WeDialed`
exemption's twin); its stale-cache fall-through applies only when opening a
stream for a NEW local connection.

### Engine-plane grant, recipe and spec fields

```proto
// capabilities.proto — gortyn/4.3. Exact uuid-set subset attenuation; never
// template-seeded; recipe-declared + pre-issued by recipe_launch, or
// owner-issued User-bound to arm the config-declared host door.
AgentForwardGrant agent_forward = 29;
message AgentForwardGrant { repeated string target_device_uuids = 1; }

// recipes.proto — requires agent_brokering; canonical device uuid; old
// descriptors decode absent.
string agent_forward_target = 26;

// sandbox.proto — AgentSocketMountProto; 2 and 3 are present together or not at all.
string forward_target_device_uuid = 2;
string forward_capability_id = 3;
```

`grant_kind_str` = `"agent_forward"`. The owner template set stays **8** and a
fresh owner session's `capabilities_issued` stays **7**. No prover predicate
(the prover models `HostPattern` and the factor-grant bindings only), no
migration (recipes are a descriptor BLOB; `grant_kind` is unconstrained TEXT).

### Configuration

| Key | Where | Behaviour |
|---|---|---|
| `serve_agent` | `[mesh]`, file-only | absent = OFF; `true` injects the handler and offers the ALPN; no resolvable `ssh_agent_socket` ⇒ startup refusal; Windows ⇒ startup refusal *(removed at gortyn/8.2, P8-12; noted 2026-10-22)*; when set, startup WARNs one line per installed `ssh-signing` record naming a peer requester — the rows going LIVE — and again on any install that adds or changes one while serving (warn, never refuse; no set installed ⇒ WARN that the list is unknown) |
| `ssh_agent_forward_seat` | `<state_dir>/config.toml` top level; `--ssh-agent-forward-seat` ▸ `PROXENOS_SSH_AGENT_FORWARD_SEAT` ▸ file; NOT on the app's write surface | unset ⇒ no host door socket exists (a leftover is unlinked); a canonical device uuid ⇒ the door beside the IPC socket, `<runtime dir>/proxenos-<uid>-agent.sock` (amended 2026-09-20: was `<state_dir>/ssh/agent.sock`); a runtime directory that is not a private real directory of this uid, or a path over `sun_path` ⇒ the DAEMON refuses startup (not merely the door) naming `XDG_RUNTIME_DIR` — e.g. launched with neither `XDG_RUNTIME_DIR` nor `TMPDIR`, the `/tmp` fallback; requires `[mesh]` (else startup refusal); equal to the local seat ⇒ startup refusal; Windows ⇒ startup refusal *(removed at gortyn/8.3, P8-19; noted 2026-10-22)*; on Windows the door is the daemon pipe's `-agent` twin, SDDL-scoped (gortyn/phase-8 decision 7); startup WARNs the seat and the socket path |
| `proxenos-ssh enable --identity-agent` | client flag | writes the live `IdentityAgent` line (the IPC socket's sibling, for hosts named `*.mesh`); refuses unless the host door's socket exists — an `lstat`, never a connect, never a config read (amended 2026-09-19/20, R1: was "unless the forward key is set in the resolved config", which fails open before a restart); switching variants needs `--force` and a forced regenerate names the flip; without the flag the line stays a comment; refused on Windows *(until gortyn/8.3: written as `//./pipe/<name>-agent`)* |

**Update (2026-12-29, #1172):** `proxd join` now writes a settings file of its
own, `join.toml`, which stands under `config.toml` and turns the mesh on as a
`[mesh]` table does.

Configuration never widens what a signed artifact authorizes to a SEAT. It
does decide which local principals may exercise that seat's authority, and
`ssh_agent_forward_seat` is the one key that extends it to the whole uid —
which is why write access to the launch default is inside the door's trust
domain (decision 14).

### Audit payload fields and reason sets

```proto
// AgentRequestPayload — appends. `peer_device_uuid` is the OTHER seat: the
// requester on served rows, the upstream seat on dialed rows.
string peer_device_uuid = 27;                   // empty = local
string direction = 28;                          // served | dialed | empty (local)
string correlation_id = 29;                     // canonical uuid, else empty
string peer_attested_sandbox_id = 30;           // served rows only
string peer_attested_recipe_content_hash = 31;  // served rows only
// The tag-29 capability a forwarding door checked: `presence_capability`
// carries only tag 28's, and a denial must say which.
string forward_capability = 32;
// Present on a row for a request that CROSSED the tenant — the key-holding
// seat's row for a received request, the dialing seat's row for a forwarded
// one — counting from 0 per stream. Absent otherwise: a local row, an
// open-time refusal, a request refused before forwarding. Zero is a real
// index, so presence is explicit.
optional uint64 request_index = 33;
optional uint32 suppressed = 34;                // refusal EVENTS withheld since the last written one

// AgentConnectionClosedPayload — appends.
string peer_device_uuid = 6;
string direction = 7;
string correlation_id = 8;

// GrantDeniedPayload — append (the `mesh.snapshot_rejected` mould).
optional uint32 suppressed = 7;
```

For both `suppressed` fields, present zero reports no withheld rows; absent
means suppression accounting is not reported (including older/local producers).
Zero and absence are distinct under the scalar-presence invariant.

On the mesh path `GrantDeniedPayload.presenting_endpoint_id` is filled (the
admission precedent). On `direction = dialed` rows `posture`,
`key_covered` and `advisory_denial` are EMPTY — no local grant verdict ran.
The enforcement point stays `ssh_signing` — one point, two listeners.

Reason strings, and the set each joins. The `agent.request` reason vocabulary
gains `self_dial`, `peer_stream_limit`, `sign_capacity` (key-holding seat) and
`unregistered_refusal_reason`, `peer_unreachable` (the dial or the open
failed), `stream_lost` (the stream or connection died, the reply violated
the wire, or the gap timeout fired, after a request was sent) — the last two
produced by the daemon door's own mapping, the broker crate untouched. The
`agent.connection_closed` reason
set gains `mesh_closed` (the carrying stream or connection ended) and
`door_closed` (the host door's listener was shut); a wire violation closes
under the existing `framing`. `proxenos-audit` gains ONE registered array for
the `agent.request` reason vocabulary (the broker crate's 34,
`capability_denied`, and this phase's six), held in lockstep with the broker
crate by a source-scrape test (the
`grant_denial_reasons_match_the_deny_reason_source` mould) — today that
vocabulary is pinned only inside the broker crate's test file although it
rides the hash chain. The dialing seat's relay gate is membership in that
array, minus the reasons the dialing door itself authors (P4-41 as amended
2026-09-19 — `DOOR_AUTHORED_REASONS`, 36 accepted of the 41 registered).
`GRANT_DENIAL_REASONS` is a strict subset of the array and so is not a separate
disjunct; the shipped predicate never consulted it.

## Milestones and gates

One code feature branch, **`gortyn/phase-4`**, cut from `main`; its PR to
`main` opens as a DRAFT at the first push (CI's `pull_request` trigger is
unfiltered, so every push runs every lane — Windows included — and that run
is the accepted-tree verdict and the only place evidence is collected).
Milestone work arrives by sub-PRs into the feature branch, merged without
waiting for their own full lanes (bar: `scripts/gate.sh fast`, plus
`gate.sh win` when a shared file moves). `main` moves ONCE, at the close.
Labels `gortyn/4.x`; evidence `results/M4.x.jsonl`.

| Milestone | Scope | Gates |
|---|---|---|
| **4.1 the wire, INERT** (mesh crate + supervisor; no daemon handler) | the `agent` module (grammar, caps, the state machine, timers, per-stream tasks, the per-peer bounds), `AGENT_ALPN` + `ConnKind::Agent`, the handler seam, the key-record event with its write-site guard, the sweep clause, the client stream (`AgentClient`, exercised by rig tests only — its registration, cache and revoked-peer evidence is P4-44, owned by 4.3); the idle-timeout MEASUREMENT. No configuration can serve — the gortyn/1.1 Chunk-C "wired and inert" precedent | P4-1…10 |
| **4.2 the key-holding seat** (daemon) | per-request resolution + verdict, every-posture enforcement, the open-time refusals, identities, the sole-parser rule, the key record before upstream contact, retention, the bounds and the refusal-row budget, `serve_agent` with its refusals and WARNs, the audit fields and reason array, spend-at-verdict; **the heavy code-complete security review is this milestone's ship gate** | **G6 on a rig, BOTH orderings**; P4-11…31 |
| **4.3 the dialing seat, sandboxes** | tag 29, the recipe + spec fields, `recipe_launch` pre-issuance, the forwarding door (the crossing set, the 1:1-for-life rule, reasons relay), the client surfaces; a light review of what it adds | **G5 baseline taken, bracket PROPOSED**; end-to-end rig; P4-32…47 |
| **4.3a the evidence-record schema** (docs + tools; a point milestone on the byzantion `M10.5a` precedent — renumbers nothing) | `M4.1` / `M4.2` converted to the referenced schema `M4.3` introduced; `tools/evidence` (build · validate · resolve) and the registry; the rule for when a work item carries a record at all (`docs/plan-template.md` §Evidence); the check in CI's `docs-tracker` job and the pre-push hook | the three records green at their OWN revs; no record of its own — the gate expresses the claim |
| **4.4 the host door, `enable`, client docs** | decision 14; the OpenSSH probes | P4-48…53 |
| *fleet-ops window* (not a milestone) | the October ceremony: the validity refresh UNCONDITIONALLY before ~2026-10-07 (certs lapse 2026-10-14, the signing grant 2026-10-24; mac-dev is `on`, so a lapse is a silent git outage in sandboxes); the first forwarding grants and the counted record ride it iff their window covers the projected 4.6 date (the class ceiling is 90 days), else a second window precedes 4.6 — minting early is safe because the records are inert until a seat serves. ***As run, 2026-09-21*** *(the early window, ruled 2026-09-19): epoch 22 → 23, grant seq 4 → 5; every record — the six standing ones renewed under new ids, plus the counted record (N = 20), its control, the demo's own and a second tier's — runs to 2026-12-20; the certs run only to 2026-10-21, because cert validity is a 30-day constant in the signer (`future/0130`), so the CERT half of this row recurs and 4.6's own G6 ceremonies carry it. Record: `results/M4-fleet-ops.md`.* | — |
| **4.5 Windows unchanged** (**requires mjolnir**) | five checks; a separate checkout (its main checkout is dirty on another branch); `cargo-nextest` is not installed there | P4-54 |
| **4.6 evaluate + close** | G5 ratified or retained; G6 on the real fleet, both orderings; the counted budget exercised; the joint demo recorded; the Checkpoint with a SCHEDULED N; the invariants delta lands; `0.27.0` | **G5–G6** rulings; P4-55…60 |

### Numbered normative items

One obligation per number — or, where a number bundles several, one close
line per sub-obligation, below — each observable from a test. None closes
without a per-item close-text line: what shipped, the deviation, the pinning
test *proved to discriminate* (a splice that turns it red, run id recorded).
Where a number bundles independently falsifiable obligations (P4-1, P4-8,
P4-32, P4-49, P4-54 among them), its close text carries ONE LINE PER
SUB-OBLIGATION — `P4-1a`, `P4-1b`, … in the close text only, each with its
own splice or, for a documentation deliverable, its own artifact check — so
one passing test cannot stand in for an uncovered sibling (ruled 2026-09-17,
Codex round Q12; the numbers themselves do not change).

**4.1 — the wire**
- **P4-1** `AGENT_ALPN` and `ConnKind::Agent` are appended and frozen by
  literal; the ALPN is offered iff `agent_handler` is configured; an inbound
  connection with no handler closes `agent-not-served` (the handler-off leg
  runs with every OTHER conditional service on).
- **P4-2** The open frame: a non-canonical `correlation_id` or a malformed
  slot refuses `malformed`; an absent slot is accepted; unknown fields are
  ignored. An empty decoded open has a missing `correlation_id` and refuses
  `malformed`; the open has no oneof body. An absent decision body is fatal.
  Raw-byte vectors are committed for every message.
- **P4-3** The caps, enforced on the LENGTH CLAIM before allocation by the
  agent module's own reader: `AGENT_OPEN_MAX_LEN` on the first frame;
  `AGENT_MAX_FRAME_LEN` thereafter (a maximal legal request round-trips, one
  byte more ends the stream); an inner `message` that is empty or above the
  broker's cap ends the stream `framing` before the core sees a byte (the
  core's own framing treats both as fatal, and its encoder refuses them).
- **P4-4** The state machine: a `request` while one is pending ends the
  stream before any verdict, upstream contact or spend for that second request;
  any first-request spend stands. Each recognized arm arriving in the wrong
  direction or state ends the stream (four vectors);
  an absent or unrecognized body after acceptance is ignored and resets no
  timer.
- **P4-5** A first-frame timeout (either end) ends that stream only.
- **P4-6** A refusal — at open or of a request — and every inner-message
  fault end at most the stream; the connection stands, and a peer cannot drop
  its own live streams by opening one it knows will refuse. Each row of the
  terminal table has a vector: an inner message the core refuses crosses as
  `refused` with the core's reason and the stream stays up; one the core
  treats as a framing error ends the stream; the dialer's FIN mid-request
  cancels with no reply; `ended` is called exactly once per accepted stream
  with the observed `AgentStreamEnd`, and never for an unaccepted one; a
  violation ends the stream with a real transport RESET (the peer observes
  `io`, never `eof`) — pinned over the real adapter, not a fake stream.
- **P4-7** The per-peer bounds are kept per PEER at the supervisor's one
  registration point: concurrent agent streams across ALL that peer's agent
  connections (starting hypothesis 64, the local door's 32 driven + 32
  queued, settled against the transport's own stream limit at build), and
  serving agent connections per peer (an honest dialer caches and reuses
  one). Over the STREAM bound is the typed refusal `peer_stream_limit`, never
  a hang. Over the CONNECTION bound there is no stream to refuse on (ruled
  2026-09-17, Codex round Q07): the excess connection is closed at the
  registration point with `CLOSE_PROTOCOL_ERROR` and the reason string
  `agent-connection-limit`, never registered; the peer's existing
  connections and their streams are untouched — a registration refusal, like
  membership, not a stream refusal.
- **P4-8** The server emits `AgentProgress` on the 10 s cadence from
  acceptance until the stream ends; the dialer's 60 s gap timeout runs for
  the stream's whole life, is reset only by a recognized frame, and ends that
  stream. An idle accepted stream outlives the QUIC idle timeout. The
  idle-timeout measurement is recorded and a tree comment is corrected only
  where the measurement shows it wrong.
- **P4-9** No code path offers 0-RTT on this ALPN — pinned by a source scrape
  over the transport crate (the mechanism lives in `proxenos-ipc`'s dial,
  shared by every ALPN).
- **P4-10** The key record is accepted only for a `ConnKind::Agent` +
  `TheyDialed` entry (the write-site guard); the agent grant-coverage clause
  closes a coverage-lost agent connection and SPARES every other kind on the
  same peer; a connection with zero records survives THIS CLAUSE. Membership,
  relay ceiling and unrelated ssh-admission coverage stay valid in this test.
  An install wake that lands
  before the record is processed is closed by the record-time re-check; an
  install wake sweeps without waiting for a tick. (The discriminating
  control is the phase-2 one: a live NON-agent connection on the same peer
  is still registered after the sweep. To discriminate the WRITE guard,
  separately aim a key-record event at a non-agent or `WeDialed` entry and
  assert its record set stays empty; survival alone is also protected by the
  sweep's kind/direction conjuncts and cannot prove the write guard.)

*Close texts (2026-09-17, gortyn/4.1 — the wire, INERT; no daemon handler
exists, so no configuration of this tree can serve a request. Evidence
`results/M4.1.jsonl`, collected on CI run 35306588346 at `b18e6491` — every
lane green, Windows included; verdict MET).* One line per
numbered item — what shipped, how it differs from the spec, which test pins
it and the red that proved the test discriminates. Run ids are local
`cargo-nextest` ids on the `gortyn/4.1-wire` worktree; the accepted-tree
verdict is CI run 35306588346 on PR #337.

- **P4-1 — the ALPN and the kind.** Shipped: `AGENT_ALPN =
  b"proxenos/agent/1"` and `ConnKind::Agent`, appended; the ALPN offered by
  `start()` iff `MeshConfig::agent_handler` is `Some`; `register()`'s
  no-handler leg closes `CLOSE_PROTOCOL_ERROR` / `agent-not-served`; the
  outbound `Direction::WeDialed` leg registers handler-free (the
  inference/ssh exemption's third instance). Differs from the spec: nothing
  — and deliberately NO directory service string, decided against rather
  than deferred (decision 2). Pinned by
  `agent_alpn_binds_fail_closed_on_a_configured_handler`, whose handler-OFF
  leg runs with a2a, inference, coord AND ssh all configured, so a refusal
  cannot be "this supervisor refuses everything"; the literal is frozen in
  `alpn_registry_literals_are_frozen`; the routing arm is
  `register_routes_agent_fail_closed_inbound_and_registers_the_outbound_dial_leg`.
  DISCRIMINATED: making the offer unconditional turns the fail-closed test
  red at "an unconfigured agent tenant must be UNREACHABLE, not merely
  refusing" (run `a22fe9a5-adfc-4f82-ab08-6b12fce315d7`).
  *Pinned 2026-09-23 (gortyn/4.6, future/0140):* one line per sub-obligation,
  as the rule requires. (a) The ALPN offered iff a handler is configured —
  above (`a22fe9a5`). (b) The literal freeze:
  `alpn_registry_literals_are_frozen` red on the literal changed
  (`20260923-223954Z-29270-000000`); `ConnKind::Agent` has no literal of its
  own, so NEW `every_alpn_literal_routes_to_its_frozen_kind` freezes the route
  by the wire bytes for all six kinds (red `20260923-225310Z-62286-000000`).
  (c) The handler-off leg with EVERY other conditional service on:
  `register_routes_agent_fail_closed_inbound_and_registers_the_outbound_dial_leg`,
  strengthened (a mis-gated arm stayed green before it,
  `20260923-224327Z-35232-000000`; red `20260923-225314Z-62601-000000`).
  [`results/M4.6-pins.md` §P4-1](results/M4.6-pins.md#p4-1).
- **P4-2 — the open frame.** Shipped: `correlation_id` canonical-checked,
  the attestation slot's `sandbox_id` canonical and `recipe_content_hash`
  64-lowercase-hex-or-empty, all judged in `decode_open` — the MESH layer
  owns the grammar so a handler never sees a malformed open; an empty
  decoded open has a missing `correlation_id` and refuses `malformed`;
  unknown fields ignored; an absent decision body is fatal at the dialer.
  Differs from the spec: the prost message is named `AttestedPrincipalProto`
  so the decoded seam type can keep the spec's `AttestedPrincipal` name —
  a Rust type name, not a wire fact. Pinned by
  `the_open_frames_field_rules` (10 cases),
  `unknown_open_fields_are_ignored`,
  `a_malformed_open_refuses_without_consulting_the_handler` (which also
  asserts the handler saw nothing), and raw-byte vectors at
  `tests/vectors/agent/` under `agent_wire_vectors_are_byte_identical` +
  `agent_wire_vectors_decode_to_their_messages` — the PAIR is the claim,
  since a byte-compare alone passes against a decoder that stopped
  understanding the bytes and a decode alone passes against a renumbered
  tag. `open-full.bin` is 144 bytes, independently confirming the normative
  surface's own computation.
  *Pinned 2026-09-23 (gortyn/4.6, future/0140):* every open-frame rule has its
  own splice and red on `the_open_frames_field_rules` (five runs), the absent
  decision body on `a_violating_decision_is_a_protocol_error_and_resets`
  (`20260923-224404Z-37513-000000`), the vectors on
  `agent_wire_vectors_are_byte_identical`; "unknown fields ignored" stayed
  green on the prost-direct test and is pinned by NEW
  `an_open_with_an_unknown_field_is_accepted_over_the_serving_path` (red
  `20260923-225320Z-62831-000000`). [`results/M4.6-pins.md`
  §P4-2](results/M4.6-pins.md#p4-2).
- **P4-3 — the caps.** Shipped: `AGENT_OPEN_MAX_LEN` 1,024 and
  `AGENT_MAX_FRAME_LEN` 262,208 (the broker's 262,144 + 64), both enforced
  on the LENGTH CLAIM before the body is sized, by the agent module's own
  reader; an inner `message` that is empty or above the broker's cap ends
  the stream `framing` before the core sees a byte. Differs from the spec:
  the trap's SECOND option was taken — the module gets its own reader and
  `coord::read_frame` is untouched — and not only for the 4 MiB cap.
  `coord`'s reader is not cancellation-safe, and this tenant's loop races a
  frame read against the progress cadence and a pending request, so a
  cancelled partial read has to RESUME. That is `AgentWire`, pinned by
  `the_frame_reader_resumes_after_a_cancelled_read` (three cancelled reads,
  then a byte-for-byte reassembly). Caps pinned by
  `an_over_cap_open_claim_is_refused_before_the_body` — which proves the
  body was never read by finding the marker still on the wire —
  `the_frame_cap_admits_the_maximal_frame_and_refuses_one_more` (both halves,
  because a cap that refused the maximal frame too would pass a one-sided
  test), and `an_inner_message_out_of_bounds_ends_the_stream_before_the_core`.
  The broker lockstep is a source scrape (`the_agent_caps_track_the_brokers_frame_len`),
  so the mesh crate takes no dependency on the broker crate.
  DISCRIMINATED: moving the cap check after `fill_to(total)` makes the
  reader PARK on a body the peer never sends — red at "the over-cap claim
  must be refused on the HEADER" (run
  `fe31ae8e-a7e9-4bd4-9b5c-66195593c93c`). The test bounds its own read
  deliberately, so that failure mode is an assertion rather than a hang.
  *Pinned 2026-09-23 (gortyn/4.6, future/0140):* the maximal frame, one byte
  more (the read bounded first) and both inner-message bounds, each with its
  own red. [`results/M4.6-pins.md` §P4-3](results/M4.6-pins.md#p4-3).
- **P4-4 — the state machine.** Shipped: a second `request` while one is
  pending ends the stream before any verdict, upstream contact or spend FOR
  THAT SECOND REQUEST (the first's spend, if any, stands); each recognized
  arm legal in one direction and state; after acceptance an absent or
  unrecognized body ignored, resetting no timer. Differs from the spec:
  nothing. Pinned by `a_second_request_while_one_is_pending_ends_the_stream`
  — which asserts the session saw exactly ONE request, not that the stream
  merely died — `a_server_only_arm_at_the_server_ends_the_stream` (three
  vectors; the second-request case is the fourth), and
  `an_unrecognized_body_is_ignored_and_resets_no_timer`, whose paused clock
  is what buys the "resets no timer" half: two ignorable frames spanning
  more than a cadence interval, and the cadence still fires from
  ACCEPTANCE. DISCRIMINATED: tolerating any frame while a request is pending
  turns the sequencing test red (run `658fb602-d6b0-4317-94c3-9f047ac6c0a2`).
  *Pinned 2026-09-23 (gortyn/4.6, future/0140):* each wrong-direction arm, the
  ignored body (the test strengthened to name "the stream stays up") and
  "resets no timer" (a same-instant tie narrowed, red
  `20260923-225344Z-63889-000000`). [`results/M4.6-pins.md`
  §P4-4](results/M4.6-pins.md#p4-4).
- **P4-5 — the first-frame timeout.** Shipped: `FIRST_FRAME_TIMEOUT` 30 s on
  the open and on the dialer's decision read, ending THAT STREAM only — a
  broken stream is not authority to close a connection. Differs from the
  spec: nothing. Pinned by
  `a_silent_open_times_out_and_ends_only_that_stream`, which additionally
  asserts the stream reported NOTHING through `ended` — an unaccepted stream
  writes no close row.
  *Pinned 2026-09-23 (gortyn/4.6, future/0140):* the server timeout
  (`20260923-224553Z-42434-000000`); "that stream only" at the server — NEW
  `a_first_frame_timeout_leaves_the_connections_other_streams_up` (red
  `20260923-225544Z-69924-000000`) — and at the dialer, where
  `a_silent_key_holding_seat_times_the_handshake_out` now asserts the
  connection's close log empty (red `20260923-225358Z-64368-000000`). Both had
  stayed green before. [`results/M4.6-pins.md`
  §P4-5](results/M4.6-pins.md#p4-5).
- **P4-6 — a refusal ends at most the stream, and a violation RESETS.**
  Shipped: open-time and per-request refusals leave the connection standing;
  `ended` exactly once per accepted stream with the observed
  `AgentStreamEnd`, and never for an unaccepted one; every violation row
  calls `MeshStream::reset`. Differs from the spec in one shape, for a
  reason the spec's own `ended` contract forces: the serve loop CANCELS and
  DRAINS its stream tasks rather than aborting them, because a `JoinSet`
  abort drops the future mid-`ended` and loses the close row —
  `serve_ssh_conn` can abort only because its report is a `Drop` guard, and
  this one cannot be (a guard can neither tell a FIN from a framing fault
  nor await the audit log). Pinned per terminal-table row by
  `an_open_refusal_writes_the_reason_and_no_close_row`,
  `a_refused_request_leaves_the_stream_up` (which then serves a SECOND
  request on the same stream), `refused_then_end_writes_the_refusal_and_then_ends`,
  `end_ends_the_stream_with_no_frame`,
  `a_dialer_fin_with_nothing_pending_is_a_clean_end` paired with
  `a_fin_inside_a_partial_frame_is_framing_not_eof` (the pair is the claim),
  `a_fin_while_a_request_is_pending_cancels_it` (which also proves the
  per-peer slot returns on the cancellation path), and — for the RESET —
  `a_violation_resets_the_stream_over_the_real_adapter`, two real iroh
  endpoints asserting the peer observes `ConnectionReset` and not an
  orderly `eof`. DISCRIMINATED, and this is the item's sharpest lesson:
  neutering `AgentWire::reset` left ALL 33 then-existing in-module tests
  GREEN, because every one of them runs over `PlainMeshStream`, whose reset
  is a recorded flag — exactly the "a fake stream proves nothing" hazard the
  spec names. Two pins were added to close it: the real-adapter test above
  and `every_violation_row_asks_for_a_reset` (five rows, exhaustively),
  balanced by `a_clean_ending_does_not_reset` so the pair cannot be
  satisfied by resetting unconditionally. With those, the splice is red at
  "a wire violation must make the peer observe a RESET, never an orderly
  eof" and at "a violation row must RESET the stream, never let it FIN"
  (run `61a058ba-8c94-4e9d-a875-348895a8d99e`; the pre-fix all-green run was
  `a2cbcd8f-a76a-4895-ba46-ad4d67fc7485`).
  *Pinned 2026-09-23 (gortyn/4.6, future/0140):* the connection survives an
  open refusal (the handler's and `malformed`) and a request refusal — NEW
  `a_refusal_ends_at_most_its_stream_and_the_connection_stands` — and `ended`
  is never called for an unaccepted stream — NEW
  `an_acceptance_that_cannot_be_written_never_reports_ended`; the typed
  refusal, `End`, the FIN and "exactly once" each have a recorded red. The
  server's only teardown lever is the connection-shared `closing` token, which
  no single-stream test could catch. [`results/M4.6-pins.md`
  §P4-6](results/M4.6-pins.md#p4-6).
- **P4-7 — the per-peer bounds.** Shipped: `AGENT_PEER_STREAM_LIMIT` = 64
  concurrent streams per PEER across all that peer's agent connections, held
  by the supervisor in `agent_slots` and consulted in the serve loop's
  ACCEPT LOOP before a stream task exists; over it, the typed refusal
  `peer_stream_limit`. `AGENT_PEER_CONNECTION_LIMIT` = 4 serving connections
  per peer, enforced at the ONE registration point: the excess connection is
  closed `CLOSE_PROTOCOL_ERROR` / `agent-connection-limit` and never
  registered, with the peer's existing connections and their streams
  untouched (ruling Q07). Both numbers are DERIVED, not chosen: 64 is
  `AGENT_DRIVEN_LIMIT + AGENT_QUEUE_DEPTH`, one dialing door's entire local
  ceiling, and the connection↔stream map is 1:1 for life, so anything
  smaller refuses honest work; the transport's own limit is 100 concurrent
  incoming bidi streams per CONNECTION (noq's `TransportConfig` default,
  which iroh does not override), which is why an app-level per-peer bound is
  load-bearing rather than decorative. 4 is the honest dialer's one cached
  connection plus three overlap windows (a stale-cache fall-through
  registering while the old watcher has not fired; a dialer restart unreaped
  until the ~30 s idle timeout). Differs from the spec: the over-bound
  refusal task holds no slot, and that population's bound is the transport's
  own per-connection stream limit rather than a counter of its own — stated
  in situ. Pinned by `the_stream_slots_bound_and_return`,
  `a_stream_over_the_peer_bound_is_refused_typed`, and the connection-bound
  block of `register_routes_agent_fail_closed_inbound_and_registers_the_outbound_dial_leg`,
  which also asserts the bound is serving-direction only. DISCRIMINATED:
  disabling the connection-bound check turns it red at "an over-bound
  connection is never registered" (run
  `1213e609-a0b6-42a5-8dbb-cd75ec49feda`).
  Whole-branch review correction (gortyn/4.6, F-74): the derivation of 64
  above is false. A door's QUEUED connections hold no stream, because only a
  DRIVEN connection can have sent a first crossing message, so one door
  presents at most `AGENT_DRIVEN_LIMIT` = 32 streams, not 64. The same
  record says so in `derived_numbers.handed_to_4_3`, and P4-45 pins it
  (`a_saturated_door_leaves_a_second_door_able_to_open`: 64 clients on one
  door give 32 live streams, a peak of 32 and 32 opens). The same false
  derivation is in `results/M4.1.jsonl`'s
  `derived_numbers.AGENT_PEER_STREAM_LIMIT_derivation`, and was in the
  constant's doc comment until this review corrected it (`baae6c2d`). The
  NUMBER stands, but it is not "one door's
  entire ceiling": it admits two full doors, and the one constraint derived
  from the doors is P4-45's, strictly above one door's 32. `future/0122`
  records what a seat with several doors meets. The record is left as
  committed: its author-sourced fields are historical statements about a
  run (`tools/evidence/README.md`), so the correction lives here.
  *Pinned 2026-09-23 (gortyn/4.6, future/0140):* the typed stream bound,
  "never a hang" (the read bounded first), the connections untouched, and —
  strengthened — their STREAMS untouched (red
  `20260923-225440Z-66745-000000`). [`results/M4.6-pins.md`
  §P4-7](results/M4.6-pins.md#p4-7).
- **P4-8 — the progress cadence, the gap timeout, and the MEASUREMENT.**
  (a) Shipped: `AgentProgress` every 10 s from ACCEPTANCE until the stream
  ends, idle streams included; the first tick is suppressed so the cadence
  starts one interval after acceptance rather than at it. Pinned by
  `the_progress_cadence_runs_on_an_idle_accepted_stream` (three consecutive
  intervals, so one acceptance-time frame cannot pass) and
  `the_progress_cadence_runs_while_a_request_is_pending`. DISCRIMINATED:
  replacing the ticker with a never-ready future is red at "no progress
  frame 1" (run `7dc29298-c9cc-4149-84de-e01e28063766`).
  (b) Shipped: a 60 s dialer gap timeout for the stream's whole life, reset
  only by a recognized frame, ending that stream. Pinned by
  `the_dialers_gap_timeout_is_reset_by_progress_and_fires_without_it` —
  both halves, since a client that ignored progress fails the first and one
  with no timeout fails the second — and by
  `the_dialer_separates_a_refusal_from_a_wire_violation`.
  (c) MEASUREMENT: see the paragraph below; the tree comment it corrects is
  named there.
  Whole-branch review correction (gortyn/4.6, F-80): (b) was NOT true at its
  pinned revision, `7c961290`, the tree `results/M4.1.jsonl` indexes. There
  the dialer wrapped each READ inside `request()` in a fresh
  `timeout(GAP_TIMEOUT, …)`, so every frame restarted the 60 s, an
  unrecognized one included. Nothing read an accepted stream while no
  request was pending, so the gap ran only inside a request, never "for the
  stream's whole life". Neither pin could see this: half one drives
  progress frames and half two drives silence, never a run of unrecognized
  frames or an idle accepted stream. (b) also records no discriminating
  run, unlike (a). The property became true at gortyn/4.3, with the
  inherited gap-timeout defect (Codex Q3) in the 4.3 close texts: one
  struct-held `gap_deadline` moved only by a recognized arm, and
  `AgentClientStream::idle()` for accepted-idle liveness. The gortyn/4.6
  review's F-05 (`623cd062`) completed it. `timeout_at` polls its read
  first, so a flood of unrecognized frames never let a passed deadline be
  checked; an ignored frame read past the deadline is now the gap timeout.
  `evidence.mjs resolve M4.1 P4-8` still prints this item as it read at
  `7c961290`, without this paragraph. That is by design: a record resolves
  at its own rev, and this paragraph is where the correction lives.
  *Pinned 2026-09-23 (gortyn/4.6, future/0140):* one line per sub-obligation.
  (a) The cadence — above (`7dc29298`). (b) The dialer's gap timeout, which
  this text recorded as unrun: reset by a recognized frame
  (`20260923-224730Z-48191-000000`), ONLY by one on the request path
  (`20260923-224737Z-48651-000000`) and the idle path
  (`20260923-224741Z-48841-000000`), armed for the stream's whole life
  (`20260923-224745Z-49186-000000`), and ending the stream
  (`20260923-224750Z-49589-000000`). (c) The idle-outlives-QUIC measurement —
  a measurement, recorded above. (d) The tree comment — above.
  [`results/M4.6-pins.md` §P4-8](results/M4.6-pins.md#p4-8).
- **P4-9 — no 0-RTT.** Shipped: nothing, which is the point — the mechanism
  lives in `proxenos-ipc`'s dial, shared by every ALPN, so there is no
  agent-specific dial to assert about. Pinned by
  `no_transport_path_offers_zero_rtt`, a source scrape over the whole
  `proxenos-ipc/src` tree forbidding `into_0rtt` / `ZeroRttRejected` /
  `zero_rtt` / `0rtt(` outside comments (the
  `grant_denial_reasons_match_the_deny_reason_source` mould), with a
  scanned-file floor so a broken scrape fails loudly rather than passing
  vacuously. Differs from the spec: nothing. It cannot fail at runtime, only
  at authoring time — which is the honest shape for "no code path offers".
- **P4-10 — the key record and the sweep clause.** Shipped: `served_keys`
  on the supervised connection, written ONLY by `Event::AgentKeyServed`'s
  arm behind the write-site guard (`ConnKind::Agent` + `TheyDialed`); the
  record ACKNOWLEDGED rather than enqueued (ruling Q01) —
  `record_served_key` records, re-sweeps against the CURRENT set, and
  answers `Ok` only if the entry survived; the sweep's agent clause closes a
  coverage-lost agent connection `CLOSE_REVOKED` / `grant-revoked` and
  spares every other kind. Differs from the spec in one decided detail: the
  two failure modes answer ONE `ConnectionGone`, because the caller's action
  is identical (end the stream, never contact the upstream), the close row
  is `mesh_closed` either way, and the supervisor's own `conn_closed` line
  already distinguishes them — a second variant would be a distinction no
  consumer could act on. Pinned by
  `the_agent_sweep_kills_a_coverage_lost_agent_conn_and_spares_every_other_kind`
  (whose COMPLEMENTARY assertion is the discriminating one: the peer's live
  presence, a2a, coord, inference and ssh connections — the ssh one holding
  a valid admission of its own — are still REGISTERED after the sweep),
  `the_key_record_guard_refuses_a_non_agent_or_dialed_entry`,
  `an_agent_conn_with_no_served_keys_survives_the_sweep`,
  `agent_retention_is_key_granular_across_connections`,
  `an_install_wake_before_the_key_record_is_closed_by_the_recheck`, and
  `an_install_wake_sweeps_an_agent_conn_without_a_tick`. DISCRIMINATED, and
  the asymmetry is the ssh landmine reproduced from birth: removing the
  whole clause reds three tests (run
  `b86575ad-0e6c-4986-b984-45a1977e17fb`); removing the WRITE-SITE GUARD
  leaves the sweep test GREEN and reds only the dedicated guard test, on its
  record-set-stays-EMPTY assertion (run
  `4925cb6e-7ffc-489c-b5a6-f2ad7431c7f6`); and removing the clause's
  `ConnKind::Agent` conjunct alone leaves everything GREEN (run
  `4584946f-e8d7-4a8a-8dd0-58de6d9cd22a`) — so the guard is the load-bearing
  control and the conjunct is honest belt-and-braces, exactly as the ssh
  module documents for its own. Removing the record-time re-check reds the
  install-wake ordering test at "the record-time re-check refuses, so the
  upstream is never contacted" (run
  `e2d4a464-47fb-4e79-8757-f2fc47438034`).
  *Pinned 2026-09-23 (gortyn/4.6, future/0140):* the sweep sparing every other
  kind (`20260923-224756Z-50200-000000`), and the clause's own kind and
  direction conjuncts — the conjunct splice that stayed green at 4.1
  (`4584946f`) now reds NEW
  `the_agent_clause_spares_a_non_serving_entry_even_holding_a_record`
  (`20260923-225448Z-67193-000000`, `20260923-225456Z-67734-000000`); zero
  records survive; the install wake sweeps untick'd. [`results/M4.6-pins.md`
  §P4-10](results/M4.6-pins.md#p4-10).

*The P4-8 measurement (2026-09-17, thor / macOS, iroh 1.0.1 + noq 1.0.1,
loopback, `RelayMode::Disabled`, direct path).* One accepted stream, silent
in BOTH directions for 75 s on a connection with no other application
traffic, then one byte:

| | |
|---|---|
| `silence_secs` | 75 (past two 30 s windows, so one missed timer cannot read as survival) |
| `elapsed_secs` | 75.0 — the byte arrived AT the end of the silence, not at the 95 s read bound |
| `server_still_writable` | true |
| `dialer_read_after_silence` | 1 byte |
| `path_kind` at open / close | direct / direct |

**A silent accepted stream survives the QUIC idle timeout on a REACHABLE
peer.** The mechanism, from the pinned deps: noq's `TransportConfig` default
sets `max_idle_timeout = 30 s` (RFC 9308 §3.2) and iroh 1.0.1's
`QuicTransportConfigBuilder::new` then sets `keep_alive_interval = 5 s` and
`default_path_keep_alive_interval = 5 s` — so the 30 s timeout is real and
unoverridden, and the TRANSPORT PINGs under the application, resetting it.
Application silence is irrelevant while the peer answers.

*Which comment was corrected, and which was not.* Both of the tree's
sentences were locally defensible, because the timeout is per CONNECTION and
neither named the transport-level keep-alive. `ssh.rs:365-367` ("iroh keeps a
reachable connection alive below this protocol") is the accurate one and
stands unchanged. `inference.rs`'s parenthetical justified its heartbeat with
"model load and long prefill are silent windows that WOULD kill a naive
stream", which the measurement shows wrong; that paragraph is rewritten with
the mechanism, the measurement and an explicit note that the heartbeat is NOT
thereby unnecessary — it still resets the requester's own application gap
timeout and is still its only evidence that a silent server is working rather
than wedged. What changed is the REASON, not the design.
`lib.rs`'s "Keepalive vs the QUIC idle timeout" section is about an
UNREACHABLE peer, where the keep-alive goes unanswered and the idle timeout
does fire; this measurement does not touch it and it is unchanged.

*Instrument proof, in two parts, both failures found before any number was
recorded.* (i) The first version DEADLOCKED: both sides called
`accept_stream`, and QUIC streams are lazy, so the dialer must open and
prime. (ii) The second reported `server_still_writable = true` alongside `no
byte within the window` at the full 95 s bound — a split result, and an
artifact: the serving `IrohTransport` is moved into the task and drops when
it returns, closing the connection before the byte flushed, while
`write_all` on a QUIC send stream succeeds into a local buffer and says
nothing about delivery. A oneshot now holds the endpoint up until the dialer
has observed, and `elapsed_secs` fell from 95.0 (the timeout) to 75.0 (the
silence) — the difference between the two runs is the instrument working.
Per the phase's own rule a disagreement of that shape is an INSTRUMENT
FAULT, never a ruling.

*Scope.* Direct path, hermetic, one host. A RELAYED leg needs a live relay
and is a fleet observation rather than a hermetic one; it is not claimed
here. The measurement is opt-in
(`PROXENOS_LIVE_IDLE_TIMEOUT_MEASUREMENT=1`) because it spends ~75 s of wall
clock; the default gate skips it in milliseconds.

**4.2 — the key-holding seat**

*Close texts (2026-09-18, gortyn/4.2 — sub-PR #338, merged into the feature
branch at `96526595`, the heavy two-reviewer security review's corrections
folded in). Evidence `results/M4.2.jsonl`, collected on CI run 35394894783 at
`96526595` — every lane green, Windows included; verdict MET. Splice run ids
are local `cargo-nextest` ids on the 4.2 and review worktrees.*

- **P4-11 — one snapshot per request.** Shipped: `request()` resolves the
  requester from the TLS-verified peer through the `AuthorizedSet` it is
  handed, and that same object serves the cert-expiry check, the naming gate,
  both coverage reads and the verdict's membership; the session holds no
  resolved uuid. Differs from the spec: nothing. Pinned by
  `a_set_installed_between_two_requests_changes_the_seconds_verdict`.
  DISCRIMINATED: caching the uuid at open (a `cached_requester` field
  consulted before `resolve`) reds it — the re-bound endpoint is still judged
  as the peer it was at open (run `81c8f692-a0ff-4840-a8f4-9202e077237f`).
  *Pinned 2026-09-23 (gortyn/4.6, future/0140):* NEW
  `the_correlation_id_never_resolves_the_requester`, per request and at open
  (a resolution keyed on the open's `correlation_id` stayed green on every
  other test; reds `20260923-230854Z-95005-000000`,
  `20260923-230900Z-95123-000000`). [`results/M4.6-pins.md`
  §P4-11](results/M4.6-pins.md#p4-11).
- **P4-12 — an unresolvable peer.** Shipped: `peer_not_member` at open, one
  budgeted `grant.denied` carrying the hex presenting endpoint and an empty
  `peer_device_uuid`, no upstream contact. Differs from the spec in one
  decided detail: `malformed` and `peer_stream_limit` write NO daemon row —
  the mesh layer owns the open frame's grammar and the accept path's stream
  limit and refuses before a handler is consulted, so those two reasons are
  registered for the DIALING seat's relay gate only. Pinned by
  `an_unresolvable_peer_is_refused_at_open_with_its_presenting_endpoint`.
  DISCRIMINATED: defaulting the unresolved name to a placeholder instead of
  refusing reds it at "the name did not resolve" (run
  `b7e1a7dc-c737-427c-884b-ebaf3cb84861`).
  *Pinned 2026-09-23 (gortyn/4.6, future/0140):* the endpoint on
  `grant.denied` (`20260923-230906Z-95245-000000`). [`results/M4.6-pins.md`
  §P4-12](results/M4.6-pins.md#p4-12).
  *Corrected 2026-12-16 (coordinator-roles part 1,
  `rr-coord-roles-refusal-log-1`):* the mesh layer now refuses a requester
  that is not a member before this handler is asked, with no `grant.denied`
  and one WARN per connection, which carries the hex presenting endpoint. The
  handler's refusal and its row stand behind that check, and the test named
  here drives the handler directly.
- **P4-13 — an expired requester cert.** Shipped: `resolve` reads
  `not_after_of` from the request's own snapshot and refuses `peer_not_member`
  inclusive of the instant, at open and per request; `None` means "not a
  member", already caught by the arm above, and never reads as "expired".
  Differs from the spec: nothing. Pinned by
  `a_requester_whose_cert_expired_per_the_snapshot_is_refused`.
  DISCRIMINATED: dropping the `not_after >= now` clause reds it (run
  `ed01df37-2e99-4443-acb1-2f4444cbc2c5`).
  *Pinned 2026-09-23 (gortyn/4.6, future/0140):* `ed01df37` is the OPEN leg
  (it spliced the shared `resolve()`, and its test drives only `open()`); each
  leg now has its own call-site splice — open `20260923-230912Z-95362-000000`,
  per request (the uncited
  `a_lapsed_requester_is_refused_per_request_and_retains_nothing`)
  `20260923-230917Z-95474-000000`. [`results/M4.6-pins.md`
  §P4-13](results/M4.6-pins.md#p4-13).
  *Corrected 2026-12-16 (coordinator-roles part 1,
  `rr-coord-roles-refusal-log-1`):* the mesh layer refuses an expired
  requester first, at open and per request, by the same inclusive instant,
  with no refusal row and one WARN per connection. This clause stands behind
  it.
- **P4-14 — self-dial.** Shipped: refused at open before any verdict,
  spending nothing, against `local_seat` resolved from the SAME snapshot
  rather than from the plane's live handle. Differs from the spec: nothing.
  Pinned by `a_seat_dialing_itself_is_refused_before_any_verdict`, with a rig
  grant whose `allow_self_requester = true` so the guard is the only thing
  refusing. DISCRIMINATED: removing the guard flips the outcome to served
  (run `e48af7f7-f4a7-4f6a-993d-7a5289b6646c`).
- **P4-15 — the naming gate, at open and per request.** Shipped: ONE
  `signing_records_naming_against` read whose `named` flag gates the open and
  whose `keys` list feeds P4-18's pre-check, so the two cannot disagree by
  construction; a requester named only by a prompt-marked record DOES open.
  Re-applied per request, so omission cuts an already-open stream at its next
  request whatever that request is. Differs from the spec: nothing. Pinned by
  `the_open_gate_refuses_an_unnamed_requester_and_admits_a_prompt_only_one`,
  `the_seats_own_faults_refuse_the_open_under_their_own_reasons` and
  `omission_cuts_an_identities_only_stream_at_its_next_request`.
  DISCRIMINATED: dropping the open gate's `!found.named` arm reds the first
  (run `c6dfd217-7c01-4836-b782-944c602b42f1`); dropping the per-request arm
  reds the identities-only leg AND P4-11's test (run
  `b7971a22-cdaa-429e-91f2-9bd1ef15e008`). The identities leg is the one that
  matters: such a stream records no key, so the sweep has nothing to act on
  and would serve it, empty, until detach.
  *Pinned 2026-09-23 (gortyn/4.6, future/0140):* the prompt-only requester
  opens; the seat's own faults keep their reasons at open and — strengthened —
  per request (red `20260923-230934Z-95850-000000`). [`results/M4.6-pins.md`
  §P4-15](results/M4.6-pins.md#p4-15).
- **P4-16 — enforced at every posture, at all FIVE of decision 4's sites.**
  Shipped: `enforced = matches!(request.requester, Requester::Peer(_))` gates
  both posture short-circuits in `signing.rs`, and `advisory: false` is fixed
  at the three sites that cannot reach them — the driver's pre-check
  `Coverage`, the identities answer's `Coverage`, and the open refusal's
  `grant.denied` row. Differs from the spec in one detail forced by the
  build: phase 3's own seam test
  `an_audit_posture_signs_and_records_the_denial_as_advisory` had to move its
  fixture to `SelfSeat`, because its requester was a peer and decision 4 makes
  that case enforced — the test now pins the LOCAL behaviour it was always
  about. Pinned by `a_peer_requesters_verdict_is_enforced_at_every_posture`
  and `a_covered_peer_request_signs_at_every_posture` (both `ssh.rs`), plus
  the four mesh-side tests below. DISCRIMINATED at each site: the two
  short-circuits, spliced with a COVERED key and a disallowed context so the
  driver's pre-check cannot mask them (run
  `7c0d4bf6-106c-4579-8e9d-c23b2f488edb`); the pre-check `Coverage` set
  advisory (run `e4cd683c-73dc-4e73-92f0-ccac8cde9d3f`); the identities
  `Coverage` set advisory (run `2e782e78-d56e-4e33-bc92-1530e3588e9b`); and
  the row's `advisory` read from the posture (run
  `c03dd729-2b8b-4221-925b-513ada9198f9`). **The fifth site is recorded
  honestly: its splice first ran GREEN** (run
  `c702853b-ff01-496c-a1e2-b27fbc524473`) because every open-gate test ran at
  `on`, where a posture read is inert. `advisory` is a field nothing re-reads,
  so a seat that set it from the posture would refuse exactly as it does and
  only LIE on the chain — invisible to every other pin. The dedicated
  `an_open_time_refusal_is_never_advisory_at_any_posture` runs all three
  postures and is what turns the splice red.
  *Pinned 2026-09-23 (gortyn/4.6, future/0140):* one splice per short-circuit
  (`20260923-230939Z-95973-000000`, `20260923-230946Z-96105-000000`). The run
  `2e782e78` cited above is ALSO cited in P4-17/P4-18: it was two different
  splices on two different assertions of the same test — this item's half (the
  identities `Coverage` set advisory from the posture) re-run as
  `20260923-230952Z-96226-000000`. [`results/M4.6-pins.md`
  §P4-16](results/M4.6-pins.md#p4-16).
- **P4-17 — the identities answer.** Shipped: `upstream ∩ covered(Peer(x))`
  at every posture, from the request's snapshot, comments rewritten to
  fingerprints so no operator label crosses. Differs from the spec: nothing.
  Pinned by
  `a_peers_identities_are_filtered_at_every_posture_and_a_prompt_only_key_is_withheld`,
  which asserts exactly one listed key at each posture — neither empty nor
  unfiltered, the two ways this fails. DISCRIMINATED: the answer-time coverage
  is pinned INDEPENDENTLY of the pre-check's input, since the two are
  different lists — handing the answer the named list exposes the withheld key
  (run `2e782e78-d56e-4e33-bc92-1530e3588e9b`).
  *Pinned 2026-09-23 (gortyn/4.6, future/0140):* non-empty at `off` (an empty
  standing list, the mesh path's equivalent of the `keys()` splice:
  `20260923-230957Z-96342-000000`), comments rewritten to fingerprints
  (`20260923-231003Z-96466-000000`), and `2e782e78`'s other half — the filter
  handed the named list — re-run as `20260923-231011Z-96601-000000`.
  [`results/M4.6-pins.md` §P4-17](results/M4.6-pins.md#p4-17).
- **P4-18 — a prompt-only key is withheld but reaches the verdict.** Shipped:
  the pre-check reads the NAMED keys (prompt-marked included), so the core
  admits the request and the verdict answers `prompt_unavailable`; the
  identities filter reads the STANDING union, so the key is not listed and a
  stock client never asks for it. Differs from the spec: nothing. Pinned by
  the second half of the P4-17 test. DISCRIMINATED both ways: handing the
  PRE-CHECK the standing list turns `prompt_unavailable` into
  `key_not_covered` (run `8de67496-4ea4-4d19-8521-8f4ee02cab77`) — which is
  the whole reason the two reads differ — and handing the identities filter
  the named list exposes the prompt-only key (run
  `2e782e78-d56e-4e33-bc92-1530e3588e9b`).
  *Pinned 2026-09-23 (gortyn/4.6, future/0140):* the identities half of the
  double-cited `2e782e78` is re-run as `20260923-231011Z-96601-000000`
  ([`results/M4.6-pins.md` §P4-17](results/M4.6-pins.md#p4-17)).
- **P4-19 — the sole authority parser, per stream.** Shipped: each session
  owns a `Connection`, the received message is re-framed with the core's own
  `encode_frame` and pushed through it, and every request is judged there
  before the verdict. Differs from the spec in one detail the build settled:
  re-framing needs NO public `Frame` constructor — `encode_frame` plus a
  throwaway decoder yields what the pendings need — and served replies must
  have the broker's 4-byte length STRIPPED, because the mesh wire carries one
  length of its own. Pinned by
  `the_seat_proves_the_destination_itself_and_catches_a_session_mismatch`,
  `one_streams_bind_does_not_prove_another_streams_destination`,
  `a_forwarding_bind_taints_the_stream_at_this_seat` and
  `a_non_renderable_context_is_refused_at_this_seats_parse`. DISCRIMINATED:
  binds not reaching the driver (run `90257d73-ec05-4800-adb3-241472275471`);
  ONE `Connection` shared by every stream, which is the "one sandbox's
  verified bind authorizes another's unbound request" bug, reds the
  cross-stream test (run `7cc8af2f-e90c-4887-b72f-3e6423233ae1`); the taint
  not being recorded (run `5e146b08-6fdd-4dad-bcd4-4bb9f1384c93`); and signs
  bypassing the seat's own parse (run
  `26a7ebd4-dbeb-45ad-9e97-13e88ee01378`). One as-built correction worth
  keeping: a forwarding-marked bind is refused TYPED here
  (`bind_forwarding`), not answered with the core's failure as the local door
  answers it — stricter, and required by P4-20.
  *Pinned 2026-09-23 (gortyn/4.6, future/0140):* the session mismatch and the
  renderable-scalar rule each have a splice (the latter reds only at the
  test's row assertion — the verdict refuses a non-`git` namespace anyway);
  NEW `an_unverifiable_bind_is_refused_here_with_zero_upstream_contact` names
  the refusal, the zero upstream contact and — green on everything else before
  it — that the bind proves nothing (red `20260923-231040Z-97203-000000`).
  [`results/M4.6-pins.md` §P4-19](results/M4.6-pins.md#p4-19).
- **P4-20 — refusals cross typed.** Shipped: every refusal the seat makes
  crosses as `refused{reason}` and the core's FAILURE reply is discarded.
  **Corrected by the security review:** the original text went on "so a `reply`
  carrying FAILURE means the UPSTREAM said so", which implies a path that does
  not exist. The core maps an upstream FAILURE to
  `Outcome::Refused{upstream_failed}`, so it too crosses TYPED and a reply on
  this door never carries FAILURE at all. The rule is the stronger one: the
  seat sends no reply for a refusal, so it cannot manufacture that byte.
  Normalising rather than relaying is deliberate — the reason survives where a
  bare byte carries none, the wire stays typed, and the dialing seat renders a
  FAILURE byte for its local client anyway, so a stock ssh client sees the same
  bytes either way. Differs from the spec: the terminal table had NO row for a
  clean upstream FAILURE, only for I/O and framing faults; one is added above.
  Pinned by `a_refusal_crosses_typed_and_never_as_a_failure_reply` over a core
  pre-check refusal and a verdict refusal, and by
  `an_upstream_failure_crosses_typed_and_never_as_a_relayed_byte` over the
  upstream's own answer — which asserts the upstream really was asked, so the
  refusal is its answer and not a seat-side pre-check. DISCRIMINATED: returning
  the core's reply instead of the typed refusal reds it (run
  `15bc053a-336e-414a-9d9f-19fdb45c7133`); and relaying the upstream's FAILURE
  as a reply reds the new pin at `Reply(1 bytes)` — the bare byte itself, which
  is the exact shape the rule forbids (run
  `d34d7b14-aeb6-43af-9b88-332c20c7f729`).
  *Corrected 2026-12-16 (coordinator-roles part 1,
  `rr-coord-roles-refusal-log-1`):* a requester the mesh layer's carrier
  check refuses is not answered, so no `refused{reason}` crosses for it, at
  open or per request. This clause stands for every refusal of a requester
  that check admits.
- **P4-21 — the key record gates the upstream.** Shipped: on an ALLOW the
  fingerprint is recorded AND acknowledged before any upstream contact; a
  refused acknowledgment resolves the pending, discards its reply, writes no
  terminal row and ends the stream `mesh_closed`, with the spend and its
  `grant.allowed` standing. Differs from the spec in one detail inherited from
  4.1: the two failure modes answer ONE `ConnectionGone`, because the caller's
  action is identical. Pinned by
  `an_allowed_sign_records_its_key_before_the_upstream_and_relays_the_signature`
  and `an_unacknowledged_key_record_ends_the_stream_before_any_upstream_contact`
  (both sink errors). DISCRIMINATED: recording AFTER the upstream round trip
  reds both (run `a0ab6d67-ebe0-490b-97e5-03097ae731d9`); ignoring the
  acknowledgment's error reds the second (run
  `11e1cb0f-3bfd-483c-93b8-94fc54c73232`).
  *Pinned 2026-09-23 (gortyn/4.6, future/0140):* no terminal row
  (`20260923-231048Z-97344-000000`) and the spend standing
  (`20260923-231056Z-97480-000000`), each its own splice.
  [`results/M4.6-pins.md` §P4-21](results/M4.6-pins.md#p4-21).
- **P4-22 — one upstream connection per stream.** Shipped: lazily dialed,
  never pooled, closed with the stream, and each stream carries its own fresh
  `connection_id` on the chain rather than the dialer's asserted
  `correlation_id`. Differs from the spec: nothing. Pinned by
  `two_streams_never_share_an_upstream_connection`. DISCRIMINATED: using the
  dialer's `correlation_id` as the stream identity — an unverified assertion
  not required to be unique even across simultaneous streams — reds it at
  "each stream is its own connection on the chain" (run
  `699faf39-0008-4045-b1e0-1a76f204ced8`).
  Security-review correction: the original test issued requests sequentially
  and checked only audit connection IDs; that splice did not test pooling.
  The pin now drives two concurrent sessions, records two actual Unix socket
  accepts and their request histories, closes one session and observes its
  upstream EOF, then proves the other still signs on its original socket.
  *Pinned 2026-09-23 (gortyn/4.6, future/0140):* never shared
  (`20260923-231102Z-97596-000000`) and closing with its stream
  (`20260923-231108Z-97722-000000`) — the old `699faf39` "did not test
  pooling". [`results/M4.6-pins.md` §P4-22](results/M4.6-pins.md#p4-22).
- **P4-23 — retention.** Shipped: `retains_key` answers from
  `covered_signing_keys_against(Peer(x))` on the snapshot it is handed; it
  never spends, has no advisory collapse, and an unresolvable peer retains
  nothing. Differs from the spec in one stated scope cut: the "closes the
  connection on the tick" half is pinned as the seat-side ANSWER — which is
  exactly what the supervisor's sweep asks — and the tick itself is 4.1's and
  is NOT re-measured here; G6 drives the real sweep for omission and detach,
  and the expiry path reaches it through this same predicate. Pinned by
  `retention_never_spends_has_no_advisory_collapse_and_fails_closed` (which
  first proves the spend was real, so the retention answer is not "the budget
  was never touched") and `an_expired_record_retains_nothing_without_any_install`.
  DISCRIMINATED: an advisory keep below `on` (run
  `9db4cdaf-604c-41a9-8fb0-0064c5b38fe5`); an unresolvable peer retaining (run
  `ab5ba2d6-f977-4e36-9edd-ca126eae07d1`); retention ignoring the record's
  validity window (run `2df1b44e-5fd4-46b9-99f8-66f720467350`).
  *Pinned 2026-09-23 (gortyn/4.6, future/0140):* retention through the
  SPENDING verdict reds `retention_never_spends_…`
  (`20260923-231117Z-97873-000000`). [`results/M4.6-pins.md`
  §P4-23](results/M4.6-pins.md#p4-23).
- **P4-24 — G6, THE MILESTONE'S GATE, both orderings, omission AND detach.**
  Shipped: a real `MeshSupervisor` and a real `KernelAgentHandler` over two
  in-process iroh endpoints on loopback, with a raw dialer speaking the wire
  by hand and a HELD upstream so "contacted" and "answered" stay separable.
  Four legs, green at run `35a0cc82-4daf-4e63-8bb9-ea4cac1bf610`. Differs from
  the spec in one placement detail: the gate lives in-module rather than in a
  `tests/` binary, because proxd is a BINARY crate and an integration target
  cannot construct `KernelAgentHandler`. DISCRIMINATED by three instrument
  proofs, each red at its predicted assertion: removing the key-record write
  RELEASES a real `ssh-ed25519` signature to the dialer after the close — the
  exact byte the property forbids, not merely a missing close (run
  `94993d38-527b-4f23-b6b8-004b2ded27b6`); removing the sweep's agent clause
  leaves the connection alive (run `0d2d9bf4-cd1f-46b9-b6b3-ac6fed4180c4`);
  removing membership teardown leaves it alive on detach (run
  `9e819c87-2e08-414c-bd1c-a04b2f80e7bd`). **The finding worth carrying: under
  every one of those splices the revoke-THEN-request legs stayed GREEN.** That
  is correct — those are refused by the per-request verdict and the naming
  gate, which owe nothing to the sweep — and it is why both orderings are
  required: a single-ordering G6 would have been satisfied by half the
  mechanism.
  Security-review correction: the original helper mapped both timeout and
  read/decode errors to EOF, so the assertions did not independently establish
  an observed close. G6 now retains the dialer's connection and requires its
  attributed QUIC close (`2/grant-revoked` for omission, `2/revoked` for detach)
  before releasing the held upstream. Timeout, malformed/truncated frame,
  EOF and I/O failure are distinguished. The live-idle control failed under
  the original timeout mapping (run `ce3886af-f3cf-4f5a-96f7-faf6e55a7053`).
  A deliberate retain-revoked-keys splice now fails specifically at the
  actual-connection-close assertion (run `38fea73f-8358-4dc2-b142-66f5332f22f3`),
  before the held upstream is released. Both splices were removed.
  Whole-branch review correction (gortyn/4.6): since that change the rig
  cannot observe a RELEASED signature at the dialer — the close assertion
  fires first and the stream is closed — so the "RELEASES a real
  `ssh-ed25519` signature" sentence above describes the rig before
  `e6dc9642`. The release legs now read K's own chain after the upstream is
  let go (`assert_k_released_nothing`): one `grant.allowed`, NO
  `agent.request`, one `agent.connection_closed{mesh_closed, requests 1}`. A
  serve loop that awaits the pending request on a closing connection passes
  every dialer-side read and fails this at "K recorded a request after the
  revocation" (run `20260922-195150Z-70772-000000`).
  *Pinned 2026-09-23 (gortyn/4.6, future/0140):* the revoke-then-request legs,
  which stayed green under every in-flight splice: omission reds on the
  per-request naming gate (`20260923-231123Z-97999-000000`); detach is
  over-determined (five independent refusals), so only a compound splice — an
  open-time membership snapshot AND the key record skipped — reds it
  (`20260923-231130Z-98131-000000`). [`results/M4.6-pins.md`
  §P4-24](results/M4.6-pins.md#p4-24).
- **P4-25 — spend at the verdict, cancellation inherits the local contract.**
  Shipped: the spend and `grant.allowed` are durable in the detached task; the
  outcome row is handed to its detached writer BEFORE the reply frame is
  written; a forward cancelled while the upstream is awaited leaves NO
  `agent.request` row. Differs from the spec: nothing. Pinned by
  `an_unacknowledged_key_record_ends_the_stream_before_any_upstream_contact`,
  which asserts the empty row set beside the surviving `grant.allowed`.
  DISCRIMINATED: writing a terminal row on the cancelled path reds it (run
  `8d775256-310b-4477-a4fc-a5bc8bc3f359`).
  Security-review correction: that original pin uses an uncounted grant and
  a rejected acknowledgement, not task cancellation. The additional
  `cancelled_counted_allow_keeps_spend_and_no_terminal_request_row` drives a
  real counted grant through cancellation during the allowed-row append and
  during the upstream wait, then proves a retry is `budget_exhausted`.
  *Pinned 2026-09-23 (gortyn/4.6, future/0140):* the spend under cancellation,
  no row on cancellation, the row before the reply and its detached writer —
  each its own splice (the two opaque `unwrap`s now name the property).
  [`results/M4.6-pins.md` §P4-25](results/M4.6-pins.md#p4-25).
- **P4-26 — the turn and the cap.** Shipped: the per-peer TURN is a
  `Semaphore` of one owned by the mesh layer, taken before the snapshot and
  released after the reply or refused frame is written or the stream ends,
  with the acquire future pinned once inside the select loop so FIFO fairness
  survives; the daemon-wide `AGENT_PENDING_SIGN_LIMIT` is taken on the MESSAGE
  TYPE byte, before the core parses, because `SignPending` resolves only with
  a `DenyReason` and `sign_capacity` has no such variant — resolving it later
  would mean dropping the pending, which poisons the connection. **Differs
  from the spec in the deviation this milestone opened with: 4.1 never built
  the turn**, although its own comment already asserted one; 4.2 built it.
  Pinned by the mesh layer's turn test and by
  `the_pending_sign_cap_refuses_across_peers_before_any_upstream_contact`.
  DISCRIMINATED: removing the turn (run
  `5985389a-959e-4119-833f-be1604294efe`); never taking the cap (run
  `0bae453d-87d0-40cf-a781-9cb344403ffd`); making the cap per-peer rather than
  daemon-wide (run `a7f6f0e6-b9ea-4fa4-9b54-b53b43509980`). The cap's pin was
  **missing entirely until the close-text audit**, and its first splices reded
  as 360 s harness TIMEOUTS with no assertion (runs
  `c309f92e-4b99-4c26-900d-cd3dbd11c8bc`,
  `14a1590d-9dc5-41aa-bd26-18b08c02e86a`) because the capacity request
  proceeded to the held upstream; a 2 s bound whose `expect` names the cause
  now makes both fail in about a second.
  *Pinned 2026-09-23 (gortyn/4.6, future/0140):* the turn before the verdict
  (`20260923-224824Z-51290-000000`); the pin this text prescribes — NEW
  `the_turn_is_released_only_after_the_reply_write`, a reply parked on a
  64-byte pipe (a release before the write stayed green on the old test; red
  `20260923-225713Z-73888-000000`) — and NEW
  `a_queued_request_is_judged_against_the_set_current_when_its_turn_comes`
  (red `20260923-225721Z-74106-000000`). [`results/M4.6-pins.md`
  §P4-26](results/M4.6-pins.md#p4-26).
- **P4-27 — the refusal-row budget.** Shipped: per (peer, reason) per 60 s
  window, clock-keyed so a restart lands in the same bucket, with the EVENT as
  the unit — a `grant.denied` + `agent.request` pair debits once and is
  written or withheld together. ALLOW rows, spent-request rows, served rows
  and close rows are never budgeted; the WARN is unconditional and happens
  first.
  *Corrected 2026-12-16 (coordinator-roles part 1,
  `rr-coord-roles-refusal-log-1`):* A peer the mesh layer's carrier check
  refuses does not reach this door: this seat's log has one WARN for it per
  connection until it is admitted again.

  **Three of those claims were false when this text first made them, and none
  of the three had a test.** Both reviewers found them independently. At
  `f6686b77`: a SPENT request whose upstream then failed had its row budgeted
  like any refusal, although the use was already gone; the "unconditional" WARN
  sat only in the arm for refusals no verdict judged, so a VERDICT denial — a
  named peer asking to sign outside its grant, the most security-relevant
  refusal this seat makes — logged nothing at all once its four events were
  spent; and "written or withheld together" held only while the request was not
  cancelled. The text asserted a property the code did not have, and the stated
  disk residual was argued FROM the WARN being unconditional. That is the
  failure mode this milestone's own measurement commits exist to prevent,
  reproduced in prose. Fixed and pinned below; the claims above are now true.

  Differs from the spec: nothing, and the named requester's unbudgeted
  served-row path is the stated RULING, not an oversight. Pinned by
  `a_refusal_flood_is_bounded_per_peer_and_reason_and_the_pair_stays_atomic`,
  `one_peers_flood_does_not_consume_another_peers_budget`,
  `a_served_row_is_never_budgeted_after_the_peers_refusals_are_exhausted`,
  `an_open_time_refusal_writes_one_budgeted_row_and_never_a_pair` and the
  budget's own four table tests. DISCRIMINATED: an unbudgeted budget (run
  `0de802ba-67e2-4222-bf80-59e0d46ebc8e`); the pair debiting twice, which
  desynchronises the halves to 0 rows against 4 denials (run
  `4b06926f-4d6d-4dc5-9246-f3f232610cba`); a peer-blind bucket key, which is
  the more interesting attack — one member silencing every other member's
  refusals (run `e5499961-36e8-4c3d-a3fb-f055c0ebd921`); served rows budgeted
  under the peer's bucket (run `a730054a-1c3d-4201-9b58-c72fecc885ea`). The
  NUMBERS are measured; see the OQ5 record below.
  Security-review correction: the original completed-request flood omitted
  cancellation, spent-but-failed requests and tracing. The detached verdict
  task now owns both denial rows, preserves their request metadata after
  cancellation, and WARNs before budgeting. Counted-use metadata comes from
  the verdict's own grant set; upstream failures after a spend are unbudgeted.
  `cancelled_verdict_denial_keeps_both_audit_rows` and
  `every_verdict_refusal_warns_even_after_audit_budget_exhaustion` failed on
  the reviewed baseline (missing second row and zero WARNs). Restoring the
  original outcome budgeting makes
  `spent_requests_keep_outcomes_when_upstream_is_unavailable` fail with four
  rows for six consumed uses (run `16cbb535-bf71-46e1-acf0-51627e3d363d`).
  *Corrected 2026-09-23 (gortyn/4.6, the all-sixty audit).* "Upstream
  failures after a spend are unbudgeted" is exact, and narrower than it may
  read: the exemption keys on the SPEND, not the allow — a refusal is
  budgeted unless its verdict consumed a counted use
  (`budgeted = refused.is_some() && !spent`, `mesh_agent.rs`), so an upstream
  failure after an UNCOUNTED allow is budgeted like any refusal. That
  narrower rule is pinned by `uncounted_upstream_refusals_still_obey_the_budget`
  (`mesh_agent/tests/security_review.rs`), which this text did not name. The
  second reviewer's `an_allowed_requests_row_is_never_budgeted_when_the_upstream_fails`
  passes only because it installs a COUNTED record (`Some(64)`); its name
  overstates the landed rule.

  The SECOND reviewer's tests for the same two defects are kept beside them and
  pass against this implementation:
  `a_verdict_denial_warns_on_every_refusal_even_once_its_rows_are_withheld`
  (red at `left: 0, right: 7` on the reviewed baseline, run
  `77c53ec6-25ee-4346-afac-fb3ff2c17cfe`),
  `an_allowed_requests_row_is_never_budgeted_when_the_upstream_fails` (red at
  `left: 4, right: 7`), and
  `a_pre_core_refusal_row_survives_the_requests_cancellation`. That last one is
  a THIRD defect only the second reviewer found: `Inner::append` awaited inline
  inside `request()`, and `SqliteAuditLog::append` rolls back when its future is
  dropped — so a peer sending a request and a FIN together deleted its own
  refusal row AND the `suppressed` tally that row carried. All three pass
  against the first reviewer's implementations (run
  `f7a385dd-c841-4f5f-a233-c9665f87c4e5`), so two independently written reviews
  agree on the observable behaviour and not merely on the diagnosis.
  The grant-plane concurrent-replacement pin verifies that a later uncounted
  replacement cannot erase the in-flight spend marker. The local door's
  cancellation and advisory contracts are unchanged. No wire or custody
  change; the additional retained context is existing audit metadata only.
  *Pinned 2026-09-23 (gortyn/4.6, future/0140):* the per-REASON bucket, the
  open-time single row, cancellation keeping the pair, and the `suppressed`
  tally at all four writers — unpinned before: every handler-level pin ran in
  one window, where the tally is zero — NEW
  `a_withheld_tally_rides_the_next_written_row_of_each_writer`.
  [`results/M4.6-pins.md` §P4-27](results/M4.6-pins.md#p4-27).
- **P4-28 — `serve_agent`.** Shipped: absent is OFF; set with no resolvable
  upstream refuses startup naming both keys; set on Windows refuses startup;
  when set, startup WARNs one line per installed record naming a peer
  requester, and "unknown" with no set. The refusal is a PURE function
  (`refuse_serve_agent_if_unsatisfiable`) with a `cfg!` pivot rather than
  `#[cfg]`, so both platform arms run on every lane. Differs from the spec:
  nothing. Pinned by
  `serve_agent_refuses_startup_without_an_upstream_and_on_windows`.
  DISCRIMINATED: returning `Ok` unconditionally reds it (run
  `cfb3e178-d4c3-4f26-87b3-9901247109d5`).
  Security-review correction: the configuration pin proves refusals, not
  warnings. The original startup-only call always saw an empty plane and
  nothing warned when the first grant set landed. The install gate now emits
  the added/changed peer-record warnings while serving; a sequence-only
  refresh is silent, and a non-serving seat emits no activation warning.
  `serving_warns_when_peer_grants_first_land_and_change` drives the production
  poller, including the initial unknown warning, first installation, changed
  binding and unchanged redelivery. It failed before the fix with zero
  activation warnings instead of two (run
  `a03637c5-680a-44e0-8b11-6ce16e40c0a4`). These warnings now include the
  record's user, destination and namespace scope beside requester/key/kind.
  The final review also found that a future-dated record was skipped by the
  warning's current-time validity filter and could activate without another
  install. Scheduled, unexpired records are now disclosed too, with
  `not_before_unix`, expiry and `valid_now`; enforcement still uses the real
  request clock. Extending the same pin with a scheduled record and its
  unchanged refresh failed before this correction with two warnings instead
  of three (run `5c5d34b5-a4f7-410f-8f1f-15a24efc4288`).
  *Pinned 2026-09-23 (gortyn/4.6, future/0140):* each refusal arm its own
  splice (the old `cfb3e178` was one splice for both); "absent is OFF" end to
  end — NEW `tests/integration/serve_agent_e2e.rs`, two real proxds differing
  only in `serve_agent` (flipping `main.rs`'s `unwrap_or(false)` left the
  three config pins green, `20260923-230122Z-83346-000000`; red
  `20260923-225402Z-64928-000000`) — which also pins the startup "unknown"
  WARN at its call site; the call site's `cfg!(target_os = "windows")` by a
  `main.rs` scrape. The default is read twice (the refusal and the wiring);
  both copies are now pinned. [`results/M4.6-pins.md`
  §P4-28](results/M4.6-pins.md#p4-28).
- **P4-29 — the audit surface.** Shipped: the request payload's appends 27–34
  plus `presenting_endpoint_id = 35`, the closed payload's 6–8 plus
  `presenting_endpoint_id = 9`, `GrantDeniedPayload.suppressed` 7, both
  `suppressed` scalars with EXPLICIT presence because zero is meaningful;
  served rows with all-`None` actors and attribution in-payload;
  `correlation_id` recorded only when canonical; `mesh_closed` appended to the
  closed-reason set; registered kinds stay 60.

  **Security-review correction — the attribution this text claimed did not
  exist.** The close payload's `peer_device_uuid` was listed as shipped and is
  never filled on the served path: `ended()` holds no snapshot, so it cannot
  resolve a requester. The close row's only link to a peer was therefore its
  `connection_id` join to its request rows — and cancellation or the refusal
  budget is exactly what removes those, so attribution vanished precisely under
  a flood, when an operator most wants it. `correlation_id` is no substitute:
  it is a dialer assertion, not identity, and is not required to be unique even
  across simultaneous streams. Both reviewers reached this independently, from
  opposite directions.
  The fix adds the TLS-VERIFIED presenting endpoint to both payloads. The
  session keeps that endpoint, which is a transport fact rather than an
  authorization one: decision 3 forbids caching a resolved requester UUID
  because a newer set may re-bind an endpoint to another device, and an
  endpoint cannot be re-bound — it is what TLS authenticated for this
  connection. That is only safe while nothing READS it to decide, which is
  asserted rather than asserted about:
  `a_close_row_names_its_peer_by_endpoint_and_that_endpoint_decides_nothing`
  re-binds the endpoint to a device no record names and requires the very next
  request to be refused. DISCRIMINATED: a close row that does not name its
  endpoint (run `dd443b4b-cdda-47f1-b529-93c1f69b9483`), and the requester
  cached per session — the decision-3 bug a stored endpoint could invite,
  P4-11's own splice reused so that it reds two tests instead of one (run
  `f46fa8e4-0f03-4664-8e7a-f7d736f93804`). `peer_device_uuid` stays empty on a
  close row, deliberately: guessing one is the cached-UUID bug D3 forbids. Differs from the spec in one
  detail P4-31 forced: the registered reason array is held in lockstep with
  the broker crate by SCRAPING that crate's own test file, because a shared
  const would mean touching the protocol core. Pinned by
  `a_stream_that_carried_no_request_writes_no_close_row`,
  `a_close_row_carries_the_streams_identity_and_its_request_count`,
  `every_stream_end_maps_to_its_own_close_reason`,
  `a_close_row_is_written_even_once_the_peers_refusals_are_all_withheld`,
  `agent_request_reasons_match_the_broker_vocabulary_source`,
  `agent_request_reason_strings_round_trip`, and the standing
  `proto_audited_markers_match_registered_kinds` /
  `docs_cite_current_audit_kind_count` guards. DISCRIMINATED: a close row for
  an idle stream (run `7468aa23-5267-4659-b37b-c25602d29eb5`); the close row
  losing its `connection_id`, which is its only join to its request rows (run
  `ea830d98-9f73-43f9-bf88-b969884c79ae`); `Local` guessing `eof` instead of
  reporting what the handler recorded (run
  `26e048bd-8637-4b38-bb6a-dddbb912687b`); the close row budgeted (run
  `293fe745-3028-40c0-a349-336d5b0a222b`); the registered array drifting from
  the broker's vocabulary (run `c9d94200-9293-46ad-8aa1-4454cf349d54`).
  *Pinned 2026-09-23 (gortyn/4.6, future/0140):* all-`None` actors
  (`20260923-231256Z-99745-000000`, through `actor_task`: the other two
  columns are foreign keys, so a splice there loses the row instead); the
  canonical `correlation_id` is judged only in the mesh decoder (P4-2's runs).
  [`results/M4.6-pins.md` §P4-29](results/M4.6-pins.md#p4-29).
- **P4-30 — the attested slot is never an authorization input.** Shipped:
  `AgentOpen.principal` is recorded on every row and consulted by nothing; the
  verdict is invariant under every value including absent. Differs from the
  spec in one placement detail: the proptest twin is IN-MODULE rather than
  `tests/*_proptest.rs`, the same binary-crate constraint that moved G6.
  Pinned by `the_attested_slot_is_never_an_authorization_input` (ten curated
  values, each one something a mistake would key on) and
  `no_attested_slot_changes_what_the_seat_decides` (256 cases, weighted to the
  same space). DISCRIMINATED: the slot overriding the resolved requester reds
  BOTH twins, and the proptest's shrinker lands unprompted on the SEAT's own
  uuid — the same witness the table was hand-built around (run
  `9eacce85-1bfe-4ba8-8b04-ae7148bb7903`); an absent slot refusing the open
  (run `07c87822-2535-499a-8c2c-8113783aba72`); the slot not being recorded
  (run `a1a4a3c2-76fe-42b1-ae4f-870b260373f7`).
- **SR-1 — the fleet's share of the operator's agent is bounded** (added by the
  gortyn/4.2 security review; not a kickoff item, because nobody had asked the
  question). Shipped: `AGENT_UPSTREAM_CONNECTION_LIMIT = 128`, a daemon-wide
  semaphore taken before the upstream socket and held for the CONNECTION's
  whole life.
  Why it was needed, measured rather than argued: OpenSSH's `ssh-agent`
  imposes no cap of its own — it served 700 concurrent connections without
  refusing — and its real ceiling is its `RLIMIT_NOFILE`, which the same agent
  under a deliberate 128-descriptor limit demonstrates by serving 118.
  `launchctl limit maxfiles` is 256 on this host, so a launchd-started agent
  serves roughly 246, while the mesh admits `AGENT_PEER_STREAM_LIMIT` = 64
  streams per peer and nine members reach **576**. That exhausts 246 twice
  over, and the failure lands on the OPERATOR — unable to reach their own
  agent — rather than on the peers causing it.
  `AGENT_PENDING_SIGN_LIMIT` does not bound this: it bounds pending SIGNS, and
  an idle accepted stream holds its upstream connection (P4-22) without ever
  taking a sign permit. Daemon-wide rather than a smaller per-peer stream
  limit, for decision 2's own reason — a per-peer bound cannot bound nine
  peers. 128 is half a conservative agent, so the operator keeps more capacity
  (≥118) than the whole mesh can take at any moment. A refused stream is
  answered `upstream_unavailable`, which is what it is from the requester's
  side, so no audit vocabulary is appended.
  Pinned by
  `the_upstream_connection_bound_refuses_before_exhausting_the_operators_agent`,
  whose second half is the unobvious one: every earlier stream is IDLE when the
  bound is hit, and a closed stream returns its slot. DISCRIMINATED, both red
  at "past the bound the seat refuses rather than opening another socket on the
  operator's agent": no bound at all (run
  `407da8a0-e529-4e9b-a644-11a21215982e`), and the permit released at the end
  of the round trip instead of with the connection (run
  `b3cab9a9-0704-4d5d-b15f-79d93fac63cf`) — which is what a reasonable author
  would write, and which bounds nothing, because the sockets outlive the
  requests. The measurement is
  `measure_the_upstream_agents_concurrent_connection_ceiling`, opt-in behind
  `PROXENOS_LIVE_AGENT_FD_MEASUREMENT=1` (run
  `97cb6783-fcf6-439f-8028-81785caaf8d8`).
  Whole-branch review correction (gortyn/4.6, F-19; the operator's ruling of
  2026-09-23, re-ruled the same day from a hard per-peer cap to a fair share
  with a reserve): the bound had no per-PEER share, and that residual was
  stated nowhere. Two named requesters, each holding 64 idle streams that
  were served one identities request, take all 128 permits, and every other
  member's first upstream contact is then refused. Omitting the two from the
  grant set does not free the permits: an identities-only stream records no
  key, so the sweep spares it (decision 7), and the naming gate cuts it only
  at its next request, which an idle holder never sends.
  **The predicate** (`AGENT_PEER_UPSTREAM_SHARE` and
  `AGENT_UPSTREAM_RESERVE` in `mesh_agent.rs`). Each peer has a SHARE of **32**, derived rather than
  chosen: it is the most streams one honest forwarding door can present at
  once (the per-door cap, `AGENT_DRIVEN_LIMIT`, P4-45), and a const
  assertion ties the share to that cap. A peer holding FEWER permits than its
  share takes one whenever one is free. A peer AT or PAST its share takes one
  only if at least a RESERVE of **32** permits stays free after the take.
  Otherwise the contact is refused as the daemon-wide bound's is
  (`upstream_unavailable`), so no audit vocabulary is appended.
  **What it buys.** A lone busy seat keeps its full 64-stream bound while
  the fleet is quiet: past its share it can still take permits until only
  the reserve is left, so a dialing seat forwarding through two busy doors
  is not refused. Starvation is bounded: a beyond-share take never consumes
  the last 32 permits, so however many permits greedy peers hold, 32 stay
  free for peers still below their share.
  **The residual, stated.** The reserve protects peers BELOW their share
  only from beyond-share takes. Four or more named requesters each holding
  their full share (4 × 32 = 128) still exhaust the bound through
  within-share takes alone, and then every other member's first upstream
  contact is refused. Omission cuts them only at their next request, as
  above.
  *Pinned 2026-09-23 (gortyn/4.6, future/0140):* the share, the reserve
  refused past it, the reserve within it, and the count returned on close —
  the two uncited tests, four splices. [`results/M4.6-pins.md`
  §SR-1](results/M4.6-pins.md#sr-1).
- **P4-31 — the local tiers are behaviour-unchanged.** Shipped: nothing, which
  is the point. VERIFIED rather than spliced, because the obligation is the
  absence of a change: `git diff gortyn/phase-4...HEAD --
  crates/proxenos-ssh-agent-broker` is EMPTY, and so is the diff of
  `crates/proxenos-daemon/src/agent/tests.rs` — phase 3's door tests pass
  unmodified. Differs from the spec: nothing. This shaped two other items:
  P4-19's re-framing (the core's encoder, no new constructor) and P4-29's
  source-scrape lockstep both exist because this crate could not be touched.
  Whole-branch review correction (gortyn/4.6, F-85): the `agent/tests.rs`
  half held at 4.2's close (`96526595`) and not over the phase. `de663cb0`
  (4.3, S4a) added one field to the Rig's `AgentBroker` literal
  (`mesh_configured: false`), and `bb5a7333` (the 4.6 Codex round) added
  another (`work: TaskTracker::new()`) and two new tests. No existing test's
  body or assertion changed: over the phase the file's diff is 108 lines
  added and none removed. The protocol-core crate's diff over the phase is
  still EMPTY. What holds is therefore "phase 3's door tests pass with their
  assertions unmodified", and the Rig's literal is the one place a new
  `AgentBroker` field still has to touch them.

*The OQ6 measurement — the pending-sign cap (2026-09-18, thor / macOS, a REAL
OpenSSH `ssh-agent`, ed25519 and rsa-4096 keys, each sign on its own
connection as a stream of this seat makes it).*

| | |
|---|---|
| ed25519 sign, sequential | median 515.8 µs, p99 684.3 µs (n=50) |
| per-sign under concurrency | 416.6 µs at K=2 → 329.3 µs at K=32 — FLAT |
| wall under concurrency | 833 µs at K=2 → 10.5 ms at K=32 — LINEAR in K |
| throughput ceiling | ~2,700–3,000 signs/s |
| rsa-4096 sign | median 7.0 ms (n=20) — the queue's unit |
| operator's ed25519 sign behind K rsa-4096 signs | K=1 7.1 ms · K=8 55.9 ms · K=16 109.1 ms · K=32 218.9 ms · K=64 451.4 ms |
| against `K × rsa_median` | 7.0 · 56.0 · 111.9 · 223.8 · 447.7 ms — within 3% at every K |

**`ssh-agent` serializes, and the queue is strict FIFO ACROSS CONNECTIONS.**
Per-sign cost does not fall with concurrency and wall time grows linearly, so
the upstream is one worker; and a cheap request arriving behind K expensive
ones waits for all K, not for a fair share. The operator's own wait is
therefore `cap × upstream_per_sign`, measured rather than assumed.

*What the cap is a bound on.* Not descriptors — each stream carries its own
upstream connection (P4-22), so a permit costs no socket. Not the
per-requester bound — the turn already holds each seat to one in-flight
request. It is the FLEET'S SHARE of a resource the operator also uses, and
the local door deliberately takes no permit from this semaphore, so the
operator is never refused because the fleet is busy. That is exactly why the
FIFO result matters: not being refused is not the same as not waiting.

*The derivation.* From below, the cap must not refuse lawful traffic: the turn
bounds the fleet to one sign per member, so a cap under the fleet size (9)
would refuse a legitimate burst. From above, 16 holds the operator to 8 ms
behind a saturated fleet at the measured ed25519 upstream, 112 ms at rsa-4096
and ~1.6 s at a 100 ms hardware-backed one. **`AGENT_PENDING_SIGN_LIMIT` stays
16; what changed is that it now has a derivation instead of a placeholder.**

*The residual, stated rather than closed.* A touch-required or prompting
upstream (~1 s/sign) puts the worst case at 16 s, past any budget worth
stating. The honest answer is that such an upstream should not serve the mesh
at all, not that the constant should shrink — a cap small enough for it would
refuse the fleet's lawful traffic. No knob is added for a configuration nobody
runs.

*Instrument proof — one fault found and fixed before any number was recorded.*
The first version of the operator-wait leg used ed25519 for the K background
signs and did not synchronise on them, and reported a FLAT operator wait
(1.3×–1.9× unloaded at every K from 1 to 64) — which would have read as "the
upstream interleaves fairly, so the cap does not matter". It was an artifact
twice over: a 0.4 ms sign drains as fast as it is issued, so no queue ever
formed, and on a current-thread runtime the K spawned tasks had not reliably
reached the socket when the operator's did. The fix is both halves — rsa-4096
for the background load (an order of magnitude slower, a real key type) and a
semaphore each background task releases once its request is ON THE WIRE, so
every one of the K is genuinely outstanding before the operator's is issued —
and the curve went from flat to linear-in-K at 3% error. Per the phase's own
rule, a disagreement of that shape is an INSTRUMENT FAULT, never a ruling.

*The OQ5 measurement — security-review correction (2026-09-18, local macOS
seam rig with a real store, audit chain and ledger).*

The original measurement omitted verdict-refusal WARNs because the code did
not emit them. Its seven-reason sample omitted extension and stateful bind
failures, sent the "uncovered user" blob without a SIGN_REQUEST envelope, and
included synthetic self/nonmember opens in a named-remote-peer count. Seven
was not an exhaustive bound. The previous 700× margin and 218 MB/day figures
therefore do not establish the claimed fleet-wide bound.

The corrected instrument enables proxd's INFO/WARN formatter, writing to a
temporary file and asserting one WARN for every measured refusal. It measures
chain capacity using the actual populated `grant.denied` + `agent.request`
pair, and checks explicit named-peer request sequences against their expected
reasons. A temporary file measures that sink's cost; it is not a benchmark of
any fleet log collector or rotation policy.

Rerun: `measure_the_refusal_rate_a_hostile_peer_can_force`,
`PROXENOS_LIVE_AGENT_BUDGET_MEASUREMENT=1`, nextest run
`c66a37c1-f116-4246-9e39-1699a03124e6`:

| Quantity | Observed |
|---|---:|
| covered-key, unmatched-namespace verdict denials | 14,754 events/s |
| unconditional WARNs during the two-second sample | 29,509 |
| formatted log bytes during that sample | 6,344,435 |
| populated denial-pair append throughput | 5,544 rows/s |
| distinct named-peer reason witnesses | 15 (sample only) |
| registered vocabulary used for the conservative bound | 41 |

The witnesses include `unsupported_extension`, `bind_malformed`,
`bind_forwarding`, `tainted`, `already_bound`, `bind_session_mismatch`,
`bind_signature_invalid`, `bind_session_id_empty`,
`bound_connection_non_userauth` and `destination_disagreement`, in addition
to the five ordinary request-refusal reasons. The registered vocabulary is
used even though some entries belong only to other doors: overcounting is
safe for this upper bound; an incomplete sample is not.

*Derivation.* 41 reasons × 4 events × 2 rows × 1440 windows = **472,320
budgeted-refusal rows/day per peer**, or **4,250,880 across nine members**.
That is **49.2 rows/s**, about **113× below** the measured standalone writer
capacity. On the measured denial path, unbudgeted demand is 29,508 rows/s,
above that capacity; demand and sustainable throughput are separate figures.
*(2026-12-25, coordinator-roles part 1: 47 reasons are registered now. The same
derivation gives 541,440 rows/day per peer, 4,872,960 across nine members,
56.4 rows/s, about 98× below the measured capacity, and 1.46 GB/day. The budget
is unchanged.)*
At the explicitly assumed 300 B/row, the budgeted-refusal component is
**1,275,264,000 bytes/day (1.28 GB/day)**. Physical SQLite/log growth was not
measured. These figures exclude the deliberately unbudgeted allowed, spent,
served and close rows and refusal WARNs; they are not a total disk-growth cap.
The previously stated restart/backward-clock residuals also remain.

**The budget stays 4 events per 60 seconds.** No settled policy or capacity
constant changes. The supervisor's independent rejection budget remains the
unmeasured `future/0084` follow-up. The witness regression
`reason_samples_include_extension_and_stateful_bind_refusals` failed before
the correction at the missing `unsupported_extension` case (run
`1e0b94a6-f70f-478c-9099-471cdc57c31f`); the corrected table also asserts that
"uncovered user" actually reaches `no_matching_grant`.

*Scope, both measurements.* One host, hermetic, opt-in
(`PROXENOS_LIVE_AGENT_SIGN_MEASUREMENT=1` and
`PROXENOS_LIVE_AGENT_BUDGET_MEASUREMENT=1`); the sign measurement additionally
FAILS rather than skips if OpenSSH is absent, because a measurement that
self-skipped into a pass would read as a number. The chain's absorption rate
is a property of this host's disk and will differ on the fleet's Linux boxes;
the ratio above describes this host, request path and logging sink; other
fleet platforms require their own measurement. `future/0084` — which recorded the supervisor's
two bounds as guesses and asked what evidence would move them — is updated
with what this contributes and what it does not.

**4.3 — the dialing seat, sandboxes**
- **P4-32** `AgentForward` at tag 29: the raw-byte tag pin, the discriminant
  string, encode/decode round trips (populated and empty), non-uuid targets
  rejected and targets canonicalized at decode, exact subset attenuation
  (IFF, both directions) with the empty set as bottom, cross-variant
  incomparability in both anchor sets, and a never-template-seeded test; the
  owner-set 8 / issued 7 assertions are untouched.
- **P4-33** The recipe field and the two spec fields: the target requires
  `agent_brokering`, must be a canonical device uuid, and old descriptors
  decode absent; spec fields 2 and 3 are present together or the create
  refuses. The create-time availability gate is decided in the DAEMON's sink,
  target-aware: `AgentConnectionSink::available(target)` is true for a
  forwarding mount iff `[mesh]` is configured, and for a local mount iff the
  upstream resolves — every backend passes the mount's target it already
  reads and adds no logic of its own; a local create on a seat with no
  upstream still refuses exactly as today (P4-31), and a forwarding create on
  such a seat is admitted.

  **Update (2026-12-29, #1172):** `proxd join` now writes a settings file of
  its own, `join.toml`, which stands under `config.toml` and turns the mesh on
  as a `[mesh]` table does.
- **P4-34** `recipe_launch` pre-issues EXACTLY tag 28 and tag 29{[the
  target]}. A raw `SandboxCreate` is value-checked against
  `AgentForward{[its spec's target]}` — a capability for K1 with a spec
  naming K2 refuses at create — and cannot claim recipe provenance.
- **P4-35** The forwarding door checks tag 28 and then
  `AgentForward{[its target]}` per request at the door's ONE capability site,
  before any mesh contact, posture-blind, never with an empty requested set,
  re-validating the capability's kind, holder and target coverage each time;
  a K1 capability behind a K2 target refuses at the door; `capability_denied`
  keeps exactly one producer per payload and the row names the checked
  `forward_capability`; revoking either capability refuses existing
  connections.
- **P4-36** A forwarding door runs no grant verdict and ignores its seat's
  posture — pinned on a dialing seat at `on`, where a forwarded sign is NOT
  refused `key_not_covered` locally; it relays the remote identities answer
  without filtering it by local coverage; its rows leave `posture`,
  `key_covered` and `advisory_denial` empty.
- **P4-37** The crossing set: identities requests, sign requests and
  session-bind messages cross, in order, after local hygiene, and the client
  receives the key-holding seat's reply to each — a bind the local driver
  would answer itself included. A sandbox door ALWAYS sends the slot, so on
  an honest seat an absent slot means host-side.
- **P4-38** Protocol hygiene precedes forwarding: a forbidden message type, a
  malformed to-be-signed blob and a tainted connection are refused locally
  with ZERO frames sent on the mesh, and a local taint closes the stream.
- **P4-39** One local agent connection ↔ one stream, for life, opened at
  the connection's first forwarded message: a dead stream, a closed
  connection or a gap timeout answers any pending request with the FAILURE
  byte and CLOSES the local connection — it is never re-streamed, and a sign
  request whose session-bind travelled on an earlier stream is never served
  as unbound; the door keeps serving NEW connections.
- **P4-40** A refusal is final for that local connection: no retry, no
  rewrite, no fallback to a local upstream, from either side's refusal.
- **P4-41** A registered remote reason is recorded verbatim UNLESS it is one
  this seat's own forwarding door authors; that reason, like an unregistered
  one, is recorded as `unregistered_refusal_reason`; the sandbox receives only
  the FAILURE byte in every case.
  *Amended 2026-09-19 (gortyn/4.4 planning; the operator's ruling).* It read
  "a registered remote reason is recorded verbatim", so membership in this
  seat's own registered vocabulary was the whole gate — which let the remote
  write this seat's own VERDICT (`capability_denied`) or this seat's own
  account of the PATH (`peer_unreachable`, `stream_lost`, `self_dial`,
  `unregistered_refusal_reason`) into this seat's chain. 4.4 raises the stakes:
  host-door rows carry the OWNER USER as actor, so a forged `capability_denied`
  would read as a verdict about a human's own capability. The accepted set is
  now the broker crate's 34 plus the 2 only the key-holding seat's serve loop
  authors (`peer_stream_limit`, `sign_capacity`) — **36** — and it is stated by
  construction, not hand-picked: `DOOR_AUTHORED_REASONS` is scraped against the
  door's own sources. Nothing else moves; the five stay members of the
  append-only `AGENT_REQUEST_REASONS`, and P4-42/P4-43 are unchanged.
- **P4-42** A path failure is recorded as `peer_unreachable` or
  `stream_lost`, never as `upstream_*`.
- **P4-43** A forwarding target equal to the local seat never dials (zero
  dial events) and is refused.
- **P4-44** The dial leg registers before first use, reuses the cached live
  connection for a new local connection, falls through a stale one only at
  that stream open, and a revoked peer's fresh connection is torn down at
  register.
- **P4-45** Each forwarding door's concurrent streams are capped below the
  per-peer bound, so one door cannot exhaust its seat's allowance at K.
- **P4-46** The G5 baseline table is taken by the method below and a bracket
  is PROPOSED from it.
- **P4-47** `proxenos-test-client` gains the target flag and the app's recipe
  editor preserves the field across a round trip.

**4.4 — the host door**
- **P4-48** `ssh_agent_forward_seat` unset ⇒ no socket file exists and a
  leftover is unlinked; set ⇒ the socket at the specified path and a startup
  WARN naming the seat and the path; set without `[mesh]`, set to the local
  seat, or set on Windows ⇒ startup refusal.

  **Update (2026-12-29, #1172):** `proxd join` now writes a settings file of its
  own, `join.toml`, which stands under `config.toml` and turns the mesh on as a
  `[mesh]` table does.
- **P4-49** The owner-armed pair: the door serves a request iff the owner
  holds a LIVE User-bound `agent_brokering` and a LIVE User-bound
  `AgentForward` covering exactly `{the configured seat}`, both checked per
  request at the door's single site with `calling_session = None` (the row
  attributed to the owner user with no session, not to a `Requestor` — the
  spec read `Requestor::Kernel` until the gortyn/4.6 review, F-86; a
  session-bound capability of the right
  kind answers `binding_mismatch`); with the one pair the arm step issues,
  revoking EITHER half refuses the next request `capability_denied` and
  existing connections, across a restart, until the owner re-arms (the arm
  step refuses while a live pair exists); a deliberately issued second pair
  keeps the door open until it too is revoked (the door's authority is the
  SET of live qualifying halves); the check rows carry an empty
  `calling_session` and the owner user with no session; a pair for another
  seat refuses; no code path
  mints a capability without an issuing session (a source scrape over the
  engine's callers, the `capability_denied`-single-site mould). The arm step
  is two `IssueCapability` calls from an owner session, exposed by
  `proxenos-test-client` for the phase (P4-47's verb).
- **P4-50** Host-door rows attribute to the daemon's owner user, carry
  `direction = dialed`, and the open frame carries no slot.
- **P4-51** Socket hygiene: the parent — the runtime directory — is verified
  private (a real directory, this uid's, mode `& 0o077 == 0`) before the bind,
  NEVER created or chmodded, and anything else refuses startup leaving it
  unchanged; the socket is never connectable at a wider mode; every accept
  checks the peer's uid; a stale socket is unlinked with a WARN when
  something answered there; the accept loop uses `UnixAcceptSupport` and
  recovers descriptor exhaustion without cancelling held clients.
  *Amended 2026-09-20 (gortyn/4.4; the socket-location ruling).* It read "the
  0700 parent exists before the bind" and "unlinked under the daemon lock".
  The door moved beside the IPC socket (decision 14), so the parent is no
  longer the daemon's own and the `StateLock` no longer covers the path; the
  stale handling keeps its shape and rests on the IPC listener's
  one-daemon-per-runtime-directory model, residual `docs/future/0020`.
- **P4-52** `enable`: the live `IdentityAgent` line appears only under
  `--identity-agent`, which refuses unless the host door's SOCKET exists; the
  default output keeps a (rewritten) comment; the flag refuses on Windows;
  the pinned stanza test and its live-line count are updated deliberately.
  *Amended 2026-09-19 (gortyn/4.4 planning, the operator's ruling R1) and
  2026-09-20 (the socket-location ruling).* It read "refuses unless the forward
  key is set". Reading the key out of `config.toml` fails OPEN in the window
  that matters — key written, proxd not yet restarted — which writes exactly
  the dangling line this refusal exists to prevent, and it would need a second
  parser of the daemon's file. By P4-48 the door's socket exists iff the daemon
  RESOLVED the key as set, so an `lstat` of it (never a connect) covers the
  flag, env and file legs uniformly and fails closed. The path is the IPC
  socket's sibling, from the shared derivation over the socket path `enable`
  already resolves (`--socket` ▸ `<state_dir>/socket-path`), so `--socket`
  yields it directly and no `--socket` refusal exists.
- **P4-53** The client docs ship (ControlMaster, `SSH_AUTH_SOCK` / the
  operator's own `Host *`, the three-seat demo, "a live line REPLACES your
  agent for `.mesh` hosts") and record three OpenSSH probes: a stock client
  never requests a signature for a key the agent did not list; a dangling
  `IdentityAgent` hides the operator's other agent keys; how a user `Host *`
  `IdentityAgent` interacts with a short alias versus a direct `<uuid>.mesh`
  name. The grant-arming runbook gains its pre-serve step — review every
  installed `ssh-signing` record that names a peer requester BEFORE setting
  `serve_agent` — as the approval-surface block's named duty; the item closes
  on the runbook text, an artifact check.

**4.5 — Windows unchanged (mjolnir)**
- **P4-54** On a Windows seat: the daemon starts and mesh presence works; the
  tenant is not offered; `serve_agent` and `ssh_agent_forward_seat` each
  refuse startup when set; the HCS agent directive still refuses typed;
  `enable` writes no `IdentityAgent` line and refuses the flag.

**4.6 — evaluate + close**
- **P4-55** G5 is ratified or retained against its baseline table; the leg
  whose key-holding seat is at `off` also asserts, in the same run, that a
  member NOT named as a requester is refused.
  *Disclosed for the ruling (2026-09-23, the gortyn/4.6 whole-branch review,
  F-61).* `added` subtracts K's served-row `duration_us` for the SAME request
  (the evidence plan's method; `g5.rs`'s join on correlation id and
  `request_index`). K's duration runs from `request()`'s entry to the row's
  append, so it contains K's verdict, its `grant.allowed` append and the
  `served()` acknowledgment, and `added` therefore excludes all three BY
  CONSTRUCTION. That is the subtraction working: the upstream-delay
  instrument proof depends on it. But it means a slow supervisor loop or a
  slow audit store on K moves both durations equally and is invisible to
  G5. The ruling ratifies or retains a bound on the two doors' own work and
  the path. The end-to-end sign latency, and K's share of it, are read from
  K's served-row durations, not from G5.
- **P4-56** G6 on the real fleet, both orderings.
- **P4-57** The counted budget: N forwarded signs served with `counted =
  true`, the next refused `budget_exhausted` and relayed, the connection
  still up afterwards; the control leg against an uncounted record never
  exhausts; no set is installed mid-leg (`future/0111`).
- **P4-58** The joint demo is recorded.
- **P4-59** The Checkpoint's inputs come from a SCHEDULED N.
- **P4-60** The close: `0.27.0` (after `cargo clean`), the docs-cited counts,
  the invariants delta, per-item close texts.

*Close texts (2026-09-19, gortyn/4.3 — the dialing seat. Evidence
[`results/M4.3.jsonl`](results/M4.3.jsonl), collected on CI run 35430155093
at `07b9d5d8` — every lane green, Windows included; verdict MET. That record
REFERENCES the items below by pinned line rather than copying them; the close
texts here are the authority. Built across three
sub-PRs into the feature branch: [#342](https://github.com/proxenos-systems/proxenos/pull/342)
(S4a, tag 29 and the create gates, merged at `c2fd6a04`),
[#343](https://github.com/proxenos-systems/proxenos/pull/343) (S4b, the mesh
dial-leg fixes and the forwarding door, merged at `a3572206`) and
[#344](https://github.com/proxenos-systems/proxenos/pull/344) (S4c, the client
surfaces, the rig and this close). Evidence `results/M4.3.jsonl`; the G5 table,
its instrument proofs and the PROPOSED bracket are
`results/M4.3-baselines.md`. Splice run ids are panoptest `discriminate` run
ids (`.panoptest/runs/<id>/`) rather than 4.2's local nextest ids: the suite
wraps the same `cargo nextest run` but makes a zero-selected filterset an
`instrument_error` instead of a green, so a splice proof cannot read as met
over nothing. Every run below is `kind: met` — under `expect = "fail"`, met
means the selected test FAILED under the splice.*

*Note (2026-12-27, ADR 0039): the code of the Linux container is gone, and two
tests of this record with it.
`agent_create_gate_is_target_aware_on_the_container_tier`: the micro-VM's
create has the same refusals in
`create_refuses_the_agent_directive_without_an_upstream_or_a_resolved_capability`
and `create_opens_the_forward_door_with_the_mounts_target`.
`the_control_directory_precondition_precedes_the_sink_for_both_doors`: a VM
has no control directory, so nothing takes its place. The recorded runs
stand.*

*Six deviations from the kickoff were decided during the build and are stated
once here rather than repeated per item:*

1. **The forwarder is NOT a field on `AgentBroker`.** Phase 3's
   `agent/tests.rs` builds the broker by struct literal, so any new field
   forces an edit there — the P4-31 tripwire. The installed sink is a new
   `forward::AgentDoors { broker: AgentBroker, forwarder: ForwarderSlot }`;
   `AgentBroker` no longer implements `AgentConnectionSink` (its `available`
   and `open` are inherent now, bodies unchanged, so `broker.open(scope)` in
   phase 3's tests resolves as before) and S4a's stub `open_forward` is GONE
   rather than left as a second, dead door. `agent/tests.rs` diff over S4b:
   EMPTY. `mesh_agent.rs` diff: EMPTY. Protocol-core crate diff: EMPTY.
2. **One accept loop, two doors** (`agent::open_door`): the local `open`'s
   loop moved verbatim into a fn both doors call. It is what makes P4-45's cap
   the SAME line of code for both doors.
3. **Every row and the close row of a forwarding door are `direction =
   dialed` + `peer_device_uuid`, from the first request** — not only "when a
   stream was ever opened". The PRD's own trap ("`request_index` is absent on
   a DIALED row for a request refused before forwarding") makes a
   pre-forwarding refusal a dialed row, and a connection whose request rows
   say `dialed` while its close row says local would disagree with itself.
   `correlation_id` is the part that waits: empty until an open is ATTEMPTED.
4. **OQ2 — a local taint closes the STREAM, not the local connection.** The
   PRD says only "a local taint closes the stream"; the connection stays up
   answering `tainted`, byte-identical to phase 3's door (P4-31's "the local
   tiers behave identically"). The link goes `Closed` even if no stream was
   open yet, so a tainted connection can never open one (belt and braces —
   the core already refuses everything on it before it could cross).
5. **OQ3 — the door reads its seat from `plane.seat_device_uuid()`**, the
   SOLE binding of this endpoint in the installed membership: K's own
   `local_seat` rule, so the two ends agree, no new field, and nothing for the
   seam to answer. Residual, inherited from that rule: an endpoint bound to
   TWO uuids names no seat on either end, so neither refuses `self_dial` —
   the dial then meets K's ordinary gates.
6. **`forward_capability` on non-denial rows:** set whenever tag 29 was
   CHECKED — so on every row past the capability site, refusals included —
   and empty only on a tag-28 denial, where it never was.

*The milestone also closes the defect gortyn/4.2's security review handed it,
and records the plan's own mid-flight amendment:*

- **The inherited gap-timeout defect (gortyn/4.2 security review, reviewer
  `codex`, Q3; 4.1's code).** Shipped: `AgentClientStream` holds ONE absolute
  `gap_deadline: tokio::time::Instant`, armed at acceptance
  (`AgentClientStream::accepted`, the handshake's only constructor) and moved
  ONLY by a recognized, legal arm — `progress`, `reply`, `refused`
  (`heard_from_the_peer`). Every read is `timeout_at(gap_deadline, …)` through
  one `read_body`; an absent/unknown body moves nothing. Differs from the
  kickoff: nothing. Pinned by
  `unknown_frames_faster_than_the_gap_do_not_hold_a_request_open` (unknown
  oneof tag 77 every `GAP_TIMEOUT / 2` for ten gaps under a paused clock; the
  request must end `Lost("gap timeout")` at EXACTLY `GAP_TIMEOUT`).
  DISCRIMINATED against the PRE-FIX tree — the one red in this milestone that
  already existed: run `20260919-014704Z-34896-000000`, 1 failed, the captured
  red reads `unknown frames must not keep the request open past its gap:
  Elapsed(())`. The idle half, `unknown_frames_do_not_keep_an_idle_stream_alive`,
  is DISCRIMINATED by re-arming on the `None` arm (run
  `20260919-015452Z-42989-000000`, 1 failed).
- **`timeout_at` polls the read first — kept, and pinned.** A stream nobody
  read for longer than the gap is NOT dead if the peer's progress frames are
  buffered. Pinned by
  `a_buffered_progress_frame_is_consumed_before_a_passed_deadline_fires` (no
  read for a gap and a half, then a `request` that must succeed).
  DISCRIMINATED: checking the clock before the read reds it (run
  `20260919-015504Z-43378-000000`, 1 failed).
- **`AgentClientError::Violation(String)`, split from `Lost`.** Shipped:
  `Violation` is EXACTLY the set of endings this side resets — an undecodable
  or over-cap frame, a FIN inside a partial frame, an empty or over-cap reply,
  a `request` arm at the dialer, and (idle) any request-scoped arm with nothing
  pending; `Lost` is the gap timeout, a dead stream, a clean FIN under a
  pending request, and a write failure. Differs from the kickoff: nothing.
  Pinned by `a_pending_requests_terminal_errors_split_violation_from_loss`
  (seven endings; BOTH columns asserted per case — the variant and whether a
  reset was asked for, through `PlainMeshStream::reset_observer`) and the
  updated `the_dialer_separates_a_refusal_from_a_wire_violation`.
  DISCRIMINATED: filing the request-at-the-dialer arm under `Lost` reds both
  (run `20260919-015419Z-42300-000000`, 2 failed).
  *Amended 2026-09-23 (the gortyn/4.6 whole-branch review, F-28; the
  operator's ruling).* "EXACTLY the set of endings this side resets" no
  longer holds. The gap timeout now RESETS too (`d4e1946b`: both of
  `read_body`'s gap arms, the deadline and an ignored frame read past it),
  so that a live-but-silent key-holding seat records `io`, as the terminal
  table's row says, rather than `eof`. It still answers `Lost`, so the door
  closes the local connection `mesh_closed` and the row stays
  `stream_lost`. `Violation` is therefore the set of endings that reset AND
  close the local connection `framing`; the gap timeout is the one `Lost`
  that also resets.
- **`AgentClientStream::idle()` (ruled Q-A: the DOOR owns accepted-idle
  liveness).** Shipped: reads under the same struct-held deadline; progress
  moves it and continues; absent/unknown continues and moves nothing; a
  `reply`/`refused`/`request` with nothing pending is a `Violation` (reset); a
  read error or the deadline is `Lost`. Returns only an error. Cancel-safe by
  construction — the frame in progress lives in `AgentWire`, the deadline in
  the struct. Differs from the kickoff: nothing. Four pins, each DISCRIMINATED:
  `the_idle_reader_is_kept_alive_by_progress_and_ended_by_silence` (18
  progress frames then silence; ends at exactly `18 × 10 s + GAP_TIMEOUT`) —
  ignoring progress reds it (run `20260919-015511Z-43568-000000`);
  `the_idle_reader_separates_a_violation_from_a_loss` — ignoring request-scoped
  arms reds it (run `20260919-015458Z-43179-000000`);
  `cancelling_the_idle_reader_mid_frame_never_desyncs_the_stream` (cancelled
  three times mid-HEADER and three times mid-BODY, then a `request` that must
  read a stream in step) — zeroing the wire's fill mark on entry reds it (run
  `20260919-015441Z-42579-000000`);
  `cancelling_the_idle_reader_never_re_arms_the_gap` (silence, `idle()`
  cancelled every ⅔ gap; must still end at exactly `GAP_TIMEOUT`) — re-arming
  per call, i.e. a deadline that lives in the future, reds it (run
  `20260919-015447Z-42790-000000`). 1 failed each.
- **`AgentScope` is byte-unchanged and still `Copy`.** The plan (item 7,
  amended 2026-09-18 after the anchor scout) replaced "add the forward fields
  to `AgentScope`" with a SIBLING `AgentForwardScope { target_device_uuid,
  capability, recipe_content_hash }` reaching the sink through a new
  `open_forward(scope, forward)`, leaving `open(scope)` and `serve(scope, ..)`
  byte-identical. The reason is P4-31: phase 3's `daemon/src/agent/tests.rs`
  builds `AgentScope` by struct literal and relies on its `Copy`, and that
  file's diff over the phase must stay empty. As built, it is: the local
  door's tests are untouched apart from the single struct field the compiler
  required of their rig, and the protocol-core crate's diff over the phase is
  EMPTY.

- **P4-32a — the raw-byte tag pin.** Shipped: `AgentForwardGrant
  agent_forward = 29` appended to `CapabilityGrantProto.variant` after
  `agent_brokering = 28`; tags stay contiguous 1–29, no `reserved` in the
  oneof. Differs from the spec in one presentational detail: the PRD's comment
  block is reproduced as substance under the file's own
  `// ---- gortyn/4.3 (…) ----` section header rather than byte-verbatim (its
  first line, `// capabilities.proto — gortyn/4.3.`, is the PRD labelling
  which file the block belongs to, not proto text). Pinned by
  `agent_forward_encodes_at_oneof_tag_29` (`&bytes[..2] == [0xEA, 0x01]`).
  DISCRIMINATED: renumbering the field to 30 in the `.proto` reds it while
  every round trip still passes (run `20260918-223817Z-18517-000000`, 1
  failed).
- **P4-32b — the discriminant string.** Shipped: `grant_kind_str` gains
  `AgentForward { .. } => "agent_forward"` after `"agent_brokering"`, so the
  store's `grant_kind_str(&grant) != row.grant_kind` guard admits the new
  kind. Differs from the spec: nothing. Pinned by
  `agent_forward_discriminant_is_stable`. DISCRIMINATED: mapping the variant
  to `"ssh_dial"` reds it, and the round trips stay green because `roundtrip`
  only asserts the kind is STABLE across encode/decode (run
  `20260918-223919Z-20287-000000`, 1 failed).
- **P4-32c — encode/decode round trips, populated and empty.** Shipped: both
  codec arms beside `SshDial`'s. Differs from the spec: nothing. Pinned by
  `roundtrip_agent_forward` (two-target AND empty). DISCRIMINATED: encoding
  the target set as `Vec::new()` reds the populated case (run
  `20260918-223929Z-20826-000000`, 1 failed).
- **P4-32d — non-uuid targets rejected.** Shipped: validate-at-decode through
  `decode_device_uuid`, which now takes the caller's static reason so tag 29
  refuses under its OWN append-only string
  (`"agent_forward target_device_uuid is not a uuid"`); tag 27's string is
  byte-unchanged. Differs from the spec: nothing — the spec says the target
  must be a canonical device uuid and leaves the error surface to the impl;
  `CapabilityError::InvalidBinding` takes a `&'static str`, so a parameter is
  the only way to avoid a `format!`. Pinned by
  `agent_forward_rejects_non_uuid_targets`, which asserts the ERROR VALUE, not
  merely that decode failed. DISCRIMINATED: passing the wire strings straight
  through (no `decode_device_uuid`) reds it (run
  `20260918-223944Z-21599-000000`, 1 failed).
- **P4-32e — targets canonicalized at decode.** Shipped: upper-case, braced
  and simple spellings all decode to lowercase-hyphenated, so a pre-issued
  grant compares equal to the door's canonical target. Differs from the spec:
  nothing. Pinned by `agent_forward_canonicalizes_targets_at_decode`.
  DISCRIMINATED: validating without canonicalizing
  (`decode_device_uuid(s.clone(), …).map(|_| s)`) reds it while P4-32d stays
  green — the two obligations are separately pinned (run
  `20260918-224000Z-22382-000000`, 1 failed).
- **P4-32f — exact subset attenuation, IFF, both directions.** Shipped: the
  `Attenuable` arm is `SshDial`'s shape (`c.iter().all(|id| p.contains(id))`)
  under its own discriminant. Differs from the spec: nothing. Pinned by
  `agent_forward_subset_is_at_most` (proptest, `prop_assert_eq!` against the
  computed subset relation for every generated pair) and its table twin
  `agent_forward_narrows_on_target_set`. DISCRIMINATED: collapsing the arm to
  `true` reds both (run `20260918-224044Z-23668-000000`, 2 failed).
- **P4-32g — the empty set is the lattice bottom.** Shipped: emergent from
  vacuous truth, exactly as tag 27 — no clause, and deliberately none, because
  a clause would be a second place for the rule to live. Differs from the
  spec: nothing. Pinned by `agent_forward_narrows_on_target_set`'s empty-child
  assertion (with the comment saying WHY it matters: it is why a door's
  *required* value is always exactly `{the one target}`) and by the proptest,
  whose committed regression seed now re-runs `parent = [], child = []` first
  on every run. DISCRIMINATED: guarding the arm with `!c.is_empty() &&` reds
  both (run `20260918-224103Z-24507-000000`, 2 failed).
- **P4-32h — cross-variant incomparability, in BOTH anchor sets.** Shipped:
  the table's `cross_variant_pairs_are_never_comparable` gains tag 29 against
  `SshDial` WITH THE SAME UUID SET and against `AgentBrokering` — the two a
  mistake would conflate; the proptest's `anchor_set()` gains a tag-29 anchor
  carrying `DEVICE_UUIDS[0]`, the same uuid as the dial anchor, so the
  all-pairs sweep proves the identical-target case too. Differs from the spec:
  nothing. Pinned by `cross_variant_pairs_are_never_comparable` +
  `cross_variant_pairs_never_comparable`. DISCRIMINATED: adding an
  `(AgentForward, SshDial)` subset arm reds BOTH sweeps (run
  `20260918-224124Z-25336-000000`, 2 failed).
- **P4-32i — never template-seeded; owner 8 and issued 7 untouched.**
  Shipped: no template; `agent_forward_is_never_template_seeded` clones tag
  27's pin, and the owner-8 / issued-7 assertions are byte-unchanged. Differs
  from the spec: nothing. Pinned by `agent_forward_is_never_template_seeded`,
  with `baseline_set_has_expected_per_role_counts` and
  `first_seed_inserts_baseline_set` as the counting twins. DISCRIMINATED:
  seeding one owner `AgentForward` template reds all three — the dedicated pin
  AND both counts (run `20260918-224146Z-26195-000000`, 3 failed).
- **P4-33a — the recipe field requires `agent_brokering`.** Shipped:
  `HarnessRecipeProto.agent_forward_target = 26` after `agent_brokering = 25`
  (nothing to unreserve — `reserved 15 to 24` sits before 25);
  `HarnessRecipe.agent_forward_target: Option<String>`, `""` ⇔ `None`;
  `validate()` refuses a target without the door, beside the `SSH_AUTH_SOCK`
  rule. Differs from the spec: nothing. Pinned by a new row in
  `encode_rejects_invalid_descriptor`. DISCRIMINATED: deleting the
  `!self.agent_brokering` arm reds it (run `20260918-231718Z-71031-000000`,
  1 failed).
- **P4-33b — a canonical device uuid, REFUSED not rewritten.** Shipped:
  `validate()` compares the target against `Uuid::parse_str(t).to_string()`
  and refuses any other spelling. The decision behind it: the recipe layer
  must not canonicalize, because `content_hash` is taken over the ENCODED
  descriptor and a rewrite would silently move the hash of a recipe the
  operator never edited — the opposite choice from tag 29's grant decoder,
  which canonicalizes precisely so a grant minted with any spelling still
  compares equal. Differs from the spec: nothing (the spec says "canonical
  device uuid" and leaves the mechanism open). Pinned by four rows in
  `encode_rejects_invalid_descriptor` (upper-case, unhyphenated, a hostname,
  empty). DISCRIMINATED: relaxing the check to `Uuid::parse_str(t).is_err()`
  — accept-if-parseable, the shape that would have canonicalized — reds it
  (run `20260918-231725Z-71374-000000`, 1 failed).
- **P4-33c — old descriptors decode absent, hashes unmoved.** Shipped: prost
  omits an empty `string`, so a pre-4.3 blob carries no field 26 at all and
  decodes `None`. Differs from the spec: nothing. Pinned by
  `a_descriptor_without_field_26_decodes_absent_and_hashes_unchanged`, which
  asserts three things rather than one: the encoded blob contains no field-26
  key (`0xD2 0x01`), it decodes `None`, and `content_hash` is byte-equal —
  plus a non-vacuity check that a recipe which DOES set the field hashes
  differently. DISCRIMINATED: decoding as `Some(p.agent_forward_target)`
  without the empty check makes an old descriptor read as `Some("")` and reds
  it (run `20260918-231754Z-72306-000000`, 1 failed).
- **P4-33d — spec fields 2 and 3, present together or refused, BOTH orders.**
  Shipped: `AgentSocketMountProto.forward_target_device_uuid = 2` /
  `forward_capability_id = 3`; `Mount::AgentSocket` gains the two flat
  `Option`s; the decoder validates each as a uuid under its own message. The
  together-or-refuse rule is `plan_agent_forward`, ONE function all three
  backends call. Differs from the spec in one decided detail: the pair's
  mismatch is a `ResourceUnavailable` at the BACKEND floor and a
  `BadRequest` at the kernel's create door (C3) — two doors, because the
  backend can be driven directly by a test and must not build a forwarding
  channel out of half a directive. Pinned by
  `the_forward_pair_is_together_or_unresolved_in_both_orders` (both orders,
  asserting the error VALUE) and
  `agent_socket_mount_round_trips_its_forwarding_fields` /
  `agent_socket_mount_refuses_a_non_uuid_in_either_new_field` (the wire).
  DISCRIMINATED: turning the mismatch arm into `Ok(None)` — silently treating
  half a directive as a local mount — reds it (run
  `20260918-231940Z-74466-000000`, 1 failed).
- **P4-33e — `available(Some)` iff the mesh is configured.** Shipped:
  `AgentBroker.mesh_configured`, set at `main.rs` from `mesh_file.is_some()`.
  Differs from the kickoff's sketch in one decided detail: NO
  `cfg!(feature = "mesh")` conjunct. `[mesh]` presence IS mesh-on
  (byzantion/1.3) and a mesh-less build has already refused a mesh config at
  `refuse_mesh_config_if_unbuilt` before this line, so the conjunct is dead
  code, and a condition that can never differ is a second place for the rule
  to live. Pinned by `availability_answers_per_plane_and_never_crosses` (the
  whole 2x2) and `availability_does_not_judge_which_seat`. DISCRIMINATED:
  answering `self.upstream.is_some()` for a forwarding mount reds it (run
  `20260918-232012Z-75443-000000`, 1 failed).

  **Update (2026-12-29, #1172):** `proxd join` now writes a settings file of
  its own, `join.toml`, which stands under `config.toml` and turns the mesh on
  as a `[mesh]` table does.
- **P4-33f — `available(None)` iff the upstream resolves (P4-31).** Shipped:
  byte-unchanged from phase 3, and the 2x2 proves it does not gain a mesh
  fallback: an upstream-less seat refuses a LOCAL create even with a mesh
  configured. Differs from the spec: nothing. Pinned by the same 2x2 plus the
  per-tier rows below. DISCRIMINATED: covered by the run above, whose splice
  crosses the two planes in one direction; the other direction is
  `the_unavailable_refusal_names_the_missing_key_per_case` — see P4-33g.
- **P4-33g — one refusal text per case, in ONE place.** Shipped:
  `agent_unavailable_refusal(forward_target)` in the sandbox crate, which all
  three backends use for BOTH the no-sink and the unavailable-sink arms; the
  local text is byte-identical to phase 3's and the forwarding one names
  `[mesh]` in the house shape ("no [mesh] config, or a mesh-less build") and
  never the target uuid. Settles the kickoff's OPEN QUESTION 1: the reason
  does NOT come back from the sink, because the `no sink at all` arm has no
  sink to ask — a fact the existing AVF gate table already pinned. Differs
  from the kickoff's sketch: that is the deviation. Pinned by
  `the_unavailable_refusal_names_the_missing_key_per_case`, which asserts the
  forwarding text does NOT contain `ssh_agent_socket`. DISCRIMINATED:
  returning the local text for a forwarding mount reds it AND
  `avf_agent_gate_table` (run `20260918-232046Z-76445-000000`, 2 failed).
- **P4-33h — every backend hands the MOUNT's target to the sink and adds no
  logic.** Shipped: each of the three gates reads the directive's three fields
  and passes `forward_target` to `available`; the `open` vs `open_forward`
  SELECTION is `PlannedAgentChannel::open_on`, one site, so no tier can pick
  the wrong door. Differs from the spec: nothing. Pinned by recording sinks
  that keep every `available` argument —
  `avf_agent_gate_table` (extended: an upstream-only seat refuses a forwarding
  mount, a mesh-only seat ADMITS one and refuses a local one, and
  `asked() == [Some(target), None]`), firecracker's
  `create_opens_the_forward_door_with_the_mounts_target` and its extended
  refusal table, and native_linux's
  `agent_create_gate_is_target_aware_on_the_container_tier` +
  `the_control_directory_precondition_precedes_the_sink_for_both_doors`.
  DISCRIMINATED, twice: hard-coding `available(None)` in the AVF gate reds
  `avf_agent_gate_table` (run `20260918-232123Z-77453-000000`, 1 failed); and
  collapsing `open_on` to always call `sink.open` reds
  `open_on_selects_the_door_from_the_mounts_forward_half` (run
  `20260918-232200Z-78481-000000`, 1 failed).
- **P4-33i — a forwarding create is ADMITTED on an upstream-less,
  mesh-configured seat.** Shipped: the consequence of P4-33e/f, and asserted
  positively rather than inferred — the AVF and Firecracker rows both create
  on such a seat, check the 52007 listener/mux is bound, and check the plan or
  the sink carries the mount's own target and tag-29 capability. Differs from
  the spec: nothing. DISCRIMINATED by the two runs under P4-33h (each turns
  the admission into a refusal or the wrong door).
- **P4-33j — HCS still refuses typed.** Shipped: both Windows doors match
  `Mount::AgentSocket { .. }`, so a FORWARDING directive is refused under the
  same text; decision 13 (Windows seats neither dial nor serve) holds without
  a new arm. Differs from the spec: nothing. Pinned by forwarding rows added
  to `translate_windows_mounts_refuses_the_agent_socket_directive_verbatim`
  and `agent_socket_platform_door_refuses_on_windows_only`; the other three
  P3-30e pins are untouched and green. DISCRIMINATED: letting a forwarding
  mount through the TRANSLATOR door reds that pin while the registry
  pre-gate's stays GREEN (run `20260918-232257Z-79846-000000`, 1 failed of 2)
  — which is the informative result: the two Windows doors are independently
  pinned, not one guard counted twice.
- **The S4a forwarding-door stub (not a numbered item).** `open_forward`
  returns a handle whose receiver is dropped, so a sandbox's listener refuses
  every connection (the queue-full posture, already the listener's only
  refusal) and one WARN names why. Chosen over "accept and answer FAILURE"
  because writing agent-protocol bytes is the door's job and a half-door is
  worse than none. Pinned by `the_forward_door_stub_serves_nothing`. Nothing
  reaches it: no seeded recipe names a target, and a raw create needs a tag-29
  capability an operator must mint by hand. S4b replaces it.
- **P4-34a — `recipe_launch` pre-issues EXACTLY tag 28 and tag 29{[the
  target]}.** Shipped: inside the existing `agent_brokering` block, a recipe
  that names a target gets a SECOND `issue` of
  `AgentForward { target_device_uuids: vec![target] }`, session-bound, labelled
  `recipe_launch.<name>.agent_forward`, and the mount's
  `forward_capability_id` is set from it. A recipe with the door but no target
  issues exactly what it did before — the tag-29 mint is conditional on the
  declared target, not on the door. `LaunchOutcome` still does not surface the
  agent ids (the tag-28 precedent, left alone). Differs from the spec:
  nothing. Pinned by
  `a_forwarding_recipe_preissues_exactly_the_presence_and_one_target_forward_capability`,
  which asserts the count moves by exactly TWO **over a measured non-agent
  baseline launch in the same harness** (not an absolute), the grant's exact
  value, owner, binding, label, that the two capability ids are distinct, and a
  re-`check` in BOTH directions — `{TARGET}` passes, `{OTHER}` fails
  `GrantExceeded`. `launch_provisions_pre_issues_and_emits` (`issued == 3` for
  a non-forwarding recipe), `opted_in_launch_preissues_…` and
  `missing_sandbox_backend_fails_fast_without_minting` are untouched and green.
  DISCRIMINATED, twice: widening the pre-issue to two seats reds it at the
  grant-value assertion (run `20260918-234715Z-12780-000000`, 1 failed); never
  installing the id on the mount reds it at the mount lookup (run
  `20260918-234724Z-13085-000000`, 1 failed).
- **P4-34b — the raw create value-checks tag 29 against ITS OWN target, never
  an empty set.** Shipped: after the tag-28 check, the same
  `check_supplied_capability_value` against
  `AgentForward { target_device_uuids: vec![spec_target] }` with summary
  `"sandbox_create_agent_forward"`; the pass is discarded, as tag 28's is.
  A self-target is NOT refused at create — the door refuses it per request
  (P4-43), so the create gate stays a capability question. Differs from the
  spec: nothing. Pinned by
  `agent_forward_create_checks_the_tag_29_capability_against_its_own_target`.
  DISCRIMINATED with the kickoff's PREDICTED splice, and the predicted red:
  replacing `vec![spec_target]` with `vec![]` makes the K1-capability-behind-a-
  K2-spec row return a `SandboxCreate` response instead of
  `permission_denied` — the empty set is the lattice bottom and passes against
  any held forward capability (run `20260918-234656Z-12166-000000`, 1 failed;
  the captured red reads `expected Error(permission_denied), got
  Some(SandboxCreate(...))`).
- **P4-34c — fields 2 and 3 together or a bad request, both orders.**
  Shipped: the mismatched pair is `BadRequest("agent socket forwarding needs
  both a target and its capability")` at the kernel door, above the backend
  floor C2 added. Differs from the spec: nothing. Pinned by two rows of the
  same table (a target with no capability; a capability with no target).
  DISCRIMINATED: turning the mismatch arm into `()` — silently admitting half
  a directive — reds it (run `20260918-234706Z-12482-000000`, 1 failed).
- **P4-34d — a raw caller cannot claim recipe provenance.** Shipped:
  unchanged (`dispatch/sandbox.rs` clears `recipe_content_hash`); the
  forwarding rows re-assert it on the admitted case so a new create path
  cannot quietly regain it. Differs from the spec: nothing. Covered by the
  same table's success row.
- **Deviation on the test's SHAPE, decided:** the kickoff said to extend the
  existing 5-case table
  (`agent_create_requires_its_capability_and_cannot_assert_recipe_provenance`).
  The forwarding rows went into a SIBLING table
  (`agent_forward_create_checks_the_tag_29_capability_against_its_own_target`)
  instead, because that table drives its cases off a bare `index` and the row
  that matters most — a capability minted for K1 behind a spec naming K2 —
  needs three independent inputs (both spec fields plus which capability is
  offered) and cannot be expressed by an index at all. The original table is
  untouched and green.
- **P4-35 — tag 28 then `AgentForward{[its target]}`, per request, one site.**
  Shipped: `AgentBroker::check_request_capabilities`, called by BOTH loops;
  the local loop's diff is that block becoming a call. Tag 29 is checked only
  for a forwarding scope and only after tag 28 passes; the requested value is
  `vec![target]`, never empty. The site returns the refusal ROW and the CLOSE
  REASON together and holds the only `"capability_denied"` literal in the
  door's sources; for a forwarding door it does not read the seat's mode.
  Pinned by
  `a_forward_capability_that_does_not_cover_the_doors_target_refuses_before_any_dial`
  (three rows: minted for another seat · another KIND · another HOLDER — the
  engine's per-call re-validation, observed; zero opens on the seam),
  `revoking_either_capability_refuses_an_existing_connection_and_the_row_names_which`
  (both halves; `forward_capability` set IFF tag 29 refused; the refused sign
  never reached the mesh; the close row joins the open stream's correlation
  id) and the scrape `the_capability_denial_has_exactly_one_producer`.
  DISCRIMINATED with the kickoff's PREDICTED splice and its predicted red:
  `vec![]` as the requested set admits the K1 capability behind the K2 target
  (run `20260919-021607Z-65933-000000`); never checking tag 29 reds both (run
  `20260919-021619Z-66442-000000`, 2 failed); naming the forward capability
  on a presence denial (run `20260919-021625Z-66764-000000`); a second
  literal (run `20260919-021630Z-67090-000000`).
  *Pinned 2026-09-23 (gortyn/4.6, future/0140):* kind, holder, revoking tag 28
  and "before any mesh contact" each spliced; posture-blind was unpinned
  (every pin ran at `off`) — NEW
  `the_capability_site_refuses_at_every_posture` (red
  `20260923-224500Z-39925-000000`). [`results/M4.6-pins.md`
  §P4-35](results/M4.6-pins.md#p4-35).
- **P4-36 — no grant verdict, the seat's mode ignored.** Shipped:
  `PASS_THROUGH = Coverage { keys: &[], advisory: true }`, a `const`, at
  `next()` AND at `IdentitiesPending::answer`; `request_row` is handed the
  constant `EnforcePosture::Off` and `stamp` blanks `posture`, `key_covered`,
  `advisory_denial` on every row. Pinned by
  `a_door_at_on_with_no_grants_forwards_a_sign_and_relays_identities_unfiltered`,
  which FIRST shows the same seat's LOCAL door refusing the same sign
  `key_not_covered` — the contrast measured, not assumed — then the forwarded
  sign served, the client's identities bytes == K's bytes, the three fields
  empty; and by the scrape
  `the_forwarding_door_never_reads_the_seats_grants_or_its_own_agent`
  (`.posture()`, `signing_verdict`, `covered_signing_keys`, `.keys()`,
  `round_trip`, `.upstream`, `UnixStream`, and the mesh crate's name are all
  absent from `forward.rs`). DISCRIMINATED: `advisory: false` (run
  `20260919-021635Z-67364-000000`); not blanking `posture` (run
  `20260919-021641Z-67658-000000`); a `plane.posture()` read in the door (run
  `20260919-021644Z-67885-000000`). Residual, as the kickoff asked: `filter`
  still withholds certificates and rewrites comments under `advisory`, so a
  version-skewed K that listed a certificate would have it stripped here —
  local hygiene, never local coverage.
  *Pinned 2026-09-23 (gortyn/4.6, future/0140):* no verdict, identities
  unfiltered, and the two blanked fields, each its own splice (each field is
  blanked twice, in `request_row` and `stamp`). [`results/M4.6-pins.md`
  §P4-36](results/M4.6-pins.md#p4-36).
- **P4-37 — the crossing set, in order, K's replies, the slot always.**
  Shipped: the door's own `FrameDecoder` captures each raw frame BEFORE the
  driver; what crosses is `[type] ++ payload`; `crossing_reply(&Step)` is the
  predicate (identities → 12, sign → 14, a `Reply` iff `record.bind ==
  Some(Verified)` → 6). Pinned by
  `the_crossing_set_crosses_in_order_as_raw_messages_with_the_slot`
  (identities → `query` → bind → bound sign: three frames byte-equal to the
  client's, `query` answered here, ONE open carrying the slot and a canonical
  correlation id, `request_index` = `[0, –, 1, 2]`),
  `the_client_receives_the_key_holding_seats_answer_to_a_bind` (K REFUSES a
  bind the local driver verified: the client gets FAILURE, the row K's
  reason; a raw create's slot is sent with an empty hash), and the twins
  `the_crossing_predicate_table` (15 rows) +
  `only_the_three_crossing_types_ever_cross` (512 cases). DISCRIMINATED: a
  locally-answered bind (run `20260919-021649Z-68165-000000`, 3 failed); no
  slot (run `20260919-021655Z-68439-000000`, 2 failed); a second length on
  the wire (run `20260919-021700Z-68711-000000`).
  *Pinned 2026-09-23 (gortyn/4.6, future/0140):* "in order" was unpinned for a
  pipelined client (a LIFO drain stayed green) — NEW
  `a_pipelined_crossing_set_crosses_in_the_clients_order` (red
  `20260923-224654Z-45937-000000`). [`results/M4.6-pins.md`
  §P4-37](results/M4.6-pins.md#p4-37).
- **P4-38 — hygiene precedes forwarding; a taint closes the stream.** Pinned
  by
  `hygiene_refusals_put_nothing_on_the_mesh_and_a_taint_closes_an_open_stream`:
  a forbidden type, a malformed tbs, an `is_forwarding` bind and three
  requests behind it leave ZERO frames and ZERO opens; on a connection with a
  stream, the taint ends it with a FIN (`fins = 1, resets = 0`), the tainting
  bind never crossed, and no second stream opens. DISCRIMINATED: leaving the
  stream open (run `20260919-021912Z-74445-000000`, against the landed
  taint rule); letting refused replies cross (run
  `20260919-021712Z-69341-000000`, 3 failed — the table and the proptest too).
  *Pinned 2026-09-23 (gortyn/4.6, future/0140):* one splice per hygiene class
  (the old `021712Z` was one for three); the tainted class is held twice (the
  predicate and the taint's stream close). [`results/M4.6-pins.md`
  §P4-38](results/M4.6-pins.md#p4-38).
- **P4-39 — one connection ↔ one stream, for life.** Pinned by
  `a_lost_stream_fails_the_request_closes_the_connection_and_is_never_re_streamed`
  (three endings: a loss · a violation the client stream saw · a reply of the
  WRONG TYPE, which only the door can see and which it RESETS; a sign
  PIPELINED behind the lost one is the no-second-open probe; then a NEW
  connection is served), `a_stream_that_dies_while_idle_closes_the_local_connection`
  (Q-A: no request row) and
  `teardown_under_a_pending_forward_ends_the_stream_and_records_the_close`
  (the biased stop arm drops a pending forward: FIN, `sandbox_closed`, the
  correlation id, no request row — the local door's documented gap,
  inherited). DISCRIMINATED: re-streaming (run
  `20260919-021717Z-69648-000000`); a violation closed as a loss (run
  `20260919-021727Z-70084-000000`, 2 failed); a door-seen violation not reset
  (run `20260919-021732Z-70356-000000`); a wrong-type reply relayed (run
  `20260919-021736Z-70605-000000`); the idle stream unwatched (run
  `20260919-021937Z-75358-000000` — two earlier attempts at this splice did
  not COMPILE and are `instrument_error`s, not evidence:
  `…021746Z-71048…`, `…021918Z-74716…`).
  *Pinned 2026-09-23 (gortyn/4.6, future/0140):* new connections after a loss
  and a violation, and — strengthened — after an idle loss (a door-wide latch
  stayed green; red `20260923-224904Z-53031-000000`). [`results/M4.6-pins.md`
  §P4-39](results/M4.6-pins.md#p4-39).
- **P4-40 — a refusal is final.** Pinned by
  `a_refusal_is_final_relayed_through_the_gate_and_never_falls_back`: one
  frame per request, the stream and the connection stand through two
  refusals, and this seat's OWN agent — configured in the rig, and recording —
  is never contacted; structurally by the scrape above. DISCRIMINATED: one
  retry on a refusal (run `20260919-021748Z-71108-000000`).
  *Pinned 2026-09-23 (gortyn/4.6, future/0140):* no local fallback (the
  behavioural test and the scrape both red), no reply rewrite, no refusal
  rewrite, no rewrite-and-resend — each its own splice.
  [`results/M4.6-pins.md` §P4-40](results/M4.6-pins.md#p4-40).
- **P4-41 — the relay gate.** Shipped: `relayed_reason(&str) -> &'static
  str`, the exact predicate (`AGENT_REQUEST_REASONS ∪ GRANT_DENIAL_REASONS`,
  else `unregistered_refusal_reason`), returning the LOCAL string so no remote
  byte reaches the chain — or a log line: the gate runs before the WARN.
  Pinned by the door test above (`budget_exhausted` verbatim; a forged
  two-line reason ⇒ the fixed string; the client handed exactly `00 00 00 01
  05` both times) and the twins `the_relay_gate_table` +
  `the_relay_gate_never_records_remote_text`. DISCRIMINATED both ways: a gate
  that relays nothing (run `20260919-021753Z-71383-000000`, 3 failed); a gate
  that matches loosely — trimmed, case-folded (run
  `20260919-021758Z-71675-000000`, 2 failed). Noted: the second disjunct is
  redundant TODAY (all twelve grant reasons are also in the request array);
  it is kept because the PRD states the predicate.
  *Pinned 2026-09-23 (gortyn/4.6, future/0140):* only the FAILURE byte
  (`20260923-225032Z-57002-000000`). [`results/M4.6-pins.md`
  §P4-41](results/M4.6-pins.md#p4-41).
- **P4-42 — a path failure is never `upstream_*`.** Shipped: the pendings are
  resolved through the core's own terminals (`unavailable()`), then the row's
  `outcome`/`reason`/`detail` are overridden by the door's mapping. Pinned by
  `a_failed_open_is_final_and_a_path_failure_is_never_an_upstream_fault`
  (refused-registered · refused-unregistered · unreachable · no seam landed)
  and the lost-stream test. DISCRIMINATED: keeping the core terminal's reason
  (run `20260919-021801Z-71922-000000`, 2 failed). Q-B is pinned by the same
  test — a failed open that leaves the connection up reds it (run
  `20260919-021818Z-72772-000000`) — and the explicit-presence rule by
  stamping an index on unforwarded rows (run `20260919-021828Z-73135-000000`,
  2 failed).
- **P4-43 — a target equal to this seat never dials.** Pinned by
  `a_target_equal_to_this_seat_never_dials` (ZERO opens on the seam,
  `self_dial`, no index, no correlation id, close `mesh_closed`).
  DISCRIMINATED: removing the check (run `20260919-021807Z-72194-000000`).
  S4c's rig owes the supervisor-level zero-`AgentDial` assertion.
  *Pinned 2026-09-23 (gortyn/4.6, future/0140):* the G5 rig leg, run: zero
  opens at a real supervisor (`20260923-225055Z-57899-000000`). The
  supervisor's `AgentDial` resolves the seat's own uuid, so the door is the
  only self-dial guard. [`results/M4.6-pins.md`
  §P4-43](results/M4.6-pins.md#p4-43).
- **P4-44a — registers before first use.** The completion ACKNOWLEDGMENT, not
  the channel enqueue, is the boundary. Pinned by
  `a_fresh_agent_stream_stays_unopened_until_registration_completes`.
  DISCRIMINATED: opening a stream before the ack reds it at `no stream opens
  while registration is merely queued` (run `20260919-015544Z-43941-000000`,
  1 failed).
- **P4-44b — reuses the cached live connection for a new local connection.**
  Pinned by `the_agent_dial_leg_reuses_a_live_cached_conn_without_a_fresh_dial`
  (unreachable peer id, so only the cache can answer; `reused = true`; no
  `AgentOutbound`; the slot crosses on a reused connection too) and, at the
  supervisor, `concurrent_cold_agent_candidates_share_one_registered_connection`
  (two cold candidates coalesce onto ONE registered Arc; the loser closes
  `agent-cache-coalesced` unused). DISCRIMINATED three ways: ignoring the cache
  (run `20260919-015550Z-44163-000000`, red `peer unreachable`); reporting the
  hit `reused = false` (run `20260919-015557Z-44353-000000`); a no-op
  `AgentOutbound` arm reds the supervisor pin (run
  `20260919-015624Z-45130-000000`, 2 failed — with P4-44d's). 1 failed each
  otherwise.
  *Moved 2026-12-22 (release-readiness, owed t13/23):* the reuse is now
  `ssh_agent::reuse`, which has nothing to dial with. So the pin has no
  unreachable peer id any more, and ignoring the cache now fails it at `the
  cached path answers within the bound`. Proved again: runs
  `20261222-105449Z-86255-000000` and `20261222-105514Z-14879-000000`.
- **P4-44c — falls through a stale one ONLY at that stream open.** Over a real
  loopback iroh pair: a dead cached conn is a cache miss in the SAME request,
  the failed Arc rides `AgentOutbound.stale` as exact replacement evidence,
  registration precedes the first stream, `reused = false`, and the leg never
  closes the dying conn (the watcher owns that). "Only" is structural — the
  fall-through lives in `dial`, which an `AgentClientStream` cannot reach.
  Pinned by
  `a_dead_cached_agent_conn_falls_through_to_a_fresh_dial_in_the_same_request`.
  DISCRIMINATED twice: dropping the stale evidence (run
  `20260919-015603Z-44543-000000`); reporting the fall-through as a reuse (run
  `20260919-015610Z-44741-000000`). 1 failed each.
  *Moved and widened 2026-12-22 (release-readiness, owed t13/23):* the
  fall-through now lives in `ssh_agent::reuse`, which sends the request back to
  the loop; the loop's fresh dial carries the failed connection. It is no
  longer only at a failed stream open. These are misses too: nothing heard from
  the peer within 10 s of the exchange's start, before or after the open frame;
  heard, but no stream open at 30 s; and an exchange that fails unheard, or on
  a closed connection. An open frame that had already gone out is then sent
  again on the fresh connection; no agent message has crossed by then. Proved
  again: runs `20261222-105522Z-21360-000000` and
  `20261222-105529Z-27472-000000`.
  *Accepted 2026-12-22 (rr-agent-leg-fallthrough-1):* the operator accepted the
  wider claim. It takes the place of this item's headline: a request falls
  through a cached connection to a fresh dial when (a) the stream open fails, or
  is still not done at 30 s although the connection was heard; (b) nothing at all
  is heard from the peer for 10 s from the exchange's start; or (c) the exchange
  fails while the connection is still unheard, or on a closed connection.
  Otherwise it stays: a connection that was heard, is open and has its stream
  open is waited for, and the peer's own frame is final. A request falls through
  once; a second connection that does not answer ends it.
  `results/M4.3.jsonl` is unchanged: it was true for the code it names.
  Pinned by, in `ssh_agent.rs`:
  (a) `a_dead_cached_agent_conn_falls_through_to_a_fresh_dial_in_the_same_request`
  (runs `20261222-122206Z-51230-000000`, `20261222-122214Z-51419-000000`) and
  `a_heard_cached_agent_conn_that_opens_no_stream_is_given_up_at_thirty_seconds`
  (runs `20261222-122118Z-50181-000000`, `20261222-122126Z-50393-000000`);
  (b) `a_silent_cached_agent_conn_is_given_up_at_ten_seconds` (runs
  `20261222-121836Z-46006-000000`, `20261222-121904Z-46812-000000`);
  (c) `an_ended_cached_agent_stream_is_a_miss_only_on_a_closed_conn` (runs
  `20261222-121848Z-46402-000000`, `20261222-121912Z-47015-000000`), which
  covers the closed connection; the test for an unheard, open one is owed
  (`owed/release-readiness/t13/205`);
  what stays: `a_heard_cached_agent_conn_is_waited_for_and_never_replaced` (run
  `20261222-121840Z-46204-000000`) and
  `a_cached_agent_conns_own_frame_is_final_even_if_it_then_closed` (run
  `20261222-121855Z-46593-000000`). In `supervisor.rs`, once only:
  `a_second_silent_agent_conn_is_the_requests_answer` (run
  `20261222-122047Z-49370-000000`). DISCRIMINATED at
  1ca46ba398d1a0fbf99326d47194a44450d8a8cd, 1 failed each; the unbroken code
  passed 168 of 168 (run `20261222-122229Z-51817-000000`).
- **P4-44d — a revoked peer's fresh connection is torn down at register.**
  Pinned at both halves: the supervisor's
  `an_agent_outbound_conn_from_a_revoked_peer_is_torn_down_at_register`
  (`CLOSE_REVOKED` / `revoked`, the ack answers `None`, no registry entry) and
  the leg's `a_rejected_fresh_agent_registration_never_opens_a_stream`.
  DISCRIMINATED: the no-op `AgentOutbound` arm above reds the first; treating
  a rejected registration as selected reds the second (run
  `20260919-015617Z-44931-000000`, 1 failed).
- **Test-support change, stated:** `supervisor.rs`'s `SeededConn` gained an
  `alpn` field and a `with_alpn` constructor (`new` still means `SSH_ALPN`);
  every ssh pin that uses it is untouched and green.
- **P4-45 — the per-door cap (ruled Q-C), structural.** Pinned by
  `a_saturated_door_leaves_a_second_door_able_to_open` (32 driven + 32 queued
  signing clients on one door ⇒ exactly 32 streams at a fake enforcing the
  64-stream peer bound; a second door still opens) and by `const _: () =
  assert!(AGENT_DRIVEN_LIMIT < AGENT_PEER_STREAM_LIMIT as usize)` in the
  mesh-gated adapter. DISCRIMINATED: un-capping the accept loop (run
  `20260919-021812Z-72471-000000`); the const assertion, inverted, fails the
  BUILD (`error[E0080]: evaluation panicked`) — a compile-time pin has no run
  id.
- **Committed with C5:** `crates/proxenos-daemon/proptest-regressions/agent/forward_tests.txt`
  — three shrunk cases the splices produced (identities on a tainted
  connection; a registered reason; a registered reason plus a vertical tab).
  They re-run first on every run.
- **P4-46 — the G5 baseline, taken by the PRD's method, with a bracket
  PROPOSED.** Shipped: `crates/proxenos-daemon/src/mesh_agent/tests/g5.rs` —
  TWO real `MeshSupervisor`s over loopback iroh in one process, the real
  forwarding door with the real `MeshAgentForwarder` on the dialing seat R,
  the real `KernelAgentHandler` on K, a real OpenSSH `ssh-agent` as K's
  upstream, a separate store and audit chain per seat, and clients as duplex
  streams pushed into the door's `AgentChannelHandle`. Four legs run in the
  DEFAULT gate (~0.4 s each); the measurement is opt-in behind
  `PROXENOS_LIVE_AGENT_G5_BASELINE=1` and FAILS rather than skips once opted
  in. The table, the instrument proofs, the escape table and the proposed
  bracket are `docs/prds/gortyn/results/M4.3-baselines.md`, with three
  transcripts beside it.

  Differs from the spec in four stated ways, each forced by what the build
  measured:

  1. **The leg order.** The kickoff's "identities → session-bind → sign"
     cannot be one grant's worth of sign: phase 3's hygiene refuses a
     non-userauth signature on a BOUND connection
     (`bound_connection_non_userauth`), so a bind followed by an sshsig is
     refused at R before anything crosses. The leg signs an sshsig BEFORE the
     bind and a userauth after it, and K's grant names both kinds plus the
     bind's destination host key. The leg is stronger for it — both sign kinds
     cross.
  2. **The seam is UNCHANGED.** S4b's handoff recommended widening
     `AgentForwarder::open`'s `Ok` to carry `reused` / `path_open` for G5's
     labels. Not done, and not needed: the labels are assigned by CONSTRUCTION
     (`label_for`, pinned in the default gate), reuse is P4-44's pin from S4b,
     and `path_report`'s `last_path` samples the peer's PRESENCE connections
     rather than the agent stream — so it was never a per-sample path source
     to begin with. The rig's slot instead holds a DELEGATING counter in front
     of the production adapter, which makes "one stream for life" and "never
     dialed" observable with no production change and no scraped log line.
  3. **`added − path RTT` is NOT computed**, so the bracket is proposed on
     `p95(added)` with the omission stated. The only available substitute for
     the path term — a round trip K refuses without contacting its upstream —
     is LARGER than `added` itself (1,563 vs 857 µs p50 on thor), because it
     contains both doors and K's verdict; subtracting it would print a
     negative overhead. No instrument on a one-host rig isolates loopback path
     RTT, and on loopback that RTT is a rounding error against the ~0.9 ms of
     non-path cost `added` reports. The path term is 4.6's (P4-56).
  4. **The PRD's `path_report` cross-check has no subject here**, for the same
     reason: the rig parks its keepalive at 600 s and `last_path` is a
     presence-connection sample. A relayed path is instead excluded BY
     CONSTRUCTION — no relay is configured — and `assert_no_relay_configured`
     reads the config the rig actually builds rather than asserting a
     constant.

  **The instrument proof, both halves, run before any number was recorded.**
  (i) A 20 ms delay at the UPSTREAM leaves `added` all but unchanged — the
  control fires on every run (K's served p50 moves to ~22–23 ms, so the delay
  landed) and `added` moves by 0.5–6% of it across six runs on two hosts.
  (ii) A CALIBRATED delay at the forwarder seam moves `added` by what the
  decorator ACTUALLY injected — it reports its own realized injection, so the
  proof compares against a measurement rather than a nominal value — while K's
  own duration stays put.

  **Two tolerance recipes were wrong first, and both are recorded** because
  the failure mode is the point. Comparing against the NOMINAL delay missed by
  4.5 ms on a 20 ms injection (`sleep` overshoots, and more on a busy runtime
  than on the idle one you would calibrate on). The kickoff's own recipe — the
  no-delay run's p95−p50, here 59–224 µs — cannot bound a comparison between
  two rig INSTANCES, which is what both proofs make.

  **The bias is a BOUND, not a coefficient.** A single Linux run leaked 0.5%
  against the Mac's 6% and the results page briefly claimed the bias was
  host-specific. A re-run on a QUIET box refuted it (4%), and the direction was
  then TESTED rather than assumed: four interleaved idle/load pairs on one
  odin, one build, one session, LOAD = 8 busy-loop shells on 32 cores. Every
  loaded reading (389–429 µs) sits below every idle one (547–1,235 µs), 4/4
  pairs, no overlap, loaded ±5% against a 2.3× idle spread. That is wake-up
  latency: an idle CPU parks in deeper C-states and wakes slower. What every
  run agrees on is the bound — never above 6%, against the ~100% a run that
  paired a dialed row with the wrong served row would show, which is the
  twenty-fold gap proof (i) asserts.

  Pinned by `g5_a_sandbox_sign_crosses_both_seats`,
  `g5_both_seats_write_joinable_rows_for_the_same_request`,
  `g5_a_second_connection_opens_its_own_stream_and_signs`,
  `g5_a_self_targeted_door_never_dials` and
  `g5_labels_separate_warm_from_stream_opens_and_dials`.
  DISCRIMINATED: `label_for` folding a stream-opening sign into the WARM
  population (`index > 0` → `index >= 0`) reds the label pin at
  `label_for(0, 0)` — `left: "accepted", right: "cold"` — panoptest
  `discriminate` run `20260919-050555Z-56229-000000`. The rule is a pure
  function pinned in the DEFAULT gate precisely because the baseline that
  consumes it is opt-in.

  **An ordering fact the rig surfaced, worth keeping:** the capability site
  runs BEFORE the self-target check, so a self-dial carrying a tag-29
  capability that does not cover the target refuses `capability_denied`, not
  `self_dial`. Both refuse without dialing, so P4-43 holds either way, but
  isolating the rule needs a capability that genuinely names the local seat —
  which the rig seeds for that leg alone.
- **P4-47a — the CLI's target flag.** Shipped: `recipe register
  --agent-forward <DEVICE_UUID>` (`cli.rs:639`), `requires =
  "agent_brokering"`, threaded through `recipe_dispatch` → `recipe_register`
  → `recipe.agent_forward_target` and projected as
  `"agent_forward_target"`. Differs from the spec: nothing. Pinned by
  `parses_recipe_register_with_an_agent_forward_target` (three legs: the
  paired parse, absent ⇒ `None`, and unpaired ⇒ refused).
  DISCRIMINATED: removing `requires = "agent_brokering"` parses
  `--agent-forward <uuid>` cleanly with `agent_brokering: false`, reddening
  the pairing leg (run `20260919-040842Z-45716-000000`).
  **The kickoff's clap `requires` was the right mechanism** — the doubt worth
  recording is that it is NOT obviously so: `agent_brokering` is a bool with
  `default_value_t = false`, and clap's presence check is satisfied by a
  default on several arg shapes. It fires here; the test is what proves it,
  and it asserts `ErrorKind::MissingRequiredArgument` rather than `is_err()`
  so that a typo in its own argv cannot satisfy it.
  **A second, independent gate already existed:** S4a put the same pairing
  rule (and the canonical-uuid check) in `HarnessRecipe::validate()`
  (`types.rs:272-283`). The CLI one is the earlier of the two and the only
  one that refuses before a round trip to the daemon.
- **P4-47b — the printed descriptor.** Shipped: the projection reads the
  PROTO, where absent is the empty string, so it goes through the house
  `opt_string` and an unset target prints `null`. Differs from the spec: this
  was a DEFECT found by writing the e2e assertion, not a planned change — the
  first version printed `""` for every recipe that forwards nowhere. Pinned by
  the `recipes_cli_e2e` leg: a brokering recipe with no target projects
  `Null`, a registered target survives register AND a separate `recipe get`.
  DISCRIMINATED: projecting `r.agent_forward_target` raw reds the control at
  `left: String("") / right: Null` (run `20260919-041112Z-51120-000000`).
  **Instrument note:** the CLI e2e shells out to a PREBUILT
  `proxenos-test-client` beside `proxd`, so `cargo nextest run -p
  proxenos-daemon` alone tests whatever binary was last built — this leg
  first passed against a stale one. The workspace gate builds every bin
  first, which is why the suite is honest there and only there.
- **P4-47c — the app's editor surface.** Shipped: `RecipesPane.svelte` gains a
  target input rendered only while the brokering checkbox is on, with the
  plain-language hint `.claude/rules/app-frontend.md` asks for; Svelte 5 runes
  only, no new binding (`RecipeView` already carried the field, so the ts-rs
  drift check stays clean). Two behaviours the field forced, each a refusal
  the operator would otherwise meet at SAVE time with no visible cause:
  unchecking brokering clears the target (the domain refuses a target without
  it), and an emptied box becomes `None`, not `Some("")`.
  Differs from the kickoff: it said "a text input" and nothing about either
  rule; both are additions, not deviations from a normative item.
- **P4-47d — the round trip the editor must not break.** Shipped: unchanged
  from S4a apart from its name —
  `recipe_editor_preserves_a_forwarding_target_it_does_not_touch` (was
  `…it_cannot_yet_edit`, stale the moment C6 gave it an input).
  DISCRIMINATED: `view_to_recipe` returning `agent_forward_target: None` reds
  it at `left: None / right: Some("6f2a1c3e-…")` — a save discarding a target
  the operator never touched (run `20260919-041035Z-49781-000000`).
  **Stated limit:** the red is the FIELD assertion. The test's
  `content_hash` line guards drift in fields the view does not carry, which
  no single-field splice can exercise; it would have fired here too, one line
  later. It is recorded as a cheap guard, NOT as discriminated.
- **P4-47e — clearing on purpose.** Shipped:
  `clearing_the_forwarding_target_reaches_the_domain_as_absent` (both `""`
  and `"   "`), asserting the domain sees `None`, that the result still
  `validate()`s, and that the hash MOVES — a real edit, unlike P4-47d's.
  DISCRIMINATED: the pre-fix straight clone reds it (run
  `20260919-040949Z-48249-000000`), and more sharply than predicted: the
  failure is not the `None` assertion but `view_to_recipe` itself returning
  `AppError { code: "bad_request", message: "… agent_forward_target is not a
  canonical device uuid" }`, which IS the operator-facing bug — empty the box,
  press save, get a complaint about a malformed uuid you just deleted.

**Tooling added (flagged for the operator, not part of a normative item):**
`panoptest.toml` gains `discriminate-package` (`-p {package} --features
{features} -E {filter}`, `expect = fail`). The plain `discriminate` suite is a
`--workspace` run, which cannot see `proxenos-app`'s tests at all — every GUI
module is behind `desktop` — so an app splice selects zero tests and
instrument-errors: honest, but no proof. The precedent is
`mutants-file-features`, registered for `proxenos-mesh`'s identical shape.

*The light review (2026-09-19, one pass over what 4.3 adds — the door, the
seam, the create gates; Opus 5 per CLAUDE.md). Three items, none folded as a
defect, each dispositioned here:*

- **`request_index` is assigned before the send** — the reviewer read
  `Crossing`'s "present iff the message was actually SENT" and flagged the
  contradiction. Investigated and NOT changed: a stream that dies has almost
  always carried the message already, which
  `a_lost_or_violating_stream_fails_the_request_and_closes_the_connection`
  pins at `Some(1)`, and withholding the index there would lose a real join
  candidate to guard against the rarer failed-write case the seam cannot
  distinguish. The comment now says what the code does, with the residual
  stated: in that rarer case a dialed row carries an index the key-holding
  seat never counted — metadata, never authority, and decision 8 already makes
  the join candidate-based rather than unique.
- **The relay gate admits reasons only the DIALING seat can author** —
  `capability_denied` (single-sited by invariant), `peer_unreachable` and
  `stream_lost` are all registered, so a buggy or hostile key-holding seat can
  choose a string that reads on this seat's chain as this seat's own verdict.
  REAL, and deliberately NOT changed here: P4-41 specifies what shipped ("in
  the seat's OWN registered set"), `the_relay_gate_table` pins it, and 4.4's
  host door runs the same gate — narrowing it is a change to a normative rule
  and to what `.claude/rules/mesh.md` claims, which is the operator's to make.
  Recorded at `relayed_reason` where the next reader meets it.
  **RULED 2026-09-19 (gortyn/4.4 planning): narrowed, to 36.** Every string the
  dialing door itself authors is refused from a remote, `self_dial` included;
  no proto field. P4-41, decision 8 and `.claude/rules/mesh.md` carry the dated
  amendment; the close text is in the 4.4 block. This 4.3 line stays as the
  as-built record of what shipped at 4.3.
- **The per-door stream cap is not a per-SEAT cap** — P4-45 holds exactly as
  written, but each sandbox gets its own door, so three forwarding sandboxes
  can present 96 streams to a 64-stream per-peer bound and refuse each other
  `peer_stream_limit`. Recorded as `docs/future/0122`, with why the obvious fix
  is unsound (deriving the key holder's limit from the peer's sandbox count
  lets the peer size its own quota) and a measurable revisit trigger.

*One fix DID come out of it, for the gap the third item exposed rather than
for the finding: a remote refusal at stream OPEN now WARNs at the dialing
seat. That refusal is terminal and the sandbox sees only a FAILURE byte, so
the only local trace was an audit row — the key-holding seat's WARN is on
another machine. Per-request refusals stay unlogged there, being ordinary.*

*Close texts (2026-09-19, gortyn/4.3a — the evidence-record schema. No
evidence record: by the rule this milestone wrote, its claims are the
validator's own verdict, which CI's `docs-tracker` job expresses on every
push. Ids are `4.3a-C<n>`, the kickoff's, and deliberately NOT the `P4-` shape
— nothing indexes this block.)*

- **4.3a-C1 — the records converted, from their RAW text.** Shipped:
  `tools/evidence/evidence.mjs build`, the 4.3 producer generalized
  (`--record`, `--rev`, `--base`) and reading the PRD ONLY through
  `git show <rev>:`. `M4.1` (rev `7c961290`) and `M4.2` (rev `96526595`) are
  re-emitted in the referenced schema, 22,162 → 15,799 and 48,483 → 18,992
  bytes, each rev the record's own accepted head; `M4.3` re-emitted through
  the same path is BYTE-IDENTICAL (`cmp`), as is each converted record
  re-emitted from itself. Differs from the kickoff, four ways. (i) `M4.1` was
  never a copy: 0 of 10 `actual` are the close text as of its rev (they are
  hand condensations, 24–61 % of its length) and 0 of 10 `expected` are the close-text
  headline (they paraphrase the NORMATIVE item), so conversion rewrites all
  ten `expected`; a token check of every identifier and number in the ten
  `actual` found none absent from the close text or from `derivation`, so no
  fact is lost, and the pre-conversion record is named in
  `criteria_source.note`. `M4.2` is 22 of 22 verbatim at its rev. (ii) The 4.2
  block has NO `*Close texts (` opener at `96526595` — its close texts had
  replaced the normative items in place, and the opener arrived with 4.3 — so
  the anchor is a per-record literal valid at that record's rev, held in
  `results/evidence-registry.json`, and a block ends at the next `## `, the
  next opener, or the next `**N.M — ` group heading (the producer's "next
  `## `" hands 4.1 every later milestone's items at any later rev). (iii) Ids
  are not all `P4-`: `SR-1`. (iv) The first conversion REWROTE HISTORY and
  reported success: `JSON.parse` → `JSON.stringify` turned `M4.1`'s measured
  `75.0` into `75` and every `\u2014` into the character, and the `jq`
  comparison meant to prove the historical fields untouched normalizes both,
  so it said "identical". `build` now re-emits author-sourced members from
  raw text (tokens keep their bytes; only inter-token whitespace goes).
  Proved with an instrument that does not share the tool's code: a Python
  `raw_decode` tokenizer finds all eight preserved members token-identical in
  both records, `75.0` and the 23 escapes per file included. The kickoff's
  trap did not spring: no close text of 4.1–4.3 differs between its record's
  rev and this head.
- **4.3a-C2 — the validator.** Shipped: `evidence.mjs validate` — every
  `M4.*.jsonl` must be registered, and each record is re-derived from the PRD
  at its own rev: a missing, extra or reordered item, a changed headline, a
  changed line, `criteria_count` ≠ the array, an `actual` key (the copied form
  cannot creep back), a rev that is absent, unknown, ambiguous or not an
  ancestor of HEAD, a splice-id list that disagrees; a shallow clone is exit
  2, never a pass. Each cited line is ALSO read straight from the file at rev,
  without the block parser, so a defect `build` and `validate` share cannot
  pass both. `resolve <record> <id>` prints the close text a criterion points
  at, which a reader needs now that `actual` is gone. Differs from the
  kickoff: not `tools/gortyn-evidence/validate-m4x-evidence.mjs` and NOT a
  panoptest suite — the operator's ruling at the plan: panoptest stays a
  generic runner and this is process tooling, so it is its own in-repo tool on
  the `tools/tracker` model (one zero-dep file, a README carrying the
  normative grammar, a data registry so the next track adds a file rather
  than a fifteenth `tools/*-mNN/`). DISCRIMINATED twice. Hermetically:
  `--self-test` builds two records in a throwaway repo whose working tree has
  MOVED PAST their rev, then refuses 26 mutations — each check above, a
  non-ancestor rev on an orphan branch, and the build-side refusals
  (unbalanced backticks, an item the pattern loses, a moved block, a stub with
  no verdict). On real data: against the UNCONVERTED records `validate` exits
  1 with 42 failures — 15 on `M4.1`, 27 on `M4.2`, none on `M4.3`.
- **4.3a-C3 — the rule, written down and narrowed by the corpus.** Shipped:
  `docs/plan-template.md` §Evidence, a sixth required block declared like
  Disclosure (item → clause, or an explicit "none"), its checklist line, and
  the CLAUDE.md block list. Differs from the kickoff's draft in two clauses,
  because the draft failed the kickoff's own test. Clause 3 ("rests on a tree
  pin") is universal read literally — every v1.0 close cites a sha — so it is
  now "its close cites proofs CI does not re-run", and a close citing only
  CI's verdict needs none. Clause 2 is numbers a decision is DERIVED from, not
  numbers checked against an existing bound (foundation/phase-4's 440 ms
  against a 3 s deadline is an assertion). And the kickoff's history was wrong
  in one direction: byzantion's records begin at 1.1, under
  `spikes/iroh-mesh/results/` — 8.5 is where the directory moved — while v1.0
  DID record its clause-1 claims, as as-built prose (v1.0/phase-12's "recorded
  run" on Mjolnir), so the rule now says it governs whether a claim is
  recorded, not the format. Checked against the corpus: every byzantion and
  gortyn record maps to at least one clause (`M4.2` by clause 3 alone — its
  splices, the no-mesh lane, the Windows cross-check);
  `spikes/ssh-session-bind-survey` maps to none, correctly — it is a corpus;
  v1.0 owes nothing new.
- **4.3a-C4 — where it runs: CI and the pre-push hook, not `gate.sh`.**
  Shipped: two steps in CI's `docs-tracker` job (the self-test, then
  `validate`) with `fetch-depth: 0` on that job alone, and a third path-scoped
  pre-push lane, `evidence`, on the `win` contract (no `node` ⇒ a loud SKIP;
  red ⇒ blocked). Differs from the kickoff, whose model was wrong: tracker
  lint is NOT in `gate.sh`'s full tier, it is that CI job. `gate.sh` has no
  `node` prerequisite and its one CI run (the nightly) is a shallow clone,
  where no rev resolves — a check that must be able to SKIP is weaker than one
  that cannot. The break with the m2x/m3x convention is deliberate: those
  compare a record to static committed transcripts, so author-side suffices;
  this one reads git history and guards records that do not exist yet, which
  only bites if it runs unprompted on every push to the feature PR. Because
  every check resolves at the record's own rev, editing this PRD can never
  turn it red; editing a record, landing one, or rewriting history can — so
  **the feature PR merges with a merge commit**: a squash or a rebase orphans
  every rev, and this check is what would say so on `main`.

*Close texts (2026-09-20, gortyn/4.4 — the host door, its arm step,
`enable --identity-agent`, the client docs. Built across four sessions into the
feature branch: [#346](https://github.com/proxenos-systems/proxenos/pull/346)
(S5a, the relay-gate ruling and the plumbing),
[#347](https://github.com/proxenos-systems/proxenos/pull/347) (S5b, the
authority, the socket, the rig leg), and ONE sub-PR for S5d (the door moves
beside the IPC socket) and S5c (the clients and this close). Evidence
`results/M4.4.jsonl` is collected only on an ACCEPTED tree — the sub-PR merged,
the feature PR's lanes green on that head — and is NOT part of this commit.
The door-location measurements (M1, M5) and the OpenSSH probes are clause 1 /
clause 2 observations and live in
[`results/M4.4-door-location.md`](results/M4.4-door-location.md) and
[`results/M4.4-probes.md`](results/M4.4-probes.md). Two narrow adversarial
lenses ran over this sub-PR's own commits and every finding is fixed or written
up (`cec37963`, `c118b52d`) — the second found a HIGH in `enable`. Splice run ids
are panoptest `discriminate` ids (`root` passed); every one is `kind: met` —
the selected test FAILED under the splice — unless it says VIOLATED.)*

*Note (2026-12-27, ADR 0039): the code of the Linux container is gone, and
`live_host_door_is_unreachable_from_a_state_dir_bind` with it. That the door
lies outside the state directory stays pinned by `host_door_e2e`, and
`live_fc_a_host_socket_in_a_shared_folder_answers_no_guest` shows that a
micro-VM reaches no host socket through a shared folder. The recorded runs
stand.*

- **P4-41 — a remote reason is recorded only if it is registered AND is not
  one this door itself authors (as amended 2026-09-19).** Shipped at S5a
  (`f7faf7ff`): `relayed_reason` filters on `DOOR_AUTHORED_REASONS`, the ONE
  list, declared beside the gate — so the accepted set is the broker crate's
  34 plus the 2 only the key-holding seat's serve loop authors = **36**, and
  the five a remote may no longer write into this seat's chain
  (`capability_denied`, `peer_unreachable`, `stream_lost`, `self_dial`,
  `unregistered_refusal_reason`) record as `unregistered_refusal_reason`.
  Deviation: the kickoff's scrape ("registered strings appearing as literals in
  the door's sources") yields SIX — `tainted` is a CONSUMER, read and never
  written — and would have narrowed to 35; the excluded five are therefore
  DECLARED and proved by a scrape carrying a justification register
  (`the_relay_gate_excludes_exactly_the_reasons_this_door_authors`,
  `the_two_key_holding_reasons_are_authored_by_the_serving_seat`,
  `the_relay_gate_table`, `the_relay_gate_never_records_remote_text`):
  `20260919-231831Z-69483-000000` `self_dial` stays accepted,
  `20260919-231858Z-69965-000000` the un-narrowed gate,
  `20260919-231917Z-70430-000000` an unauthored sixth in the const,
  `20260919-231936Z-70866-000000` the const drops `stream_lost` (invisible to
  the proptest, which derives from the const — the literal table catches it),
  `20260919-232007Z-71499-000000` a K-side reason gains a door producer.
  Residual, unchanged by this and recorded: 21 strings are honestly authorable
  by BOTH seats, told apart by `request_index` except at the open-time site.
  The 4.3 block's P4-41 line stays as the as-built record of what shipped then.
- **P4-48 — the key declares the socket; unset means none, and a leftover is
  unlinked.** Shipped across three sessions. *The key* (S5a, `d91f20b2`):
  `ssh_agent_forward_seat` resolves flag/env ▸ file with its source carried
  beside it (`ForwardSeat`), and `refuse_forward_seat_if_unsatisfiable` refuses
  startup BEFORE the store opens — Windows first and never blaming `[mesh]`,
  then a non-canonical uuid (refused, never rewritten), then no `[mesh]`
  (`forward_seat_refuses_startup_when_unsatisfiable`:
  `20260920-004659Z-19481-000000` the mesh check before the uuid,
  `20260920-004708Z-19670-000000` canonicalize-not-refuse,
  `20260920-004718Z-20188-000000` an empty explicit value falls through).
  *The local seat* (S5b, `c4f0841c`): `refuse_forward_seat_if_local` runs
  after `MeshSupervisor::start` and before the bind
  (`20260920-061151Z-13248-000000` the refusal a no-op,
  `20260920-061158Z-13471-000000` an unresolvable seat refusing,
  `20260920-061203Z-13677-000000` `main.rs` binds before checking). Deviation,
  corrected at S5d C3: the claim that "bound before checked does not compile"
  was FALSE — the order is pinned by the scrape
  `the_local_seat_check_precedes_the_bind_in_main`, whose third anchor matched
  a COMMENT until `MeshSupervisor::start(` (`20260920-092522Z-15841-000000`,
  the door block moved above the supervisor — green before the fix). *The
  path* (S5d, `b68b9a37`), AMENDED: "the specified path" is the IPC socket's
  sibling, `<runtime dir>/proxenos-<uid>-agent.sock`, from the ONE derivation
  `proxenos_ipc::agent_door_socket_path` over the path the listener ACTUALLY
  bound (`the_door_path_is_the_ipc_sockets_sibling_table` + its proptest twin:
  `20260920-091254Z-91836-000000` the OLD shape, both red;
  `20260920-091154Z-90530-000000` a trailing `/` escaping the directory, both
  red). The plan's pin "never under the state dir, for any pair" is false as
  stated as a derivation theorem: the honest theorem is the biconditional —
  the door is under a directory iff the IPC socket is. The independent review's
  Q2 adds the separate startup guard: while the door is configured, a runtime
  directory lexically at or under state refuses before the store opens. Rigs
  that put IPC in state leave the door unset. Pin:
  `a_configured_door_refuses_runtime_at_or_under_state_table`; a hand splice
  making the guard always return `Ok` failed on the equality row (nextest
  `813fdcf1-8a3e-42d9-a111-d1f3933e3865`), then was restored. Relative paths and
  dot components are normalized without resolving symlinks, retaining N12's
  alias residual. *Amended 2026-12-26:* this still holds for the guard; N12
  now tests a bind's resolved path too. A path over `sun_path` refuses
  before the store opens, naming `XDG_RUNTIME_DIR`
  (`20260920-004712Z-19838-000000` off-by-one,
  `20260920-004715Z-20018-000000` the wrong platform's limit; the limit is
  BOUND at, not trusted). *The leftover*: unset ⇒ `clear_leftover_door_socket`
  removes only a SOCKET, judged by `symlink_metadata`
  (`20260920-004733Z-20446-000000` **VIOLATED** — a dangling link proved
  nothing — then `20260920-004807Z-20826-000000` met with a link to a LIVE
  socket), and since S5d it runs AFTER the IPC bind, named from the listener's
  path (`the_door_is_named_from_the_bound_listener_in_main`:
  `20260920-091016Z-88137-000000` the clear moved before the bind,
  `20260920-091131Z-89893-000000` the bind re-derived from the environment —
  each left all 357 daemon+ipc tests green before that pin existed). Residual:
  that bind proves ownership of the directory's name, not a predecessor's
  death, and a second same-uid daemon sharing the runtime directory with its
  key unset unlinks a live neighbour's door (`docs/future/0020`). **M1 — the
  warrant for the move, MEASURED:** the container-tier leg
  `sandbox_live_e2e::host_door::live_host_door_is_unreachable_from_a_state_dir_bind`
  was written FIRST and went RED on odin at the S5b location
  (2026-09-20T08:40Z): from inside the sandbox, through a READ-ONLY state-dir
  bind, `SOCK answered /host/state/ssh/agent.sock`, beside the test's own
  decoy. GREEN with the move (08:45Z, and 09:27Z at `6aaeddb0`): the door
  found host-side beside the IPC socket and answering a same-uid host peer;
  from inside, the decoy alone. The red is the load-bearing observation. No
  old-path cleanup is carried: nothing was fielded on any seat.
  *Pinned 2026-09-23 (gortyn/4.6, future/0140):* the startup WARN, asserted
  nowhere before — NEW
  `a_configured_host_door_warns_at_startup_naming_its_seat_and_path` on a
  proxd whose output is captured (reds on the seat, the path and the level:
  `20260923-231833Z-7373-000000`, `20260923-231846Z-7736-000000`,
  `20260923-231856Z-8037-000000`); the Windows refusal's arm, and its call
  site's platform by a `main.rs` scrape. [`results/M4.6-pins.md`
  §P4-48](results/M4.6-pins.md#p4-48).
- **P4-49 — the owner-armed pair.** One line per sub-obligation. *The
  session-less check* (S5a, `12e15ab9`): `CheckContext.calling_session` is
  `Option<SessionId>`; `check_binding` compares over the whole `Option`, so a
  session-bound capability answers `binding_mismatch`, and only a session-less
  denial of an EXISTING capability names its owner — every sessioned caller's
  rows are byte-identical (`a_sessioned_check_writes_the_rows_it_always_wrote`,
  written and greened BEFORE the change):
  `20260919-234130Z-91182-000000` `emit_denied` always names the owner,
  `20260919-234215Z-92144-000000` the `if let` shape that lets `None` pass,
  `20260919-234227Z-92578-000000` a nil-uuid render,
  `20260919-234239Z-92995-000000` the checked row drops its session,
  `20260919-234251Z-93397-000000` a task free-pass. 45 mechanical wraps, not
  the plan's ~47, and the "8 production sites" were 7 test sites. *The
  selector and the one driver* (S5b, `f4433143`): per REQUEST the door lists
  the owner's live User-bound rows (`list_live_user_bound`, index-matched,
  kind-filtered BEFORE decode), picks the oldest qualifying half of each kind
  with a pure fn asking the ENGINE's own lattice for exactly `{the seat}`, and
  then both halves go through `engine.check` with no calling session; the
  crossing loop is ONE driver generalized over its asker, and
  gortyn/phase-3's `agent/tests.rs` diff is EMPTY (P4-31). With one qualifying
  pair, revoking EITHER half refuses the next request on an already-open connection
  (`revoking_either_half_refuses_the_next_request_on_an_open_connection`), a
  second deliberate pair keeps the door open, another user's pair, a
  session-bound pair and a pair for another seat never arm it, and an unarmed
  door fabricates no `capability.denied` row:
  `20260920-022559Z-52294-000000` the owner bind,
  `20260920-023633Z-54042-000000` the User-bound filter,
  `20260920-024607Z-55508-000000` the coverage filter,
  `20260920-024624Z-55968-000000` the lattice bottom,
  `20260920-024639Z-56406-000000` expiry ignored,
  `20260920-024656Z-56856-000000` expiry after the pick,
  `20260920-024804Z-57802-000000` **VIOLATED and KEPT as a finding** —
  coverage is closed TWICE (selector, then engine), so a single-layer splice
  at the site reds nothing at the door; `20260920-024823Z-58271-000000` both
  layers, `20260920-025025Z-60664-000000` the engine never judges,
  `20260920-025048Z-61120-000000` **VIOLATED** →
  `20260920-025309Z-62818-000000` (the scrape only counted),
  `20260920-025132Z-62026-000000` **VIOLATED** →
  `20260920-025335Z-63300-000000` (the proptest's ties were too rare). The
  review's two query gaps are closed at the STORE, because the door's selector
  repeats the question: `20260920-093439Z-31520-000000` the `bound_to_task`
  conjunct (`d8e0d8b9`), and F-H's kind-filter-before-decode
  (`f0332fc5`, hand-run). *No daemon code path mints*: the engine requires an
  issuing session, and `no_daemon_code_path_mints_a_capability` scrapes every
  production source of the daemon crate for the three minting calls
  (`20260920-101427Z-19601-000000`). *The arm
  step* (S5c C7, `6d12118c`): `proxenos-test-client cap arm-agent-forward
  <seat>`, 4.4's OWN verb (amended: the PRD cited "P4-47's verb"; P4-47 defines
  a flag). A canonical uuid at the clap `value_parser`; tag 29 issued first,
  then tag 28; User-bound, label `ssh-agent-forward:<seat>`, no expiry; the
  guard is PER HALF, read as decision 14's A→B→A story requires — tag 28
  carries no seat, so it issues whichever qualifying half is MISSING, refuses
  when BOTH are live (naming every qualifying id and its revoke line), never
  reuses a half carrying an expiry, and selects halves by CONTENT:
  `20260920-093705Z-36718-000000` `SshDial` for tag 29,
  `20260920-093726Z-37599-000000` `CapabilityIssue` for tag 28,
  `20260920-093737Z-38122-000000` selected by label,
  `20260920-093748Z-38640-000000` expiry ignored; three e2e splices (the
  both-live refusal, the issue order, always-issue) are the builder's hand-run
  reds. The independent review corrected the refusal's disarm advice: manual
  or concurrent issuance can leave multiple qualifying rows, so it lists all
  of them and requires removing every member of one family. Pin:
  `an_already_armed_refusal_lists_every_qualifying_half`; a hand splice keeping
  only one displayed row per family with `take(1)` failed on the missing id
  (nextest `023c9765-f660-4a21-8f1c-4dfce9654328`), then was restored and the
  real CLI rebuilt. Live halves are found through ONE new accepted value of the
  free-form `scope` string, `"user:live"` — unrevoked and User-bound, expired rows
  INCLUDED — not a proto field, so an older daemon answers the typed
  `bad_request` (`20260920-093759Z-39145-000000`). The lockstep with the
  daemon's printed command is a test that reads `host_door.rs`. Amended: the
  prose's "the shape `Requestor::Kernel { … }` renders to" is dropped — nothing
  in the tree renders a `Requestor` into actor columns; the row shape IS the
  record.
  *Pinned 2026-09-23 (gortyn/4.6, future/0140):* one line per sub-obligation.
  (a)(b) Revoking EITHER half refuses the next request on an open connection
  (`20260923-224639Z-44991-000000`, `20260923-224706Z-46706-000000`). (c)
  Armed survives a restart, (d) a revoked half stays refused across one, and
  (e) until the owner re-arms — no test crossed a restart before: NEW
  `an_armed_host_door_survives_a_restart_and_a_revoked_half_stays_refused_until_re_armed`
  (`20260923-225212Z-60175-000000`, `20260923-225243Z-61571-000000`,
  `20260923-225305Z-62146-000000`). (f) The arm step refuses while a live pair
  exists — hand-run before (`20260923-225326Z-63037-000000`). (g) A second
  live pair keeps the door open (`20260923-225026Z-56543-000000`), and (h)
  serves an OPEN connection after the first is revoked — a door that latched
  its first pair stayed green — NEW
  `a_second_pair_serves_an_open_connection_after_the_first_is_revoked_until_it_too_is`
  (`20260923-225401Z-64740-000000`). [`results/M4.6-pins.md`
  §P4-49](results/M4.6-pins.md#p4-49).
- **P4-50 — host-door rows name the owner, are `dialed`, and the open frame
  carries no slot.** Shipped at S5b (`f4433143`, `866b7ea3`): every row this
  seat writes for the host door carries the owner user with no session, no
  task and an EMPTY `sandbox_id` (never a nil uuid), `direction = dialed` and
  the target's uuid; the open frame's attestation slot is ABSENT
  (`the_owner_armed_pair_serves_and_its_rows_name_the_owner_with_no_sandbox`,
  `the_host_doors_check_rows_name_the_owner_and_no_session`), and on the
  two-seat rig — two real supervisors over loopback iroh, a real `ssh-agent` —
  K's served row has an EMPTY `peer_attested_sandbox_id`
  (`g5_a_host_door_sign_crosses_both_seats_and_attests_nothing`):
  `20260920-024921Z-59618-000000` a slot is sent,
  `20260920-024841Z-58715-000000` rows name nobody,
  `20260920-024902Z-59173-000000` a nil sandbox uuid,
  `20260920-025003Z-60194-000000` `door_closed` collapses,
  `20260920-025111Z-61568-000000` the operation summary; on the rig
  `20260920-062452Z-20223-000000`, `20260920-062502Z-20466-000000`,
  `20260920-062510Z-20691-000000`, `20260920-062516Z-20902-000000`. Deviation:
  the rig leg self-skips on a host whose `ssh-keygen` cannot write. Fixed at
  this close (`b91ffc22`): a connection that closed WITHOUT a request wrote a
  close row naming nobody — the owner is now read at entry and never erased
  (`20260920-100659Z-4311-000000`). What decision 9's "absent slot ⇒
  host-side" rests on is P4-48's M1: before the door moved, a sandbox produced
  exactly this row.
  *Pinned 2026-09-23 (gortyn/4.6, future/0140):* the request rows (three pins
  red on one splice) and — strengthened — the CLOSE row
  (`20260923-225235Z-61210-000000`). [`results/M4.6-pins.md`
  §P4-50](results/M4.6-pins.md#p4-50).
- **P4-51 — the socket's hygiene.** Shipped at S5b (`c4f0841c`), AMENDED at S5d
  (`b68b9a37`, `6aaeddb0`), one line per sub-obligation. *The parent*: the
  runtime directory, VERIFIED (a real directory, this uid's, `mode & 0o077 ==
  0`) and never created or chmodded; absent, symlinked, foreign,
  non-directory or wide ⇒ the DAEMON refuses startup naming `XDG_RUNTIME_DIR`
  and the directory is left byte-unchanged
  (`a_wide_parent_refuses_and_is_left_byte_unchanged`, mode asserted AFTER the
  refusal: `20260920-091342Z-92930-000000` a chmod on the way to refusing;
  `an_absent_parent_refuses_and_is_not_created`;
  `the_door_module_never_creates_or_chmods_a_directory`; S5b's
  `20260920-060254Z-9022-000000` the symlink arm and
  `20260920-060300Z-9256-000000` **VIOLATED** → `20260920-060437Z-11011-000000`
  the owner arm stand). Deviation: S5b created the parent at 0700 and TIGHTENED
  a wide one; both are gone — under the `/tmp` fallback a root daemon passes
  the owner check and would have chmodded `/tmp`. *Never connectable at a
  wider mode*: rests on that verified-private parent, not on the socket's own
  mode (bind-then-chmod; `20260920-060332Z-10341-000000` the chmod,
  `20260920-060326Z-10123-000000` the classification). *The path is
  classified BEFORE the bind*, because `bind(2)` FOLLOWS a symlink
  (`20260920-060319Z-9904-000000`) — on XNU; Linux refuses with
  `EADDRINUSE` instead (a 2026-09-23 note from the gortyn/4.6 review, F-34). *Every accept checks the peer's uid*, and
  an unreadable credential is not a pass (`20260920-060501Z-11906-000000`,
  `20260920-060512Z-12132-000000`, `20260920-060523Z-12342-000000` root
  admitted); since S5d C3 EVERY refusal is WARNed with its uid and counted
  (`every_refused_peer_is_counted`), where S5b latched after one —
  uncounted, and logging accept FAULTS under a name that read as refusals.
  `peer_verdict`'s doc now says what uid equality cannot tell apart. *A stale
  socket* is probed, and replaced with a WARN iff something answered; a probe
  TIMEOUT is "could not determine", never "nothing answered"
  (`a_stale_probe_timeout_is_undetermined_not_refused`). AMENDED: "under the
  daemon lock" is gone — the `StateLock` no longer covers the path, and the
  door follows the IPC listener's one-daemon-per-runtime-directory model.
  *The Drop* unlinks only the inode it bound
  (`20260920-060454Z-11694-000000`), and the unlink lexically precedes the
  listener's close, which keeps the inode NUMBER from being recycled onto a
  successor (`the_unlink_lexically_precedes_the_listener_drop`; S5b's comment
  claimed a hold on the NAME that no kernel gives). *The accept loop* uses
  `UnixAcceptSupport`, ends only on a fatal fault, at WARN
  (`20260920-060529Z-12561-000000`; `20260920-060545Z-12780-000000` reds by
  TIMEOUT — the splice hot-spins), and since S5d C3 lives in `tasks`, so the
  shutdown drain covers it. S5d C3's five pins:
  `20260920-092456Z-15088-000000` (four independent splices, 4/4 failed). A
  property `20260920-060313Z-9688-000000` **VIOLATED** →
  `20260920-060443Z-11255-000000` could not observe — an atomic-create WINDOW
  — left with the create path it guarded. N12 gains the runtime directory as
  its fourth hook (`e175178c`: `20260920-091753Z-288-000000`,
  `20260920-091922Z-4477-000000`, `20260920-091935Z-4961-000000`).
  *Pinned 2026-09-23 (gortyn/4.6, future/0140):* "only if something answered"
  (`20260923-225513Z-68780-000000`), and F-A, F-B, F-E, F-F each re-run alone
  (the old `092456Z` was four splices over five pins). [`results/M4.6-pins.md`
  §P4-51](results/M4.6-pins.md#p4-51).
- **P4-52 — `enable --identity-agent`.** Shipped at S5c C8 (`e263b8cb`), as
  AMENDED by R1 and the socket-location ruling: the live line is the fifth
  directive of the one body in BOTH `Match` blocks (10 live lines by default,
  12 under the flag, the four existing directives byte-unchanged); it refuses,
  before `~/.ssh` is touched, on Windows (a pure fn, both arms on every lane,
  never naming the daemon's key) and unless the door's socket — the IPC
  socket's sibling, from the shared derivation over `--socket` ▸
  `<state_dir>/socket-path` — EXISTS, by `lstat`, never a connect, never a
  config read; the value takes the flag paths' two refusals because
  `IdentityAgent` expands `%h`-style tokens, `${VAR}` and `~` (measured); a
  forced regenerate names the flip in both directions and a moved door; success
  says what was replaced and that arming is separate:
  `20260920-094716Z-54532-000000` five independent splices, 5/5 (the line in
  `Match final` only reds on ROW 1; `exists()` for `is_socket()`; the door
  path skipping both refusals; the live→comment arm dropped; Windows never
  refusing), `20260920-094729Z-55154-000000` rendered unquoted, and `metadata`
  for `symlink_metadata`. Deviations: the `--socket` refusal is gone (and was
  never reachable — a clap conflict); `enable` cannot know the seat, so the arm
  command carries a `<SEAT_UUID>` placeholder; the path is FROZEN at `enable`
  time while the hooks re-read it per dial, which the include, the README and
  the guide now say. **The second lens found a HIGH here and it is fixed**
  (`c118b52d`): the `lstat` was owner-, mode- and parent-blind, so where the
  daemon's socket fell back to a world-writable `/tmp` another local uid could
  plant the sibling and `enable` would point the operator's ssh at it. The
  door is now held to the standard the daemon BINDS it by — this user's, at
  exactly 0600, in a private directory of this user's:
  `20260920-100138Z-92282-000000` the directory never judged,
  `20260920-100208Z-93469-000000` the door's mode never judged,
  `20260920-100221Z-94232-000000` a flip warning printed before a refused
  write. Knowingly NOT detected: a socket file a crashed proxd left behind —
  telling it from a live door means connecting.
- **P4-53 — the client docs, the three probes, the runbook's pre-serve step.**
  Shipped at S5c C9 (`7cf8667b`, `e2f6b6c7`, `66554dca`, `c2fb60ff`). *The
  probes*, on a recording relay's wire record — message kinds and the sign
  request's key blob, never `-vvv` strings — as ONE default-gate test that
  self-skips without host tools
  (`openssh_probes_the_identity_agent_guidance_rests_on`), OBSERVED identically
  on Apple OpenSSH_10.3p1 (mac-dev) and OpenSSH_10.2p1 (odin-dev): a stock
  client reaches the agent and then sends ZERO sign requests for a key the
  agent did not list; a dangling `IdentityAgent` — an absent path and a
  leftover socket file alike — is never rescued by `SSH_AUTH_SOCK`; probe 3 is
  P4-52's `ssh -G` table, all nine rows reproduced. Two things observed that
  the plan did not expect, recorded rather than smoothed: a CERTIFICATE
  identity's sign request carries the PLAIN key blob (the kickoff guessed the
  certificate blob), and the relay record cannot tell probe 2's two forms
  apart — only the file the client was pointed at can. Seven splices, each red
  on its pin, the builder's hand-run. *The guide*
  (`docs/user/ssh-agent-forwarding.md`) leads with the uid trust statement and
  carries the turn-on order, the measured precedence table with the alias
  workaround, what `ssh-add -l` shows unarmed versus armed-and-uncovered,
  ControlMaster, the turn-OFF order (regenerate without the flag BEFORE
  unsetting the key) and a refusal table. *The runbook* gains `### 4a. Before
  setting serve_agent` — a new section, not a renumber — reviewing every
  installed `ssh-signing` record naming a peer requester, including whether
  that seat's own host door is on (`test -S` on the IPC socket's sibling), and
  matching the `serve_agent` WARN lines one for one; P4-53 closes on that
  TEXT. Deviation: the offline verifier the step names is a spike example
  (`verify_grant_set`), and the test client has no tag-99 verb — the step
  names the app's Grants pane.

*Amended 2026-09-21 (gortyn/4.4's residuals — M5 decided, M4 closed).* The
4.4 block's clause 2 above rests on the FIRST read only, and its record
(`M4.4.jsonl`, collected at `d8ebeba6`) says a second read is OWED after
03:35 PDT 09-24. That read is superseded, by the operator's ruling of this
date, by one FORCED age pass of `dirhelper` — pre-registered in a commit
pushed before the pass, the outcome rows unchanged — because the wait could
not have spoken: read from the binary and then observed, this build's
`dirhelper` (`libcoreservices-129`, macOS 27.0 `26A428`) runs its age pass
only on a start with no message queued and never idle-exits, so a resident
instance swallows the 03:35 trigger, and four boundaries had passed with the
control untouched. **Observed 15:51:17 PDT 2026-09-21 on mac-dev:** the pass
ran (its own `started with no mach messages queued, cleaning directories`
and `Cleaning T/ older than 3 days` lines, `runs` 1 → 2), reaped the
regular-file control and 452 eligible regular files, and left every eligible
socket standing — a HELD probe listener, an unheld leftover, the live IPC
socket `proxenos-501.sock` and Discord's `discord-ipc-0`, each with every
stamp unchanged. **M5's ruling: clean ⇒ UNIFORM, OBSERVED, for a held and an
unheld socket.** This is the door location's only macOS observation; decision
14's "uniform" is observed on macOS as of this date, no longer a reading of
one build's code. The split outcome did not occur, so M4 (the VM tiers)
closes unmeasured on its structural prior — a guest reaches the daemon only
over vsock / HvSocket — as `results/M4.4-door-location.md` §M4 records. No
`docs/future/` item: none of the rows that earn one was hit. The record, the
three attempts (SIP refused `kickstart -k`; SIGTERM did not end the process;
SIGKILL then `kickstart` did), the census counts and what the pass showed the
readings had wrong: `results/M4.4-door-location.md` §M5 "Forced pass".

*Close texts (2026-09-21, gortyn/4.5 — Windows unchanged, on mjolnir. No
feature code: one sub-PR, [#353](https://github.com/proxenos-systems/proxenos/pull/353)
(merged at `470d8f66`), restored the line-joins a dry run showed missing from
the `ssh_agent_forward_seat` refusals BEFORE anything was collected. The live
legs ran on mjolnir against `25358370`, which CI run 35653891731 accepted: its
Windows job 106512678974 ran all 2104 tests, and the seven hermetic Windows
pins below PASSED there. Verbatim output:
[`results/transcripts/M4.5-mjolnir.txt`](results/transcripts/M4.5-mjolnir.txt).
Evidence `results/M4.5.jsonl` is collected only after this block's own head is
accepted. `cargo-nextest` is not installed on mjolnir and nothing was installed
there. No test ran on the box, so the lane is the hermetic half and the box is
the live half. Each live leg carries a control that decides whether the leg
can go red. **Finding, not a phase-4 regression:** the seat's August
`state.db` answers every IPC call `internal` (`auto-create refused`) under
`main`'s build as well, because R39 re-keyed Windows pipe peers from `"0"` to
their SID. The live legs therefore ran on a copy of the seat's state without
its `state.db`: the same mesh identity and config with a fresh store
([future/0132](../../future/0132-a-pre-r39-windows-store-refuses-its-own-owner-after-upgrade.md)).)*

- **P4-54a — the daemon starts and mesh presence works.** OBSERVED at `25358370`, with
  the seat's own config, mesh identity, epoch-23 snapshot and seq-5 grant
  set. The daemon ran as a scheduled task with an interactive token and
  logged `proxd: ready` 1.5 s after start. On the box, the newest
  `mesh.snapshot_installed` row read `epoch 23, members 9` and `fleet status`
  read `installed_epoch 23`. mac-dev's `fleet status` row for mjolnir went
  `gone` → `up`, `direct`, 4 ms (21:07:28Z), and mjolnir's own view listed
  mac-dev, odin-dev, frigg and one more member `up`/`direct`. The control is
  the transition itself: `gone` before the start, and `gone` again
  (`transport_error("timed out")`, 21:09:01Z) after teardown, so the `up` is
  this daemon's. The Windows lane has no presence pin; this leg is the claim.
- **P4-54b — the tenant is not offered.** OBSERVED as the build: mjolnir's
  `proxd.exe` contains neither of the two string literals that exist only in
  the Unix agent handler (`mesh_agent.rs`), while the Mac's release `proxd`
  at the same head contains each once. The positive control shows the
  instrument finds the handler when it is compiled in. The Windows binary does
  contain the `serve_agent` Windows-refusal text, which shows the probe reads
  the file. The ALPN bytes themselves appear in both binaries because the
  mesh wire compiles everywhere, which is why the probe keys on the handler.
  The supervisor offers `AGENT_ALPN` only with a handler installed, and
  `agent_alpn_binds_fail_closed_on_a_configured_handler` PASSED on the Windows
  lane. Its discriminating splice is P4-1's. Chosen over a live dial from
  mac-dev: a default-config Windows seat answers such a dial exactly as a Unix
  seat without `serve_agent` does, so the dial cannot tell the platforms
  apart, and it would have meant re-arming mac-dev's standing `on` seat. No
  new splice; no code changed.
- **P4-54c — `serve_agent` and `ssh_agent_forward_seat` each refuse
  startup.** OBSERVED at `25358370`, daemon stopped, the copy's config with one
  key added per leg and restored byte-identical after each (sha256
  `b57840ad…`).
  - `serve_agent = true` under `[mesh]` exits 1: `[mesh] serve_agent = true is
    not supported on Windows: … never offers proxenos/agent/1. Remove the
    key.`
  - `ssh_agent_forward_seat` exits 1 both as a top-level file key and as the
    flag, naming its source each time.
  - No leg bound the pipe or created a store, so the refusal lands before
    `Store::open`, as P4-28 and P4-48 specify.
  - Control: the same config without the key starts (P4-54a).
  - Lane pins, both PASSED on Windows:
    `serve_agent_refuses_startup_without_an_upstream_and_on_windows` (splice:
    P4-28's) and `forward_seat_refuses_startup_when_unsatisfiable` (splices:
    P4-48's).
  - Deviation, fixed before collection: at `4ef842d2` the forward-seat text
    carried two 14-space runs mid-sentence. The same collapse had hit four
    commits' literals. #353 restored the joins and added
    `forward_seat_refusals_carry_no_indentation_runs` (3 arms × 2 sources),
    red on each arm's own splice: `20260921-195236Z-20594-000000` (windows),
    `20260921-195329Z-27502-000000` (non-canonical),
    `20260921-195355Z-31215-000000` (no mesh).
- **P4-54d — the HCS agent directive still refuses typed.** OBSERVED at
  `25358370` with the guest image embedded, so the registry exists. A recipe
  registered `--agent-brokering` fails `recipe launch` with exit 1:
  `code=bad_request message=feature not supported: SSH-agent brokering is not
  available on the Windows backend`. This held at both tiers (container, and
  separate-kernel without a harness path). Control: the same recipes without
  the flag get past that gate and fail in the HCS helper (`helper create:
  helper create_uvm`; no SYSTEM helper runs on the box). No sandbox was
  created. The refusal therefore fires before any HCS call, the pre-gate
  P4-33j and gortyn/phase-3 put first in `create`. Lane pins, both PASSED on
  Windows: `agent_socket_platform_door_refuses_on_windows_only` and
  `translate_windows_mounts_refuses_the_agent_socket_directive_verbatim`
  (splice: P4-33j's). No new splice.
  Superseded in part by release-readiness t7/13, 2026-12-22: a container
  recipe on Windows is now refused `unavailable` at launch, before this
  refusal is reached. The separate-kernel leg, a raw create and both pins
  are unchanged.
- **P4-54e — `enable` writes no `IdentityAgent` line and refuses the flag.**
  OBSERVED at `25358370`.
  - With `HOME` set to an empty directory, `proxenos-ssh enable` exits 0. The
    include it writes has 0 lines matching `^\s*IdentityAgent\s`. The
    instrument control is that `IdentityAgent` does appear once, in the
    comment, so the search reads the file.
  - `enable --identity-agent` with a second empty `HOME` exits 1:
    `--identity-agent is not supported on Windows: the host agent door is
    Unix-only, … Re-run enable without the flag.` The directory is left EMPTY
    (no `.ssh`), so the refusal fires before anything is written.
  - Lane pin: `identity_agent_refuses_on_windows_and_without_a_door` PASSED
    on Windows (splices: P4-52's). No new splice.

*Close texts (2026-09-23, gortyn/4.6 — the real fleet at epoch 23→25 / grant
seq 5→7 / 9→8 members: thor as `mac-dev` (R) at `enforce = "on"`, odin as
`odin-dev` (K) at `off`, frigg as T, and a second daemon on odin, `odin`, as
X; evidence `results/M4.6.jsonl` + `results/M4.6-real-fleet.md`, re-derived
from `results/transcripts/M4.6-*` by `tools/gortyn-m46/`; verdict FINDINGS).*
Every leg ran on H0 = `66bacd6b` (#359, the reviewed head, accepted by #337's
CI run 35833538928; seats fielded from branch-bundle run 35833574913) in two
attended windows on 2026-09-23; the transcripts landed through #361 at
`dcee6f0d` (CI run 35923107254). Since H0 the only `crates/` change is TEST
code — the pins behind P4-60c (`results/M4.6-pins.md`: test files and
`#[cfg(test)] mod tests` hunks; no production line and no `Cargo.lock`,
`Cargo.toml`, `proto` or `assets` change) — so every fielded binary is H0's.
One line per item — what
shipped or was observed, how it differs from the spec, and what pins it: a
chain sequence, a transcript, a run id. The record's `criteria` are scraped
from THIS block, so every item's line lives here and the per-criterion prose
lives in `M4.6-real-fleet.md` — the inverse of phase 3's split, where the 3.4
items lived in the record. The per-gate rulings close this list.

- **P4-55a — G5 on the real fleet: the forwarding overhead, RETAINED.**
  OBSERVED at H0 in window 1 (R's clock, 18:53:38.650–18:54:51.338Z) under
  `fleet-lock.sh`: 40 signs through R's host door to K with the uncounted
  control key, 1.5 s apart, each `ssh` one stream (bind 0 → identities 1 →
  sign 2) on the ONE reused tenant connection — 40 fresh opens, 0 cold dials,
  the 40 signs at `request_index` 2 the WARM cohort. `added` (R's dialed
  `duration_us` − K's served `duration_us`, joined on `correlation_id` +
  `request_index`) p50/p95/max 6,233 / 9,382 / 21,856 µs; the path term per
  sample is K's `path_report` for R nearest at or before K's served row
  (median 4.4 ms against an independent ICMP median of 3.412 ms — 0.988 ms,
  inside the 1.0 ms tolerance); **`net = added − path RTT` p50/p95/max 2,128
  / 5,482 / 17,456 µs**, so the proposed `p95 ≤ 5,000 µs` is unmet by 482 µs
  and RETAINED (the gate ruling below). K's chain 24781–24980: every served
  sign has its adjacent `grant.allowed{…-control, counted: false}`, no plane
  change, no `conn_*` event. The end-to-end sign latency at R's door is p50/p95
  7,389 / 10,600 µs and K's own share (its served rows) 993 / 1,505 µs — read
  from the rows, not from G5, as F-61 requires. Differs from the spec: the
  path term is K's view, not R's — R's `path_report` for K jumped from 4 to
  849 ms four times in ten minutes, each ~3 s after R's fleet-view pulls,
  while K's view of the same peer stayed flat; the pilot read NO-GO twice on
  R's view (medians 70.5 / 504.5 ms) and GO on K's, and `b770964f` moved the
  term and added a refusal for a jumped report. The term is a per-peer proxy
  (the presence connection's report; `path_report` names no connection kind,
  [future/0138](../../future/0138-path-report-names-no-connection-kind.md)).
  Pinned by `derivation.legs.g5` in `M4.6.jsonl`, re-derived from
  `M4.6-g5-*` and the w1 harvests by the `m46-evidence` suite; the instrument's
  discrimination is its self-test (164 mutations refused, the count a
  literal) — the record's §G5.
- **P4-55b — the non-requester refusal, in the same run.** OBSERVED: X — a
  member at epoch 23, armed, named by no record — ran ONE `ssh-add -l`
  through its own host door inside G5's bracket. K wrote ONE
  `grant.denied{no_matching_grant, ssh-signing, ssh_signing, advisory false,
  peer X, presenting X's endpoint, suppressed 0}` at sequence 24901
  (18:54:23.28Z) and no `agent.*` row for X; X wrote `agent.request{refused,
  no_matching_grant, type 11, request_index null}` (3555) and
  `agent.connection_closed{mesh_closed}` (3556); `ssh-add -l` exited 1 with
  `agent refused operation`. K runs at `off`, where a fail-open would have
  made G5 greener. Differs from the spec: nothing; the refusal lands at stream
  OPEN, so the denial is K's only row (F3). Pinned by
  `derivation.legs.g5_non_requester` — the record's §P4-55b.
- **P4-56a — G6 on the real fleet: grant-set omission, in flight.** OBSERVED
  in window 2 with ceremony A (epoch 24 / seq 6, issued 20:09:08Z, the demo
  record omitted). An askpass-gated upstream on K parked R's demo-key sign
  past its verdict (armed 20:12:14.076Z, entered 20:12:21.044Z), and
  `g6-fleet.mjs hold` renamed the staged seq-6 set onto K's target at
  20:12:21.117Z. K's chain: 26440 bind · 26441 identities (3 answered / 1
  withheld) · 26442 `grant.allowed{…-demo, counted: true}` · 26443
  `grant.set_installed{seq 6, revoked [demo]}` 20:12:24.275042Z · 26444
  `agent.connection_closed{mesh_closed, requests 3, presenting R}`
  20:12:24.275284Z — and no sign row: no signature was released. R's log
  carries exactly one `conn_closed … direction=we_dialed
  reason=peer_closed(code=2, reason="grant-revoked")` (20:12:24.459Z); R's rows
  read bind and identities served, the sign `refused stream_lost` naming the
  demo key, the close `mesh_closed` with requests 3; ssh exited 255 with
  `agent refused operation`. The upstream released 15 s later (20:12:36.122Z)
  into a still-blocked reader. The revoke-then-request twin (20:14:30.969Z)
  was publickey-denied, K answering its identities 2 / 2 against the held
  stream's 3 / 1 — exactly one key fewer — and the control key signed on a new
  connection (26474–26475). Differs from the spec: a stock client meets an
  omitted key as a WITHHELD identity (P4-18), never as the rig's sign-shaped
  `no_matching_grant`; and the validator places K's close after the rename on
  K's clock, not after the install row by sequence (`72c01a38`: the two rows have
  different writers and H0 does not order them — here 26443 < 26444 anyway).
  Pinned by `derivation.legs.g6_omission`; the mechanism's splices are the
  rig's (P4-24: omission `0d2d9bf4-cd1f-46b9-b6b3-ac6fed4180c4`, release
  `94993d38-527b-4f23-b6b8-004b2ded27b6`) — the record's §G6 omission.
- **P4-56b — G6 on the real fleet: device detach, in flight.** OBSERVED with
  ceremony B (epoch 25 / seq 7, 8 members, issued 20:41:00Z), which dropped X.
  The hold parked X's detach-key sign (armed 20:42:30.416Z, entered
  20:42:30.873Z) and renamed the staged epoch-25 snapshot onto K's target at
  20:42:30.921Z. K's chain: 26713 bind · 26714 identities ·
  26715 `grant.allowed{…-detach, counted: false}` · 26716
  `mesh.snapshot_installed{epoch 25, members 8}` 20:42:34.274036Z · 26717
  `agent.connection_closed{mesh_closed, requests 3, presenting X}`
  20:42:34.274406Z · 26718 `mesh.peer_removed`; seq 7 was installed by hand
  after the close (26733). X's log carries `peer_closed(code=2,
  reason="revoked")` from 20:42:34.274212Z — two attributed closes, the
  tenant (`we_dialed`) and a presence connection; X's rows read 3843/3846
  served, 3849 `refused stream_lost` naming the detach key, 3850 the close
  `mesh_closed` with requests 3; ssh exited 255; X had not installed epoch 25
  itself. The upstream released at 20:42:45.927Z. The twin (20:43:21.913Z):
  X's `ssh-add -l` exited 1, its only row 3870 `refused peer_unreachable,
  request_index null`, and K holds no row for X after 26716 but the close.
  Differs from the spec: X served a coordinator (M2.4's `serve_coordinator =
  true`) and re-published epoch 24 to the fleet 4 ms after K's own install at
  ceremony A, so "agora is the only coordinator" was false while a member
  served one; X was restarted without it before B
  (`M4.6-x-coordinator-off.txt`), and the X-self-install check reads X's
  close LINE (`38505fa5`). X's ssh transport rode odin-dev's bridge (the
  agent path was X's own door → K); the detach mechanism is path-blind. X's
  identity is tombstoned (ADR 0030). Pinned by `derivation.legs.g6_detach`;
  the rig's detach splice is P4-24's `9e819c87-2e08-414c-bd1c-a04b2f80e7bd` —
  the record's §G6 detach.
- **P4-57a — the counted budget, spent live.** OBSERVED in window 1
  (18:56:28–18:56:44Z) after the virgin read (285 rows on K since the seq-5
  install at 24104, zero counted allows). Twenty signs with the counted key
  were served, each beside its `grant.allowed{…-counted, counted: true,
  advisory false}` (K 25065–25160); the twenty-first was refused by ONE admit
  — `grant.denied{budget_exhausted, presenting R, suppressed 0}` 25165 +
  `agent.request{refused, budget_exhausted, request_index 2}` 25166 — and
  relayed verbatim to R (216756). The connection stayed up: all 26 stream
  opens after the exhaustion were `reused=true`, with no `conn_*` event and no
  non-`eof` close on K for R. Differs from the spec: "still up" is read from
  the stream opens, because `conn_*` lines name no connection kind. Pinned by
  `derivation.legs.budget` — the record's §The counted budget.
- **P4-57b — the control leg never exhausts.** OBSERVED: 25 control signs
  served on the same connection straight after the exhaustion (K
  25170–25290), and 85 control signs on K across window 1 (G5's 40, these 25,
  the Checkpoint's AVF 20), none refused; the control record is uncounted and
  covers a different key, so nothing shadows the counted one. Differs from the
  spec: nothing. Pinned by `derivation.legs.budget.control_*`.
- **P4-57c — no set installed mid-leg.** OBSERVED:
  `planeChangesBetween(K, first counted allow, last control served)` is
  empty and no boot boundary falls inside (`future/0111`). Differs from the
  spec: nothing. Pinned by `derivation.legs.budget.plane_changes_mid_leg = 0`;
  the validator's "budget a set installed mid-leg" mutation refuses a spliced
  install.
- **P4-58 — the joint demo is recorded.** Recorded 2026-09-23 19:39:16–19:42:17Z
  (take 2): R roamed Wi-Fi → tether → Wi-Fi under a live `ssh <frigg's
  uuid>.mesh cat` (the rtt-probe's mechanism A, the M2.4 flip) whose
  userauth signature K made through the tenant. The probe echoed 1,782 of
  1,782 lines (longest gap 1.6 s; first echo after the flip 1.5 s), and R's
  and T's rows for that session agree to the byte (95,262 up / 92,570 down,
  180 s). Three sign streams on R (bind → identities → sign, each closing
  `eof`) are twinned on K with three `grant.allowed{…-demo, counted: true}`
  and no denial. The on-tether login crossed the relay — R's bind / identities
  / sign 727 / 365 / 360 ms against K's 0.2 / 0.2 / 1.8 ms. R's log shows no
  `conn_closed`/`conn_registered` across the session, every agent stream
  `reused=true`; R's path reports for K and T read `relay` while flipped (336
  / 326 ms median) and `direct` either side; T's three served streams closed
  clean. Files:
  `M4.6-demo.cast` (asciinema), the typescript rendered from it, the
  probe/samples/phases/marks, three harvests and R's mesh-log slice. Differs
  from the spec: take 1 (19:23–19:26Z, a 9.7 s stall and a cast that showed
  nothing) is not committed, and the cast now carries a live ticker
  (`96572ee7`); the flipped phase read `relay`, which answers the relayed-idle
  residual by observation. Two judge defects were fixed at the close with no
  transcript changed — sign2's K stamp named sign3's row (`6b183e93`), and R's
  dialed bridge `clean` flag was read as survival although gortyn/2.3 had
  recorded it `false` on every real session (`1848f0bc`); the take was judged
  FINDINGS on that read at S7b and derives with no finding now. Pinned by
  `derivation.legs.demo` (recorded; a failing read is a FINDING, never a
  FAIL) — the record's §The joint demo.
- **P4-59 — the Checkpoint's inputs come from a SCHEDULED N.** OBSERVED: 40
  forwarded signs against the floor of 30, scheduled across both dialing
  tiers with frigg's sshd reopened to the LAN for the leg (open at
  18:59:56.59Z, closed again at 19:08:35.71Z — 8 m 39 s; the off-box scan
  exit 0 at 19:09:00Z). AVF tier (sandbox `d4d897d5…` on mac-dev → K): 20 of 20
  served under `…-control`, K 25539–25634. Container tier (sandbox
  `46e33fdf…` on odin-dev → mac-dev through Bitwarden): 20 of 20 under
  `agent-fwd-mac-dev-from-odin-dev` (counted, 100). No denials in either
  tier. Differs from the spec: the tiers reach frigg over the LAN, not the
  `.mesh` door (a sandbox's ssh leaves through egress CONNECT, ADR 0007 D1),
  so frigg's loopback flip was reverted for the leg and G2 re-ratified after
  it (ruling 1 of the 4.6 plan); the known_hosts is the shipped derivation
  (H1), no fallback. Recorded, never gated: `derivation.legs.checkpoint`; the
  ruling is under §Checkpoint — the record's §The Checkpoint.
- **P4-60a — `0.27.0` after `cargo clean`, the docs-cited counts.** Shipped
  at the close as the LAST commit before #337 merges: `chore(release): 0.26.0
  → 0.27.0` (`Cargo.toml`, CLAUDE.md's citation, the lockfiles), with `cargo
  clean` first and the full gate from the clean tree — the `284655bf` mould.
  The counts stand: audit kinds 60, owner set 8, issued 7. Differs from the
  spec: the bump follows the record, which is built at the close-texts merge
  (H1), so it is not in this block's commit. Pinned by
  `docs_cite_current_workspace_version` (red on a half-done bump, the shape it
  exists to catch), `docs_cite_current_audit_kind_count` and
  `version_history_rows_are_semver_ordered`.
- **P4-60b — the invariants delta, reconciled.** Shipped: the delta drafted
  in §The invariants delta landed with the build (4.1–4.4) except four sites,
  which the close's `docs(architecture)` commit reconciles — the Peer-signing
  exception in invariants.md's enforcement-posture rules, CLAUDE.md's
  `agent.*` headline (`capability_denied` single-sited at the ONE site every
  door shares) and accept-loop list (the host agent door), and mesh.md's
  heading range with an "Evaluated on the fleet" paragraph. Differs from the
  spec: the `Requestor::Kernel` sentence was corrected earlier, at the 4.6
  review (F-86). Pinned by `tracker.mjs lint` + `cite` (every cited name
  resolves — an artifact check; the Peer-signing sentence cites its three
  posture pins after "pinned by", and renaming any one of them turns `cite`
  red, each spliced) and `proto_audited_markers_match_registered_kinds` (60).
- **P4-60c — the per-item close texts: the all-sixty audit.** Shipped: every
  P4-1 … P4-60 has a close line — the mechanical check (`for n in $(seq 1
  60) … grep -qE "^- \*\*P4-${n}[a-z]? — "`) reports nothing missing, with
  P4-41 twice by design (4.3's gate and 4.4's amendment); `evidence.mjs
  resolve` answers every id of M4.1–M4.5 at its own rev; the single-line items
  that bundle two or more obligations were read against their normative text
  by an auditor pass and an adversarial verifier pass, both read-only: one
  obligation is unpinned (P4-48's startup WARN — observed live on X, asserted
  by no test), five are pinned in part, seven are pinned by tests their close
  texts do not name, and three structural defects stand (P4-1, P4-8 and P4-49
  bundle but carry one line each; P4-8(b) records no run; one run id is cited
  for two splices) — filed as
  [future/0140](../../future/0140-phase-4-close-texts-carry-sub-obligations-without-a-recorded-discrimination.md)
  and then PINNED before the close, at the operator's ruling (2026-09-23): 142
  sub-obligations each with a reverted production splice and a recorded red —
  107 on existing tests, 35 on new or strengthened ones, test code only — and a
  dated line on every affected close text ([`results/M4.6-pins.md`](results/M4.6-pins.md)). Differs from the spec: one close text under-named its pin —
  P4-27's "upstream failures after a spend are unbudgeted" now names
  `uncounted_upstream_refusals_still_obey_the_budget`, dated in place. Pinned
  by the audit's output in the close's audit commit (an artifact check).
- **P4-60d — the records, the demo, the READMEs, versioning.** Shipped:
  `results/M4.6-real-fleet.md` and 145 transcripts (content root
  `722bead9…`, over the partitioned payloads, the sidecars and the
  witnesses); `results/M4.6.jsonl`, built at H1 and registered with the
  `m46-evidence` suite in the panoptest `evidence` gate; the joint demo's
  script and recording (`tools/gortyn-m46/demo.sh`,
  `transcripts/M4.6-demo.cast` + typescript — the gortyn capstone, shared with
  phases 2 and 3); the CLOSED status across CLAUDE.md, `docs/versioning.md`'s
  `0.27.0` row and the three READMEs. Differs from the spec: nothing. Pinned by
  `evidence.mjs validate` (the record against this block at its rev) and the
  `m46-evidence` suite (the derivation against the transcripts).
- **P4-60e — `main` moves once.** Shipped: #337 merges into `main` once, with
  a MERGE COMMIT carrying the bump, and the three bundle producers must be
  green on that merge before the close is claimed. Differs from the spec:
  nothing. Pinned by `evidence.mjs validate` on `main`: a squash or a rebase
  orphans every M4.x record's rev, which its self-test refuses ("not an
  ancestor of HEAD").

*Gate rulings (2026-09-23, gortyn/4.6 — brackets ratified or retained in
place, no number moved):*

- **G5 — p95 added sign latency, measured as overhead over one path round
  trip.** **RETAINED at `p95(added − path RTT) ≤ 5 ms`, unmet on the real
  fleet at 5,482 µs**, and the number is not moved. Measured at H0 between
  thor (R, mac-dev's host door) and odin (K, odin-dev's tenant in front of a
  stock `ssh-agent` at `off`) over the LAN, direct throughout, under
  `fleet-lock.sh`: N = 40 WARM, `added` p50/p95/max 6,233 / 9,382 / 21,856 µs,
  `net` 2,128 / 5,482 / 17,456 µs. The bracket was proposed at 4.3 from a
  one-host loopback floor with no path to subtract (WARM p95 917 µs on thor,
  1,255 µs on odin); this is its first measurement with one. The miss (482 µs)
  is smaller than the path term's own accepted tolerance (1.0 ms), so this run
  cannot separate the doors' own tail from a smoothed per-peer RTT that
  under-subtracts it — which is why it is RETAINED rather than read either
  way. Retained **qualified to the instrument**: one run, one host pair, N =
  40, K's smoothed `path_report` as the path term (future/0138), R's own view
  refused. The quoted gate text keeps `[target 150]` byte-identical — phase 3
  never edited a quote either; the ruled number is in the dated amendment
  under it and in §Open decisions.
- **G6 — revocation takes effect before the next sign request.** **MET ON THE
  REAL FLEET, both orderings, omission and detach.** In flight (the
  discriminating ordering): a sign held past its verdict by an askpass-gated
  upstream on K, the revocation installed (ceremony A's seq 6; ceremony B's
  epoch 25), K closed the connection `mesh_closed` with no sign row, and the
  dialer's log named the ATTRIBUTED close — `2/grant-revoked`, `2/revoked` —
  before the upstream released, 15 s later. Revoke-then-request: the omitted
  key withheld (publickey denied, one identity fewer), and the detached X
  refused at K's transport (`peer_unreachable`). N = 1 per leg, qualified to
  the askpass instrument; the rig's four legs and their splices (P4-24) stay
  the mechanism's proof.

For the `0.27.0` release notes: §Disclosure.

## Increments and gates

**Increment 1 — the forwarding tenant.** Moved verbatim from the phase-3 PRD
(its "Increment 2", 2026-09-04; the sequencing sentence describes the
pre-partition state and is retained as written):

> **Increment 2 — mesh agent forwarding.** The agent endpoint as an iroh ALPN
> tenant — **`proxenos/agent/1`** (registry append; directory service string
> `agent`, self-published iff serving): any fleet seat's sandboxes and shells
> reach the credential-holding seat's upstream agent through the same policy
> plane. This replaces `ForwardAgent yes` — whose classic failure is that
> remote root uses your agent silently and without granularity — with
> per-signature policy, attribution, and audit across the mesh. Sequencing
> note: increments 2 and 3 are independent; 2 is unblocked pure-proxd work, 3
> gates on the live factor channel, so their order is decided at the
> checkpoint below. Gates: **G5** `git push` from a remote seat brokered
> against the workstation's agent, p95 added latency < [target 150] ms; **G6**
> revocation (device detach / grant-set omission) takes effect before the next
> sign request, verified by test.

*Amended 2026-09-17 (this phase's planning).* The quoted text's directory
service string is decided AGAINST (decision 2). **G6 reads, from now:**
revocation (device detach or grant-set omission) refuses the next sign
request AND closes the affected connection, and the key-holding seat releases
no signature after the revocation installs; exposure is bounded by the
install→sweep interval (install-woken; one poll tick as the backstop, and as
the whole bound for a TTL expiry); device detach is additionally bounded by
the snapshot's DELIVERY, backstopped by the per-request cert-expiry check;
verified in BOTH orderings. **G5 is measured as overhead over one path round
trip** (see the evidence plan) and `150 ms` remains a bracketed placeholder
until the baseline table exists. Gate numbers travel unchanged. Brackets are
proposed from this phase's first baselines and ratified or retained at its
close (the phase-2 house rule).

*Ruled 2026-09-23 (gortyn/4.6).* G5's number is `p95(added − path RTT) ≤
5 ms` over WARM samples on a direct path — proposed at 4.3 from the loopback
baseline (`results/M4.3-baselines.md`) and **RETAINED** at 4.6: 5,482 µs over
N = 40 between mac-dev's host door and odin-dev on the real fleet, qualified
to the instrument (the gate rulings after the 4.6 close texts). The quote
above keeps its `[target 150]`, retained as written; this paragraph, not the
quote, carries the number.

**Increment 2 — the joint demo.** Moved verbatim from the phase-2 PRD (its
"Increment 2", deferred at the 2026-09-01 close):

> **Increment 2 — joint demo with the agent phase.** From a remote seat:
> `ssh <target>.mesh`, the signature approved per phase-3 policy, session
> survives a network flip. Shared capstone artifact for both phases; also the
> shipped feature the public write-up stands next to. (The FaceID-tap variant
> of this demo belongs to phase-3 increment 3 and gates on the live factor
> channel.)

The demo is three seats: **R** roams (a host-side shell, its host door
forwarding to K), **K** holds the key (serves the tenant), **T** is the
`.mesh` target (phase 2's bridge). R's `ssh T.mesh` dials T through the
bridge while its userauth signature comes from K's upstream agent through the
tenant, judged by K against `requester = R`, the destination bound to T's
pinned host key; the network flip is on R. Because a live `IdentityAgent`
line replaces R's own agent for `.mesh` hosts, T must authorize a key K
covers. Scripted: the setup, the flip, the row extraction. Recorded: the
terminal session and the rows on all three seats. The seats are named at 4.4
with the operator. The FaceID-tap variant stays with the phone-resident-keys
increment.

*Named 2026-09-19 (the operator's ruling at gortyn/4.4 planning; re-checked
against the 2026-09-20 door move, ratified and recorded here 2026-09-21).*
**R = mac-dev** — the only seat that roams (gortyn/phase-2's ratified flip,
Wi-Fi to the phone tether, `results/M2.4-real-fleet.md` G3), running the host
door and the AVF dialing tier. **K = odin-dev** — a stock non-prompting
`ssh-agent` at posture `off`; it is also G5's key-holding seat, which is why
that leg carries P4-55's non-requester refusal. **T = frigg** — a `.mesh` target reached from
both dialers at M2.4 (`M2.4-g1-frigg`, `M2.4-g1-frigg-odin`). mac-dev cannot
also be K: its own agent (Bitwarden) demands a confirmation after a vault
switch, G5's instrument forbids a prompting upstream, and no roaming R would
remain. What the naming obliges, each with its owner. *The fleet-ops window:*
T authorizes a key K's agent holds (frigg's recovery is physical only, so the
change is staged, not improvised); the forwarding records name R by uuid,
bound to T's host key; the demo does NOT ride the one counted record P4-57
counts. *4.6:* the alias limit (P4-52's table) binds R — the literal
`<uuid>.mesh` name, or the door's line in T's alias block above mac-dev's
`Host *`, the script pinning which and why; the flip carries TWO connections
on R (the bridge to T and the tenant connection to K) and "survives" is read
on both; R's `enable --force --identity-agent` runs after R's last daemon
restart (`docs/future/0129`); odin-dev is also the fleet's gate box, so the
recording holds `tools/fleet/fleet-lock.sh`.

## Evidence plan

Every record is collected on a tree the feature branch's draft PR has already
accepted: push → every lane green → collect → commit the record → push.

- **G5 — how the baseline is taken.** A sign on an ALREADY-ACCEPTED stream
  costs exactly one path round trip, so the gate is restated as overhead
  over it: `added` = the dialing door's `duration_us` for the request − the
  key-holding seat's `duration_us` for the SAME request (its served row,
  joined on the correlation id and `request_index`; that duration contains
  the upstream's own time, so the upstream cancels out of `added`). The
  bracket applies to `p95(added − path RTT)` over WARM samples only: the
  rig opens each stream with an identities request and measures the sign
  requests that follow on it (`stream_state = accepted`); a sign that opened
  its stream (`fresh`, one extra round trip for open + decision) and a sign
  that dialed (`cold`) are recorded under their own labels and excluded
  from the bracket. WARM samples ride a reused connection over a DIRECT
  path, with a non-prompting upstream (a rig plus a real `ssh-agent` — the
  G3 precedent), N ≥ 30, `path_kind` recorded per sample. The `path_report` RTT
  is advisory telemetry, so it is cross-checked against an independent
  host-to-host measurement taken in the same window; a disagreement, a
  relay-forced path or a short sample is an INSTRUMENT FAULT, never a ruling.
  Cold-dial p95 and relayed-path numbers are recorded separately; numbers
  from a seat whose upstream is Bitwarden are observations. Inputs on record:
  phase 3's served-sign p50/p95 (8,380/10,274 µs mac-dev through Bitwarden;
  965/1,557 µs odin-dev) and the verdict's own 62 µs. *Instrument proof, in
  two parts:* a known delay injected at the rig UPSTREAM must leave `added`
  unchanged (both durations grow by it — that is the subtraction working),
  and a CALIBRATED delay injected on the PATH (the dialer's transport in the
  rig — a relay-forced path is an observation with its own `path_kind`, not
  the instrument) must move `added` by that delay. The rig joins rows with
  decision 8's direction-aware match on streams it opened itself, so the
  join is unambiguous. A run whose upstream delay moves `added` has joined
  the wrong rows.
- **G6.** Rig legs at 4.2 (P4-24), fleet legs at 4.6 (P4-56), each ordering
  twice — omission and device detach. *Instrument proofs (splices, each
  recorded red):* on OMISSION with membership unchanged, remove the key-record
  write ⇒ the held in-flight signature is released when the upstream resumes
  (observed, since the rig asserts the close first, as a served row in K's
  chain — P4-24's review correction);
  remove the agent grant-coverage clause ⇒ the connection survives. On DETACH,
  remove the membership teardown ⇒ the connection survives; the grant clause
  must be neutralized in this instrument leg because it independently refuses
  an unresolvable peer. Removing a key record alone cannot defeat membership
  teardown. Swap `covered` for `verify` in retention with an unexhausted counted
  record ⇒ a use is spent by the sweep; the separate exhausted count-of-1
  control instead detects erroneous teardown (no use remains to spend). On the
  fleet, a pending Bitwarden prompt on mac-dev is a natural held upstream for
  the in-flight ordering — a hypothesis until its own timeout is checked.
  *Amended 2026-09-21 (gortyn/4.4's residuals).* Retired, without the check:
  a pending Bitwarden confirmation REFUSES rather than holds and exists only
  after a vault switch (decision 12's ruling of the same date), and with K =
  odin-dev it is not upstream of this leg. The fleet leg holds its upstream
  with an instrument it controls on K, designed and validated at 4.6 — a
  confirm-marked key behind an askpass that waits is the candidate, and a
  hypothesis until it has run.
- **The budget (P4-57).** Reads its spend from the audit rows (the phase-1
  spike's method); the control leg is the instrument proof.
- **One narrow adversarial lens on each rig at its design time** (the
  gortyn/3.2 S8 precedent): an escape table (ways the rig stays green with
  the mechanism broken → the assertion that closes each), the one smallest
  compiling splice and its predicted red assertion.
- **Tier statement.** Dialing legs: a Linux-container sandbox (odin-dev) and
  an AVF sandbox (mac-dev). Firecracker: not exercised for forwarding.
  Windows/HCS: no tier; refusals proved on the Windows lane and on mjolnir.
  *Note (2026-12-27, ADR 0039): the container tier is gone, so the Linux tier
  that is left has no forwarding leg (`owed/release-readiness/t7/36`).*
- **Posture note.** Because the tenant enforces at every posture, odin-dev
  (`off`, a stock non-prompting `ssh-agent`) can be G5's key-holding seat
  without an arming window — and because a fail-open there would make G5
  GREENER, that leg carries the non-requester refusal assertion (P4-55).

## Threat model (delta over phase 3)

*Remote root using your agent:* per-signature policy at the key-holding seat
with the requester named by the connection — the `ForwardAgent yes` failure
is structurally absent. *A compromised dialing seat* is bounded by the grants
whose `requester_device_uuids` name it: it sends raw bytes and K alone parses
them and proves any bound destination and session-bind. The `user` and
`namespace` remain requester-chosen strings, checked against grant scope,
not proved identities. It cannot reach the key; its principal attribution is
an assertion (decision 9). It CAN exhaust a shared counted budget, hold
streams to the per-peer bounds, and ask repeatedly for a covered key whose
upstream prompts — bounded to one pending proxd sign request per requester
seat at a time (an upstream's own prompt may outlive the request that raised
it — decision 12's stated residual) and, if counted, in total (decision 12).
*A hostile sandbox on an honest dialing seat*, using its own sandbox door,
WITHOUT tag 29 reaches nothing — tag 29 and the local protocol hygiene stop
it before a byte reaches the mesh. One that legitimately HOLDS tag 29 has
every power of a compromised dialing seat except lying about attribution: every key K covers
for its seat, the seat-shared budget and stream allowance (bounded per door,
P4-45), and a covert WRITE channel — the `user` and SSHSIG
`namespace` it chooses (renderable scalars, ≤ 128 bytes each) land in K's
fleet-readable rows, refusals included. The budget limits no-spend refusal
rows per (peer, reason); ALLOW rows and rows for requests that spent a use
are exempt. It does not impose an overall write-rate bound on this channel.
The agent-forward door is therefore a second OFF-BOX path beside egress:
message-typed, recipe-declared, tag-29-gated. *A fleet member that is not a
named requester* reaches one small open frame and a refusal, and its refusal
rows are budgeted (decision 8). *A key-holding seat at `off` or `audit`*
serves nobody it would not serve at `on` (decision 4). *The host door*
extends the dialing seat's uid trust domain to that seat's forwarded grants,
config included (decision 14): it lives beside the IPC socket, so a sandbox
reaches it no more than it reaches the IPC listener. An explicit runtime bind
is the operator-granted exception to sandbox exclusion; N12 warns but permits
it. Such a caller uses the owner's pair and sends an absent attestation slot,
so that slot alone cannot prove an unsandboxed caller (decision 9;
`docs/future/0125`; amended 2026-09-20).

*The relay and any on-path party.* They read the pair, the time and — from
the dialer's QUIC Initial, which is protected only by a public salt — the
label `proxenos/agent/1`. While traffic is relayed, frame sizes and timing
additionally reveal: allow versus refusal per request (a typed refusal is
tiny and distinct from a signature reply); the signature algorithm (reply
size); a coverage census (the identities reply's size — how many keys cover
this requester); whether the upstream prompted a human (progress frames
before a reply); and whether coverage exists at all (the open decision). A
relay can thus count signatures and correlate them with public events. A pad
field is an appended `/1` field (unknown fields are ignored), so padding the
identities reply needs no wire break if it is ever wanted. An ACTIVE on-path
party can deny selectively by service; force a version redial, which cannot
change authority (decision 2); exhaust a counted budget with no authority at
all by dropping replies or progress frames after the verdict — a loss that
outlasts the attack (decision 11); deliver already-released bytes after a
revocation's close (decision 7, residual i); and delay a device detach
(residual v). This is the FIRST place the service label is written down as
conceded — it has been true of every tenant since byzantion/1.3 and sits
inside ADR 0012 §2's envelope and review item N10. Hiding it was rejected:
one shared ALPN loses "unconfigured ⇒ no reachable code" and the traffic
shape re-identifies the flow anyway; Encrypted ClientHello is not in the
stack and would need a per-seat encryption key in the cert.

*What refusing a directory string does not hide.* ALPNs are offered iff the
handler is configured, so any MEMBER can probe which seats serve the tenant;
and the fleet-readable rows (served rows naming requesters, dialed rows
naming the upstream seat) let a member holding a `query_audit` envelope
derive the custody map. The refusal removes the passive and the
hosted-coordinator halves — the stronger ones.

*Refusal reasons as an oracle.* Dialing every member partitions the fleet
three ways — not serving, serving but not for you, serving you. A NAMED
requester can also poll `upstream_unavailable` versus `upstream_failed`
versus a served signature, which reveals whether the operator's agent is
running, locked, or answered by a human. Under the default one-set-per-fleet
the open-time reasons tell a member nothing it cannot read from the set it holds;
under per-seat-scoped sets they are a one-bit-per-probe policy oracle —
accepted, because the dialing seat's relay gate (P4-41) needs them.

*The key-holding seat's proxd compromised* is a local attacker at the
operator's own agent socket — no worse than baseline.

## Audit

The phase-3 kinds with the fields of decision 8, on both seats; never
to-be-signed payloads, signatures or protocol bodies — in rows or in logs.
Fleet-readable under the threat-model review's N5 posture: a member seat
holding a `query_audit` envelope reads key and destination fingerprints,
requester uuids, the peer-attested sandbox id and recipe hash, and two
REQUESTER-SUPPLIED text fields — the userauth `user` and the SSHSIG
`namespace`, renderable-scalar-checked at K's own parse. The recipe
hash is a LOOKUP for a seeded recipe (its content is in the public
repository): it discloses which harness configuration ran on another seat,
not merely a correlator.

## Considered alternatives (recorded to avoid re-litigation)

`ForwardAgent yes` (the incumbent; no granularity, no attribution, silent).
SSH CA short-lived certificates (phase 3's rejection carried: per-access
mediation is the thesis). The live factor channel first (decision 1).
Forwarding under bare tag 28; reusing tag 27; a serving-side capability now
(decision 5). A published `agent` directory flag; a raw stream after the
handshake; a negotiated progress interval in the acceptance (a faster cadence
is always compatible with the fixed 60 s gap, and the acceptance is an
extensible message); an idle ceiling on a stream with no request pending (it
would reverse phase 3's recorded no-idle-deadline decision for clients that
open early and sign late; a dead dialer is reaped by the QUIC idle timeout
and a live hostile one is bounded by count) (decision 2). Advisory serving
under `audit`, for everyone or for covered pairs (decision 4). A dial-side
grant pre-check — a second gate that can only lose availability, with
sequence-skew bugs, and impossible under per-seat-scoped sets (decision 5).
Requester-level or full-context retention; a delivery-time re-check (decision
7). A per-request sequence number on the wire (both seats can count
forwarded requests for themselves — decision 8). `/2` pre-declared for the
slot (decision 9). Born at `ssh-signing-v2` (decision 10). A per-dial or
helper-process host door; descoping host-side (decision 14). Hiding the ALPN
label (threat model). Absorbing the spent-count read (decision 11).

## Data inventory

| Stream | What's in it | Where it flows | Where it's stored | Retention (how long; what ends it) |
|---|---|---|---|---|
| Agent frames over `/1` | Identity lists (comments as fingerprints — an operator's key comments never cross), to-be-signed blobs, signatures, session-bind messages — key handles, never private keys | sandbox or shell ↔ dialing proxd ↔ (`proxenos/agent/1` inside QUIC) ↔ key-holding proxd ↔ upstream agent | Not stored — RAM, zeroized buffers | Connection lifetime |
| Open-frame assertions | `correlation_id`; the attested `sandbox_id` + `recipe_content_hash` | dialing seat → key-holding seat | The key-holding seat's audit rows, as `peer_attested_*` | Indefinite (append-only chain) |
| Key-holding seat audit rows | `grant.*` + `agent.*` with the requester `device_uuid`, `direction = served`, parsed context; never payloads or signatures | Local hash-chained log; fleet-readable (N5) | `audit_entries` | Indefinite |
| Dialing seat audit rows | Its sandbox's or host door's `agent.*` rows, `direction = dialed`, the upstream seat, the relayed or local reason | Local hash-chained log; fleet-readable (N5) | `audit_entries` | Indefinite |
| The host door's owner-armed pair | Two User-bound capability rows (`agent_brokering`, `AgentForward{[seat]}`) and their `capability.issued` / `capability.revoked` rows, issued from an owner session | The capability store; the local hash-chained log, fleet-readable (N5) | `capabilities`, `audit_entries` | Capability rows: indefinite (revocation or expiry ends VALIDITY, never the row); audit rows: indefinite. Live authority lasts while a live qualifying pair exists — it ends as soon as either family (`agent_brokering`, or `AgentForward` covering the seat) has no live member |
| Served-key records | Key fingerprints served on a connection | In the key-holding seat's supervisor registry | RAM | The cached, reused CONNECTION's lifetime — not the stream's |
| Configuration values | `serve_agent`; the host door's key-holding uuid | Operator-edited launch defaults | `<state_dir>/config.toml` | Until the operator edits it |
| Daemon logs | Requester uuids, presenting endpoints, attested ids, refusal reasons — never payloads, signatures or protocol bodies | Local tracing output on each seat | The operator's log sink | Operator-managed rotation, outside the chain's discipline |
| Relay-visible metadata | The pair, the time, the label `proxenos/agent/1`, sizes and timing while relayed (threat model) | The dialer's QUIC Initial and relayed datagrams | Not stored by this system (the relay is RAM-only, ZDR) | None |
| G5/G6/budget evidence | Latency samples, revocation timings, path kinds, row extracts, the demo's terminal recording | Committed JSONL + transcripts | `docs/prds/gortyn/results/` | Committed capstone evidence |

> **As built, 2026-12-22 (release-readiness/t13/208):** the daemon that the Mac app
> starts at login keeps its log itself, in `~/Library/Logs/Proxenos`: two files of
> 25 MiB at most, and the last error in a third. That error can quote a line of
> `config.toml`, and stays until the next one replaces it. No age limit ends them.
> If "Start the daemon at login" was last turned on in version 0.31.1 or earlier,
> there is no log until the switch is turned off and on once. Elsewhere the row
> "Daemon logs" holds, unless `--log-file` is set.

## Custody table

| Step | Where it lives | Form | Who can reach it |
|---|---|---|---|
| User private keys | The key-holding seat's upstream agent | Agent-held (hardware or vault, per the agent) | That agent only — unchanged from phase 3 |
| Key comments (operator metadata) | The key-holding seat only | Rewritten to fingerprints before any identities answer leaves the seat | Never another seat's wire, rows or logs |
| A signature in transit | Both proxds' RAM; the QUIC stream | Plaintext inside TLS 1.3 between the two endpoints; zeroized buffers | The two daemons; never the relay |
| The host-door socket | Beside the IPC socket in the daemon's runtime directory on the dialing seat (`proxenos-<uid>-agent.sock`; amended 2026-09-20, was `<state_dir>/ssh/agent.sock`) | A 0600 Unix socket in a verified-private runtime directory, peer-uid checked at accept | Any process at the daemon user's uid that can reach the daemon's runtime directory, including a sandbox given a bind exposing it (N12 warns; future/0125). A configured door refuses runtime-at-or-under-state placement; the lexical alias residual remains. |

Security-review implementation correction: application-owned mesh read/write
buffers, decoded request/reply payloads and the daemon seam's message carriers
now wipe their bytes on completion or drop, including cancelled queued work and
malformed frames. Partial reads retain their bytes only while they can still be
resumed, and reset scrubs them. The two raw-payload protobuf messages preserve
the same tags and encoding; their decoder wipes replaced fields without an
intermediate byte allocation, and Debug reports length only. The Rust seam uses
`Zeroizing<Vec<u8>>` for requests and replies; the dialing convenience method
still accepts a `Vec<u8>` and guards it before returning its future. No wire,
private-key custody, or protocol-core change. This describes application-owned
storage; it is not an allocator or QUIC-dependency memory-erasure proof.

The pins `consumed_and_malformed_frames_leave_no_body_in_the_wire_buffer` and
`agent_payload_debug_is_redacted` both failed before the fix (run
`728185ef-8b0b-4d5c-9b36-33c3dc132c66`). Cancellation/reset and duplicate-field
protobuf compatibility have separate pins, and the committed wire vectors
remain byte-identical.


Nothing new is generated, backed up, or recovered.

**Approval surface — vetted 2026-09-17.** The template's trigger is "adds or
alters a signed format, OR changes what a human authorizes". No signed format
changes (decision 10 keeps v1; the slot is not signed; `GrantDiff.swift`
stays in the bounded-egress pin set, byte-unchanged). What a human authorizes
DOES change: a requester row that was inert becomes live authority. *What the
approver sees:* each requester as ONE row — a seat name through phone-side
naming — beside the keys, the kinds, users and destinations with ANY badges
and the human-in-loop row. **"Any principal on that seat" is NOT rendered for
a requester** (the "any principal, including agents" text is the SUBJECT
row, a different dimension), and the approver cannot see whether that seat
has enabled its host door. This is a NAMED ACCEPTED GAP, closed at the next
legitimate revision of the phone's grant rendering (ADR 0031 decision 2 /
ceremony v6) by a requester subtitle. Until then it is carried by three
duties: the `serve_agent` startup WARN (P4-28); a pre-serve step in the
[grant-arming runbook](phase-1-grant-arming-runbook.md) — review each named
requester seat, including whether its host door is on; and a detection
property — a served row with an empty `peer_attested_sandbox_id` is a
host-side or unattributed request. Tag 29 is a dialing-seat control and never
an approver-side narrowing. *Can a compromised composer change what is signed
without changing what is seen?* No — the binding is decoded canonically and
re-encoded byte-for-byte before rendering, and no wire field feeds the
verdict. *A diff, not an inventory.* *Naming is approver-side* (petnames on
the phone).

**For the `0.27.0` release notes.** Consolidated at the 4.6 close
(2026-09-23) from the disclosure drafted with this PRD (2026-09-17), the 4.4
additions and 4.6's — one list, so nothing user-visible in this phase is
disclosed only in a milestone note. Nothing in CI reads this block; it is the
authoring source for the release body. Nothing ships at this PRD's landing
(docs only); these are the notes for the `0.27.0` close.

- The new ALPN `proxenos/agent/1` and the `[mesh] serve_agent` key; tag 29
  (`AgentForward`) and the recipe field; the host-door key
  (`ssh_agent_forward_seat`) and `enable --identity-agent`, and re-running
  `enable` rewrites its managed block.
- **Requester rows approved while that dimension was inert become LIVE
  authority the moment a seat sets `serve_agent` — review installed
  `ssh-signing` records' requester rows before serving (the daemon WARNs them
  at startup).**
- Naming a requester seat authorizes every forwarding principal on it, and
  with its host door on, every process at that uid — and a same-uid process
  can turn the door on (edit the launch default, restart, arm the pair).
- NARROWING a record closes no connection — omit the key's coverage to cut
  in-flight work.
- A key whose upstream prompts a human should be granted to remote requesters
  only as a COUNTED record, and unsetting `serve_agent` is the immediate off
  switch.
- A use is spent at the verdict, so a lost reply consumes it, an on-path
  party can exhaust a counted budget, and recovery is a ceremony.
- A key covered only by a prompt-marked record is WITHHELD from a forwarding
  door's identities list (`ssh-add -l` shows fewer keys than the upstream
  holds).
- A live `IdentityAgent` line replaces your own agent for hosts named
  literally `*.mesh`, and NOT for a short alias when an `IdentityAgent` of
  yours (typically `Host *`) was obtained first — put the line in the alias
  block above it.
- The tenant enforces at EVERY posture, unlike the local door; the host door
  serves only once the owner ARMS it (an owner-issued User-bound capability
  pair, revocable like any other); this tenant is unsupported on Windows;
  `ForwardAgent yes` is replaced.

*Added at the gortyn/4.4 close (2026-09-20):*

- The host door's socket lives BESIDE the daemon's own socket, in its runtime
  directory (`proxenos-<uid>-agent.sock`), never under the state dir, and
  `enable --identity-agent` prints the path it wrote.
- **With `ssh_agent_forward_seat` set, proxd refuses to START unless that
  runtime directory is a private directory of its user and lexically outside
  the state directory** — set `XDG_RUNTIME_DIR` (or `TMPDIR`) for a daemon
  launched outside a login session (a system unit, sudo, cron), where the
  `/tmp` fallback is refused.
- A sandbox bind covering the daemon's runtime directory now WARNs at create,
  read-only included (N12's fourth hook) — that directory typically also
  holds your own ssh-agent socket and session bus.
- Switching the managed include between its comment and live variants needs
  `enable … --force`, and a forced regenerate says which way the line
  flipped — a bare `enable --force` would otherwise drop a live line
  silently. The path in that line is fixed at `enable` time, so re-run it if
  proxd's socket path changes, and regenerate WITHOUT the flag before
  unsetting the forward seat — OpenSSH does not fall back from a dangling
  `IdentityAgent` to your own agent (measured on two builds).
- A dialed `agent.*` row's `reason` no longer relays from a remote any of the
  five strings this seat's own door authors (`capability_denied`,
  `peer_unreachable`, `stream_lost`, `self_dial`,
  `unregistered_refusal_reason`), which record as
  `unregistered_refusal_reason`.
- `ListCapabilities` accepts a new `scope` value, `"user:live"`.

*Added at the gortyn/4.6 close (2026-09-23) — measured on the real fleet:*

- **Counted budgets work live.** Against a counted record of twenty,
  twenty forwarded signs were served and the twenty-first refused
  `budget_exhausted`, relayed to the dialer with the connection still up.
  There is no reset and no remaining-count read (`grant.allowed` carries
  `counted`, never `remaining`): a spent budget is renewed by a ceremony.
- **Revocation is an attributed close the dialer's log names.** When a grant
  set omits a forwarding record, or a snapshot drops the dialing seat, the
  key-holding seat closes the affected connection and releases no signature;
  the dialer logs `conn_closed … reason=peer_closed(code=2,
  reason="grant-revoked")` for an omission and `…reason="revoked"` for a
  detach. After an omission a stock client meets the key as WITHHELD from
  the identities list (publickey denied), never as a refused sign.

  > **Errata (2026-11-30, `docs/future/0120`).** The revocation bullet above
  > names two closes: `grant-revoked` for an omission, `revoked` for the
  > dialing seat's detach. Since e02de1da a key-holding seat that is itself
  > not a member at its own clock (its certificate lapsed, or the installed
  > set no longer binds it) retains nothing for any peer and labels each
  > close `revoked`, a membership loss, including one where a record was
  > also omitted. The dialer cannot tell from the reason alone whose
  > membership ended; a lapse is named in each side's lapse report, a
  > removal in neither. Left beside the unedited bullet because editing a
  > closed phase's PRD body rewrites the record of what that phase believed.

  > **Errata (2026-12-25, coordinator-roles part 1).** `revoked` is no longer
  > a membership loss alone. A key-holding seat that is a member but has lost
  > its own capability key retains nothing for any peer and closes with
  > `revoked` too, its grants still installed; its log says `keyless(local)`.
  > For a dialing seat that lost its key it says `keyless(peer)`.

- **Member certs are a 30-day constant** (`future/0130`): every ceremony
  re-mints every cert for 30 days, so a fleet lapses 30 days after its last
  ceremony — this fleet at 2026-10-23T20:41:00Z, with a certs-only ceremony
  owed by 2026-10-16. Under `on`, a lapse is a silent git outage in
  sandboxes.
- **The added latency, as measured** (G5 RETAINED, not ratified): at p95,
  forwarding added 5.5 ms over one LAN path round trip (median 2.1 ms); the
  end-to-end sign at the dialing host door was p50 7.4 ms / p95 10.6 ms
  against the key-holding seat's own 1.0 / 1.5 ms. A relayed path adds a
  relay round trip per agent message (the demo's on-tether login: ~360 ms
  each, through fsn1).
- **Forwarding is off at the close**: `serve_agent` is unset on every seat
  and no forwarding record is installed. Turning it on takes a ceremony
  naming the requester, `serve_agent` on the key-holding seat, and — for a
  host-side dialer — `ssh_agent_forward_seat` plus an owner arm.
- `proxenos-test-client query-audit` prints `presenting_endpoint_id` on both
  `agent.*` kinds.
- Known issue: `proxenos-ssh enable` writes under `$HOME`, while OpenSSH
  reads the passwd home's `~/.ssh` — run it with your own `HOME`
  (`future/0139`).

## The invariants delta (drafted 2026-09-17; lands with the build, final at 4.6)

`.claude/rules/mesh.md` gains, under the mesh section:
- The `proxenos/agent/1` tenant is BORN GATED: the key-holding seat's
  `ssh-signing` verdict is enforced at EVERY posture for a peer (a property
  of the requester type, never a posture read); the requester is resolved per
  request from the connection through the same membership snapshot the
  verdict uses, an expired requester cert refuses, and nothing on the wire
  names it; a seat dialing itself refuses; only raw agent-protocol messages
  cross and the key-holding seat is the sole authority parser.
- Agent connections sweep at KEY granularity (the key is recorded before
  upstream contact; the write-site guard is the control); one local
  connection ↔ one stream for life; `/1` is framed, never 0-RTT, publishes no
  directory string, and its attestation slot is must-ignore, seat-attested,
  never authority; refusal rows are budgeted per peer.

CLAUDE.md: the egress bullet gains its one exception — a recipe-declared,
tag-29-gated agent-forward door is a second, message-typed off-box path;
the grant-variant range reads **22–29**; the SSH-agent brokering
bullet gains "on the mesh tier attribution is the CONNECTION's"; the
`capability_denied` bullet keeps "single-sited" with both capabilities
checked at the one site, the forward check naming its target. The full rules
in `invariants.md` change alongside those headlines:

- The network-egress rule gains the SAME recipe-declared, tag-29-gated,
  message-typed agent-forward exception. Its claim that the egress proxy is
  the sole off-box path must not remain after the CLAUDE.md headline changes.
- The ALPN registry entry, the tag-29 paragraph in the §Capabilities tag map,
  and the message-field tag list gain the specified appends
  (`HarnessRecipeProto` 26, `AgentSocketMountProto` 2–3, the audit payload
  fields including explicit presence on both `suppressed` scalars).
- The factor-grant enforcement-posture and posture-collapse rules distinguish
  local signing from peer signing: the local door keeps its `off`/`audit`
  behavior; a `Requester::Peer` verdict enforces at EVERY posture and its
  retention never collapses to advisory keep (decision 4).
- Signing verdict attribution gains the mesh path's presenting endpoint
  (`GrantDeniedPayload.presenting_endpoint_id`); the local path still carries
  no endpoint. The stale-denial-only suppression rule gains this tenant's
  no-spend refusal budget per (peer or presenting endpoint, reason), with
  ALLOW and spent-request rows exempt; the local path's suppression behavior
  is unchanged (decision 8, P4-27).
- The `agent.*` paragraph gains the two reason sets' appends and the registered
  reason array; the capability-check rule records the ONE check site with
  no calling session (the host door, `CheckContext.calling_session = None`,
  its rows naming the owner user with no session — this line read
  "attributed `Requestor::Kernel`" until the gortyn/4.6 review, F-86) and that
  no issuance path exists without an
  issuing session (P4-49); the accept-loop rule gains the host door.

Counts unchanged: audit kinds 60, owner set 8, issued 7.

## License split

AGPL core (the adoption driver, with phase 3).

## Open decisions (owned)

Decisions 1–15 are locked. What remains is measurement, each with its owner:
the idle-timeout behaviour, the per-peer bounds, the pending-sign cap and the
refusal-row budget's numbers — 4.1's and 4.2's, each a number only after a
measurement; the demo's three seats and the Bitwarden prompt's own timeout —
4.4's and 4.6's with the operator; the G5 bracket — proposed at 4.3, ruled at
4.6.

*Amended 2026-09-21 (gortyn/4.4's residuals).* Both of 4.4's are decided. The
seats are named under Increment 2 (§Increments and gates). The Bitwarden
prompt's own timeout is ruled not a number this phase needs (decision 12's
ruling of the same date); its value stays unmeasured by that ruling.

*Amended 2026-09-23 (gortyn/4.6).* The last one is ruled: the G5 bracket is
RETAINED at `p95(added − path RTT) ≤ 5 ms`, measured on the real fleet at
5,482 µs (the gate rulings after the 4.6 close texts). No decision remains
open.

## Checkpoint

Keep/scale after G5/G6 on the real fleet: cross-seat sign ops, requesters,
deny counts by reason, latency distributions, path kinds. The phase-3 close
proved this door is exercised by deliberate work and by nothing else, so the
Checkpoint SCHEDULES its N (≥ 30 forwarded sign operations across both
dialing tiers inside 4.6's window) rather than waiting for one to accumulate.

*The ruling (2026-09-23, gortyn/4.6 — recorded, never gated; inputs in
`results/M4.6.jsonl` `derivation.legs.checkpoint` and the record's §The
Checkpoint).* **KEEP, do not scale yet.** The scheduled N is **40 forwarded
sign operations** against the floor of 30, twenty per dialing tier, in window
1 on 2026-09-23: the AVF tier (a sandbox on mac-dev, K = odin-dev in front of
a stock `ssh-agent`) served 20 of 20 at the key holder's `duration_us`
p50/p95 929 / 1,372 µs; the container tier (a sandbox on odin-dev, K′ =
mac-dev through Bitwarden at `on`) served 20 of 20 at 7,622 / 11,466 µs — the
upstream dominates, as phase 3 measured. **No denial in either tier.** Over
both 4.6 windows, including the demo's separate harvest, the two key-holding seats served **134 forwarded signs** —
odin-dev 113 for one requester (mac-dev), mac-dev 21 for one (odin-dev) —
with two denials, both scheduled (X's `no_matching_grant`, P4-55b; the
budget's `budget_exhausted`, P4-57a), and every one of the 134 belongs to a
scheduled leg. Path kinds are not read per tier: the tiers dialed over the
LAN, and `path_report` names no connection kind (future/0138). What that
decides: forwarding works on both dialing tiers and both key-holding seats
with no refusal the grants did not intend, and its latency is the upstream's,
so the live-factor-channel phase can build on it as it stands. What it does
NOT decide: whether forwarding should be a standing fleet capability —
ceremony B omitted every forwarding record by plan, and nothing forwarded
organically, so the phase-3 reading holds (this door is exercised by
deliberate work and by nothing else); nor any rate, budget or prompt-policy
question, for which forty scheduled signs over one key per record are no
sample.

## Terminal artifacts

By milestone. 4.1: the mesh `agent` module, the registry and kind appends,
the sweep clause and its tests, the idle-timeout record, `M4.1.jsonl`. 4.2:
the daemon handler, `serve_agent`, the audit fields and the registered reason
array, the refusal-row budget, the G6 rig, the code security review,
`M4.2.jsonl`. 4.3: tag 29, the recipe and spec fields, the forwarding door,
the client surfaces, the G5 baseline, `M4.3.jsonl`. 4.4: the host door and its
arm step, `enable --identity-agent`, the client docs with the three OpenSSH
probes, the arming-runbook pre-serve step, `M4.4.jsonl`. Fleet-ops: the
ceremony record (`results/M4-fleet-ops.md`, `transcripts/M4-ops-*`).
4.5: `M4.5.jsonl`. 4.6: `M4.6.jsonl` + `M4.6-real-fleet.md`, the joint demo
script and recording (the gortyn capstone, shared with phases 2 and 3), the
invariants delta, the close text, `0.27.0`.

*As built (2026-09-23, gortyn/4.6).* Every line above shipped, with these
additions the plan did not name. **4.1:** `MeshStream::reset` (a wire
violation is a transport RESET). **4.2:** the two-reviewer security round and
its thirteen fix commits, SR-1's `AGENT_UPSTREAM_CONNECTION_LIMIT`, the
measured refusal-row budget. **4.3:** the gate's desktop-app lane; **4.3a**,
the referenced evidence schema — `tools/evidence/` (build · validate ·
resolve), `results/evidence-registry.json`, the check in CI's `docs-tracker`
job and the pre-push hook. **4.4:** the relay gate narrowed to 36 reasons, the
host door moved beside the IPC socket (`agent_door_socket_path`) with N12's
fourth hook and the runtime-directory startup refusal, `ListCapabilities`
scope `"user:live"`. **4.5:** the restored refusal line-joins (#353). **The
fleet-ops window:** `results/M4-fleet-ops.md` + `transcripts/M4-ops-*`
(epoch 23 / seq 5). **The whole-branch review** (#359, 14 majors and 96
minors) and `future/0133`–`0137`. **4.6:** the test-client's
`presenting_endpoint_id` on both `agent.*` decoders; `tools/gortyn-m46/`
(the drivers, the askpass hold instrument `hold-agent.sh` with its
`hold-proxy.mjs` fallback, `run-m46.sh`, the validator with its 164-mutation
self-test, the `m46-selftest` and `m46-evidence` suites); the joint demo's
`demo.sh` + `demo-extract.mjs` and its asciinema recording; frigg's refresh
onto the generation layout (`transcripts/M4.6-frigg-refresh-*`) and its
reopened Checkpoint window (`M4.6-frigg-flip-*`); ceremonies A (epoch 24 /
seq 6) and B (epoch 25 / seq 7) with X's identity tombstoned;
`results/M4.6.jsonl` + `M4.6-real-fleet.md` + 145 transcripts; `future/0138`.

## References

[gortyn/phase-1](phase-1-capability-grant-model.md);
[gortyn/phase-2](phase-2-ssh-stream-bridge.md);
[gortyn/phase-3](phase-3-ssh-agent-brokering.md); the
[phase-4 threat-model review](phase-4-threat-model-review.md); ADR 0029
(decision 2's scheduled window); ADR 0031; ADR 0034; ADR 0035; ADR 0012 §2;
the [threat-model review](threat-model-review.md) G3 / N5 / N10;
`future/0065`, `future/0111`, `future/0114`, `future/0119`, `future/0120`;
OpenSSH `ForwardAgent` documentation; planning sessions 2026-09-04 and
2026-09-17.
