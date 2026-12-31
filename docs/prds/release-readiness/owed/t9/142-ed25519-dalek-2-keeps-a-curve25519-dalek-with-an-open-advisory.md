# owed/release-readiness/t9/142 — ed25519-dalek 2 keeps a second curve25519-dalek in the build

> **Status:** Owed
> **Kind:** limitation
> **Owed-because:** later-phase
> **Blocking:** None: both versions in the build have the fix of RUSTSEC-2026-0620, and the advisory
> names both.
> **Filed:** 2026-12-16 — the dependency-advisories lane, on the operator's ruling
> (rr-advisories-dispositions-1)

## The gap

The workspace's `ed25519-dalek = "2"` (`proxenos-mesh-cert`) requires `curve25519-dalek ^4`, while iroh
and the SSH agent broker use 5.1.0. So the main lockfile holds two versions of the crate that does the curve
arithmetic, and `about.toml` keeps an entry for the older one. Until 2026-12-29 RUSTSEC-2026-0620 did not
name 4.1.4 as fixed, which was this item's first reason; that part is done.

## Bounds

- Two `[bans]` entries in the root and in `ee/` `deny.toml` refuse every 5.x below 5.1.0 and everything
  below 4.1.4, and CI's `license` and `ee` jobs run `bans` on every PR.
- `ios/mesh-cert-ffi/deny.toml` has no such entry, so no check on a pull request refuses an affected
  version in that lockfile; only an advisory check reports it. The affected code is for x86_64 only, and
  both targets of that library are arm64.

## Candidate fix

Not tried yet. Nothing upstream to wait for: `ed25519-dalek` 3.0.0 has been stable since 2026-07-06
and declares Rust 1.85. Move the workspace `ed25519-dalek` to 3 and port its call sites
(`proxenos-mesh-cert`'s `envelope.rs` and `lib.rs`).
This is the code that signs and verifies mesh certificates, so the port first checks that keys,
signatures and the strictness of verification are unchanged.
When 4.x leaves the build, the `curve25519-dalek` entry in `about.toml` goes too. The four `[bans]`
guards do not depend on this move and stay (rr-operator-3628).
