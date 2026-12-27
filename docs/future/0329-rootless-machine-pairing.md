# future/0329 — Rootless machine pairing: local inference between two machines without a phone root

> **Status:** Open
> **Kind:** design-input
> **Blocking:** Not blocking. A design note, not a plan: it records the shape agreed for pairing
> two machines that have no phone root, the rules that shape touches, and three open questions. No
> code, no rule change. Trigger: a plan to build pairing, which first takes the note's open
> questions and the rule changes it names to the operator.

## What

Today a machine reaches another machine's models only as a member of a phone-rooted mesh. The mesh
supervisor refuses to start without a readable pinned root (`MeshSupervisor::start`,
`crates/proxenos-mesh/src/supervisor.rs:5166-5172`), and a seat's admission accepts a peer only
if its key is in the one phone-rooted member set (`crates/proxenos-ipc/src/transport.rs:678-681`).
A person with two machines and no phone root (a laptop, and a desktop with a GPU) has no supported
way to send the laptop's model requests to the desktop's models. The HTTP inference listener
refuses any address that is not loopback, and
`docs/future/0021-host-listener-disclosure-and-non-loopback.md` records why that refusal stays.

This note describes **pairing**: two machines trust each other's key for one narrow service, with
no root, no membership and no relay.

## The shape

The operator agreed to this shape and decided four of the reviewers' six challenges to it; the
arbiter ruled on the other two. The decisions are written into the items below and listed under
"Challenges to the shape, decided".

1. **Pairing is an action, at both machines, and its words are bound to the attempt.** A person
   runs a pair command on each machine within a short window. Each machine shows eight words and
   asks the person to enter the other machine's words, read from that machine's screen. The
   pairing completes only if the words entered at each machine equal the words it computes. The
   words cover both machines' keys, the roles (item 5) and fresh values from both sides of this
   attempt, and each side proves it holds the capability key it presents. So they are NOT the
   existing key-binding words, which hash two long-lived keys alone
   (`key_binding_confirmation_words`, `crates/proxenos-mesh-cert/src/lib.rs:713-727`): a new
   rendering family under a new domain label (rule 4). Entering the words proves the input
   matched; it does not prove the person read a trusted screen.
2. **One service only.** A host accepts a paired key for inference on the host's LOCAL backends,
   and for nothing else: no commands, no secrets, no hosted backends, no relays, no coordination,
   no stoa operations, no SSH and no agent forwarding. The pairing window and the host's pool
   listing are further things on the wire (see (a) and (b)).
3. **Over the iroh transport, with the client's own daemon forwarding.** The client's harness keeps
   talking to its own daemon's loopback listener. That daemon forwards the request over iroh to the
   paired host. For members today the forwarding half is `MeshInferenceDialer`
   (`crates/proxenos-endpoint/src/mesh_dialer.rs:30-45`, implemented at
   `crates/proxenos-daemon/src/inference.rs:96-172`), present only when the daemon runs the mesh
   with `[mesh].use_fleet_inference` (`crates/proxenos-endpoint/src/mesh_dialer.rs:17-20`); the
   serving half is `crates/proxenos-daemon/src/inference.rs:253-479`. No relay is used, so the two
   machines must reach each other directly: on one LAN, a routed private network, or a directly
   routed public address. On macOS, pairing waits for native discovery or a fixed address (see
   "Challenges to the shape, decided").
4. **Pairing and phone-rooted membership exclude each other.** A machine with a root refuses to
   pair, and a join refuses while the machine holds a pair: the person removes it first. A paired
   key never vouches for a member and is never carried into a membership.
5. **The pair list is the only standing state, one-way, one pair.** Each entry names the peer's key
   and this machine's role toward it: *serves* (it accepts that peer's requests) or *uses* (it
   sends requests to that peer). Service in both directions is two entries, one each way. For now
   a machine pairs with ONE peer, so its list holds at most two entries, one each way. An empty
   list means the machine accepts and sends nothing. A list command shows the entries and a
   remove command ends one; removing is the off switch, and there is no other. Each machine's
   list is its own: removing an entry stops that machine's side and changes nothing on the peer.
