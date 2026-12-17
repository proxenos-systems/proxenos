# owed/release-readiness/t10/03 — The iOS root app shows a grant whose binding mint will refuse

> **Status:** Owed
> **Kind:** hardening
> **Owed-because:** later-phase
> **Blocking:** nothing. Not a release gate: nothing wrong is signed; the person approves a grant that is then refused at signing, so it never happens.
> **Filed:** 2026-12-16 — the Android root app's S1 session (android-s1), routed by the arbiter (rr-android-s1-ios-binding-1); number assigned by the orchestrator

## The gap

Mint refuses a grant record whose encoded binding is over `GRANT_MAX_BINDING_BYTES` (4096
bytes; `crates/proxenos-mesh-cert/src/grant.rs`, `check_record_shape`). The iOS root app's
import decode (`ios/ProxenosRoot/ProxenosRoot/CeremonyRequest.swift`) checks every per-set
rule of a binding but not that size, so a record with, for example, 64 model names of 100
bytes each decodes, its card is shown and the person can approve it. At signing, the shim
builds the record through `grant_record_bytes_for` (`ios/mesh-cert-ffi/src/lib.rs`), which
refuses it, and the ceremony fails. The iOS behaviour is READ FROM SOURCE; it was not run on
iOS.

## Bounds

It fails safe: nothing wrong is signed. The person approves a grant that never happens, and
the whole ceremony fails at signing after the approval. The shared ceremony crate, which the
Android root app uses, refuses such a record at import (`RequestError::MintRefusesGrant`),
pinned by `a_binding_over_the_mint_ceiling_refuses_at_import` in
`crates/proxenos-root-ceremony/tests/table/decode.rs`, so the two apps differ here (listed in
that crate's README divergence table).

## Candidate fix

1. In the iOS import decode, after the per-set rules, build each record's binding through the
   shim (as sign does) and refuse at import with the crate's text for `MintRefusesGrant`.
2. Pin it with an iOS test row over the same 64-by-100-byte record, then drop the row from
   the crate README's divergence table.
3. It edits the iOS import path, so it ships with an iOS build, reviewed with the S3 session's
   iOS changes or after them.
