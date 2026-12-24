# owed/release-readiness/t9/142 — ed25519-dalek 2 keeps a curve25519-dalek with an open advisory

> **Status:** Owed
> **Kind:** limitation
> **Owed-because:** later-phase
> **Blocking:** None: no shipped binary holds the affected code. The advisory is an accepted risk
> with a version guard.
> **Filed:** 2026-12-16 — the dependency-advisories lane, on the operator's ruling
> (rr-advisories-dispositions-1)

## The gap

RUSTSEC-2026-0620: the AVX-512 backend of `curve25519-dalek` can return wrong results for a scalar
multiplication on a point an attacker chose. The fixed release is 5.1.0, and the 4.x line has no
fix. The workspace's `ed25519-dalek = "2"` (`proxenos-mesh-cert`, `proxenos-ssh-agent-broker`)
requires `curve25519-dalek ^4`, so 4.1.3 stays in the root and `ee/` locks, the iOS shim's, both
fuzz packages' and the spikes'.

## Bounds

- 4.1.3 compiles that backend only under a nightly rustc (`cfg(nightly)`, set by its `build.rs`).
  Proxenos builds on pinned stable. `scripts/fuzz.sh` uses nightly: test only.
- The root and `ee/` `deny.toml` each carry the ruled ignore. An ignore is keyed by ID, so it would
  also hide 5.0.0, whose affected code a stable rustc can compile. A `[bans]` entry in each file
  therefore refuses every 5.x below 5.1.0, and CI's `license` and `ee` jobs run `bans` on every PR.
- `ios/mesh-cert-ffi/deny.toml` carries the ignore too (since 2026-12-23), with no `[bans]` entry:
  the affected code is x86_64 only, and both targets of that library are arm64.

## Candidate fix

Not tried yet. Nothing upstream to wait for: `ed25519-dalek` 3.0.0 has been stable since 2026-07-06
and declares Rust 1.85. Move the workspace `ed25519-dalek` to 3 and port its call sites
(`proxenos-mesh-cert`'s `envelope.rs` and `lib.rs`, the broker's `hostkey.rs` and `generators.rs`).
This is the code that signs and verifies mesh certificates, so the port first checks that keys,
signatures and the strictness of verification are unchanged. Then remove the three ignores, both
guards and the table row.