6. **No `config.toml` key.** Pairing adds no setting to `<state_dir>/config.toml`.
7. **Routing.** A paired host's pools route as fleet pools do, except that a local candidate wins a
   tie for the same model id. Pools keep their native model ids, with no pair-qualified naming, so
   ADR 0018's namespace stands (`docs/decisions/0018-cross-node-model-namespace.md:33-35`).

## How pairing keeps the loopback refusal intact

`future/0021` refuses an IP:port HTTP listener off the loopback, because the loopback bound is what
makes one key that names no caller, without TLS, acceptable there (its trigger 1). Pairing opens no
off-loopback HTTP listener:

- The HTTP inference listener stays loopback-only, enforced at daemon startup
  (`crates/proxenos-daemon/src/main.rs:1857-1862`), at bind (`ensure_loopback`,
  `crates/proxenos-endpoint/src/lib.rs:170-181`) and at accept (`LoopbackOnly`, `:251`), with the
  browser Origin/Host guard on top. Pairing changes none of these, nor the rule that a multi-seat
  host disables that listener.
- Pairing does open a network-facing iroh endpoint. A paired request crosses the network only
  inside an iroh connection, whose handshake proves the peer's endpoint key. An address or a
  bearer token alone never establishes the peer's identity; what further authority a request
  carries is (c)'s question.
- A build must hand a paired request to the serving core directly. It must never splice the iroh
  stream to `127.0.0.1:<http_listen>`: such a splice would pass all three loopback checks and be
  attributed as the host's own loopback caller. The SSH bridge splices to a local destination
  today (`crates/proxenos-mesh/src/lib.rs:47`), so the shortcut is at hand.

On the client, the loopback listener asks for one key that names no caller, and brokered sandbox
channels route through the same daemon. Once paired, a local request that routing sends to the
pair spends the host's models. The forward carries no session today: a nil `on_behalf_of`
(`crates/proxenos-daemon/src/inference.rs:129-133`).

## The rules pairing touches

Pairing as shaped cannot be built under today's normative text. Each sentence below would need an
amendment, or a design that satisfies it; every such change is the operator's. This note proposes
no wording.

1. **Admission, registration and carrier admission.** A seat admits only members, at the handshake
   and in both directions (`crates/proxenos-ipc/src/transport.rs:678-694`). "A handshake alone
   licenses neither a serving task nor a later request": a seat's connection serves only after
   registration, and every request needs a fresh carrier admission against the installed set
   (`docs/architecture/invariants.md:5017-5023`; `membership_close`,
   `crates/proxenos-mesh/src/supervisor.rs:1000-1003`; the outbound side registers before first
   use, `crates/proxenos-mesh/src/inference.rs:807-809`).
2. **The seat boundary and the signed envelope.** Per-principal authentication lives at the mesh
   ingress as a verified `Requestor::FleetPeer` carried by a signed envelope
   (`docs/architecture/invariants.md:810-813`), and "per-principal authority crosses nodes ONLY as
   a signed envelope" (`:5816-5818`). The existing envelope cannot authorize a pair: its issuer and
   audience must both resolve in a member set (`crates/proxenos-mesh-cert/src/envelope.rs:420-475`),
   and a trust-affecting change is a new envelope `format_version` (`invariants.md:4811-4813`).
3. **Identity bindings.** "an identity↔`EndpointId` binding is real ONLY when signed by the
   phone-rooted certificate chain" (`docs/architecture/invariants.md:4342-4347`).
4. **The words' contract.** The key-binding words are "Presentation-only: never on the wire, never
   an identifier, never compared by machines", and "A procedure, not a control"
   (`crates/proxenos-mesh-cert/src/lib.rs:699-712`; ADR 0030,
   `docs/decisions/0030-device-identity-returns-to-uuid.md:369-374`). Pairing makes the entered
   words a gate a machine checks. A changed use would take a new rendering family under a new
   domain label, the form the crate takes for a second rendering
   (`crates/proxenos-mesh-cert/src/lib.rs:675-680`).
