# owed/release-readiness/t13/152 — A round's proxenos-audit gate misses the audit tests' reads beyond the three docs

> **Status:** Owed
> **Kind:** limitation
> **Owed-because:** cost
> **Blocking:** None (operator, 2026-12-22)
> **Filed:** 2026-12-10 — #926's local review round, finding F4; number assigned by the orchestrator

## The gap

A docs review round that touches `CLAUDE.md`, `docs/architecture/invariants.md` or `docs/versioning.md`
runs `cargo nextest run -p proxenos-audit`, whose docs-currency tests read those three files. The same
crate's tests read much more than those three, and a round that changes one of the other files without
touching the three runs no `proxenos-audit` step. A round gated only by another crate's own nextest run
can therefore miss a break that CI's workspace run later turns red. Read at origin/main 3c603ea1, in
`crates/proxenos-audit/src/lib.rs`:

- `proto_audited_markers_match_registered_kinds` reads `proto/audit_events.proto` (the `// AUDITED:` markers);
- a reason-vocabulary drift check reads `crates/proxenos-ssh-agent-broker/tests/integration/driver_table.rs`;
- the `DenyReason` drift check and a local-only scrape read `crates/proxenos-grants/src/verify.rs`;
- `discriminant_enums_never_reach_a_log_line_through_debug` and `retired_audit_kinds_are_never_constructed` read every `.rs` file under `crates/`, comments included;
- `cargo_lock_windows_family_edges_are_consistent` reads `Cargo.lock`.

## Bounds

- The cost is a red CI run and a fix push, never a bad merge: `.github/workflows/ci.yml` runs on
  `pull_request` and `merge_group` (its preflight decides `run` for both), and its required `linux` job's
  `cargo nextest run --workspace` step runs these tests, so a PR's push and the merge queue both run them.
- Not fixed here: listing every read file in the review process's round step would drift as tests are
  added. Whether the round should run `proxenos-audit` on any change, derive the file list from the
  tests, or leave it to CI is open.
