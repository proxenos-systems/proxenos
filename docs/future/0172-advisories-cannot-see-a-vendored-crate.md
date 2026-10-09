# future/0172 — `cargo deny check advisories` cannot see a vendored crate

> **Status:** Open
> **Kind:** limitation
> **Blocking:** **Track release-engineering (T9)** of the release-readiness PRD
> (docs/prds/release-readiness/README.md, hoisted 2026-10-06). Was recorded as
> not blocking; it only affects advisories filed against the vendored crates
> themselves. Every `third_party/<crate>` resolves through `[patch.crates-io]`
> as a PATH source, and cargo-deny does not match a path-sourced crate against
> the advisory database, so an advisory for `arcbox-vz`, `p9` or `iroh`
> (vendored since 0.27.2, PR #413) shows up in no lane. The only cover is a
> manual check: #413's iroh invariant asks for one at each iroh release;
> `arcbox-vz` and `p9` have none.
> **Trigger:** the next vendored crate, a re-vendor of any of the three, or an
> advisory filed against one of them.
> **Related:** `.github/workflows/advisories.yml` (the daily lane),
> `scripts/check-third-party-drift.sh` (the vendored-crate discovery loop),
> `deny.toml` `[sources]` (path sources are never flagged there either),
> `docs/future/0121` part A (the iroh vendor).

## What was measured

2026-09-28, cargo-deny 0.19.8, during the iroh 1.2 fix (PR #413, session S1).
A local advisory-db fixture held one advisory, `RUSTSEC-2099-0001`, with
`package = "iroh"` and `patched = [">= 1.2.1"]`. A scratch copy of `deny.toml`
pointed `[advisories] db-path` / `db-urls` at it, and each run used
`cargo deny check --config <scratch> --disable-fetch advisories`:

| lock | result |
|---|---|
| iroh 1.2.0 from crates.io (the bump commit, `8222b711`) | `error[vulnerability]` for iroh v1.2.0, with its inverse dependency tree |
| the same iroh 1.2.0 resolved from `third_party/iroh` (the vendor commit, `f6be8214`) | nothing — the fixture advisory is silent |

The fixture itself was never committed. `arcbox-vz` and `p9` enter the build
the same way, so they share the blind spot by construction; neither was
measured separately.

Only the vendored crate itself is invisible. Its dependencies still resolve
from crates.io and stay in the lane's view (under #413: `iroh-relay`,
`iroh-base`, `noq*`).

## Candidate fixes (not designed)

- **A shadow manifest in the advisories lane.** Discover each vendored crate
  the way the drift check does (`third_party/*/Cargo.toml` name + version),
  write a throwaway crate that depends on each at `=<version>` from crates.io
  with no `[patch]`, lock it, and run `cargo deny check advisories` on it.
  This checks the upstream version the vendor was cut from, which is what an
  advisory names. Whether the local patch changes the verdict stays a human
  call, the same review a re-vendor already is.
- **Query the advisory-db directly** for each discovered (name, version).
  This needs semver-range evaluation, which cargo-deny already does, so it is
  likely the worse of the two.

## Closing this note

Resolved when a scheduled or PR lane reports an advisory filed against a
vendored crate's upstream version, proven with a fixture advisory like the
one above (it must fire, and go quiet when the advisory's `patched` range
covers the vendored version).
