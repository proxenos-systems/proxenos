<!-- SPDX-License-Identifier: AGPL-3.0-only -->
<!-- Copyright 2026 Proxenos Systems PBC -->

# `ios/` — Proxenos Root (the phone-held root of trust) and its Rust FFI

Three pieces, one build order:

- `mesh-cert-ffi/` — the Rust crate the app links: mesh-cert marshaling and
  the grant-record FFI (`pxm_*`), its OWN cargo workspace (the spike-quarantine
  pattern — never a member of the root workspace, so `scripts/gate.sh` never
  builds it; CI's `ios` lane does). Its README covers the crate.
- `ProxenosRoot/` — the Xcode project (app, tests, UI tests). It holds the
  Secure Enclave root key and signs ceremonies; it makes one bounded network
  call (the entitlement client) and nothing else.
- `tools/assert-bounded-egress.sh` — the tripwire for that bound, runbook-
  invoked before any change under `ios/` (CI does not run it; its output
  belongs in the commit body).
- `tools/simulator-tests.sh` — the app's unit tests on an iOS simulator with
  every environment-gated test armed. CI's `ios` lane runs it; so can you.

## Build the xcframework BEFORE opening the Xcode project

```
ios/mesh-cert-ffi/build-ios.sh    # → ios/mesh-cert-ffi/target/ProxenosMeshCertFFI.xcframework
```

It also writes `target/THIRD-PARTY-LICENSES.txt`, the licence texts Root ships, and refuses
before building without cargo-about and node to generate them (`cargo install --locked
cargo-about --version 0.9.3 --features cli`). `PROXENOS_ALLOW_NO_LICENCES=1` lets a build that
stays inside the PBC skip them (rr-licence-texts-36). A build made that way may have no texts
beside its XCFramework (it still generates them when cargo-about and node are present), so it
must not be archived for testers outside the PBC.

The project links a **static file reference** —
`../mesh-cert-ffi/target/ProxenosMeshCertFFI.xcframework` in
`ProxenosRoot.xcodeproj/project.pbxproj` — into a gitignored `target/`. No
build phase regenerates it: Xcode links whatever binary is sitting there, and
on a fresh checkout nothing is. Run the script first, and again after any
change to `mesh-cert-ffi/` or to the crates it depends on.

**The stale-build signature:** the app target fails to link with undefined
`pxm_*` symbols (`pxm_assemble_grant_record_v1`, `pxm_grant_set_signing_bytes_v1`, …). That is an old
xcframework, not a Swift problem — at the gortyn/2.4 seq-3 ceremony the
Aug-10 build lacked 17 grant symbols and cost 35 minutes of the ceremony's
wall clock before the cause was found (`docs/prds/gortyn/results/transcripts/M2.4-e21-ceremony.txt`).

`build-ios.sh` builds `--locked`, so a stale `ios/mesh-cert-ffi/Cargo.lock`
refuses rather than being quietly restamped. On main the lock is always
current: `scripts/check-lockfiles.sh` (first in the gate and in CI's `license`
job) refuses one cargo would rewrite. A change that moves it — a version bump,
a new dependency of `proxenos-mesh-cert` or `proxenos-grants` — re-resolves it
(`cargo metadata --format-version 1 --manifest-path
ios/mesh-cert-ffi/Cargo.toml >/dev/null`) and commits it in the same change;
until then `build-ios.sh` refuses.

## Run the tests

```
ios/tools/simulator-tests.sh [work-dir]
```

It builds the xcframework, builds the test bundle for a fresh simulator at the
project's deployment target, wires the vector directory (and two throwaway
output directories) into the `.xctestrun`, runs `ProxenosRootTests`, and
fails unless every `@Test` function in the sources passed — none failed, none
SKIPPED. Read its header before running the suite another way: the vector
tests skip, not fail, when their directory is not wired in, and `xcodebuild`
still prints `TEST SUCCEEDED`. A new environment-gated test fails the run
until the script arms it.

What a green run does not prove:

- **The UI tests** (`ProxenosRootUITests`) are not run, here or in CI.
- **The C header against the Rust exports.** Nothing compares
  `include/proxenos_mesh_cert_ffi.h` with `src/lib.rs` mechanically; the
  suite catches a drift only where it byte-compares an output against the
  committed vectors (the cert, grant-record and grant-set builders).
- **Swift-to-Rust beyond the committed fixture.** The fixture this run
  produces is thrown away; the Rust tests check the committed `swift-*` files.
  To regenerate those, copy `<work-dir>/fixture/*` into
  `crates/proxenos-mesh-cert/tests/vectors/` (that directory's README).
- **The device**: build, deploy and ceremony checks stay manual.

## Egress bound

Before committing anything under `ios/`:

```
ios/tools/assert-bounded-egress.sh [base-ref]    # default: main
```

It asserts that exactly one Swift file speaks the network, that no App
Transport Security exception exists, and that the ceremony/signing files are
byte-unchanged against the base. Paste its output into the commit body.
