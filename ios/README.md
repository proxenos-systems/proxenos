<!-- SPDX-License-Identifier: AGPL-3.0-only -->
<!-- Copyright 2026 Proxenos Systems PBC -->

# `ios/` — Proxenos Root (the phone-held root of trust) and its Rust FFI

Three pieces, one build order:

- `mesh-cert-ffi/` — the Rust crate the app links: mesh-cert marshaling and
  the grant-record FFI (`pxm_*`), its OWN cargo workspace (the spike-quarantine
  pattern — never a member of the main gate). Its README covers the crate.
- `ProxenosRoot/` — the Xcode project (app, tests, UI tests). It holds the
  Secure Enclave root key and signs ceremonies; it makes one bounded network
  call (the entitlement client) and nothing else.
- `tools/assert-bounded-egress.sh` — the tripwire for that bound, runbook-
  invoked before any change under `ios/` (there is no iOS CI lane; its
  output belongs in the commit body).

## Build the xcframework BEFORE opening the Xcode project

```
ios/mesh-cert-ffi/build-ios.sh    # → ios/mesh-cert-ffi/target/ProxenosMeshCertFFI.xcframework
```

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

`build-ios.sh` runs `cargo build` for the device and simulator targets, so it
restamps `ios/mesh-cert-ffi/Cargo.lock` with the workspace crates' current
versions. That is a real change only at a release: restore it after a build
(`git checkout -- ios/mesh-cert-ffi/Cargo.lock`) unless the release commit is
what you are making.

## Egress bound

Before committing anything under `ios/`:

```
ios/tools/assert-bounded-egress.sh [base-ref]    # default: main
```

It asserts that exactly one Swift file speaks the network, that no App
Transport Security exception exists, and that the ceremony/signing files are
byte-unchanged against the base. Paste its output into the commit body.
