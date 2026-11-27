# owed/release-readiness/t13/38 — The source-scan blanking helper misses raw C strings

> **Status:** Owed
> **Kind:** defect
> **Severity:** low
> **Owed-because:** cost
> **Blocking:** None: Nothing for a user or tester: a test-side scan helper would skip code only
> if a daemon file gains a `cr"…"` literal ahead of an offending call, and none has one
> (rr-owed-bulk-1117-1).
> **Filed:** 2026-10-30 — found by T13h's non-author verifier on #790, ruled by rr-audit-attribution-34; number reserved by proxenos-cf

## The gap

`code_only`, the helper in `crates/proxenos-daemon/src/grants/egress.rs`'s tests that blanks
comments and literals before a source scan, knows raw strings by `r` and `br` but not `cr`.
It reads `cr"\"` as an escaped quote, and blanks real code up to the next `"`.

`no_daemon_call_site_wraps_a_verdict_in_a_cancelling_combinator` still depends on it. That scan
is the tripwire for a verdict wrapped in a cancelling combinator, which can lose a spend's row
on a disconnect. Code hidden by a derailed blanking would not be scanned.

Measured against the scan T13h first wrote, which also used `code_only`: splice D4 at bed061ec,
a `cr"\"` string ahead of the offending call, passed every test
(`20261031-014718Z-22190-000000`, VIOLATED, 844 selected / 0 failed). T13h's later door scan reads
raw bytes and no longer uses the helper.

## Bounds

- **No daemon source uses `cr"` today** (the splice had to add one).
- **It takes a new literal of that form**, in a file the older scan reads, ahead of the code it
  would hide.

## Candidate fixes (unverified)

- **Teach `code_only` the `cr` and `cr#` prefixes,** with a row in
  `the_combinator_scan_reads_code_not_comments_or_literals`, proved by re-running D4's shape
  against the older scan.
