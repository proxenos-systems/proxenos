# ADR 0015 — Mesh transport: iroh / dial-by-EndpointId

> **Status:** Accepted
> **Date:** 2026-07-01
> **Ratified:** 2026-07-01 — on owner review of the recorded evidence
> (`docs/spikes/iroh-mesh-transport.md`; `spikes/iroh-mesh/results/`: H1
> one-way door, H5 frames-ride-iroh, H9 provision/revoke — all PASS), with the
> deferral framing amended (the un-exercised Custom-relay path is a mesh-phase
> **entry gate**, see Consequences) and the format-freeze checklist recorded below.
> The "(on acceptance)" qualifiers in this header are now operative.
> **Supersedes (on acceptance):** the WireGuard-specific data-plane statements of
> [ADR 0011](0011-device-cert-format-and-trust-chain.md) (decision 1 keys-list,
> decision 3 `mesh_ip`, and the "separate X25519 WireGuard key / boringtun"
> consequence) and [ADR 0012](0012-zero-knowledge-boundary.md) (§1 "WireGuard-encrypted
> end to end", the `mesh_ip` addressing bind, §5 "the data path is WireGuard").
> **Resolves:** [ADR 0005](0005-defer-mesh-to-v2.md) / Amendment 03's explicitly
> deferred mesh-transport decision ("WireGuard or Noise") → **QUIC/TLS 1.3 via iroh**.
> **Related:** `docs/spikes/iroh-mesh-transport.md` (the evaluation + graduation path),
> `future/0022` (the Ed25519 cross-host capability envelope — a *distinct* key slot),
> `future/0033` (the v2 mesh data-plane this rewrites off WireGuard onto iroh).

## Context

The mesh transport substrate was unbuilt and its choice was **deferred** by ADR 0005 /
Amendment 03 ("WireGuard or Noise, decided at the mesh phase PRD"). ADRs 0011 and 0012
were written after that deferral but encoded WireGuard-specific *consequences* of a
choice never actually closed (the X25519/boringtun data plane, the `mesh_ip` overlay
address). This ADR closes the deferred decision and propagates its resolution.

The candidate is **iroh** (Rust QUIC, dial-by-Ed25519-key, hole-punch + relay fallback,
stable 1.0). It absorbs the connectivity plane as a maintained dependency while Proxenos
keeps 100% of its differentiator — the phone-rooted P-256 trust root and the
zero-knowledge coordinator — in its own code. iroh authenticates *that you are talking to
endpoint X*; it imposes no authorization, policy, or trust-root model. That clean split is
why it is worth adopting rather than building a WireGuard/Nebula overlay by hand.

A quarantined evaluation spike (`spikes/iroh-mesh/`, its own workspace, iroh kept out of the
main gate) evaluated it against iroh 1.0.1 with recorded, falsifiable evidence — the *harness*
is a disposable vehicle, but the decision and the artifacts it produces are the seed of the
mesh phase, not throwaway work. The load-bearing results (all recorded, all green on evaluated
criteria):

- **H1 (the one-way door) — proven.** A P-256 phone-root DeviceCert admits a peer iff its
  Ed25519 `EndpointId` is in the validated, unrevoked membership set; an unauthorized /
  foreign-root peer is rejected at iroh's `EndpointHooks::after_handshake` **before any
  application data flows** (`app_bytes_from_unauthorized == 0`, `reject_stage =
  after_handshake`). This is the result that gets ratified.
- **H5 — proven.** proxd's exact length-delimited prost frame model (the vendored
  `proxenos-ipc` codec) rides an iroh bidirectional stream — byte-identical echo, the same
  16 MiB `FrameTooLarge` semantics, and a **real** `proxenos-proto` `ClientFrame` /
  `ServerFrame` round-trip. The iroh half-streams satisfy tokio's io traits, so
  `tokio::io::join` + the existing `Connection` boxing works unchanged.
- **H9 — proven.** Provisioning and revocation distribute through an untrusted
  signed-state cache that holds no key: provision→admit, revoke→refuse + existing-connection
  teardown, tamper detection, and rollback resistance (monotonic seq).
- **H8 — finding recorded.** A graceful close is fast and carries an informative cause; an
  abrupt endpoint loss is **not** surfaced quickly (iroh does no liveness detection, its
  documented non-goal) — so proxd owns presence/keepalive above iroh.

## Decision

