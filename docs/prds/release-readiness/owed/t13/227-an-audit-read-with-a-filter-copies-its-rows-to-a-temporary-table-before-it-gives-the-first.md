# owed/release-readiness/t13/227 — an audit read with a filter copies its rows to a temporary table before it gives the first

> **Status:** Fixed
> **Kind:** defect
> **Severity:** minor
> **Owed-because:** cost
> **Blocking:** None. Nothing is lost or wrong in the log; such a read is slow, and slower the longer the log.
> **Filed:** 2026-12-29 — the agent-instructions lane, from two red test steps on one Mac and a measurement on another
> **Fixed:** 11c10fbc3146dd7cacf82efae353e32aa186d8d0 (2026-12-30) — shipped crates/proxenos-audit/src/sqlite.rs::select; deviation each page of a filtered read still goes through all sequence numbers that the filter finds, and no test of the crate fails when the CROSS JOIN is a plain JOIN or when the outer order is left out; pin crates/proxenos-audit/src/sqlite.rs::no_filter_sorts_whole_entries; run 20261231-061342Z-92795-000000 MET 0/1; applies when an audit read filters by kind, user, session, task or sandbox

## The gap

`select` in `crates/proxenos-audit/src/sqlite.rs` reads one kind with `WHERE event_kind = ? ORDER BY sequence`. The index
on the kind does not give that order. So SQLite copies the rows of that kind, payloads included, into a temporary table
and sorts them before it gives the first one. If they do not fit into its cache, the table goes to the disk, and the
read waits for the disk. The filters by user, session, task and sandbox do the same; a read without a filter copies nothing.

A limit bounds the copy, but proxd's own is 10,000 rows (`MAX_QUERY_LIMIT`), and an answer's size in bytes is counted
only after the sort. So each answer to a client that names no limit can copy up to 10,001 rows and send a few.

Measured on 2026-12-29 with `handshake::an_audit_log_larger_than_a_frame_is_read_in_parts`, which reads 35 MiB back and
gives each answer 5 s, on a Mac with nothing else to do, a debug build, five runs in each state. Alone, and beside busy
processors: green, no answer over 343 ms. Beside eight programs that write and sync, with and without busy processors:
red ten times of ten, no first row in 5 s. Samples of nine of them show the query's thread writing for 98.8 % or more.

## Bounds

- That test went red twice on another Mac that day, about 00:50 and at 14:18 PST, both times beside other work. Those
  reds fit this cause. They are not shown to be it: nobody took a sample there.
- The plan, "USE TEMP B-TREE FOR ORDER BY", and the effect of a limit are those of the Mac's own SQLite 3.54.0 with the
  real table definition. The SQLite inside proxd was not asked. Its samples show an insert into a table that is not the
  write-ahead log.
- Whether a user notices it today is not measured. The rows that the app reads by kind are small.
- The test's 5 s stay: the red was right.
- 2026-12-30, with the fix: beside the same eight programs that write and sync, on the Mac of the measurement, the test
  was green five times of five. In between, the Mac's macOS had been updated, from 27.2.1 to 27.3.1, and other code had
  changed, the transport's among it. So this is a before and an after, and no proof of the cause. The SQLite inside
  proxd is now asked for its plan, by the test in the close line.

## Candidate fix

First ask proxd's own SQLite for its plan, in a test. Then one of:

1. Preferred: sort the sequence numbers alone, then fetch the rows one after the other. It needs no migration and
   serves every filter.
2. An index on the kind and the sequence, and one for each other filter, in a new migration. The rows then come in
   order.
