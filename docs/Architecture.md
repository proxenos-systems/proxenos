# Architecture

> **Placeholder.** Cross-phase architecture deep-dive — types and
> invariants that span multiple phases, the concurrency model, and
> the extension points downstream phases attach to. Not yet written.

Until this document lands, the following sources are authoritative:

- [`README.md`](../README.md) — project overview, crate layout, and
  language/toolchain conventions.
- [`docs/phase-*.md`](.) — per-phase normative specs (PRDs).
- [`docs/architecture/`](./architecture) — per-subsystem deep-dives
  (currently: identity, with more to come per phase).
- Per-crate `README.md` files under [`crates/`](../crates) — what
  each crate does and how to use it.

This stub exists so the cross-reference from the top-level README
resolves to a real file. Replace the contents when the cross-phase
design has settled enough to document.
