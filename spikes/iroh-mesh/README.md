# iroh-mesh-spike

A **quarantined** evaluation of [iroh](https://crates.io/crates/iroh) 1.0 as the transport
substrate beneath Proxenos's future mesh — the **front-end of the mesh phase, not disposable
work**. The verdict was GO, and the graduation happened: **ADR 0015 is Accepted
(2026-07-01)** and the durable artifacts live in `crates/` — the `MeshTransport` seam + H1
admission gate in `crates/proxenos-ipc` (OFF-by-default `mesh` feature), the `mesh_ip`-free
DeviceCert in `crates/proxenos-mesh-cert`. This tree remains in place as the recorded
evidence vehicle; only the probe *harness* was ever disposable. Building the production mesh
was out of scope for the evaluation. Full plan + decision architecture:
[`docs/spikes/iroh-mesh-transport.md`](../../docs/spikes/iroh-mesh-transport.md); the
transport decision it feeds: [ADR 0015](../../docs/decisions/0015-mesh-transport-iroh.md).

## Quarantine

This is its **own workspace root** (empty `[workspace]` in `Cargo.toml`, `publish = false`),
mirroring `crates/proxenos-sandbox/tests/fixtures/seccomp-probe`. It is **not** a member of
the root workspace, so:

- the main acceptance gate (`cargo build/clippy/test --workspace`) and root `cargo deny`
  never touch it — **iroh stays out of the root dependency graph** until the spike graduates;
- the CI `license` sweep (`find crates app/src-tauri`) never sees it;
- it has its own `Cargo.lock`.

Build/run it explicitly with `--manifest-path spikes/iroh-mesh/Cargo.toml` (or `cd` in first).

## What's here

| Piece | Role |
|---|---|
| `proxd-mesh-probe <h1\|h5\|h9\|h8\|h4\|h3a\|h3b>` | the scenario runner + evidence generator (writes `results/<H>.jsonl`) |
| `proxd-mesh-probe <m11-serve\|m11-dial\|m11-load>` | the byzantion/1.1 entry-gate scenarios (below) |
| `mesh-root provision` | the phone-root stand-in (P-256 CA); emits the M1.1 artifacts dir — device secrets + BOTH membership snapshots, root key never persisted |
| `coord-cache` | the untrusted signed-state cache (holds no key; H9 drives it in-process) |
| `relay-server` | the self-hosted, access-controlled relay (embeds `iroh-relay` as a library; byzantion/1.1) |

Library modules: `wire` (vendored proxd codec + `FramedConn`), `cert` (the `mesh_ip`-free
P-256 DeviceCert + revocation + `AuthorizedSet`), `admission` (the `after_handshake` gate),
`transport` (the `MeshTransport` seam + `IrohTransport`), `coord`, `metrics`, `results` —
these are the pre-graduation copies the closed H* scenarios still run on. The byzantion/1.1
modules (`m11`, `relay_access`, `snapshot`) instead drive the **graduated** crates
(`proxenos-ipc --features mesh`, `proxenos-mesh-cert`) via path-dep, so the M1.1 evidence
discharges the gate for the code that ships.

## Run it

```sh
M=spikes/iroh-mesh/Cargo.toml
for s in h1 h5 h9 h8 h4 h3a h3b; do cargo run --manifest-path "$M" --bin proxd-mesh-probe "$s"; done
```

Each run appends a machine-checkable record to `results/<H>.jsonl` (`pass` computed at
runtime from observed values; deferred criteria never mask as pass). `results/summary.json`
is the rolled-up latest-per-hypothesis verdict.

## Recorded verdicts (iroh 1.0.1, dev-mac)

| H | Verdict | What it proves |
|---|---|---|
| **H1** | PASS* | one-way door: unauthorized/foreign-root peer rejected at `after_handshake`, **zero app bytes**; authorized round-trips |
| **H5** | PASS | proxd's vendored codec + **real `ClientFrame`/`ServerFrame`** ride an iroh bi-stream; 16 MiB `FrameTooLarge` holds |
| **H9** | PASS | provision→admit, revoke→refuse + teardown, tamper-detect, monotonic-seq via the untrusted cache |
| **H8** | PASS* | graceful close is fast + informative; **abrupt loss is not** (iroh does no liveness — proxd owns presence) |
| **H4** | PASS* | metadata/observability plumbing present; measured values fleet-gated |
| **H3a** | PASS* | zero-n0 connectivity by construction (Minimal preset, `RelayMode::Disabled`, direct) |
| **H3b** | PASS* | n0 relay/discovery wiring binds; NAT-fallback numbers fleet-gated |

`*` = PARTIAL (every *evaluated* criterion passes; the only non-green entries are deferred
hardware/graduation criteria). **Recommendation: GO** (go-with-mitigations on H4 discovery
metadata). Deferred to later milestones: H2 + H4-measured + H3b-NAT (fleet), H6 (iOS Secure
Enclave), H3c (self-hosted relay cost model — graduation). See the plan doc's "Graduation
path" for what lifts into `crates/` on acceptance.

## byzantion/1.1 — the mesh-phase ENTRY gate (M1.1)

The Custom-relay round-trip the spike never demonstrated (H3a ran
`RelayMode::Disabled`). Evidence: `results/M1.1.jsonl`; PRD:
`docs/prds/byzantion/phase-1-mesh-transport.md` M1.1.

**`relay-server`** embeds `iroh-relay` (the `server` feature) as a library because the
stock binary's access modes are all connect-time-only: admission is the phone-rooted
`AuthorizedSet` (`relay_access::MeshAccessControl`, `on_connect`), and a snapshot swap
containing a revocation **proactively disconnects** the revoked endpoint's live relay
connections (`Clients::disconnect`) — the relay-side complement of H9's daemon teardown
that ADR 0015 requires. It refuses to start without a root pubkey + snapshot; there is no
allow-all path. Relay events (allow/deny/disconnect) append to JSONL as the relay-side
half of the evidence.

### Stage A — LAN de-risk (single machine)

```sh
cd spikes/iroh-mesh && cargo build
D=/tmp/m11-lan
./target/debug/mesh-root provision --out $D --device a --device b --device d --stranger c --revoke d
cp $D/snapshot-1.bin $D/live-snapshot.bin
# relay-config.toml: http_bind=127.0.0.1:3340, root_pub/snapshot/events under $D (see scripts/relay-config.toml.tmpl, [tls] omitted)
./target/debug/relay-server --config $D/relay-config.toml &
./target/debug/proxd-mesh-probe m11-dial --dir $D --relay-url http://127.0.0.1:3340 \
  --force path-selector --serve-inline true \
  --swap-cmd "cp $D/snapshot-2.bin $D/live-snapshot.bin" \
  --events-cmd "cat $D/relay-events.jsonl" \
  --relay-stop-cmd "pkill -f 'relay-server --config $D'"
```

`--force path-selector` pins app data to the relay via a relay-only `PathSelector`
(iroh's `unstable-custom-transports` feature — enabled in this spike only, never the
workspace). Stage A de-risks; it does **not** discharge the gate.

### Stage B — the discharging run (relay box + peer box, real internet)

Only this run discharges the entry gate (real internet + a physical direct-path block +
a zero-n0 pcap). Two small x86_64 Hetzner boxes; the relay needs a name for ACME.

**Binaries are cross-built, not built on the boxes.** The boxes carry no toolchain — the
standing-infra relay stays lean. Build `relay-server` and `proxd-mesh-probe` once for
Linux x86_64 and `scp` them in. Portable options (either works; verify the crypto backend
stays on `ring` — a transitive `aws-lc-rs` complicates a musl static build):

```sh
# from the Apple-Silicon Mac (zig as the cross-linker; pins a glibc floor):
cargo zigbuild --target x86_64-unknown-linux-gnu.2.31 --bin relay-server --bin proxd-mesh-probe
# or fully static, runs on any Linux incl. Alpine:
cross build --target x86_64-unknown-linux-musl --bin relay-server --bin proxd-mesh-probe
```

A name with no domain: `<relay-ip>.sslip.io` resolves to the IP and Let's Encrypt issues
for it (TLS-ALPN-01) — zero DNS setup, and the pcap stays n0-free.

1. **Relay box**: create with `scripts/hetzner-cloud-init.sh` as cloud-init user data
   (firewall 22/80/443 only; a `proxenos-relay` systemd unit; no build toolchain).
   `scp` the cross-built `relay-server` to `/home/proxenos/bin/`, a `relay-config.toml`
   filled from `scripts/relay-config.toml.tmpl` (`[tls]` → `<relay-ip>.sslip.io` + email),
   and the `mesh-root provision` artifacts (`root-pub.sec1`, `snapshot.bin`) to
   `/etc/proxenos-relay/`; `systemctl start proxenos-relay`.
2. **Peer box** (`b`, the echo server): `scripts/peer-box-setup.sh setup`, `scp` the
   cross-built `proxd-mesh-probe` in, then `block-udp` (drops all UDP except DNS → direct
   QUIC impossible, relay-forced by physics). Run `proxd-mesh-probe m11-serve --device b
   --relay-url https://<relay-ip>.sslip.io --force udp-firewall`.
3. **Mac** (`a`/`c`/`d`, behind home NAT), capturing: run `tcpdump` to a text file over
   the whole run, then `proxd-mesh-probe m11-dial … --force udp-firewall --pcap-text
   <dump> --events-cmd "ssh relaybox cat …/events.jsonl" --swap-cmd "ssh relaybox cp
   …/snapshot-2.bin …/snapshot.bin"`. The `--force udp-firewall` run + a clean pcap
   discharges the gate and the spike's deferred `H3a` criterion.
4. **H3c cost model**: `scripts/relay-sample.sh` on the box during a `proxd-mesh-probe
   m11-load … --relay-sample <csv>` run → relay CPU/RSS/egress under synthetic load.

The relay box stays up afterwards as standing infrastructure for byzantion/1.3–1.4.