1. **Adopt iroh as the mesh transport substrate**, behind a `MeshTransport` trait seam
   (dial-by-identity, open-stream, framed send/recv) so the transport choice stays
   reversible. Only two of five architectural layers move; both sit behind the seam:

   | Layer | Was (0011/0012) | Now | Moves? |
   |---|---|---|---|
   | Trust root + cert format | P-256 enclave root, Nebula field model, `format_version`, no agility | identical | **No — one-way door** |
   | Transport identity key | X25519 WireGuard key | iroh Ed25519 node key / `EndpointId` | Yes (rotatable-attribute swap) |
   | Data-plane encryption | WireGuard | QUIC/TLS 1.3 | Yes (mechanism; E2E property survives) |
   | Relay | DERP-style, opaque UDP | iroh-relay (a DERP descendant) | **No — phrase stays literally true** |
   | Addressing | `mesh_ip` overlay IP, phone-signed | dial-by-`EndpointId` | Field removed; invariant re-homes |

2. **Address = `EndpointId`; the `mesh_ip` field is removed.** `mesh_ip` was a WireGuard
   IP-overlay routing vestige that iroh structurally lacks (there is no overlay IP; the
   address *is* the key). The addressing invariant re-homes onto **`DeviceCert-signs-
   EndpointId`**: only the phone-rooted chain makes an identity↔address binding
   authoritative; the coordinator may publish a `name→EndpointId` map but never signs it.
   Nothing is persisted (v1.0.0 ships no device cert; the format is frozen in the mesh
   phase), so this is doc-only and reverts cleanly if a no-go emerges.

3. **`role`, `chain_depth`, `allowed_routes` are retained** (transport-independent
   authorization fields). The **P-256 / Nebula-field-model / `format_version` / no-agility
   cert basis is unchanged** — the cert simply signs an `EndpointId` in the transport-key
   slot instead of a WireGuard key. The slot is **type-tagged** (`transport_key_kind`,
   v1 = Ed25519-iroh): the `MeshTransport` seam makes the *code* reversible, but the cert
   format is the actual one-way door, and a WireGuard-fallback X25519 key would be 32
   byte-indistinguishable bytes with different verification semantics. An unknown kind —
   like an unknown `format_version` — is rejected, never silently ignored (0011
   decision 4).

