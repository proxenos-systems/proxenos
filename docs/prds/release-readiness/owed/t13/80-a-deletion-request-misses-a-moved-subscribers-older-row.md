# owed/release-readiness/t13/80 — a deletion request misses a moved subscriber's older row

> **Status:** Fixed
> **Kind:** defect
> **Severity:** medium
> **Owed-because:** later-phase
> **Blocking:** **Gate RELEASE**: before the first paid public App Store release, when the privacy
> text promises deletion on request for production records (operator ruling rr-owed-t13-80-1).
> Not a line before outside distribution: until the fix, a deletion request is done by hand
> ("Until the fix" below).
> **Filed:** 2026-11-09 — the rr-owed-t13-80 builder, from the operator's decision of 2026-11-09; number assigned by proxenos-cf
> **Fixed:** PR #1003 (2026-12-21) — shipped ee/crates/proxenos-entitlementd/src/store.rs::request_rows; deviation one level of matching in place of repeating until nothing joins, because each row holds exactly one Apple id, and another root's row needs its own second flag for as long as it is marked active (rr-entitlement-delete-1, rr-entitlement-delete-2); pin ee/crates/proxenos-entitlementd/tests/retention.rs::a_deletion_request_takes_every_row_of_a_moved_purchase; run 20261222-045236Z-64988-000000 MET 0/1; applies when always, on a host whose build holds the change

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

## Until the fix, and in one case after it: a deletion request by hand

For an operator answering a deletion request (operator ruling rr-owed-t13-80-2), in two cases:

- The host's build is older than this item's fix. It has no `root delete`, or one that misses the
  rows under other roots: its `root delete --help` does not list `--include-other-root-live`.
- The build has the fix, and only the named root's rows are to go while another root's row is
  still marked `active`. `root delete` deletes all the rows it lists or none.

In every other case, use `root delete`.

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

**Some rows are the operator's decision.** Two tests, as in `root delete`:

- Under the requested root, go by `live`. It is 1 for a row that entitles now (the store's
  `active_at`, the CLI's `LIVE`). Deleting an App Store row cancels nothing at Apple: Apple keeps
  billing, the mesh loses its relay entitlement, and the row comes back when the phone next
  presents the purchase. A comp row comes back only by `comp add`. `root delete` asks for
  `--include-live` here.
- Under another root, go by `status`, whatever `live` says. A row marked `active` there is another
  mesh's purchase, which the request did not prove ("Bounds"). `live` is 0 once its period has
  ended, but Apple may have renewed it with the notice still on its way, and that notice does
  nothing once the row is gone. `root delete` asks for `--include-other-root-live` here (operator
  ruling rr-entitlement-delete-2).

**The delete names the ids the operator kept from the listing**, nothing else:

```sql
PRAGMA secure_delete = ON;
DELETE FROM subscriptions WHERE id IN (<ids>);
PRAGMA wal_checkpoint(TRUNCATE);
```

**Deleting only the named root's rows hides the others.** The rows under other roots are found
only through the Apple ids that the named root's own rows hold. Once those rows are gone, by hand
or by the sweep, a later request for that root no longer finds the others. So decide on every
listed row before the first delete.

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

## At the close (2026-12-21)

- **What shipped.** `root delete <hash>` lists and deletes the root's rows and every `app_store` row under another root that holds the same Apple purchase, from any root in the chain. The rows are found, judged and deleted in one transaction. `--include-live` covers the named root's rows that entitle now. `--include-other-root-live` covers rows under other roots that are still marked active, whatever their end date. If a row needs a flag that was not given, nothing is deleted.
- **The other pins,** all in `tests/retention.rs`, each run at 95d08a132dedf106842b8de12f3431d6319b8d33 with one splice, MET 0/1, beside a control of six tests (`20261222-045222Z-49404-000000`, VIOLATED 6/0):

| What the splice breaks | Test | Run |
|---|---|---|
| another root's row is not matched on its superseded id | `a_deletion_request_takes_every_row_of_a_moved_purchase` | `20261222-045244Z-69775-000000` |
| the named root's superseded ids are not followed | the same | `20261222-045250Z-75043-000000` |
| another root's row is not matched on its current id | the same | `20261222-045255Z-79580-000000` |
| the named root's current ids are not followed | the same | `20261222-045304Z-88817-000000` |
| a move does not keep the id on the row it leaves | `a_moved_purchase_leaves_one_apple_id_on_each_row` | `20261222-045312Z-95725-000000` |
| `--include-live` also covers other roots' rows | `each_permission_covers_only_its_own_rows` | `20261222-045319Z-2739-000000` |
| `--include-other-root-live` also covers this root's rows | the same | `20261222-045325Z-8372-000000` |
| other roots' active rows are never counted | the same | `20261222-045331Z-14237-000000` |
| another root's row counts only while it entitles | the same | `20261222-045338Z-20972-000000` |
| this root's ended row, still marked active, needs a flag | the same | `20261222-045345Z-28398-000000` |
| another root's inactive row needs the flag | the same | `20261222-045351Z-36729-000000` |
| the listing shows the named root's rows only | `the_root_delete_command_keeps_another_mesh_behind_its_own_flag` | `20261222-045357Z-47332-000000` |
| the refusal names a flag that is not needed | the same | `20261222-045403Z-56325-000000` |
| the refusal does not say how to delete only this root's rows | the same | `20261222-045407Z-59963-000000` |
| the refusal does not say what that leaves behind | the same | `20261222-045410Z-63558-000000` |
| the listing does not mark an ended row that is still active | `the_root_delete_command_asks_for_a_row_still_marked_active` | `20261222-045413Z-67958-000000` |

- **What it changes of t13/67's close.** That close says that `root delete <hash>` deletes one root's rows, and that `--include-live` is the one flag a live row needs. It now also deletes the rows under other roots that hold the same Apple purchase, and such a row, while it is marked active, needs `--include-other-root-live`. The refusal for the named root's own live rows is unchanged. t13/67's test for it, `root_delete_refuses_a_live_row_without_the_flag`, is replaced by `each_permission_covers_only_its_own_rows`, and its splice E6 was cut again and turned both tests red (`20261222-045416Z-72744-000000` and, on `the_root_delete_command_lists_then_refuses_then_deletes`, `20261222-045421Z-79353-000000`, each MET 0/1).
- **Accepted (operator, 2026-12-21).** Another root's inactive row goes without a flag, and the purchase's count of moves between meshes goes with it. If the purchase is presented again, Apple is asked whether it is live, and the count starts at zero. At most that is three more moves in one paid period.
- **Not tested.** A deletion on a real host, and the by-hand procedure on one.
