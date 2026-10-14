# proxenos-factor-ffi

The C-ABI shim the Mac approval helper (`macos/proxenos-approval`) links for
the YubiKey mode (gortyn/phase-7, decision 18, Q17). Marshaling only: three
functions, each a C buffer in and a fixed-size C place out, over two
gate-covered crates.

| Function | Over | What it gives the helper |
|---|---|---|
| `proxenos_factor_attestation_decode` | `proxenos_piv_attestation::decode` | the attestation LEAF's public key, slot, serial and firmware; refuses a slot policy other than PIN ALWAYS + touch ALWAYS |
| `proxenos_factor_attestation_check` | `proxenos_piv_attestation::check` | the ONE refusal predicate: firmware ≥ 5.3.0, slot 9c |
| `proxenos_factor_signature_low_s` | `p256` `Signature::from_der` + `normalize_s` | the DER signature `SecKeyCreateSignature` returns as the 64-byte r‖s proxd verifies, s in the low half |

Why it exists: Swift parses no X.509. The Mac `enroll` reads the leaf through
the same function the daemon re-runs on every read of the enrollment file, so
one private extension format has one reader. The low-S rule is the Linux
helper's (`p256`), with its recorded vectors here.

## Rules

- **Its own workspace** (an empty `[workspace]` table, the
  `ios/mesh-cert-ffi` pattern). Its `unsafe` is pointer/len marshaling, each
  block with a `// SAFETY:`, and stays outside the main workspace's
  allowed-`unsafe` crates. `scripts/gate.sh` never builds it; the CI `macos`
  job runs its fmt/clippy/test step and then links it into the helper.
- **Nothing is allocated across the boundary**: every output is a
  caller-owned, fixed-size place, so the Swift side frees nothing. On an error
  the output is untouched.
- **Bounded inputs**: the attestation at 16 KiB (the decode's own cap), a
  signature at 72 bytes; both are refused before they are read.
- **`panic = "abort"`** in release: no unwinding across the boundary. A panic
  ends the helper with no answer, which proxd reads as `helper_unavailable`.
- **One Swift caller file**: `macos/proxenos-approval/FactorFFI.swift`.
  `main.swift` declares no C binding.
- **Its own `Cargo.lock`**, resolved `--locked` (`scripts/check-lockfiles.sh`).
  It sits in Dependabot's security-PRs-ON cargo entry.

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
