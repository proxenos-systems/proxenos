# proxenos-mesh-cert-ffi

The byzantion/1.5 C-ABI shim over `proxenos-mesh-cert`'s external-signer
mint API — **marshaling only**. Every stamp, guard, and verification lives
in the gate-covered crate (`crates/proxenos-mesh-cert`); the platform layer
(the Proxenos Root iOS app now, the Android app later) contributes exactly a
P-256 signature from its secure element. The platform drives the sequence:
build payload bytes → sign natively → assemble.

Key facts:

- **Own Cargo workspace** (the spike-quarantine pattern): the mechanical
  pointer/len `unsafe` here stays OUT of the main workspace's
  allowed-`unsafe` set, and the main acceptance gate (`scripts/gate.sh`) never
  builds this crate; CI's `ios` lane does. It path-deps on
  `crates/proxenos-mesh-cert`, so the trust logic is always the production
  crate — never a reimplementation.
- **Custody is closed structurally at the ABI**: one entry point per custody
  class (`pxm_external_cert_payload_bytes_se`), never a numeric custody
  parameter. StrongBox (Android) and any future TPM-/server-enclave-class
  custody are NEW entry points over NEW crate enum variants (ADR 0016's
  append-only token growth).
- ~6 pure bytes-in/bytes-out functions behind the hand-authored header
  (`include/proxenos_mesh_cert_ffi.h` — the ABI contract, kept in lockstep
  with `src/lib.rs`); no callbacks, no state. Out-buffers are shim-owned and
  released via `pxm_buf_free`.
- Encoded certs/snapshots cross the boundary as prost bytes — the same
  encoding the crate commits to; the shim adds no encoding of its own (the
  byte-parity test proves the ABI output is identical to a direct crate
  call).
- Recorded trigger to adopt UniFFI instead: the Android app starts, or this
  surface outgrows the provisioning primitives.

## Build & test (its own gate — never `gate.sh`; CI's `ios` lane runs these)

```
cd ios/mesh-cert-ffi
cargo fmt --check && cargo clippy --locked --all-targets -- -D warnings && cargo test --locked
./build-ios.sh    # → target/ProxenosMeshCertFFI.xcframework (device + sim)
```

The XCFramework embeds the header and `module.modulemap`, so the app target
links it and Swift does `import ProxenosMeshCertFFI` — no bridging header.
