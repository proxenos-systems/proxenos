# Predictions S2, S3 and the control (audit-refusal, #885 review round 1), frozen before any run

Head: 7c116dcff46c6e4c7d478e93066cf4415ebacab4 (branch feat/audit-retired-kind-refusal, pushed),
clean tree except the one patch under test. Ruled: rr-885-review1-triage-1 (plan A).
Pin: `retired_audit_kinds_are_never_constructed` (crates/proxenos-audit/src/lib.rs, mod tests).
Filter (every run): `test(/(^|::)retired_audit_kinds_are_never_constructed$/)`, suite
`discriminate`, `--root` absolute. One splice in the tree at a time; each reversed before the next.

- S2 (`S2-type-named-in-sqlite.patch`, sha256 636e69d1616afdb6cb9eb64beb584a9c907d29eb664256de4d9b3cf183775df0):
  adds one comment line, line 5 of crates/proxenos-audit/src/sqlite.rs:
  `// splice S2: MeshA2aServedPayload` (the type check).
  Prediction: MET, 1 selected / 1 failed. The failing test panics at
  `crates/proxenos-audit/src/lib.rs:2425:9` (the final `offenders.is_empty()` assert), with one
  offender: `<worktree>/crates/proxenos-audit/../proxenos-audit/src/sqlite.rs:5: names
  MeshA2aServedPayload, the RETIRED mesh.a2a_served, outside a decode; use MeshStoaServedPayload`.
- S3 (`S3-kind-quoted-in-sqlite.patch`, sha256 377643256f8f106688f04ef05187b444c9e5a05964b17641272b99b288dc9334):
  adds one comment line, line 5 of crates/proxenos-audit/src/sqlite.rs, quoting the retired kind
  mesh.a2a_served in double quotes (the literal check).
  Prediction: MET, 1 selected / 1 failed. Panics at `crates/proxenos-audit/src/lib.rs:2425:9`,
  with one offender: `<worktree>/crates/proxenos-audit/../proxenos-audit/src/sqlite.rs:5: spells
  the RETIRED kind mesh.a2a_served as a literal; build the row with build_event from
  MeshStoaServedPayload`.
- Control (no patch, the same filter): VIOLATED, 1 selected / 0 failed.

`<worktree>` stands for the worktree's absolute root. Any other outcome (zero selected,
instrument_error, a different count, a different panic line or offender) is not a proof and is a
stop to the arbiter.
