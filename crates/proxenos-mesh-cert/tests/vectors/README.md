# Golden vectors (byzantion/1.5; envelope family byzantion/3.1; v2 family byzantion/5.1; voucher family byzantion/10.1)

The repo's first committed cross-language conformance contract: fixed-key,
`se`-stamped artifacts assembled via the external-signer mint API and signed
RFC 6979 deterministic, so every live byte below is a pure function of the
in-code inputs in `../format_freeze_table.rs` (`VECTOR_SIGNING_SCALAR` + the
`vector_fields` constants).

**Two families live here** (byzantion/5.1, ADR 0019): the **v2 vectors** are
the live encoding contract (byte-compared + `Production`-admitted in the
default gate), and the retained **v1 files are executable REFUSAL fixtures** —
strict v2-only verifiers must refuse each of them naming the version
(`v1_vectors_are_executable_refusal_fixtures`). The v1 bytes are frozen
history: `regenerate_golden_vectors` never rewrites them.

## The v2 family (live pins)

| File | Contents |
|---|---|
| `root-pub.sec1` | The vector signer's public key — 65-byte uncompressed SEC1 (byte-identical to CryptoKit's `x963Representation`; unchanged across the v1→v2 bump) |
| `cert-v2-payload.bin` | The bare signed-over payload for cert A (the signature covers `CERT_DOMAIN_LABEL \|\| payload` — the label is NOT in this file) |
| `cert-v2-sig.bin` | The 64-byte `r\|\|s` P-256 signature over the labeled message |
| `cert-v2.bin` | The full encoded v2 `DeviceCert` for cert A |
| `snapshot-v2-1.bin` | The epoch-1 v2 `SignedSnapshot` (certs A + B, no revocation, ONE fsn1-shaped relay entry — the first-v2-ceremony shape) |
| `snapshot-v2-2.bin` | The epoch-2 v2 re-mint shape: cert A retained, cert B omitted, the ceiling carried |
| `snapshot-v2-empty-relays.bin` | The signed LAN-only shape: certs A + B, `relays = []` |
| `swift-v2-root-pub.sec1` | byzantion/5.2, layer 2 — the SWIFT-produced v2 fixture's software P-256 public key (CryptoKit `x963Representation`) |
| `swift-v2-cert-signing-bytes.bin` / `swift-v2-cert-sig.bin` | byzantion/5.2, layer 2 — SIGNING BYTES (`CERT_DOMAIN_LABEL \|\| payload`, verbatim as the new shim returned them) + the CryptoKit signature, built on-simulator; the Rust arm strips the label for the payload compare, checks the signature by VERIFY |
| `swift-v2-cert-cap-signing-bytes.bin` / `swift-v2-cert-cap-sig.bin` | byzantion/5.2, layer 2 — the capability-slot-bearing v2 fixture |
| `swift-v2-snapshot-2.bin` | byzantion/5.2, layer 2 — the epoch-2 RELAY-BEARING v2 snapshot built through the new shim (the relay columns crossing the real slice on-simulator); rebuilt Rust-side from the committed cert bytes + the fsn1-shaped entry, byte-compared, `Production`-admitted with the ceiling intact |
| `capability-pub.bin` | byzantion/3.1 — the fixture capability key's 32-byte Ed25519 public half (`VECTOR_CAPABILITY_SEED`, the seed in code) |
| `envelope-payload.bin` | byzantion/3.1 — the canonical `CapabilityEnvelopePayload` bytes (the envelope format is UNTOUCHED at v2: `ENVELOPE_FORMAT_VERSION` stays 1) |
| `envelope-sig.bin` | byzantion/3.1 — the 64-byte Ed25519 (RFC 8032, deterministic) signature over the domain-separated message |
| `envelope.bin` | byzantion/3.1 — the full encoded `CapabilityEnvelope`; `envelope_golden_vectors_pin_the_frozen_encoding` also verifies it end-to-end against a deterministic in-memory member set |

## The voucher family (byzantion/10.1, ADR 0028 — live pins)

The relay-entitlement voucher: the fourth `LABEL || payload` root-signed family
(P-256/RFC 6979 deterministic, its own `proxenos-relay-voucher-v1\0` label). Its
ISSUER is the shared `VECTOR_SIGNING_SCALAR` (the same signer as every other
vector); its SUBJECT is a DISTINCT fixed mesh root (`VECTOR_VOUCHER_ROOT_SCALAR`)
— the inverted trust direction (the signer is NOT the key the artifact names).

| File | Contents |
|---|---|
| `voucher-issuer-pub.sec1` | The Proxenos issuer's 65-byte uncompressed SEC1 public key — what a relay PINS to verify vouchers (not the entitled mesh root, which is payload data) |
| `voucher-payload.bin` | The bare signed-over `RelayVoucherPayload` (the signature covers `VOUCHER_DOMAIN_LABEL \|\| payload` — the label is NOT in this file) |
| `voucher-sig.bin` | The 64-byte `r\|\|s` P-256 issuer signature over the labeled message |
| `voucher.bin` | The full encoded `RelayVoucher` (161 bytes → a ~215-char base64url token) |

`voucher_golden_vectors_pin_the_encoding` (default gate) byte-compares a fresh
rebuild against these files and verifies the committed voucher against the
committed issuer under the fixed clock.

## The v1 family (refusal fixtures — frozen, never regenerated)

| File | Origin |
|---|---|
| `cert-payload.bin` / `cert-sig.bin` / `cert.bin` | byzantion/1.5 — the v1 cert A (unlabeled signature, `format_version = 1`) |
| `snapshot-1.bin` / `snapshot-2.bin` | byzantion/1.5 + 2.3 — the v1 epoch-1/2 pair (their era's install-iff-greater rollback fixtures) |
| `snapshot-4.bin` | byzantion/3.3 — the v1 epoch-4 re-key shape |
| `swift-root-pub.sec1` | Layer 2 — the SWIFT-produced fixture's software P-256 public key |
| `swift-cert-payload.bin` / `swift-cert-sig.bin` | Layer 2 — built on-simulator through the OLD (v1) mesh-cert-ffi shim |
| `swift-cert-cap-payload.bin` / `swift-cert-cap-sig.bin` | Layer 2 (byzantion/3.3) — the capability-slot-bearing v1 fixture |
| `swift-snapshot-2.bin` | Layer 2 (byzantion/2.3) — the v1 epoch-2 snapshot built through the old shim |

The Swift BYTE-COMPARE arms returned at **byzantion/5.2** over the
`swift-v2-*` fixtures (regenerated through the new signing-bytes shim by the
operator-run Swift suite — `produceSwiftFixture`, `PROXENOS_FIXTURE_OUT_DIR`
pointed at this directory; one invocation writes all six consistently). The
v1 `swift-*` files stay refusal-fixture-only.

`golden_vectors_pin_the_v2_encoding` (default gate) byte-compares a fresh
rebuild against the v2 files and verifies/admits the committed artifacts under
`VerifierPolicy::Production` — pinning the v2 encoding, including against
future prost upgrades. The Swift suite (operator-run) consumes the v2 files:
it verifies `cert-v2-sig.bin` over `CERT_DOMAIN_LABEL || cert-v2-payload.bin`
via CryptoKit against `root-pub.sec1`.

**The committed bytes are the contract.** Regenerate only on a deliberate
vector change (writes ONLY the v2 + envelope + voucher families):

```
cargo test -p proxenos-mesh-cert --test format_freeze_table \
  regenerate_golden_vectors -- --ignored
```

The signing scalar is test-only and deliberately public.
