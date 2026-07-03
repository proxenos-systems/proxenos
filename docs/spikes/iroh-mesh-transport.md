# Spike: iroh as the Proxenos mesh transport substrate

**Status:** runnable-now slice BUILT + evidence recorded (iroh 1.0.1, dev-mac, 2026-07-01).
H1/H5/H9/H8/H4/H3a/H3b run in `spikes/iroh-mesh/`; every evaluated criterion passes (H5 & H9
full PASS, the rest PARTIAL from deferred hardware/graduation criteria only). **Recommendation:
GO (go-with-mitigations on H4 discovery-metadata).** **GRADUATED 2026-07-01:** ADR 0015
**Accepted**; the `MeshTransport` seam + H1 admission gate live in `crates/proxenos-ipc`
(OFF-by-default `mesh` feature), the DeviceCert in `crates/proxenos-mesh-cert` (+ the
ratification-review format additions: type-tagged transport-key slot, `not_before`,
device-scoped revocation); iroh is in the root workspace, deny.toml re-vetted
(`[graph].targets`). Deferred: H2/H4-measured/H3b-NAT (fleet), H6 (iOS Secure Enclave).
**The entry gate is DISCHARGED (2026-07-03, byzantion/1.1 Stage B):** the Custom-relay
round-trip ran across the real internet through the self-hosted, access-controlled
relay at `relay.proxenos.systems` (since renamed `fsn1.relay.proxenos.systems`;
Hetzner fsn1; echo peer in hel1 behind a dual-stack
UDP block; dialer on US home NAT) — `results/M1.1.jsonl` latest entry is **PASS 18/18,
zero deferrals**. That run also discharged **H3a**'s deferred pcap criterion (zero n0
contact over the full run, name-based scan) and recorded **H3c** (relay cost model:
32-stream DC-driven load → 10.6 MB/s aggregate echo payload, relay max 44% CPU /
19.6 MB RSS / 1.13 GB egress; the per-client-pair websocket is the serialization
point — see `results/H3c.jsonl`).
**Scope class:** serialized trunk (mesh one-way door). Front-end of the real iroh mesh phase.

## Context

The mesh transport is unbuilt in code (the only hint is `crates/proxenos-ipc/src/connection.rs:43`:
*"hypothetical TLS or QUIC later"*). This is the cheap moment to decide the substrate
before any cert format or coordinator code is committed. The candidate is **iroh** (Rust
QUIC, dial-by-Ed25519-key, hole-punch + relay fallback, stable 1.0), which would absorb the
connectivity plane as a maintained dependency while Proxenos keeps 100% of its differentiator
(the phone-rooted P-256 trust root + zero-knowledge coordinator) in its own code.

This spike is **evidence-gathering only** and produces a go / go-with-mitigations / no-go
recommendation, backed by recorded measurements against falsifiable criteria. Building the
production mesh is **out of scope**.

**This branch is the likely front-end of the real iroh mesh phase** — the evaluation is the
starting point, and on an H1 pass its durable artifacts (the `MeshTransport` trait shape, the
`mesh_ip`-free DeviceCert format, ADR 0015, the recorded evidence) graduate into `crates/`
rather than being discarded. That is precisely why changing the cert table format now is
comfortable: we are seeding the format the phase will freeze, not editing a doc for a dead-end.
The throwaway-first structure (a quarantined `spikes/` workspace, iroh kept out of the main
gate until H1 says go) is still the correct *first* step; graduation is a deliberate, H1-gated
merge — see "Graduation path" below.

### What the codebase exploration settled
- **H5 is nearly free.** The frame model is already transport-agnostic: every transport
  funnels through `proxenos_ipc::Connection`, which holds `Box<dyn AsyncReadWriteUnpin>`
  (`connection.rs:44-51`) and does length-delimited prost via `from_parts`/`send`/`recv`
  (`connection.rs:199-237`, 4-byte BE prefix, 16 MiB `MAX_FRAME_BYTES`, `FrameTooLarge` on
  overflow). An iroh bi-stream (`recv`+`send` half-streams joined by `tokio::io::join`)
  satisfies that bound as-is.
