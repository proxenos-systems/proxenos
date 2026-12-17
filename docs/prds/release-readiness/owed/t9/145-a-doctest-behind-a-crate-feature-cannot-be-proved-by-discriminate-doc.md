# owed/release-readiness/t9/145 — A doctest behind a crate feature cannot be proved by discriminate-doc, because the suite takes no features

> **Status:** Owed
> **Kind:** limitation
> **Owed-because:** cost
> **Blocking:** None
> **Filed:** 2026-12-17 — #864's proof batch (coordinator-roles part 1); ruling rr-coord-roles-m4-14; number assigned by the orchestrator

## The gap

The `discriminate-doc` suite runs `cargo test --doc -p <package> -- <filter>`
and takes no features. A doctest in a module behind a feature is not built, so
no filter can select it. `proxenos-ipc`'s `transport` module is behind `mesh`,
which is not a default feature, and holds seven `compile_fail` doctests.

Measured at `8fd5cdb4`: the suite, unspliced, with the package `proxenos-ipc`
and the filter `transport.rs`, selected zero doctests: run
`20261217-082612Z-5750-000000`, `instrument_error (zero_selected)`.

`discriminate-package` takes a `features` parameter for the same reason, but it
runs nextest, which runs no doctests.

## Bounds

- The gap cannot pass as a red. A run that selects zero doctests reads
  `instrument_error (zero_selected)`, never MET.
- The doctests themselves do run. The gate and CI run the workspace's doctests,
  where `proxenos-daemon` turns `mesh` on. Only the proof that a doctest
  discriminates is out of the suite's reach.
- #864's batch worked round it: each doctest row's patch, the control's
  included, also makes `mesh` a default feature of `proxenos-ipc`. The control is
  then a tree with that one line changed, not a clean one.

## Candidate fix

Give `scripts/discriminate-doc.sh` and its suite a `features` parameter, as
`discriminate-package` has, and add its cases to
`scripts/discriminate-doc-table.sh`: a named feature reaches cargo, and an empty
value, whitespace or a leading `-` is refused as an instrument fault.
