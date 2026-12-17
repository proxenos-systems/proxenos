# Prediction S1 (audit-refusal), frozen before any splice run

Splice S1 (`S1-drop-retired-refusal.patch`): in
`crates/proxenos-audit/src/sqlite.rs`, `SqliteAuditLog::append`, delete the refusal's
`if RETIRED_KINDS.contains(&event.kind.as_str()) { return Err(AuditError::RetiredKind(event.kind)); }`
block (and its two comment lines). Nothing else changes; the crate still builds.

Head: the feat(audit) commit on feat/audit-retired-kind-refusal (a real branch commit),
clean tree except the patch.

Filter (both runs):
`test(/(^|::)append_refuses_a_retired_kind_and_leaves_the_chain_unchanged$/)`, package
proxenos-audit's tests via the workspace `discriminate` suite, `--root` absolute.

- Splice run (`panoptest run discriminate`): MET, 1 selected / 1 failed. The failing test
  is `sqlite::tests::append_refuses_a_retired_kind_and_leaves_the_chain_unchanged`
  (its `unwrap_err()` on the first retired kind panics: the append succeeds).
- Control (same filter, patch reversed): VIOLATED, 1 selected / 0 failed.

Any other outcome (zero selected, instrument_error, a different count) is NOT a proof and
is reported as it reads.
