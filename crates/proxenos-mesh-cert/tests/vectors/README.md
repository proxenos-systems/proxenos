# Golden vectors (byzantion/1.5)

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
