# Architecture — navigation

This document is a thin index that points at the real architectural
material. The docs tree was reorganized in v1-prelim-docs-update
(May 2026); this index reflects the post-reorganization layout.

## Design-level

- [`docs/architecture/principles.md`](architecture/principles.md) —
  canonical design principles. Source of truth for the structural
  commitments that downstream PRDs cannot quietly violate.
- [`docs/architecture/amendments/`](architecture/amendments/) — six
  numbered amendments that refine or extend the principles:
  - `01-worker-tiering-and-provider-boundary.md`
  - `02-inference-backends.md`
  - `03-fleet-product-v1.md`
  - `04-platform-for-harnesses.md`
  - `05-capability-framework-as-foundation.md`
  - `06-platform-with-sandboxed-harnesses.md`
- [`docs/decisions/`](decisions/) — Architectural Decision Records
  (ADR-0001 through ADR-0009). Rust as the language, no local TCP
  boundary, inference backend selection, v1 product pivot, defer
  mesh to v2, platform with sandboxed harnesses, sandbox-session
  authority hardening, rootless-by-default, and AGPL open-core + CLA.

## Subsystem deep-dives

- [`docs/architecture/identity.md`](architecture/identity.md) —
  peer-cred verification, schema, session lifecycle, audit events,
  v2 forward-compat plan.
- [`docs/architecture/capabilities.md`](architecture/capabilities.md)
  — capability lattice, templates, lifecycle, IPC mapping,
  structural defense, deferred items.
- [`docs/architecture/credentials.md`](architecture/credentials.md)
  — credential broker, secret hygiene rules, handle lifecycle,
  backend-first ordering, reconciliation, audit attribution, v2
  evolution paths.

## Licensing & governance

- [`docs/architecture/licensing-and-contribution.md`](architecture/licensing-and-contribution.md)
  — open-core / AGPL-3.0-only boundary, the copyright-ownership shield, the
  commercial dual-license, the CLA (HA-CAA), and the in-repo `ee/` license
  boundary (ADR 0010).
- [`docs/decisions/0009-agpl-open-core-and-cla.md`](decisions/0009-agpl-open-core-and-cla.md)
  — the relicensing decision (FSL → AGPL open core) and its alternatives.
- [`docs/decisions/0010-coordinator-open-closed.md`](decisions/0010-coordinator-open-closed.md)
  — the coordinator open/closed line (the zero-knowledge boundary; amends 0009 point 2).
- Root: [`LICENSE`](../LICENSE) (AGPL-3.0-only),
  [`COMMERCIAL-LICENSE.md`](../COMMERCIAL-LICENSE.md),
  [`CONTRIBUTING.md`](../CONTRIBUTING.md),
  [`CLA-individual.md`](../CLA-individual.md) /
  [`CLA-entity.md`](../CLA-entity.md), [`NOTICE`](../NOTICE).

## Substrate phase PRDs (foundation)

- [`docs/foundation/`](foundation/) — phase-1 through phase-4 PRDs
  (normative, shipped) plus per-phase summaries.

## Product PRDs

- [`docs/prds/v1.0/`](prds/v1.0/) — the v1.0 phase plan and
  per-phase product PRDs.

## Operational guides

- [`CLAUDE.md`](../CLAUDE.md) — agent-facing operational guide;
  normative invariants and acceptance-gate rules. Loaded into
  every agent session.
- [`docs/naming.md`](naming.md) — naming conventions.
- [`docs/future/`](future/) — minor-issue tracking notes.

## Per-crate documentation

Each crate under [`crates/`](../crates) has a `README.md`. The
`proxenos-daemon`, `-identity`, `-capabilities`, `-credentials`,
`-doctor`, and `-sandbox` READMEs are the most useful starting
points; the others are short stubs.
