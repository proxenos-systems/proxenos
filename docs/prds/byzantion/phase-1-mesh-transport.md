# PRD: byzantion/phase-1 — Mesh transport (iroh substrate, relay, cert freeze, daemon presence)

> **Status: CLOSED 2026-07-04 at `0.13.0`.** Opened 2026-07-01 on the iroh
> graduation (ADR 0015 Accepted, PR #47 merge `c478e84`); five milestones, each
> with its close text in its milestone section — 1.1 custom-relay entry gate ·
> 1.2 cert-format FREEZE · 1.3 daemon mesh supervisor · 1.4 four-seat fleet
> validation · 1.5 iOS Secure-Enclave root (H6 discharged — the last of ADR
> 0015's deferred set; the first `Production`-policy live evidence,
> `results/M1.5.jsonl`).
> The substrate this phase built on was already in-tree at open:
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
> **`0.13.0`** — the next `0.x` minor. (Recast 2026-07-03: the minor is decoupled
> from any phase index — `docs/versioning.md`; supersedes the 2026-07-02
> cross-track-ledger reading.)
>
> **Note (2026-11-26):** the fleet operations this phase built on
> `proxenos/a2a/1` (and its `a2a` service string and `mesh.a2a_*` audit kinds)
> moved to `proxenos/stoa/1`, `stoa` and `mesh.stoa_*` at release-readiness
> t13/104. This record is left as written.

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
  they-dialed — the one surface the H9 prototype never exercised; the rationale
  is checklist ④'s stale-map dialer).
- **Presence/keepalive (H8):** iroh does no liveness detection — a graceful close
  is fast and informative, an abrupt endpoint loss is not surfaced. The supervisor
  owns an application-level keepalive and a presence state machine
  (up/degraded/gone with observation-based reasons — the `TerminationReason`
  idiom), surfacing `PathMetrics` (direct vs relay, RTT) as advisory liveness in
  the pool-registry sense (advisory, never ground truth).
Scoped hard: the supervisor manages connections. It does NOT feed dispatch, mint
sessions, or attribute requests (`future/0022` / coordinator-era).
**Spec resolved 2026-07-03 (operator sign-off on the recorded decisions); the
sub-sections below are the executable spec.** Everything lands in a NEW workspace
crate `crates/proxenos-mesh` (the supervisor library; empty under the default
gate), a first `[features]` table on `proxenos-daemon` (wiring only), and one
small `proxenos-ipc` change (path population) — **no new external dependency
anywhere** (iroh, tokio, tokio-util are already workspace deps).

*Resolved decisions (recorded here; invariants.md + ADR 0015 are annotated at
close — staged texts below):*

- **Placement — a new `proxenos-mesh` crate, empty by default.** The supervisor
  (connection registry, snapshot poller/installer, sweep, keepalive protocol,
  presence state machine) is a subsystem crate on the routing/backends/recipes
  idiom, NOT a daemon module: `proxenos-daemon` is bin-only (no lib target), so
  `tests/*.rs` cannot link daemon code — a module would forfeit the endpoint-pair
  integration tests and the proptest+table convention. The crate ships
  `default = []` with its own `mesh` feature (`mesh = ["proxenos-ipc/mesh", …]`)
  and ALL code behind `#[cfg(feature = "mesh")]`: the default `--workspace` gate
  builds an empty crate and grows NO iroh dependency (the standing constraint).
  `proxenos-daemon` gains `mesh = ["dep:proxenos-mesh", "proxenos-mesh/mesh"]` —
  config keys, task spawn, state-dir paths only; logic and tests stay in the
  library. Integration tests gate via `[[test]] required-features = ["mesh"]`
  (zero new default-gate test binaries — the macOS binary budget). **CI (the
  linux mesh lane grows):** `cargo nextest run -p proxenos-mesh --features mesh`,
  `cargo nextest run -p proxenos-daemon --features mesh`, and — deliberately
  widening the M1.2-era "clippy is a mesh-phase concern" deferral now that mesh
  is a real subsystem — per-crate mesh clippy (`cargo clippy -p <crate>
  --features mesh --all-targets -- -D warnings` for ipc/mesh/daemon; per-crate
  because cargo refuses `--features` across multiple `-p` selections).
- **Bootstrap, pre-coordinator — file custody for the transport secret.** The
  Ed25519 iroh `SecretKey` (stable `EndpointId` is load-bearing — certs bind it)
  is generated on first mesh startup and persisted **plaintext** at
  `<state_dir>/mesh/transport.key`: created atomically with mode 0600 (mode set
  at creation, never chmod-after-write), startup HARD-REFUSES a
  group/world-readable key file (the sshd posture), `Zeroizing` in memory, never
  logged (the `EndpointId` is what's logged). No at-rest wrap in M1.3 (decision
  2026-07-03): the daemon reads the key unattended (launchd/systemd), so a
  passphrase is out and a wrap key needs custody of its own — next-to-the-file
  is obfuscation; platform keystores are uneven exactly where mesh runs
  (headless Linux often has no secret-service; Windows custody is itself
  deferred — `future/0036`; macOS Keychain-from-daemon is known signing/ACL
  friction); FDE covers offline disk theft. The NAMED residual gap is backup
  exfiltration — accepted because the blast radius is bounded by the three-keys
  rule (impersonate ONE device's `EndpointId`; never grants, never the root)
  and recovery is the frozen retirement mechanism (re-mint + snapshot
  omission). Same posture as SSH host keys / WireGuard. NOT the credential
  broker (API-credential custody with capability-gated use; this is daemon
  infrastructure read at bind time). **Recorded trigger:** when `future/0036`
  lands platform key custody, the transport key rides the same per-platform
  mechanism as an at-rest wrap.
- **The `[mesh]` config table** in `<state_dir>/config.toml` (the sanctioned
  launch-default mechanism; keys are FILE-ONLY — no new flags/env, the
  `log_level` flag▸file▸default degradation; revisit trigger: operational
  need): `root_pub_path` (default `<state_dir>/mesh/root-pub.sec1`; REQUIRED
  readable at startup — the pinned anchor); `snapshot_path` (default
  `<state_dir>/mesh/snapshot.bin`; may be absent — the supervisor boots
  deny-all, empty set epoch 0, and keeps polling); `snapshot_poll_secs`
  (default **5**, `.max(1)` — the teardown-latency bound); `relay_urls = […]` →
  `RelayMode::Custom`, empty/absent → `RelayMode::Disabled` (relay names are
  config, never compiled in); `verifier_policy` (below); the keepalive knobs
  (below); `[[mesh.peers]]` — the static dial list, entries `{ endpoint_id =
  "<hex64>", relay_url?, direct_hints? = ["ip:port"] }`. **Enablement:
  presence of the `[mesh]` table = mesh on.** `FileConfig` gains
  `mesh: Option<MeshFileConfig>` compiled UNCONDITIONALLY (pure serde, no iroh)
  so `deny_unknown_fields` doesn't brick cross-build configs; a mesh-less build
  with `[mesh]` present FAILS STARTUP loudly ("proxd built without mesh
  support") — silent no-mesh would betray operator intent. **Who dials whom:**
  the static config list ONLY — deriving "dial every member" from the
  `AuthorizedSet` is a full-mesh topology policy, i.e. discovery (phase-2) /
  routing (phase-4) territory. Membership still gates everything: a configured
  peer outside the set is skipped pre-dial AND refused symmetrically at
  admission. Recorded trigger for derived dialing: phase-2 discovery (the
  config key survives as a manual override).
  *Amended (2026-12-23, release-readiness/t13/215):* with `snapshot_path`
  absent, the supervisor starts on the member list the seat kept
  (`<state_dir>/mesh/snapshot.kept.bin`), and deny-all only without a usable
  one.

  **Update (2026-12-29, #1172):** `proxd join` now writes a settings file of its
  own, `join.toml`, which stands under `config.toml` and turns the mesh on as a
  `[mesh]` table does.
- **The `VerifierPolicy` opt-in.** `[mesh] verifier_policy = "production" |
  "allow-dev-software"`; **absent → `Production`** — the invariant's letter
  ("constructs `Production` unless an explicit dev config opt-in").
  `AllowDevSoftware` logs a startup WARN naming the posture, and the mesh
  startup line ALWAYS names the resolved policy — that line is how "recorded
  evidence names its policy" is satisfied (the live-run harness reads it into
  the JSONL). The relay-server's REQUIRED-key precedent was considered and
  rejected for proxd: default-strict + explicit opt-DOWN is the fail-closed
  direction for a product config (the relay is standing dev infra where forced
  explicitness is cheap).
- **ALPN — the production namespace, and the freeze-adjacent reservations (the
  cross-node A2A confirmation, 2026-07-03).** M1.3 mints the first production
  ALPN and with it the namespace: **`proxenos/<service>/<version>`**, starting
  at `/1` (the spike's `proxenos-mesh/0`-style strings stay spike-only). The
  supervisor binds exactly ONE: **`proxenos/presence/1`**. The registry is
  APPEND-ONLY (ALPN strings are wire-visible forever), and the A2A confirmation
  adds exactly two freeze-adjacent items: (1) **`proxenos/a2a/1`** is reserved
  now, alongside the reserved phase-4 inference ALPN **`proxenos/inference/1`**
  — reservation ≠ binding: the reserved names carry no implementation and M1.3
  binds presence only; (2) **the phase-2 coordinator's `NodeAddr` schema must
  carry per-service capability flags** (which services a node offers —
  presence / inference / a2a); recorded here and in the byzantion README
  phase-2 sketch. The A2A tunneling semantics themselves stay a TWO-WAY DOOR —
  HTTP over a QUIC stream, revisable at will; only the ALPN string and the
  NodeAddr flag slot are one-way.
- **Keepalive wire shape.** Symmetric, no role asymmetry: each side opens ONE
  bi-stream for its own pings and answers the peer's pings on the peer's
  stream (two streams per connection). Fixed **9-byte frame**: `kind u8
  (1 = ping, 2 = pong) | seq u64 BE`; a pong echoes the ping's seq; RTT is
  measured locally by seq match. Unknown `kind` is a protocol error → close.
  Any OTHER stream on the presence ALPN is closed unread. **Knobs** (`[mesh]`,
  integer seconds; the supervisor API takes `Duration`s so tests run
  ms-scale): `keepalive_interval_secs = 10`, `keepalive_degraded_misses = 2`
  (~20 s), `keepalive_gone_misses = 4` (~40 s). The interval sits under the
  QUIC idle timeout, so keepalive traffic also keeps the QUIC path alive.
- **The presence state machine** — per peer, derived over its live supervised
  connections; a PURE type (no IO) so the transition matrix is table-testable.
  States **Up | Degraded | Gone**; observation-based reasons (the
  `TerminationReason` idiom — reasons state what was OBSERVED, never
  inferred): Up →(misses ≥ degraded) `Degraded{keepalive_missed{n}}` →(pong)
  Up; Degraded →(misses ≥ gone) `Gone{keepalive_timeout}` + `close(3,
  b"keepalive-timeout")`; any →(observed peer close) `Gone{peer_closed{code,
  reason}}` (H8's fast, informative path); any →(epoch sweep) `Gone{revoked}`;
  any →(daemon shutdown) `Gone{local_shutdown}`; transport error →
  `Gone{transport_error}`. Gone is terminal per connection; presence recovers
  via redial creating a new supervised connection. `PathMetrics` changes
  (direct↔relay) are ADVISORY ONLY — never a state input. **Close-code table**
  (documented consts, informational not trust-bearing): 0 = shutdown,
  1 = admission-reject (the existing hook), 2 = revoked,
  3 = keepalive-timeout. **Redial:** config-listed peers still in the
  `AuthorizedSet` are redialed with exponential backoff (1 s → 60 s cap,
  jittered); inbound-only peers are never redialed; revoked/absent peers are
  never dialed.
- **`PathMetrics` populated for real.** `IrohConn::path()` stops returning
  `default()`: populate `PathKind`/`relay_url` from iroh's path API
  (`conn.paths()`, `is_relay()`/`is_selected()`/`is_ip()` — the m11
  `path_report` pattern); the supervisor overlays its keepalive RTT. Surfaced
  in logs as advisory liveness (the pool-registry sense). Populating the
  accessor is NOT the H4 fleet measurement — real direct-vs-relay
  ratios/latency stay M1.4.
- **The connection registry + sweep (the relay lesson graduated).** M1.3 mesh
  connections carry the presence protocol and NOTHING else — managed pipes; no
  IPC dispatch, no session mint, no attribution (`future/0022`). The
  supervisor owns `authorized: Arc<RwLock<AuthorizedSet>>` (ONE set shared
  with the `AdmissionHook` — two consumers, one truth) and a registry
  `HashMap<MeshId, Vec<SupervisedConn{direction: WeDialed|TheyDialed, …}>>`
  where BOTH directions flow through ONE registration point (accept-loop AND
  dial path — the H9 gap closed structurally). One poll task (the
  `reconcile_pools` idiom: `tokio::time::interval`,
  `MissedTickBehavior::Delay`, biased select on the `CancellationToken`): read
  `snapshot_path`; on byte-change → `from_snapshot` (hard-Err keeps the
  installed set, logged) → install-iff-greater under the write lock
  (equal/lower → `snapshot_rollback_refused`, no install); then **sweep EVERY
  tick regardless of change** — every registered peer ∉ set gets
  `close(2, b"revoked")`, `Gone{revoked}`, removed. The every-tick sweep is
  the guarantee against the admit-vs-register race (admission and registry
  insert are non-atomic; exposure bounded to one `snapshot_poll_secs`) —
  registration also re-checks `contains()` after insert, but the sweep is
  what's load-bearing. Shutdown: cancellation → close all `(0, b"shutdown")` →
  drain (the JoinSet pattern).
- **Observability — log-only; the kind count stays 43.** The stable observable
  contract is structured tracing on target `mesh`:
  `mesh_started{policy, epoch, members, endpoint_id}`,
  `snapshot_installed{epoch, members}`, `snapshot_rollback_refused{current,
  candidate}`, `snapshot_rejected{error}`, `conn_registered{peer, direction}`,
  `conn_closed{peer, direction, reason}`, `presence_changed{peer, from, to,
  reason}` — the live-run harness parses exactly these. NO new audit kinds:
  nothing in the existing set fits, and minting now would freeze payload
  shapes (append-only fields) before the principals exist — the audit-worthy
  moment is phase-2/3, when coordinator-delivered membership +
  `Requestor::FleetPeer` attribution make mesh lifecycle
  production-consequential and pin the payloads (authority, epoch, peer,
  requestor). The honest counterpoint is recorded: teardown IS an enforcement
  action; if it must enter the tamper-evident chain earlier, `mesh.*` kinds
  rev the count deliberately per the append-only discipline. NO new IPC tags
  (no consumer: the fleet UI is phase-5, the routing input phase-4 — triggers
  recorded).

*Test matrix (hermetic: the CI mesh lane; ms-scale knobs, generous multipliers —
the known flaky-under-load lesson):*

- `proxenos-mesh` endpoint pairs (`bind_local`, `RelayMode::Disabled`, the H1
  localhost pattern): teardown-on-epoch-advance closes BOTH directions (dial
  each way, revoke via epoch advance, both conns observed closed reason
  `revoked`, redial refused); equal/lower epoch refused → NO teardown;
  keepalive Up→Degraded→Gone{keepalive_timeout} with the close observed;
  graceful close → Gone{peer_closed} carrying the cause; the unaffected peer
  stays Up throughout.
- The sweep-race test (deterministic, no timing): register a connection AFTER a
  revoking snapshot installs → the next sweep closes it (the every-tick
  property at unit level).
- The presence machine: table tests over the full transition matrix + ONE
  proptest (no transition out of Gone; miss counters monotone between pongs) —
  ONE `tests/*_proptest.rs` + ONE sibling `*_table.rs`, both
  `required-features = ["mesh"]`, modules consolidated (the macOS test-binary
  budget; the M1.2 pattern).
- `proxenos-daemon`: `MeshFileConfig` parse/defaults/enablement/
  mesh-less-build-refusal tests — unconditional types, so they run in the
  DEFAULT gate.
- `proxenos-ipc`: the existing mesh lane unchanged; `path()` population covered
  by the endpoint-pair tests.

*The recorded live run (an operational close step, never a test dependency —
the milestone stays hermetic; `results/M1.3.jsonl`, the established
runtime-computed-pass discipline; policy stated per run = `AllowDevSoftware`,
software roots):* **what it proves — daemon-side teardown on the graduated
code, with clean attribution** (M1.1's echo peer deliberately kept the
pre-revocation set, so daemon teardown has never been live-proven). The
attribution design is the exact INVERSE of M1.1's: **the fsn1 relay
deliberately stays on epoch 1** — the epoch-2 swap (`~/m12-artifacts`, d
revoked) lands ONLY on daemon a's local `snapshot_path`, so the revoked peer
can still reach the relay and redial, and every observed refusal/teardown is
attributable to the DAEMON, not the relay. Topology: real mesh-built `proxd`
instances with separate state dirs (members a + d, with b as the unaffected
control), connections through the standing fsn1 relay from config (NOT
relay-forced — stated honestly; relay-forcing was M1.1's claim). Sequence:
(1) keepalive — a↔b Up; SIGKILL b → a records Degraded →
Gone{keepalive_timeout} within the configured bound; restart b → redial → Up.
(2) teardown — a↔d established BOTH directions; swap epoch-2 onto a's
`snapshot_path` → both connections closed reason `revoked`; d's redial refused
at a's admission; b unaffected throughout. Falsifiable criteria
(runtime-computed): `epoch2_installed`, `we_dialed_closed_on_revoke`,
`they_dialed_closed_on_revoke`, `revoked_redial_refused`,
`unrevoked_peer_unaffected`, `abrupt_loss_gone_within_bound`,
`graceful_close_cause_recorded`, `policy_named`. Recorded by a new `m13`
runner in the spike workspace that spawns the real `proxd` binaries and parses
the stable `mesh`-target log events (the observability contract above).

*Staged annotations (apply at M1.3 close, verbatim; nothing below lands before
the code does):*

- **invariants.md "Mesh coordinator & device identity"** ADDs one bullet:
  > **The proxd mesh supervisor owns live-connection enforcement
  > (byzantion/1.3).** On snapshot-epoch advance, connections whose peer left
  > the `AuthorizedSet` are torn down in BOTH directions (we-dialed and
  > they-dialed; one registration point covers both); the revocation sweep
  > runs on EVERY poll tick, never only on snapshot change (the
  > admit-vs-register race — exposure bounded to one poll interval); the
  > daemon pins the caller-owned install-iff-greater epoch contract
  > (equal/lower refused, the set kept). M1.3 mesh connections carry the
  > presence protocol and NOTHING else — no dispatch, no session mint, no
  > attribution over the mesh until `future/0022`; unexpected streams are
  > closed unread. Presence (up/degraded/gone) is observation-based (the
  > `TerminationReason` idiom) and ADVISORY — never a routing input until
  > byzantion/phase-4. Mesh configuration is the `[mesh]` table in
  > `<state_dir>/config.toml` (file-only launch defaults; table presence =
  > mesh on; a mesh-less build refuses a `[mesh]` config loudly);
  > `verifier_policy` absent = `Production` (the explicit dev opt-in is
  > `"allow-dev-software"`, WARN-logged; the startup line names the resolved
  > policy). The transport secret is file-custodied
  > (`<state_dir>/mesh/transport.key`, 0600 enforced at startup, never
  > logged; the at-rest wrap rides `future/0036`). Production ALPNs are
  > namespaced `proxenos/<service>/<version>` and the registry is
  > APPEND-ONLY: `proxenos/presence/1` (bound, M1.3); `proxenos/a2a/1` +
  > `proxenos/inference/1` (reserved — wire-visible forever; reservation ≠
  > binding; the A2A tunneling semantics stay a two-way door).

  **Update (2026-12-29, #1172):** `proxd join` now writes a settings file of its
  own, `join.toml`, which stands under `config.toml` and turns the mesh on as a
  `[mesh]` table does.
- **invariants.md** — the existing "verifier policy is strictness-only"
  bullet's last sentence gains: "(realized at byzantion/1.3:
  `[mesh] verifier_policy`, absent = `Production`; the opt-in is
  `"allow-dev-software"`, WARN-logged, and the mesh startup line names the
  resolved policy)".
- **ADR 0015**: a ✅ note on Decision 5 (presence) and the H9 teardown
  consequence: "✅ Landed at byzantion/1.3 (close date): the proxd mesh
  supervisor owns revoked-live-connection teardown (both directions,
  epoch-driven, sweep-every-tick) and application-level keepalive/presence;
  recorded evidence `results/M1.3.jsonl`."
- **CLAUDE.md**: the mesh block gains ONE line — "the proxd mesh supervisor
  (byzantion/1.3) tears down revoked live connections both directions on epoch
  advance (sweep every tick) and owns observation-based advisory presence;
  M1.3 connections carry keepalive only; `[mesh]` config is file-only,
  `verifier_policy` absent = Production; ALPNs are
  `proxenos/<service>/<version>`, registry append-only — full text in
  invariants.md" — and the Status snapshot's byzantion entry marks M1.3 done
  (next: 1.4/1.5).

*M1.3 non-goals:* no coordinator (snapshots still arrive by the operator/file
mechanism); no dispatch/sessions/attribution over the mesh (`future/0022`,
byzantion/phase-3); no routing off presence (phase-4 — advisory surfacing
only); no derived full-mesh dialing (phase-2 discovery); no new audit kinds
(stays 43) and no new IPC tags (triggers recorded above); no at-rest key wrap
(`future/0036` trigger); no A2A implementation (ALPN reservation only); `mesh`
stays OFF-by-default; no new dependency; no version bump (the phase closes at
`0.13.0`, not here).

*Exit (the executor verifies):* the supervisor lands in `proxenos-mesh` behind
`mesh` with the daemon wiring; the default `--workspace` gate green WITHOUT
iroh; the grown CI mesh lane green (nextest × 2 new crate lanes + per-crate
mesh clippy + the ipc lanes); the hermetic matrix above green incl. the
proptest/table pair; the live run recorded PASS in `results/M1.3.jsonl` with
the criteria above; the staged annotations applied; phase acceptance
criterion 3 dischargeable.

> **M1.3 CLOSED 2026-07-03.** Landed as three code commits + the m13/close
> commit: part 1 (`proxenos-ipc` — `path()` populated from iroh's live path
> list; the deviations below), part 2 (`crates/proxenos-mesh` — the
> supervisor library: pure presence machine, keepalive protocol, key custody,
> the actor-core registry/sweep, + the hermetic matrix), part 3 (the daemon
> `[mesh]` wiring, the mesh-less-build refusal, the CI mesh lane), part 4
> (the `m13` runner + this close).
> **What's proven (hermetic):** teardown-on-epoch-advance closes BOTH
> directions with the peer observing `(2, "revoked")` on each and the
> revoked stale-map dialer refused at admission; equal/lower-epoch snapshots
> refused with NO teardown; the deterministic sweep-race test drives the
> production step methods directly — a connection inserted AFTER a revoking
> install is closed by the next tick's sweep on an UNCHANGED file (the
> every-tick property itself); keepalive Up → Degraded →
> Gone{keepalive_timeout} with the verdict close observed by the peer; two
> supervisors sustain Up and a graceful shutdown carries
> `peer_closed(code=0, reason="shutdown")`; the presence machine's full
> matrix + the two proptest invariants (Gone absorbing; misses monotone
> between pongs); key custody 0600-at-creation / permissive-refused /
> provisioned-seed adoption; `MeshFileConfig` parse/enablement/refusal in
> the DEFAULT gate.
> **Live run (recorded 2026-07-03, `results/M1.3.jsonl`, PASS, zero
> deferrals; policy stated `AllowDevSoftware` — software roots):** three
> real mesh-built proxd (members a, d; b the unaffected control) on the Mac,
> separate state dirs, identities seeded from the provisioned `~/m12-artifacts`
> secrets, connected through fsn1 FROM CONFIG (not relay-forced — stated
> honestly). **The relay stayed on epoch 1**; the epoch-2 swap landed only on
> daemon a's `snapshot_path` — every refusal/teardown attributes to the
> DAEMON (the inverse of M1.1). All eight criteria runtime-computed green:
> `epoch2_installed`, `we_dialed_closed_on_revoke`,
> `they_dialed_closed_on_revoke`, `revoked_redial_refused` (d kept its stale
> epoch-1 set and kept dialing; a admitted nothing),
> `unrevoked_peer_unaffected`, `abrupt_loss_gone_within_bound` (SIGKILL b →
> Gone{keepalive_timeout} in 8.4 s of the 16 s bound; restart → redial → Up),
> `graceful_close_cause_recorded` (d logged `peer_closed(code=2,
> reason="revoked")` — the teardown's cause carried verbatim),
> `policy_named` (all three `mesh_started` lines).
> **Deviations from this spec's letter (plan-ratified, recorded):** (1) the
> seam needed TWO small additions beyond "path population" — an inherent
> `IrohTransport::dial_with_relay` (iroh 1.0.1 hard-errs `NoAddress` on an
> addressing-less dial; the trait stays iroh-free) and
> `MeshConn::closed() -> CloseCause` structured cause (quinn's Display
> prints the reason bytes OR the code, never reliably both — a display
> string cannot carry `peer_closed{code, reason}`); (2) a documented
> `CLOSE_PROTOCOL_ERROR = 4` const — the 0–3 table assigned no code for the
> keepalive-protocol-violation close the spec requires (the table stays
> informational, never trust-bearing). One recorded operational finding:
> with production knobs (10 s × 4) iroh's ~30 s QUIC idle timeout fires
> FIRST on total peer loss (`Gone{transport_error}`) — the keepalive verdict
> wins when the transport ACKs but the app is wedged; both reasons are
> honest observations (crate-docs caveat; the live run used 2 s × 4 so the
> claimed `keepalive_timeout` reason is the one observed).
> **What's NOT proven here:** any live evidence under `Production` policy
> (M1.5's Secure-Enclave root is the first); real NAT/relay path ratios and
> measured latency (M1.4 — `path()` is populated but fleet-measured numbers
> stay deferred); multi-machine fleet behavior (this run was one host,
> through the real relay).

**M1.4 — fleet validation (hardware-gated, discrete).** H2: 5-node fleet
convergence, hole-punch success, direct-connection ratio across real NAT /
cellular / CGNAT (target ratio set at milestone start, per-pair). H4-measured:
real metadata/latency numbers under NAT/relay, reconciled against the
zero-knowledge framing (the go-with-mitigations posture: coordinator-mediated
private discovery by default — verify the defaults actually configured). H3b:
real-NAT relay-fallback numbers. Honest close text: what's proven on which
hardware, per the repo convention.
**Spec resolved 2026-07-03 (operator sign-off on the recorded decisions); the
sub-sections below are the executable spec.** ONE production code change (the
`path_report` emission in `crates/proxenos-mesh` + its hermetic test);
everything else is harness (`m14`, spike workspace — never main-gate),
provisioning, and recorded evidence. **No new dependency anywhere.** The fleet
runs REAL mesh-built `proxd` configured by the `[mesh]` table alone — the
graduated crates are what is measured; no spike-side transport paths.

*Resolved decisions (recorded here; ADR 0015 + invariants.md + CLAUDE.md are
annotated at close — staged texts below):*

- **Fleet composition — five Unix seats; no Windows member.** `mac` (Apple
  Silicon macOS, on cellular = the CGNAT seat), `odin` / `aurora` / `bazzite`
  (x86_64 Linux, home LAN), `hetz` (a disposable Hetzner cx23, public
  dual-stack IP — the M1.1 peer-box recipe, minus the firewall until the H3b
  window). Windows was considered and EXCLUDED: Mjolnir would add platform
  coverage but no NAT class (same home LAN), the mesh feature has never been
  compiled on Windows, and transport-key custody is UNENFORCED there (the
  `keyfile.rs` `cfg(not(unix))` skip — `future/0036`), which would put an
  asterisk on the measured fleet's trust posture. **Named deferral (close text
  carries it):** no Windows mesh member is proven; the recorded trigger is
  `future/0036` platform key custody landing, which gates the first Windows
  fleet seat (the platform-milestone convention).
  **RATIFIED DEVIATION (2026-07-04, operator, at implementation start): the
  fleet is FOUR Unix seats — `mac` / `odin` / `deck` / `hetz`.** The spec's
  five-seat draft named a stale hardware inventory: `aurora` was paved to
  Mjolnir (native Windows) on 2026-06-28, and `bazzite` is the OS Odin runs,
  not a machine. The real fourth seat is the operator's Steam Deck (`deck`,
  x86_64 Bazzite) as a ZERO-RESIDUE guest: the Odin-built binary + a state
  dir under `~/m14` + a transient `systemd-run` unit, `--backend memory`,
  deleted after the run — nothing installed. The pair matrix shrinks 10 → 6
  with every NAT class retained (table below); H3b blocks hetz against BOTH
  LAN↔cloud pairs and `deck` is the mid-block restart seat (odin↔hetz stays
  continuous through the block). The close text carries this composition.
- **The pair-class map, stated honestly.** The two LAN boxes share ONE NAT,
  so the 6 pairs cover four classes: same-NAT (LAN↔LAN ×1, odin↔deck),
  NAT↔public (LAN↔cloud ×2, {odin,deck}↔hetz), CGNAT↔public (×1),
  CGNAT↔NAT (×2 — the ONLY true NAT↔NAT hole-punch class in the pool). A
  second independent home NAT is a NAMED LIMITATION of this fleet —
  recorded, not simulated (a synthetic netns/masquerade NAT would be lab
  infrastructure measuring itself).
- **Fresh provision + relay redeploy (operational prerequisite, never a test
  dependency).** `~/m12-artifacts` holds four members and the root key was
  never persisted, so the fleet means a FRESH `mesh-root provision`
  (node-named members — the four ratified seats, ONE snapshot at epoch 1 —
  no revocation scenario in M1.4) into `~/m14-artifacts`, and the fsn1 relay
  redeployed atomically with the new `root-pub.sec1` + snapshot (the M1.2
  rollout recipe). Policy per run: **`AllowDevSoftware`** (software roots;
  stated in the JSONL and read from every `mesh_started` line; M1.5 is the
  first Production evidence). Relay names travel as config, as ever.
- **Per-pair direct-ratio targets — tiered by the physics; gate only where
  the physics is solid.** A pair's direct ratio = the fraction of its
  `path_report` samples with `path_kind=direct` inside the phase window,
  excluding a **60 s settle margin** after the pair first reaches Up (the
  relay-first dial + hole-punch upgrade window); a gating ratio criterion also
  requires **≥ 30 samples** (an unevaluable criterion fails — deferred never
  masks pass). Targets:

  | class | pairs | expectation | criterion |
  |---|---|---|---|
  | LAN↔LAN (same NAT) | 1 | ~always-direct | **GATING ≥ 0.95** |
  | LAN↔cloud | 2 | ~always-direct | **GATING ≥ 0.95** each |
  | CGNAT↔cloud | 1 | direct | recorded vs target ≥ 0.90, non-gating |
  | CGNAT↔LAN | 2 | the hard pair | recorded finding, NO target |
  | H3b block window | 2 | relay-forced | **GATING = 1.0** post-settle |

  (Pair counts are the ratified four-seat fleet's — the deviation note
  above; the five-seat draft read ×3/×3/×1/×3/×3.)

  Cellular pairs GATE on connectivity/convergence only — the risk bullet's
  letter: CGNAT relay-heavy ratios are findings to record, never failures to
  hide. Also recorded per pair, non-gating: time-to-direct, hole-punch
  success (the CGNAT↔LAN class), RTT median/p95 split by path kind, and
  migration counts (harness-derived — below).
- **`path_report` — the one production code change.** The supervisor emits
  one `path_report{peer, direction, path_kind, rtt_ms, relay_url}` per
  supervised connection per keepalive interval, values verbatim from
  `MeshConn::path()` (`rtt_ms` here is the transport's smoothed RTT; the
  keepalive RTT stays on `presence_changed`). Emission is **unconditional** —
  tick-driven, never pong-gated: the samples must keep flowing exactly when
  pongs fail (the H3b cut) and when nothing transitions (steady state, where
  all the ratio data lives; `presence_changed` fires on transitions only, so
  a hole-punch relay→direct upgrade after Up is invisible to it — why a new
  event and not a field). Level: **`debug`** on target `mesh` — the contract
  splits by role: lifecycle events (rare transitions) are `info`, periodic
  telemetry is `debug`; harnesses already run `info,mesh=debug`. This appends
  ONE name to the observability contract's event registry (append-only, like
  the ALPN registry; recorded in the `proxenos-mesh` crate docs + the staged
  invariants clause). **`PathMetrics.path_changes` stays a stateless 0** —
  counting migrations in-process needs per-connection transport-layer state
  for a consumer that does not exist; the harness derives migration counts by
  diffing consecutive samples. Recorded trigger: the first in-process
  consumer (phase-4 routing off path stability).
- **The m14 harness — staged per-box runs + an offline aggregator.** A new
  `m14` runner in the spike workspace (m13's `Daemon`/ANSI-strip/`Results`
  machinery reused). Linux seats run proxd under `systemd-run` with output
  appended to a per-box log file (`--backend memory`,
  `--log-level info,mesh=debug`), staged and started over ssh; the boxes need
  NOTHING during the measured windows. The Mac runs the phase driver: it
  spawns the local proxd (only in the CGNAT window — below), stamps
  phase-transition timestamps into a phases file, and issues the H3b firewall
  flip (one ssh to hetz — public IP, reachable regardless of the tunnel).
  Afterwards the per-box logs are collected (rsync) and `m14 aggregate`
  windows them by the phase timestamps (**±30 s guard bands** absorb clock
  skew; the boxes are NTP-synced; verify the tracing timestamp format before
  writing the parser) and computes every criterion into
  `spikes/iroh-mesh/results/M1.4.jsonl` (runtime-computed pass).
- **The WireGuard corruption hazard (normative for the run design).** The
  Mac participates from cellular with a WireGuard tunnel into the home LAN
  available for orchestration. **The Mac's proxd NEVER runs while the tunnel
  is up during a measured window**: the tunnel gives the Mac a LAN-subnet
  address, iroh's path negotiation would find it, and a tunnel-borne "direct"
  path measures WireGuard, not iroh NAT traversal — data that is corrupt
  precisely because it looks good. The Mac daemon therefore runs ONLY in the
  WG-down CGNAT window.
- **Pair matrix — each pair has exactly ONE dialer; the CGNAT side always
  dials.** `mac → {odin, deck, hetz}`; `odin → {deck, hetz}`;
  `deck → {hetz}` (the ratified four-seat matrix). LAN boxes never
  dial mac (no redial black-hole when the Mac's window ends — inbound-only
  peers are never redialed, by M1.3 design). **`direct_hints` deliberately
  unset everywhere** — hints would presuppose the answer the run exists to
  measure; every pair discovers its path via relay-assisted negotiation, the
  product posture. Knobs: **production defaults** (keepalive 10 s × 2/4,
  poll 5 s) — H4's numbers describe the shipped posture, and no kill
  scenarios run, so the recorded idle-timeout-vs-keepalive caveat is moot
  here. Sampling at the keepalive cadence gives ≥ 90 samples/pair over a
  15-minute window.
- **Phases, in order** (shakedown over the tunnel first; the CGNAT window
  last): (0) stage — provision, relay redeploy, binaries, configs, a
  LAN-shakedown smoke of the orchestration; (1) **steady state** ≥ 15 min —
  the three non-mac daemons, 3 pairs measured; (2) **H3b** — block ≥ 10 min +
  recovery ≥ 5 min (below); (3) **CGNAT window** ≥ 15 min — WG down, mac
  daemon up, its 3 pairs measured; (4) collect + aggregate. Binary
  distribution: build once on Odin for x86_64-Linux and distribute to the
  LAN boxes + hetz (older-glibc→newer; the boxes need runtime
  `libseccomp.so.2`); the Mac builds its own; provenance recorded in the
  JSONL notes.
- **H4 zero-knowledge evidence — three layers, and the relay operator's view
  stated.** (1) The code posture is structural and cited:
  `IrohTransport::bind` hard-codes `presets::Minimal` (no DHT, no DNS
  publishing, no n0 discovery) and relay mode is config-derived only —
  RE-VERIFIED against the tree at implementation start, recorded in the
  JSONL notes. (2) **Dual pcap**: odin during the steady-state window (over
  ssh) + the Mac during the CGNAT window; both name-scanned for n0 tokens
  (`relay.iroh.network`, `*.iroh.link`, n0 DNS), both non-vacuous (the M1.1
  discipline). (3) **`relay_attribution_fsn1_only` (gating)**: every relayed
  `path_report` across all five nodes names the fsn1 relay — a fleet-wide
  no-n0 check the pcaps alone cannot give. The relay operator's view is
  stated, not implied: fsn1's `events.jsonl` window for the run is archived
  as evidence — it enumerates which `EndpointId`s connected when (connection
  metadata, content-blind: ADR 0012 §2's conceded envelope). That archive
  plus the per-pair latency numbers IS the H4-measured deliverable.
- **H3b — the mid-run firewall flip on the fleet's cloud seat.** During the
  H3b window, hetz gets the committed dual-stack `block-udp` (v4 AND v6 —
  the M1.1 IPv6-escape lesson; the forcing claim depends on it), making
  direct QUIC physically impossible: (a) **live fallback** — both
  established LAN↔hetz connections must migrate direct→relay
  (time-to-fallback = block-applied → first relay sample, recorded;
  transient Degraded allowed, Gone is a failure); (b) **one fresh
  relay-forced dial** — the `deck` daemon is restarted mid-block so its hetz
  pair re-establishes relay-only (odin↔hetz stays continuous through the
  block); (c) **recovery** — post-unblock, the pairs return to direct
  (relay→direct transition observed; time recorded). The Mac is not
  involved (its window comes later; mac↔hetz fallback is not claimed).

*Test matrix (hermetic: the CI mesh lane, unchanged lanes):*

- `proxenos-mesh` endpoint-pair test (`bind_local`, the existing pattern):
  `path_report` lines appear at the keepalive cadence with all five fields,
  `path_kind=direct` on loopback, and emission continues across intervals
  with NO pong flowing (the unconditional-emission property, driven at the
  step-method level like the sweep-race test).
- The existing matrix is untouched; no new test binaries (the report
  assertions ride the existing endpoint-pair binaries — the macOS
  test-binary budget).

*The recorded live run (`results/M1.4.jsonl`, runtime-computed pass, deferred
never masks pass; policy stated per run = `AllowDevSoftware`, software
roots). Falsifiable criteria — gating (pair counts per the ratified
four-seat fleet):* `policy_named` (every `mesh_started` line, all four
nodes), `steady_state_converged` (the 3 non-mac pairs Up within 120 s of
the last non-mac start), `lan_lan_direct` ×1 and `lan_cloud_direct` ×2
(≥ 0.95 each, ≥ 30 samples, post-settle), `steady_state_stable` (no non-Up
transition among the 3 pairs inside the window), `h3b_connectivity_held`
(no Gone on the two LAN↔hetz pairs during the block; transient Degraded
allowed; the deliberate `deck` restart's shutdown closes exempt),
`h3b_relay_ratio` (= 1.0 post-settle during the block, each pair),
`h3b_fallback_observed` (a direct→relay sample transition per pair; time
recorded), `h3b_fresh_dial_relay` (the restarted `deck` daemon's hetz pair
re-establishes relay-only mid-block), `h3b_recovery_direct` (relay→direct
after unblock; time recorded), `cellular_converged` (mac's 3 pairs Up
within 180 s of mac's `mesh_started`, WG down),
`relay_attribution_fsn1_only`, `no_n0_pcap` (both captures, non-vacuous).
*Recorded, non-gating:* `cellular_cloud_direct_ratio` (vs the ≥ 0.90
target), `cellular_lan_direct_ratio` ×2 (+ hole-punch
success/time-to-direct — the findings the risk bullet anticipates), per-pair
RTT median/p95 by path kind, migration counts, the fsn1 `events.jsonl`
archive reference, binary provenance, and the carrier/CGNAT note.

*Staged annotations (apply at M1.4 close, verbatim; nothing below lands
before the run is recorded):*

- **ADR 0015** (the deferred-set bullet): append
  > ✅ **H2 / H4-measured / H3b discharged at byzantion/1.4 (close date):**
  > the five-seat Unix fleet run is recorded (`results/M1.4.jsonl`) —
  > convergence, per-pair-class direct ratios (LAN/cloud gated ≥ 0.95;
  > CGNAT recorded as findings), live relay fallback + recovery under a
  > forced dual-stack UDP cut, dual-pcap zero-n0 + fsn1-only relay
  > attribution, and the relay operator's metadata view archived (0012 §2's
  > conceded envelope, measured). H6 (iOS Secure-Enclave root) remains —
  > M1.5. Close text in the byzantion/phase-1 PRD M1.4 section.
- **invariants.md** — the mesh-supervisor bullet gains one sentence:
  > The observability contract's event registry is APPEND-ONLY;
  > byzantion/1.4 appended the periodic advisory `path_report` (one per
  > supervised connection per keepalive interval, target `mesh` at DEBUG —
  > lifecycle events stay INFO), advisory telemetry only, never a state or
  > routing input; `PathMetrics.path_changes` stays a stateless 0 until an
  > in-process consumer arrives (byzantion/phase-4).
- **CLAUDE.md**: the mesh bullet's supervisor line gains "; the
  observability contract gained the periodic advisory `path_report` at
  byzantion/1.4 (debug-level telemetry; the event registry is append-only)"
  — and the Status snapshot's byzantion entry marks M1.4 done (next: 1.5).

*M1.4 non-goals:* no topology/discovery change (the static `[mesh]` peer
list stands — phase-2); no routing off path data or presence (phase-4 —
`path_report` is advisory telemetry); no stateful `path_changes` (trigger
recorded above); no Windows seat (`future/0036` custody gates the first
one); no Production-policy live claim (M1.5); no multi-relay/redundancy; no
coordinator; no new audit kinds (stays 43), no new IPC tags, no
proto/migration change, no new dependency; `mesh` stays OFF-by-default and
the default `--workspace` gate grows no iroh dependency; NO version bump
(the phase closes at `0.13.0` — the next `0.x` minor, `docs/versioning.md`).

*Exit (the executor verifies):* `path_report` landed with the hermetic
cadence/unconditional-emission coverage and the mesh lane green; the fresh
fleet provision + fsn1 redeploy done and recorded (epoch 1); `m14`
(runner + aggregator) in the spike workspace, building and unit-testing in
its own workspace; the staged run executed in phase order with the WG
discipline held; `results/M1.4.jsonl` PASS on every gating criterion with
the findings recorded; the pcaps + relay-events archive referenced from the
JSONL; the staged annotations applied; phase acceptance criterion 4
dischargeable.

> **M1.4 CLOSED 2026-07-04.** Landed as three commits: part 1 (`path_report`
> in `crates/proxenos-mesh` + the hermetic pair), part 2 (the `m14` harness +
> the ratified four-seat spec amendment), part 3 (this close + annotations +
> `results/M1.4.jsonl`).
> **The ratified fleet (deviation note above):** mac (Apple Silicon, T-Mobile
> cellular = CGNAT) · odin (x86_64 Bazzite) · deck (the operator's Steam
> Deck, x86_64 Bazzite — a zero-residue guest seat, removed after the run) ·
> hetz (disposable Hetzner hel1 cx23, public dual-stack) — through the
> standing fsn1 (Falkenstein) relay, freshly provisioned (4 members, epoch 1,
> root never persisted; the relay's m12-era a/b/d/e membership REPLACED — the
> old files retired on-box).
> **What's proven (hermetic):** `path_report` at the keepalive cadence with
> all five fields and `direct` on loopback, both directions; unconditional
> emission with NO pong ever fed (fresh → degraded, driven at the
> step-method level), values verbatim from `path()`, late ticks for
> torn-down keys dropped; the aggregator's parsing contract pinned against
> live-captured lines (timestamp shape; `relay_url` persisting on `direct`
> samples; close reasons with inner k=v).
> **Live run (recorded 2026-07-04, `results/M1.4.jsonl`, PASS on every
> gating criterion, zero deferrals; policy stated `AllowDevSoftware` —
> software roots; ONE Odin-built debug proxd distributed odin→deck+hetz, max
> required symbol GLIBC_2.39):** steady state 07:49–08:04Z — convergence
> worst 6.1 s, all three gated ratios **1.0** (84 samples each, ≥ 0.95
> gate), zero non-Up transitions; H3b 08:04–08:20Z — dual-stack UDP cut on
> hetz forced direct→relay in 27.8 s / 29.4 s with NO connectivity loss,
> relay-ratio 1.0 mid-block (56 samples/pair), the mid-block deck restart
> re-established its hetz pair relay-only, recovery to direct 30.7 s / 0.7 s
> after the unblock; CGNAT window 09:17–09:32Z (WG down, the guard held) —
> mac's three pairs Up in 1.4 s, **CGNAT↔public hole-punch succeeded in
> 10 s and stayed 1.0 direct** (target 0.90), **both CGNAT↔NAT pairs 0.0
> direct** (81 samples each — the anticipated hard-pair finding, recorded
> not hidden). Attribution: 6 258 path_reports, 817 relayed, every named
> relay fsn1, zero foreign; dual pcap zero-n0 (885 k packets total), the
> mac capture's relay traffic identified in its NAT64/464XLAT-embedded form
> (T-Mobile DNS64; "direct" on that carrier is peer-to-peer UDP through
> NAT64). The relay tax measured: odin↔deck 5 ms direct vs 290 ms relayed;
> mac↔hetz 253 ms direct vs 1 157 ms relayed. fsn1's `events.jsonl` window
> archived (0012 §2's envelope — the H4-measured deliverable).
> **Recorded operational deviations (all evidence-neutral, stamps honest):**
> the driver's H3b restart step aborted on a local-shell tilde expansion —
> the block/window continued uninterrupted and the remainder (restart,
> unblock, recovery) was driven manually with correct stamps; the first
> CGNAT window (08:29–08:44Z) lost its pcap (the capture died at the WG
> teardown) — the window was RE-RUN in full (09:17–09:32Z) and the first
> window's log archived as supplementary; the odin steady pcap is a
> post-run re-capture over the still-running steady fleet (the in-window
> systemd unit wrote no file — tcpdump privilege-drop/SELinux on Bazzite;
> replaced with a pipe-to-shell capture). Orchestration lessons recorded in
> the m14 docs: ssh watcher-loop storms can self-sustain against sshd
> MaxStartups; the deck's WiFi power-save throttles inbound ssh (never the
> mesh — its own keepalives keep the path warm).
> **What's NOT proven here:** no Windows seat (unchanged — `future/0036`
> custody gates the first one); ONE home NAT (odin+deck share it; a second
> independent home NAT remains the named limitation); CGNAT↔NAT hole-punch
> did NOT succeed on this carrier pairing (a finding — the relay carried
> those pairs correctly); nothing under `Production` policy (M1.5's
> Secure-Enclave root is the first).
>
> *Later (2026-12-22): this run cannot tell NAT behaviour from missing address discovery, so its two
> CGNAT↔NAT pairs at 0.0 direct do not show a hard pair. Owed release-readiness t8/09 has the reason.
> The close did not rest on them: the CGNAT ratios were recorded, not gated, and the relay carried
> both pairs.*

**M1.5 — iOS Secure-Enclave root (hardware-gated, discrete; the LAST milestone —
its close IS the phase close, `0.13.0`).** H6: the `mesh-root`
iOS variant signs the **byte-identical** DeviceCert with a real Secure-Enclave
P-256 key; admission behaves identically to the software-key path. Gated on M1.2
(the frozen format is what must be byte-identical). This is the phone-root story
becoming real hardware for the first time.
**Spec resolved 2026-07-04 (operator sign-off on the recorded decisions,
including the shared-core direction set by the ratified Android-app plan); the
sub-sections below are the executable spec.** What lands where: an ADDITIVE
external-signer mint API in `proxenos-mesh-cert` plus the repo's first
committed golden vectors (default gate); a new top-level `ios/` tree — the
**Proxenos Root** app and a quarantined C-ABI shim workspace (never main-gate,
the spike-quarantine pattern); an `m15` runner in the spike workspace. **No new
dependency anywhere in the workspace; ZERO wire change** — external assembly is
already format-supported (the crate's own `RawRoot` tests assemble se-stamped
certs outside `mint` and they pass `Production`). If ANY step appears to force
a wire change, STOP: that is a cert/snapshot `format_version` / ADR event,
never an M1.5 detail.

*Resolved decisions (recorded here; ADR 0015 + invariants.md + CLAUDE.md +
versioning.md are annotated at close — staged texts below):*

- **The shared provisioning core (the Android decision, ratified 2026-07-04).**
  An Android app is planned (with BOTH Android custody tiers in view), so the
  security-critical components are ONE codebase, never per-platform
  reimplementations: payload construction, the ⑥ stamping discipline,
  cert/snapshot assembly, and verification stay in `proxenos-mesh-cert` — the
  core IS the production crate, so verify is the production verifier. Only the
  signature itself is platform code (SE = CryptoKit; Android = Keystore —
  irreducibly native), behind a narrow platform-side signer abstraction (a
  Swift protocol now, a Kotlin interface later): `sign(bytes) -> r||s(64)`,
  `publicKeyX963()`, self-attested custody class. Android's two tiers map
  honestly: StrongBox → the existing token 2; TEE-backed Keystore has NO token
  today and is never aliased to `strongbox` (ADR 0016) — TEE support is a
  deliberate future `KEY_PROVENANCE_TEE` const append + verifier upgrade
  (0016's anticipated surgical growth, NOT a `format_version` bump). Rejected:
  a pure-Swift encoder — with Android real it terminalizes into two native
  reimplementations of a frozen format, a standing conformance surface the
  M1.2 authority-identity rationale exists to avoid.
- **The external-mint API (additive on the frozen crate; names indicative).**
  `ExternalKeyCustody` — a CLOSED two-variant enum (`SecureEnclave` → `se`=1,
  `StrongBox` → 2); `dev_software` is structurally UNREPRESENTABLE in the
  external path (software roots use `MeshRoot`; a raw-u32 custody parameter is
  the exact hole this API must never grow).
  `external_cert_payload_bytes(payload, custody, issuer_pub_sec1)` force-stamps
  `format_version` / `transport_key_kind` / `key_provenance` /
  `issuer_key_sec1` and refuses unified slots — `mint`'s guards, verbatim —
  and returns the exact bytes to sign; `assemble_cert(payload_bytes, sig64)`,
  `external_snapshot_payload_bytes(epoch, certs, revocation)`, and
  `assemble_snapshot(...)` complete the set (the snapshot builder matches
  `sign_snapshot`'s shape, parity-tested — RFC 6979 determinism makes the
  software-key parity check byte-exact end-to-end). An externally-signed
  REVOCATION list is deliberately out of scope (no consumer: the M1.5
  provision is epoch 1, no revocation; recorded trigger: the first
  phone-driven revocation ceremony — likely coordinator-era).
- **The FFI boundary — a hand-written C-ABI shim, pure bytes-in/bytes-out, NO
  callbacks (ratified; UniFFI declined for now).** The platform drives the
  sequence (build payload bytes → sign natively → assemble), so the shim is
  ~6 pure functions over byte buffers (the payload builders, the assemblers, a
  buffer-free; names indicative) behind a hand-authored header. It lives at
  `ios/mesh-cert-ffi/` as its OWN Cargo workspace (the spike-quarantine
  pattern), path-dep on `crates/proxenos-mesh-cert`: its mechanical
  pointer/len `unsafe` stays OUT of the main workspace (the allowed-`unsafe`
  set is UNCHANGED) and it carries NO trust logic — logic stays in the
  gate-covered crate. No forcing function blocks the same C ABI serving
  Android later (JNI glue — writable in Rust via the `jni` crate — or JNA).
  **Recorded trigger to adopt UniFFI:** the Android app starts, or the FFI
  surface outgrows the provisioning primitives.
- **The app — in-repo `ios/` (ratified): "Proxenos Root", a root-provisioning
  tool and nothing else.** Not the fleet UI (byzantion/phase-5), not
  onboarding/recovery UX (ADR 0014's later-phase fork; `future/0035`), never a
  harness (Amendment 04). Xcode target `ProxenosRoot`, the operator's personal
  team, on-device deploy only. Authored Swift sources carry the AGPL-3.0-only
  SPDX header in Swift comment flavor; the CI `license` find extends to
  `ios/**/*.swift` in the commit that creates them. HA-CAA coverage already
  spans the repo; the own-repo split the mobile-licensing decision anticipates
  stays a recorded trigger (store distribution / the first outside
  contribution). **The personal-team root is DISPOSABLE BY DESIGN (named
  caveat, carried to the close text):** team migration to the PBC signer makes
  SE keys unreachable (keychain access groups are team-prefixed) →
  re-root/re-pair — ADR 0014's first-class outcome, accepted up front.
- **SE mechanics (verified against the tree, not asserted).** Key: CryptoKit
  `SecureEnclave.P256.Signing.PrivateKey` (P-256 is ADR 0011's
  universal-secure-element-curve decision doing its job), persisted via its
  SE-encrypted `dataRepresentation` — **the project's first DURABLE root**
  (the software `MeshRoot` dies with its process; the phone root signs future
  epochs without re-pairing). Custody attributes:
  `kSecAttrAccessibleWhenUnlockedThisDeviceOnly`; access control
  `.privateKeyUsage + .userPresence` — deliberately NOT `.biometryCurrentSet`
  (a Face ID re-enroll must not brick the root); one presence evaluation
  authorizes a provision batch via a shared `LAContext`. Signing:
  `signature(for:)` = ECDSA/SHA-256 over the message with hardware-TRNG k
  (ADR 0011: RFC 6979 is the SOFTWARE-signer rule; the verify path is
  k-agnostic plain ECDSA and enforces no low-S — confirmed in the pinned
  `ecdsa` sources against `verify_sig`, lib.rs:483–490); `.rawRepresentation`
  IS the stored 64-byte `r||s`; `x963Representation` IS the 65-byte
  uncompressed SEC1 form the byte-equal issuer/authority claims pin. All
  three wire forms align natively — no conversion layer exists to drift.
- **The provision flow (the `mesh-root provision` mirror, custody-corrected).**
  Device transport secrets are NOT generated on (or ever shown to) the phone:
  `m15 prep` generates the device keys Mac-side (the m14 seeding pattern) and
  emits a provisioning-request JSON of `{name, endpoint_id}` pairs; the
  request travels to the phone (Files/AirDrop share sheet); the app mints one
  cert per member (`device_uuid` = name, `user_id` = "operator", `role` =
  "member", `chain_depth` = 1, validity default 30 d — the mesh-root
  defaults) plus the epoch-1 snapshot, and exports `root-pub.sec1` +
  `snapshot-1.bin` back the same way. The app needs no Ed25519 at all.
- **Golden vectors — the repo's first committed cross-language conformance
  contract (none exist today; mandatory under every strategy).** Three
  layers: (1) Rust-side fixed-key vectors (the `RawRoot` pattern, se-stamped;
  RFC 6979 makes the full expected `DeviceCert` byte-deterministic) committed
  under `crates/proxenos-mesh-cert/tests/vectors/` and checked in the DEFAULT
  gate — which also pins the encoding against future prost upgrades; (2) a
  committed SWIFT-produced fixture (payload bytes + signature + pubkey,
  software-key-signed) byte-compared AND `Production`-verified by a Rust gate
  test — platform drift detection with no Swift in CI; (3) the Swift test
  suite (operator-run `xcodebuild test`; software P-256 keys — the simulator
  has no SE) consumes the same files both directions. Byte-identity is
  claimed over PAYLOAD bytes; signatures are checked by VERIFY (ECDSA
  signatures are never byte-comparable across k choices — CryptoKit software
  signing is randomized, the SE too).
- **fsn1 rollout + post-run posture (ratified).** The run redeploys fsn1
  atomically (the M1.2 recipe) with the SE `root-pub.sec1` + snapshot and
  `verifier_policy = "production"` — the relay's first Production posture.
  AFTER the recorded run the relay is RESTORED to a software-root
  `allow-dev-software` posture (the M1.1 restore precedent): byzantion/phase-2
  is coordinator work — membership distribution is the thing under
  development, and an SE root would put a phone ceremony inside every
  snapshot-churn iteration. The SE artifacts are archived as evidence.
  **Recorded graduation trigger:** fsn1 moves to a durable hardware root when
  the phase-2 coordinator automates membership distribution (the phone signs,
  the coordinator distributes — the ceremony amortized by tooling, not
  absorbed as dev friction). A policy hybrid is incoherent — a foreign
  software root fails the AUTHORITY match regardless of policy, and the phone
  cannot mint `dev_software` — so graduation means SE + Production, whole.

*Environment bring-up (an operator checklist at implementation start — a
step-plan prerequisite, OFF the spec's critical path; detect, don't assume):*
Xcode + CLT selected; the personal-team Apple ID signed into Xcode; iPhone
Developer Mode + device pairing/trust; `rustup target add aarch64-apple-ios`.
Interactive steps are handed to the operator (shell steps via `! <command>`,
GUI steps as a checklist).

*Test matrix (hermetic: `proxenos-mesh-cert` in the default gate; the Swift
suite operator-run, never main-gate):*

- The **format-identity test** (H6's byte claim, hermetically): external(`se`)
  vs `mint`(`dev_software`) payload bytes over identical fields differ at
  EXACTLY the tag-12 provenance varint.
- External-mint guards: force-stamping parity with `mint` (issuer, versions,
  kind); unified-slot refusal; the closed custody enum admits no third value;
  snapshot-builder parity with `sign_snapshot` (byte-exact under a software
  key via RFC 6979 determinism).
- Vector layer 1: the fixed-key expected-bytes vectors verified — payload
  bytes byte-equal, the signature verifies, and the full cert admits under
  `Production` via `AuthorizedSet::from_snapshot`.
- Vector layer 2 (lands with the ios/ part): the committed Swift fixture
  byte-compared + `Production`-verified by a Rust gate test.
- Test-binary budget: every new assertion rides the EXISTING
  `format_freeze_table`/`_proptest` pair + unit tests — zero new test
  binaries (the macOS budget).
- Swift (operator-run): encode the vectors both directions; verify the
  Rust-produced vector signature via CryptoKit.

*The recorded live run (`results/M1.5.jsonl`, a new `m15` runner — the m13
shape (spawn real proxd, parse the stable `mesh`-target events) plus a
`verify` step; runtime-computed pass, deferred never masks pass; **the FIRST
run recorded under `Production`** — every earlier milestone stated
`AllowDevSoftware`):*

Sequence: (0) prep — Mac-side device keys + the request JSON, plus a fresh
SOFTWARE control provision (`mesh-root`, `dev_software` — self-contained,
no m14 leftovers) for the negative arm; (1) the phone ceremony — SE root
created (user presence), request imported, certs + the epoch-1 snapshot
minted and exported; (2) verify — Mac-side verification of the ACTUAL
exported artifacts with the production crate under `Production` (this
replaces on-device self-verify: the consuming-side check is the claim that
matters); (3) fsn1 redeployed (SE root, `"production"`); (4) two mac-local
proxd (the M1.3 topology, connected through fsn1 from config — stated
honestly, not relay-forced) with `verifier_policy` ABSENT from both `[mesh]`
tables — **the Production default realized live for the first time**; a↔b
Up; a stranger (valid keys, NOT in the set) dials DIRECT so the refusal
attributes to the daemon's admission, not the relay (the M1.3 attribution
discipline); (5) the NEGATIVE control, same run — daemon a re-pointed at the
software control artifacts, policy still absent: the validly-signed
`dev_software` snapshot installs an EMPTY membership (individually-invalid
certs drop; `members=0` observed) and b's redial is refused; (6) restore —
fsn1 back to the software posture (the ratified decision above), the SE
artifacts archived.

Falsifiable criteria — gating: `se_artifacts_verified_production` (every
exported cert carries provenance `se`, the chain walks, the snapshot
outer-verifies under `Production`); `payload_format_identity` (expected
payload bytes constructed Mac-side with `se` + the phone's issuer pub are
BYTE-EQUAL to the phone cert's embedded payload — the H6 comparison, live);
`relay_production_installed` (the fsn1 event log shows `snapshot_installed`
with the SE epoch under `policy=Production`); `production_policy_named`
(every `mesh_started` line names `Production`, with the config key ABSENT);
`se_admission_up` (a↔b Up under the SE root); `stranger_refused`;
`dev_software_refused_under_production` (`members=0` + the refused redial).
Recorded, non-gating: hardware identity (iPhone model, iOS version — the
honest-close hardware naming), time-to-provision + user-presence UX notes,
the artifact archive path, binary provenance, the restore confirmation.

*Staged annotations (apply at M1.5 close = the PHASE close, verbatim; nothing
below lands before the run is recorded):*

- **ADR 0015** (the deferred-set bullet, after the M1.4 ✅): append
  > ✅ **H6 discharged at byzantion/1.5 (close date) — the deferred set is
  > complete:** an iOS Secure-Enclave P-256 root (Proxenos Root, `ios/`)
  > minted a format-identical `se`-provenance chain and a minimal fleet
  > admitted it under `Production` policy through the standing fsn1 relay —
  > the first Production-policy live evidence; a `dev_software` control chain
  > was refused under the same policy in the same run
  > (`results/M1.5.jsonl`). byzantion/phase-1 CLOSES at `0.13.0`; close text
  > in the PRD M1.5 section.
- **invariants.md** — the freeze bullet's closing clause "(H6/M1.5 depends on
  byte-stability)" becomes "(H6 discharged at byzantion/1.5 on the frozen
  bytes — fielded SE-rooted certs exist; byte-stability remains the standing
  contract)"; the verifier-policy bullet's closing parenthetical gains ", and
  the first `Production` live evidence is byzantion/1.5
  (`results/M1.5.jsonl`: SE-rooted admission + the dev_software refusal)".
- **invariants.md** ADDs one bullet, full text:
  > **External-signer minting keeps the ⑥ stamping discipline
  > (byzantion/1.5).** The `proxenos-mesh-cert` external-mint API
  > force-stamps `format_version`/`transport_key_kind`/`key_provenance`/
  > `issuer_key_sec1` itself; custody crosses ONLY as the closed enum
  > (`se`/`strongbox` — `dev_software` is structurally unrepresentable in
  > the external path; software roots use `MeshRoot`), never a raw u32.
  > Platform enclave layers sign and self-attest custody (Swift/SE now;
  > Android later — StrongBox is token 2; TEE-tier custody requires a NEW
  > appended token, never aliased to `strongbox`, ADR 0016); the C-ABI shim
  > (`ios/mesh-cert-ffi`, its own workspace) is marshaling only — no trust
  > logic outside the gate-covered crate, and the workspace allowed-`unsafe`
  > set is unchanged. The committed vectors under
  > `crates/proxenos-mesh-cert/tests/vectors/` are the cross-language
  > conformance contract; platform fixtures are verified in the DEFAULT
  > gate.
- **CLAUDE.md**: the mesh block gains ONE line — "external-signer minting
  keeps the ⑥ stamping discipline (byzantion/1.5): custody is a closed enum,
  the shim is marshaling-only, the committed vectors are the cross-language
  conformance contract — full text in invariants.md"; the Status snapshot's
  byzantion entry is REPLACED by the short CLOSED form (the maintenance
  rule: 2–6 lines naming the five milestones, `0.13.0`, and the pointers);
  the workspace-version citation moves to `0.13.0` in the SAME closing
  commit (CI-enforced).
- **versioning.md**: the existing `0.13.0` row drops its "PLANNED" marker
  (the row is already written — the close only removes the marker).
- **This PRD**: the Status header → CLOSED (close date, `0.13.0`); the
  byzantion README phase table marks phase-1 closed. The spike doc's H6 row
  is NOT back-edited (the M1.4 precedent — discharge evidence lands in the
  PRD and the ADR annotation).

*M1.5 non-goals:* no Android app (the core is BUILT FOR it — the Kotlin
layer, the StrongBox exercise, and the TEE token decision belong to the
Android plan); no UniFFI (trigger recorded); no store distribution,
reproducible-builds attestation, or update channel (app-plan deliverables —
this build is operator-personal-team, on-device); no custody ATTESTATION
(provenance stays self-attested per ADR 0016 — App-Attest-style gating is
managed-tier-only territory, invariants.md "Licensing & contribution"); no
onboarding/recovery UX (ADR 0014's later fork; `future/0035`); no
phone-driven revocation ceremony (epoch-1 provision only; trigger recorded);
no depth≥2 / `AuthorityCert`; no coordinator (artifacts still move by
file/share-sheet); no fleet UI (phase-5); no new audit kinds (stays 43), no
new IPC tags, no proto/migration change, no new WORKSPACE dependency (and
none planned Swift-side — the app is CryptoKit/SwiftUI + the shim); `mesh`
stays OFF-by-default and the default `--workspace` gate grows no iroh
dependency; NO version bump in the milestone's working commits — the CLOSE
bumps to `0.13.0` (the phase-close rule, `docs/versioning.md`).

*Exit (the executor verifies):* the external-mint API + vectors landed and
the default gate green (format-identity, parity, and vector tests included);
`ios/` builds and deploys to the operator's iPhone with SPDX headers + the
CI license-find extension; the Swift fixture committed and its gate test
green; `m15` building and unit-testing in the spike workspace (its own
gate, as ever); the phone ceremony done on real SE hardware;
`results/M1.5.jsonl` PASS on every gating criterion; fsn1 restored and the
archive recorded; the staged annotations applied; **phase acceptance
criteria 5 and 6 discharged — byzantion/phase-1 CLOSES at `0.13.0` in the
closing merge commit** (CLAUDE.md citation in the same commit; `cargo clean`
before the bump rebuild — the recorded convention).

> **M1.5 CLOSED 2026-07-04 — and the phase with it (`0.13.0`).** Landed as
> five commits + the close: part 1 (`2c4e29f` — the external-signer mint API,
> the repo's first committed golden vectors, the format-identity tests),
> part 2a (`af9c15c` — the mesh-cert-ffi C-ABI shim, its own quarantined
> workspace), part 2b (`472a4a6` — Proxenos Root, the Swift conformance
> suite, the committed Swift fixture + its default-gate Rust test), part 3a
> (`7f80036` — the m15 runner), part 3b (`280eade` — the recorded run).
> **The recorded run (`results/M1.5.jsonl`, PASS on all seven gating
> criteria):** the root was a REAL Secure Enclave — iPhone 17 Pro
> (iPhone18,1), iOS 26.5.2, CryptoKit `SecureEnclave.P256`, Face ID user
> presence; 2 certs + the epoch-1 snapshot minted in **3.1 s under ONE
> presence evaluation** (the shared-`LAContext` batch design as specced).
> The H6 byte claim held live — the phone's payloads byte-equal the
> Mac-side production-builder rebuild; fsn1 served the SE root at
> `members=2 epoch=1 policy=Production` (its FIRST Production posture);
> a↔b admitted with `verifier_policy` ABSENT from both `[mesh]` tables —
> the fail-closed default realized live for the first time; the stranger's
> DIRECT loopback dial was refused with the admission gate's exact reason
> bytes (`ApplicationClose` code 1, "unauthorized: endpoint not in mesh
> membership" — daemon-attributed, never the relay); the `dev_software`
> control chain installed `members=0` and b's redial was refused under the
> same absent-key policy in the same run. fsn1 was RESTORED to the software
> posture inside the run (recorded: `members=4 epoch=1
> policy=AllowDevSoftware`); SE artifacts archived at
> `fsn1:/etc/proxenos-relay/m15-se-artifacts` + `~/m15-artifacts` (Mac).
> **Honest close — what is NOT proven:** the personal-team root is
> DISPOSABLE BY DESIGN (team migration orphans the SE key → re-root/re-pair
> — ADR 0014's first-class outcome, the named caveat carried); the
> durable-root claim is HALF-proven — the keychain blob persists, but only
> epoch 1 in one app session was exercised, and the app has NO epoch>1
> signing flow yet (coordinator-era; the recorded phone-driven-ceremony
> trigger covers it); user presence proves a TAP, not content — iOS has no
> trusted display, so the phone APP is the trust boundary and its
> smallness/zero-dependency auditability is the mitigation (the standing
> argument for keeping Proxenos Root a separate, tiny app); the SE code
> path has exactly one recorded exercise (the Swift suite runs software
> keys — the simulator has no SE); the ceremony's AirDrop channel was not
> independently authenticated (no root-fingerprint comparison step) — the
> recorded fix direction is QR-DISPLAY of the root public key. Custody
> stays self-attested (ADR 0016; attestation is managed-tier-only
> territory). Phone-app packaging (one app vs two), root-pub QR-display,
> and third-party model surfacing are recorded with their triggers in
> `docs/future/0041`.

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
   **`0.13.0`** (the next `0.x` minor — the decoupled convention,
   `docs/versioning.md`).

## Risks and open questions

- **Close-version convention** — RESOLVED (owner call, 2026-07-02): the phase
  closes at `0.13.0`; the 0.x minor is a cross-track phase-close ledger (the
  "v1.0 phase number" reading of the minor digit is retired; CLAUDE.md updated).
  SUPERSEDED (owner call, 2026-07-03): the ledger reading is itself retired —
  `0.13.0` stands, read as simply the next minor; the convention + the
  phase↔version history table now live in `docs/versioning.md`.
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
  *Amended (2026-12-30, rr-operator-3544):* LLM Root Beta, the phone app, has one
  managed relay's name, address and region and its coordinator's id built in, and puts
  them into the member list that it signs. A change of one of them needs a new build of
  that app. proxd and the desktop app still have no relay name built in.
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