5. **Mesh enablement.** "runtime enablement stays config-gated (`[mesh]` table presence = mesh
   on)" (`docs/architecture/invariants.md:4670-4671`). A pairing endpoint with no `[mesh]` table
   and no config key sits outside that sentence.
6. **Capability issuance.** "Issuance needs an issuing session everywhere", and "ONE check site
   runs with no calling session" (`docs/architecture/invariants.md:361-365`, `:328-331`); a
   capability binds only to a task, a session or a user (`CapabilityBinding`,
   `crates/proxenos-capabilities/src/lib.rs:111-121`). New consequential operations must name the
   grant that gates them (`invariants.md:318-320`).
7. **The client's authority to use a remote machine.** For members it is the operator's
   `use_fleet_inference` opt-in, which is both the blanket-grant election and the local
   authorization (`crates/proxenos-capabilities/src/grant.rs:489-497`;
   `docs/prds/byzantion/phase-4-fleet-aware-routing.md:273-277`; wired at
   `crates/proxenos-daemon/src/main.rs:898-899`). With no config key, what authorizes outbound use
   is open.
8. **Pool visibility and the fleet namespace.** Pool visibility is peer-to-peer over stoa, the
   fleet view is RAM-only and keyed by device UUID, with verify-on-ingest
   (`docs/architecture/invariants.md:4818-4822`; ADR 0017 decision 3,
   `docs/decisions/0017-fleet-inference-data-plane.md:58-63`, which names the channel's earlier
   ALPN, `proxenos/a2a/1`; the fleet operations moved to stoa,
   `crates/proxenos-mesh/src/lib.rs:49`). The namespace is the union of native model ids with no
   node qualifiers (ADR 0018, `docs/decisions/0018-cross-node-model-namespace.md:33-35`). Stoa's
   `query_pools` is gated by `PoolManage` (`crates/proxenos-daemon/src/stoa.rs:182`).
9. **The requester variants.** `docs/architecture/invariants.md:235-237` lists the `Requestor`
   variants.
10. **Join, leave and startup exclusion.** They share one exclusion; the person stops the daemon
    before a join (`docs/architecture/invariants.md:3355-3361`;
    `crates/proxenos-daemon/src/main.rs:269-280`), and the base join refuses any installed root
    (`crates/proxenos-daemon/src/join/install.rs:305-312`).
    Shape item 4 adds a second refusal (a held pair) to the same join.
11. **LAN discovery.** mDNS LAN discovery follows the platform default "when mesh is on", with
    `lan_discovery = false` to disable it anywhere, and "The service name `proxenosv1` is
    append-only like the ALPN registry" (`docs/architecture/invariants.md:4989-5004`). A serving
    machine that announces with no `[mesh]` table and no config key (shape item 6, and the
    discovery requirement under "What a build must settle") sits outside both the default and the
    opt-out.

## The three open questions (none is decided here)

Each goes to the operator before any plan. Nothing in this note approves any of them. A "no" to
(a) means pairing, as shaped, is not built.

### (a) Admission for the pairing window and for a paired key

Pairing needs two things rules 1 and 3 do not allow. During the window each side needs a handshake
with a key that is not yet paired, so that it can receive the other's key; a dial needs the peer's
id first (`crates/proxenos-ipc/src/transport.rs:300-304`), so finding a candidate id before dialing
is separate from checking its binding afterward. After the window, a paired key must be admitted,
registered and admitted per request for the one service.

Every option needs a pairing admission predicate on the host, and an amendment the operator
approves. The options differ in where that predicate sits:

- **A pairing view on the seat's endpoint.**
  - *For:* it reuses the hook, which stays mandatory and runs before any stream.
  - *Against:* it is the first non-member admission on a seat. `admits` takes no protocol
    (`crates/proxenos-ipc/src/transport.rs:607`), and the only protocol-aware answer today is the
    keyless rule, mapped to fixed close reasons (`:800-813`). So a per-protocol limit for pairs
    needs a new check and close reason. Registration and carrier admission (rule 1) still
    refuse a non-member, so the supervisor would need a pair-aware predicate too.
