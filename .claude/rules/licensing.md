---
paths:
  - "Cargo.toml"
  - "**/Cargo.toml"
  - "deny.toml"
  - "ee/**"
  - "ios/**"
  - "LICENSE"
  - "COMMERCIAL-LICENSE.md"
  - "CLA-*.md"
  - "CONTRIBUTING.md"
  - "SECURITY.md"
  - ".github/workflows/ci.yml"
---

# Licensing & contribution — invariant headlines (path-scoped)

Headlines only. Full normative text: `docs/architecture/invariants.md`
§"Licensing & contribution". Maintenance: a new headline for this subtree goes
HERE, never into CLAUDE.md; CLAUDE.md keeps only cross-cutting rules.

### Licensing & contribution
- Public core is **AGPL-3.0-only** (SPDX `license` field, never
  `license-file`); relicensing is an ADR-level decision (ADR 0009); every
  authored source file carries the SPDX + copyright header (CI `license` job).
- All contributions are **CLA-covered** (Harmony HA-CAA now; coverage is the
  invariant, not the flavor); a DCO alone is insufficient. CLA outbound-license
  = "any terms" (§2.3) — load-bearing for the dual-license.
- The `ee/` boundary is a **one-way edge**: `ee/` may depend on AGPL crates,
  no AGPL crate on `ee/`; the zero-knowledge floor (cert/discovery/relay)
  stays AGPL; the root gate stays green with `ee/` deleted.
- Deps must be AGPL-outbound-compatible (`deny.toml` allow-list; no
  `GPL-2.0-only`); mobile apps ship AGPL-3.0-only with the HA-CAA as a
  distribution prerequisite.
- Every release file that carries a guest image or bundled libraries ships their
  licence texts, and its release names the archives that hold their source;
  `release.yml` uploads each archive before anything built from it, and makes no
  draft unless all of them are there.
