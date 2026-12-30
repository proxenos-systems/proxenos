# owed/release-readiness/t9/30 — RUSTSEC-2026-0387 is an accepted ignore until the move to ssh-key 0.7
> **Status:** Fixed
> **Kind:** limitation
> **Owed-because:** later-phase
> **Blocking:** after 1.0: Nothing known for a user: the one remaining route is verify-only on
> public data in proxd, a ruled accepted risk with a route guard. The first stable release may
> ship with the ignore; the fix is the move to `ssh-key` 0.7, which `future/0244` lists for Gate
> RELEASE; this item does not itself block that gate. REL-4's mask
> criterion is met for this mask by its ruled disposition (`README.md` T9, the advisory
> re-disposition item's reading note of 2026-11-04; lines 1163-1166 at 6926b8cf)
> (rr-owed-bulk-1117-1).
> **Filed:** 2026-11-04 — rr-crypto-bigint, on the operator's rulings rr-crypto-bigint-1 (route R2) and the 0387 final disposition (a ruled `deny.toml` ignore) the same day
> **Fixed:** 3c00fd47 (2026-12-28) — `ssh-key` 0.7.1 is on the 0.14 curve crates, so `crypto-bigint` 0.5.5 has left the root
> lock and the broker's fuzz lock. The ignore, the route guard in the root `deny.toml` and the five bans in
> `ee/deny.toml` went in the same pull request, and the row in the advisory table says so. No test pins it: the
> scheduled check reports the advisory again if the old release comes back. RUSTSEC-2023-0071 (`rsa`) went with
> it. The text below is as it was filed.

## The gap

RUSTSEC-2026-0387 (timing variability in `crypto-bigint` < 0.7.6) is fixed on every secret-key
path: our direct `p256` / `p384` / `p521` edges moved to the RustCrypto 0.14 line
(`crypto-bigint` 0.7.10), and entitlementd, both C-interface shims, the mesh-cert fuzz package and
the spikes no longer resolve 0.5.5 at all. One route still does:

- **Root `Cargo.lock` and `crates/proxenos-ssh-agent-broker/fuzz/Cargo.lock`:**
  `ssh-key` 0.6.7 (its `p256`, `p384`, `p521` features, `Cargo.toml`'s workspace `ssh-key` entry)
  → `p256` 0.13.2 / `p384` 0.13.1 / `p521` 0.13.3 → `elliptic-curve` 0.13.8 → `crypto-bigint`
  0.5.5. At filing, `ssh-key` had no stable release on the 0.14 curve crates; the newest was
  0.7.0-rc.11 (2026-06-29), which also pulls `rsa` 0.10.0-rc and `ed25519-dalek` 3.0.0-rc (route
  R1, not chosen). `ssh-key` 0.7.0, stable since 2026-12-05, is on the 0.14 curve crates.

The root `deny.toml` carries a ruled ignore for it (operator, 2026-11-04), with the trigger below.
Because an advisory ignore is keyed by ID and would also silence a NEW route, `deny.toml`'s
`[bans].deny` pins the 0.13 curve stack to this one route (`wrappers`: p256/p384/p521 0.13 only
under `ssh-key`, down to crypto-bigint 0.5 only under elliptic-curve), enforced by CI's PR-blocking
`cargo deny check licenses sources bans` (operator, 2026-11-04). `ee/deny.toml` carries an
equivalent guard for entitlementd, without wrappers: five outright bans (p256/p384/p521 0.13,
elliptic-curve 0.13, crypto-bigint 0.5; ecdsa 0.16 and primeorder 0.13 cannot resolve without the
banned elliptic-curve 0.13), because ee has no ssh-key. It is enforced by CI's ee step with `bans`
(operator, 2026-11-04, #807's review). CI is the only enforcer of both guards: `scripts/gate.sh`
runs no cargo-deny step. The guards
and the ignore go together and are removed together. It does not catch a new secret-key use of `ssh-key`'s own ECDSA
signing, which stays under the allowed wrapper; today only the dev/fuzz generators do that.

## Bounds

- **Verify-only in proxd.** The broker uses `ssh-key` to parse an ECDSA host key and verify a
  signature over a session id (`crates/proxenos-ssh-agent-broker/src/hostkey.rs`, the `verify`
  arm that hands ECDSA to `ssh-key`'s `Verifier`). It holds no private key, so no secret scalar
  reaches the 0.13 arithmetic in proxd. Its `generators` feature (dev and fuzz only) makes and
  signs keys through `ssh-key`, so the broker fuzz lock's 0.13 path does secret work, test-only.
- The advisory's only flaw class on the 0.13 signing paths was subtraction (`Limb::sbb`'s widening
  form); verification uses public data only.
- Every shipped secret-key P-256 site (entitlementd's voucher issuer and App Store Connect keys) is
  on 0.14.

## The route measured and not taken (2026-11-04)

Dropping `ssh-key`'s `p256` / `p384` / `p521` features (keeping `ecdsa`, i.e. SEC1 parsing) removes
0.5.5 from the built graph: `cargo tree -e all --target all -i crypto-bigint@0.5.5` is empty and
cargo-deny stops reporting 0387 (the lock TEXT still lists the 0.13 entries as unactivated optional
dependencies). But it compiles and then breaks ECDSA host-key verification at runtime: 30 of the
broker's 154 tests fail. To work, it needs the broker's own ECDSA arm on the 0.14 curves (parse
SSH's two-mpint signature, hash per curve, verify) and the generators reworked to make and sign
ECDSA keys without `ssh-key`'s curve features: an estimated 100–150 lines of hand-written signature
decoding in a security verify path, which `ssh-key` 0.7 would hand back. The operator chose the
ruled ignore over that decoder on 2026-11-04.

## Revisit trigger

`ssh-key` 0.7 published as a stable release: met on 2026-12-05 by 0.7.0, and the upgrade is
`future/0244`'s. Then move the workspace `ssh-key` to it, drop the
0.13 curve crates from both locks, remove the ignore, both `[bans]` guards (root and `ee/`) and its table row,
and confirm `cargo deny
check advisories` reports no RUSTSEC-2026-0387. The same release is the revisit trigger of the
accepted RUSTSEC-2023-0071 (`rsa` Marvin) entry.

## Candidate fixes (unverified)

- **`ssh-key` 0.7 stable** (the trigger): the clean fix.
- **The broker-side ECDSA decoder** measured above: removes the match today; declined 2026-11-04.
- **`ssh-key` 0.7.0-rc.N now** (route R1): pre-release crypto crates in proxd; not chosen 2026-11-04.