- **A separate endpoint bound by an exemption.** Agora's exempt endpoints are bound with their own
  view and skip registration (`RegistrationExemption`, `crates/proxenos-ipc/src/transport.rs:440-466`;
  the bind at `:1279-1290`).
  - *For:* the seat's own admission view and supervisor stay unchanged. "Every mesh endpoint
    carries the rule unless its bind names an exemption" (`docs/architecture/invariants.md:5025-5026`)
    already allows a named exemption.
  - *Against:* the exemption list is "agora's" today, binds exactly one protocol (`alpn()`,
    `:461-466`) and never inference (`:456-458`). A seat entry needs approval for inference on an
    exempt endpoint, and for more than one protocol if (b) needs two. Skipping registration needs
    an independently enforced replacement for what registration protects.
- **Either of the above, with the window on its own short-lived endpoint.** A door-class endpoint
  exists only while a window is open, with the relay door's limits. The standing endpoint then
  admits paired keys only, and binds nothing while the list is empty. The precedent is the join
  step's short-lived endpoint for `proxenos/submit/1` (`crates/proxenos-mesh/src/lib.rs:51`).
  - *For:* stranger-facing traffic never reaches the standing endpoint.
  - *Against:* two endpoints and their lifecycles.

### (b) The service id for paired inference, and for the window

The window, the pool listing and the inference requests may need one protocol id or several. A
connection made during the window must never be able to list or serve, even after the window ends,
so the window should not share an id with paired inference.

- **A new ALPN** (for example `proxenos/pair-inference/1`; the name is not chosen).
  - *For:* the paired path can be refused as a whole by protocol; the registry shows it plainly; it
    can never be confused with the envelope-gated member plane. It can carry the pool listing, so
    pairing never needs stoa.
  - *Against:* an ALPN is wire-visible and append-only forever. A listing on it is a second pool
    visibility path beside stoa (rule 8), and it needs its own authorization and audit. The
    inference body cap stays ONE across all planes (`docs/architecture/invariants.md:3132-3133`).
- **Reuse `proxenos/inference/1`.**
  - *For:* no new wire name.
  - *Against:* its registry row is normative: "envelope-gated", "offered IFF `serve_inference` is
    configured" (`docs/architecture/invariants.md:4866-4868`). The registry records re-purposing a
    bound string as a correction, never a precedent (`crates/proxenos-mesh/src/lib.rs:45`). The
    serving loop takes carrier admission against the member set before each request (rule 1), and
    the handler refuses a request with no envelope as `malformed`
    (`crates/proxenos-daemon/src/inference.rs:269-271`). A second authority mode under one ALPN
    invites a downgrade. The listing still needs a home: admitting stoa widens pairing past one
    service, and a list sent once at pairing goes stale.

Sharing framing code is a separate implementation choice: either option could reuse the frame pump
behind its own admission and authorization checks.

### (c) The requester kind, and the authority behind a paired request

A paired request cannot pass `verify_envelope` (rule 2), so the host needs a second authority
check, and it must remain a capability check (rule 6).

The requester kind:
- **A new `Requestor` variant** (for example one carrying only the TLS-proven endpoint key).
  - *For:* attribution names the pair as a pair; audit can never confuse a pair with a member. The
    enum is already `#[non_exhaustive]` (`crates/proxenos-types/src/lib.rs:273`).
  - *Against:* every site that matches on `Requestor` must decide what a pair may do; the variant
    list is normative text (rule 9). The serving record `mesh.inference_served` names "the verified
    envelope issuer" by device UUID (`crates/proxenos-daemon/src/inference.rs:406-412`), so it needs
    new append-only fields or a new kind.
- **Reuse `FleetPeer`.**
  - *For:* no new variant.
  - *Against:* its `device_uuid` is "resolved by envelope verification against the serving seat's
    installed `AuthorizedSet`" (`crates/proxenos-types/src/lib.rs:299-303`). An invented or empty
    UUID cannot truthfully name a pair, and the record would still need a discriminator and an
    approved change of meaning. It also conflicts with shape item 4.

