# Golden vectors (byzantion/1.5; envelope family byzantion/3.1; v2 family byzantion/5.1; voucher family byzantion/10.1; v3 family gortyn/1.1)

The repo's first committed cross-language conformance contract: fixed-key,
`se`-stamped artifacts assembled via the external-signer mint API and signed
RFC 6979 deterministic, so every live byte below is a pure function of the
in-code inputs in `../format_freeze_table.rs` (`VECTOR_SIGNING_SCALAR` + the
`vector_fields` constants).

**Three families live here** (ADR 0019 at v2; ADR 0030 at v3): the **v3
vectors** are the live encoding contract (byte-compared +
`Production`-admitted in the default gate), and the retained **v1 AND v2
files are executable REFUSAL fixtures** — strict v3-only verifiers must
refuse each of them naming the version
(`v1_vectors_are_executable_refusal_fixtures` /
`v2_vectors_are_executable_refusal_fixtures`). The superseded bytes are
frozen history: `regenerate_golden_vectors` never rewrites them.

## The v3 family (live pins)

Member names are canonical UUIDs (the v3 grammar — `is_canonical_device_uuid`
at mint AND verify); the trailing bytes echo the old `vector-device-a/b`
mnemonics (`…ec0a` / `…ec0b`).

| File | Contents |
|---|---|
| `root-pub.sec1` | The vector signer's public key — 65-byte uncompressed SEC1 (byte-identical to CryptoKit's `x963Representation`; unchanged across every version bump) |
| `cert-v3-payload.bin` | The bare signed-over payload for cert A (the signature covers `CERT_DOMAIN_LABEL_V3 \|\| payload` — the label is NOT in this file) |
| `cert-v3-sig.bin` | The 64-byte `r\|\|s` P-256 signature over the labeled message |
| `cert-v3.bin` | The full encoded v3 `DeviceCert` for cert A |
| `snapshot-v3-1.bin` | The epoch-1 v3 `SignedSnapshot` (certs A + B, no revocation, ONE fsn1-shaped relay entry — the first-ceremony shape) |
| `snapshot-v3-2.bin` | The epoch-2 v3 re-mint shape: cert A retained, cert B omitted, the ceiling carried |
| `snapshot-v3-empty-relays.bin` | The signed LAN-only shape: certs A + B, `relays = []` |
| `capability-pub.bin` | byzantion/3.1 — the fixture capability key's 32-byte Ed25519 public half (`VECTOR_CAPABILITY_SEED`, the seed in code) |
| `envelope-payload.bin` | byzantion/3.1 — the canonical `CapabilityEnvelopePayload` bytes. The envelope FORMAT stays v1 (`ENVELOPE_FORMAT_VERSION` = 1), but its vector world is built over member certs, so the gortyn/1.1 cert bump regenerated these bytes (UUID-shaped issuer/audience) — values change shape, format does not |
| `envelope-sig.bin` | byzantion/3.1 — the 64-byte Ed25519 (RFC 8032, deterministic) signature over the domain-separated message |
| `envelope.bin` | byzantion/3.1 — the full encoded `CapabilityEnvelope`; `envelope_golden_vectors_pin_the_frozen_encoding` also verifies it end-to-end against a deterministic in-memory member set |
| `swift-v3-root-pub.sec1` | gortyn/1.1 session B, layer 2 — the SWIFT-produced v3 fixture's software P-256 public key |
| `swift-v3-cert-signing-bytes.bin` / `swift-v3-cert-sig.bin` | gortyn/1.1 session B, layer 2 — v3 SIGNING BYTES (`CERT_DOMAIN_LABEL_V3 \|\| payload`) + the CryptoKit signature, built on-simulator; the device is the canonical uuid whose tail spells "swift" |
| `swift-v3-cert-cap-signing-bytes.bin` / `swift-v3-cert-cap-sig.bin` | gortyn/1.1 session B, layer 2 — the capability-slot-bearing v3 fixture (tail "swiftc") |
| `swift-v3-snapshot-2.bin` | gortyn/1.1 session B, layer 2 — the epoch-2 relay-bearing v3 snapshot (`swift_v3_*_is_byte_identical_and_production_valid` byte-compares + Production-verifies these) |

## The confirmation-words fixture (gortyn/1.1, ADR 0030 decision 4 as amended)

`confirmation-words-v1.json` — the cross-language contract for the
human-confirmation rendering: the humanhash 256-word list (upstream
`DEFAULT_WORDLIST`, <https://github.com/zacharyvoase/humanhash>,
Unlicense/public domain) plus derivation vectors, computed INDEPENDENTLY of
the Rust implementation (a python derivation from the same spec), so the two
check each other the way the UCD fixture checks the scalar rule. The
construction: SHA-256 over `proxenos-confirmation-words-uuid-v1\0 || uuid`
(the domain prefix is load-bearing — a future second rendering is a new
label, never a silent construction change); the first 4 digest bytes each
index the list; hyphen-joined. Consumed by
`confirmation_words_match_the_committed_fixture_exactly` Rust-side and by
the Swift implementation (the SAME file). Committed data — never written by
`regenerate_golden_vectors`.

`confirmation-words-keybinding-v1.json` — the second rendering family
(gortyn/1.1 session F): SHA-256 over
`proxenos-confirmation-words-keybinding-v1\0 || endpoint_id ||
capability_pubkey` (both raw 32 bytes, endpoint first; fixed width, so no
length framing), the first **8** digest bytes indexing the SAME shared
256-word list — committed once, in the uuid fixture above, and deliberately
not restated (a rendering family is a new label reusing the list, per d4 as
amended). 8 words, not 4: this family exists for the key-substitution
residual ADR 0030's approval surface records, so the rendering carries 64
bits against a keypair-grinding composer where the uuid family's 32 suffice
for display consistency. Vectors independently derived (python, same
discipline); the swapped-halves pair pins the concatenation order. Consumed
by `key_binding_words_match_the_committed_fixture_exactly` Rust-side; the
phone half (rendering beside key-change rows) rides the next phone
increment against this same file. Committed data — never written by
`regenerate_golden_vectors`.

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