- **H1 is the one-way door.** iroh's QUIC/TLS-1.3 data plane *displaces* the WireGuard/X25519/
  DERP data plane that ADR 0011 (consequence) and ADR 0012 (§1, §5) pre-assume — but
  ADR 0005 / Amendment 03 explicitly **deferred** the transport decision, so this is
  "resolve a deferred choice + propagate wording," not "overturn a settled one."
- **The quarantine precedent** is `crates/proxenos-sandbox/tests/fixtures/seccomp-probe/Cargo.toml`
  (empty `[workspace]` table + `publish = false`, standalone, never built by `--workspace`).

## Locked decisions (owner-ratified)

1. **`mesh_ip` is dropped, not reserved-inert.** Nothing is persisted (no cert, no table,
   no mesh; v1.0.0 ships no device cert), so both directions are equally reversible, and
   `mesh_ip` is a WireGuard-overlay-routing vestige that iroh (address = EndpointId)
   structurally lacks. Reserving it inert would bake a WireGuard assumption into an
   iroh-committed cert format. The spike's cert binds the **EndpointId** directly; the
   addressing invariant re-homes onto `DeviceCert-signs-EndpointId`. `role` / `chain_depth` /
   `allowed_routes` are **retained**; the P-256 / Nebula-field-model / `format_version` /
   no-agility cert basis is **unchanged**.
2. **Build scope = full runnable-now slice in one pass** (H1 built first as the gate, then
   the rest), reported together. Accepted tradeoff: an H1 failure leaves some H9/H8 work
   partial, but the `MeshTransport` seam + H5 are reusable regardless.
3. **Hetzner deferred.** H3 splits into H3a (local relay, runnable now) + H3b (n0 public
   relays, runnable now) + H3c (cloud-box cost/latency model → **graduation gate**, not a
   v1.0 blocker since the mesh is v2.0).

## The three-layer reconciliation (what iroh actually touches)

Only two of five layers move; both sit behind the `MeshTransport` trait seam (reversible):

| Layer | Settled (0011/0012) | Under iroh-go | Moves? |
|---|---|---|---|
| A. Trust root + cert format | P-256 enclave root, Nebula field model, `format_version`, no agility | identical | **No — one-way door** |
| B. Transport identity key | X25519 WireGuard key | iroh Ed25519 node key / EndpointId | Yes (rotatable-attribute swap) |
| C. Data-plane encryption | WireGuard | QUIC/TLS 1.3 | Yes (mechanism name; E2E property survives) |
| D. Relay | DERP-style, opaque UDP | iroh-relay (a DERP descendant) | **No — phrase stays literally true** |
| E. Addressing | `mesh_ip` overlay IP, phone-signed | dial-by-EndpointId | Field removed; invariant re-homes |

