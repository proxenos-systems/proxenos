# ee/ — the commercial tier (scaffolding)

This directory is the future home of Proxenos's **entitlement-gated,
source-available commercial features** ([ADR 0010]) — the multi-user /
enterprise coordinator tier. It is quarantined outside the main Cargo
workspace (the structural one-way edge) and is governed by
[`COMMERCIAL-LICENSE.md`](COMMERCIAL-LICENSE.md), **not** by the AGPL
license that covers the rest of this repository.

**No crates live here yet.** The first crate arrives with the first
entitlement-gated feature, in a later mesh phase — and brings the tier's
OWN workspace manifest with it (the `ios/mesh-cert-ffi` quarantine idiom:
its own workspace root, so the main gate, `cargo deny`, and header sweeps
never traverse it; cargo refuses a member-less virtual workspace, so the
manifest waits for the member). Until then this scaffold exists so the
boundary is structural from birth:

- **The tier line is the zero-knowledge line.** Everything a customer must
  trust — the cert format, snapshot verification, discovery, relaying, the
  base coordinator (`proxenos-agora`), and every consumer's verify-on-ingest
  path — is AGPL in the main workspace, forever. What can live here is
  operational convenience above that floor: multi-user policy, fleet
  administration, entitlement plumbing. A feature that would require a
  customer to trust unverifiable code does not belong in `ee/`; it belongs
  in the open floor or nowhere.
- **The license edge is one-way.** `ee/` crates may depend on the AGPL
  workspace crates; no AGPL crate may ever depend on anything under `ee/`.
  The CI `license` job enforces the boundary in both directions (no
  AGPL SPDX headers in here, no `LicenseRef-Proxenos-Commercial` headers out
  there), and the separate workspace means the main acceptance gate,
  `cargo deny` run, and header sweeps never traverse this tree.
- **When the first crate lands:** it carries
  `SPDX-License-Identifier: LicenseRef-Proxenos-Commercial` headers, the
  root `deny.toml` learns the `LicenseRef`, and the new workspace gains its
  own gate invocation. Contributions here are covered by the same CLA as the
  rest of the repository (Harmony HA-CAA — coverage is the invariant).

[ADR 0010]: ../docs/decisions/0010-coordinator-open-closed.md