## The v2 family (refusal fixtures — frozen, never regenerated)

Superseded at gortyn/1.1 (ADR 0030): the v3 verifiers refuse every file
below naming the version (`v2_vectors_are_executable_refusal_fixtures`).

| File | Origin |
|---|---|
| `cert-v2-payload.bin` / `cert-v2-sig.bin` / `cert-v2.bin` | byzantion/5.1 — the v2 cert A (`proxenos-device-cert-v2\0`-labeled signature, `format_version = 2`) |
| `snapshot-v2-1.bin` / `snapshot-v2-2.bin` / `snapshot-v2-empty-relays.bin` | byzantion/5.1 — the three v2 snapshot shapes (first-ceremony, re-mint, LAN-only) |
| `swift-v2-root-pub.sec1` | byzantion/5.2, layer 2 — the SWIFT-produced v2 fixture's software P-256 public key |
| `swift-v2-cert-signing-bytes.bin` / `swift-v2-cert-sig.bin` | byzantion/5.2, layer 2 — v2 SIGNING BYTES (`CERT_DOMAIN_LABEL \|\| payload`) + the CryptoKit signature, built on-simulator; reassembled under the retained v2 label constant for the refusal check |
| `swift-v2-cert-cap-signing-bytes.bin` / `swift-v2-cert-cap-sig.bin` | byzantion/5.2, layer 2 — the capability-slot-bearing v2 fixture |
| `swift-v2-snapshot-2.bin` | byzantion/5.2, layer 2 — the epoch-2 relay-bearing v2 snapshot |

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

The `swift-v3-*` fixtures (the live byte-compare arms, RESTORED at the phone
increment) are produced by the operator-run Swift suite
(`produceSwiftFixture`, `PROXENOS_FIXTURE_OUT_DIR` pointed at this
directory), never faked from Rust.

`golden_vectors_pin_the_v3_encoding` (default gate) byte-compares a fresh
rebuild against the v3 files and verifies/admits the committed artifacts under
`VerifierPolicy::Production` — pinning the v3 encoding, including against
future prost upgrades. The Swift suite (operator-run) consumes the v3 files:
it verifies `cert-v3-sig.bin` over `CERT_DOMAIN_LABEL_V3 || cert-v3-payload.bin`
via CryptoKit against `root-pub.sec1`.

**The committed bytes are the contract.** Regenerate only on a deliberate
vector change (writes ONLY the v3 + envelope + voucher + subscribe-bind
families):

```
cargo test -p proxenos-mesh-cert --test format_freeze_table \
  regenerate_golden_vectors -- --ignored
```

The signing scalar is test-only and deliberately public.

## Regenerating the `swift-v3-*` half

Needed whenever a change moves the bytes the shim produces. Run it **once, at
the end of a change set**: `produceSwiftFixture` builds its root with a fresh
`SoftwareSigner()` per run, so unlike the Rust half (fixed scalar, RFC 6979,
fully deterministic) it is **not idempotent** — every run rewrites all six
files with a new root key and new signatures. Two runs means two unrelated
binary diffs.

No Secure Enclave and no phone are involved; it is an Xcode run on a Mac.

```sh
# 1. The shim must carry the change first — the Swift suite links it.
ios/mesh-cert-ffi/build-ios.sh

# 2. Build the test bundle, keeping the derived data so the .xctestrun survives.
xcodebuild build-for-testing -project ios/ProxenosRoot/ProxenosRoot.xcodeproj \
  -scheme ProxenosRoot -destination 'platform=iOS Simulator,name=iPhone 17 Pro' \
  -derivedDataPath /tmp/pxdd

# 3. Inject the env into the generated .xctestrun (see the trap below), under
#    TestConfigurations[].TestTargets[] where ProductModuleName is
#    "ProxenosRootTests": PROXENOS_FIXTURE_OUT_DIR and PROXENOS_VECTORS_DIR,
#    both pointing at THIS directory. plistlib works; PlistBuddy did not
#    persist the edit.

# 4. Run it.
xcodebuild test-without-building -xctestrun /tmp/pxdd/Build/Products/*.xctestrun \
  -destination 'platform=iOS Simulator,name=iPhone 17 Pro' \
  -only-testing:ProxenosRootTests
```

**The trap — read this before trusting a green run.** Passing the variables as
`TEST_RUNNER_PROXENOS_FIXTURE_OUT_DIR=…` on the `xcodebuild test` command line
does **not** reach an app-hosted test process (that prefix is for the XCUITest
runner). The fixture and vector tests are `@Test(.enabled(if: … != nil))`, so
they SKIP, and the run reports success with exit 0. A green `xcodebuild` is
therefore not evidence the fixtures were rewritten.

**Verify by the skip count, never the exit code.** A correct run reports
`0 skipped`; the env-gated arms are `produceSwiftFixture`,
`VectorConformance/*`, and `SubscribeBindTests/signingBytesMatchTheRustVector`.
Then confirm with `git status` that all six `swift-v3-*` files actually moved.

Finally, re-run the Rust gate: `golden_vectors_pin_the_v3_encoding` and
`swift_v3_capability_fixture_is_byte_identical_and_production_valid` are what
prove the two halves still agree.
