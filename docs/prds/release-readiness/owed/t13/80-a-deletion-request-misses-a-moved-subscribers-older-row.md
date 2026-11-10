# owed/release-readiness/t13/80 — a deletion request misses a moved subscriber's older row

> **Status:** Owed
> **Kind:** defect
> **Severity:** medium
> **Owed-because:** later-phase
> **Blocking:** **Gate RELEASE**: before the first paid public App Store release, when the privacy
> text promises deletion on request for production records (operator ruling rr-owed-t13-80-1).
> Not a line before outside distribution: until the fix, a deletion request is done by hand
> ("Until the fix" below).
> **Filed:** 2026-11-09 — the rr-owed-t13-80 builder, from the operator's decision of 2026-11-09; number assigned by proxenos-cf

## The gap

`root delete <hash>` deletes the requested root's rows only. When a subscriber has moved their
Apple purchase from an earlier mesh root, the earlier root's row stays, and it still holds the
purchase's Apple id.

- **A move keeps the old row** (`ee/crates/proxenos-entitlementd/src/store.rs:910-924`). A
  rebind marks the prior root's row inactive, sets its `rail_subscription_id` to NULL and moves
  the Apple original transaction id to `superseded_rail_subscription_id`, to free the
  `UNIQUE(rail, rail_subscription_id)` slot. The row keeps its `current_period_end`. The new
  root gets a new row that holds the same id, so every row in a chain of moves carries one id.
- **Nothing changes the old row again.** Apple's notifications are matched on
  `rail_subscription_id`, which is NULL there. No code reads the superseded id outside the
  rebind write (`grep -rn superseded ee/crates/proxenos-entitlementd/src/`: the write, its
  doc comments and one test fixture).
- **The delete is by root** (`store.rs:1161-1203`). `delete_root_rows` selects and deletes
  `WHERE root_pub_hash = ?` (`:1176`, `:1190`). Its doc says "superseded rows included", which is
  true only of the requested root's own superseded rows. The entitlementd README's "Deleting a
  root's rows on request" says the same (`README.md:241-247`), and the CLI's help calls the
  command the answer to a deletion request (`main.rs:121-122`).
- **So a request for the person's current root leaves the older row** until the retention
  sweep deletes it (`owed/release-readiness/t13/67`). The sweep counts from that row's own
  period end, which the move froze: for a yearly plan moved soon after purchase, up to about a
  year and 180 days after the move.

## What the operator can see today

- `comp list` (`main.rs:597-611`) prints every row of every root: root hash, rail, status, end
  date and row id. It prints no current or superseded Apple id.
- `root delete <hash>` without `--yes` (`main.rs:654-666`) lists the requested root's rows only,
  with the same fields.
- So the older row reads as one more inactive `app_store` row under a root hash the request did
  not name. Nothing on the CLI links it to the requester; only a direct SQL read of the database
  file shows the shared id.

## Bounds

- It needs a move: a purchase rebound to another mesh root at least once. A subscriber who never
  moved has no row under another root, and `root delete` deletes all of theirs.
- Apple rail only. A comp row holds no Apple id.
- It predates #832 only in part: the kept row is the rebind's bookkeeping (byzantion/10.4), and
  #832 added `root delete` with its by-root scope and t13/67's rule, which bounds how long the
  kept row stays.
- **Design input for the fix: the key proof covers one root.** A request names a mesh by its root
  fingerprint and may be proved by a signed challenge from that root's key. Following the chain
  from a request on an OLDER root reaches the CURRENT root's row, which is usually live. Without
  `--include-live` the whole request refuses; with it, the delete ends the current mesh's paid
  relay entitlement, a root the request did not prove. The fix decides whether the chain is
  followed in both directions, and what the refusal tells the operator.

## Until the fix: a deletion request by hand

