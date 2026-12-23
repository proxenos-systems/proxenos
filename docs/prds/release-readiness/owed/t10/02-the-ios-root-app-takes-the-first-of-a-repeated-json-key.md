# owed/release-readiness/t10/02 — The iOS root app takes the first of a repeated JSON key

> **Status:** Owed
> **Kind:** hardening
> **Owed-because:** later-phase
> **Blocking:** After 1.0 (operator, 2026-12-22).
> **Filed:** 2026-12-16 — the Android root app's S1 session (android-s1), on the operator's ruling that the shared ceremony crate refuses a repeated key; number assigned by the orchestrator

## The gap

A ceremony request is a JSON file from a composer the phone does not trust. When one object
names a key twice (`{"version": 5, "version": 6}`), the iOS app's decoder
(`ios/ProxenosRoot/ProxenosRoot/CeremonyRequest.swift`, through Foundation's `JSONDecoder`)
takes the FIRST value and ignores the second: measured with Swift 6.4.2 on macOS 27.2,
2026-12-16. The shared ceremony crate (`crates/proxenos-root-ceremony`), which the Android
root app uses, refuses the file instead (`RequestError::RepeatedKey`), by the operator's ruling
of 2026-12-16.

## Bounds

iOS decodes once and both renders and signs from that one decoded value, so the screen and the
signature agree with each other on an iOS phone; what a repeated key can do is make another
reader of the same file (a log viewer, a reviewer's tool, a second app) see the other value.
The two apps also differ: a file iOS signs, Android refuses. Neither Rust composer can emit a
repeated key (read from source): the app's `request_v5_bytes`
(`app/src-tauri/src/ceremony.rs`) serializes a struct with serde_json, and the spike's
`ceremony_request_v5` (`spikes/iroh-mesh/src/ceremony.rs`) builds a `serde_json::Value`, whose
objects hold each key once.

## Candidate fix

1. In the iOS decode, refuse a repeated key in any object of the request by name, with the
   crate's text ("The request names the key “…” twice in one object — every key must appear
   once, so every reader sees the same value."); Foundation's decoder does not report one, so
   the check needs the parsed object's keys before decoding.
2. Pin it with an iOS test row matching the crate's `stricter_than_swift` table row, and
   remove the row from the crate README's divergence table.
3. This edits the iOS app's import path (a refusal text a person reads), so it ships with an
   iOS build and is reviewed with the S3 session's iOS changes or after them.
