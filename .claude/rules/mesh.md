---
paths:
  - "crates/proxenos-mesh/**"
  - "crates/proxenos-mesh-cert/**"
  - "crates/proxenos-agora/**"
  - "crates/proxenos-grants/**"
  - "crates/proxenos-ssh/**"
  - "crates/proxenos-daemon/**"
  - "crates/proxenos-kernel/**"
  - "crates/proxenos-endpoint/**"
  - "crates/proxenos-ipc/src/transport.rs"
  - "crates/proxenos-ipc/src/lib.rs"
  - "crates/proxenos-pools/src/fleet.rs"
  - "spikes/iroh-mesh/src/**"
  - "spikes/iroh-mesh/examples/**"
  - "spikes/iroh-mesh/README.md"
  - "proto/ipc.proto"
  - "ios/**"
  - "ee/**"
  - "app/src-tauri/src/mesh_config.rs"
  - "app/src-tauri/src/ceremony.rs"
  - "app/src-tauri/src/fleet.rs"
  - "app/src-tauri/src/grants.rs"
  - "app/src-tauri/tests/fixtures/ceremony/**"
  - "tools/gortyn-*/**"
  - "tools/fleet/**"
---

# Mesh + grant plane — invariant headlines (path-scoped)

Headlines only. Full normative text: `docs/architecture/invariants.md` §"Mesh
coordinator & device identity" + §"Factor-signed grant plane". Maintenance: a
new headline for this subtree goes HERE, never into CLAUDE.md; CLAUDE.md keeps
only cross-cutting rules.

### Mesh coordinator & device identity
- The mesh address IS the Ed25519 iroh `EndpointId`; a name binding is
  authoritative ONLY via a phone-rooted-chain signature — the coordinator
  publishes, never signs.
- Transport is iroh behind the `MeshTransport` seam — the `mesh` feature ON by
  default, on at runtime by the `[mesh]` table or the join file; the membership
  gate applies symmetrically (dial-side too); a dial a relay attributes to a
  non-member goes unanswered before the handshake; relays are self-hosted only.
- A seat's 64 handshake slots are shared out before the handshake: at most 32 to
  unproven direct addresses, then QUIC Retry; at most 8 per proven source (an
  IPv4 address, an IPv6 /48); at most 48 direct ones together, here and at a
  relay's coordinator, then unanswered; at most 32 relayed ones per endpoint id,
  then unanswered. A relay's coordinator gives relayed dials 4 per endpoint id
  and, hosted, 16 per mesh, the last 16 only to a mesh that holds none. A seat
  gives up an unfinished relayed handshake after 10 s; every other unfinished
  one is given up after 30.
- An ended handshake keeps its slot 3 s at every mesh endpoint, unless it
  finished under a member's key or, by relay, under the key that the relay
  named; at the snapshot door every one does.
- A hosted relay replaces its coordinator's endpoint after 450,000 arrivals, at
  most every 2 minutes, the old one out of the relay first (two 5 s waits, then
  anyway, logged if still held); one that closed by itself at most every 30 s;
  slots, revocations and relay connections stay.
- A hosted coordinator serves 8 sessions of a machine in a mesh, 512 of a mesh,
  2,048 in all; past one the oldest ends. While 8, 64 or 256 closed ones are left,
  a new dial goes unanswered before its handshake. 4 streams, 64 KiB waiting each way; a
  request 2 KiB until a fetch has bound it, then 1 MiB and 2 KiB; room for large
  requests and directory answers: one a machine, 4 MiB a mesh, 32 MiB the box.
- A mesh endpoint limits each connection, at every bind and rebind: 32 MiB sent
  and not yet read, 100 streams both ways, no one-way stream, no datagram; 64 KiB
  and one stream until the admission hook has let the peer in. The snapshot door
  and a hosted coordinator have tighter limits.