The authority behind the request:
- **The paired list is the grant.** The nearest precedent is "Possession of the channel IS the
  inference grant in v1 (no `LlmInference` capability; a first-class one is a recorded v2
  multi-principal question)" (`docs/architecture/invariants.md:3166-3168`), which covers a local
  sandbox channel, not a remote machine. *Against:* without a normative exception, a bare
  allow-list does not meet rule 6.
- **A host-local capability, checked at request time.** The host's capability engine judges each
  paired request against the list entry. *Against:* which session issued it, and how a
  sessionless remote request is checked, both run into rule 6.
- **A grant minted at pairing.** *Against:* issuance needs a session (rule 6); a stored grant is a
  second standing state beside the list (shape item 5); a new grant variant or field is
  append-only on the wire.
- **A pair-bound signed envelope.** The client signs with its capability key, which the words
  already cover, and the host verifies against the list entry, keeping the per-request model
  check. *Against:* it is a new envelope `format_version` (rule 2), and it still needs rule 6's
  answer for the host's side.

And on the client (rule 7): does a *uses* entry itself authorize every eligible local caller,
brokered sandboxes included, to send requests to the pair, and how do scope and removal limit
that?

## The alternative rejected: a standing setting

A standing opt-in or opt-out setting (a `config.toml` key such as "pairing enabled") is the
alternative rejected. The pair list already says what the machine accepts and sends. A second
switch can disagree with it (off with an entry listed, or on with none), which is two things to
check and explain where one suffices.

What the rejection costs: the member path's precedent for this same service is a standing key per
direction, absent = OFF (`serve_inference` and `use_fleet_inference`,
`crates/proxenos-daemon/src/config.rs:230-236`, `:304-307`). With one-way entries (item 5) a
client-only machine needs no setting: it holds a *uses* entry only. A pause on an untrusted network
still means removing the entry and pairing again later.

## Challenges to the shape, decided

Reviewers challenged six parts of the shape. The operator decided four, and the arbiter ruled on
the standing setting and on finding the peer on macOS; the decisions are in the shape above.

- **The words as the only authenticator (item 1).** The existing words hash two long-lived keys
  (`crates/proxenos-mesh-cert/src/lib.rs:713-727`), sized at 64 bits against a compromised composer
  and called "still modest" (`:692-697`), so a matching key pair can be searched for ahead of time
  against a known target. *Decided:* the words are bound to the attempt: both keys, the roles,
  fresh values from both sides, and proof of holding the capability key. Each received key is
  also checked for form (`docs/architecture/invariants.md:5583-5586`).
- **No standing setting (item 6).** *Decided:* the earlier choice stands. One-way entries give a
  client-only machine without a setting; the pause cost is stated above.
- **A join and existing pairs (item 4).** A join that deleted pairings would touch state the join
  does not own, and an interrupted join could leave them half-dropped while the peer kept an
  accepting entry. *Decided:* a join refuses while a pair is held, which mirrors "a machine with a
  root refuses to pair".
- **Finding the peer on macOS (items 3 and 6).** With no `[mesh]` table there is no LAN discovery
  today (`crates/proxenos-daemon/src/config.rs:222-229`). On macOS the built-in discovery is off
  because its private UDP 5353 socket starves the system's Bonjour
  (`crates/proxenos-daemon/src/mesh.rs:29-36`; the native fix is `future/0054`), and the iroh port
  is OS-chosen (`:46-48`). *Decided:* no shape change; pairing on a Mac waits for native discovery
  or a fixed address.
- **A paired host attracting traffic (item 7).** A peer's pool metadata is self-reported and feeds
  routing (`crates/proxenos-routing/src/snapshot.rs:190-205`). *Decided:* paired pools route like
  fleet pools, and a local candidate wins a tie for the same model id. A paired host can still win
  where it is not tied; that is accepted, within one pair the person made at both machines.
- **More than one pair, and direction (item 5).** Several pairs would mix pools from different
  owners in one namespace, and two-way serving would make a client-only laptop keep an off-box
  listener. *Decided:* one-way entries with roles, and one pair per machine for now.

## What a build must settle (findings and two requirements; not questions for this note)

