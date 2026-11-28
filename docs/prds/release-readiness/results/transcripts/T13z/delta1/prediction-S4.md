# Prediction S4 and its control (audit-refusal, #885 delta review), frozen before any run

Head: b9712689005686f5e18ace8fa922bb472ed5c9b3 (branch feat/audit-retired-kind-refusal, the delta
fix commit, unpushed), clean tree except the one patch under test. Ruled: rr-885-delta1-triage-1.
Pin: `append_or_log_logs_a_refused_retired_kind_with_its_own_text` (crates/proxenos-audit/src/sqlite.rs,
mod tests). Filter (both runs): `test(/(^|::)append_or_log_logs_a_refused_retired_kind_with_its_own_text$/)`,
suite `discriminate`, `--root` absolute.

- S4 (`S4-fold-refused-arm.patch`, sha256 4a7a4ae8ac92aab1ff2f0909a3e9d6181a6aa26e9ad28142df8fea27d2a8e1ca):
  removes `append_or_log`'s `Err(AuditError::RetiredKind(_))` arm (4 lines,
  crates/proxenos-audit/src/lib.rs), so a refused retired kind falls into the generic arm.
  lib.rs sha256: unspliced 1ee48c8422798315785acfc5c1ccfd643105c19682d684beeae67b055e3dd50d,
  spliced 113008fa1fd31c23a8ce9a9b79ac5b34f1bc0d033791fafbb87ab3d765cd8d67.
  Prediction: MET, 1 selected / 1 failed. The failing test is
  `sqlite::tests::append_or_log_logs_a_refused_retired_kind_with_its_own_text`; it panics at
  `crates/proxenos-audit/src/sqlite.rs:480:13` (the per-kind `assert!`; the line-count
  `assert_eq!` above it passes, two lines for two kinds), with the assertion text beginning
  `no REFUSED line at ERROR for mesh.a2a_requested:`, followed by the captured lines, each holding
  "audit append FAILED; record lost" and no REFUSED text.
- Control (no patch, the same filter): VIOLATED, 1 selected / 0 failed.

Any other outcome (zero selected, instrument_error, a different count, a different panic line or
assertion text) is not a proof and is a stop to the arbiter.
