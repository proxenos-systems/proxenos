# owed/release-readiness/t13/87 — agora's `events_jsonl` doc comment says only slot-attributed events trace at debug

> **Status:** Fixed
> **Kind:** defect
> **Severity:** low
> **Owed-because:** cost
> **Blocking:** Nothing. Fixed in the next PR that touches `crates/proxenos-agora` on
> `release-readiness/beta-2`, else before beta-2 merges into `main`.
> **Filed:** 2026-11-15 — proxenos-cf, from rr-arbiter-session's reading during W2's relay-journal
> measurement (2026-11-12); number assigned by proxenos-cf
> **Fixed:** PR #1001 (2026-12-21) — shipped crates/proxenos-agora/src/config.rs::events_jsonl; deviation the module comment of events.rs, which did not mention the journal's field allow-list, is corrected too; pin none the change is to comments only, so no test can tell the old text from the new; run none; applies when always

## The gap

On beta-2 (`bcd2b08d`), the doc comment on `events_jsonl` (`crates/proxenos-agora/src/config.rs:40-49`)
says that slot-attributed events (the ones carrying a tenant `root_pub_hash`) trace at `debug`, so
the default `info` filter keeps them off the journal. That describes the code before `future/0188`.
Since then EVERY access line traces at `debug`, slot or no slot (`crates/proxenos-agora/src/events.rs:87-104`):
a slot-less line still names a device's endpoint id. And the journal's field allow-list
(`crates/proxenos-agora/src/logging.rs`, `JOURNAL_FIELDS`) drops `endpoint_id`, `slot` and
`connection_id` at every level, so widening `RUST_LOG` to `debug` does not put them in the journal.
Comment only; no behaviour is wrong.

## What is owed

The comment says, after the fix: every access line traces at `debug` (`future/0188`); the journal's
field allow-list drops device ids even at `debug`; and the JSONL sink, when set, records them, so a
strict-ZDR deployment leaves it unset or ships it off-box.