For an operator answering a deletion request on any entitlement host before the fix ships
(operator ruling rr-owed-t13-80-2). The beta hosts run builds from `release-readiness/beta-2`,
which has no `root delete` at all (at f83c5b85, its tip on 2026-11-09): its only delete is
`comp remove`, comp rows only (`store.rs:910-912` there). So today every deletion request on a beta host uses this
procedure. A host that has `root delete` uses it too, because `root delete` has this item's miss.

The entitlementd image has no `sqlite3` and no shell tooling
(`ee/crates/proxenos-entitlementd/Dockerfile:45-49`, the same on beta-2), so run it from the
host, with the host's `sqlite3`, against the database file on the service's volume. `<hash>` is the requested root's 64-hex fingerprint. Every row in a chain
of moves carries the same Apple id, so one level of matching reaches the whole chain.

First list what the delete will take:

```sql
WITH ids(i) AS (
  SELECT rail_subscription_id FROM subscriptions
   WHERE root_pub_hash = '<hash>' AND rail_subscription_id IS NOT NULL
  UNION SELECT superseded_rail_subscription_id FROM subscriptions
   WHERE root_pub_hash = '<hash>' AND superseded_rail_subscription_id IS NOT NULL)
SELECT id, root_pub_hash, rail, status, current_period_end FROM subscriptions
 WHERE root_pub_hash = '<hash>'
    OR (rail = 'app_store' AND (rail_subscription_id IN (SELECT i FROM ids)
                             OR superseded_rail_subscription_id IN (SELECT i FROM ids)));
```

Read every row it lists. A row under ANOTHER root hash whose status is `active` is another mesh's
current purchase, and deleting it ends that mesh's relay entitlement ("Bounds"). If one is
listed, stop: the request reaches another mesh's paid entitlement, and whether to delete it is
the operator's decision ("Bounds"). Otherwise delete and empty the write-ahead log:

```sql
PRAGMA secure_delete = ON;
WITH ids(i) AS (
  SELECT rail_subscription_id FROM subscriptions
   WHERE root_pub_hash = '<hash>' AND rail_subscription_id IS NOT NULL
  UNION SELECT superseded_rail_subscription_id FROM subscriptions
   WHERE root_pub_hash = '<hash>' AND superseded_rail_subscription_id IS NOT NULL)
DELETE FROM subscriptions
 WHERE root_pub_hash = '<hash>'
    OR (rail = 'app_store' AND (rail_subscription_id IN (SELECT i FROM ids)
                             OR superseded_rail_subscription_id IN (SELECT i FROM ids)));
PRAGMA wal_checkpoint(TRUNCATE);
```

- Measured (2026-11-09, sqlite 3.54.0, a scratch database built from the two migrations in WAL
  mode): one Apple id moved from root A to B to C, plus a comp row on C, another purchase and a
  comp row on A, and an unrelated root. A request for C listed and deleted C's two rows and the
  A and B chain rows (4); A's other purchase, A's comp row and the unrelated root stayed.
- Assumed, not tested: that writing from the host while the service runs is safe (WAL on a local
  volume), and that the checkpoint empties the log while the service holds the file open. If
  `wal_checkpoint` returns a busy first column, run it again, or with the service stopped.

## Candidate fix (unverified)

- `root delete` also deletes every row whose current or superseded Apple id equals one held by
  the rows it deletes, repeated until no new row joins, in the same `BEGIN IMMEDIATE`
  transaction. The `include_live` refusal judges the added rows too, and the listing without
  `--yes` shows them, marked as reached through the purchase.
- Test shape: a store table test that binds one transaction on root A, rebinds it to B, then to
  C. `delete_root_rows(C)` deletes the A, B and C rows; with C live and no `include_live` it
  refuses and deletes nothing; a request on A reaches C's live row and refuses; another root's
  rows (another id, a comp row) survive. A splice that drops the chain step turns the A-row
  assertion red (a panoptest `discriminate` run).
- The store doc's and the README's "superseded rows included" are corrected in the same PR.

See also `owed/release-readiness/t13/67`'s Fixed text (the 180-day rule and `root delete`).
