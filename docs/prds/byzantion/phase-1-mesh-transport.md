# PRD: byzantion/phase-1 — Mesh transport (iroh substrate, relay, cert freeze, daemon presence)

> **Status:** OPEN (opened 2026-07-01, on the iroh graduation — ADR 0015 Accepted,
> PR #47 merge `c478e84`). The substrate this phase builds on is already in-tree:
> the `MeshTransport` seam + H1 `AdmissionHook` in `crates/proxenos-ipc` (behind the
> OFF-by-default `mesh` cargo feature) and the DeviceCert/`AuthorizedSet` in
> `crates/proxenos-mesh-cert`, with the spike retained at `spikes/iroh-mesh/` as the
> recorded-evidence vehicle.
> **Read first (verify against the tree — don't trust this PRD's summaries):**
> [ADR 0015](../../decisions/0015-mesh-transport-iroh.md) — its Consequences section
> is the ledger this milestone set is seeded from (the promoted ENTRY gate, the
> format-freeze checklist — five items there, extended to SEVEN by
> [ADR 0016](../../decisions/0016-cert-format-multi-authority-reservations.md) —
> the honest-costs bullets, the deferred items);
> the spike plan + evidence (`docs/spikes/iroh-mesh-transport.md`,
> `spikes/iroh-mesh/results/`); `crates/proxenos-mesh-cert/README.md` + `src/lib.rs`;
> `crates/proxenos-ipc/src/transport.rs`; `invariants.md` "Mesh coordinator & device
> identity"; ADRs [0010](../../decisions/0010-coordinator-open-closed.md) /
> [0011](../../decisions/0011-device-cert-format-and-trust-chain.md) /
> [0012](../../decisions/0012-zero-knowledge-boundary.md) /
> [0014](../../decisions/0014-trust-posture-and-recovery-reservation.md);
> `future/0022` (the capability envelope this phase does NOT build) and
> `future/0033` (the v2 data-plane note 0015 rewrote onto iroh).
> **Entry gate (inherited, front-loaded, discharged first):** the self-hosted
> **`RelayMode::Custom` relay round-trip** (M1.1). The spike demonstrated NO relay
> traversal (H3a ran `RelayMode::Disabled`; H3b proved only that the n0 preset
> binds), and the n0 hosted relay is architecturally prohibited for production — so
> the guaranteed-connectivity path behind hostile NATs is unproven until this gate
> passes. Promoted by ADR 0015 from the H3c cost item; the phase-9→10 inherited-gate
> pattern.
> **M1.1 status: DISCHARGED 2026-07-03** (Stage A LAN de-risk committed `06d7914`;
> Stage B recorded `results/M1.1.jsonl` latest entry — **PASS 18/18, zero
> deferrals**). See the M1.1 milestone section below for the honest
> proven-vs-deferred close text.
> **M1.2 status: CLOSED 2026-07-03 — the cert format is FROZEN** (all seven items
> enforced in `proxenos-mesh-cert`; the fsn1 relay rolled onto the frozen format).
> Close text in the M1.2 milestone section below.
> **Sequencing:** M1.1 (entry gate) → M1.2 (format freeze) → M1.3 (daemon layer) as
> the serialized trunk — M1.2's snapshot epoch is M1.3's teardown trigger, so the
> order is load-bearing. M1.4 (fleet) and M1.5 (iOS) are hardware-gated, discrete,
> end-of-phase (the repo's platform-milestone convention), and depend on the trunk
> but not on each other.
> **Version:** NO bump during the phase (bump-at-close only). Close version:
> **`0.13.0`** — RESOLVED (owner call, 2026-07-02): the 0.x minor is a pure
> progress ledger across phase *tracks*, Byzantion phases included; the CLAUDE.md
> versioning text carries the clause.

## Phase summary

ADR 0015 adopted iroh (QUIC/TLS 1.3, dial-by-`EndpointId`) as the mesh transport
substrate and graduated the spike's durable artifacts: the trait seam, the admission
gate, and the `mesh_ip`-free phone-rooted DeviceCert. What graduated is a *substrate*,
not a working mesh: no relay traversal has ever been demonstrated, two of the five
format-freeze checklist items are undecided/unenforced, and the daemon owns two
responsibilities the seam deliberately does not — tearing down live connections on
revocation (H9's daemon half) and presence/keepalive (H8's finding: iroh does no
liveness detection).

This phase turns the substrate into a proven transport layer: discharge the relay
entry gate on self-hosted infrastructure, complete and freeze the cert format, build
the daemon-side connection supervisor, and then discharge the deferred
hardware-gated evidence (fleet NAT numbers, iOS Secure-Enclave root). It ends where
the coordinator begins: membership distribution, discovery, and cross-node
attribution are byzantion/phase-2+.

## Goals

1. **Discharge the entry gate**: a self-hosted, access-controlled `iroh-relay`
   carrying a real proxd-frame round-trip under `RelayMode::Custom`, with a
   zero-n0 pcap — recorded evidence, same JSONL discipline as the spike.
2. **Freeze the cert format**: all **seven** checklist items (ADR 0015's five,
   extended and tightened by ADR 0016) decided and (where code-bearing) enforced —
   the cert-hash-revocation decision, the signed snapshot epoch, structurally
   enforced symmetric admission, key provenance, and the issuer chain.
3. **Build the daemon layer the seam doesn't own**: a proxd mesh-connection
   supervisor (behind the `mesh` feature) owning revoked-live-connection teardown
   and presence/keepalive above iroh.
4. **Discharge the deferred hardware evidence**: fleet H2/H4-measured/H3b-NAT and
   iOS H6, as discrete end-of-phase milestones with honest proven-vs-deferred close
   text.

## Non-goals

- **The coordinator** (membership/discovery distribution service, ADR 0010/0014) —
  byzantion/phase-2. M1.2's snapshot format is designed *for* the coordinator, but the
  serving/distribution side is out; this phase's AuthorizedSet updates arrive by
  the spike's mechanism (a signed local snapshot), not a network service.
- **`Requestor::FleetPeer` / the cross-host capability envelope** (`future/0022`) —
  mesh *ingress* into the dispatch/attribution path is the coordinator-era work.
  This phase's daemon layer manages connections; it does not route RPCs over them.
- **Routing over the mesh** (byzantion/phase-4), the fleet UI (phase-5), billing
  (phase-6), `ee/` (a later mesh phase per ADR 0010).
- **A TUN adapter / IP-interface presentation** — foreclosed deliberately by
  removing `mesh_ip` (ADR 0015 honest-costs c).
- **PQC** — `format_version` is the sole migration hook; a P-256+PQC hybrid is a
  future version (ADR 0011/0015). H7 stays informational.

## Background

The graduated substrate (read the code; summaries here are orientation only):

- `crates/proxenos-mesh-cert` — pure trust logic, iroh-free, always built:
  `CertPayload` (type-tagged `transport_key_kind` = Ed25519-iroh, `not_before_unix`,
  the three-keys rule enforced at `mint`/`verify`), `DeviceCert`, `RevocationList`
  (device-UUID-scoped, monotonic `seq`), `AuthorizedSet::from_state` (validates
  certs against the root + revocation into a membership set).
- `crates/proxenos-ipc/src/transport.rs` (behind `mesh`) — the
  `MeshTransport`/`MeshConn`/`MeshStream` seam, `IrohTransport`/`IrohConn`, and the
  H1 `AdmissionHook`: iroh's `after_handshake` refuses a peer whose `EndpointId` is
  not in the shared `Arc<RwLock<AuthorizedSet>>`, before any application data.
  `Connection::from_iroh_stream` bridges an iroh bi-stream into the existing framed
  IPC (`H5`).
- The spike (`spikes/iroh-mesh/`) — the recorded evidence + the runnable probe
  harness. `src/bin/relay_deploy.rs` is a **stub** that prints the
  N0-defaults-disabled endpoint-config shape (`presets::Empty`,
  `RelayMode::Custom`, explicit crypto provider). **The
  `scripts/hetzner-cloud-init.sh` + `relay-config.toml.tmpl` named in the spike
  doc's build-order were never authored** — M1.1 authors them; the honest starting
  point is the stub plus the H3a local-relay flow.
- iroh 1.0.1 API facts already paid for (carried in the graduation commit body +
  memory): `Incoming` is IntoFuture (box it); `EndpointHooks: Debug`; dropping a
  `SendStream` sends RESET (finish explicitly); serial accept is a HOL-DoS
  (bounded `FuturesUnordered` in `IrohTransport::accept`).

## Architecture

No new architectural decisions are expected in this phase — it executes ADR 0015's
ledger. The shape:

```
            phone-rooted P-256 MeshRoot (unchanged, ADR 0011)
                          │ signs
            DeviceCert{ endpoint_id, transport_key_kind, not_before/after,
                        role, chain_depth, allowed_routes, capability_pubkey }
                          │ validated into
            AuthorizedSet ◄─── snapshot{ epoch, certs, revocation }   (M1.2)
                          │ shared Arc<RwLock<_>>
      ┌───────────────────┼─────────────────────┐
      │ AdmissionHook (after_handshake, BOTH     │
      │ directions — symmetric, M1.2)            │
      │                                          │
   IrohTransport ──dial/accept──► IrohConn ──► Connection::from_iroh_stream
      │                              ▲
      │ RelayMode::Custom            │ supervised by
      ▼                              │
   self-hosted iroh-relay (M1.1)   proxd mesh supervisor (M1.3):
   access-controlled, never open   revocation teardown + presence/keepalive
```

## Implementation plan (milestones — the executor refines each into a step plan)

**M1.1 — the ENTRY GATE: self-hosted Custom-relay round-trip (first; discharge the
inherited debt).** Deploy `iroh-relay` on a real internet box (Hetzner, per the
spike's H3c plan). Peers on the `presets::Empty` endpoint config (no n0 relay, no
n0 DNS), `RelayMode::Custom` pointed at the box. Wire **iroh-relay's access-control
surface** (`on_connect`/`on_disconnect` + proactive per-`ConnectionId` disconnect on
revocation — the relay-side complement of H9's daemon-side teardown; **never an
open relay**). Authors the deploy artifacts the spike doc promised but never
authored: the cloud-init script + relay config template (+ TLS/domain setup),
starting from the `relay_deploy.rs` stub. Falsifiable pass criteria (recorded as
JSONL in `spikes/iroh-mesh/results/`, the established runtime-computed-pass
discipline):
- a proxd-frame round-trip completes between two peers with the direct path
  blocked (relay-forced), `RelayMode::Custom` only;
- pcap over the full run shows **zero packets to any n0 endpoint**
  (`relay.iroh.network` / `*.iroh.link` / n0 DNS);
- an endpoint *not* in the `AuthorizedSet` is refused at the relay; a revoked
  endpoint's relay connection is proactively disconnected;
- H3c recorded as an output of the same box: relay CPU/mem/egress under synthetic
  load → the cost/latency one-box model.
Verify the iroh-relay access-control API against current docs at milestone start —
don't assert it from memory (the spike's first-hour-verify lesson). If the gate
FAILS (no access-controlled self-hosted relay path exists), stop: that reopens
ADR 0015's relay posture at the ADR level before any further mesh work.

> **M1.1 DISCHARGED 2026-07-03.** All four pass criteria recorded green in one run
> (`results/M1.1.jsonl` latest entry: **PASS, 18/18 evaluated, zero deferrals**;
> the same run discharged the spike's deferred H3a pcap criterion).
> **What's proven:** a real `ClientFrame`/`ServerFrame` round-trip on the GRADUATED
> seam (`IrohTransport::bind`, `RelayMode::Custom` only) across the real internet —
> relay `relay.proxenos.systems` (since renamed `fsn1.relay.proxenos.systems` —
> region-qualified relay names; Hetzner fsn1, embedded iroh-relay 1.0.1 behind
> `MeshAccessControl`, Let's Encrypt TLS-ALPN-01), echo peer on a Hetzner hel1 box
> behind a **dual-stack** all-UDP-except-DNS firewall (direct QUIC physically
> impossible), dialers on US home NAT; selected path = relay, 0 open IP paths;
> stranger refused at the relay; mid-run revocation swap proactively disconnected
> the revoked peer's live relay connection (`found_live_conn=true`) and its redial
> was refused, with the unrevoked peer unaffected; the negative control (relay
> stopped → traffic stops) held; the Mac-side pcap over the full run shows zero n0
> tokens (name-based scan, 446k-line non-vacuous capture). H3c recorded from the
> same relay: DC-driven 32-stream load → 10.6 MB/s aggregate echo payload at relay
> max 44% CPU / 19.6 MB RSS / 1.13 GB egress (per-client-pair websocket is the
> serialization point; a Mac-driven run recorded the home-uplink-capped 2.09 MB/s
> datapoint honestly).
> **Findings worth carrying:** (1) the committed `block-udp` was IPv4-only — on
> dual-stack boxes the direct path escaped over IPv6 (caught by arithmetic:
> 279 MB/s at 1% relay CPU is physically impossible through the relay); the script
> now blocks v4+v6 and the forcing claim depends on it. (2) sslip.io was dropped
> for the relay name: it is not on the Public Suffix List, so all users share one
> Let's Encrypt rate-limit bucket (exhausted as recently as 2026-02) — a real
> subdomain is the reliable posture for standing infra.
> **What's NOT proven here:** daemon-side revoked-connection teardown (the echo
> peer deliberately kept the pre-revocation set — M1.3's job), NAT hole-punch /
> direct-path ratios (M1.4 fleet), and any load beyond the one-box synthetic model.
> **Standing infra:** the fsn1 relay box stays up for M1.3/M1.4 (~€4/mo,
> membership restored to the un-revoked snapshot post-run).

**M1.2 — cert-format freeze completion.** Checklist items ①–③ landed at
graduation (type-tagged slot, device-scoped revocation, `not_before`). ADR 0016
(Accepted 2026-07-03, during M1.1) extended the checklist to **seven** items —
⑥ key-provenance and ⑦ issuer-chain structure — and tightened ⑤ to
authority-scoped epochs. This milestone closes the rest and declares the freeze.
**Spec resolved 2026-07-03 (operator sign-off on the recorded decisions); the
sub-sections below are the executable spec.** Everything lands in
`proxenos-mesh-cert` (always-built, iroh-free, prost-derive — the crate's
existing encoding; there is no `.proto`) and `proxenos-ipc/src/transport.rs`
(behind `mesh`); **no new dependency anywhere.**

> **⑥ semantic pin (ADR 0016 carries the matching ⚠ clarification):** the
> provenance field describes the custody class of the **issuing** key — the key
> whose signature is on the cert, self-attested by the signer — never the
> certified subject keys. A v1 DeviceCert certifies only Ed25519 keys
> (transport + capability), which no secure element reliably implements (ADR
> 0011's own P-256 rationale) and which are software-resident by design, so the
> ADR's "subject key" wording cannot hold. At depth 1 the issuer is the mesh
> root (phone SE/StrongBox; `dev_software` for the in-repo software
> `MeshRoot`); in a future depth-≥2 chain each link describes its own signer,
> so the walk learns custody at every level. This is the only reading
> consistent with "v1 issuers write `se`|`strongbox`", the anticipated token
> list (future/0038's ROOT keystore classes), and ADR 0014's hardware-ROOTED
> posture.

*Resolved decisions (recorded here; invariants.md + the ADRs are annotated at
close — staged texts below):*

- **② closed — cert-hash-scoped revocation: DECLINED.** Device-scoped
  revocation stays the only revocation namespace. The signed snapshot (⑤)
  dissolves the rotation-hygiene case: retiring a superseded cert is *omitting
  it from the next snapshot* — its `EndpointId` leaves the `AuthorizedSet` at
  epoch N+1, atomically with provisioning the replacement, and epoch
  monotonicity blocks resurrection-by-replay. Device-scoped revocation keeps
  its distinct job as the strong negative (a ban independent of what a snapshot
  contains). A second namespace would cost verifier/coordinator/phone-UX
  coherence forever ("revoke device" vs "revoke cert" is a distinction users
  cannot make safely) for a case membership enumeration already covers.
  **Reversibility:** re-openable as a snapshot `format_version` bump — old
  verifiers reject-unknown and fail CLOSED (never the fail-open trap of a
  silently-ignored new revocation field); revocation lists are distributed
  state, not device-held, so re-opening is a verifier upgrade, never a re-pair
  (why ② could be declined while ⑥/⑦ could not). **Recorded trigger:** the
  first presentation-based verification flow — a verifier trusting a
  directly-presented cert without consulting current snapshot membership
  (offline verification; future/0038 depth-≥2 org flows). Absence-from-snapshot
  stops meaning "retired" there, and per-cert revocation becomes real again.
- **⑤ the signed, authority-scoped, snapshot-scoped epoch.** New wire types in
  `proxenos-mesh-cert` (prost-derive; tags one-way from the freeze):
  `SnapshotPayload` — `format_version` u32 (tag 1), `epoch` u64 (tag 2),
  `authority_key_sec1` bytes (tag 3), `certs` repeated `DeviceCert` (tag 4),
  `revocation` optional `RevocationList` (tag 5); `SignedSnapshot` — `payload`
  bytes (1) + `root_sig` bytes (2), mirroring `DeviceCert`. The issuing
  authority signs the payload; **the signature IS the atomicity** — epoch, cert
  set, and revocation are one blob, so a cache cannot serve new revocation with
  an old cert set (the mix-and-match hole the spike's unsigned container really
  has, which becomes load-bearing once ② makes omission the retirement
  mechanism). `SNAPSHOT_FORMAT_VERSION = 1`, reject-unknown from birth
  (versioned-from-birth, ADR 0011's principle — also ②'s reversibility hook and
  the future channel for chain intermediates). Inner artifacts keep their
  individual signatures (shapes append-only; every granularity stays
  independently verifiable through an untrusted cache). `MeshRoot` gains
  `sign_snapshot(epoch, certs, revocation)`; the mint side stamps
  `RevocationPayload.seq = epoch` (`seq` stays wire-valid — tags are one-way —
  but is doc-deprecated; no consumer enforces it). `AuthorizedSet::from_state`
  is REPLACED by `AuthorizedSet::from_snapshot(&SignedSnapshot,
  root_public_sec1, now_unix, policy) -> Result<AuthorizedSet, CertError>`: a
  bad outer signature, an authority mismatch, or an unknown snapshot version is
  a hard `Err` — the consumer keeps its installed set (installing empty on
  tamper would hand a tamperer a mesh-wide DoS lever); individually-invalid
  certs inside a validly-signed snapshot still drop silently. `AuthorizedSet`
  gains `.epoch()`, loses `.revocation_seq()` (a code accessor, not wire).
  Rollback resistance moves to the epoch and stays **caller-owned**, as today:
  install iff `candidate.epoch > installed.epoch` (a byte-identical re-read is
  an idempotent no-op; a fresh consumer starts at 0, authorities publish from
  epoch 1).
- **Authority identity (⑤'s scoping key, and ⑦'s issuer ref): the full SEC1
  root public key bytes** — the exact bytes `root_public_sec1()` emits pin the
  canonical form. Not a hash key-ID (a hash adds a canonical-encoding decision
  *and* a hashing-conformance surface to every future signer — M1.5's Swift/SE
  signer must already produce byte-identical certs, and every extra conformance
  surface is a place that claim silently diverges) and not a name/UUID (an
  authority IS its key; a name→key binding would need a signer above the root —
  circular). **New named invariant (verbatim text staged below): the
  authority/issuer field is a CLAIM, never a key source.** Under future/0038
  multi-authority, a verifier holds a set of pinned roots and matches the claim
  among them — no format break.
- **④ symmetric admission, structural.** `IrohTransport::bind` / `bind_local`
  change `admission: Option<AdmissionHook>` → **`admission: AdmissionHook`**: a
  hookless mesh endpoint becomes unrepresentable through the seam. The
  signature is the real guard; a `compile_fail` doctest documents it and
  catches an `Option`/default creeping back (the `CapabilityCheckPass` doctest
  idiom, honestly weighted). The stranger in the admission test re-binds as a
  **raw `iroh::Endpoint`** — the more faithful attacker model (real strangers
  don't run our constructor). An empty `AuthorizedSet` stays a legitimate hook
  state (deny-all until the first snapshot installs — the fail-closed boot
  posture). **CI:** the mesh lane grows
  `cargo test --doc -p proxenos-ipc --features mesh` — nextest never executes
  doctests and the default doc gate compiles with `mesh` off, so without this
  step the guard is invisible to CI.
- **⑥ key-provenance.** `CertPayload` **tag 12**, `key_provenance` u32 — a
  closed enum on the `transport_key_kind` idiom (wire-trust fields are integer
  discriminants; strings are the audit-surface idiom): `KEY_PROVENANCE_SE = 1`,
  `KEY_PROVENANCE_STRONGBOX = 2`, `KEY_PROVENANCE_DEV_SOFTWARE = 3` (consts
  append-only). **Mint stamps it, never caller-supplied** — the software
  `MeshRoot` always stamps `dev_software` (it cannot honestly claim SE
  custody); the M1.5 iOS signer stamps `se`. Verify rejects unknown values
  (fail closed) and rejects `dev_software` under Production policy.
  **Verifier policy:** a two-variant enum (`Production` | `AllowDevSoftware`),
  a required parameter with NO `Default` — the compiler forces every callsite
  to choose; it selects verifier *strictness* only, never which cryptography
  runs (not algorithm agility; `format_version` stays the sole algorithm hook).
  Recorded evidence states its policy: M1.2–M1.4 run `AllowDevSoftware`
  (software roots); the first Production-policy live evidence is M1.5. (This
  realizes ADR 0016's "dev/test builds" as a runtime posture — build-time
  gating is untenable while the standing relay and the M1.x evidence runs are
  release binaries on software roots, and a cargo feature is worse: feature
  unification would let any crate silently enable acceptance workspace-wide.)
  **Token growth is NOT a `format_version` bump:** a future `tpm2` cert is
  rejected by old verifiers surgically (their `se` certs still pass) until they
  upgrade — 0016's intended fail-closed; `format_version` gates changes to the
  field's *semantics*. The door is the field + reject-unknown, not the token
  list. **H6 wording:** M1.5's byte-identical claim is *format* identity — the
  provenance value legitimately differs between the software stand-in
  (`dev_software`) and the SE root (`se`); the H6 comparison constructs
  expected bytes with `se` on both sides and admits under Production policy.
- **⑦ issuer-chain structure.** `CertPayload` **tag 13**, `issuer_key_sec1`
  bytes. **Mint stamps it with the root's own public key — explicit
  self-rooting, no empty sentinel.** (A sentinel would special-case depth-1
  *out of* the walk — leaving ⑦'s code path dead until 0038, the exact
  retrofit posture the item exists to prevent — and would alias legacy
  tag-13-less certs to "self-rooted", leaving their rejection to a different
  field's check.) Verify runs a real chain walk on every cert: resolve the
  issuer claim byte-equal against the pinned trust anchors → verify the
  signature with the **resolved pinned** key → terminate at the anchor. v1
  input has no intermediates, so the loop runs once, and `chain_depth` gets its
  first enforcement (must be 1); a depth-≥2 cert fails closed — the designed
  old-verifier behavior; intermediates arrive later via the snapshot under a
  `format_version` bump. Deliberately NO `AuthorityCert` type in M1.2 —
  intermediates have no defined shape until future/0038 / future/0035, and
  inventing one now is premature abstraction. **The walk-runs proof is
  falsifiable:** a cert *validly signed by the pinned root* whose
  `issuer_key_sec1` names a different key MUST be rejected — it would pass iff
  the verifier ignored the field, so the test proves the resolution step
  executes and gates.
- **New `CertError` variants** (names indicative): `UnknownKeyProvenance`,
  `DevSoftwareRejected`, `UnknownIssuer`, `UnsupportedChainDepth`,
  `SnapshotAuthorityMismatch`, `UnsupportedSnapshotFormatVersion`.

*Migration — every live consumer moves this milestone.* The spike's unsigned
`Snapshot` (its header names byzantion/1.2 as its successor) is deleted;
`mesh_root.rs` provision emits stage 1/2 as **epochs 1/2**, `relay_server.rs` +
`MeshAccessControl::install_and_sweep` compare epochs, and the m11 scenarios
load `SignedSnapshot`. Old artifacts **re-mint, never convert**: pre-M1.2 certs
lack tags 12/13 (prost decodes 0/empty → the new verifier rejects them — fail
closed, correct); the root key was never persisted, so re-provisioning
generates a fresh root anyway; device iroh secrets are reusable (stable
`EndpointId`s). **Standing-relay rollout (an operational close step, never a
test dependency — the milestone stays hermetic):** rebuild `relay-server` +
`mesh-root`; re-provision the membership artifacts (`dev_software`, epoch 1);
stop the fsn1 relay; deploy binary + `root-pub.sec1` + snapshot together;
start; confirm `snapshot_installed` with the epoch in the relay event log. (An
old binary reading a new snapshot fails decode and keeps its in-memory set —
fail closed; the atomic restart avoids even that window.) `results/M1.1.jsonl`
is historical evidence — never rewritten.

*Test matrix (hermetic: crate tests + the CI mesh lane):*

- `proxenos-mesh-cert` (always-built, in the default gate): mint stamps
  provenance + issuer; the provenance × policy table (`se`/`strongbox` pass
  both policies, `dev_software` passes only `AllowDevSoftware`, unknown values
  fail both); the wrong-issuer walk-runs test; `chain_depth ≠ 1` rejected; a
  legacy raw-signed cert without tags 12/13 rejected; snapshot roundtrip;
  outer-signature tamper → `Err` (never a silently-empty set); authority
  mismatch → `Err`; unknown snapshot `format_version` → `Err`; the epoch
  accessor + caller-side monotonicity contract; all existing guards retained
  (unified slots, validity window, kind/version rejection).
- Proptest + table pairs (the repo convention; committed regressions):
  (1) snapshot tampering — arbitrary byte mutations of a `SignedSnapshot` never
  verify into a *different* membership set (hard `Err` or byte-identical);
  (2) provenance closed-enum — every u32 outside the known set is rejected
  under both policies. ONE new `tests/*_proptest.rs` + ONE sibling `*_table.rs`
  binary, modules consolidated within each (the macOS test-binary-count
  budget).
- `proxenos-ipc` mesh lane: the admission test updated (mandatory hook;
  raw-iroh stranger); the hookless `compile_fail` doctest; the CI lane grows
  the `--doc` step above.
- The spike workspace builds and its unit tests pass (epoch-based
  rollback/sweep in `relay_access`) — run manually, as ever (its own workspace,
  never main-gate).

*The freeze declaration — staged annotations (apply at M1.2 close, verbatim;
nothing below lands before the code does):*

- **ADR 0015** (the format-freeze checklist bullet, after the existing ⚠ ADR
  0016 note): add
  > ✅ **FROZEN at byzantion/1.2 (close date):** all seven items are decided
  > and enforced in `proxenos-mesh-cert`; the format is byte-stable from this
  > point (fielded certs may exist). Cert-hash revocation was DECLINED
  > (snapshot-omission retires a superseded cert; revisit trigger: the first
  > presentation-based verification flow). Any further trust-affecting change
  > is a new cert `format_version` / snapshot `format_version`.
- **ADR 0016** (Status line): append "Discharged at byzantion/1.2 (close date)
  — the seven-item checklist is complete and the freeze declared." (The ⑥
  issuer-custody ⚠ clarification lands with this spec, not at close — see the
  ADR.)
- **invariants.md "Mesh coordinator & device identity":** rewrite the
  seven-item checklist bullet into its frozen form (each item's resolved
  shape: ② declined + trigger; ⑤ `SignedSnapshot` epoch, caller-owned
  monotonicity, hard-`Err` on outer failure; ⑥ u32 closed enum, mint-stamped,
  issuing-key custody; ⑦ explicit issuer + the walk, depth 1 enforced;
  ④ hook-required constructors) and ADD two bullets, full text:
  > **Authority/issuer identity is a claim, never a key source.** The
  > `authority_key_sec1` (snapshot) and `issuer_key_sec1` (cert) fields say
  > which pinned trust anchor to verify against: a verifier MUST resolve them
  > by byte-equality against its out-of-band pinned anchors and verify with the
  > RESOLVED PINNED key — key material embedded in a distributed artifact is
  > never used as a verification key, and an unresolved claim is rejected (fail
  > closed). Both fields live inside the signed payload (no cross-authority
  > replay).
  >
  > **The verifier policy is strictness-only, chosen explicitly.** The
  > `Production` | `AllowDevSoftware` policy enum has no `Default`; every
  > verifier callsite states its posture; `Production` structurally rejects
  > `dev_software`-provenance chains; the policy never selects cryptography
  > (not algorithm agility — `format_version` remains the sole algorithm
  > hook). proxd mesh code constructs `Production` unless an explicit dev
  > config opt-in; recorded evidence names its policy.
- **CLAUDE.md:** the mesh bullet's freeze line becomes one line — "the cert
  format is FROZEN at byzantion/1.2 (all seven items; cert-hash revocation
  declined; authority/issuer refs are claims, never key sources; verifier
  policy is strictness-only — full text in invariants.md)" — and the Status
  snapshot's byzantion entry marks M1.2 done (line caps per the PR #48
  convention: full text in invariants.md, ONE line in CLAUDE.md).

*M1.2 non-goals:* no coordinator or distribution service (snapshots still move
by the operator/file mechanism); no daemon supervisor (M1.3 — it consumes the
epoch this milestone creates); no `AuthorityCert`/intermediates; no new
dependency; no audit-kind change (stays 43); `mesh` stays OFF-by-default; no
version bump (the phase closes at `0.13.0`, not here).

*Exit (the executor verifies):* all seven items enforced in code; the gate
green including the mesh lane and its new `--doc` step; the spike workspace
builds + tests green; the relay rollout done and logged; the staged
annotations applied; phase acceptance criterion 2 dischargeable.

> **M1.2 CLOSED 2026-07-03 — the cert format is FROZEN.** Landed as three code
> commits + this docs close: part 1 (`proxenos-mesh-cert` — ⑥ provenance /
> ⑦ issuer walk / ⑤ signed snapshot epoch, ② recorded DECLINED in the crate
> docs), part 2 (`proxenos-ipc` — the mandatory `AdmissionHook`, the
> `compile_fail` doctest, the CI mesh `--doc` step that executes it), part 3
> (the spike migration — the unsigned `Snapshot` deleted; every live consumer
> on `SignedSnapshot` epochs; `relay-server` gains the REQUIRED
> `verifier_policy` config key).
> **What's proven (hermetic):** the full test matrix in the default gate + the
> mesh lane — the provenance × policy table, the wrong-issuer walk-runs proof
> AND its dual (a forged issuer claim fails under the resolved pinned key),
> legacy tag-12/13-less rejection, snapshot outer-tamper / authority-mismatch /
> alien-version hard-Errs (proptest + table pair, no regressions), the
> caller-owned install-iff-greater epoch contract incl. equal-epoch refusal,
> and the hookless-unrepresentable guard actually executed by CI. One deviation
> from this spec's letter, fail-closed by design: an unverifiable INNER
> revocation inside a validly-signed snapshot is a hard `Err`, not a silent
> drop — silently dropping revocation would resurrect revoked devices, and an
> honest authority cannot produce that state.
> **Relay rollout (operational close step, recorded 2026-07-03):** fresh
> provision (new software root — re-minted, never converted; members a/b/d/e +
> stranger c, d staged-revoked at epoch 2), `relay-server` cross-built
> (zigbuild x86_64-gnu.2.31) and deployed atomically to fsn1 (stop → binary +
> `root-pub.sec1` + snapshots + config with `verifier_policy =
> "allow-dev-software"` → start; the pre-freeze event log archived as
> `events-pre-freeze.jsonl`). Startup verified the epoch-1 snapshot (journal:
> `members=4 epoch=1 policy=AllowDevSoftware`); the staged epoch-2 swap
> produced `snapshot_installed members=3 epoch=2` in the event log; an
> attempted swap back was `snapshot_rollback_refused { current_epoch: 2,
> candidate_epoch: 1 }` — the install-iff-greater check holding live; the
> restore-restart returned the standing membership to epoch 1 (nobody revoked,
> HTTPS answering). `results/M1.1.jsonl` untouched.
> **What's NOT proven here:** any live evidence under `Production` policy —
> M1.2–M1.4 run software roots under `AllowDevSoftware` (stated per run); the
> first Production-policy live evidence is M1.5's Secure-Enclave root. Daemon-
> side teardown consuming the epoch is M1.3 (next on the trunk).

After M1.2 the format is **FROZEN** — all seven items decided (ADR 0015's five,
extended and tightened by ADR 0016); fielded certs may exist from this point
(H6 depends on byte-identical stability).

**M1.3 — daemon layer: revoked-live-connection teardown + presence/keepalive.**
The two halves the seam deliberately does not own, built as a proxd-side mesh
connection supervisor behind the `mesh` feature:
- **Teardown (H9's daemon half):** on snapshot-epoch advance, connections whose
  peer left the `AuthorizedSet` are closed by the daemon — admission gates new
  connections; the supervisor kills existing ones. Both directions (we-dialed and
  they-dialed).
- **Presence/keepalive (H8):** iroh does no liveness detection — a graceful close
  is fast and informative, an abrupt endpoint loss is not surfaced. The supervisor
  owns an application-level keepalive and a presence state machine
  (up/degraded/gone with observation-based reasons — the `TerminationReason`
  idiom), surfacing `PathMetrics` (direct vs relay, RTT) as advisory liveness in
  the pool-registry sense (advisory, never ground truth).
Scoped hard: the supervisor manages connections. It does NOT feed dispatch, mint
sessions, or attribute requests (`future/0022` / coordinator-era). Audit: reuse the
existing kind set if possible; if mesh lifecycle needs new kinds, they follow the
append-only registration discipline and rev the registered-kind count deliberately.

**M1.4 — fleet validation (hardware-gated, discrete).** H2: 5-node fleet
convergence, hole-punch success, direct-connection ratio across real NAT /
cellular / CGNAT (target ratio set at milestone start, per-pair). H4-measured:
real metadata/latency numbers under NAT/relay, reconciled against the
zero-knowledge framing (the go-with-mitigations posture: coordinator-mediated
private discovery by default — verify the defaults actually configured). H3b:
real-NAT relay-fallback numbers. Honest close text: what's proven on which
hardware, per the repo convention.

**M1.5 — iOS Secure-Enclave root (hardware-gated, discrete).** H6: the `mesh-root`
iOS variant signs the **byte-identical** DeviceCert with a real Secure-Enclave
P-256 key; admission behaves identically to the software-key path. Gated on M1.2
(the frozen format is what must be byte-identical). This is the phone-root story
becoming real hardware for the first time.

## Normative invariants (what reviewers must protect)

The full text lives in `invariants.md` "Mesh coordinator & device identity"; the
load-bearing ones for this phase:

- The mesh address IS the Ed25519 iroh `EndpointId`; a binding is authoritative
  ONLY via the phone-rooted chain signature. The coordinator may publish a
  `name→EndpointId` map but never signs the binding.
- Admission = the `after_handshake` membership gate, enforced **symmetrically**
  (dial-side too). Presence is proxd's, not iroh's.
- Relays are self-hosted + access-controlled; **n0 is never a production path**.
- Three keys, kept distinct (P-256 enclave root · Ed25519 iroh transport ·
  `future/0022` capability); unknown `transport_key_kind`/`format_version` is
  rejected, never silently ignored.
- No plaintext mode; backends localhost-only, reached through the encrypted mesh.
- `mesh` stays an OFF-by-default feature until a phase decides otherwise; the
  default `--workspace` gate must not grow an iroh dependency.
- Append-only rules (audit kinds, IPC tags, migrations) apply to any daemon-side
  additions in M1.3, as everywhere.

## Testing strategy

- Hermetic: `proxenos-mesh-cert` unit tests grow with M1.2 (snapshot epoch,
  freeze-decision guards); the mesh-feature admission/transport tests run in CI
  (`cargo nextest run -p proxenos-ipc --features mesh`, already wired). M1.3's
  supervisor gets in-process iroh endpoint-pair tests (the H1 test's localhost
  pattern) for teardown-on-epoch-advance and keepalive timeout.
- Live/recorded: M1.1 and M1.4/M1.5 are operator-recorded evidence (JSONL in
  `spikes/iroh-mesh/results/`, runtime-computed pass, deferred-never-masks-pass) —
  the spike's evidence discipline continues as the phase's live-proof vehicle.
- The gate: `scripts/gate.sh` green on every commit; the mesh feature is
  additionally exercised by the CI step above.

## Acceptance criteria

1. **[entry gate]** The self-hosted Custom-relay round-trip is recorded green:
   relay-forced proxd-frame round-trip, zero-n0 pcap, relay-side access control
   (unauthorized refused; revoked disconnected), H3c cost model captured.
2. The cert format is **frozen**: all seven checklist items decided (ADR 0015's
   five + ADR 0016's provenance/issuer-chain, ⑤ authority-scoped); cert-hash
   revocation decision recorded; snapshot-scoped epoch implemented; symmetric
   admission structurally enforced. invariants.md + ADRs 0015/0016 annotated to
   match.
3. proxd owns the H8/H9 daemon halves: revocation tears down live connections
   (both directions, epoch-driven); presence/keepalive produces observation-based
   liveness. Proven by hermetic tests + at least one recorded live run.
4. Fleet numbers recorded (H2 direct-ratio vs target, H4-measured vs the
   sovereignty claim, H3b real-NAT) — or honestly named-deferred with the next
   phase's gate carrying them.
5. iOS Secure-Enclave-signed byte-identical cert admits (H6) — same honest-deferral
   rule.
6. The gate stays green throughout; no version bump before close; close bumps to
   **`0.13.0`** (the cross-track progress-ledger convention, resolved 2026-07-02).

## Risks and open questions

- **Close-version convention** — RESOLVED (owner call, 2026-07-02): the phase
  closes at `0.13.0`; the 0.x minor is a cross-track phase-close ledger (the
  "v1.0 phase number" reading of the minor digit is retired; CLAUDE.md updated).
- **iroh-relay's access-control API surface** — verified against docs at M1.1
  start, not asserted from memory. If the surface can't do proactive
  per-`ConnectionId` disconnect, the relay-side revocation complement needs a
  different mechanism (or the ADR's relay posture reopens).
- **Relay ops ownership**: domain, TLS cert, monitoring for the Hetzner box —
  small but real standing infrastructure; the H3c cost model is the input to the
  Byzantion pricing story (ADR 0005's precondition). Naming decision (2026-07-03):
  relay hostnames are **region-qualified** (`fsn1.relay.proxenos.systems` — the
  pattern scales to more relays without renames), and relay names reach clients as
  **configuration** (the app/daemon ship them in config, never compiled in), so the
  set stays operator-flexible.
- **Presence↔pool-registry integration depth** in M1.3: advisory-liveness
  surfacing is in; anything that makes routing decisions off mesh presence is
  phase-4 territory. Keep the line.
- **Fleet direct-ratio target** (M1.4): set empirically at milestone start;
  CGNAT/cellular may force relay-heavy ratios — that's a finding to record, not a
  failure to hide.

## What this phase does NOT cover

The coordinator service (byzantion/phase-2 — membership/discovery distribution,
ADR 0010/0014, where `ee/` eventually enters); cross-machine identity/attribution
(`future/0022`, byzantion/phase-3); fleet-aware routing (byzantion/phase-4); the fleet UI
(byzantion/phase-5); billing (byzantion/phase-6); TUN/IP presentation; PQC beyond the
`format_version` hook; any change to the v1.0 single-machine surfaces.