4. **Three keys, kept distinct.** P-256 = enclave cert/root signer (unchanged; iroh does
   not reopen 0011's Ed25519-**root** rejection, which was about the enclave key). Ed25519
   = iroh transport identity (new, attested by the cert). Ed25519 = `future/0022` capability
   envelope signer (a **distinct** cert slot). Unifying the iroh node key with the
   `future/0022` key would silently escalate the accepted phone software-key downgrade from
   "impersonate an endpoint" to "forge capability grants" — forbidden.

5. **Presence is proxd's, not iroh's** (H8): iroh signals connection state but does no
   liveness detection or offline buffering. proxd owns keepalive/presence and
   checkpoint/rewind resumability above the transport.

   > ✅ **Landed at byzantion/1.3 (2026-07-03):** the proxd mesh supervisor owns
   > revoked-live-connection teardown (both directions, epoch-driven,
   > sweep-every-tick) and application-level keepalive/presence; recorded
   > evidence `results/M1.3.jsonl`.

## Consequences

- **Amendments on acceptance:** ADR 0011 decision 1 (transport-key slot → iroh Ed25519
  `EndpointId`), decision 3 (`mesh_ip` removed), and the X25519/boringtun consequence;
  ADR 0012 §1 bullet 1 (WireGuard→QUIC) and bullet 5 (addressing re-homes onto
  `EndpointId`) and §5; `invariants.md` "Mesh coordinator & device identity"
  (the WireGuard-key clause and the `mesh_ip` addressing rule). The DERP-relay language in
  0012 §1 stays literally true (iroh-relay is a DERP descendant) and needs no change.
- **Zero-knowledge property survives; metadata caveat sharpened.** Application traffic is
  QUIC/TLS-1.3-encrypted end-to-end between `EndpointId`s and iroh-relay is content-blind
  (holds no session key), so the "never decrypt relay traffic" floor holds. The H4 audit
  (deferred-measured) must reconcile iroh's *default* discovery (public DHT/DNS) with the
  public "zero-knowledge" framing: the go-with-mitigations posture is coordinator-mediated
  (private) discovery by default, keeping metadata within 0012 §2's already-conceded envelope.
- **Graduation (H1-gated).** On acceptance the durable spike artifacts lift into `crates/`:
  the `MeshTransport` trait into a new `crates/proxenos-ipc/src/transport.rs` (formalizing
  the existing `from_*`/`bind_*` menu; `PeerInfo` gains `mesh_id`), the `mesh_ip`-free
  DeviceCert into the real cert crate, and **iroh enters the workspace with its full
  transitive tree re-vetted against `deny.toml`** (the spike's own lock was invisible to
  root `cargo deny`). Until then iroh stays quarantined out of the main gate.
  As landed (2026-07-01): `crates/proxenos-mesh-cert` (new crate) +
  `crates/proxenos-ipc/src/transport.rs` behind the OFF-by-default `mesh` feature;
  `deny.toml` gained `[graph].targets` (shipped triples) so iroh's wasm-only
  `Unlicense` websocket stack is excluded rather than the license policy widened.

> ⚠ **Addendum (2026-08-07): the `mesh` feature is now ON by default.** The
> OFF-by-default graduation posture served its purpose (a reversible, quarantined
> adoption while byzantion phases 1–10 proved the subsystem), but the split had
> become a liability: release sidecar proxd binaries shipped mesh-less (the
> build scripts run a plain `cargo build -p proxenos-daemon`), the scheduled
> advisories lane never scanned the mesh transitive tree (a real RUSTSEC hid
> there), and the mesh is now the product's main adoption driver — the
> sandboxing synergizes with it, not the reverse. As flipped: `default =
> ["mesh"]` on `proxenos-daemon` and `proxenos-agora` (workspace feature
> unification reaches `proxenos-ipc`/`proxenos-mesh` from the daemon's default,
> so the default `--workspace` gate IS the mesh gate and the former per-crate
> CI mesh lanes are subsumed). The compile opt-out is `--no-default-features`
> — iroh-free by construction, since `proxenos-mesh` is an optional dep — kept
> honest by a ci.yml no-mesh check (clippy over the daemon's
> `cfg(not(feature = "mesh"))` refusal arm, its refusal test, and an
> iroh-absence graph assertion). Runtime enablement is unchanged: `[mesh]`
> table presence = mesh on. The seam itself (this ADR's reversibility story)
> is untouched — only the default flips.
>
> **Update (2026-12-29, #1172):** `proxd join` now writes a settings file of its
> own, `join.toml`, which stands under `config.toml` and turns the mesh on as a
> `[mesh]` table does.
- **Honest costs of WireGuard→QUIC, stated:** (a) **stealth** — a WireGuard responder is
  silent to any prober that cannot produce a valid `mac1`; a QUIC endpoint completes a TLS
  handshake with any prober *before* `after_handshake` rejects, so unauthorized parties
  learn liveness and spend handshake CPU (marginal behind NAT with private discovery;
  recorded in 0012 §2's stated-concession style). (b) **`allowed_routes` re-semanticates**
  — dial-by-`EndpointId` has no packet routing, so "CIDRs this node may *route for*"
  (subnet-router) becomes "CIDRs this node may **proxy egress to**" (application-layer
  gateway); recorded at 0011 decision 3. (c) **No network-interface presentation** —
  removing `mesh_ip` forecloses presenting the mesh as an IP interface to non-proxd
  applications absent a future TUN adapter above iroh streams; deliberate and on-thesis
  (everything transits proxd).
- **Format-freeze checklist (all five decided before any cert is fielded; ①–③ landed in
  `proxenos-mesh-cert` at graduation):** ① the type-tagged transport-key slot (decision 3);
  ② **revocation is device-scoped** (`revoked_device_uuids` — 0011 decision 1: keys are
  rotatable attributes, so revoke-by-key would leave a rotated device's earlier unexpired
  cert valid; cert-hash-scoped revocation for single-cert rotation hygiene stays an open
  item); ③ **`not_before`** joins `not_after` (the Nebula field model's both bounds);
  ④ **admission is symmetric** — iroh runs `after_handshake` on outgoing connections too,
  so every production endpoint installs the hook (a revoked-but-live peer must not keep
  receiving frames from healthy dialers off a stale `name→EndpointId` map); ⑤ the
  coordinator cache versions the **snapshot** — one monotonic epoch over certs +
  revocation delivered atomically, so provisioning is never hostage to revocation-list
  delivery (0014's reserved counter/epoch lands at snapshot scope, not revocation scope).
  > ⚠ **Amended by [ADR 0016](0016-cert-format-multi-authority-reservations.md)
  > (2026-07-03):** the checklist is now **seven** items — ⑥ a closed-enum
  > **key-provenance** field (reject-unknown, fail closed) and ⑦ **issuer-chain
  > structure** (v1 writes depth-1 self-rooted; verifiers walk the chain) are added,
  > and ⑤ is tightened to **authority-scoped** epochs. v1 wire behavior unchanged;
  > fielding remains gated on all seven.

  > ✅ **FROZEN at byzantion/1.2 (2026-07-03):** all seven items are decided
  > and enforced in `proxenos-mesh-cert`; the format is byte-stable from this
  > point (fielded certs may exist). Cert-hash revocation was DECLINED
  > (snapshot-omission retires a superseded cert; revisit trigger: the first
  > presentation-based verification flow). Any further trust-affecting change
  > is a new cert `format_version` / snapshot `format_version`.
- **Deferred, honestly staged — and one gate promoted:** **no relay traversal has been
  demonstrated.** H3a ran `RelayMode::Disabled` (zero-n0 by construction, not a relay
  round-trip) and H3b proved only that the n0 preset *binds*; since the n0 hosted relay is
  architecturally prohibited for production, the self-hosted (`RelayMode::Custom`) relay is
  the guaranteed-connectivity path behind hostile NATs — the **functional Custom-relay
  round-trip is a mesh-phase ENTRY gate**, not merely the H3c cost item. The self-hosted
  relay MUST use iroh-relay's access-control surface (`on_connect`/`on_disconnect` +
  proactive per-`ConnectionId` disconnect on revocation — the relay-side complement of
  H9's daemon-side teardown; never an open relay), and its operator sees connection
  metadata by construction (within 0012 §2's conceded envelope — stated, not implied).
  Also deferred: H2 (fleet NAT/hole-punch direct-ratio), H4-measured (metadata/latency
  numbers), H6 (iOS Secure-Enclave P-256 root — gated on H1's byte-identical cert format),
  H3c (relay cost/latency model). H7 (PQ posture) is informational.
  > **Entry gate DISCHARGED 2026-07-03** (byzantion/1.1 Stage B): the Custom-relay
  > round-trip ran real-internet through the self-hosted, access-controlled relay at
  > `relay.proxenos.systems` — since renamed `fsn1.relay.proxenos.systems`, the
  > region-qualified pattern — (embedded iroh-relay 1.0.1 + `MeshAccessControl`; refusal,
  > proactive revocation-disconnect, zero-n0 pcap, and the H3c cost model all recorded) —
  > `spikes/iroh-mesh/results/M1.1.jsonl`, PASS 18/18; close text in the byzantion/phase-1
  > PRD M1.1 section. H3a and H3c leave the deferred set above; H2/H4-measured/H6 remain.
  > ✅ **H2 / H4-measured / H3b discharged at byzantion/1.4 (2026-07-04):** the four-seat
  > Unix fleet run is recorded (`results/M1.4.jsonl`) — convergence, per-pair-class direct
  > ratios (LAN/cloud gated ≥ 0.95; CGNAT recorded as findings), live relay fallback +
  > recovery under a forced dual-stack UDP cut, dual-pcap zero-n0 + fsn1-only relay
  > attribution, and the relay operator's metadata view archived (0012 §2's conceded
  > envelope, measured). H6 (iOS Secure-Enclave root) remains — M1.5. Close text in the
  > byzantion/phase-1 PRD M1.4 section.
  > ✅ **H6 discharged at byzantion/1.5 (2026-07-04) — the deferred set is
  > complete:** an iOS Secure-Enclave P-256 root (Proxenos Root, `ios/`)
  > minted a format-identical `se`-provenance chain and a minimal fleet
  > admitted it under `Production` policy through the standing fsn1 relay —
  > the first Production-policy live evidence; a `dev_software` control chain
  > was refused under the same policy in the same run
  > (`results/M1.5.jsonl`). byzantion/phase-1 CLOSES at `0.13.0`; close text
  > in the PRD M1.5 section.
  > **H7 as built (2026-12-15), informational as before:** from iroh 1.7.0 the
  > mesh's QUIC and the relay's TLS offer the post-quantum hybrid X25519MLKEM768
  > first (iroh's default `tls-ring-ml-kem`: ring, with RustCrypto's ml-kem
  > through noq-proto) and keep X25519 for an older peer. Pinned by
  > `mesh_handshake_negotiates_post_quantum_hybrid` and
  > `the_relay_tls_agrees_on_the_post_quantum_hybrid`; the interop matrix checks
  > the group agreed in each of its 16 cells.
- **If a no-go had emerged** (e.g. `after_handshake` could not reject before app data), this
  ADR would be withdrawn, 0011/0012 would stand, and the `MeshTransport` seam would host a
  WireGuard/Noise implementation instead. H1 removed that branch.
