# owed/release-readiness/t13/227 — an audit read with a filter copies its rows to a temporary table before it gives the first

> **Status:** Owed
> **Kind:** defect
> **Severity:** minor
> **Owed-because:** cost
> **Blocking:** None. Nothing is lost or wrong in the log; such a read is slow, and slower the longer the log.
> **Filed:** 2026-12-29 — the agent-instructions lane, from two red test steps on one Mac and a measurement on another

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

## Candidate fix

First ask proxd's own SQLite for its plan, in a test. Then one of:

1. Preferred: sort the sequence numbers alone, then fetch the rows one after the other. It needs no migration and
   serves every filter.
2. An index on the kind and the sequence, and one for each other filter, in a new migration. The rows then come in
   order.
