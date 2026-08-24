# future/0101 — panoptest gate forms cannot sweep feature-gated crates

> **Status:** Open
> **Kind:** limitation
> **Blocking:** Not blocking. Found 2026-08-23 (gortyn/2.1, the first
> mutation sweep ever aimed at `proxenos-mesh`): the `integrity-file` /
> `integrity-crate` / `integrity-diff` GATES hardcode the featureless
> mutants suites, and cargo-mutants builds and tests the MUTATED PACKAGE
> with its default features — so a crate whose code is entirely
> feature-gated with `default = []` (proxenos-mesh is the type specimen:
> everything behind `mesh`) fails the unmutated baseline with zero tests
> (`InstrumentError(baseline_failed)`, exit 4). The instrument refuses
> honestly rather than lying, but no registered GATE can measure such a
> crate. Two dead ends, recorded so they are not re-walked:
> `--test-workspace=true` (the `mutants-file-workspace` suite) does not
> help — cargo-mutants 27.1.0 still ran the baseline `--package=
> proxenos-mesh@0.24.1`, and the mutated-package BUILD stays feature-empty
> regardless, leaving every mutant in cfg'd-out code; and workspace test
> scope would be ~17× slower per mutant than the in-crate suite anyway.
> **The shipped half:** suite `mutants-file-features` (panoptest.toml,
> gortyn/2.1) passes `--features {features}` through, and package scope is
> then both correct and cheap (the mesh crate's own tests are where its
> pins live). What remains open is the GATE form: `integrity-file` cannot
> take an optional features param today (a gate's parameters are the union
> of its members' and members run sequentially), so a feature-gated crate
> is swept by running `verify` + `mutants-file-features` as two calls
> instead of one gate.
> **Trigger:** the next feature-gated default-empty crate that needs an
> integrity GATE run (or panoptest growing optional/defaulted gate
> params, which would let one `integrity-file-features` gate close this).

## Shape of the fix

Either of:

- an `integrity-file-features` gate (`warm-macos`, `workspace-tests`,
  `mutants-file-features`) — cheap, mirrors the existing registry style,
  costs one more named gate;
- panoptest optional gate params with defaults, letting the existing
  `integrity-file` accept `features` and pass it through only when given —
  cleaner, but an upstream panoptest feature, not a registry edit.

Either way the consumer-side rule stays what the `testing` skill already
says: `instrument_error` is never a survivor class — a `baseline_failed`
on a feature-gated crate means "the instrument did not measure", and the
answer is the features-aware suite, never `--no-tests` styles of
suppression.
