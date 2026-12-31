# owed/release-readiness/t13/194 — a dropped request can leave the entitlement service unable to write

> **Status:** Fixed
> **Kind:** defect
> **Severity:** medium
> **Owed-because:** later-phase
> **Blocking:** **Gate RELEASE**: before the first paid release (operator, 2026-12-21)
> **Filed:** 2026-12-22 — the arbiter, from proxd's database item; number assigned by the orchestrator
> **Fixed:** PR #1007 (2026-12-21) — shipped ee/crates/proxenos-entitlementd/src/store.rs::open; deviation the red test was first made through the router and not against the pool alone, and a pool test that needs no timing was added in review; pin ee/crates/proxenos-entitlementd/src/store.rs::a_connection_given_back_inside_a_transaction_is_closed; run 20261222-064640Z-83057-000000 MET 0/1; applies when always, on a host whose build holds the change

## The gap

`proxenos-entitlementd` starts each write transaction with sqlx 0.8.6's `begin_with("BEGIN IMMEDIATE")`. That call waits twice: once for the BEGIN, then once more to check that a transaction is open. The guard that rolls back when it is dropped is made only after both (`sqlx-sqlite/src/transaction.rs`, `begin`). If the caller goes away in the second wait, the connection returns to the pool with the transaction still open, and it holds the database's write lock. It is the same fault as proxd's own database item.

**Two of the four calls run inside a request.** They are `bind_app_store_transaction` (`POST /v1/subscribe`) and `apply_notification` (`POST /v1/appstore/notifications`). `main.rs` serves them with `axum::serve`, which runs one task per connection, and neither handler moves its work into a task of its own. So a client that disconnects at that moment should drop the write part way. That last step is a reading of the libraries, not a measurement. The other two calls are the retention sweep, in a task nobody drops, and `root delete`, in a process of its own.

**Shown in a test, at the close:** without the fix, a request dropped in the second wait left the next Apple notice answered 500.

## Bounds

- **What stopped:** every write, until that connection closed. A new purchase, a move to another mesh and every Apple notice answered 500 once the 5-second busy timeout had passed. The sweep and the operator's `comp` and `root` commands failed too.
- **What went on:** `/v1/voucher` only reads, so an entitled mesh kept getting vouchers until its stored period ended. A renewal, a refund or an expiry was not stored during the outage.
- **What healed it:** the connection's end. A restart did it at once. Without one, sqlx's pool closes a connection that has been idle for 10 minutes or is older than 30, so by reading, one stuck connection lasted about 40 minutes at most. Apple's first retry of a failed notice comes an hour after it, in production only. A caller who repeated the disconnect could start the next outage.
- **Who could cause it:** the caller must get past Apple's signature check, so it took a real purchase or a real notice, and a disconnect inside a very short window. How short is not measured. It has not been seen on this service.
- **An exception to "every write":** a statement that landed on the stuck connection could report success, and its write should have been lost when that connection closed. This is inferred, as in proxd's item.
- Nothing was exposed: no key, no subscriber data, no traffic.
- **What stays after the fix:** the lock is held until the dropped connection is back in the pool and closed. The check reads sqlx's own count, so it does not see a BEGIN run as a plain query; nothing in this service runs one on the pool.
- **Not tested:** that a client's disconnect drops the handler. Nothing was run on a live service.

## Candidate fix

Shipped as proposed. When a connection comes back to the pool, the service reads sqlx's count of open transactions. If it is not zero, it pings the connection, so that a queued rollback runs, and reads again. If it is still not zero, it logs one warning that names no statement, root or subscriber, and the pool closes the connection. That rolls the transaction back and frees the write lock.

Three tests pin it, each broken on purpose at the merged head; PR #1007 lists the runs. In a rare run the router test drops the request one wait too early and passes without the fix; the pin above has no such gap.

*Dated note (2026-12-28):* since the move to sqlx 0.9 the router test, `a_request_dropped_as_its_write_begins_leaves_the_service_writable`, no longer tests the check: sqlx rolls back a dropped `begin_with` by itself, so that test passes with or without the check. The check, which stays, is pinned by the test named in the Fixed line.

Not a fix: a longer busy timeout, or a retry. Both hide it.
