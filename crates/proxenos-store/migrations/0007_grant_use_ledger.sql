-- Migration 0007: grant use ledger
--
-- gortyn/phase-1 (grant plane; ADR 0029 decision 9). One table:
-- grant_use_ledger — the seat-local use-count ledger behind proxenos-grants'
-- `GrantLedger` seam (`SqliteGrantLedger` in proxenos-kernel). A grant with a
-- `use_count` is a budget; the spend is a single conditional upsert whose
-- rows_affected decides the winner, so exactly-one-allow holds under
-- concurrency and the count survives a daemon restart (a memory ledger
-- re-arms every spent budget on restart — the decision-9 defect class).
-- Ledgers are seat-local by construction: a grant names the seat it is valid
-- on, so the decrement question never crosses a machine.
--
-- Storage shape: one row per counted grant id, created lazily on first
-- spend. The row stores `spent`, never remaining — the limit arrives
-- per-call from the verified grant record, and a stored copy must never
-- outrank the signed one. first/last_used bracket the accounting tail at
-- fixed row width (the PRD's "last-use timestamps", plural).
--
-- expires_at_unix is the prune key ONLY — it never decides a spend (expiry
-- enforcement is the verify path's window check, upstream of the ledger).
-- Rows live while the grant is unexpired plus an accounting tail
-- (GRANT_LEDGER_ACCOUNTING_TAIL_SECS in proxenos-kernel); pruning is an
-- inherent method on the concrete ledger, never part of the verify seam.
--
-- Timestamps are INTEGER unix seconds — a deliberate divergence from the
-- RFC 3339 TEXT convention (0006 and earlier): these columns ARE the grant
-- format's `*_unix` fields (the frozen wire language carries unix seconds),
-- and the prune predicate is integer arithmetic. Operator-facing history
-- stays in audit_entries, which keeps RFC 3339.
--
-- At this migration's commit the table is reached only by tests and
-- SqliteGrantLedger; daemon wiring (the Kernel field, the prune sweep) is a
-- later chunk. Schema lands up front so the migration log stays monotonic,
-- matching 0003/0004/0005/0006.

CREATE TABLE grant_use_ledger (
    grant_id        TEXT PRIMARY KEY NOT NULL,  -- canonical grant id (<=128 bytes, format-enforced upstream)
    spent           INTEGER NOT NULL,           -- uses consumed on this seat
    expires_at_unix INTEGER NOT NULL,           -- prune key ONLY; never decides a spend
    first_used_unix INTEGER NOT NULL,           -- accounting tail: first draw
    last_used_unix  INTEGER NOT NULL            -- accounting tail: latest draw
);