- One member's connections that a seat keeps at a time: 16 stoa, 288 inference
  (256 served), 4 each for SSH, SSH agent, presence, coordinator and keryx; one
  more is closed before it is registered, `<protocol>-connection-limit`.
- iroh resolves from crates.io at a floor of `1.7.0` (upstream's path-open
  dedup from 1.4.0, n0-computer/iroh#4551, `docs/future/0121` A; 1.5.0's
  relay and noq fixes; 1.7.0's post-quantum key exchange by default); no
  vendor, no exact pin. Each iroh version move is a
  security review: the ignored spin repro both ways (`discriminate-ignored`),
  the lock diffed by edges, and the mixed-version interop matrix
  (`iroh-interop-matrix`).
- The mesh endpoint resolves names through the system's nameservers only:
  iroh's public resolver fallback is off, and a system resolver failure is a
  resolution failure.
- Cert/snapshot formats are v3 (ADRs 0019/0030), strict v3-only verifiers;
  the byzantion/1.2 freeze discipline stands; verifier policy is
  strictness-only.
- The supervisor sweeps revoked live connections every tick; the ALPN registry
  is append-only (`proxenos/ssh/1`'s sweep clause is guarded at the
  admitted-services WRITE site, not by conn-kind scoping); mesh config is
  file-only (`[mesh]`, and under it the join file), `verifier_policy` absent =
  Production.
- A member with no capability key (an empty slot in the installed snapshot) is
  refused at every door a seat serves, `proxenos/coord/1` included, and dialled
  for `proxenos/coord/1` only; a keyless seat itself dials for that only, and
  its sweep closes what it dialled. The admission hook decides it on every
  endpoint whose bind names no exemption, and every membership view states its
  answer. The sweep closes supervised connections whose peer became keyless;
  outgoing coordinator clients survive. A grant denies an operation when its
  enforcing seat or operation-named peer is keyless. agora names its exemption;
  its admission is unchanged. Incoming service requires positive registration
  through a mandatory handoff. A mandatory service boundary denies fresh
  admission to a keyless or absent carrier; prior admissions are not undone.
  Ordinary outbound first use requires positive registration through a
  mandatory handoff.
- The member-cert ceiling is remaining-life (90 d + 1 d at `verify_cert`,
  the last check) and DROPS a cert, never refuses a snapshot; seats and
  relays heal a ceiling drop (a clock that was behind) inside the install
  gate, on the SAME installed bytes at the same epoch (`source=reevaluate`; a
  hosted slot at most once in 60 s), never re-verifying otherwise; an expired
  drop stays sticky.
- `proxenos-agora` is distribution + naming, never enforcement/signing —
  RAM-only ZDR state, verify-on-ingest, install-iff-greater, the directory
  advisory-only.
- Seats hand each other the member list and the grant set over
  `proxenos/keryx/1`: distribution only, each file through the seat's one install
  gate; no coordinator carries a grant set. Both prove their capability key first
  (grant 30; the issuer must be the connection's own peer) and say nothing of what
  they have before. The list goes first, and a seat takes no set from one that says
  it has a newer list, unless its own gate refused that list. On unless `[mesh]
  serve_signed_state = false`, which still takes and still answers.
- fsn1 is GRADUATED: the durable SE root under `Production`, permanently.
- External-signer minting keeps the ⑥ stamping discipline; the iOS shim is
  marshaling-only; the committed mesh-cert vectors are the cross-language
  conformance contract.
- Proxenos Root's egress is BOUNDED, its only system URL hand-offs are the
  two pinned policy links, and the ten ceremony/signing files stay
  byte-unchanged apart from listed, exact transitions — asserted by
  `ios/tools/assert-bounded-egress.sh`, on the real tree in CI.
- The ceremony request schema is v5 (ADR 0030 + the Chunk-E grant block):
  the structural `existing`/`new` split, phone-allocated uuids, REQUIRED
  `installed_epoch` AND `grants` (a closed `op`; signer-owned fields refuse
  by presence; the grant-seq floor refuse-never-skip-ahead); Proxenos Root
  accepts v5 ONLY.
- The phone's request decoder refuses one member's endpoint as another's
  capability key. Its key history (`keyHistory`: what members gave up) warns and
  refuses nothing, is never signed or exported, and its stored names never
  change.
- The phone signs only from the records its review showed, with the stored root,
  and never an epoch at or below one whose files its export list holds from this
  root; a signing's files reach that list in one step, after its record is saved.
- The relay ceiling is seat-side: effective = authorized ∩ `relay_selection`,
  never widens; out-of-ceiling dial hints STRIP, never refuse; a relay URL from
  LAN discovery is dropped, always.
- The coordinator serving half is EMBEDDED in proxd (ADR 0020),
  `serve_coordinator` default-false; served traffic never audited; the RELAY
  half never enters proxd. `mesh.snapshot_rejected` emission is bounded
  per source (from another seat: per handing seat) AT THE GATE (memo +
  tick-refilled budget, `suppressed` rolled up;
  a refused re-evaluate's row is bounded by its per-epoch latch instead). A
  live listing counts before a kept one, a coordinator's own word first; a
  member that the seat had a session with is dropped only on a live word, and
  not within 72 h of its last session.
- The hosted multi-tenant relay is entitlement-gated (ADR 0028): paid voucher
  AND verified-snapshot membership, NO exempt path (QUIC address discovery on
  UDP 7842 answers any prober and relays nothing); RAM-only, ZDR-green.
- A hosted slot's install gate decides in ONE step with pruning for every
  intake: a member's publish (still registered), the snapshot door (still
  registered AND FILLED). The door, under its own key, admits nobody: paid
  voucher + a root-signed, strictly newer candidate naming the
  handshake-proven submitter, signature before epoch; one refusal; no per-root
  charge; a per-source cap before the handshake, its own relay setting;
  RAM-only bar debug lines, off by default.
- A filled hosted slot is bounded: 512 connections for a mesh, 8 for an
  endpoint (its oldest is closed), 640 and 16 with those marked for closing. A
  certificate pass, except the boot file's, runs off the workers, one at a time
  for a mesh; the checks ahead of it can only refuse or answer "already
  current". A published list (at most 2,048 certificates, 1 MiB) keeps the
  mesh's one place in the queue after its publisher heard "busy"; only a higher
  epoch that finds room takes it over.
- The seat boundary is ENFORCED at the mesh ingress (envelope-gated dispatch,
  `FleetPeer` attribution); the host listener gained nothing.
- A FIRST bind on the Apple rail confirms liveness with the App Store Server
  API and fails CLOSED; only signed fields decide.
- The mesh-status read (tag 98) is RAM-only advisory; `gate_reason` is the ONE
  relay-authored field — UNTRUSTED, length-bounded twice, classified into
  project-authored copy.
- The app's ceremony composer is ceiling-only over unchanged membership; the
  phone's diff + replay ledger remain the gate — the app never signs.
- LLM Root composes a renewal, one added machine (its eight words entered
  first) or the build's own relay with its keyless coordinator, with grants
  `none`; its `installed_epoch` is no rollback check (the restore witness, the
  anchor and the list of signed files are).
- The fleet inference data plane is envelope-gated and sweep-covered
  (`proxenos/inference/1`, grant 25); hosted never offered cross-node; one
  member has 256 connections and 256 MiB of request bodies, then `saturated`.
- On Windows an `ssh/1` stream reaches only the running `sshd` service's
  process: its port's holders are checked before the spend, its connection
  before any byte; unreadable refuses, at every posture (`future/0284`).
- The ssh dial door (tag 102) refuses ENTIRELY pre-switch (tag-91 contract;
  its own seat `bad_request`); the pin store (`<state_dir>/ssh/host-pins`)
  pins first connect AT THIS DOOR, refuses a mismatch pre-splice, re-pins on
  removal; unset ⇒ `unavailable`; relayed reasons only the registered
  `DenyReason` strings a target can author (the 12,
  `target_service_unverified` and `no_capability_key`; the 4
  `LOCAL_ONLY_REASONS` approval outcomes are refused).
- Two doors, one ladder (gortyn/phase-5): tag 102 and the egress `.mesh` branch
  share the dialer, `SshDial` and the pin store, with ONE trust divergence —
  the branch refuses an unpinned seat and never pins; the cap is the branch's
  alone; each door's precedence is its own, pinned by the `two_door_*` table.
- The cert binds authorization; mutable operational policy lives in the
  coordinator/`ee/` layer (ADR 0012).
- Self-host has no plaintext mode: backends are localhost-only behind the
  encrypted mesh; a non-loopback local `endpoint_url` refuses `bad_request`.
- A `device_uuid` is permanently bound to its first enrollment — re-enrolling
  means a NEW identity, never a retired one (ADR 0030; tombstones detect
  reuse).
- Device/root signing is P-256/ECDSA, hardware-resident, exactly one algorithm
  per cert `format_version`; three keys kept distinct.
- A cert's Ed25519 key slots are validated by the validator, not by their
  consumers: canonical and **exactly prime order** at mint AND `verify_cert`;
  envelope clause 3 uses `verify_strict` — a low-order slot admits a forgery
  needing no private key.

### Factor-signed grant plane (gortyn/phase-1, ADR 0029)
- Enforcement is `off`/`audit`/`on`, default off; arming with the mesh off
  refuses startup.
- An unreadable mesh snapshot, kept member list, grant set or kept grant set
  refuses start on every OS (only NotFound is absent), and so does a kept grant
  set that does not verify; a start never goes back behind the newest
  root-signed list, nor behind the newest grant set the seat had installed
  (invariants.md names the cases where either does not hold).
- Install is iff-strictly-greater on `seq`, a park is not a rejection, and a
  strictly-newer install wakes the mesh sweep (the tick is the backstop); the
  seat names itself by SOLE binding (a tie resolves to none) and an unownable
  seat authorizes nothing.
- ONE staleness predicate serves the verdict and the read; the 3 `grant.*`
  kinds are append-only; `set_installed` carries the anchor + the revoked ids.
- Tag 99 is a local `SystemMetadata` read returning the whole set in signed
  order, never a verdict; `GrantObserve` is the recorded split with two
  triggers, one of which (a stoa grant-read op) fails open.
- Runtime approval CONSUMES, never creates (gortyn/phase-6, ADR 0034): a
  `human_in_loop` record spends only at the local agent door of the seat with
  the enrolled factor (Touch ID, or a YubiKey PIN + touch at that seat), after
  every standing candidate, one sheet daemon-wide, fallback only before
  readiness; its four reasons are local-only and the tenant never prompts.

### The `proxenos/ssh-agent/1` tenant (gortyn/4.1–4.6)
- BORN GATED: the key-holding seat's `ssh-signing` verdict is enforced at
  EVERY posture for a peer (the requester TYPE, not a posture read); the
  requester resolves per REQUEST from the connection via ONE snapshot, never
  the wire; an expired cert or a self-dial refuses; it is the sole parser.
- Agent connections sweep at KEY granularity (recorded AND acknowledged before
  upstream contact; the write-site guard is the control); framed, never 0-RTT,
  no directory string; the slot is recorded, never authority; refusal rows are
  budgeted per (peer, reason) with MEASURED numbers.

**The DIALING seat (gortyn/4.3; full text: invariants.md §grant plane).**
- A forwarding door runs NO grant verdict and never reads its seat's posture;
  its filter is tag 28 then `AgentForward{[its target]}` per request at the ONE
  shared capability site (required value exactly `{target}`, never empty);
  hygiene stays LOCAL — a refused message puts zero frames on the wire.
- One local connection ↔ one stream, opened at the first CROSSING message and
  never re-opened; a failed open, lost stream or wire violation closes the
  local connection (a dialer-seen violation RESETS); a refusal is final for
  its request; nothing ever falls back to this seat's own agent.
- The relay gate records a remote reason only if registered here AND not one
  the door authors nor a local-only approval outcome (the 38 of 47; the 5
  `DOOR_AUTHORED_REASONS` and the 4 `LOCAL_ONLY_REASONS`, each scraped), else
  `unregistered_refusal_reason`; a PATH failure is `peer_unreachable` /
  `stream_lost`, never `upstream_*`.
- A target equal to the local seat never dials (`self_dial`); each door's
  streams are capped below the key-holding seat's per-peer bound by a const
  assertion — per DOOR, not per seat (`docs/future/0122`).

**The HOST agent door (gortyn/4.4; full text: invariants.md's `agent.*` and
launch-defaults config bullets).**
- `ssh_agent_forward_seat` DECLARES a door (a socket; on Windows a pipe) and
  grants nothing: authority is the OWNER's live User-bound pair (tag 28 +
  `AgentForward{[seat]}`), checked per REQUEST with no calling session, the
  only session-less check; nothing mints; rows name the owner, an EMPTY
  `sandbox_id`, and send no slot.
- The door is the IPC listener's SIBLING (ONE derivation each). On Unix a
  socket in the runtime directory: a runtime dir at/under the state dir, or not
  private, refuses STARTUP early, so its reach never exceeds the IPC
  listener's; ancestors are assumed protected (`docs/future/0127`). On Windows
  the daemon pipe's `-agent` twin, bound through the host pipe's own call
  (owner + `LocalSystem` DACL), admitting by `pipe_client_refusal`: proxd's own
  process refused whatever its identity, then strict SID equality
  (`LocalSystem` refused); session is not a boundary.
- `enable --identity-agent` holds the socket to the same standard on Unix
  (`lstat`, never a connect); on Windows only a pipe-namespace listing (never
  an open, no owner check: PRD Q-2), refusing a name Win32 rewrites, written as
  `//./pipe/<name>`. A Firecracker or AVF guest does not reach a host socket
  through a shared folder (measured), so a bind of the runtime dir does not
  give it the door; a self-targeted seat refuses before the bind;
  close reason `door_closed`; the relay gate is the dialing seat's.

**Evaluated on the fleet (gortyn/4.6; `results/M4.6-real-fleet.md`).**
- G5's forwarding overhead is a JOIN, never a wall clock: `added` is the
  dialer's row minus the key holder's, paired on (`correlation_id`,
  `request_index`), less K's path RTT — a per-peer smoothed proxy
  (`docs/future/0138`); RETAINED at p95 5,482 µs against 5 ms.
- Counted budgets were MEASURED live: a use is spent at the VERDICT (a lost
  reply still consumes it), and no set installs mid-leg (`docs/future/0111`:
  the row's `counted` flag now comes from the verdict's own spend; that fix's
  audit is open).
- Revocation on the fleet is an ATTRIBUTED close: the key holder's
  `mesh_closed` row and the dialer's log line naming the peer, code 2 and the
  reason, asserted before the held upstream releases.

**Windows seats in the tenant (gortyn/phase-8; full text: invariants.md's
key-holding seat and launch-defaults config bullets; `results/M8.5-real-fleet.md`).**
- A Windows seat dials AND serves `proxenos/ssh-agent/1`: the upstream is the
  OpenSSH agent's pipe, admitted only when its OWNER is `LocalSystem` or the
  daemon's own SID, else `upstream_unavailable` before any frame; the HCS
  sandbox tier still has no agent door (refused typed).
- Windows seats keep LAN `:22`, key-only, beside the mesh (decision 9 as
  re-amended): the scanner gate exempts an `expect=open` seat's exposure only,
  never an inconclusive leg.
