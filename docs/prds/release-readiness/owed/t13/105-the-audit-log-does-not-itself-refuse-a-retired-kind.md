# owed/release-readiness/t13/105 — the audit log does not itself refuse a retired kind
> **Status:** Owed
> **Kind:** hardening
> **Owed-because:** cost
> **Filed:** 2026-11-27 — the stoa lane, from the local review round over its fixes; number assigned by the orchestrator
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
