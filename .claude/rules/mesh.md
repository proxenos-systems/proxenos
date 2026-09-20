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
  default, runtime `[mesh]`-table-gated; the membership gate applies
  symmetrically (dial-side too); relays are self-hosted only.
- Cert/snapshot formats are v3 (ADRs 0019/0030), strict v3-only verifiers;
  the byzantion/1.2 freeze discipline stands; verifier policy is
  strictness-only.
- The supervisor sweeps revoked live connections every tick; the ALPN registry
  is append-only (`proxenos/ssh/1`'s sweep clause is guarded at the
  admitted-services WRITE site, not by conn-kind scoping); `[mesh]` config is
  file-only, `verifier_policy` absent = Production.
- `proxenos-agora` is distribution + naming, never enforcement/signing —
  RAM-only ZDR state, verify-on-ingest, install-iff-greater, the directory
  advisory-only.
- fsn1 is GRADUATED: the durable SE root under `Production`, permanently.
- External-signer minting keeps the ⑥ stamping discipline; the iOS shim is
  marshaling-only; the committed mesh-cert vectors are the cross-language
  conformance contract.
- Proxenos Root's egress is BOUNDED and the nine ceremony/signing files stay
  byte-unchanged — asserted by `ios/tools/assert-bounded-egress.sh`.
- The ceremony request schema is v5 (ADR 0030 + the Chunk-E grant block):
  the structural `existing`/`new` split, phone-allocated uuids, REQUIRED
  `installed_epoch` AND `grants` (a closed `op`; signer-owned fields refuse
  by presence; the grant-seq floor refuse-never-skip-ahead); Proxenos Root
  accepts v5 ONLY.
- The relay ceiling is seat-side: effective = authorized ∩ `relay_selection`,
  never widens; out-of-ceiling dial hints STRIP, never refuse.
- The coordinator serving half is EMBEDDED in proxd (ADR 0020),
  `serve_coordinator` default-false; served traffic never audited; the RELAY
  half never enters proxd. `mesh.snapshot_rejected` emission is bounded
  per source AT THE GATE (memo + tick-refilled budget, `suppressed` rolled up).
- The hosted multi-tenant relay is entitlement-gated (ADR 0028): paid voucher
  AND verified-snapshot membership, NO exempt path; RAM-only, ZDR-green.
- The seat boundary is ENFORCED at the mesh ingress (envelope-gated dispatch,
  `FleetPeer` attribution); the host listener gained nothing.
- A FIRST bind on the Apple rail confirms liveness with the App Store Server
  API and fails CLOSED; only signed fields decide.
- The mesh-status read (tag 98) is RAM-only advisory; `gate_reason` is the ONE
  relay-authored field — UNTRUSTED, length-bounded twice, classified into
  project-authored copy.
- The app's ceremony composer is ceiling-only over unchanged membership; the
  phone's diff + replay ledger remain the gate — the app never signs.
- The fleet inference data plane is envelope-gated and sweep-covered
  (`proxenos/inference/1`, grant 25); hosted never offered cross-node.
- The ssh dial door (tag 102) refuses ENTIRELY pre-switch (tag-91 contract);
  the pin store (`<state_dir>/ssh/host-pins`, known_hosts format) pins first
  connect, refuses a mismatch pre-splice naming the seat, re-pins on removal;
  unset ⇒ `unavailable`; refusal reasons relay only from the registered 12.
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
- Enforcement is `off`/`audit`/`on`, default off; arming without `[mesh]`
  refuses startup.
- Install is iff-strictly-greater on `seq`, a park is not a rejection, and a
  strictly-newer install wakes the mesh sweep (the tick is the backstop); the
  seat names itself by SOLE binding (a tie resolves to none) and an unownable
  seat authorizes nothing.
- ONE staleness predicate serves the verdict and the read; the 3 `grant.*`
  kinds are append-only; `set_installed` carries the anchor + the revoked ids.
