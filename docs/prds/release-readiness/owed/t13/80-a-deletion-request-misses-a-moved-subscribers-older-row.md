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
  `rail_subscription_id`, which is NULL there. No code changes a row by its superseded id:
  `grep -rn superseded ee/crates/proxenos-entitlementd/src/` finds the rebind's write (`:916`),
  doc comments (`:715`, `:912`, `:1161`), the column list and the struct field that carry it
  (`:28`, `:117`), the row mapping that reads it into that field (`:1295`), and one test
  fixture (`appstore/fold.rs:358`); no query matches on it.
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
`comp remove`, comp rows only (`store.rs:910-912` there). So today every deletion request on a
beta host uses this procedure. A host that has `root delete` uses it too, because `root delete`
has this item's miss.

**Which rows.** The requested root's rows, plus every `app_store` row whose
`rail_subscription_id` or `superseded_rail_subscription_id` equals an Apple id those rows hold.
Every row in a chain of moves carries the same Apple id, so one level of matching reaches the
whole chain.

**The listing.** `<hash>` is the root's fingerprint as the store holds it: 64 characters, `0-9`
and lowercase `a-f` (`comp.rs` `normalize_hash_hex`). A wrong hash lists nothing, so an empty
listing proves nothing until the hash is checked. The hash is set once:

```sql
.parameter set @h '<hash>'
WITH ids(i) AS (
  SELECT rail_subscription_id FROM subscriptions
   WHERE root_pub_hash = @h AND rail_subscription_id IS NOT NULL
  UNION SELECT superseded_rail_subscription_id FROM subscriptions
   WHERE root_pub_hash = @h AND superseded_rail_subscription_id IS NOT NULL)
SELECT id, root_pub_hash, rail, status, current_period_end,
       status = 'active' AND (current_period_end IS NULL
         OR CAST(strftime('%s', 'now') AS INTEGER) < current_period_end) AS live
  FROM subscriptions
 WHERE root_pub_hash = @h
    OR (rail = 'app_store' AND (rail_subscription_id IN (SELECT i FROM ids)
                             OR superseded_rail_subscription_id IN (SELECT i FROM ids)));
```

**Live rows are the operator's decision.** `live` is 1 for a row that entitles now (the store's
`active_at`, the CLI's `LIVE`). Under another root hash, it is another mesh's current purchase:
deleting it ends that mesh's paid relay entitlement, a root the request did not prove ("Bounds").
Under the requested root, deleting an App Store row cancels nothing at Apple: Apple keeps
billing, the mesh loses its relay entitlement, and the row comes back when the phone next
presents the purchase; a comp row comes back only by `comp add`. These are `root delete`'s
reasons for refusing a live row without `--include-live`.

**The delete names the ids the operator kept from the listing**, nothing else:

```sql
PRAGMA secure_delete = ON;
DELETE FROM subscriptions WHERE id IN (<ids>);
PRAGMA wal_checkpoint(TRUNCATE);
```

The checkpoint's first column must read 0; anything else means a reader still held the log,
which may still hold the deleted rows' earlier bytes (the CLI's `WAL_NOT_EMPTIED` case,
`main.rs:627`): run it again once nothing else has the file open.

- Measured (2026-11-09, sqlite 3.54.0, a scratch database built from the two migrations in WAL
  mode, no service): the listing and the delete above, on an A→B→C chain with C live, comp rows
  on A and C, another purchase on A and an unrelated root. The listing showed C's two rows
  (`live` 1) and the A and B chain rows (`live` 0); deleting the four listed ids left the other
  three rows; the checkpoint read `0|0|0`.
- **Not covered, untested:** how to reach the database file on a host. The image has no
  `sqlite3` (it installs nothing beyond CA certificates,
  `ee/crates/proxenos-entitlementd/Dockerfile:45-49`, the same on beta-2), so the file is opened
  from outside the container. Stop the service first,
  so nothing writes between the listing and the delete, and leave no file beside the database
  that the service's uid (10001) cannot open. The commands for both depend on the host and its
  Docker setup.
- **Reaching the file, rehearsed (2026-11-10, read only, on a copy; the service was not stopped):**
  as root on the beta entitlement host, the database is in the Docker volume's directory (its
  mountpoint from `docker volume inspect <volume>`): `entitlement.db`, with `-wal` and `-shm`,
  owned by uid 10001, gid 999, mode 0644. Debian 13's cloud image has no `sqlite3` CLI; Python 3's
  built-in `sqlite3` module (SQLite 3.46.1) ran the listing above unchanged, with `@h` bound as a
  query parameter in place of `.parameter set`. The database and its `-wal` were copied with
  `cp -p` into a root-only directory (the copy's hash equal to the live file's), listed there, and
  the copy then shredded and its directory removed. The listing read the real schema, both Apple
  id columns present, and returned no rows (the table was empty), so it shows how the file is
  reached, not that the match works. A real deletion still stops the service first, and the
  delete itself on a host stays untested.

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
