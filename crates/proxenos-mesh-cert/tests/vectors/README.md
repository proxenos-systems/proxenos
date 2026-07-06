# Golden vectors (byzantion/1.5; the envelope family byzantion/3.1)

The repo's first committed cross-language conformance contract: fixed-key,
`se`-stamped artifacts assembled via the external-signer mint API and signed
RFC 6979 deterministic, so every byte below is a pure function of the in-code
inputs in `../format_freeze_table.rs` (`VECTOR_SIGNING_SCALAR` + the
`vector_fields` constants).

| File | Contents |
|---|---|
| `root-pub.sec1` | The vector signer's public key — 65-byte uncompressed SEC1 (byte-identical to CryptoKit's `x963Representation`) |
| `cert-payload.bin` | The exact signed message for cert A (`external_cert_payload_bytes` output) |
| `cert-sig.bin` | The 64-byte `r||s` P-256 signature over `cert-payload.bin` |
| `cert.bin` | The full encoded `DeviceCert` for cert A |
| `snapshot-1.bin` | The full encoded epoch-1 `SignedSnapshot` (certs A + B, no revocation) |
| `snapshot-2.bin` | The full encoded epoch-2 `SignedSnapshot` (byzantion/2.3) — the ceremony re-mint shape: cert A retained, cert B omitted |
| `capability-pub.bin` | byzantion/3.1 — the fixture capability key's 32-byte Ed25519 public half (`VECTOR_CAPABILITY_SEED`, the seed in code) |
| `envelope-payload.bin` | byzantion/3.1 — the canonical `CapabilityEnvelopePayload` bytes (the signature covers `ENVELOPE_DOMAIN_LABEL \|\| payload` — the domain label is NOT in this file) |
| `envelope-sig.bin` | byzantion/3.1 — the 64-byte Ed25519 (RFC 8032, deterministic) signature over the domain-separated message |
| `envelope.bin` | byzantion/3.1 — the full encoded `CapabilityEnvelope`; `envelope_golden_vectors_pin_the_frozen_encoding` also verifies it end-to-end against a deterministic in-memory member set (the issuer cert carrying the fixture capability key — the committed cert vectors above are deliberately untouched: their dummy capability slot is part of THEIR frozen bytes) |
| `swift-root-pub.sec1` | Layer 2 — the SWIFT-produced fixture's software P-256 public key (CryptoKit `x963Representation`) |
| `swift-cert-payload.bin` | Layer 2 — payload bytes built on-simulator THROUGH the mesh-cert-ffi shim (`SwiftFixture` inputs in the ios test suite) |
| `swift-cert-sig.bin` | Layer 2 — CryptoKit's 64-byte `r||s` signature over the payload (randomized k — checked by VERIFY, never byte-compared) |
| `swift-snapshot-2.bin` | Layer 2 (byzantion/2.3) — the epoch-2 `SignedSnapshot` built on-simulator through the shim from the fixture cert; the payload is rebuilt Rust-side from the committed cert bytes and byte-compared, the artifact `Production`-verified at epoch 2 |

`golden_vectors_pin_the_frozen_encoding` (default gate) byte-compares a fresh
rebuild against these files and verifies/admits the committed artifacts under
`VerifierPolicy::Production` — pinning the frozen byzantion/1.2 encoding,
including against future prost upgrades. The Swift suite (operator-run)
consumes the same files: it verifies `cert-sig.bin` over `cert-payload.bin`
via CryptoKit against `root-pub.sec1`.

**The committed bytes are the contract.** Regenerate only on a deliberate
vector change:

```
cargo test -p proxenos-mesh-cert --test format_freeze_table \
  regenerate_golden_vectors -- --ignored
```

The signing scalar is test-only and deliberately public.

The `swift-*` files are produced by the operator-run Swift suite
(`produceSwiftFixture` in `ios/ProxenosRoot/ProxenosRootTests`, pointed at
this directory via `PROXENOS_FIXTURE_OUT_DIR` — one invocation writes all
four consistently) and gate-checked Rust-side by
`swift_fixture_is_byte_identical_and_production_valid` — payloads
byte-compared against Rust rebuilds, signatures verified under `Production`
(the epoch-2 snapshot payload is rebuilt from the committed cert bytes, so
the compare stays a pure function of committed files).