- **Requirement: discovery privacy.** Today a LAN announcement names Proxenos and the machine's
  endpoint key: it appears as `<endpoint-id>._proxenosv1._udp.local`
  (`LAN_DISCOVERY_SERVICE_NAME`, `crates/proxenos-mesh/src/lib.rs:272-282`). A serving machine
  must instead announce under an opaque name derived from the pair, which changes over time, so a
  stranger on the same network sees no named Proxenos machine. Its presence can still be seen: an
  announcement and the traffic it answers are there to observe. How a name that rotates and
  differs per pair fits the append-only service-name rule is open (rule 11). Before a pair exists
  there is nothing to derive the name from, so how the window finds its peer is the build's to
  settle under the same rule. The Mac's native discovery (item 3) carries the same requirement.
  A serving machine also presents a transport key made for that pair, never its mesh key: a
  direct dial reaches the handshake before admission refuses it
  (`crates/proxenos-ipc/src/transport.rs:678-681`, `:1049-1051`), and the handshake shows the
  serving key. At the serving handshake, the per-pair key keeps the mesh key from strangers and
  differs between pairs, but it stays the same for the pair's life, so a stranger who dials can
  still recognise the machine across networks. Which key the pairing window presents, and whether
  the per-pair key rotates or the handshake hides it, are open for the build.
