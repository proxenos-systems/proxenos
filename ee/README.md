# ee/ — the commercial tier

This directory holds Proxenos's **entitlement-gated, source-available
commercial features** ([ADR 0010]) — its OWN Cargo workspace, quarantined
outside the main one (the structural one-way edge) and governed by
[`COMMERCIAL-LICENSE.md`](COMMERCIAL-LICENSE.md), **not** by the AGPL license
that covers the rest of this repository.

**Live as of byzantion/10.3.** The first crate is
[`crates/proxenos-entitlementd`](crates/proxenos-entitlementd/) — the
entitlement service core (the rail-agnostic subscription store, the software
voucher signer, `POST /v1/voucher`, the on-box `comp` CLI). The App Store
rail + the deployable container land at 10.4.

## Build & gate

This workspace is built and gated explicitly — the main acceptance gate never
traverses it (it is not a root-workspace member), and the CI `ee` job runs:

```
cargo fmt --manifest-path ee/Cargo.toml --all -- --check
cargo clippy --manifest-path ee/Cargo.toml --all-targets -- -D warnings
cargo test --manifest-path ee/Cargo.toml
cargo deny --manifest-path ee/Cargo.toml check licenses
```

`ee/Cargo.lock` is committed; `ee/deny.toml` is the license gate for this
tree (the root allow-list + `LicenseRef-Proxenos-Commercial`, since the graph
spans both sides of the edge). The workspace versions independently of the
root (0.x from birth — no lockstep bump at root phase closes).

## The boundary rules

- **The tier line is the zero-knowledge line.** Everything a customer must
  trust — the cert format, snapshot verification, discovery, relaying, the
  base coordinator (`proxenos-agora`), the voucher artifact + its verifier
  (`proxenos-mesh-cert`), and every consumer's verify-on-ingest path — is
  AGPL in the main workspace, forever. What lives here is operational
  convenience above that floor: entitlement plumbing today; multi-user
  policy and fleet administration later. A feature that would require a
  customer to trust unverifiable code does not belong in `ee/`; it belongs
  in the open floor or nowhere.
- **The license edge is one-way.** `ee/` crates depend on the AGPL workspace
  crates by path (`proxenos-entitlementd` → `proxenos-mesh-cert`); no AGPL
  crate may ever depend on anything under `ee/`. Enforced structurally (the
  root workspace never enumerates this tree — the root gate is green with
  `ee/` deleted) and by the CI `license` job in both directions: no AGPL
  SPDX header in here, no `LicenseRef-Proxenos-Commercial` header out there,
  plus the positive check that every `ee/**.rs` carries the commercial
  header and the PBC holder line.
- **No activation gate yet, deliberately.** ADR 0010's "activates only
  against a valid entitlement" is the tier posture; gating entitlementd on
  itself is circular, so the mechanism waits for the second `ee/` crate
  (`future/0039`, Open).
- Contributions to `ee/` are not accepted at this time
  ([`COMMERCIAL-LICENSE.md`](COMMERCIAL-LICENSE.md), Conditions); every
  contribution to the rest of the repository is covered by the Harmony HA-CAA,
  and outside pull requests are not open yet
  ([`CONTRIBUTING.md`](../CONTRIBUTING.md); coverage is the invariant).

[ADR 0010]: ../docs/decisions/0010-coordinator-open-closed.md
