# owed/release-readiness/t9/11 — set Cargo's `global-min-publish-age` at the 1.100 toolchain bump
> **Status:** Owed
> **Kind:** hardening
> **Owed-because:** later-phase
> **Blocking:** None: Nothing for a user: CI already refuses a too-young crate on every PR;
> without this, an author's local `cargo update` learns of it only at the PR. It is due at the
> toolchain bump to 1.100 or later, an event and not a gate (rr-owed-bulk-1117-1).
> **Filed:** 2026-10-21 — rr-advisories builder (advisories signed-autofix PR), by the operator ruling of 2026-10-21

## The gap

The package-age rule (3 days in every ecosystem, operator ruling 2026-10-21) reaches Cargo today
only through CI: `scripts/check-cargo-lock-age.sh` refuses a crates.io package added to any
`Cargo.lock` that was published less than 3 days ago, unless it is an advisory's listed fix. A local
`cargo update` still resolves the newest release, and the author finds out at the PR.

Cargo's own setting is unstable on the pinned toolchain: 1.98.0 and beta 1.99 list `-Z
min-publish-age` in `cargo -Z help` (checked 2026-10-21). rust-lang/cargo#17335 "Stabilize
min-publish-age" merged 2026-08-28; the arbiter session read the Cargo book as giving 1.100 (stable
2026-11-12) and the stable form `[registry] global-min-publish-age = "3 days"`.

## Candidate fix

At the toolchain bump to ≥ 1.100: add `[registry] global-min-publish-age = "3 days"` to the repo's
`.cargo/config.toml`, re-check the key's stable spelling against that release's book, and name the
per-crate escape (`CARGO_RESOLVER_INCOMPATIBLE_PUBLISH_AGE=allow cargo update -p <crate>`, the
arbiter's reading) beside the exceptions file. The CI check stays: the setting gates only the
resolver on the machine that runs it, and a build does not fail on a too-new entry already in the
lock (rust-lang/cargo#17246, open). Not before 1.100: a `-Z` flag on the stable pin would need
`RUSTC_BOOTSTRAP`.
