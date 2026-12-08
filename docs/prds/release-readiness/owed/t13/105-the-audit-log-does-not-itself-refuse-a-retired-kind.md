# owed/release-readiness/t13/105 — the audit log does not itself refuse a retired kind
> **Status:** Fixed
> **Kind:** hardening
> **Owed-because:** cost
> **Filed:** 2026-11-27 — the stoa lane, from the local review round over its fixes; number assigned by the orchestrator
> **Fixed:** a12f81f4 (2026-11-27) — `SqliteAuditLog::append` refuses an event whose kind is in
> the new `RETIRED_KINDS` list with the new `AuditError::RetiredKind`, before it takes the write
> lock or opens the transaction, so nothing is written and no sequence number is used; `query`
> and `verify_chain` are unchanged, so a stored row of a retired kind still reads and verifies.
> The source scan `retired_audit_kinds_are_never_constructed` stays as the early warning, its
> kinds now read from `RETIRED_KINDS`. The phase-1 `AuditError` listing, the invariant and the
> agent guide's checklist line state the refusal (rr-retired-kind-texts-1). Pinned by
> `append_refuses_a_retired_kind_and_leaves_the_chain_unchanged`, proved to discriminate at
> a12f81f4 (record T13z): splice S1 (`9bac9a3a025d4ac9`, the refusal's `if` removed) discriminate
> `20261127-231625Z-4604-000000` MET, 1 selected / 1 failed; control
> `20261127-231643Z-5427-000000` VIOLATED, 1 selected / 0 failed. Two of its siblings,
> `append_or_log_on_a_retired_kind_writes_nothing` and
> `a_stored_retired_kind_row_still_reads_and_verifies`, are not spliced. Not here: a test fake
> that implements `AuditLog` without the log behind it does not refuse. Deviations: two, each
> ruled in review: `append_or_log` gained its own text for a refused retired kind, and the
> scan's doc no longer calls it frozen.
> **Blocking:** None (the operator's ruling rr-arb203-answered-1, 2026-11-27): not a release gate.

A retired audit kind stays registered and counted, so rows that carry it still decode, and no
code path writes it (owed t13/104 retired `mesh.a2a_requested` and `mesh.a2a_served`). The one
check of that rule is a source scan, the test `retired_audit_kinds_are_never_constructed`
(`crates/proxenos-audit/src/lib.rs:2280`). It reads source text and fails at authoring time,
never at run time. It has these known limits:

- Its type check skips the audit crate's own `lib.rs`. That file names the retired payload
  types for their `impl AuditPayload` lines, and a line there that builds a retired payload
  outside its test module passes the scan.
- A kind computed at run time (`format!`, a concatenation) is not caught. `AuditEvent.kind` is
  a public field, and the log's write step, `SqliteAuditLog::append`
  (`crates/proxenos-audit/src/sqlite.rs:131-132`), does not check it.
- It reads `.rs` files under `crates/` only, so source outside it is not covered
  (rr-stoa-guard-gap-1).

What is owed: the audit log's write step refuses an event whose kind is retired, so that no
path writes one, whatever the source looks like. It is its own change, with its own review.
