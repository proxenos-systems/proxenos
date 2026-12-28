# owed/release-readiness/t13/181 — A cancelled begin_with can leave a pooled connection inside a write transaction
> **Status:** Fixed
> **Kind:** defect
> **Severity:** medium
> **Owed-because:** cost
> **Blocking:** Before 1.0 (operator, 2026-12-21).
> **Filed:** 2026-12-22 — a live outage on the Mac seat, 2026-12-22 02:12Z to its restart
> **Fixed:** PR #1004 (2026-12-21) — shipped crates/proxenos-store/src/lib.rs::leaves_no_transaction; deviation candidate 3, which closes a connection left inside a transaction and does not stop a caller from dropping the begin, and which caller did so on 2026-12-21, if one did, is not known, and a BEGIN run as a plain query is not seen; pin proxenos-store::a_begin_dropped_before_it_returns_gives_the_write_lock_back; run 20261222-054532Z-22342-000000 MET 1/1; applies when always

## The gap

**What happened.** The Mac seat's proxd stopped writing to its database. The first write to fail had started waiting at about 02:12:43.8Z, and writes were still failing at 02:28:22Z, where the saved log ends. That log holds 339 "database is locked" lines and 28 "attempted to call begin_with at non-zero transaction depth". The second message means that the pool handed out a connection with a transaction still open. A restart ended it.

**The likely cause, read in sqlx 0.8.6 and not yet shown.** `begin_with("BEGIN IMMEDIATE")` waits twice: once for the BEGIN, then again in `lock_handle()` to check that a transaction is open. The `Transaction` guard, whose drop rolls back, is made only after both. If the caller's future is dropped in the second wait, the transaction stays open, holds the database's write lock, and goes back to the pool with its connection. sqlx's own rollback for a cancelled BEGIN covers only the first wait. All 10 production `begin_with` calls under `crates/` have this wait, and comments in `proxenos-audit` and `proxenos-capabilities` say that a dropped future cannot do this.

**Who drops such a future is not known.** One place that can: a live ssh relay (`dispatch/ssh.rs`) re-checks its capability after every revocation, inside a `select!` that drops the check when the stream ends, and a check appends an audit row through `begin_with`. An egress tunnel's re-check has the same shape. The log's last line before the first failed wait is an ssh stream closing, 02:12:43.808Z. That fits, and proves nothing.

**What a restart leaves.** Nothing at startup closes a session whose close failed. After this restart all 29 capabilities whose revoke had failed were still live, on 4 sessions with no client and no `closed_at`. Closing them is `owed/release-readiness/t13/10`'s startup sweep, not this item's.

**It happened three times that day** (Pacific); this is the first. The second was about three hours after the restart that ended the first, the third about ten minutes after the next restart. The third ended without a restart after about 22 minutes, which fits sqlx retiring a connection that is 30 minutes old. All three logs show the pool handing out a connection with a transaction still open. Which write was cancelled, if one was, is not known for any of them; `owed/release-readiness/t13/113` names a likely one.

## Bounds

While it lasts, no audit row, session or capability can be written, except by a statement that lands on the stuck connection. Such a statement reports success, and its write should be lost when the connection closes. 13 slow session deletes in the log report one row changed; that they ran there is an inference.

A leftover capability is of little use after a restart, by the code. `check` refuses a session-bound one to any other session, and a client cannot resume a session. The same user can still name it as the parent of a new capability, but that user's session can mint the same grant directly. A credential handle is checked under the session that made it, so one that has not expired can still be named in a new sandbox create by the same user. Before the restart it is worse: a sandbox that outlives its session is checked under the old session's id, so its egress and SSH agent keep working after a close that should have cut them.

**What it could have cost.** The failed writes in the logs were reported as errors. Others may have been lost without one. In a trial outside the repository, a single-statement write that ran on the stuck connection reported success and was gone once the connection closed. Whether that happened on the seat is not known. A write that begins a transaction, every audit entry among them, is refused on such a connection with an error.

## Candidate fix

The cause first: a test on a one-connection pool that drops `begin_with` in its second wait, and shows that the connection comes back inside a transaction. No fix is written before that test is red. Then one of these, not chosen yet:

1. Move to sqlx 0.9. Its `begin` makes the guard before it sends BEGIN, and has no second wait (read in 0.9.0). It needs Rust 1.94, and our stated minimum is 1.92.
2. One helper for every write transaction, which runs `begin_with` in a task of its own, so a dropped caller cannot cut it short. A `Transaction` nobody takes rolls back when it is dropped.
3. A pool hook that closes a connection released while still inside a transaction (`is_in_transaction`). It catches the leak whatever its cause, and cures none.

Not a fix: a longer busy timeout, or a retry. Both hide it.

**Shipped in PR #1004: candidate 3**, and its body lists the cited runs. The pool looks at each connection as it comes back. One that sqlx still counts as inside a transaction gets a ping, so that a rollback already queued runs. If it is still inside one, proxd logs a WARN and closes it, which rolls back what is open and frees the write lock. A test shows the cause: a `begin_with` dropped in its second wait leaves its connection inside a transaction. Candidate 1 was not taken: it needs Rust 1.94.

**What is left.** The write lock is held until the connection is back and closed, a few milliseconds in a trial. The check reads sqlx's own count, so it does not see a `BEGIN` run as a plain query; only tests do that on this pool. The pin can, in a rare run, pass on broken code; PR #1009 adds a test of the check with no timing in it.

*Dated note (2026-12-28):* since the move to sqlx 0.9 the pin named above no longer tests the check: sqlx rolls back a dropped `begin_with` by itself, so that test passes with or without the check. The check, which stays, is pinned by `proxenos-store::a_connection_given_back_inside_a_transaction_is_closed`.
