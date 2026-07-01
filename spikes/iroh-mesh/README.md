# iroh-mesh-spike

A **quarantined** evaluation of [iroh](https://crates.io/crates/iroh) 1.0 as the transport
substrate beneath Proxenos's future mesh — the **front-end of the mesh phase, not disposable
work**. The verdict is GO, so on acceptance the durable artifacts (the trust model, the
`mesh_ip`-free cert format, the `MeshTransport` seam, ADR 0015, and the recorded evidence)
graduate into `crates/`; only the probe *harness* is a disposable evaluation vehicle. Building
the production mesh is out of scope for this evaluation. Full plan + decision architecture:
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
| `mesh-root` | the phone-root stand-in (P-256 CA); mints DeviceCerts, signs revocation lists |
| `coord-cache` | the untrusted signed-state cache (holds no key; H9 drives it in-process) |
| `relay-deploy` | emits the zero-n0 endpoint config (H3a) |

Library modules: `wire` (vendored proxd codec + `FramedConn`), `cert` (the `mesh_ip`-free
P-256 DeviceCert + revocation + `AuthorizedSet`), `admission` (the `after_handshake` gate),
`transport` (the `MeshTransport` seam + `IrohTransport`), `coord`, `metrics`, `results`.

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