**Three keys, kept distinct** (do NOT unify): P-256 = enclave cert/root signer (unchanged;
iroh does not reopen 0011's Ed25519-root rejection — that was about the *enclave* key);
Ed25519 = iroh transport identity (new, attested by the cert); Ed25519 = `future/0022`
capability-envelope signer (distinct cert slot). Unifying the iroh node key with the
`future/0022` key would silently escalate the phone's accepted software-key downgrade from
"impersonate an endpoint" to "forge capability grants" — forbidden.

## ADR deliverable

Draft **`docs/decisions/0015-mesh-transport-iroh.md`** — "Mesh transport: iroh /
dial-by-EndpointId". Supersedes the WireGuard+`mesh_ip` parts of 0011/0012 + the invariants
"Mesh coordinator & device identity" block. **Status: Proposed → Accepted on an H1 pass,
withdrawn on no-go.** It records: the iroh transport decision; EndpointId as the addressing
anchor (`mesh_ip` removed); the WireGuard→QUIC wording amendments to 0011 consequence /
0012 §1 & §5 / invariants L1594-1595; the type-tagged transport-key-slot concept as the
format-level reversibility hedge; and the three-distinct-keys rule. It does **not** get
committed to Accepted until H1 evidence lands.

## Harness structure — `spikes/iroh-mesh/`

A separate workspace root (empty `[workspace]` table + `publish = false`, mirroring
`seccomp-probe`), outside the root `members` glob and the CI `license` sweep, with its own
`Cargo.lock` invisible to root `cargo deny`. **One crate, four `[[bin]]` targets, one shared
`lib`** (throwaway — no reason to multiply lock/deny surfaces):

```
spikes/iroh-mesh/
  Cargo.toml            # empty [workspace]; publish=false; 4 bins + lib
  README.md             # what/why/how-to-run + quarantine rationale
  src/
    lib.rs
    wire.rs             # VENDORED VERBATIM: build_codec() + FramedConn::{from_stream,send,recv}
                        #   from crates/proxenos-ipc/src/{codec,connection}.rs @ <git-sha>
                        #   + real ClientFrame/ServerFrame via a proxenos-proto path-dep
    cert.rs             # DeviceCert (Nebula field model, NO mesh_ip); P-256 RFC-6979 sign/verify; RevocationList{seq,ids,sig}
    transport.rs        # MeshTransport / MeshConn / MeshStream traits + IrohTransport impl
    admission.rs        # AuthorizedSet + EndpointHooks::after_handshake pre-auth reject
    metrics.rs          # direct-vs-relay, RTT, first-byte-vs-direct-upgrade, path-change
    results.rs          # Results/Criterion harness + append-only JSONL writer
    bin/{proxd_mesh_probe,mesh_root,coord_cache,relay_deploy}.rs
  scripts/{hetzner-cloud-init.sh, relay-config.toml.tmpl}   # authored now, run at graduation
  results/              # H*.jsonl land here
```

Deps (as-built manifest): `iroh = "1"`, `tokio` (full), `tokio-util` (codec), `prost`,
`bytes`, `futures-util`, `p256`, `rand_core`, `serde`/`serde_json`, `async-trait`,
`anyhow` (this list originally over-stated `ed25519-dalek`/`sha2`/`zeroize` — never
actual spike deps). All on the `deny.toml` allow-list. **Because this branch
likely seeds the real phase, path-dep `proxenos-proto` by default** (it is prost-only, so the
cross-workspace path-dep resolves cleanly and pulls no platform tree) and make H5 round-trip
the **real** `ClientFrame`/`ServerFrame` — stronger evidence *and* a smaller graduation step.
The codec is still vendored verbatim into `wire.rs` (it is ~6 lines; trivial to lift back).
**Note for the human:** optionally add `spikes/*` to the root `Cargo.toml` `[workspace]
exclude` (belt-and-suspenders; the empty `[workspace]` already quarantines).

### The `MeshTransport` seam (built in the spike, recorded as a design note for production)

```rust
pub type MeshId = [u8; 32];                       // = the Ed25519 EndpointId

#[async_trait::async_trait]
pub trait MeshTransport: Send + Sync {
    fn local_id(&self) -> MeshId;
    async fn dial(&self, peer: MeshId, alpn: &[u8]) -> Result<Box<dyn MeshConn>, MeshError>;
    async fn accept(&self, alpn: &[u8]) -> Result<Box<dyn MeshConn>, MeshError>;
}
#[async_trait::async_trait]
pub trait MeshConn: Send {
    fn peer_id(&self) -> MeshId;                  // TLS-verified peer key
    fn path(&self) -> PathInfo;                   // direct vs relay, RTT — H4/H8
    async fn open_stream(&self)   -> Result<Box<dyn MeshStream>, MeshError>;  // open_bi
    async fn accept_stream(&self) -> Result<Box<dyn MeshStream>, MeshError>;  // accept_bi
    async fn close(&self, reason: CloseReason);
}
pub trait MeshStream: AsyncRead + AsyncWrite + Unpin + Send {}
impl<T: AsyncRead + AsyncWrite + Unpin + Send> MeshStream for T {}
```

`MeshStream`'s bound == the vendored `AsyncReadWriteUnpin`, so `FramedConn::from_stream`
rides ANY `MeshTransport` impl — that composition IS the reversibility proof. `IrohConn::open_stream`:
`let (send, recv) = self.conn.open_bi().await?; Ok(Box::new(tokio::io::join(recv, send)))`.
The production home (recorded, NOT built here): a new `crates/proxenos-ipc/src/transport.rs`
formalizing today's `from_*`/`bind_*` constructor menu, with `PeerInfo` gaining
`mesh_id: Option<[u8;32]>` beside `{uid,pid,cid,vm_id}`.

## Hypothesis → test mapping

| H | Test | Pass criterion | Status |
|---|---|---|---|
| **H1** *(gate)* | `mesh-root` mints P-256 DeviceCerts binding A&B EndpointIds; C bad/none. Probe enforces via `after_handshake`. B admitted; C rejected **before app data**. | `authorized_admitted`; `unauthorized_refused_preauth` w/ `reject_stage="after_handshake"`; `app_bytes_from_unauthorized == 0` | **NOW** |
| **H5** | A↔B `open_bi → tokio::io::join → FramedConn`. ping/echo, ~16 MiB bulk, **oversize >16 MiB expecting FrameTooLarge**, real ClientFrame/ServerFrame round-trip. | `echo_byte_identical`; `oversize_rejected`; `throughput_mbps` recorded; `real_proto_roundtrip` | **NOW** |
| **H9** | `coord-cache` serves phone-root-signed {authorized set, certs, revocation}, holds no key. provision→admit; revoke→refuse + existing-conn teardown; tamper-a-byte detected. | `admit_after_provision`; `refuse_after_revoke`; `existing_conn_closed_on_revoke`; `tamper_detected`; `revocation_seq_monotonic` | **NOW** |
| **H8** *(mechanics)* | Local peers: clean close, kill-B-mid-stream, idle-timeout. Capture lifecycle events. | 3 distinct `close_cause`; kill surfaces `peer_gone` (not `idle_timeout`) within N s | **NOW** (real-net staged) |
| **H4** *(plumbing)* | Metric fields emitted every run (direct-vs-relay, first-byte-via-relay vs direct-upgrade, RTT dist, path-change, relay-metadata enumeration). | Fields present & typed | **NOW**; measured values gated |
| **H3a** | Local `iroh-relay` + `RelayMode::Custom` + mDNS/static discovery; **pcap confirms zero n0 contact**. | Relay path works with N0 defaults disabled; no n0 endpoint contacted | **NOW** (local) |
| **H3b** | Wire n0 public relays (default); relay-fallback path exercised. | Relay fallback works; wiring emits metrics | **NOW** (wiring); real-NAT numbers gated |
| **H2** | 5-node fleet: convergence, hole-punch %, direct-connection ratio across real NAT/cellular/CGNAT. | convergence; `direct_ratio ≥ target` per-pair | **GATED — fleet** |
| **H4** *(measured)* | Real metadata/latency numbers under real NAT/relay. | recorded values vs sovereignty claim | **GATED — fleet** |
| **H6** | `mesh-root` iOS variant signs the **byte-identical** DeviceCert with a real Secure-Enclave P-256 key; admits identically. | enclave-signed cert admits; bytes format-identical to H1 | **GATED — iOS SE** |
| **H3c** | `iroh-relay` on a real internet box under synthetic load; cost/latency/one-box model. | relay CPU/mem/egress; cost model | **GATED — graduation** |
| **H7** *(info)* | PQ posture: whether iroh exposes rustls config for hybrid X25519MLKEM768. | configurable? handshake cost or documented gap | **GATED — informational** |

## Evidence discipline

Every run writes append-only JSONL to `spikes/iroh-mesh/results/H<n>-<date>-<hostset>.jsonl`
+ a rolled `summary.json`. `results.rs` computes `pass = (expected == actual)` **at runtime
from observed values** — a criterion cannot be green without the run producing the value.
`verdict = PASS` iff every criterion evaluated and all pass; a **deferred** criterion is
`{pass:null, status:"deferred", gate:"<name>"}` (never masks as pass; makes verdict
`PARTIAL`). No authored-and-gated-but-unrun checks. The `deferred[]` entries in a milestone's
results file *are* the hard gates cited by the next milestone's entry criterion. CI/human
one-liner: `jq -e 'all(.criteria[]; .pass==true)'`.

## Build order + milestones

Runnable-now (this build pass, choice B — build then report together):
0. **Scaffold** — Cargo.toml, lib, **vendored** `wire.rs` (+ `proxenos-proto` path-dep),
   `results.rs`. First-hour verify: iroh 1.0 API surface (`Endpoint`,
   `EndpointHooks::after_handshake`, `Router`, `open_bi`/`accept_bi`, `RelayMode::Custom`) +
   that `RecvStream`/`SendStream` impl the tokio io traits so `tokio::io::join` bridges into
   `FramedConn`. Confirm iroh's exact default relay/discovery stack + rate limits against
   docs.rs (don't assert from memory).
1. **H1** — `cert.rs` (no `mesh_ip`), `admission.rs`, `transport.rs` + `IrohTransport`,
   `mesh-root`, `proxd-mesh-probe`. **If `after_handshake` can't reject before app data →
   iroh unsuitable; record; no further milestones.**
2. **H5** — frame round-trip (+ real-proto).
3. **H9** — `coord-cache` provisioning/revocation/tamper/teardown.
4. **H8-mechanics** + **H4-plumbing**.
5. **H3a** (local relay + pcap) + **H3b** (n0-relay wiring).
6. **relay-deploy artifact** — `relay_deploy.rs` emits the N0-defaults-disabled config;
   `scripts/hetzner-cloud-init.sh` + `relay-config.toml.tmpl` authored (reviewable now).
7. **ADR 0015 draft** (Proposed) + report all verdicts.

Hardware-gated milestones (numbered; each hard-gated by a prior deferred criterion; honest
proven-vs-deferred close text per repo convention):
- **M-fleet** — H2 + H4-measured + H3b real-NAT numbers (5-node fleet).
- **M-ios** — H6 (Secure-Enclave P-256 root); gated on H1's byte-identical cert format.
- **M-graduation** — H3c (Hetzner cost model) + H7 (PQ posture). Parked as the spike's
  graduation gate; revisit if/when the spike becomes a mesh phase.

## Graduation path (spike → phase, H1-gated)

On an H1 pass (and a go/go-with-mitigations verdict), this branch becomes the front of the
real iroh phase. The durable artifacts are designed to lift, and the transition is explicit:

- **ADR 0015** flips Proposed → Accepted; 0011/0012 + invariants get their WireGuard→QUIC /
  `mesh_ip`-removal amendments committed.
- **`MeshTransport` / `MeshConn` / `MeshStream`** move into a new
  `crates/proxenos-ipc/src/transport.rs`, formalizing today's `from_*`/`bind_*` menu;
  `from_iroh_stream(join, endpoint_id)` joins the `from_*` family; `PeerInfo` gains
  `mesh_id: Option<[u8;32]>`.
- **The `mesh_ip`-free DeviceCert** (`cert.rs`) becomes the seed of the real cert format
  (a new `proxenos-mesh-cert` crate or a `proxenos-identity` extension), binding EndpointId.
- **iroh enters the workspace at this point** — added to `[workspace.dependencies]`, the main
  gate + `cargo deny`, with its **full transitive tree re-vetted** against `deny.toml` (the
  spike's own lock was invisible to root deny; the allow-list only cleared the *named* crates).
- **The throwaway harness** (`proxd-mesh-probe`, `mesh-root`, `coord-cache` stubs) either
  retires or is demoted to fixtures; the real coordinator/relay work starts fresh from the
  evidence, not from the stubs.

Until then, nothing above is built — the spike stays quarantined and iroh stays out of the
main gate.

## Verification (end-to-end)

- `cd spikes/iroh-mesh && cargo build` — compiles outside the workspace gate (own root).
- Run each `NOW` hypothesis binary; confirm its `results/*.jsonl` shows `verdict:"PASS"`
  with every non-deferred criterion `pass:true`. H1's `app_bytes_from_unauthorized == 0`
  and `reject_stage == "after_handshake"` are the load-bearing assertions.
- H3a: run the local relay, `RelayMode::Custom`, and confirm the pcap shows **no n0 endpoint**
  contacted while two peers still connect.
- The workspace gate (`scripts/gate.sh`) must stay green and **must not** see the spike
  (proves quarantine): `cargo build --workspace` does not build `spikes/iroh-mesh/`.

## Out of scope

Production mesh; the production `MeshTransport` refactor of `proxenos-ipc` (recorded design
note only); EE multi-user org hierarchy (reserve `role`/`chain_depth`/`allowed_routes`, do
not build); delta-merge (leave a stream slot); Kubernetes gateway; code signing.
