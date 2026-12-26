# PRD: coordinator roles (working name)

> **Status:** part 1 is built, parts 2 and 3 are not. DESIGN of 2026-11-14: three plans, each of
> which returns to the operator before anything of it is built. No code, ADR, invariant or rule
> file is edited by this track's design session: normative text appears here as **PROPOSED** text
> until the operator approves it by name.
> - **The first read** (§What a coordinator needs): written.
> - **Part 3, signed names:** a survey with options, written. **Deferred by the operator
>   (2026-11-14, `rr-signed-names-when-1`): no signed-names plan is written until after the release
>   work, and nothing of it is built before the public release.** One stance is recorded for
>   that later plan (`rr-signed-names-rename-1`), not an approval of any format: if it is built, a name
>   is renameable and a rename is a signing act, so the signed name always equals the phone's.
>   Who may hold the names is open. ADR 0030 decision 6 is unchanged.
> - **Part 1, the empty capability slot's one meaning:** the operator made nine picks among the
>   proposed options: A1-default with a stated answer, B1, D1, E1, F1 on-demand and G1
>   (`rr-coord-p1-a-1`, `rr-coord-p1-b-1`, `rr-coord-p1-d-1`, `rr-coord-p1-e-1`, `rr-coord-p1-f-1`, `rr-coord-p1-g-1`), then H1, I1 and J1 (`rr-coord-p1-h-1`, `rr-coord-p1-i-1`, `rr-coord-p1-j-1`); C stayed open then. The outside
>   reviewer read the fold of those picks and returned CLEAR after one fix round; in that last
>   read it applied one correction of its own. The operator approved the three normative texts
>   by name on 2026-11-15 (`rr-coord-p1-approve-1`): the invariant bullet, the rule-file headline and
>   the ADR 0020 amendment, with C's brackets open. The operator also accepted the close
>   reason's two renderings on 2026-11-15 (`rr-coord-p1-reason-render-1`); C was chosen
>   (`rr-coord-roles-c-1`), and the stage table's phone lines stay **PROPOSED** until their final
>   wording is approved (`rr-coord-p1-phone-lines-1`). All of part 1 is built: milestones 1 and 2
>   in #864 (see "Part 1 as built"), the rest in #1087 (see "The rest of part 1 as built").
> - **Part 2, the coordinator on by default:** not yet written. It goes for approval with the
>   results of a host spike this session writes and does not run.
> **Track name:** open; the operator may rename it and this directory.
> **Written by** the rr-coordinator-roles-design session (Fable 5.2) from three operator inputs
> of 2026-11-14 (`rr-keyless-c-1`, `rr-coord-default-1`): a direction for part 1, a direction for part 2, and a
> question for part 3. A direction is a target for a plan, not an approval of any text.
> **Read at** `origin/main` `09a8ab520ccc902b5b55761a3ba7d6ad454cd8ed`; the join design at
> `design/join-ceremony` `a56c544ae631a3412c6e8ec1e96bcc3950b2ca83`; the compose design at
> `design/phone-compose` `e42be891f867e418aaaec6a20e84fb0b3050edf1`. Line numbers are at those
> heads. A claim is a READ by this session unless it says GREP (a search, not a read) or UNREAD.

## What a coordinator needs from seats, and what seats dial members for

The first act of this track, done before any design. Part 1's rule depends on it.

**The answers.**

1. No coordinator dials a seat, and none needs a door on a seat. Everything a coordinator does
   with a seat rides the connection the seat dialled for `proxenos/coord/1`.
2. A seat dials a member for six protocols. Only `coord` is something a coordinator serves. As
   built, nothing gives a seat a reason to dial a relay's coordinator for anything else.
