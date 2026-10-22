# owed/gortyn/phase-8/03 — the policy for a failed audit append
> **Status:** Owed
> **Kind:** design-input
> **Owed-because:** fix-optimization
> **Filed:** 2026-10-22 — gortyn/8.5, from a side review in #676's narrowed round (ruled 2026-10-16), numbered by the release-readiness coordinator

## The gap

`AuditLogExt::append_or_log` (`crates/proxenos-audit/src/lib.rs`) logs a failed append at ERROR
("audit append FAILED; record lost") and moves on. That is the policy at every best-effort site
(38 calls outside tests on the phase-8 tree), and the row is lost for good.

The case the review found: the grant-set install gate remembers a set that does not decode, fails
verification or is a rollback by its bytes, whether or not its `grant.set_rejected` row landed. A
lost row is therefore never retried. The refusal itself holds. #676's `34b57811` fixed the narrower
case for the unread-file and custody rows only: a row that does not land does not spend the budget
(`grants::install::audit_rejection`).

What is owed is not that one site. It is the decision for every `append_or_log` caller: which rows
must be retried, which must fail their operation (the fail-closed `append` callers already do), and
which may stay best-effort with the ERROR line. Recorded as a stated residual in
`phase-8-code-security-review.md` §The Astra pass (the residual list).

Bounds: the operation's outcome never depends on the row. A lost row is an attribution gap on the
chain, logged at ERROR on the seat.