- **Requirement: the role is chosen while pairing.** The person picks *serves* or *uses* during
  the pair command (item 5's roles), and the serving side shows then, in plain words, that the
  machine will announce itself on the networks it joins. There is no first-launch choice and no
  config key (item 6): the pair entry's role is the switch. Advertising only on networks marked
  as trusted is not part of the shape.
- **Keys.** `proxd identity` already makes a machine's two mesh keys if absent, under the shared
  exclusion, and prints the key-binding words (`crates/proxenos-daemon/src/join.rs:175-206`). A
  serving machine's transport key is made for the pair (the discovery-privacy requirement). A
  build says whether pairing uses the mesh keys anywhere else; if it does, a former pair still
  knows them after the pair is removed and the machine joins, which weakens shape item 4's "never
  carried into a membership". An existing transport identity must never be silently replaced.
- **Exclusion, ordering and recovery.** Pair completion, removal, join and startup share one
  exclusion, with a last root check before a pairing is written and a last pair check before a
  join writes. Startup refuses if both a root and a non-empty pair list exist. Durable removal is ordered
  before new admissions and outbound sends. Removal invalidates live connections, in-flight
  streams, pending dials, cached pools and any open window, on both the serving and the client
  side. The hook does not tear down live connections
  (`crates/proxenos-ipc/src/transport.rs:684-688`); for members the supervisor does
  (`docs/architecture/invariants.md:4766-4771`). A paired client also needs some signal of the
  host's presence, so it does not stall dialing a host that is away.
- **Custody of the list.** The list is a trust anchor: whoever can write it gets service. It needs
  the custody the other trust files have, Windows owner and DACL included. An unreadable list
  refuses startup, as an unreadable snapshot does (`docs/architecture/invariants.md:290-293`); the
  runtime behaviour when it becomes unreadable is a separate decision. A removed peer that keeps
  its entry, and an old list file that reappears, both need an answer.
- **The pair operations.** Pair and remove are consequential: each needs its capability check, its
  audit with a requestor, and its IPC tags, all append-only, with errors inside the eight frozen
  IPC codes. List is a local read gated by a capability check, which already writes
  `capability.checked`/`capability.denied`, and needs no audit kind of its own
  (`docs/architecture/invariants.md:6017-6023`). "Has a root" needs one definition.
- **Mesh-less builds.** A build without the `mesh` feature refuses a `[mesh]` table at startup
  (`crates/proxenos-daemon/src/config.rs:848-858`); it must decide what it does with a non-empty
  pairing state.
- **Stranger-facing limits.** The relay door bounds more than live connections per source (which
  is all the per-source cap counts, `crates/proxenos-ipc/src/transport.rs:837-839`): a box-wide
  cap, read and answer deadlines, and a size cap before parsing
  (`crates/proxenos-agora/src/door.rs:14-24`). A direct dial carries no id before the handshake
  (`transport.rs:1045-1051`). A pairing window needs the same, plus bounds on attempt rate and on
  pending confirmations, no prompts to the person, and attention to what address information a
  failed attempt reveals. Remote-driven refusals need an audit budget, as on the ssh-agent tenant
  (`docs/architecture/invariants.md:6474-6478`).
- **Binding and reachability.** iroh's default bind is `0.0.0.0` and `[::]` at an OS-chosen port,
  and a single exact address is also supported (`BindAddr`, `crates/proxenos-ipc/src/transport.rs:1000-1008`);
  which one pairing uses is a build decision. The router port mapping is configured apart from
  the relay mode, and is off today only for the relay's door (`:1412`, `:1427-1431`). Admission
  would still refuse strangers, so this is exposure, not a bypass.
- **Identity in routing.** The client's fleet path is keyed by device UUID throughout: the
  dialer's request (`crates/proxenos-endpoint/src/mesh_dialer.rs:49-51`), the fleet view, and the
  `route.decided` record (`crates/proxenos-routing/src/codec.rs:100-102`). The fleet merge's
  first-writer-wins rule relies on phone-allocated UUIDs that a hijacker cannot choose
  (`docs/architecture/invariants.md:2363-2368`). A pair has none, so it needs an authenticated
  identity, and the local-wins tie (item 7) is a change to the routing engine's scoring that a
  build states and tests.
- **Privacy.** The host sees prompts and replies in plaintext, sandboxed harness traffic included,
  and nothing in the shape binds both machines to one person; the pair command should say so in
  plain words. A dial failure before the first response byte walks on to the next candidate
  (`crates/proxenos-endpoint/src/dispatch.rs:303-311`), so one prompt can reach more than one
  host. Under item 7 a paired pool is eligible as a fleet pool is, including under the seeded
  `Any` alias (`docs/architecture/invariants.md:3001-3005`); the pair command says so.
- **"Local" is a classification.** The mesh serving path refuses a backend that is not classed
  Local (`crates/proxenos-endpoint/src/serve.rs:330-331`). That class is checked at registration
  only, and a dev hatch can admit others (`docs/architecture/invariants.md:4376-4382`).
- **The host's own credentials.** A Local backend that needs one is served with the host's own
  credential, resolved on the host. The `credential.resolved` consumer set is append-only
  (`docs/architecture/invariants.md:3100-3103`), and `serve_target` fixes its consumer behind a
  type that cannot be named outside its crate, with `compile_fail` tripwires
  (`crates/proxenos-endpoint/src/serve.rs:342-356`, `future/0150`). A paired path keeps that
  guard.
- **The join step.** Whatever item 4 becomes changes the join step, which the join-ceremony PRD
  owns (branch `design/join-ceremony` at `612a4a97`, `docs/prds/join-ceremony/README.md`). That is
  a later plan's line, written there.

## What this note does not do

It writes no code, no ADR, no invariant and no rule text. It picks none of (a), (b) or (c), and it
changes no shape item. It sets no window length, no protocol name and no audit kind; each of those
is a later plan's, under the append-only rules.

## Pointers

- `docs/future/0021-host-listener-disclosure-and-non-loopback.md`: the loopback refusal and where
  per-principal authentication lives.
- `crates/proxenos-ipc/src/transport.rs`: `AdmissionHook`, `MembershipView`, `keyless_rule`,
  `RegistrationExemption`, `BindAddr`.
- `crates/proxenos-mesh/src/lib.rs`: the ALPN and service-string registries.
- `crates/proxenos-daemon/src/inference.rs`, `crates/proxenos-endpoint/src/mesh_dialer.rs`,
  `crates/proxenos-endpoint/src/serve.rs`: the two halves of fleet inference and the Local-only
  filter.
- `crates/proxenos-types/src/lib.rs`: `Requestor`.
- `crates/proxenos-mesh-cert/src/lib.rs`, ADR 0030: the key-binding words and their contract.
- `crates/proxenos-daemon/src/join.rs`: `proxd identity` and the join step.
- The join-ceremony PRD, on branch `design/join-ceremony` at `612a4a97` (not on `main`).
