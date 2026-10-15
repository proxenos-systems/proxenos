# proxenos-factor-ffi

The C-ABI shim the Mac approval helper (`macos/proxenos-approval`) links for
the YubiKey mode (gortyn/phase-7, decision 18, Q17). Marshaling only: seven
functions, each C values or a C buffer in and a fixed-size C place out, over
four crates: two of this repo's, gate-covered, and RustCrypto's `p256` and
`x509-cert`.

| Function | Over | What it gives the helper |
|---|---|---|
| `proxenos_factor_attestation_decode` | `proxenos_piv_attestation::decode` | the attestation LEAF's public key, slot, serial and firmware; refuses a slot policy other than PIN ALWAYS + touch ALWAYS |
| `proxenos_factor_attestation_check` | `proxenos_piv_attestation::check` | the ONE refusal predicate: firmware ≥ 5.3.0, slot 9c |
| `proxenos_factor_signature_low_s` | `p256` `Signature::from_der` + `normalize_s` | the DER signature `SecKeyCreateSignature` returns as the 64-byte r‖s proxd verifies, s in the low half |
| `proxenos_factor_certificate_check` | `x509-cert` `Certificate::from_der` | whether the f9 issuer is ONE DER X.509 certificate (its shape only; nothing verified, `docs/future/0242`) |
| `proxenos_factor_card_ready` | `proxenos_piv_card::readiness::open_ready` | sign's readiness on the token, read raw: the serial present, not held, slot 9c the enrolled key, PIN retries left |
| `proxenos_factor_card_pin_retries` | `proxenos_piv_card::readiness::pin_retries` | the PIN's retries left, read after CryptoTokenKit's −5 and before `enroll`'s PIN |
| `proxenos_factor_card_cross_check` | `proxenos_piv_card::cross_check` | `enroll`'s check of the token against its attestation: slot 9c's metadata (P-256, generated, ALWAYS/ALWAYS) and key, GET SERIAL |

Why it exists: Swift parses no X.509. The Mac `enroll` reads the leaf through
the same function the daemon re-runs on every read of the enrollment file, so
one private extension format has one reader. The low-S rule is the Linux
helper's (`p256`), with its recorded vectors here. Swift sends no APDU either:
the card reads are the Linux helper's own (`crates/proxenos-piv-card`, 7.2b),
so a token reads the same verdict on both.

## Rules

- **Its own workspace** (an empty `[workspace]` table, the
  `ios/mesh-cert-ffi` pattern). Its `unsafe` is pointer/len marshaling, each
  block with a `// SAFETY:`, and stays outside the main workspace's
  allowed-`unsafe` crates. `scripts/gate.sh` never builds it; the CI `macos`
  job runs its fmt/clippy/test step and then links it into the helper.
- **Nothing is allocated across the boundary**: every output is a
  caller-owned, fixed-size place, so the Swift side frees nothing. On an error
  the output is untouched.
- **Bounded inputs**: the attestation and the issuer at 16 KiB (the decode's
  own cap), a signature at 72 bytes; each is refused before it is read.
- **The card reads** go through `pcsc` to the system's `PCSC.framework` (no
  entitlement: gortyn/7.0, G4), which the helper's link line names. Each
  opens the token by its serial, SHARED, sends no transaction, and
  disconnects (`LeaveCard`) before it returns. The helper calls them before
  or after CryptoTokenKit's signature, never during it: a connect then blocks
  for the PIN dialog, and its first command forces a second dialog.
- **`panic = "abort"`** in release: no unwinding across the boundary. A panic
  ends the helper with no answer, which proxd reads as `helper_unavailable`.
- **One Swift caller file**: `macos/proxenos-approval/FactorFFI.swift`.
  `main.swift`, `Kind.swift` and `ClassifyToken.swift` declare no C binding.
- **The header is hand-authored**; a test holds its `#define PXF_*` codes to
  the Rust constants, name and value.
- **Its own `Cargo.lock`**, resolved `--locked` (`scripts/check-lockfiles.sh`).
  It sits in Dependabot's security-PRs-ON cargo entry.
- **Byte-pinned**, with the attestation and card crates, the helper's build
  script and `FactorFFI.swift`, by `macos/tools/assert-signing-files.sh
  <base-ref>`: hand-run in the pre-push review round and the security review,
  never on the PR lane (only its mutation twin,
  `macos/tools/test-assert-signing-files.sh`, runs there). An intended change
  lands with the script's FAIL line in its commit body.

## Build and test

```sh
cd macos/proxenos-factor-ffi
cargo fmt --check && cargo clippy --locked --all-targets -- -D warnings && cargo test --locked
./build-macos.sh    # -> target/<host triple>/release/libproxenos_factor_ffi.a
```

`scripts/build-approval-helper-macos.sh` runs `build-macos.sh` before
`swiftc` and links the staticlib, so every channel that builds the helper
(the PR lane, the branch bundles, the DMG, selfhost) builds this too. The
library is linked INTO `proxenos-approval`, so nothing new ships beside it.