- Tag 99 is a local `SystemMetadata` read returning the whole set in signed
  order, never a verdict; `GrantObserve` is the recorded split with two
  triggers, one of which (an a2a grant-read op) fails open.

### The `proxenos/agent/1` tenant (gortyn/4.1–4.3)
- The tenant is BORN GATED: the key-holding seat's `ssh-signing` verdict is
  enforced at EVERY posture for a peer (a property of the requester TYPE,
  never a posture read); the requester is resolved per REQUEST from the
  connection through the same membership snapshot the verdict uses, an expired
  requester cert refuses, and nothing on the wire names it; a seat dialing
  itself refuses; only raw agent-protocol messages cross and the key-holding
  seat is the sole authority parser.
- Agent connections sweep at KEY granularity (the key is recorded AND
  acknowledged before upstream contact; the write-site guard is the control);
  one local connection ↔ one stream for life; `/1` is framed, never 0-RTT,
  publishes no directory string, and its attestation slot is must-ignore,
  seat-attested, never authority; refusal rows are budgeted per (peer, reason)
  and the budget's numbers are MEASURED, not chosen.

**The DIALING seat (gortyn/4.3).**
- A forwarding door runs NO grant verdict and never reads its own seat's
  posture — grants are scoped to the ENFORCING seat. It drives phase 3's pure
  driver under one constant pass-through coverage, and its rows leave
  `posture`, `key_covered` and `advisory_denial` EMPTY.
- Its filter is the two engine-plane capabilities, tag 28 then
  `AgentForward{[its target]}`, re-checked per request at the ONE capability
  site both doors share; the required value is always the exact one-element
  set, never empty (the lattice bottom). Protocol hygiene stays LOCAL: a
  forbidden type, a malformed blob or a tainted connection puts zero frames on
  the wire.
- One local connection ↔ one stream, opened at the first CROSSING message and
  never re-opened: a failed open, a lost stream or a wire violation answers
  FAILURE and closes the local connection, and nothing ever falls back to this
  seat's own agent. A refusal is final for its request; a dialer-detected wire
  violation RESETS rather than FINs.
- A remote reason is recorded only if it is in this seat's OWN registered
  vocabulary AND is not one this door itself authors (the 36 = the broker's 34
  + the key holder's 2; the excluded 5 are declared ONCE beside the gate and
  scraped against the door's sources), else the one fixed
  `unregistered_refusal_reason`; a PATH failure is `peer_unreachable` /
  `stream_lost`, never `upstream_*`. A target equal to the local seat never
  dials. Each door's concurrent streams are capped below
  the key-holding seat's per-peer bound, structurally.

**The HOST agent door (gortyn/4.4).**
- `ssh_agent_forward_seat` DECLARES a socket and grants nothing: the door's
  authority is the OWNER's live User-bound pair (tag 28 + `AgentForward`
  covering exactly that seat), selected per REQUEST and checked at the ONE
  capability site with no calling session — the only session-less check in
  the tree; no daemon code path mints. Its rows name the owner with no
  session and an EMPTY `sandbox_id`, and its open frame carries no slot.
- The door is the IPC socket's SIBLING in the runtime directory (ONE
  derivation, `proxenos_ipc::agent_door_socket_path`); configuring the door
  refuses a runtime directory lexically at or under the state dir, early:
  its only gate is uid equality, which a container-tier sandbox passes,
  so its reach must never exceed the IPC listener's. The parent is verified,
  never created or chmodded; a runtime directory that is not private refuses
  STARTUP, early. Only that directory is verified; its ancestors must stay
  protected from replacement by other users (sticky protection where writable).
  `enable --identity-agent` holds the socket to the same
  standard before pointing ssh at it (an `lstat`, never a connect). An explicit
  bind exposing runtime still reaches the door after N12 warns; its absent
  attestation slot does not prove an unsandboxed caller (`docs/future/0125`).
- A seat equal to the local seat refuses after the boot snapshot installs and
  before the bind (a scrape pins the order); the door's close reason is
  `door_closed`; the relay gate is the dialing seat's (the 36).