3. One candidate exception exists, on a design branch and not built: the join design's door in
   its form 2a (§The join design's door).

### By shape

| Shape | Coordinator required? | Who it is | What it needs from seats | Anything inbound on a seat? |
|---|---|---|---|---|
| Hosted relay that keeps a member list | Yes. Entitlement mode without a coordinator section refuses to start, because slots fill only through a publish (`crates/proxenos-agora/src/lib.rs` :105-116) | The relay box's agora: one endpoint that offers `proxenos/coord/1` only (:443-453) | To be a member of the mesh's snapshot, because a seat's admission hook also runs on its own dials (`crates/proxenos-ipc/src/transport.rs` :394-400, :425-446). One static coordinator entry on each seat: an endpoint id and a relay address, no address hints (`crates/proxenos-daemon/src/config.rs` :360-370). The seat's dialled connection: the first fetch binds the slot, then publish, directory publish and query (`crates/proxenos-mesh/src/coord_server.rs` :498-603). A seat's publish to fill or refresh the slot (`crates/proxenos-mesh/src/coordinator.rs` :339-358). No capability key is used on this path | No |
| Hosted relay, basic tier | None, by ADR 0028's amendment (decision 12, `docs/decisions/0028-relay-entitlement-and-subscription-tiering.md` :422-431, and :559-561): those boxes are relay-only and their meshes coordinate through a member's embedded coordinator or by members re-feeding each other. Not built at this head: agora's config has no such mode (`crates/proxenos-agora/src/config.rs` :77-142) | A seat with `serve_coordinator`, or nobody | As the LAN-only row | No |
| Self-hosted relay | No. Without a coordinator section, agora's member set changes only when its boot file is re-read on SIGHUP (`crates/proxenos-agora/src/lib.rs` :236-256) | agora's coordinator section (an ordinary member with its own injected transport key, `config.rs` :144-161), or a seat with `serve_coordinator` | For agora: as the first row. For a serving seat: nothing configured; other seats learn it from the directory's `coord` flag (`crates/proxenos-mesh/src/supervisor.rs` :2685-2766) | No for agora. A serving seat accepts `coord/1` from members; that is the role |
| LAN-only | No. Files plus a static peer list, or a serving seat, or agora with its relay section absent | As above | As above. A coordinator entry carries no address hint, so a LAN coordinator is found by mDNS (agora defaults it on, `config.rs` :157-160; the daemon defaults it off on macOS, `crates/proxenos-daemon/src/mesh.rs` :46) or through the static peer list | As above |

### Coordinator to seat

- agora binds the one protocol name (`crates/proxenos-agora/src/lib.rs` :186-202, :443-453) and
  uses its transport only to accept (`crates/proxenos-agora/src/coord.rs`, whole file). The
  crate has no dial call (GREP, after reading `lib.rs`, `coord.rs`, `relay.rs`, `main.rs`,
  `boot.rs` and `config.rs` in full; `access.rs`, `slots.rs`, `store.rs` beyond that search:
  UNREAD). Its other outbound traffic is its endpoint's own relay connection and the relay
  half's certificate issuance (`relay.rs` :36-46).
- agora publishes no directory entry about itself: the self-entry exists only in the daemon
  (`supervisor.rs` :2225, :5075). So no seat derives a dial to it; a seat reaches a relay's
  coordinator only through its static entry.
- **Notify** is a stream the coordinator opens on the seat-dialled connection
  (`coord_server.rs` :406-428, :635-653; the seat's side, `coordinator.rs` :248-266). It is not
  an inbound door, and a rule worded "refused at every door" must not be read to close it.
- A daemon that serves the embedded coordinator also runs the ordinary seat client. Its dials
  to other coordinators and to peers are the seat half of a keyed daemon, not a coordinator's
  need.

### Seat to member

Every dial goes through one of two transport calls (`transport.rs` :712-734, :824-842). Six
production sites call them and no other exists in the mesh, daemon, agora, ipc, pools, endpoint
or kernel crates (GREP for the call; each site or its caller then read, except where marked).

| Protocol | Site | Where the target comes from | What it asks of the member record |
|---|---|---|---|
| presence | `supervisor.rs` :2773-2860 | The static peer list, directory entries flagged `presence` that are members, and a serving seat's own directory (:2609-2652) | Membership of the endpoint id |
| coord | `coordinator.rs` :78-90 | The static coordinator entries, and directory entries flagged `coord` that are members (:2685-2766) | Membership |
| a2a | `crates/proxenos-mesh/src/a2a.rs` :385 (GREP); the mint, `supervisor.rs` :4172-4212 | A device id the caller names. The fleet puller names present peers flagged `inference` (`crates/proxenos-daemon/src/fleet.rs` :81-98) | The endpoint bound to that device id. The dialling seat needs its own key (:4179-4183) |
| inference | `crates/proxenos-mesh/src/inference.rs` :793 (GREP); `supervisor.rs` :3384-3411 | A device id, by the same mint | The same |
| ssh | `crates/proxenos-mesh/src/ssh.rs` :719 (GREP); `supervisor.rs` :3425-3474 | A device id from the dial door | The endpoint bound to it |
| agent | `crates/proxenos-mesh/src/agent.rs` :2074 (GREP); its event arm, `supervisor.rs` :3552 on: UNREAD | The configured key-holding seat, by device id | UNREAD |

No dial site reads the member's capability slot.

### What a seat serves, and what it knows about the caller

One accept loop feeds one registration point (`supervisor.rs` :5353-5369, :2875-3189). The
transport's hook has already asked whether the endpoint id is a member; registration asks again.

| Door | Offered when | Per-request check | A caller with no capability key, today |
|---|---|---|---|
| presence | Always | None | Served |
| a2a | Always, when the mesh is on (`crates/proxenos-daemon/src/main.rs` :1837-1841) | The request envelope, then the grant it wraps (`crates/proxenos-daemon/src/a2a.rs` :135-188). An issuer with no key is refused (`crates/proxenos-mesh-cert/src/envelope.rs` :422-428). The issuer is not tied to the connection | Refused as an issuer; served when it carries a keyed member's envelope |
| inference | `serve_inference` | The same envelope gate (`crates/proxenos-daemon/src/inference.rs` :273, GREP) | The same |
| ssh | `serve_ssh` | The dialer's name from the connection, then the admission grant (`crates/proxenos-daemon/src/ssh.rs` :222-240). Under the advisory posture an uncovered open is admitted (:441-451) | Served if a grant names it, or under the advisory posture |
| agent | `serve_agent` | The requester resolved from the connection, then the signing grant (`crates/proxenos-daemon/src/mesh_agent.rs` :551-563) | Served if a grant names it |
| coord | `serve_coordinator` | None, by ADR 0020 decision 4; membership only (`coord_server.rs` :379-397) | Served |

Three facts the plans carry:

- **"No key" is an empty slot in the installed snapshot** (`crates/proxenos-mesh-cert/src/lib.rs`
  :1999-2013). The membership set keeps the slot for each member (:1853-1862), but its public
  questions are membership, the device id of an endpoint, the endpoint of a device id and a
  certificate's expiry (:2085-2149); the per-member record is private to its crate (:2076). So
  no door, dial site, sweep clause or grant check can ask today whether a member has a key. The
  grant verifier's two member checks both ask for an endpoint
  (`crates/proxenos-grants/src/verify.rs` :430-433, :457-470).
- **A daemon with no capability key is an ordinary seat today.** It starts, logs that only its
  outbound a2a will refuse (`supervisor.rs` :4771-4792), serves whatever it is configured to
  serve, and is dialled. The fleet mesh was measured on 2026-11-15, not by this session: 5 of 5
  members keyed at epoch 2, by the spike's `dump_members`, which reads each certificate's
  capability slot, run on the installed snapshot; the other meshes are not yet measured.
- **Nothing closes a seat's live connection to a statically configured coordinator when that
  coordinator leaves the membership.** Coordinator client connections have no registry entry
  (`coordinator.rs` :24-28; `supervisor.rs` :5316-5345) and the sweep walks the registry
  (:2378-2397). A client derived from the directory is cancelled when its target leaves the set
  (:2716-2734); a static one runs until shutdown. What a removed coordinator can still send is
  snapshots, which the install gate verifies under the seat's own root, and directory rows,
  which are advisory, filtered by membership and capped (:3299-3339). A re-dial fails admission.
  Filed as an owed item (`owed/release-readiness/t13/92`); it is not this track's to fix.

### The join design's door

As planned on `design/join-ceremony` (`docs/prds/join-ceremony/README.md` :1193-1217,
:1383-1387 at that head). None of it is on `main`, and its form is the operator's to choose
after that track's relay builder runs both.

- **Who dials:** the join step, once, from a short-lived endpoint that keeps the seat's ordinary
  admission hook (:1208-1210, :1241). Not the running daemon.
- **Form 2a:** the door is a second endpoint on the relay box under the coordinator's identity.
  The dial is admitted because the coordinator is a member of the snapshot the machine has just
  verified. So it is a dial of a member with no capability key, for a second protocol.
- **Form 2b:** the door has a key of its own and is not a member. A rule about members with no
  key does not reach it.
- In both forms the coordinator dials nobody and a seat serves it nothing.

So the first read leaves two forms of part 1's rule, and picks neither:

- **With form 2b, or with no door:** a member with no capability key is refused at every door a
  seat serves, and a seat dials it for `proxenos/coord/1` only.
- **With form 2a:** the same, with the door's protocol named beside `proxenos/coord/1` on the
  dial side only. The serve side does not change.

Where the dial half is enforced decides whether the rule reaches the join step at all. Enforced
where the daemon derives and makes its dials, it never sees the join step's endpoint. Enforced
in the transport's admission hook, it binds every endpoint built through that seam, the join
step's included, and must then name the second protocol. The hook holds the connection and reads
only the remote id today (`transport.rs` :426-433). The transport library gives it more: the
negotiated protocol name and the dialling side after the handshake, and the target and protocol
name before an outgoing connect sends a packet (§Part 1, "What the transport gives the hook").

### Two texts that looked in conflict

Neither is edited.

- **"Relays are self-hosted only"** (`.claude/rules/mesh.md` :42) **against ADR 0028's hosted
  relay.** The headline compresses `docs/architecture/invariants.md` :4635-4637: production
  relays are an access-controlled `iroh-relay`, never an open relay, and the transport vendor's
  hosted relay is not a production path. It bars a third party's open relay; it does not bar a
  relay Proxenos hosts. ADR 0028 and `invariants.md` :5084 on are the current word on hosted
  relays, and the same rule file carries the hosted bullet (:84-85).
- **The comments on the epoch-0 window** (`coordinator.rs` :59-65;
  `crates/proxenos-mesh/src/relays.rs` :10-13). Both describe relay posture: before any
  snapshot is installed the relay ceiling is inactive, so a configured relay is bound and a
  relay hint is not stripped (`relays.rs` :51-68). Neither speaks of admission. With no
  snapshot the seat's set is empty and its hook refuses every peer; the hook's own comment says
  it runs on outgoing connections too (`transport.rs` :394-400). The one test read
  (:1428-1444) has an empty set on both ends, so it does not isolate the dial side. That half
  rests on reads, not on a run: the hook's comment, and the transport library's own text that
  the hook is called for incoming and outgoing connections alike (iroh 1.4.1, cached source,
  `src/endpoint/hooks.rs` :87-91; the one call site, `src/endpoint/connection.rs` :346-362).
  On that reading a seat with no snapshot reaches no coordinator, and the first snapshot
  arrives by file.

## Part 1: the empty capability slot gets one meaning

**PROPOSED, except part 1's three normative texts, which the operator approved by name on
2026-11-15 (`rr-coord-p1-approve-1`), and the close reason's two renderings, which the operator
accepted (`rr-coord-p1-reason-render-1`); C's brackets stay open.** The operator's direction
(`rr-keyless-c-1`): a member
with no capability key can do nothing except coordinate, and a keyed daemon that coordinates is
unchanged and does both. No request field, no schema change, no meaning for the reserved role
field. This plan is one design. The operator has picked six of its original seven choices
(`rr-coord-p1-a-1`, `rr-coord-p1-b-1`, `rr-coord-p1-d-1`, `rr-coord-p1-e-1`, `rr-coord-p1-f-1`, `rr-coord-p1-g-1`); C stays open. The picks select among the proposed options and are written
below as selected; the options not picked stay in §Choices, marked not selected. H, I and J
are new choices about incoming serving and outbound first use; the operator picked H1, I1 and
J1 (`rr-coord-p1-h-1`, `rr-coord-p1-i-1`, `rr-coord-p1-j-1`). The direction is that a forgotten step fails closed at both boundaries.

### Decision

A seat restricts a member whose installed certificate has an empty capability slot to
coordination: it refuses every connection that member dials to it, the coordinator protocol
included (B1), and dials it only for the coordinator protocol, plus the join door's protocol if
C selects it. The transport admission hook makes the initial connection decision on every
endpoint whose bind names no exemption (A1-default). A daemon that is itself keyless makes only
coordination dials, because the same hook refuses its others, and the sweep closes the
connections it dialled before (F1 on-demand, form 3). A grant denies an operation whose
enforcing seat or named peer is keyless (G1). H covers incoming task startup after that
decision (H1), I covers fresh service admission after an install (I1), and J covers outbound
first use (J1). A
handshake's answer alone cannot cover these later boundaries. The sites and pins below include
the outside review's source reads; nothing has been run.

**Warrant.** *Not a fix: a hardening rule. The serving order it closes is in every released
build and is live today for membership removal (§The warrant common to each answer in H-J). A
keyless member on a Production mesh is not producible by released tools: the released phone
requires a capability key for every member it signs
(`ios/ProxenosRoot/ProxenosRoot/CeremonyRequest.swift` :116-123, :167-170). One arrives only
with a signer that permits an empty slot.* Each close bundle through `0.31.0` serves a member
with no key as an ordinary member (§What a seat serves); nothing on `main` ends that.
*Who needs it:* outside testers on a Proxenos
relay, whose mesh names a relay coordinator they do not own as a member (an owed item gates
outside distribution on that coordinator's key; `owed/release-readiness/t13/85`); and the phone's review, whose
no-key line can say no more than seats enforce (the compose design's interim line,
`rr-keyless-f-3`). *What it commits to:* one invariant and its rule-file headline; one new
question on the membership set and a second, required question on the membership view
(in-process, no wire); a close reason with two renderings, one per keyless end (D1, and F's
form 3; the operator accepted the second rendering on 2026-11-15, `rr-coord-p1-reason-render-1`); a grant
denial reason (E1); and reason bytes under the existing close codes 1 and 2. No audit kind, no
close code, no wire tag or field, no protocol name, no config key, no migration, no certificate,
snapshot or request change.
H-J carry their own API and normative commitments below. None needs a new wire field, reason
string or audit kind.
*A stated consequence:* a daemon that runs as a seat with no capability key is an ordinary seat
today. Under this rule, peers whose installed view sees it keyless refuse new connections it
dials and dial it only for coordination (B1; C's list). A delayed incoming connection starts no
serving task until registration approves it against the current member list. Before admitting
each new request or independent service action on a connection it serves, a seat checks the
connected peer against its current member list and refuses a peer with no capability key or no
remaining membership. The sweep
closes supervised old connections; work admitted earlier may finish and its effects are not
undone. The daemon itself, once it runs the rule and installs that view, makes only
coordination dials (F1). The fleet mesh has no such member; the other meshes are unmeasured
(§The census).
*The cheapest alternative:* build nothing seat-side and keep the interim line. It leaves the
first read's four abilities intact: be served presence; open an SSH or agent stream where a
grant names it, or SSH under the advisory posture; carry a keyed member's request envelope over
its own admitted connection; and be served the coordinator protocol by a seat. The first three
conflict with the directed restriction; B1 closes the fourth as well.

**Data inventory.** No new data flow is introduced. The rule refuses new presence, a2a,
inference, SSH and agent connections to or from a peer the seat's installed view sees as
keyless, and coordinator connections that peer dials, and the install's sweep closes existing
ones. While a seat is itself keyless it dials no one except for coordination, and the sweep
closes the connections it dialled. Coordinator connections a seat dials to a keyless coordinator
still carry snapshot fetch and publish, directory publish and query, and Notify. In particular,
a seat still publishes its endpoint id, service flags and relay address to a keyless coordinator
(`coordinator.rs` :241-245, :281-295), and reads its directory (:367-382). Retention: unchanged
everywhere.

The install and sweep are separate from serving on other runtime workers. H-I bound incoming
startup and fresh service admission in those intervals; J bounds first use of an outgoing
connection. No option below undoes an effect already authorized before installation. The
specific residual for already-admitted work is stated with I and travels into disclosure.

**Custody.** No key material moves. The rule reads a public value, the capability slot of a
certificate in the installed snapshot.

**Approval surface.** No signed format changes and the phone signs nothing new. What changes is
what a signed empty slot MEANS on a seat that runs the rule, so the phone's no-key line is the
approval surface, and §What a review may claim bounds it. A composer cannot change the slot
without changing the row the approver sees: the compose design renders key presence on a new
member's row and refuses a key removal (`design/phone-compose` at `e42be891`, items 9 and 11).
Naming is untouched.

**Disclosure.** A changelog fragment at the build, under behaviour changes: a seat refuses every
connection a member it sees as keyless dials to it, and dials that member only for
coordination [C: or the join door]. For a daemon run as a keyless seat, once peers install that
view they refuse its new connections. On connections they serve, they check the connected peer
against their current member list before admitting each new request or independent service
action, such as a presence message or coordinator notification; they refuse a peer with no
capability key or no remaining membership. The sweep closes supervised old connections.
Once the daemon
installs that view itself it
makes only coordination dials and its sweep closes supervised connections it dialled earlier.
Work admitted earlier may finish and its effects are not undone. This scope is part of the
changelog and release notes. The entry names the fix
(provision a key and re-sign the member). It also states that a grant denies an operation whose
enforcing seat or named peer is keyless, so a keyless seat's own grant verdicts deny. The
release notes carry the same qualifications.

**Evidence.** One record, clause 3: the build's close cites discrimination proofs as panoptest
run ids (§Pins). Clause 1 does not apply: the pins use hermetic rigs and direct grant calls. The
census below is a clause-4 record only if the operator asks for it to be kept.

### What the transport gives the hook

Read in the cached source of the pinned transport library (iroh 1.4.1); read, not run.

- After the handshake, on incoming and outgoing connections alike, the hook is handed the
  connection (`src/endpoint/hooks.rs` :87-107; the one call site,
  `src/endpoint/connection.rs` :346-362). The connection gives the remote id, the negotiated
  protocol name and the side (:1155, :1167, :1221).
- Before an outgoing connect sends any packet, a second hook is handed the target and the
  protocol name and may refuse (`hooks.rs` :69-85; called at `src/endpoint.rs` :1121-1125).
- Proxenos's hook implements only the first and asks one question, membership of the remote id
  (`crates/proxenos-ipc/src/transport.rs` :367-380, :425-446). It is a required argument of
  every bind (:548 on), and a rebind reuses it (:459-468).

So one place can hold both halves of initial connection admission for every endpoint a seat
builds. It does not decide a later request on an already-admitted connection (§H-I).

### The rule, as normative text approved by name

For `docs/architecture/invariants.md`, §"Mesh coordinator & device identity", a new bullet,
written with the picked options (A1-default, B1, F1 on-demand, G1, H1, I1, J1;
`rr-coord-p1-a-1`, `rr-coord-p1-b-1`, `rr-coord-p1-f-1`, `rr-coord-p1-g-1`, `rr-coord-p1-h-1`, `rr-coord-p1-i-1`, `rr-coord-p1-j-1`). The C
brackets are present only if the join door takes form 2a. The operator approved this text by
name on 2026-11-15 (`rr-coord-p1-approve-1`), with the C brackets open; it enters its files at
milestone 4, not before.

> - **A member with no capability key coordinates and does nothing else.** A member whose
>   certificate in the installed snapshot carries an empty capability slot is a *keyless
>   member*. A seat (a) refuses every connection a keyless member dials to it, on every protocol
>   it offers, `proxenos/coord/1` included; (b) dials a keyless member for `proxenos/coord/1`
>   only [C: and for the join door's one protocol]; (c) closes, on the sweep that closes a
>   removed member's connections, every supervised connection whose peer has become keyless; and
>   (d) denies an operation when its enforcing seat or the peer the operation names is keyless.
>   A seat that is itself a keyless member dials for (b)'s protocols only and, on the same
>   sweep, closes every supervised connection it dialled. Outbound a2a connections are included
>   in (c)'s supervision; outgoing coordinator clients remain outside it. The transport
>   admission hook decides (a), (b) and the keyless seat's own dials, on the endpoint id, the
>   negotiated protocol, the dialling side and the seat's own installed slot. A handshake alone
>   licenses neither a serving task nor a later request. An ordinary seat's accepted connection
>   cannot start a serving task until registration returns the current predicate's positive
>   answer; ordinary serving APIs cannot bypass that handoff. On a seat, every fresh request or
>   independent protocol action requires a current carrier admission ordered against
>   installed-set publication; keyless or absent carriers receive no new admission, irrespective
>   of SSH enforcement posture. Work admitted before publication may still finish or have
>   effects; closing the connection does not roll them back. Agora's explicit policy retains its
>   existing admission. An ordinary seat dial yields no usable connection before current
>   registration's positive result, through a handoff ordinary callers cannot bypass; a missing
>   reply gives no permission. Outgoing coordinator clients use the explicit coordination-only
>   route. Every mesh endpoint carries the rule unless its bind names
>   an exemption, and every membership view states its answer to the rule's question: there is
>   no default answer. A stream a coordinator opens on a connection the seat dialled (Notify) is
>   not a connection to the seat and is unaffected. Keylessness is read from the installed
>   snapshot, never from a request, a directory entry or the peer; it marks no role and
>   identifies no coordinator. A keyed daemon keeps both its seat and coordinator roles. The
>   rule is the seat's: `proxenos-agora`'s coordinator endpoints state their exemption and keep
>   their existing membership, slot and entitlement conditions, with no new keylessness
>   restriction.

(a) is an initial connection refusal, not a claim that an install atomically cancels every
action on a previously admitted connection. Clause (d) describes the grant verdict. SSH audit
can turn that denial into an admission; I1 supplies a separate carrier boundary outside that
posture handling. No I answer adds a ban on serving a keyed caller merely because the local
seat is keyless. F's statement about local grant-gated service with enforcement on remains as
picked.

For `.claude/rules/mesh.md`, one headline under the same heading, with the same C brackets,
approved by name on 2026-11-15 (`rr-coord-p1-approve-1`):

> - A member with no capability key (an empty slot in the installed snapshot) is refused at
>   every door a seat serves, `proxenos/coord/1` included, and dialled for `proxenos/coord/1`
>   only [C: and the join door's one protocol]; a keyless seat itself dials for those only, and
>   its sweep closes what it dialled. The admission hook decides it on every endpoint whose bind
>   names no exemption, and every membership view states its answer. The sweep closes supervised
>   connections whose peer became keyless; outgoing coordinator clients survive. A grant denies
>   an operation when its enforcing seat or operation-named peer is keyless. agora names its
>   exemption; its admission is unchanged. Incoming service requires positive registration
>   through a mandatory handoff. A mandatory service boundary denies fresh admission to a
>   keyless or absent carrier; prior admissions are not undone. Ordinary outbound first use
>   requires positive registration through a mandatory handoff.

For ADR 0020, decision 4 (B1 is picked, so this sentence applies). Its sentence today
(`docs/decisions/0020-embedded-coordinator-serving-in-proxd.md` :114-119):

> Coord serving is membership-admission-gated ONLY — deliberately no capability envelope: coord
> frames distribute self-authenticating public artifacts and exercise no authority (consumers
> always re-verify against their own pinned root — H9; the a2a five-clause gate is not cloned).

gains one dated amendment after it, approved by name on 2026-11-15 (`rr-coord-p1-approve-1`), and
loses nothing:

> *Amended (the build's date, coordinator-roles/part-1):* on a seat, admission itself refuses a
> member with no capability key on every protocol, this one included, so the embedded
> coordinator serves keyed members; the standalone `proxenos-agora` serves every member, as
> before. No envelope is added. On a seat, every fresh request or independent protocol action
> requires a current carrier admission ordered against installed-set publication; keyless or
> absent carriers receive no new admission, irrespective of SSH enforcement posture. Work
> admitted before publication may still finish or have effects; closing the connection does
> not roll them back. Agora's explicit policy retains its existing admission.

The present source's entry membership check alone does not establish "serves keyed members"
after a key drop.

Two code comments gain a sentence and lose none: the hook's doc comment
(`transport.rs` :382-400) and the crate-level protocol table's `proxenos/coord/1` row
(`crates/proxenos-mesh/src/lib.rs` :44), which says every seat speaks the client side and would
add that a keyless member is dialled only for that protocol [C: and the join door's one
protocol]. The hook comment also names the keyless seat's own refusal and the named exemption.
Four comments that call the single-mesh gate membership-only change with it: the view trait's
"one method, one question" (`transport.rs` :356-366), the single set's impl (:372-375) and
`AdmissionHook::new` (:407-412), both "unchanged", and `bind_endpoint_view`'s note that
non-hosted agora stays on the other bind (`crates/proxenos-mesh/src/endpoint.rs` :53-58).

**The statements that admission is symmetric, swept and classified**
(`scripts/prose-grep.sh 'symmetric'` over `.claude/rules/mesh.md`,
`docs/architecture/invariants.md` and `CLAUDE.md`; nine hits). Three are about admission:
`mesh.md` :42 (the membership gate applies on the dial side too), `invariants.md` :4394-4397
(a mesh endpoint without the hook cannot be built) and :4633 (every production endpoint installs
the hook, dial side included). Each is **true as written under the rule**: the hook is still on
every endpoint and membership is still required in both directions. The rule adds a second
test whose answer depends on the side and the protocol for one class of member, and for the
seat itself when it is that class; the new bullet says so, and none of the three is edited.
The other six hits (`invariants.md` :1658, :2089, :4692, :4774, :4785, :4999) are about other
things.

### The sites, at `09a8ab52`

| Site | Today | Under the rule |
|---|---|---|
| The membership set, `crates/proxenos-mesh-cert/src/lib.rs` :2085-2149 | Four public questions; the record with the slot is crate-private (:2076) | One more public question: whether a member has a key. The hook and the sweep hold an endpoint id and the grant verifier holds a device id, so it must be answerable from either. In-process only |
| The membership view and the hook, `crates/proxenos-ipc/src/transport.rs` :367-380, :402-446 | A view answers one question, `admits(id)`. Two views exist: the single set (:376-380) and the hosted relay's slot registry (`crates/proxenos-agora/src/slots.rs` :868-872). No third implements the trait in the workspace or the spikes (GREP) | The view gains a second, required question with no default answer, so every view states its answer and a view added later that does not fails to compile. It takes the remote id, the protocol name, the side and the hook's own endpoint id (the bind holds the key, and a rebind keeps the same identity, :459-462). The single set answers by the rule, so the plain constructor (`AdmissionHook::new`, :413-415) carries it. The slot registry answers membership only, as `admits(id)` does. The hook asks the question after the handshake and, with the same predicate, before an outgoing connect. For the local half, the single set refuses every outgoing protocol but `coord/1` [C: and the join door's protocol] while the hook's own endpoint is a member with an empty slot; a local id absent from the set is not keyless |
| The seat's bind, `crates/proxenos-mesh/src/endpoint.rs` :32-51; `supervisor.rs` :4988-5006 | The seat and single-mesh agora call the same bind function over a set (`crates/proxenos-agora/src/lib.rs` :186-202). Every other caller of the plain constructor is a test, the hermetic-test bind (`endpoint.rs` :82-90, called only from tests) or a spike binary (GREP) | A1-default alone leaves the seat's call unchanged: the plain constructor carries the rule. agora's single-mesh call names its exemption through the view bind its hosted mode already uses (`endpoint.rs` :53-80), with a membership-only view. Its hosted admission bind (`lib.rs` :442-453) already states that policy. H1/J1 additionally change the bind's exposed handles in all these paths; their explicit exempt routes preserve agora's behavior |
| Registration, `supervisor.rs` :3053-3187 | Insert, start presence tasks and the incoming a2a, inference, coord, agent or SSH serving task, then close if the peer is not a member | Keep insert-then-check teardown and the full current predicate, including direction, protocol and the local slot. H1 requires the current predicate's positive result before any incoming serving task starts, through mandatory candidate promotion (pin 13); outgoing presence also keeps pin 12's start-after-check ordering. A delayed registration after peer key loss/removal or local key loss closes without a later sweep; coordinator clients never register. J1 requires positive registration before ordinary outbound usable handoff |
| Outbound a2a, `supervisor.rs` :4156-4163; `crates/proxenos-mesh/src/a2a.rs` :365-416 | Dials and pumps one request without a registry entry; closes on completion, not on the sweep. The outbound inference, SSH and agent legs already register as `WeDialed` (`inference.rs` :815; `supervisor.rs` :3412-3413; registration's `WeDialed` arms from :2927) | Register the outbound connection before opening its request stream, with acknowledgment of the current predicate (as SSH's fresh dial waits on registration's answer, `crates/proxenos-mesh/src/ssh.rs` :770; `supervisor.rs` :2874), watcher cleanup and the existing request-completion close. Registration today treats every a2a connection as one to serve (:2915-2926), so the outbound leg needs the `WeDialed` exemption the other outbound legs have. Its lifetime is then owned by the same sweep, including a handshake admitted before a key-dropping install |
| Outbound inference, `crates/proxenos-mesh/src/inference.rs` :814-831; `supervisor.rs` :3412-3413 | Queues `InferenceOutbound`, then opens and hands off its request stream without waiting for registration. The caller's own task sends the request (`inference.rs` :632-669), so it can use the connection while its registration is pending | Await registration's positive current-predicate acknowledgment before opening or handing off the stream, on SSH's existing pattern (`ssh.rs` :765-807). A refusal returns the existing unreachable answer without first use. A stopped supervisor or lost acknowledgment closes the candidate and returns without a stream; preserve request-completion close and watcher cleanup. Pin 12 holds registration across the local key-dropping install |
| The sweep's first clause, `supervisor.rs` :2379-2397 | Closes registered connections whose peer left the set. Outbound a2a and coordinator clients are both outside the registry today | Also closes one whose peer is keyless, incoming `coord/1` sessions included; the outbound-a2a row brings those connections into the registry. While the local installed slot is empty (F's form 3), it also closes every connection this seat dialled (`WeDialed`), with D's local-end reason: presence, a2a, inference, SSH and agent. The SSH and agent dial caches are these entries (`live_dialed_ssh` :4273-4280, `live_dialed_agent` :3820-3826), so they empty with it; calls in flight on them are cut. Connections a keyed peer dialled in stay. Outgoing coordinator clients remain unsupervised (`coordinator.rs` :24-28) and are permitted |
| Presence targets, `supervisor.rs` :2617-2646, :2787-2794, :2810-2814 | Members flagged `presence` | Keyed targets only, including the delayed pre-dial recheck. While the local seat's installed slot is empty, F1 also stops scheduling these dials. The hook would refuse them anyway (the next row); the scheduling rule stops a refused-dial loop, and pin 9 counts attempts before the hook so the hook cannot hide a missing suppression |
| On-demand dials, `supervisor.rs` :4135-4196 (a2a), :3384-3411 (inference), :3425-3474 (ssh), :3552-3663 (agent; its parked calls retry from the settle arm, :3629-3663) | Resolve a device id to an endpoint; SSH and agent may reuse a registered connection; agent also parks and later retries calls | A keyless target is refused by the before-connect hook. While the local slot is empty, the same hook refuses every attempt these entries make, from whichever leg makes it: all four reach the transport's two dial calls, which connect through before-connect (§F, "Where F1 on-demand's refusal lives"). No local guard is added at the four entries or at the cache reads: a cache hit never connects, so the hook cannot see it, and the sweep row's local clause empties the SSH and agent dial caches at the install, so their reads (:3445, :3572, :3651) find nothing. A refusal reaches each caller as its existing unreachable answer (D1) |
| Coordinator clients, `supervisor.rs` :2685-2766, :5326-5345 | Dial static and derived coordinators | A keyless target remains allowed for this protocol, and the hook allows a keyless seat's own `coord/1` dials. F1 retains static clients and stops directory-derived clients while the local member is keyless; that is scheduling, since the hook cannot tell the two apart |
| Local F1 transitions, `supervisor.rs` :2191-2217, :2685-2860 | Installs refresh relay/directory state; no local-slot scheduling rule exists | F1's background scheduling reads the current installed slot at startup and every later install, cancels suppressed work, and re-enables it when the local member becomes keyed; delayed attempts recheck before dialing. The hook, the sweep and registration read the installed set at each decision, so the on-demand half has nothing to re-enable and no startup-only latch. Pin 9 covers the background half, pins 10-12 the on-demand half |
| The grant verifier's gates, `crates/proxenos-grants/src/verify.rs` :430-433, :457-470, :682-706 | The local seat and the operation-named peer must be members | G1 adds key presence to those shared helpers, read from the current verdict/read snapshot, not only at grant installation: snapshot epoch and grant sequence advance separately. Pin 7 covers the local seat and operation peer |
| The grants crate's other seat check, `verify.rs` :1276-1333; the kernel's verdict, retention, signing-read and local-approval entries, `crates/proxenos-kernel/src/grant_plane.rs` :635-950 | The paths delegate to the shared member helpers, candidate walk or both (read in the outside review). `covered`, `verify.rs` :1146-1162, uses the same two member helpers | Apply G1 consistently to every path: no coverage, signing admission or allowance from an operation whose enforcing seat or named peer is keyless, the post-answer recheck (:1091) included. Diagnostic reads may explain a denial but may not turn it into coverage. Pin 7 exercises these entries directly |
| The doors, `crates/proxenos-daemon/src/{a2a,inference,ssh,mesh_agent}.rs`; `coord_server.rs` :379-449 | Each resolves or verifies per request, but those gates do not all name the carrier; SSH audit may accept a grant denial | Initial forbidden connections never reach the doors. The incoming table below identifies the old-connection gaps; I1 supplies the service boundary, including a carrier check distinct from issuer verification and from SSH's advisory grant handling |
| Incoming handoff, `supervisor.rs` :3094-3187; transport return seams, `transport.rs` :295-306, :712-718 | Usable handles can start serving before registration checks them | H1 changes the return/registration types. H1 adds mandatory positive handoff and pin 13 |
| Fresh service admission, mesh `a2a.rs` :216-220, `inference.rs` :389-446, `coord_server.rs` :399-449, `agent.rs` :1251-1255, :1437-1469, `ssh.rs` :383-405, `keepalive.rs` :154-187 | Workers continue between the installed-set swap and sweep close | I1 gates dispatch. The boundary includes coord Notify and presence sends, and precedes SSH's posture handling. Pin 14 isolates it |
| Outbound first-use handoff, transport seams above; five legs in §F | Ordinary raw connections can be used without a registrar's answer | J1 uses candidates. J1 makes registration mandatory before first use. Pin 15 covers its boundary and the named coordinator/agora routes |

Not touched: the relay's access control, every wire format, the phone. agora's two coordinator
endpoints keep today's admission, and each now states it: the single-mesh bind names its
exemption and the slot registry answers membership only. Their code is edited; their behaviour
is not.

**Incoming service: two different intervals** (read against `09a8ab52`, not run).
Registration starts the five serving tasks at `supervisor.rs` :3094-3174 before its current-set
check at :3176-3187. The runtime is multi-threaded (`daemon/src/main.rs` :105-108). An install
swaps the set and releases its write lock (:1778-1781); its subsequent same-loop sweep
(:1884, :3267-3272, :3280-3283) does not stop workers in the meantime.

The table describes the picked A-G scope, including G1 and fix 2's presence ordering, before
H-J. "Current" means the request actually reads the new set; a previously cloned set is not
refreshed by installation. In (i), admission was under N and registration is delivered after
N+1; in (ii), registration succeeded under N and a worker acts after N+1's swap but before
close. Both key drop and membership removal are considered.

| Incoming leg | (i) Admission to registration's check | (ii) Install to sweep close |
|---|---|---|
| a2a | Task may start first. The loop clones the set and passes the carrier separately (`mesh/src/a2a.rs` :216-220); `daemon/src/a2a.rs` :149 verifies the issuer. No carrier key or membership check: a keyless or removed carrier can present another keyed issuer's valid envelope | The same gap on a live connection; a fresh current-set clone does not tie issuer to carrier. An already-invoked handler is awaited without transport-close cancellation (:220) |
| Inference | Same premature task start. Body collection precedes the set clone and handler (`mesh/src/inference.rs` :389-446); `daemon/src/inference.rs` :273 checks the issuer, not carrier | The same carrier gap for a new request. The reset probe (:450-455) can cancel work after close but cannot prevent a handler starting before close, and completion can race reset |
| Coord on a seat | Entry checks membership (`coord_server.rs` :392-397): an already-removed peer is denied, a member that became keyless passes. Neither prevents task startup | Entry/epoch checks are membership-only (:400-417). A selected request arm reads and dispatches outside the watch select (:430-449). Fetch, snapshot Publish and DirQuery lack a current carrier test (:744-788); DirPublish checks membership/about-self (:301-309), not key presence. Even removal can cross the read/dispatch boundary |
| Agent, all postures | Task and handler may start first. Open resolves the connection peer and denies a missing member, naming error or no current naming record (`daemon/src/mesh_agent.rs` :557-614). G1 denies a keyless peer when that read uses N+1; no advisory collapse | Each message reads after acquiring its turn (`mesh/src/agent.rs` :1437-1469) and resolves the carrier again (`daemon/src/mesh_agent.rs` :876-949). G1 denies N+1 reads. An old read can still act; a sign additionally waits for the supervisor's key-record acknowledgment (:1183-1205), which cannot run between install and its same-loop sweep, but may already have returned |
| SSH, off | Task may start first. Per-stream read resolves the carrier (`mesh/src/ssh.rs` :383-405); membership removal denies, and G1 adds keylessness denial. The off posture does not turn this denial into acceptance (`daemon/src/ssh.rs` :224, :441-457) | Current-set admission denies; an old-clone admission may finish. An accepted stream becomes a raw splice (`mesh/src/ssh.rs` :466-468), with no subsequent per-request check |
| SSH, audit | Same task-start gap. Audit converts a denied admission to acceptance when the destination exists (`daemon/src/ssh.rs` :230-240, :441-451), including member removal and G1's keylessness denial | A new admission using N+1 can still be accepted until close. G1 alone cannot close this window; any carrier restriction must precede the advisory collapse. Existing raw streams have the same residual as off |
| SSH, on | Same task-start gap; current-set removal and G1 keylessness checks deny as in off | Current-set admission denies; old admissions and raw splices have the same residual as off |
| Presence attendant | Fix 2 moves it and the pinger after the registration check, closing the current ordering gap. An omitted ordering step in future code still fails open | The attendant answers each Ping without a set/key check (`keepalive.rs` :154-187); the pinger also sends independently (:61-103). Neither G1 nor an envelope gate applies. A usable registered handle alone does not close this interval |

**The warrant common to each answer in H-J.** Each answer below incorporates these facts;
its own warrant names its sites, consumers and permanent mechanism.

- **Released state:** the install and serving order above is in released builds through `0.31.0`
  (`supervisor.rs` :1766-1781). A released phone signs a snapshot that removes a member, so the
  removal case exists today. It does not sign one that empties a member's slot: decoding a
  request requires a capability key for every existing and new member
  (`ios/ProxenosRoot/ProxenosRoot/CeremonyRequest.swift` :116-123, :167-170, checked at :651,
  :676). The verifier accepts an empty slot as "no key" (`mesh-cert/src/lib.rs` :1999-2013) and
  the shipped `MeshRoot` mint tolerates one but forces the `dev_software` provenance label
  (:1250-1269). Production rejects that label and unknown ones; it accepts the `se` and
  `strongbox` claims without checking custody (:1449-1452, :1742-1749; the software-signer
  source test at :3293-3305 is read, not run). The dev tool's provisioning keys every
  certificate (`spikes/iroh-mesh/src/bin/mesh_root.rs` :668-692). Another root-authorized signer
  must permit the empty slot AND supply an accepted self-attested provenance claim; the
  released phone does not permit the slot. This check fails closed on rejected or unknown
  labels, not on an inaccurate accepted custody claim: Production's label test is not proof
  of hardware custody. Removal already exercises the membership race; the proposed key rule
  adds the retained-member case. J also
  covers loss of the local slot while a previously admitted outgoing connection awaits
  registration. A local id absent from the set is not a keyless member under F; J does not
  silently add a local-absence rule. Actual occurrence and both interval lengths are
  **unmeasured**.
- **What using the window needs:** a connection admitted under the earlier view and work
  scheduled across the boundary. For a2a/inference, the carrier must possess an unexpired,
  correctly signed envelope addressed to this seat with a sufficient wrapped grant from an
  issuer still keyed in the verifier's view. The issuer, its delegate, a collaborating member,
  or someone holding copied/leaked application bytes can hold one; coordinator membership
  alone does not reveal encrypted requests or provide an envelope. The carrier cannot forge
  one by having no key. Its own old envelope fails if the new view removes that issuer or
  its key; another keyed issuer's envelope does not (`envelope.rs` :409-471). There is no
  one-use ledger. Normal audit envelopes last 24 hours, pool envelopes 120 seconds and
  inference envelopes 300 seconds (`mesh/src/a2a.rs` :285-324; `inference.rs` :625).
  The verifier permits at most seven days, allows issue time up to 120 seconds ahead, and
  refuses at expiry (`envelope.rs` :57-91, :271-289, :462-468). Inference checks once at
  admission; an admitted generation can outlive expiry. None of these TTLs measures the race.
- **Other doors:** coord fetch/query and about-self directory publish need no envelope;
  successful snapshot publish needs valid newer root-signed bytes. SSH needs a configured
  destination and, except under audit, a passing grant; agent needs naming/coverage and its
  per-operation gates. Presence needs a valid Ping. H counts premature task starts even
  when these later checks refuse. I counts fresh service admission separately from them.
  For J, ordinary local gates must pass; a signing key can remain loaded after the signed
  slot is emptied. First-use pins use a reachable keyed target retaining the earlier view.
- **Who needs it:** seats receiving these protocols, callers using ordinary outgoing legs,
  their service implementers, and the phone review whose wording depends on the rule. Agora
  and coordinator-client maintainers consume the exemption paths, not a new restriction.
- **Permanent common terms:** no answer adds a wire field, protocol, config key, close code,
  reason string or audit kind. D1's two close renderings and E1 remain as picked. Refused
  candidates close through existing teardown; service refusal closes without inventing a
  protocol denial frame or service-refusal audit kind. Existing close logging/audit remains.
  Each answer changes the proposed invariant/headline
  as specified below, and I qualifies ADR 0020's proposed amendment. The phone disclosure
  and stage table take the same boundary. No new retained data or key custody is introduced.
- **The transport signatures: an API change; the operator confirmed the documents'
  status.** No phase document or invariant prints `MeshTransport`'s signatures. The
  byzantion/phase-1 PRD and `invariants.md` :4622 name the seam without them (`CLAUDE.md`
  :132-133 makes signatures in the phase docs normative). The accepted spike records them "as a
  design note for production" (`docs/spikes/iroh-mesh-transport.md` :144-164), and production
  already differs from that note (`transport.rs` :295-306 takes dial hints and no accept
  protocol). ADR 0015 :122-129 records graduation, not the signatures. A candidate return is a
  public API change across the workspace's callers, with unchanged wire bytes, and its normative
  commitment includes the selected answer's invariant sentence. This plan reads the spike's note
  and ADR 0015 as records, not normative signatures; the operator confirmed that neither needs
  an amendment by name (`rr-coord-p1-adr0015-1`). A broker can retain the low-level seam,
  but must document and enforce its new seat-facing contract. No answer assumes that merely
  calling the old seam "internal" makes it inaccessible.
  J5/J6 keep the dial return types and commit to stream methods yielding no stream while
  pending or denied: J5 refuses pending calls with an existing local error, while J6 awaits approval.

### Pins, and how each is proved to discriminate

Transport and lifecycle pins use the hermetic loopback rig (`supervisor.rs` :5442 on); grant
pins invoke the verifier and its reads directly, so a transport refusal cannot hide a missing
grant check. Each proof is a panoptest `discriminate` run of a named splice, cited by run id in
the build's close text. None is Linux-only.

A remote dial may return a connection handle before the seat's rejection arrives
(`transport.rs` :1775-1785). Pins 1 and 6 assert what the receiving seat yields and serves;
they allow either a peer-side dial error or a returned handle subsequently closed with code 1.
Each tested ALPN is enabled, with a keyed positive control. C's join cases run only if C
selects the join protocol, and the close text says which.

| # | Pin | The splice that must turn it red |
|---|---|---|
| 1 | For each incoming protocol, `coord/1` included, the seat transport never yields a keyless member's connection and no handler receives a request. A keyed member's `coord/1` connection is the positive control: it connects and fetches | The seat view answers membership only |
| 2 | Both `dial` and `dial_with_relay` refuse a keyless target before an attempt reaches it, except `coord/1` and C's join protocol if selected. The coordinator positive control connects and fetches; the selected join exception also has a positive case. A reachable raw target offering the tested ALPN counts `Endpoint::accept()` yielding `Incoming`, before awaiting its handshake, while driven concurrently; the forbidden count stays zero | Remove before-connect: the count becomes nonzero while after-handshake still fails the dial. Remove that check too: the dial connects. Remove a selected protocol exception: its positive case fails |
| 3 | Keyed at N, keyless at N+1: registered connections close at installation, incoming coordinator sessions and a held outbound a2a request included, each with the peer end of D's reason and, on the wire, code 2 with `revoked`. For registration, hold a connection admitted under N, install N+1, then deliver its registration event and assert closure before any later sweep. An outgoing coordinator client survives | Remove the sweep's keyless test for the connection-first case; separately remove registration's recheck for the delayed-registration case. For held outbound a2a under J1, splice private promotion/handoff to allow use without registry insertion, so the request starts at N but evades the N+1 sweep. A caller-only omission that cannot yield stream access is separate API evidence |
| 4 | A keyless coordinator's Notify still reaches the seat over the seat-dialled connection, and the seat re-fetches | The hook refuses the outgoing `coord/1` dial to a keyless member |
| 5 | agora admits an otherwise admitted keyless member on its coordinator door in both modes: the single-mesh set and the hosted slot registry, with the required slot/entitlement fixture | Remove the single-mesh bind's named exemption, so it carries the plain constructor's rule; separately make the slot registry answer by the seat's rule. Each mode then refuses: a forgotten exemption fails closed, and this pin shows it |
| 6 | A keyless endpoint carrying a keyed member's valid envelope on a2a is never yielded by the receiving seat's transport, and the handler serves no request | As pin 1; keep a valid envelope and keyed carrier control so issuer verification cannot mask the splice |
| 7 | Direct grant calls deny a keyless operation-named peer and a keyless enforcing seat, with grant installation before and after the key-dropping snapshot. Check verdict, retention, signing reads and local approval/recheck. A grant listing keyed caller T and unrelated keyless K still covers T | The shared member helpers ask membership only |
| 8 | After rebind, repeat the transport-level forbidden incoming assertion, both outgoing dial counters from pins 1 and 2, and pin 10's local refusal. Registration's eventual refusal cannot satisfy this pin | Give the rebind recipe a membership-only hook: transport yields the forbidden incoming connection or an outgoing attempt counter becomes nonzero |
| 9 | With the local member keyless, automatic presence and directory-derived coordinator attempts stop; static coordinator attempts remain. Restore its signed key without restart: automatic scheduling resumes. Drop it again: pending delayed work is suppressed. Count the seat's own attempts at before-connect, refused ones included, not the targets' incoming attempts: the hook's local refusal would hide a missing suppression there | Bypass local-slot suppression at scheduling and actual-attempt boundaries; separately freeze the shared decision at startup. For the held-work case bypass cancellation and its final recheck together, so neither masks the missing suppression. The attempt counts or restoration check turn red |
| 10 | While the local installed slot is empty, a2a, inference, SSH and agent calls with otherwise valid inputs reach no keyed target: a fresh call; one already scheduled across the key-dropping install; SSH's fallback fresh dial; and an agent call parked behind a cold flight that fails after the install, retried from the settle arm. The signing key stays loaded, so the missing-key mint check cannot mask the hook. The keyless seat's own `coord/1` dial to a keyed target connects and fetches (the positive control). If C selects the join protocol, its own dial on that protocol also connects to a keyed target offering it. Restoring the signed key without restart allows attempts | Remove the local test from before-connect only: the targets' incoming counts become nonzero while after-handshake still fails the dial. Remove it there too: the dial connects. If C selects the join protocol, remove only the local-keylessness exception for it: that positive case fails |
| 11 | Keyed at N with live dialled presence, SSH, agent and inference connections and a held outbound a2a request to keyed T, which keeps view N so it cannot close them first; install N+1 with the local slot empty. Each closes at installation with the local end of D's reason, and T reads code 2 with the local-case bytes, not `revoked`. A new SSH call and a new agent call then open no stream on T, and their fresh dials are refused by the hook. A connection T dialled in survives, and so does the seat's outgoing coordinator client. Restoring the signed key without restart lets new dials through | Remove the sweep's local clause: the cached SSH and agent connections survive and T accepts a stream on them; the held a2a request completes. Separately, render the peer end for the local close: the reason assertions fail |
| 12 | Complete the outgoing handshake while keyed at N; hold registration across the N+1 install that empties the local slot, with keyed T retaining N. Presence closes at registration and starts neither pinger nor attendant; SSH through its cache selection gets no connection. For a2a and inference, no request stream opens or reaches T's handler while registration is held or after it refuses. Observe before any later sweep, and keep a keyed positive control for each leg | Remove registration's local recheck: the connection registers and SSH serves the call on it. For a2a and inference separately, under J1 move private promotion/handoff early. Keep the predicate and late close held: T receives a request before release. For outgoing presence, move its task starts before the check; if J1 protects the required usable handle, also release that private handle early |
| 13 | On a multi-thread runtime admit under N, hold registration, install N+1 dropping the peer's key or membership, then deliver registration. Count starts of every incoming serving task, presence included, before any protocol-local gate. None starts while approval is pending or after refusal; keyed controls start. H1 also proves the ordinary API cannot yield a usable handle without approval | H1: move the production promotion/handoff before the held predicate, inside its private implementation. Hold the predicate until the instrumented task has had a turn; the start counter, not traffic or a later handler gate, turns red |
| 14 | On a multi-thread runtime register under N, then hold sweep after installing peer key drop/removal at N+1 and submit new work on that connection. Count handler/dispatch entry and independent sends. Exercise every row of the incoming table, SSH's three postures, agent open and subsequent messages, an existing presence Ping stream, coord requests and Notify. The gate must read after the swap; a separate held old-admission control documents what may finish | I1: bypass only the common carrier admission before producing the proof. Keep the hook, registration, G1 and later close; the isolation fixtures below prevent them hiding the splice |
| 15 | On a multi-thread runtime complete each ordinary outgoing handshake under N; hold registration across local key loss, and separately peer key loss/removal, at N+1. Count successful stream creation, stream handoffs, caller application bytes and presence I/O task starts before and after refusal; all remain zero. Test lost acknowledgment/shutdown too, plus keyed controls and named coordinator/agora paths | J1: move production promotion/handoff before the held predicate inside its private implementation. T permits use and retains N; observation before release ensures the late close cannot mask it |

Pin 12 counts presence task starts at their spawn sites; eventual wire silence cannot hide
the wrong order. For a2a and inference, hold the registration event through a bounded
observation window before releasing it; no request may reach T's handler in that window or
after registration refuses. Under J1, bypassing the caller's wait alone cannot grant stream
access: use the private promotion/handoff splice in the row for runtime discrimination, with
API rejection as separate evidence. Registration's predicate stays intact and the late close
remains held.

Pins 10-12 use keyed, reachable targets with membership-only admission and an incoming-attempt
counter, so a target's own refusal cannot hide an attempt; pin 9 counts at the seat for the
reason its row gives. Pins 10-12 replace the posed plan's four per-protocol pins (11-14), which
stay with form 1 in §F; the posed background pin (10) remains, as pin 9. Inputs pass the
existing local gates. The keyless-to-keyed control checks scheduling under the restored slot; it
does not require an external service or device.

Pins 13-15 are specifications, not tests run in this review. Candidate answers also need a
compile-fail API check: an ordinary seat caller cannot open/accept streams on a candidate,
promote it without the registrar, or obtain raw transport/endpoint access. Their runtime
splices target the selected private boundary; merely deleting a caller's wait may fail
compilation rather than demonstrate the predicate. That is structural evidence, not the
runtime proof.

Pin 14 holds complete requests before their admission point, not just before stream accept:
frame/body reads can cross an install. Envelope fixtures use another still-keyed issuer and
correct audience/grant. Coord removal holds the selected request arm after read and before
dispatch, so the epoch-watch branch cannot mask it; test key drop as well. Agent/SSH use
counting permissive handlers before their own gates, with separate real-handler controls
(especially SSH audit); G1 must not mask a missing outer check. Presence uses an already-open
Ping stream and counts Pongs; an independent pinger/Notify case counts sends. For malformed
inference input, no denial frame is sent before admission; for already-admitted inference,
progress/output belongs to the old-work control. All timing is barrier-controlled; no duration
of either production window has been measured.

For Notify's removal case, hold the task after its old-view membership survivor check
(`coord_server.rs` :413) and before the new send-admission boundary, then install; otherwise
the existing check can mask a missing new guard.

### Choices: nine picked; C open

The operator picked A1-default with a stated answer, B1, D1, E1, F1 on-demand and G1
(`rr-coord-p1-a-1`, `rr-coord-p1-b-1`, `rr-coord-p1-d-1`, `rr-coord-p1-e-1`, `rr-coord-p1-f-1`, `rr-coord-p1-g-1`), and H1, I1 and J1 (`rr-coord-p1-h-1`, `rr-coord-p1-i-1`, `rr-coord-p1-j-1`); C stays open. Each option not
picked stays below as posed, marked **not selected** with its ruling's id. A pick
selects among the proposed options; the text written with it is still **PROPOSED**, except
part 1's three normative texts, which the operator approved by name (`rr-coord-p1-approve-1`), and the
close reason's two renderings, which the operator accepted (`rr-coord-p1-reason-render-1`). One
standing rule from the operator, recorded with A, is
how the options are weighed here: a change needed to make the rule correct by construction is
not a drawback before there are customers, so churn in tests, call sites or a neighbouring
component is not listed against an option. What is said instead is which way a forgotten step
fails.

H-J below evaluate the incoming and outgoing ordering gaps. They carry no recommendation in
this PRD. Ordering-only and stated-window answers remain visible even though their forgotten
step fails open and therefore does not meet the operator's direction.

References in the preserved option bodies to the spike-note/ADR 0015 question describe the
question as posed; the common warrant records its resolution, and neither document needs an
amendment by name.

**A. Where the rule is decided.**
*A1, in the admission hook (the text above).* One predicate, both directions; a door or dial
site added later is covered without knowing the rule exists. The hook has no audit edge (the
transport and mesh crates take none by design), so a refusal is a log line and a close, not an
audit row. A1 has two forms, and the difference is which endpoints carry the rule without
anyone remembering to ask for it:

- *A1-default, selected (`rr-coord-p1-a-1`): the plain constructor carries the rule,* and
  agora's single-mesh bind names its exemption. Every endpoint anyone builds carries the rule
  unless it says otherwise. A forgotten step fails closed: an endpoint that should be exempt
  and is not refuses keyless members, and pin 5 shows it for agora. With the pick, one step the
  posed text lacked: the view's second question has no default answer. Posed with a default
  (membership only), a view type added later would have been fail-open under either A1 form;
  required, every view states its answer, the single set by the rule and the slot registry by
  membership only (§The sites).
- *A1-seat, not selected (`rr-coord-p1-a-1`): the seat's bind requires the seat's view.* The
  mesh crate gains a bind for seats that takes a view type only the seat rule constructs, and
  the daemon's one bind call (`supervisor.rs` :4988-5006) uses it. The existing bind functions
  and the plain constructor over a set stay membership-only. What this does NOT cover: an
  endpoint someone builds for a seat with the plain constructor, the join design's join step
  included. A forgotten step fails open: an endpoint that should carry the rule and does not
  admits keyless members.

*A2, at the daemon's sites, not selected (`rr-coord-p1-a-1`):* the six dial sites,
registration and the sweep each test it. It can write audit rows, and it leaves agora's code
path visibly untouched. A forgotten step fails open: eight sites that must each remember, no
cover for an endpoint the daemon does not build (the join step), and a refused connection has
completed its handshake and been registered by the transport first.

**B. A keyless member that dials a seat's own coordinator door.**
*B1, selected (`rr-coord-p1-b-1`): refused, like every other door.* Nothing built needs it: a
relay's coordinator never dials, and coordinators do not talk to each other. A keyless daemon
that serves the coordinator is still kept current by the keyed seats that dial it, which
re-feed it when it is behind (`coordinator.rs` :339-358), on the next successful poll by a
current seat that reaches it. That is not a wall-clock bound: a request's read has no exchange
deadline (:391-394). A seat dials it only if it can find it: through a static coordinator entry
naming it, or through a directory row it published on a coordinator that admits it and that the
seat also polls. With neither, nobody dials it and it has only its file. B1 keeps the rule one
sentence: a seat accepts nothing a keyless member starts.

*B2, not selected (`rr-coord-p1-b-1`): admitted for that one protocol.* A keyless daemon could
then also pull from seats and publish into a seat's install gate and directory. The artifacts
are self-verifying; it adds a coordination exception and lets a keyless member put a directory
entry on a seat. **B2 would also have exempted these incoming coordinator sessions from the
keyless sweep**, including a session whose peer changes from keyed to keyless. They would have
remained registered and closed on membership removal as before. This follows from B2, not a
separate choice: accepted coordinator sessions enter the registry (`supervisor.rs` :2883-2884,
:3053-3063, :3113-3129), so an admission-only exception would last until the next sweep.
Clauses (a) and (c), the headline, the registration and sweep rows, pins 1, 3 and 6, and the
stage claims would have carried the exception, and pin 5's agora-refusal splice would have
changed because incoming coordinator admission would be the same on both personas.

**C. The dial side's protocol list (open).** `proxenos/coord/1` alone, or with the join door's
protocol beside it. This is not chosen here: it follows the join door's form, which the operator
picks after that track's first relay run. With form 2a, the join step's endpoint carries the
rule by default (A1-default), so the hook must name the second protocol or that dial is refused.
With form 2b the list stays one name. The chosen list is used in clause (b), the keyless seat's
own dials, the headline, the added code comments, the view row, pins 2 and 10 and the stage
claims.

**D. How a refusal and a close are told to the operator.**
*D1, selected (`rr-coord-p1-d-1`): one new close reason, and the handshake refusal's own reason
bytes.* The sweep's close of a connection whose peer became keyless carries its own reason in
the `conn_closed` and `presence_changed` lines (an append-only reason set,
`crates/proxenos-mesh/src/presence.rs` :22-48), because "revoked" would be false of a member
still in the set. A refused handshake stays the existing debug line; a refused on-demand dial
stays the existing unreachable answer. On the wire: the sweep's close reuses close code 2 and
its reason bytes, so the peer learns it is out and not why (the coordinator server's stated
rule for its own revoked close, `coord_server.rs` :95-104), and the documented close-code table
gains no row. The hook's reject keeps code 1; its reason bytes today say the endpoint is not in
the mesh membership (`transport.rs` :439-442), which is false of a keyless member, so that case
sends its own reason bytes. Close reasons are informational and never trust-bearing
(`crates/proxenos-mesh/src/lib.rs` :50).

*With F's form 3, the reason says which end is keyless.* Form 3 also closes, on the sweep, the
connections a seat dialled when the seat itself becomes keyless. Their peer is keyed, so a
reason read as "the peer is keyless" would be false. **Accepted by the operator
(`rr-coord-p1-reason-render-1`):** the one new reason is one
variant with an end field, on the precedent of the peer-closed reason's fields (`presence.rs`
:38-45), rendering two strings, `keyless(peer)` and `keyless(local)`. On the wire the peer case
keeps code 2 with `revoked`. The local case sends code 2 with its own reason bytes, which say
the dialling seat has no capability key and so are true for a keyed receiver, on the precedent
of the grant-revoked close (code 2, distinct bytes, `presence.rs` :200-206). No close code and
no table row is added. The keyless seat's own refusal after an outgoing handshake sends code 1
with bytes of the same meaning; refused before connect, it sends nothing. This form was a
process call inside the operator's form-3 pick (`rr-coord-p1-f-2`); the operator accepted it on
2026-11-15 (`rr-coord-p1-reason-render-1`), knowing that its second rendering is a second permanent string
beyond D1's one. Why the accurate form: under D the operator kept an accurate reason, and a keyless
close signals a key removal signed outside the phone's flow; a line that hides which end
defeats that. *Not selected (`rr-coord-p1-reason-render-1`):* one neutral string true of both ends (for
example `keyless_end`). It stays one string, and the line no longer says which end; the
line's `direction` field does not tell it either.

*D2, not selected (`rr-coord-p1-d-1`): nothing new;* the close is reported as revoked.
Zero strings, one false statement per event. *D3, not selected (`rr-coord-p1-d-1`): typed
answers at the doors that dial* (the SSH dial door, the agent door, the a2a callers): a clearer
message for a person who names a keyless member, with new refusal strings in three registries.
It can be added later, when someone hits it.

**E. The grant verdict's reason.**
*E1, selected (`rr-coord-p1-e-1`): one new denial reason,* used for a keyless local seat and a
keyless named peer. Accurate, and it ripples: the reason enum (16 today,
`crates/proxenos-grants/src/verify.rs` :238-256), the audit crate's two reason registries and
their documented counts (`crates/proxenos-audit/src/lib.rs` :641, :731; "36 accepted of the
45", :721), the SSH dial door's list of reasons a target can author, and a generator table.
Each count is checked by a test, so a forgotten registry fails a test; the ripple's size is
**unmeasured**. *E2, not selected (`rr-coord-p1-e-1`): reuse the two not-a-member reasons.* No
registry moves, and the audit row says a member is not a member. Under A1 a new forbidden
connection is refused before reaching the grant gate. In the baseline and under I5, the
peer-denial arm can still run on an old connection: the set's lock is released before the sweep
(`supervisor.rs` :1778-1788, :3267-3272), and request tasks read the current set independently
(`crates/proxenos-mesh/src/ssh.rs` :383-405; `crates/proxenos-mesh/src/agent.rs` :1249-1255).
This is a source-read interleaving, not a measured row. Under I1-I4 the outer carrier boundary
denies the now-keyless SSH/agent carrier before its handler; a proof or decision issued under
N carries N's snapshot instead. E1 remains needed for direct grant consumers and for the
keyless enforcing-seat case.

**F. What a daemon does when it is itself the keyless member.**
*F1, restrict its own dialling while keyless, and say so at start.* Its presence dials would be
refused by every seat running the rule that sees it as keyless, and re-dial on backoff. Under B1
its coordinator dials to seats are refused too: the coordinator entries the daemon learns today
come from serving seats, since agora publishes no entry. Both F1 scopes suppress presence and
directory-derived coordinator dials while this member's installed slot is empty, retain
statically configured coordinator clients, and leave coordinator serving available if
configured. A static entry is an operator-selected target, not proof it will admit this daemon.

- **F1-background, not selected (`rr-coord-p1-f-1`): automatic background dials only.**
  On-demand a2a, inference, SSH and agent calls keep their existing local gates. A keyed target
  passes the outgoing peer predicate, so a keyless daemon may attempt a dial that the target
  refuses. This scope makes no promise that the daemon dials only coordinators.
- **F1 on-demand, selected (`rr-coord-p1-f-1`): on-demand dials too.** While the local member
  is keyless, a2a (`supervisor.rs` :4135-4163; shared mint :4172-4211), inference
  (:3384-3411), SSH (:3425-3474) and agent (:3552-3663) make no attempt, with the existing
  unreachable answer under D1. Its sweep closes supervised connections it dialled earlier;
  J separately governs ordinary outbound first use, including connections still awaiting
  registration, and fresh service at a peer follows that peer's installed view and selected I
  boundary. Work admitted earlier may finish and its effects are not
  undone. A pre-install decision cannot license a later dial. As posed, this was four entry
  guards
  (before mint, cache and flight selection) plus a recheck before each actual attempt from
  spawned, delayed, parked or fallback legs, with the question whether the before-connect hook
  could carry it in one place instead. The check and the form picked follow. Only this F1
  scope says the daemon dials only its statically configured coordinators.

**Where F1 on-demand's refusal lives** (checked against the code at `09a8ab52` and the cached
iroh 1.4.1 source; read, not run).

- *Every attempt passes before-connect.* All four entries attempt through the transport's two
  dial calls (`a2a.rs` :383-392; `inference.rs` :789-798; `ssh.rs` :717-722; `agent.rs`
  :2070-2078). Both call iroh's `connect` (`transport.rs` :728-732, :836-840), which calls
  `connect_with_opts` (iroh `src/endpoint.rs` :1066-1075), which runs before-connect before any
  packet is sent and returns a local rejection (:1121-1125). So a spawned, delayed, parked or
  fallback leg needs no recheck of its own: agent's settle arm dials through `agent::dial`
  (`supervisor.rs` :3646-3660), and SSH's cached path falls through to a fresh dial when the
  cached exchange fails (`ssh.rs` :696-716). The refusal comes back as a dial error
  (`MeshError::Dial`), which every leg already maps to `A2aCallError::Unreachable` (`a2a.rs`
  :389-392; `inference.rs` :801-803; `ssh.rs` :723-727; `agent.rs` :2081-2084): the existing
  unreachable answer.
- *A cache hit never connects.* SSH and agent first select a registered connection to the peer
  (`supervisor.rs` :3445, :3572, and agent's settle arm again at :3651, through
  `live_dialed_ssh` :4273-4280 and `live_dialed_agent` :3820-3826) and open a stream on it,
  so before-connect never runs for that call. The case needs a seat that goes from keyed to
  keyless while holding connections it dialled; a seat keyless from its start never holds such
  a cached non-coordination connection, because the boot install comes first and the hook
  refuses that dial. A dial admitted just before the key-dropping install, whose registration
  lands after it, is the same transition.
- *a2a and inference have no cache.* They mint their envelope before the dial (`mint_for_peer`,
  :4172-4211). With no entry guard, a keyless daemon whose signing key is still loaded mints
  an envelope that never leaves the seat.
- *Registration's selectors need nothing of their own.* `select_dialed_ssh` (:4356) and
  `select_dialed_agent` (:3839) act on a candidate that already passed the hook, so its
  attempt predates the key loss.

**First use of each outbound leg** (source at `09a8ab52`; the ordering changes are proposed):

| Leg | Does first use wait for registration's positive answer today? | Under form 3, before J's handoff |
|---|---|---|
| Presence | No acknowledgment channel: the dial transfers the connection through `Event::Dialed` (`supervisor.rs` :2840-2846, :3196-3201). Registration inserts it, but spawns its pinger and attendant (:3053-3085) before the current-set check (:3176-3187). The pinger can send immediately (`keepalive.rs` :61-79, :91-103) | Complete the current-predicate check before starting those I/O tasks. A refused registration starts neither; no new channel or entry guard. Pin 12 checks the ordering |
| a2a | No: it opens and sends without registration (`a2a.rs` :383-415) | The outbound-a2a row adds registration and waits for its positive acknowledgment before opening the request stream; pin 12 also isolates that wait |
| Inference | No: queueing the event is not acknowledgment (`inference.rs` :814-831); the caller's separate pump then writes (:632-669) | The outbound-inference row adds the positive acknowledgment before stream open or handoff; pin 12 checks it |
| SSH | Yes for a fresh leg: it waits for selection/registration and refuses a negative answer before opening (`ssh.rs` :739-741, :765-807; `supervisor.rs` :4378-4379) | Keep that wait. A cache hit already holds a registered connection; the local sweep closes it |
| Agent | Yes for a fresh leg: it waits for selection/registration before opening (`agent.rs` :2092-2094, :2115-2156; `supervisor.rs` :3853-3854) | Keep that wait, including fresh legs from parked retries. A cache hit already holds a registered connection; the local sweep closes it |

An install and its sweep serialize supervisor events, not the independent dial and request
tasks. A queued registration therefore cannot license first use: a2a and inference wait for
its positive result, and presence starts its I/O only after that same check inside registration.
The incoming table describes the A-G baseline from the serving side: presence is already ordered
there, and H1 adds mandatory positive registration before all incoming serving-task starts.
J1/J2 make positive
registration mandatory through usable-handle handoff; J5/J6 require private registration
approval before stream use even if a caller omits its wait; J3/J4 retain an ordering obligation
that a future leg can omit. Neither
table treats a positive result under N as a fresh decision under N+1 (§I's old-work boundary).

So the one-place form holds for every attempt and not for a cache hit. Three forms were put to
the operator, each with the way a forgotten step fails:

- **Form 3, hook and close, selected (`rr-coord-p1-f-2`).** The hook's local test refuses every
  attempt but C's list while the local installed slot is empty. While it is empty, the sweep
  closes every supervised connection this seat dialled, and registration closes one admitted
  before the key-dropping install whose registration lands after it: the same two places the
  peer rule edits (§The sites). The dial caches are those registry entries, so they empty by
  construction. Every install source sweeps in the same loop step as its install (the tick,
  `supervisor.rs` :1884; a coordinator snapshot, :3267-3272; a publish, :3280-3283), before
  any later call event is handled by that loop. The first-use ordering above also keeps an
  earlier dial task from using a connection while registration is pending. No guard sits at
  the four entries or the cache reads. A forgotten step fails closed for any dial, future
  protocols and legs included, which meets the hook, and for any future registry-backed cache,
  which the sweep empties. It fails open in one place: a future outbound leg that skips
  registration, or uses its connection before registration's positive result, can still use,
  after the transition, a connection it opened while the seat was keyed, until registration
  (if any) closes it; new dials still meet the hook. So each leg must keep first use after
  registration's positive result. It cuts calls in flight on those connections at the
  transition, and its close reason says which end (D). Pins 10-12.
- **Form 1, the posed four guards, not selected (`rr-coord-p1-f-2`).** A local-slot guard at each
  entry before mint, cache and flight selection, and a recheck before each actual attempt from
  spawned, delayed, parked or fallback legs. Its pins were one per protocol: a2a, inference,
  SSH (entry, and a delayed or fallback fresh dial) and agent (fresh, and a call parked behind a
  cold flight released after the install), each with the signing key loaded and a restoration
  half; each splice removes that protocol's guard and recheck, and the target's attempt counter
  rises. A forgotten guard or recheck, or a future protocol, fails open: the keyless daemon
  dials.
- **Form 2, hook and cache checks, not selected (`rr-coord-p1-f-2`).** The same hook, plus a
  local-slot check at the three cache reads (:3445, :3572, :3651). No new strings, no cut. Any
  dial fails closed; a future cache read that skips the check fails open, on a connection opened
  while keyed. This plan's first draft of form 2 missed :3651, which is that failure. Its pins
  were the hook pin (10) and a cache pin whose splices remove each cache check.

The form-3 pick and its fail-direction statement above stand. **J answers that stated fail-open
place (J1 is picked)**, not a replacement for form 3; H covers its incoming analogue.

**F1 follows the installed slot, not a once-at-startup latch.** Background scheduling
re-evaluates at startup and every later install; it cancels suppressed work when the local
member becomes keyless and resumes normal scheduling when it becomes keyed. A delayed attempt
reads the live state before dialing. The hook, the sweep and registration read the installed set
at each decision, so the on-demand half has nothing to re-enable. No restart or new grant
sequence is required to remove F1's suppression; ordinary admission and grant checks still
apply. Pin 9 and the restoration halves of pins 10 and 11 cover this. At the transition to
keyless, calls in flight on connections this seat dialled are cut by the sweep that follows the
install; peers that install the same view make the same cut on their side (clause (c)).
Requests on connections the seat did not dial stay governed by the admission, verdict and sweep
boundaries.

*F2, not selected (`rr-coord-p1-f-1`): no local scheduling special case.* The keyless daemon can
keep retrying presence dials to keyed seats, and coordinator dials to seats under B1. These are
its refused loops, not loops on both ends: keyed peers filter it out of presence targets, and
may successfully dial its coordinator if it serves one. Under B2 the daemon's coordinator dials
to seats can succeed. With coordinators on by default (part 2), more seats advertise that
protocol.

Under G1 a keyless enforcing seat's grant verdicts deny, so with grant enforcement on its
sandboxes lose grant-gated operations. The narrower reading posed here, that the rule stops at
the mesh and a keyless seat's local verdicts stand, was not selected (`rr-coord-p1-g-1`).

**G. Whether keylessness restricts an operation or the whole grant.**
A grant may name several peers (`binding.rs` :111-142), while today's check asks only about the
operation's peer (`verify.rs` :457-470).

- *G1, selected (`rr-coord-p1-g-1`): operation-level* (posed as the outside reviewer's
  recommendation). Deny an operation when its enforcing seat or operation-named peer is
  keyless. A grant naming keyed T and keyless K can still authorize T on a keyed seat.
  Strengthen the shared member helpers, including the retention/signing-read/local-approval
  consumers, and use pin 7. The clause (d), headline ending and stage text above and below say
  exactly this. Consequence: the same signed grant can remain useful for its keyed members; "a
  grant naming a keyless member authorizes nothing" would be false and is not G1's claim.
- *G2, not selected (`rr-coord-p1-g-1`): whole-grant.* A grant naming any keyless member
  authorizes nothing, even for its other, keyed peers. Its clause (d) would have read
  "authorizes nothing under a grant that names any keyless member, in its enforcing-seat field
  or a peer list, even when the current operation names a different, keyed peer" (that grant
  ineligible, not the whole grant set), and its headline ending "A grant naming any keyless
  member authorizes nothing, including for its keyed peers." In addition to the operation
  gates, it checks each decoded candidate record in the candidate walk (`verify.rs` :508-560,
  which checks class, enforcing seat and subject and does not check other peers a binding
  names): its enforcing-seat UUID and the binding's dialer/requester UUID lists (`binding.rs`
  :111-142). A self-requester bit refers to the enforcing seat; inference bindings add no peer
  UUID. Other strings such as users and host-key fingerprints are not member names. An absent
  unrelated UUID is not a keyless member; existing absence checks still apply to the enforcing
  seat and operation peer. Exclude only the affected record, continue to other grants, and
  spend nothing from it. The shared exclusion reaches standing verdicts, retention, signing
  reads, allowances, local approval and the post-answer recheck (:1091). Expired bindings
  remain diagnostics only; an excluded record may explain a denial but supplies no coverage or
  signing admission. Recompute from each current snapshot: restoring the key can restore the
  same grant without a new grant sequence. E1 would report keylessness for that record, and a
  rejected candidate must not hide another eligible grant. Its own pin: keyed S and acting
  peer T, grant G naming T and K; dropping K's key makes G unable to authorize T, over SSH and
  signing, a self-signing allowance that also names K, retention and signing reads; excluded G
  spends nothing; a separate clean grant still authorizes; restoring K's key restores G without
  changing grant sequence; both snapshot/grant install orders. Its splice removes only the
  per-grant eligibility check, leaving the operation gates intact.

G2 can withdraw a grant from a keyed caller solely because it also lists another member. That
was the consequence posed beside the operator's direction that a keyed daemon is unchanged,
which stays as ruled; G1 was picked.

**H. Incoming task startup after a handshake.**
This is interval (i) for every incoming row, even where a later grant check denies the work.
The common warrant above supplies the released-state, credential and timing facts for each
answer. The positive result must use the installed predicate, not the handshake's saved answer.
H is necessary even with I: denying a request later does not undo an incorrectly started task.

- **H1, selected (`rr-coord-p1-h-1`): an accepted candidate becomes usable only at positive
  registration.** `accept` returns a
  candidate with identity/protocol/side/close access but no stream methods. Registration alone
  promotes an ordinary seat candidate after its current check; serving entry points take only
  the usable handle. It is not enough to put a new name around `MeshConn`: no public raw
  extraction, `Deref`, general promotion or raw-endpoint getter may bypass it (`transport.rs`
  :698-699 exposes an endpoint today). **Warrant:** the common released transition needs this
  for all incoming service starters. Size by sites: the transport accept return seam, the raw
  endpoint exposure, the seat accept handoff, registration's promotion and six protocol starters
  (presence includes both tasks), their signatures/fixtures, and the named exception routes
  below. The return types change the transport seam's public API, and may amend the spike's note
  and ADR 0015 if the operator confirms they need it (see the common warrant); add H's
  invariant/headline sentence below. Wire/reasons/audit use the common terms. Consumers are
  ordinary seat accept/serve callers and the shared transport's other accept callers. J1
  separately covers the two dial returns. Omitted registration or a missing positive answer
  leaves an unusable candidate: **fails closed**. H4 leaves the released race; H3's ordering
  fixes today's sites but leaves a future omission open. Milestone 2 builds this boundary and
  pin 13; milestone 4 records its API and normative amendments. It does not protect an
  already-promoted handle in interval (ii).
- **H2, not selected (`rr-coord-p1-h-1`): a private seat connection broker owns acceptance and
  startup.** Keep the low-level
  accept return type, but only the broker owns raw seat transport and raw accepted handles.
  It calls registration and starts serving only after a positive answer. Ordinary serving
  callers cannot take a raw `MeshTransport`, construct a usable seat handle, or get the raw
  endpoint; new/unregistered service routes are denied. The default seat bind supplies this
  restricted accept interface; its dial interface is separately governed by J. Low-level
  access is confined to its implementation and explicitly
  exempt routes, not merely discouraged by documentation.
  **Warrant:** same released state and incoming consumers as H1. Size by sites: seat bind and
  ownership boundary, accept/event handoff, registration/start dispatch, six protocol starters
  and their fixtures, raw getter/constructor access, and exception routes. The low-level accept
  signature can stay, but its documentation must identify the new mandatory seat-facing
  API and restricted raw access; H's invariant/headline is the same. No wire/reason/audit
  change. Missing caller registration cannot skip the broker: **fails closed**. A broker
  returning a raw handle before approval would not be this answer. H3/H4 leave the omission
  open. Milestones 2 and 4 build/document it; pin 13's early-release splice tests the broker.
- **H3, not selected (`rr-coord-p1-h-1`): order every serving-task start after the check, with
  pins and no type boundary.**
  **Warrant:** same released state and consumers; size by sites is registration's five other
  protocol starts plus the existing presence ordering and pin 13's six fixtures. It retains
  the accept signature and common wire/reason/audit terms; J governs the dial signatures.
  H's normative sentence
  becomes an obligation at every starter, not a structural assertion. Milestone 2 moves the
  starts; milestone 4 records that obligation. It fixes all listed interval-(i) sites, but a
  future starter with a raw handle can forget the order: **fails open on omission**. H4 does
  not even correct the current starts. This answer alone does not meet the operator's direction.
- **H4, not selected (`rr-coord-p1-h-1`): retain the current window and state it.**
  **Warrant:** same released state, credentials and unmeasured timing; the current later gates
  give exactly the incoming table's partial protection. No new code sites or API mechanism;
  the affected consumers are all incoming services and the phone's claim. Wire/reasons/audit
  stay as picked. Replace the proposed boundary with: "On a connection admitted before a
  membership change, serving tasks may start before registration applies the new predicate."
  Put that sentence in the invariant, headline, disclosure and stage qualifiers, and qualify
  the proposed ADR sentence for coord. Milestone 4 records the limit; no zero-start pin is
  claimed. **Fails open**, both at existing starts and on a forgotten future step, and does
  not meet the direction. H1/H2 are the structural alternatives; H3 repairs known ordering.

For **H1 or H2**, the invariant sentence is: "An ordinary seat's accepted
connection cannot start a serving task until registration returns the current predicate's
positive answer; ordinary serving APIs cannot bypass that handoff." The headline adds:
"Incoming service requires positive registration through a mandatory handoff." H3 replaces
"cannot" with "must not" and omits the structural clause; its headline says "Every incoming
starter must wait for positive registration." The task-start counter in pin 13 is needed in
all three, independently of I's handler gate.

**The named routes for H1/H2 and J1/J2/J5/J6.** An outgoing coordinator client remains unsupervised
(`coordinator.rs` :24-28, :148-156). Its dedicated route permits only outgoing `coord/1`
[C: and a separately named join-protocol route if C selects one], checks the current applicable
predicate and offers no general candidate promotion or guarded-object approval. Single-mesh
and hosted agora accept
through explicitly exempt persona-bound routes (`agora/src/coord.rs` :70-79, :122-129);
hosted routing needs its first stream to resolve a slot. They retain their existing membership,
slot and entitlement checks. No default exemption, no ordinary seat path to an agora
promotion or approval. Missing an exemption fails closed; pins 4/5 and 13/15 check the
permitted paths. Each structural design must cover the successor endpoint on rebind. Keeping a public raw constructor or
getter usable by an ordinary seat would invalidate their structural claim. H and J may share
one candidate or broker implementation; mixed answers must keep one sealed promotion/ownership
boundary, not expose a raw escape between them. H1 changes only the accept return and J1 only
the two dial returns, so either can be picked without imposing the other. H2/J2 own their
respective raw directions; any interface exposed for an ordering/window answer in the other
direction cannot accept, promote or extract a handle in the protected direction. An outbound
raw handle cannot construct an approved incoming handle, or the reverse. Thus all mixed
answers remain possible without a generic promotion. Count shared sites once at sizing.

J5/J6 instead return a guarded outgoing object before approval; neither its stream methods nor
that object return proves H's no-task-start property. With H1, accept still returns an incoming
candidate; with H2, the incoming broker still owns startup. Neither may obtain an approved
incoming handle from a guarded outgoing one or expose its raw inner connection. H3 still
requires each incoming starter to wait; H4 still leaves its incoming startup window. Thus each
H answer can combine with either guarded-return answer without selecting another H answer.
The outgoing presence pinger and attendant also keep fix 2's explicit start-after-check order;
J5/J6 guard their I/O but cannot themselves prevent those tasks from starting.

**I. Fresh incoming service admission across installation.**
This is interval (ii). A candidate, a positive registration, or checking only
`accept_stream()` does not solve it: a worker can already hold decoded bytes at the swap.
The guard must name the connection's **carrier**, even where the request has a different
issuer, and must be outside SSH's off/audit/on grant posture. Coord must take an explicit
seat-or-agora policy from its caller; a default membership-only policy would fail open on a
forgotten seat argument. Single-mesh agora shares `serve_conn`; hosted agora's routed path
keeps its per-request slot admission (`coord_server.rs` :676-683).
For each I answer, the shared dispatch API has an explicit exempt adapter for each agora
mode. It retains the existing check locations and semantics, not an added seat-style
per-request key/member recheck; a proof for that persona cannot authorize a seat handler.
The new current-carrier boundary below is the seat's.

**The boundary each fail-closed answer below promises:** admission of one request or one
independent protocol action is ordered against installed-set publication. Its decision checks
the carrier and captures the same current snapshot for the handler; it cannot take a snapshot
before the swap and authorize it afterward as a new admission. A private proof issued under N
is an admission under N, even if the handler executes later. Proofs are request-specific and
not reusable session permission. Previously admitted work may finish or produce effects until
close, and some effects survive close: a2a awaits its handler; raw SSH bytes have no per-request
gate; agent's prior spend/audit is not rolled back (`agent.rs` :1515-1521); inference completion
can race its reset. A prior positive outbound handoff can likewise precede an install; the
sweep closes it but does not retroactively withdraw bytes already sent. No answer promises
"no effect after install" or retracts work already admitted.

The sites for a **service boundary** are a2a handler invocation; inference invocation and
pre-handler error responses; coord dispatch and Notify emission; agent open and each subsequent
message; SSH stream admission before `admit`; and presence's Pong and independent Ping sends.
These are six protocol families, with multiple boundaries inside inference, coord, agent and
presence. A progress frame or response belonging to an already-admitted request uses that
request's admission, not a fresh connection-wide license. Decode may read bounded input before
admission but may not serve an application response before it. Keyed positives and both agora
modes retain their old behavior. Incoming service on a keyless *local* seat from a keyed peer
still follows the selected direction and G1; I adds no unselected local-serving ban.

- **I1, selected (`rr-coord-p1-i-1`): mandatory admission proof at service dispatch, using the
  installed-set lock.** A
  sealed common dispatcher acquires the installed-set read lock, checks the current carrier
  predicate and captures its snapshot, then issues a private one-request/action proof before
  releasing the lock. Install's write lock orders the two decisions. Production handler/send
  entry points require that proof; no raw handler entry, arbitrary-set constructor or
  unregistered protocol route can skip it. Decode and execution remain asynchronous outside
  the lock. The proof's issuance, not an arbitrary later side effect, is the admission point.
  **Warrant:** the common released state and possession requirements apply; consumers are all
  six service families, their handler implementers and both coord personas. Size by sites:
  one sealed admission API and its install-lock contract, each service boundary listed above,
  handler/session signatures and fixtures, and the two agora callers/policies. Public service
  APIs gain the proof contract; low-level transport trait returns need not change unless H/J
  choose that. Normative commitments are I's sentence and ADR qualification below, plus the
  existing common wire/reason/audit terms. Omitting proof acquisition or registering a new
  route without policy **fails closed**. A freely constructible token or optional wrapper
  would not. I4's local checks leave omission open; I5 leaves current gaps. Milestone 2 adds
  this service boundary and pin 14; milestone 4 records the signatures and claims. The pin's
  splice bypasses only carrier authorization at proof creation, preserving snapshot/issuer
  checks, registration and close.
- **I2, not selected (`rr-coord-p1-i-1`): the supervisor brokers each service admission.** Parsed requests/actions ask the
  supervisor for the private proof and current snapshot; install and proof issuance are
  serialized loop events. No old snapshot travels in the request as authority. The same
  mandatory handler/send signatures and default-deny dispatch as I1 prevent bypass. Closed
  channel, shutdown or a missing reply gives no permission. The loop returns the proof and
  does not await the handler: coord Publish must be able to enqueue installation back to that
  loop (`LoopInstallSink`, `supervisor.rs` :1824-1842).
  Agora has no seat supervisor: explicit single-mesh and hosted adapters issue their
  persona-specific proofs through the existing membership/slot paths. They satisfy the shared
  dispatch signature without constructing a seat proof or providing a default exemption.
  **Warrant:** same released states, inputs and consumers as I1. Size by sites: supervisor
  event/reply API and shutdown handling, every service boundary/handler signature above,
  install/admission ordering, both agora routes and fixtures. Low-level transport signatures
  can stay; the new broker/proof API is permanent in-process surface. I's normative/ADR
  sentence and common wire/reason/audit terms apply. A missing request or reply **fails
  closed**; awaiting execution in the loop could deadlock Publish and is excluded. I4/I5
  leave omissions open. Milestone 2 builds the broker and pin 14's unchecked-reply splice;
  milestone 4 documents it. The finite per-request loop load and scheduling latency require
  measurement at build; no bound is claimed here.
- **I3, not selected (`rr-coord-p1-i-1`): a mandatory install/admission barrier quiesces old
  admission machinery before swap.**
  Block new admission, retire affected connections' admission routes, and obtain quiescence
  receipts from their admission workers before publishing the new set. Leave those routes
  retired until the normal same-step sweep closes them; unaffected routes resume. Registration
  and every service route must enroll through the barrier's private API, so an unenrolled
  route has no serving capability and install cannot publish without receipts. Already
  admitted execution is distinct from admission machinery; this is not a wait for every
  remote effect to finish. A publishing coord request releases its admission lease before
  awaiting `LoopInstallSink`, or it would wait for itself. "Affected" is evaluated against
  the verified candidate using the explicit seat/agora policy. Each fresh admission captures
  its snapshot while holding an admission lease and finishes that decision before releasing
  the lease; no unadmitted old-snapshot request may cross publication. H still handles delayed
  candidates. Agora's explicit adapter retains its membership/slot policy, not the seat rule.
  **Warrant:** same released state, inputs and service consumers; install callers also consume
  the barrier. Size by sites: `commit_candidate` and every install source, registration and
  task ownership/retirement, all service boundaries above, coord's publish handoff, both agora
  policies and fixtures. Today `commit_candidate` has no task/registry access (:1766-1781);
  this is an install-pipeline redesign, not reordering two calls. It adds a permanent private
  lease/receipt API and the normative barrier promise below, but need not change the low-level
  transport trait signatures or common wire/reason/audit terms. A missing enrollment or receipt
  **fails closed**: no serving capability or no publication. A stalled worker can delay an
  install indefinitely; failed quiescence must not publish anyway. I4/I5 leave the omission
  open. Milestone 2 builds task ownership and the barrier before enabling new publication;
  milestone 4 records the contract. Pin 14's I3 variant holds a worker with decoded input
  before admission, holds its retirement receipt, begins install, and asserts no publication
  until that route is quiescent and the receipt arrives; then no fresh handler admission
  occurs under N+1. Splice out the mandatory retirement/quiescence
  barrier, retaining the later sweep but holding it after publication: the worker's start or
  premature-publication counter turns red before close. Test every install source. Merely
  closing connections before publishing is not this answer: buffered a2a/coord requests can
  still invoke a handler after close. No synchronous lock is held across an async handler.
- **I4, not selected (`rr-coord-p1-i-1`): current-carrier checks at each service site, with
  ordering pins and no mandatory API.**
  Each listed boundary checks and captures the set under the same read lock; coord's caller
  supplies explicit seat/agora policy, SSH checks before its advisory collapse, and existing
  G1 reads remain. Treat this check as the admission point, with the same old-work limit.
  **Warrant:** same released state, inputs and service consumers. Size by sites: every service
  boundary above, coord's two personas and pin 14 fixtures; no sealed handler/proof API.
  Transport signatures remain; coord's serving signature gains required policy. The common
  wire/reason/audit terms and I's normative/ADR boundary apply as obligations. A correct current
  implementation denies fresh service, but forgetting a future check **fails open**. I5
  leaves current gaps too; I1-I3 make a missing step deny. Milestone 2 adds checks/pins;
  milestone 4 records the obligation, without a claim of structural enforcement. This does
  not meet the direction on its own.
- **I5, not selected (`rr-coord-p1-i-1`): retain the install-to-close window and state it.**
  **Warrant:** same released state, inputs and unmeasured timing; no new code or API mechanism.
  Consumers and limits are the incoming table: envelope carriers, seat coord, presence and
  audit SSH remain reachable; agent and off/on SSH retain their current-view G1 denials,
  with old-read/old-work residuals. Wire/reasons/audit stay as picked. Replace the fresh-service
  claim in the invariant, headline and proposed ADR amendment with: "Until the sweep closes
  an already-admitted connection, the new membership/key restriction need not govern its
  requests; existing request gates still apply." Milestone 4 carries that exact limit into
  disclosure and phone-stage wording; no zero-dispatch pin is claimed. **Fails open**, and
  does not meet the direction. I1-I3 close fresh admission structurally; I4 repairs known
  current-request sites without closing omission.

For **I1 or I2**, add to the invariant and proposed ADR amendment: "On a seat, every fresh
request or independent protocol action requires a current carrier admission ordered against
installed-set publication; keyless or absent carriers receive no new admission, irrespective
of SSH enforcement posture. Work admitted before publication may still finish or have effects;
closing the connection does not roll them back. Agora's explicit policy retains its existing
admission." The headline adds: "A mandatory service boundary denies fresh admission to a
keyless or absent carrier; prior admissions are not undone." I3 uses the same behavioral
sentence and adds "Publication waits for affected admission routes to quiesce, and cannot
proceed without their receipts." I4 replaces "mandatory service boundary" with "Checks at
each service site" and asserts no structural property. These sentences replace the implication
that the handshake alone governs every later use; they add no envelope requirement to coord.

**J. Outbound first use after a handshake.**
This resolves the fail-open place recorded beside F's selected form 3, without changing its
hook, cache, sweep, close reason or scheduling choices. It covers every ordinary outbound leg
in §F's table, including future legs, pending registration, lost reply and shutdown. H and J
can share their handoff mechanism. A positive result issued before a later install is an
earlier authorization; this choice does not replace the sweep with an atomic cancellation
promise or add F's unselected four entry guards.

- **J1, selected (`rr-coord-p1-j-1`): candidate return types require positive registration
  before usable handoff.** Change
  `dial` and `dial_with_relay` to candidates with private promotion; H1 separately covers
  `accept`. Every ordinary outbound leg receives a candidate it cannot stream on; the registrar
  alone returns a usable connection. Presence's starter also requires that handle, and no stream
  can be handed to inference's separate pump early. Coordinator clients and agora use the named
  routes above. **Warrant:** the common released transitions and local-gate requirements apply.
  Consumers are presence, a2a, inference, SSH, agent and their future callers, plus exception
  callers. Size by sites: the two dial returns/raw endpoint exposure, registrar's
  reply/promotion, all five leg signatures/first-use handoffs and cache-selected usable handles,
  shutdown/drop cleanup, exception routes and fixtures; shared H1 sites count once. The
  transport seam's public dial signatures change, with the same document question as H1 and J's
  invariant/headline below; common wire/reason/audit terms stand. Missing registration or its
  positive result **fails closed**, including a newly added leg. J3's waits repair current
  callers but leave omission open; J4 states that limit. Milestones 2-3 build the handoff and
  pins 12/15, milestone 4 records the API change and J's sentence.
- **J2, not selected (`rr-coord-p1-j-1`): a private seat dial broker returns only positively
  registered connections.** Ordinary
  callers receive the dial broker, never raw transport or a generic raw-dial trait. It owns the
  dial candidate, waits for current registration/selection, and returns the existing usable
  handle only on success. A failed or lost reply closes it. No raw getter or alternative
  ordinary dial constructor exists; incoming access remains governed separately by H, with no
  cross-direction raw escape. Dedicated coordinator/agora routes stay constrained as above.
  **Warrant:** same released states, inputs and consumers as J1. Size by sites: seat transport
  ownership/bind, broker dial/reply/cleanup, all five leg arguments and first-use handoffs,
  registrar/cache selection, exception routes and fixtures; shared H2 sites count once.
  Low-level dial signatures can remain, with a documented seat-facing broker contract and J's
  normative wording. Common wire/reason/audit terms apply. A forgotten caller registration
  **fails closed** because the broker owns it; a future raw-transport argument would violate
  this answer. J3/J4 leave that possible. Milestones 2-3 build it and pin 15's early-return
  splice; milestone 4 documents its restricted API.
- **J3, not selected (`rr-coord-p1-j-1`): preserve ordering/acknowledgment rules and pins,
  without a mandatory API.** **Warrant:**
  same released states, inputs and consumers; size by sites is the five existing first-use
  handoffs in §F, their positive waits/start ordering, cleanup and pins 12/15. Dial signatures
  and wire/reason/audit terms stay; H governs accept. J's normative sentence is a caller
  obligation, not a structural assertion. Milestones 2-3 retain the known repairs and extend the
  pin to every leg; milestone 4 states the obligation. A future leg can still skip registration
  or use a raw connection early: **fails open on omission**, as form 3 says. J4 states that
  limitation without the extended obligation/pin; J1/J2 close it by construction through handoff,
  J5/J6 through guarded stream use. This answer
  alone does not meet the direction.
- **J4, not selected (`rr-coord-p1-j-1`): retain form 3's stated residual.** Keep fix 2's existing repairs, not a regression to
  the old a2a/inference/presence ordering. **Warrant:** same released state, inputs and
  consumers; no additional code/API sites beyond that picked baseline. No additional
  wire/reason/audit commitment. Milestone 4 qualifies the invariant/headline and disclosure:
  "The listed outbound legs wait for positive registration; a future leg that skips it or
  uses a connection before its answer can use an earlier admitted connection until close."
  Keep pins 10-12; do not claim pin 15 or a structural guarantee. **Fails open** on the exact
  omission the operator directed closed. J1/J2 make handoff mandatory; J5/J6 make stream use
  require private approval even after an object is returned. J3 adds an obligation
  and broader discrimination, but still leaves omission possible.

**Guarded-return contract shared by J5 and J6.** Both production dial paths return
`Box<dyn MeshConn>` as today (`transport.rs` :295-300, :712-718), but the ordinary seat object
always guards its private inner connection. A caller cannot opt out. All aliases share one
connection-bound Pending/Approved/Denied state. Only the registrar's private control route
can approve that connection after registry insertion/selection and the current-predicate
check; it cannot approve a different candidate or revive Denied. Both stream methods test
the state before calling raw `open_bi` or `accept_bi` (:973-988), not merely before returning
the stream. Metadata and close remain available; no raw inner, endpoint getter, general
approval setter or cross-direction conversion bypasses the guard. The named coordinator-client
and agora persona/protocol routes above are the only exceptions to ordinary registration.

Registration refusal, loss of an unresolved private approval owner/reply route, supervisor
shutdown, local close or connection termination makes the state terminally Denied and wakes
any waiters; a late positive
answer cannot resurrect it. Close through existing teardown, using D1 where keylessness is the
cause and the existing shutdown path for supervisor loss. Once Approved, the connection stays
registry-owned and subject to the sweep; this is not a new per-request I check or a promise to
undo earlier authorization. Existing caller waits and presence startup ordering stay.

- **J5, not selected (`rr-coord-p1-j-1`): return a guarded object; refuse a stream call while
  pending.**
  `open_stream` and `accept_stream` immediately return the existing `MeshError::Stream`
  variant while Pending or Denied (`transport.rs` :57-59). Local diagnostic text identifies
  pending versus denied permission; its spelling is not a new registered reason. A pending
  refusal does not itself deny the connection permanently: a later positive registration
  permits a later call. Shutdown or lost approval terminates Pending as Denied; subsequent
  calls refuse. No pending call is left waiting by this answer.
  **Warrant:** released member removal already creates the delayed-registration state; key
  drop requires the root-authorized signer/accepted provenance described in the common warrant,
  not the released phone. Use needs an earlier successful handshake and an ordinary leg trying
  a stream before registration, with the common envelope/local-gate conditions; the interval
  remains unmeasured. Size by sites: both dial return bodies, the shared guarded connection's
  two stream methods and private decision lifecycle, registrar insertion/selection/approval,
  shutdown/close cleanup, raw-access restrictions, five outbound consumers and their fixtures,
  and the named exception routes. Consumers are those ordinary legs, future stream callers,
  the registrar, coordinator clients and agora's shared API adapters. Permanent commitments:
  unchanged dial return signatures, but changed `MeshConn` pending/denied behavior and sealed
  approval/inner-access APIs; the conditional invariant/headline below and API documentation.
  The common transport-document facts and the operator's open question about the spike note
  and ADR 0015 remain; unchanged signatures do not eliminate this behavioral API commitment.
  No new wire field, protocol, close code, registered reason string or audit kind; local stream
  errors use the existing variant, and D1/E1 stand. No separate ADR 0020 service-boundary
  change comes from J5; I still governs it. Forgotten registration or a forgotten caller wait
  **fails closed at stream use**, with immediate local refusal; it does not prevent task
  startup. J3/J4 leave raw early use possible; J1/J2 withhold the usable handle instead, and
  J6 waits while pending. Milestones 2-3 add the guard/control path and pin 15's direct public
  method cases; milestone 4 records the API semantics and normative sentence.
- **J6, not selected (`rr-coord-p1-j-1`): return a guarded object; a stream call awaits
  approval.**
  While Pending, both stream methods await the shared private decision without invoking the
  underlying stream operation. Approved delegates to that operation; Denied returns the
  existing `MeshError::Stream` variant. Registration refusal, lost approval, shutdown or connection close
  terminally denies and wakes every waiter, including one racing with the transition; later
  calls refuse and late approval cannot revive it. Cancelling one waiting call grants no
  permission and does not approve the shared object. If registration is forgotten while its
  approval owner remains alive, a call can wait indefinitely: no timeout is promised.
  **Warrant:** the same released removal state, custom-signer key-drop condition, earlier
  handshake and common envelope/local-gate requirements as J5 apply; window and wait durations
  are unmeasured. Size by sites: J5's guarded-return, registrar, consumer, exception and cleanup
  sites, plus wait/notification/cancellation handling at both stream methods and their fixtures.
  Consumers are the same outbound legs, future callers, registrar and named shared-API paths,
  with an additional waiting-call lifecycle. Permanent commitments: unchanged dial return
  signatures, guarded `MeshConn` semantics with asynchronous approval waiting, terminal denial
  and wakeup, sealed control/inner access, the invariant/headline below and API documentation.
  The spike-note/ADR 0015 status question remains open as in the common warrant. No new wire
  field, protocol, close code, registered reason string or audit kind; the existing local
  stream-error variant and D1/E1 remain. I still owns ADR 0020's service qualification.
  Forgotten registration or a caller wait **fails closed at stream use**, but an unfulfilled
  live approval can leave the call waiting; lost approval or shutdown must terminate that wait.
  J5 gives an immediate error instead; J1/J2 withhold the usable handle, and J3/J4 retain raw
  early use. Milestones 2-3 add the same guard with its wait lifecycle and pin 15's waiting
  cases; milestone 4 records these semantics. H remains a separate task-start requirement.

For **J1 or J2**, the invariant sentence is: "An ordinary seat dial yields no
usable connection before current registration's positive result, through a handoff ordinary
callers cannot bypass; a missing reply gives no permission. Outgoing coordinator clients use
the explicit coordination-only route." The headline adds: "Ordinary outbound first use
requires positive registration through a mandatory handoff." J3 says "Every ordinary caller
must wait for positive registration before first use" in both places and makes no claim that
the API enforces it.

For **J5 or J6**, the conditional invariant sentence is: "An ordinary seat dial may return a
guarded connection object before registration, but neither stream method can obtain or hand
off a stream before that connection's current registration returns a positive result; ordinary
callers cannot approve it or bypass the guard. J5 refuses a pending call locally; J6 waits for
approval. Denial, lost approval or shutdown gives no stream and terminates any wait. Outgoing
coordinator clients use the explicit coordination-only route." Include only the selected
answer's pending-call sentence. The headline adds: "Ordinary outgoing stream use requires
positive registration through a mandatory guard; returning the pending object grants no
stream access." This does not claim that no object was returned or that no task started.

### What a review may claim

The compose design's no-key line is interim until seats enforce more (`rr-keyless-f-3`). What
is true at each stage:

With H1, I1 and J1, the claim is initial connection refusal, mandatory registration before
startup/first use, and no fresh carrier admission after the installed-set swap. It still
excludes already-admitted work as I states. The quoted stronger line below cannot be approved
without these qualifications.

| Stage | True of a keyless member | What the phone may say |
|---|---|---|
| Before the rule ships (every build through `0.31.0`) | A request issued in its name is refused (the envelope's second clause). It is admitted as a member: served presence, served SSH or agent streams a grant names (SSH also under the advisory posture), served the coordinator protocol, and able to carry a keyed member's envelope. A daemon run as a seat with no key is, to its peers, an ordinary seat | The interim line as ruled. Nothing stronger |
| A mesh with old and new seats, or with different installed views of this member's key | Per enforcing seat's installed view. A seat running the rule that sees it keyless refuses new incoming connections; outgoing dials use C's list. An incoming serving task starts only after its connection passes the current registration check, and an ordinary outgoing connection is unusable until that check approves it. Before admitting each new request or independent service action on a connection it serves, the seat checks the connected peer against its current member list and refuses a peer with no capability key or no remaining membership. Earlier-admitted work may finish, and its effects are not undone. A seat still seeing it keyed retains keyed-member admission even on the new build; a seat without the rule behaves as above. Its grant verdict denies an operation whose enforcing seat or named peer it sees as keyless (G1); SSH audit can override that verdict, so I1's separate carrier boundary matters | **PROPOSED:** nothing mesh-wide. A line can describe machines running the rule **and seeing this member without a capability key in their installed member list**, with the permitted coordination protocols and the connection-registration and fresh-service requirements stated in this row. It must say that previously admitted work is not undone. Nothing signed tells the phone which builds or snapshots seats have installed; directory flags are self-reported. The phone cannot infer convergence from the snapshot it signed |
| Every seat runs the rule AND each seat's installed view treats this member as keyless or absent | Seats seeing it absent grant no new connection admission and make no dial to it. Seats seeing it keyless refuse new incoming connections, coord included, and dial only C's selected protocols. H governs delayed incoming startup. On old connections, I1 denies fresh service admission to keyless or absent carriers before SSH's advisory handling. I1 retains its prior-work limit. J governs ordinary outbound first use. G1 denies a verdict for a keyless enforcing seat or operation-named peer; where no carrier check refuses first, SSH audit can still accept a denial. Keyed peers on the same grant can still be covered. Where it remains a member, ordinary relay, slot and entitlement requirements still apply. Through agora's coordinator, which keeps its admission, a keyless client can fetch/publish signed snapshots, query the directory and publish its own entry; as coordinator it receives seats' endpoint ids, service flags and relay addresses | **PROPOSED**, with C's bracket only if selected: "Once all machines run this rule and have installed a member list showing this member without a capability key or excluding it, they refuse its new connections and contact it only for coordination [C: or the join door]. Work already admitted may still finish; its effects are not undone." The final line must also state that incoming serving tasks and ordinary outbound use wait for positive registration and that every new service admission checks the connected peer against the current installed member list. Build coverage and installed-view convergence are facts the operator attests; the phone cannot check them or infer them from what it signed |

One way to establish the last row's **build** condition for outside testers is to ship the rule
in the first build their mesh can run. It does not establish the installed-view condition: a
seat can still hold an older snapshot in which the member was keyed. Until every seat sees it
keyless or absent, the per-seat row applies. The compose phone's settled refusal to remove a key
is unchanged. No released tool produces that transition on a Production mesh: the released phone
requires a capability key for every member it signs
(`ios/ProxenosRoot/ProxenosRoot/CeremonyRequest.swift` :116-123, :167-170), so it needs a signer
that permits an empty slot. The release sequencing choice against the gate on outside
distribution remains the operator's.

**The census, named; run on one mesh.** Before the rule ships to a mesh: list that mesh's
members whose slot is empty. Peers running the rule whose installed view sees it keyless refuse
its new connections and dial it only for coordination. Before admitting each new request or
independent service action on an existing connection they serve, peers check the connected
member against their current member list and refuse a member with no capability key or no
remaining membership; the sweep closes supervised old connections, but work admitted earlier may
finish and its effects are not undone. The fleet mesh has none (the dated measurement
in §What a seat serves); the other meshes are **unmeasured**. A daemon found keyless is fixed by provisioning
a key and re-signing the member, and its peers must install that signed view before the build
reaches them. A fleet-wide claim also requires checking the installed views, not only the build.

### What it changes for the two owed items beside it

- **The relay coordinator's capability key** (`owed/release-readiness/t13/85`): with the compose design's
  keyless coordinator, this rule on every seat and each seat seeing it keyless or absent, B1
  permits no new incoming connection from that endpoint. H-I decide the transition on earlier
  connections; I's already-admitted effects are not undone. The owed item's own close condition
  (no secret half of that key is ever on a company machine) is the compose design's to meet, not
  this rule's.
- **A seat serves its audit log to a member on that member's own grant** (`owed/release-readiness/t13/89`): the
  rule removes new connection admission as a carrier on seats that have installed the member
  as keyless or absent. Under the selected H1/I1 design, incoming serving tasks require positive
  registration, and every fresh service admission checks the connected peer against the current
  installed member list and refuses a keyless or absent peer; work admitted earlier may finish
  and its effects are not undone. It does
  not touch the item itself. Any keyed member's endpoint can still
  carry any member's envelope, the wrapped grant is still the member's own, and a seat still
  consults nothing the root signed before it serves the read.

### Risks

- **A seat that is keyless without anyone meaning it** (possible only with a signer that permits
  an empty slot; the released phone requires a key for every member,
  `ios/ProxenosRoot/ProxenosRoot/CeremonyRequest.swift` :116-123, :167-170) loses admission for
  new connections to peers once they run the rule and install that view. Before admitting each
  new request or independent service action on an existing connection they serve, peers check
  the connected member against their current member list and refuse a member with no capability
  key or no remaining membership; the sweep closes supervised old connections. Once it installs
  that view itself, its own sweep closes supervised connections
  it dialled earlier. Work admitted earlier may finish and its effects are not undone.
  Noticed by: the census before, the close reason (which names the keyless end) after. Re-signing it with a key
  restores eligibility as peers install that snapshot; its own F1 suppression is re-evaluated on
  installation too.
- **The hook's refusal is silent to audit.** A seat's chain does not record that a keyless
  member tried a door. Accepted with A1; A2, not selected, would have recorded it.
- **The read of the transport library is not a run.** If the before-connect call does not fire
  for one of the six dial paths, pin 2 shows it and the after-handshake check still refuses;
  for the keyless seat's own dials, pin 10 shows it the same way.
- **Registration is not service admission, and close is not rollback.** A candidate can prevent
  use before registration but cannot alone stop a new request on a promoted connection. I's
  boundary is separate; it leaves already-admitted effects intact. An ordinary local check or
  pin does not make a future omitted check deny.
- **API and install liveness.** H1/J1 must seal raw transport access, including rebind and
  exempt paths.
- **Rollback** is a build without the rule. No stored state, no format and no config changes
  shape, so an older build beside a newer one is the mixed stage above, not a break.

### First milestones and size

Unmeasured: no part of this has been built, and no session figure is given; none can be grounded
before the first milestone is built. The picked baseline, with C open, had 14 site rows, 12
pins and 4 milestones. H-J add three site rows and pins 13-15, with work allocated to those
same milestones below; their warrants size by sites, and shared candidate sites count once.
The G2 row and pin went with G2.
F1 on-demand (form 3) uses the hook, sweep and registration in place of four entry guards and
their rechecks. Its first-use correction adds outbound inference's acknowledgment and orders
presence's I/O after registration's current-predicate check; pin 12 includes those cases.
Under A1-default every rig that binds peers with the plain constructor carries the rule, so a
rig whose members have an empty slot needs keys: outside `bind_endpoint`, the constructor's
direct calls are 103 in eight crate files, all in tests, plus the hermetic-test bind's callers
and 14 in eight spike files (GREP). How many of those members are keyless is **unmeasured**, as
is E1's registry ripple. The first session that pushes opens the draft; the evidence record is
collected on a head the lanes have accepted.

1. The set answers the new question; the required view question, its three answers (the single
   set, the slot registry, agora's named exemption) and both hook calls; pins 1, 2, 4, 5, 8,
   using C's list once chosen and transport-level observations.
2. Register outbound a2a and require positive registration acknowledgment for a2a and inference
   before opening or handing off their request streams, with cleanup on refusal or shutdown.
   Finish registration's current-predicate check before starting presence I/O; registration
   and the sweep; pins 3 and 6, with the held outbound-a2a and delayed-registration cases.
   Add the mandatory handoff that prevents incoming serving tasks from starting before positive
   registration, and the mandatory admission-proof dispatcher that checks the connected peer and
   captures the current member list before each new request or independent protocol action
   (pins 13 and 14). Incoming acceptance and ordinary outgoing dials share candidate return
   and promotion work.
3. F1: its background scheduling and every-install restoration (pin 9); the hook's local test,
   including pending attempts and agent's parked and settled calls (pin 10); the sweep's local
   clause with D's local-end reason and wire bytes (pin 11); registration's local close and
   first-use ordering for presence, a2a and inference (pin 12, including the separate private
   promotion/handoff splices for a2a and inference and presence's task-start splice with early
   private handoff of its required usable handle). J's selected handoff covers every ordinary
   outbound leg and named exception route; pin 15 applies. Use the selected private-boundary
   variants of pins 3/12. Verify cleanup and rebind.
4. G1's grant gates and shared reads; pin 7; E1's reason and its registries. The invariant,
   headline, ADR amendment, code comments and changelog use the picked wording and C's list once
   chosen, and H-J's boundary sentences and old-work limits. Update the transport seam's
   documentation. Service proof/policy APIs and I's ADR qualification are commitments too. The ruled
   interim phone line stays unchanged.

## Part 3: signed names (a survey; nothing is picked)

**The question.** Can a coordinator distribute machine names, or at least the name a machine was
given when it was added? The operator asked it as a question. This section lays out what is
recorded, what each answer would change, and the options. It drafts no format.

### What is recorded today

- **Identity is a phone-allocated id; names are not on the wire.** The certificate, snapshot
  and revocation formats carry a canonical device id and no name
  (`crates/proxenos-mesh-cert/src/lib.rs` :14-19). ADR 0030 decision 6
  (`docs/decisions/0030-device-identity-returns-to-uuid.md` :182-190) keeps names in the phone's
  own record, says no signed artifact carries a free-text label, and calls a wire label a
  display-trust problem owned forever. The same ADR rejected a free-text name field on the wire
  and a confusable-glyph table as the primary defence (:452-457), and records the removal of
  hostnames from the wire as strictly less operator-meaningful data distributed (:320).
- **A coordinator may publish a name map and may never sign, hold or alter a binding**
  (`docs/architecture/invariants.md` :4320-4325; ADR 0012 :77, :85). So the doctrine already
  admits a coordinator that carries names. What it does not admit is anyone trusting a name
  because a coordinator, or the named machine, said it.
- **The recorded future is phone-signed name bindings**, "the only form the naming invariant
  admits as wire truth" (`docs/future/0065-fleet-pane-display-names.md` :23-25). Its trigger is
  demand for names that are the same on every seat (:37-39). The operator's question is that
  demand. The same note fixes one rule for any future layer: a name is resolved to an id on the
  dialling seat before the dial, so no protocol and no grant ever carries a name (:29-32).
- **Names today are per box:** the phone's record, the desktop app's local label beside the id,
  and SSH alias stanzas. The fleet view's self-asserted node name is decorative and is not a
  resolution source (`future/0065` :18-23).
- **Two signed strings already ride the snapshot.** A relay entry has a signed human handle used
  to display and select it, and an advisory tag (`crates/proxenos-mesh-cert/src/lib.rs`
  :987-1003). Minting requires the handle non-empty and unique; what character rule it has was
  not found in this read (UNREAD). It is the nearest precedent, and it names infrastructure, not
  a person's machines.
- **The plan template asks the question directly** (`docs/plan-template.md` :152): naming held
  on the signing device beats a label field on the wire.

### What can be trusted, by who asserts the name

| Who asserts it | Safe to act on? | What it would be |
|---|---|---|
| The coordinator | No. Admitted today as publish-only; nothing may trust it. A relay's coordinator is run by someone else | Display text authored by a third party: the class the relay's refusal text is in, which is length-bounded and never shown raw |
| The machine itself, in its directory entry | No. Any member can claim any name, another member's included | The fleet view's node name again |
| The phone, by the root's signature | Yes, as "the name this mesh's owner gave that id". It is not an identity check: the eight key-binding words stay the check that keys are the right keys | The recorded future. It reverses ADR 0030 decision 6's "no signed artifact carries a free-text label" for names, and needs a character rule that ADR deliberately avoided needing |

A coordinator "distributing" names is therefore safe in one form only: it carries bytes the phone
signed and each seat verifies under its own pinned root, exactly as it carries the snapshot.

### Option set 1: where a signed name would live

**1a. In the certificate.** A name field in the member's certificate, signed with it.
*For:* one artifact, one signature, and the name can never be detached from the member. *Against:*
it is a certificate format change. The freeze discipline makes any trust-affecting change a new
format version with its own ADR (`lib.rs` :8-10), verifiers accept one version only, and whether
a name counts as trust-affecting is itself a question for that ADR. Every verifier and the
committed cross-language vectors move; every certificate is re-minted; a rename is a new
certificate and so a new epoch. Whether a seat on the current format tolerates an unknown field:
UNREAD. It also sends the name wherever a certificate goes on its own, and a basic-tier relay box
is one such place: its admission check takes the member's certificate at every connect (ADR 0028
amendment, decision 12, :423-428).

**1b. In the snapshot, beside the certificates.** A signed map from id to name inside the
snapshot payload, under the snapshot's one signature. *For:* certificates do not change; the
name arrives with membership, atomically, with no new distribution path. *Against:* a snapshot
format question of the same kind (additive field or new version: UNREAD). A rename is a new
epoch, so a ceremony. The names reach every holder of the snapshot (option set 2).

**1c. In a separate root-signed record.** A name set of its own, with its own signing label and
its own counter, the way the grant set sits beside the snapshot. *For:* neither the certificate
nor the snapshot changes, so seats that do not know the record are unaffected; a rename does not
move the membership epoch; and who receives it is a free choice, since it is not inside
something every relay already holds. *Against:* a new signed type on the phone, with its own
review screen and replay rule; a new distribution path (a fifth request on the coordinator
protocol, whose tags are append-only, `crates/proxenos-mesh/src/coord.rs` :50-76, or a file
carried like the grant set); a second freshness question (a name set older than the membership
it describes); and a seat must decide what to show for a member the name set does not cover.

Cost that every option shares on the phone: the nine ceremony and signing files are guarded, and
each edit to one goes to the operator by name with its lines and reason (the compose design's
commitment 4). Its bounded egress does not change if the signed names leave by the handoff the
snapshot already uses. None of this is sized: **unmeasured**.

### Option set 2: who would hold names

Today a machine's name exists on the phone and, as a local label, on whichever box a person
typed it. ADR 0012's inventory of what infrastructure can observe has no machine names in it.

| Placement | Seats | A hosted relay's coordinator that keeps a member list | A basic-tier relay box | The join design's door (if built) |
|---|---|---|---|---|
| 1a, in the certificate | Yes | Yes, in memory, inside the snapshot it serves | Yes, at each connect | Yes, inside a submitted snapshot |
| 1b, in the snapshot | Yes | Yes, in memory | No (it holds no snapshot) | Yes |
| 1c, carried by the hosted coordinator | Yes | Yes, in memory | No | No |
| 1c, carried only between the members' own coordinators | Yes | No | No | No |
| 1c, carried by file with the join and ceremony handoff | Yes | No | No | No |

- **A hosted coordinator holding names** adds a line to ADR 0012's conceded inventory and to
  what the tester notice and the website say the relays keep. The tester notice is in this
  repository (`docs/beta/README.md` on `release-readiness/beta-2`, read at `0b80ceda`). Its
  "relay's memory" row (:34) says the relay holds which meshes and machines are connected, in
  memory only, while the relay runs. That row names no machine names today and would have to;
  its "memory only" and "while the relay runs" would still hold. The website's privacy page is
  outside this repository and was not read. The names would be readable by the relay's
  operator: signed is not hidden.
- **Names only between the members' own coordinators** keeps them off Proxenos-run boxes. It
  works only where a member serves the coordinator role, which is part 2's subject: with the
  coordinator on by default it is nearly every mesh; without it, a mesh that uses only a hosted
  coordinator would not propagate names at all.
- **By file** needs no coordinator and reaches a machine when it joins and at each later
  handoff. Names then go stale on a seat until its next handoff.

### Option set 3: how it meets the compose and join designs

- **Where the name comes from.** In the join design a machine's name is set on the phone's add
  screen (an input the operator gave that design, `rr-compose-q9-1`). The machine may propose one,
  often its hostname; that proposal is untrusted and shown as an editable suggestion
  (`docs/prds/join-ceremony/README.md` :1480, :1521 at its head). The phone stores the name when
  the person signs (:1535). A signed name would be that stored name, so it originates on the
  signing device: the template's preferred source.
- **What the approver sees.** The join design's review row for a new machine already shows its
  allocated id, its eight words and its name (:578). If the name is signed, the row shows the
  exact string that is signed; a composer cannot change it without changing the row.
- **Frozen at add, or renameable.** The operator's narrower wording, the name a machine was
  given when it was added, is a name signed once. Today a rename on the phone is a local edit
  and no ceremony (`docs/architecture/invariants.md` :5569-5571: an on-phone name edit lands in
  the name map and rewrites no ledger entry). With signed names a rename is either a signing
  act (1a and 1b: a new epoch; 1c: a new name set) or the signed name and the phone's own name
  drift apart. The operator's stance for the later plan (2026-11-14, `rr-signed-names-rename-1`):
  renameable, and a rename is a signing act.
- **What does not change under any option.** The device id stays the identifier. No grant and
  no protocol carries a name. The eight words stay the key check. A seat's local label and SSH
  aliases keep working; a signed name would be a default beside them, shown as coming from the
  mesh's owner.

### What every option still has to settle

- **A character rule.** A signed name on other people's screens is the confusable-glyph surface
  ADR 0030 removed by removing names. Any option needs a rule narrow enough to be frozen.
- **Uniqueness and reuse.** Whether two members may share a name, and whether a removed
  machine's name may be reused (the phone keeps the last name of a removed id,
  `invariants.md` :5396).
- **What a seat shows when it has no signed name for a member**, and how it marks a signed name
  apart from a local label.
- **Whether it is needed before release.** The named consumers are the desktop Fleet pane, SSH
  aliases and the agent door's seat reference; each works today with a per-box label.

## Cross-track questions received

From the join design, through the arbiter (2026-11-14). Answered where they fall; the rest are
answered in parts 1 and 2 when written.

- **On a hosted relay, does a seat still need one static coordinator entry, and is it
  bootstrap-only?** As built it is the lasting source for that coordinator: a relay's
  coordinator publishes no directory entry, so no seat can learn it from the directory
  (§Coordinator to seat). A member's embedded coordinator is the kind a seat learns without an
  entry.
- **Will the coordinator's identity become checkable against signed data?** Not by part 1's
  direction. Having no capability key is a restriction on what a member may do, not a marker of
  which member coordinates: any member may be keyless, and a keyed daemon coordinates too. Part
  1 would let a seat ask whether a member has a key, which narrows a wrong coordinate and does
  not identify the right one. A signed role is the option that would, and it was declined.
- **More than one entry, or any other join-written item; and where a per-host switch lives:**
  part 2.

## Part 1 as built (close text, 2026-12-16)

Everything above is the design as carried onto the build branch, unchanged
(`rr-coord-roles-plan-1`). This section says what was built and where it differs. The choices
and pins are numbered as above.

**Changed above since, on 2026-12-17** (`rr-ledger-marks-table-2`): the unfilled reference marks
were filled, and two sentences were reworded: the one that named those marks, and the first one on
where a name comes from, in option set 3. **And on 2026-12-25:** the header's account of part 1 was
brought up to date (C was chosen, and all of part 1 is built).

**Built, in #864:** milestones 1 and 2, with choices A1-default, B1, C (coordination only,
`rr-coord-roles-c-1`), D1, H1 and I1. The normative texts above entered their files cut to what
these milestones enforce.

**Not built, and owed to a second PR** before any outside tester gets a build: milestone 3 (F1's
background scheduling and its on-demand pins, the local-slot clauses of the sweep and of
registration, and J1), and milestone 4's G1 and E1. Pins 7, 9, 10, 11, 12 and 15 go with them.
The sentences of the approved texts that describe these parts are left out until then.
*(2026-12-25: built. See "The rest of part 1 as built" below.)*

| Pin | What shipped | Pinned by | Deviation |
|---|---|---|---|
| 1 | A seat never yields a keyless member's connection, on any protocol | `a_keyless_members_connection_is_never_yielded_on_any_protocol` | none |
| 2 | Both dial calls reach a keyless target for coordination only | `both_dial_calls_reach_a_keyless_target_for_coordination_only` | The join protocol has no case: choice C is coordination only |
| 3 | A dropped key closes registered connections, and a late registration is refused | `an_install_that_drops_a_peers_key_closes_its_connections`, `a_registration_delivered_after_the_key_was_dropped_is_refused`, `a_held_outbound_stoa_call_ends_when_its_target_loses_its_key`, `a_coordinator_that_loses_its_key_keeps_the_session_the_seat_dialled` | The splice of a private promotion needs J1, so it comes with milestone 3 |
| 4 | A keyless coordinator's Notify reaches the seat that dialled it | `a_keyless_coordinators_notify_reaches_the_seat_that_dialled_it` | none |
| 5 | Agora admits a keyless member in both modes | `the_single_mesh_coordinator_admits_a_keyless_member` and `the_hosted_coordinator_admits_a_keyless_member` | none |
| 6 | A keyless carrier of a keyed member's envelope is never served | `a_keyless_carrier_of_a_keyed_members_envelope_is_never_served` | none |
| 8 | The rule survives a rebind | `the_keyless_rule_survives_a_rebind` | The supervisor-level leg, pin 10's local refusal, comes with milestone 3 |
| 13 | No serving task starts before registration's yes | `a_candidate_held_across_the_install_starts_no_task`, and six `compile_fail` doctests in `proxenos-ipc` | none |
| 14 | Every fresh request a seat serves is judged by the set just installed | the `carrier_check` module in `supervisor.rs`; for SSH's three postures, `a_lost_carriers_next_ssh_stream_reaches_no_handler_at_off`, `_at_audit` and `_at_on` in the daemon | The check is a wrapper around each handler (`rr-coord-roles-c4-3`) |

**Where the design's text no longer fits:**

- It says a2a. `main` renamed the protocol to stoa, and the texts as entered say stoa.
- It says no released tool can make a keyless member, because the phone requires a key. #859
  changed that on `main`. No distributed LLM Root build is known to hold #859; the next one built
  from `main` will.
- It names three answers to the view question (milestone 1). A fourth view existed, in agora's door
  tests, and answers by the seat's rule. Each view added since states its answer too.
- I1 has each handler take the admission. The supervisor wraps each handler instead and the
  handler traits keep their signatures (`rr-coord-roles-c4-3`).
- H1's registrar comes back from the bind (`rr-coord-roles-registrar-1`). Agora's three endpoints
  bind under a named exemption. The raw endpoint getter is behind a feature that only
  `spikes/iroh-mesh` enables.
- A peer the mesh layer refuses leaves one log warning per connection and no audit row
  (`rr-coord-roles-refusal-log-1`). The texts that promised a row carry dated corrections.

### The proofs

One batch, at `8fd5cdb41aa513104066115ded90d6cb34cf62bf`, started 2026-12-16 at
23:59 PST, on a Mac. Each row changes the code with one patch and runs one test through panoptest:
`discriminate-package` with `mesh` on, or `discriminate-doc` for the doctests. All 56 splices
were caught (MET: 1 run, 1 failed), each at the line predicted for it. The five controls run the
same tests with no splice, and all passed. The doctest control carries one changed line, explained
below. The patches, the predictions and the run order were frozen by hash before the batch.

| Control | Run | Counts |
|---|---|---|
| `proxenos-ipc` | `20261217-075949Z-22472-000000` | 3 run, 0 failed |
| `proxenos-mesh` | `20261217-080132Z-25497-000000` | 27 run, 0 failed |
| `proxenos-agora` | `20261217-080115Z-24757-000000` | 2 run, 0 failed |
| `proxenos-daemon` | `20261217-080849Z-33928-000000` | 3 run, 0 failed |
| `proxenos-ipc`, doctests | `20261217-080920Z-34295-000000` | 7 run, 0 failed |

| Pin | What the splice changes | Test | Run | Failed at |
|---|---|---|---|---|
| 1 | the seat's view answers `Allowed` whatever the keyless rule says | `a_keyless_members_connection_is_never_yielded_on_any_protocol` | `20261217-075954Z-22616-000000` | ipc/transport.rs:3275 |
| 2 | `before_connect` accepts a dial the rule refuses; the after-handshake check stays | `both_dial_calls_reach_a_keyless_target_for_coordination_only` | `20261217-080009Z-23140-000000` | ipc/transport.rs:3613 |
| 2 | `before_connect` accepts a dial the rule refuses, and `after_handshake` gives no keyless reason either | `both_dial_calls_reach_a_keyless_target_for_coordination_only` | `20261217-080024Z-23498-000000` | ipc/transport.rs:3597 |
| 2 | the rule's coordination arm never matches, so a coordination dial to a keyless target is refused | `both_dial_calls_reach_a_keyless_target_for_coordination_only` | `20261217-080030Z-23725-000000` | ipc/transport.rs:3606 |
| 3 | the sweep asks membership and not the key | `an_install_that_drops_a_peers_key_closes_its_connections` | `20261217-080146Z-26684-000000` | mesh/supervisor.rs:19419 |
| 3 | registration asks membership and not the key | `a_registration_delivered_after_the_key_was_dropped_is_refused` | `20261217-080152Z-27010-000000` | mesh/supervisor.rs:19453 |
| 3 | a stoa call's connection is returned without being registered | `a_held_outbound_stoa_call_ends_when_its_target_loses_its_key` | `20261217-080157Z-27262-000000` | mesh/supervisor.rs:19668 |
| 3 | the coordinator client's gate also refuses a keyless coordinator | `a_coordinator_that_loses_its_key_keeps_the_session_the_seat_dialled` | `20261217-080221Z-27627-000000` | mesh/tests/coord_serving.rs:1347 |
| 3 | `membership_close` asks the key first and membership second | `the_membership_close_table` | `20261217-080244Z-27935-000000` | mesh/supervisor.rs:19394 |
| 4 | the rule's coordination arm never matches, so the seat's dial to its keyless coordinator is refused | `a_keyless_coordinators_notify_reaches_the_seat_that_dialled_it` | `20261217-080249Z-28075-000000` | mesh/tests/coord_serving.rs:344 |
| 5 | the single-mesh coordinator's view answers the seat's rule, not its exemption | `the_single_mesh_coordinator_admits_a_keyless_member` | `20261217-080123Z-25203-000000` | agora/tests/coord/main.rs:326 |
| 5 | the hosted view refuses any member of a filled slot | `the_hosted_coordinator_admits_a_keyless_member` | `20261217-080128Z-25359-000000` | agora/tests/coord/main.rs:326 |
| 6 | the seat's view answers `Allowed`, so the hook admits the keyless carrier and registration closes it instead | `a_keyless_carrier_of_a_keyed_members_envelope_is_never_served` | `20261217-080310Z-28749-000000` | mesh/supervisor.rs:19830 |
| 8 | a rebind wraps the view in one that answers `Exempt` | `the_keyless_rule_survives_a_rebind` | `20261217-080045Z-24265-000000` | ipc/transport.rs:3275 |
| 13 | `register` starts the tasks and acts on the check after | `a_candidate_held_across_the_install_starts_no_task` | `20261217-080317Z-29018-000000` | mesh/supervisor.rs:19584 |
| 13 | `register` drops the check's refusal | `a_candidate_held_across_the_install_starts_no_task` | `20261217-080324Z-29220-000000` | mesh/supervisor.rs:19578 |
| 13 | an accepted connection is registered as dialed, so on stoa, inference, ssh and the agent protocol nothing serves it | `a_candidate_held_across_the_install_starts_no_task` | `20261217-080345Z-29600-000000` | mesh/supervisor.rs:19572 |
| 13 | `Candidate` gets a public `accept_stream` | the doctest on `Candidate`, line 333 | `20261217-080922Z-34363-000000` | ipc/transport.rs:333 |
| 13 | `Candidate` gets a public `open_stream` | the doctest on `Candidate`, line 339 | `20261217-080924Z-34422-000000` | ipc/transport.rs:339 |
| 13 | `Registrar` derives `Clone` | the doctest on `Registrar`, line 405 | `20261217-080925Z-34478-000000` | ipc/transport.rs:405 |
| 13 | `Registrar`'s field is public | the doctest on `Registrar`, line 400 | `20261217-080928Z-34536-000000` | ipc/transport.rs:400 |
| 13 | `endpoint()` is gated on `mesh`, not on `raw-endpoint` | the doctest on `IrohTransport`, line 1134 | `20261217-080931Z-34594-000000` | ipc/transport.rs:1134 |
| 13 | `Candidate` implements `MeshConn` | the doctest on `Candidate`, line 347 | `20261217-080932Z-34651-000000` | ipc/transport.rs:347 |
| 14 | the check admits whatever the installed set says | `each_admission_follows_the_last_install` | `20261217-080406Z-29826-000000` | mesh/carrier.rs:521 |
| 14 | a keyless carrier is admitted | `work_admitted_before_the_install_may_finish` | `20261217-080411Z-29993-000000` | mesh/supervisor.rs:21042 |
| 14 | an absent or lapsed carrier is admitted | `a_lapse_and_a_renewal_leave_the_connection_served` | `20261217-080417Z-30138-000000` | mesh/supervisor.rs:20917 |
| 14 | a poisoned lock is read through, and the set behind it is judged | `the_carrier_check_table` | `20261217-080422Z-30232-000000` | mesh/carrier.rs:482 |
| 14 | a Ping is sent whatever the gate says | `a_refused_ping_is_neither_sent_nor_counted_and_the_task_ticks_on` | `20261217-080427Z-30392-000000` | mesh/supervisor.rs:20795 |
| 14 | a Pong is sent whatever the gate says | `a_held_ping_gets_no_pong_and_its_stream_is_served_after_a_renewal` | `20261217-080435Z-30573-000000` | mesh/supervisor.rs:20746 |
| 14 | a Notify takes agora's exemption | `a_notify_is_judged_after_its_stream_opens` | `20261217-080442Z-30767-000000` | mesh/supervisor.rs:20706 |
| 14 | a coord request takes agora's exemption | `a_held_coord_request_is_judged_by_the_set_just_installed` | `20261217-080450Z-30863-000000` | mesh/supervisor.rs:20549 |
| 14 | the malformed inference answer is sent whatever the gate says | `a_held_malformed_inference_request_is_not_answered` | `20261217-080458Z-31013-000000` | mesh/supervisor.rs:20549 |
| 14 | the agent stream-limit answer is sent whatever the gate says | `a_held_agent_open_over_the_stream_limit_is_not_answered` | `20261217-080506Z-31132-000000` | mesh/supervisor.rs:20549 |
| 14 | stoa asks before it reads the request | `a_held_stoa_request_is_judged_by_the_set_just_installed` | `20261217-080514Z-31281-000000` | mesh/supervisor.rs:20544 |
| 14 | inference asks after the header and before the body | `a_held_inference_request_is_judged_by_the_set_just_installed` | `20261217-080522Z-31380-000000` | mesh/supervisor.rs:20544 |
| 14 | ssh asks before it reads the open | `a_held_ssh_stream_is_judged_by_the_set_just_installed` | `20261217-080531Z-31468-000000` | mesh/supervisor.rs:20544 |
| 14 | the agent tenant asks before it reads the open | `a_held_agent_open_is_judged_by_the_set_just_installed` | `20261217-080539Z-31563-000000` | mesh/supervisor.rs:20544 |
| 14 | an agent message asks before it waits its turn | `an_agent_message_waiting_its_turn_is_judged_by_the_set_just_installed` | `20261217-080547Z-31650-000000` | mesh/supervisor.rs:20224 |
| 14 | coord asks before it reads the request | `a_held_coord_request_is_judged_by_the_set_just_installed` | `20261217-080610Z-31759-000000` | mesh/supervisor.rs:20549 |
| 14 | the Notify arm asks before it opens the stream | `a_notify_is_judged_after_its_stream_opens` | `20261217-080618Z-31852-000000` | mesh/supervisor.rs:20706 |
| 14 | a Ping is counted as outstanding before the gate is asked | `a_refused_ping_is_neither_sent_nor_counted_and_the_task_ticks_on` | `20261217-080626Z-31944-000000` | mesh/supervisor.rs:20806 |
| 14 | the stoa loop returns on a refusal | `a_lapse_and_a_renewal_leave_the_connection_served` | `20261217-080634Z-32041-000000` | mesh/supervisor.rs:20917 |
| 14 | the inference loop returns on a refusal | `a_lapse_and_a_renewal_leave_the_connection_served` | `20261217-080645Z-32171-000000` | mesh/supervisor.rs:20917 |
| 14 | the coord loop ends on a refusal | `a_lapse_and_a_renewal_leave_the_connection_served` | `20261217-080655Z-32320-000000` | mesh/supervisor.rs:20917 |
| 14 | the pinger returns on a refusal | `a_refused_ping_is_neither_sent_nor_counted_and_the_task_ticks_on` | `20261217-080705Z-32433-000000` | mesh/supervisor.rs:20760 |
| 14 | the attendant drops the ping stream on a refusal | `a_held_ping_gets_no_pong_and_its_stream_is_served_after_a_renewal` | `20261217-080728Z-32645-000000` | mesh/supervisor.rs:20197 |
| 14 | the agent tenant answers `malformed` before it asks the gate | `a_held_malformed_agent_open_is_not_answered` | `20261217-080737Z-33025-000000` | mesh/supervisor.rs:20549 |
| 14 | the over-cap inference answer skips the gate | `a_held_malformed_inference_request_is_not_answered` | `20261217-080746Z-33139-000000` | mesh/supervisor.rs:20549 |
| 14 | the Notify arm ends the loop on a refusal | `a_notify_is_judged_after_its_stream_opens` | `20261217-080755Z-33243-000000` | mesh/supervisor.rs:20177 |
| 14 | the coordinator builds a fresh gate for each request | `a_refused_peer_drives_one_warn_per_run_on_each_protocol` | `20261217-080818Z-33464-000000` | mesh/supervisor.rs:20966 |
| 14 | every refusal is logged | `a_refused_run_on_presence_leaves_one_warn_for_both_tasks` | `20261217-080826Z-33566-000000` | mesh/supervisor.rs:21012 |
| 14 | an admission leaves the refusing mark set | `a_run_of_refusals_leaves_one_warn` | `20261217-080835Z-33729-000000` | mesh/carrier.rs:515 |
| 14 | the stream-limit WARN is written at the call site, before the gate is asked | `a_refused_peer_drives_one_warn_per_run_on_each_protocol` | `20261217-080840Z-33833-000000` | mesh/supervisor.rs:20966 |
| 14 | the check admits whatever the installed set says | `a_lost_carriers_next_ssh_stream_reaches_no_handler_at_off` | `20261217-080901Z-34034-000000` | daemon/grants/spike.rs:566 |
| 14 | a keyless carrier is admitted | `a_lost_carriers_next_ssh_stream_reaches_no_handler_at_audit` | `20261217-080908Z-34134-000000` | daemon/grants/spike.rs:566 |
| 14 | an absent or lapsed carrier is admitted | `a_lost_carriers_next_ssh_stream_reaches_no_handler_at_on` | `20261217-080914Z-34211-000000` | daemon/grants/spike.rs:566 |

**How to read the rows:**

- The doctest rows, their control included, also make `mesh` a default feature of `proxenos-ipc`,
  because `discriminate-doc` takes no features (owed/release-readiness/t9/145). So that control
  ran on a tree one line off the head (`rr-coord-roles-m4-14`). On a clean tree the six doctests
  pass in the workspace's doctest run. CI run 50002214697 lists each by name, on Linux, macOS and
  Windows. The control's seventh doctest is not this PR's. A doctest row's line is where the
  doctest starts: it fails as a whole, because the code in it compiled.
- The predictions were written before the batch's uncited trial, by reading the code at this head.
  Their author also had the results of earlier uncited runs of most of these splices, at older
  commits. Three rows' lines rest partly on them: the ping-stream row's, on how short its earlier
  run was, and the two agora rows', on where their earlier runs failed. The files the checkers
  read were made from that list after the trial, by a script that reads no result.
- The poisoned-lock row's first panic, at `carrier.rs:458`, is its fixture's, which poisons the
  lock. The checker reads the first panic, so its file holds 458 for this row and not the list's
  line. The failure is at 482, read by eye.
- The row where the attendant drops the ping stream is a race between the drop and the next
  write. Line 20197 was its prediction; 20177 was named beforehand as the other line it could
  fail at.
- The `proxenos-mesh` control printed "27 tests run: 27 passed (1 leaky)". nextest put its LEAK
  mark on `each_admission_follows_the_last_install`. The prediction stated none, so the checker
  marks that row DIFF, the batch's only one. No other run of the batch shows the mark.
  owed/release-readiness/t9/62 holds like observations.

**What no splice covers:**

- Each of the three daemon splices ran at one SSH posture, not at all three.
- No splice gives a seat's two presence tasks a gate each.
- Nothing proves that a refusal is marked under the lock that judged the peer.
- The splice of a private promotion needs J1, so it comes with milestone 3.

## The rest of part 1 as built (close text, 2026-12-25)

This closes what #864 left: milestone 3 (J1, the local-slot clauses of the sweep and of
registration, F1) and milestone 4's G1 and E1, with pins 7, 9, 10, 11, 12 and 15 and the rest of
pins 3 and 8. The sentences left out of the approved texts are back in their files, with stoa for
a2a.

**Whom it concerns.** A seat whose own certificate has no capability key. A peer with no key was
already refused by #864's hook and its check at each request. So this part closes no way in for a
stranger or for a relay's coordinator. It restrains the keyless seat itself, and it makes one order
(registration before use) a matter of types.

| Pin | What shipped | Pinned by | Deviation |
|---|---|---|---|
| 3, rest | A dialed connection that is used is always registered, so the sweep finds it | `a_held_outbound_stoa_call_ends_when_its_target_loses_its_key` | none |
| 7 | A grant covers an operation only while this seat and the peer it names have a key, on every path that reads coverage | `a_peer_with_no_key_is_denied_and_the_grants_other_peer_is_not`, `a_seat_with_no_key_authorizes_nothing`, `membership_is_reported_before_a_missing_key`, `a_lost_key_denies_whichever_of_the_two_lists_came_first`, and own and peer key as dimensions of `the_two_reads_match_the_oracle_and_the_naming_read` | none |
| 8, rest | A keyless seat's calls reach nobody after a rebind either | `a_seat_without_a_key_dials_nobody_but_for_coordination` | none |
| 9 | A keyless seat schedules no presence dial and polls no learned coordinator; its configured coordinators stay; a key brings both back with no restart | `a_seat_without_a_key_schedules_no_dial_until_it_has_one`, `a_seat_that_starts_without_a_key_still_polls_its_configured_coordinator`, `the_key_is_back_only_with_a_list_that_gives_the_seat_one`, `a_scheduled_dial_asks_the_latest_list_before_it_leaves`, `a_keyless_peer_is_never_scheduled_for_presence` | The last test is for the site row on keyed targets, which had no pin |
| 10 | No ordinary call of a keyless seat reaches a target | `a_seat_without_a_key_dials_nobody_but_for_coordination` | The join protocol has no case: choice C is coordination only |
| 11 | A seat that loses its key closes what it dialed; what a peer dialed stays, unless it rests on a grant | `a_seat_that_loses_its_key_closes_what_it_dialed_and_nothing_else`, `a_call_after_the_key_is_lost_rides_no_cached_connection`, `the_connection_close_table` | See "What it served under a grant" |
| 12, 15 | A dialed connection carries nothing before registration's yes, across the loss of either end's key, a removal and a lost answer | `a_dialed_connection_carries_nothing_before_registrations_yes`, and three `compile_fail` doctests in `proxenos-ipc` | none |

**What the design did not say, and what was built:**

- **What it served under a grant.** The design gives the local close to connections the seat dialed.
  With G1 no grant covers anything on a keyless seat, so its sweep also closes the ssh-agent
  connections on which it had served a key and, except under the `audit` posture, the ssh connections
  on which it had admitted a service. The seat's log says `keyless(local)` and the peer reads
  `revoked` (`rr-dist-18-label-1`). Pinned by
  `what_a_seat_without_a_key_served_closes_with_the_reason_of_its_own_end` for the closes and their
  reasons, and in the daemon by `a_seat_that_lost_its_own_key_retains_no_stream_but_at_audit` and
  `a_seat_that_lost_its_own_key_retains_no_served_key_at_any_posture` for what the real handlers keep.
- **E1's name.** The reason is `no_capability_key`, and it has a sentence for the reader inside a
  sandbox, which every reason needs since the design was written (`rr-operator-e1-name-2`).
- **The coordinator client's dial.** It is never registered, so J1 gives it a call of its own,
  `dial_coordination`, which speaks `proxenos/coord/1` and nothing else.
- **The text of a refused registration.** The caller reads that the seat "stopped admitting this
  connection", not "the peer", because the seat's own key may be the one that is gone.

### The proofs of this part

One batch, at `d3368fdaf11eb59a62513da7eee33962727bd1d2`, started 2026-12-25 at 19:49 PST, on a
Mac. That commit's code is the code of `968e1d9feb2648fa33abcd3f8e927bf3a009c6e8`, which the
review read. Each row changes the code with one patch and runs one test through panoptest:
`discriminate-package`, with `mesh` on for `proxenos-mesh`, `proxenos-ipc` and
`proxenos-daemon`, or `discriminate-doc` for the doctests. All 48 rows, from 37 patches, were
caught (MET: 1 run, 1 failed), each at the line predicted for it. The six controls run the same
tests with no splice, and all passed. The patches, the predictions and the run order were frozen
by hash before the batch.

| Control | Run | Counts |
|---|---|---|
| `proxenos-mesh` | `20261226-034950Z-97356-000000` | 13 run, 0 failed |
| `proxenos-ipc` | `20261226-035014Z-8865-000000` | 1 run, 0 failed |
| `proxenos-grants` | `20261226-035021Z-12271-000000` | 3 run, 0 failed |
| `proxenos-kernel` | `20261226-035022Z-13062-000000` | 1 run, 0 failed |
| `proxenos-daemon` | `20261226-035023Z-13961-000000` | 2 run, 0 failed |
| `proxenos-ipc`, doctests | `20261226-035025Z-14925-000000` | 10 run, 0 failed |

| Pin | What the splice changes | Test | Run | Failed at |
|---|---|---|---|---|
| 3 | a stoa call's connection is handed out without being registered | `a_held_outbound_stoa_call_ends_when_its_target_loses_its_key` | `20261226-035056Z-26857-000000` | mesh/supervisor.rs:22373 |
| 7 | the peer's key is asked before its membership | `membership_is_reported_before_a_missing_key` | `20261226-035646Z-71200-000000` | grants/tests/keyless_table.rs:275 |
| 7 | the grant checks do not ask for this seat's key | `a_seat_with_no_key_authorizes_nothing` | `20261226-035649Z-71863-000000` | grants/tests/keyless_table.rs:183 |
| 7 | the grant checks do not ask for the peer's key | `a_peer_with_no_key_is_denied_and_the_grants_other_peer_is_not` | `20261226-035651Z-72985-000000` | grants/tests/keyless_table.rs:119 |
| 7 | the grant checks do not ask for this seat's key | `a_lost_key_denies_whichever_of_the_two_lists_came_first` | `20261226-035653Z-74307-000000` | kernel/grant_plane.rs:1669 |
| 7 | the grant checks do not ask for the peer's key | `a_lost_key_denies_whichever_of_the_two_lists_came_first` | `20261226-035658Z-76506-000000` | kernel/grant_plane.rs:1669 |
| 7 | the grant checks do not ask for this seat's key | `a_seat_that_lost_its_own_key_retains_no_stream_but_at_audit` | `20261226-035701Z-76721-000000` | daemon/ssh.rs:2226 |
| 7 | the grant checks do not ask for this seat's key | `a_seat_that_lost_its_own_key_retains_no_served_key_at_any_posture` | `20261226-035716Z-77323-000000` | daemon/mesh_ssh_agent/tests.rs:919 |
| 8 | a rebind wraps the view in one that forgets the own key | `a_seat_without_a_key_dials_nobody_but_for_coordination` | `20261226-035303Z-34090-000000` | mesh/supervisor.rs:21366 |
| 8 | a rebind wraps the view in one that forgets the own key | `the_keyless_rule_survives_a_rebind` | `20261226-035315Z-34691-000000` | ipc/transport.rs:4403 |
| 9 | the rule asks the own key before the coordination arm | `a_seat_that_starts_without_a_key_still_polls_its_configured_coordinator` | `20261226-035322Z-35125-000000` | mesh/supervisor.rs:21977 |
| 9 | the return of the key is read and not acted on | `a_seat_that_starts_without_a_key_still_polls_its_configured_coordinator` | `20261226-035348Z-36339-000000` | mesh/supervisor.rs:21977 |
| 9 | neither scheduling nor the last check asks about the key | `a_seat_without_a_key_schedules_no_dial_until_it_has_one` | `20261226-035409Z-37198-000000` | mesh/supervisor.rs:21808 |
| 9 | a waiting dial is not ended when the key goes | `a_seat_without_a_key_schedules_no_dial_until_it_has_one` | `20261226-035418Z-37671-000000` | mesh/supervisor.rs:21178 |
| 9 | a dial asks nothing more before it leaves | `a_seat_without_a_key_schedules_no_dial_until_it_has_one` | `20261226-035443Z-38645-000000` | mesh/supervisor.rs:21814 |
| 9 | the token that ends waiting dials is never renewed | `a_seat_without_a_key_schedules_no_dial_until_it_has_one` | `20261226-035454Z-39609-000000` | mesh/supervisor.rs:21178 |
| 9 | the return of the key is read and not acted on | `a_seat_without_a_key_schedules_no_dial_until_it_has_one` | `20261226-035519Z-40706-000000` | mesh/supervisor.rs:21179 |
| 9 | learned coordinators are still polled | `a_seat_without_a_key_schedules_no_dial_until_it_has_one` | `20261226-035542Z-41848-000000` | mesh/supervisor.rs:21795 |
| 9 | a target is judged by membership alone | `a_keyless_peer_is_never_scheduled_for_presence` | `20261226-035548Z-42719-000000` | mesh/supervisor.rs:21926 |
| 9 | a dial asks nothing more before it leaves | `a_scheduled_dial_asks_the_latest_list_before_it_leaves` | `20261226-035556Z-46428-000000` | mesh/supervisor.rs:21895 |
| 9 | an ended wait asks the member list alone | `a_seat_without_a_key_schedules_no_dial_until_it_has_one` | `20261226-035605Z-50756-000000` | mesh/supervisor.rs:21814 |
| 9 | a wait that ran out does not ask the member list | `a_scheduled_dial_asks_the_latest_list_before_it_leaves` | `20261226-035613Z-54055-000000` | mesh/supervisor.rs:21895 |
| 9 | a seat that the list drops counts as keyed again | `the_key_is_back_only_with_a_list_that_gives_the_seat_one` | `20261226-035619Z-57283-000000` | mesh/supervisor.rs:21842 |
| 9 | a key once missing reads as missing for good | `the_key_is_back_only_with_a_list_that_gives_the_seat_one` | `20261226-035628Z-62022-000000` | mesh/supervisor.rs:21843 |
| 9 | every seat outside the list counts as keyless | `the_key_is_back_only_with_a_list_that_gives_the_seat_one` | `20261226-035637Z-66397-000000` | mesh/supervisor.rs:21843 |
| 9 | a poisoned lock counts as a key | `the_key_is_back_only_with_a_list_that_gives_the_seat_one` | `20261226-035641Z-70306-000000` | mesh/supervisor.rs:21854 |
| 10 | `before_connect` accepts a keyless seat's dial; the after-handshake check stays | `a_seat_without_a_key_dials_nobody_but_for_coordination` | `20261226-035246Z-32938-000000` | mesh/supervisor.rs:21366 |
| 10 | the rule does not ask about this seat's own key | `a_seat_without_a_key_dials_nobody_but_for_coordination` | `20261226-035255Z-33586-000000` | mesh/supervisor.rs:21366 |
| 11 | the sweep does not ask about this seat's own key | `a_seat_that_loses_its_key_closes_what_it_dialed_and_nothing_else` | `20261226-035131Z-28538-000000` | mesh/supervisor.rs:21424 |
| 11 | the sweep does not ask about this seat's own key | `a_call_after_the_key_is_lost_rides_no_cached_connection` | `20261226-035139Z-28979-000000` | mesh/supervisor.rs:21256 |
| 11 | a lost own key is reported as the peer's | `the_connection_close_table` | `20261226-035158Z-29765-000000` | mesh/supervisor.rs:21076 |
| 11 | a lost own key is reported as the peer's | `a_call_after_the_key_is_lost_rides_no_cached_connection` | `20261226-035202Z-30090-000000` | mesh/supervisor.rs:21679 |
| 11 | a lost own key closes accepted connections too | `a_seat_that_loses_its_key_closes_what_it_dialed_and_nothing_else` | `20261226-035207Z-30406-000000` | mesh/supervisor.rs:21429 |
| 11 | a lost own key closes accepted connections too | `the_connection_close_table` | `20261226-035211Z-30701-000000` | mesh/supervisor.rs:21076 |
| 11 | a close for want of a grant never names the own key | `what_a_seat_without_a_key_served_closes_with_the_reason_of_its_own_end` | `20261226-035215Z-31005-000000` | mesh/supervisor.rs:21546 |
| 11 | what was served closes with the bytes for what was dialed | `what_a_seat_without_a_key_served_closes_with_the_reason_of_its_own_end` | `20261226-035222Z-31500-000000` | mesh/supervisor.rs:21550 |
| 11 | the own key is named before the own membership | `what_a_seat_without_a_key_served_closes_with_the_reason_of_its_own_end` | `20261226-035229Z-31844-000000` | mesh/supervisor.rs:21578 |
| 11 | the ssh sweep always says `grant-revoked` | `what_a_seat_without_a_key_served_closes_with_the_reason_of_its_own_end` | `20261226-035234Z-32176-000000` | mesh/supervisor.rs:21550 |
| 11 | the agent sweep always says `grant-revoked` | `what_a_seat_without_a_key_served_closes_with_the_reason_of_its_own_end` | `20261226-035238Z-32458-000000` | mesh/supervisor.rs:21552 |
| 12, 15 | stoa and inference get the usable connection before registration checks | `a_dialed_connection_carries_nothing_before_registrations_yes` | `20261226-035026Z-15828-000000` | mesh/supervisor.rs:20965 |
| 12, 15 | ssh gets it before registration checks | `a_dialed_connection_carries_nothing_before_registrations_yes` | `20261226-035033Z-19278-000000` | mesh/supervisor.rs:20966 |
| 12, 15 | the agent protocol gets it before registration checks | `a_dialed_connection_carries_nothing_before_registrations_yes` | `20261226-035042Z-24325-000000` | mesh/supervisor.rs:20966 |
| 12, 15 | the presence pinger starts before the check | `a_dialed_connection_carries_nothing_before_registrations_yes` | `20261226-035048Z-25971-000000` | mesh/supervisor.rs:21008 |
| 12 | registration does not ask about this seat's own key | `a_dialed_connection_carries_nothing_before_registrations_yes` | `20261226-035118Z-27658-000000` | mesh/supervisor.rs:20965 |
| 15 | a candidate of another bind is closed and its entry stays | `a_candidate_of_another_bind_is_closed_and_never_served` | `20261226-035123Z-28060-000000` | mesh/supervisor.rs:20631 |
| 15 | `Candidate` gets a public `open_stream` | the doctest on `Candidate` for `dial`, line 387 | `20261226-035724Z-83574-000000` | ipc/transport.rs:387 |
| 15 | `Candidate` gets a public `open_stream` | the doctest on `Candidate` for `dial_with_relay`, line 395 | `20261226-035727Z-84538-000000` | ipc/transport.rs:395 |
| 15 | `dial_coordination` takes a protocol | the doctest on `dial_coordination`, line 1943 | `20261226-035729Z-85398-000000` | ipc/transport.rs:1943 |

**How to read the rows:**

- The rows for pins 3, 12 and 15 hold the splice of a private promotion that the first batch left
  out because it needed J1.
- The doctest rows, their control included, also make `mesh` a default feature of
  `proxenos-ipc`, as in the first batch (owed/release-readiness/t9/145). The control ran all ten
  `compile_fail` doctests of `transport.rs`.
- Which test each splice should turn red was written down before the kit's first trial, with these
  exceptions: one row whose test was left open between two (an ended wait that asks the member list
  alone), three second rows for splices that turned a further test red in the trial, and the splice
  that asks the own key before the coordination arm, added after it. The lines come from the
  uncited trials, on the same code, and not from reading alone.
- There were four uncited trials, in a scratch clone. One was stopped after its controls. In the
  second, every splice but one turned a test red; that one did not build, because it added a public
  method without documentation. The third ran it again, corrected, with the added splice. The
  fourth tried the script that runs a row.
- The poisoned-lock row's first panic, at `supervisor.rs:21849`, is its fixture's, which poisons
  the lock. The failure is at 21854.
- The `proxenos-mesh` control passed with nextest's LEAK mark on one test,
  `a_candidate_of_another_bind_is_closed_and_never_served`. The predictions allowed for a mark
  there: the trial had shown one in six of its runs, on three other tests.

**What no splice covers:**

- What closes on a lost own key is judged with the supervisor's test handlers. Only two rows use the
  daemon's real ones, and for retention alone.
- The presence splice starts the pinger before the check. The attendant has no splice of its own.
- The texts of the log lines about the key.
- The property test on key coverage has no row here. Its splice, with this seat's key not asked, is
  cited in the `Re-verified:` line of `968e1d9feb2648fa33abcd3f8e927bf3a009c6e8`.
