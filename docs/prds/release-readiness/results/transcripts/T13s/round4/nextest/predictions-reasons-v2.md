# t13/11 round 4: instantiate's refusal, and the seal before the snapshot, at 7cc3d2ea (commit 1, the two test changes)

Head: 7cc3d2ea85877c8bb5878a6b873bf092cf85ff40, commit 1, parent 68a3636c. It changes only session_seal_table.rs (sha256
f72b8714…), which is (a) + (b) below. No production Rust changed from main 024850cb; engine.rs blob 68fd0137.
No base patch. run_batch-v2.py runs every arm in a clean detached tree at this head.
Line numbers below are in session_seal_table.rs at this head.

## The two test changes
- (a) `a_sealed_session_mints_nothing_on_any_path` runs every row and collects each failure as
  `row {i} ({path:?}): {why}`. It fails ONCE, at the `assert!(failures.is_empty(), …)` at :240, with the message
  `{n} failing row(s):` and then one line per failing row. A passing table runs as before.
- (b) `a_close_whose_snapshot_read_fails_still_seals_its_session` (new):
  1. Renames `capabilities` to `capabilities_aside`, calls `revoke_session_capabilities(sealed)`, and restores the name.
  2. Asserts at :274 that the close returned `Err(CapabilityError::Storage(e))`, with `e` containing
     "no such table: capabilities". The session holds nothing, so the close's only query on `capabilities` is its
     snapshot, `list_by_session`. That read is the source of the Err.
  3. All mints come after the restore. First, an Issue mint for a LIVE session must land one row, which shows the
     table answers again. Any refusal below is then the seal's, not the store's.
  4. For Issue, IssueFromTemplate, Attenuate and Instantiate, in that order, each on the sealed session, asserts
     NotAuthorized at :315, then asserts that no row was written.

## Table rows (indices into TABLE; "refused" rows are the ones a seal must stop)
Refused rows: 0, 1, 2, 4 (Issue) · 6, 7, 8 (IssueFromTemplate) · 10, 11, 12, 14 (Attenuate) · 16 (Instantiate).
Rows 3, 5, 9, 13, 15 and 17 mint, and nothing in these splices touches them.

## Predicted rows
- ctl-caps-table: VIOLATED, 1 run / 1 passed / 0 failed. Unspliced, every refused row gets NotAuthorized and writes no
  row, and every minting row writes one.
- ctl-caps-snapshot: VIOLATED, 1 / 1 / 0. Unspliced, the seal lands before the snapshot, the Err is the snapshot's,
  the live mint lands, and all four paths refuse.
- t13-11-A.table (patch 282b63a5…, from batch1, unchanged). `sealed.insert(session);` becomes `let _ = session;`
  (engine.rs:606), so the close seals nothing.
  - MET, 1 / 0 / 1, first issue :240.
  - Names all 12 refused rows: 0, 1, 2, 4, 6, 7, 8, 10, 11, 12, 14, 16, each "refused NotAuthorized, got Ok(())".
    Nothing is sealed, so every path mints.
- t13-11-C.table (patch 7f911ec4…, from batch3/s8, unchanged). `issue_from_template` loses its `refuse_sealed`
  (engine.rs:340).
  - MET, 1 / 0 / 1, first issue :240.
  - Names rows 6, 7, 8 (IssueFromTemplate) and 16 (Instantiate, which mints through issue_from_template and has no
    check of its own), each "refused NotAuthorized, got Ok(())".
  - Issue and Attenuate keep their checks, so rows 0-4 and 10-14 pass.
  - This is the arm that proves instantiate's refusal. In the old table it went unseen, because row 6 failed first.
- t13-11-D.table (patch fca7d19b…, from batch3/s8, unchanged). `attenuate` loses its `refuse_sealed` (engine.rs:377).
  - MET, 1 / 0 / 1, first issue :240.
  - Names rows 10, 11, 12, 14, each "refused NotAuthorized, got Ok(())".
- t13-11-J.snapshot (patch 0e0567ea…, NEW). In `revoke_session_capabilities`, `sealed.insert(session);` moves from
  above `let session_caps = self.store.list_by_session(session).await?;` to below it (engine.rs:606-607).
  - MET, 1 / 0 / 1, first issue :315, message "Issue: the failed close left its session sealed, got Ok(())".
  - Why: the snapshot read fails, so `?` returns before the moved insert, and the session is never sealed. The Err
    assert at :274 still holds, because the Err is the same read's. The live mint still lands. The first sealed-session
    mint (Issue) then succeeds, and :315 panics.
  - Under the unspliced order the session is sealed before the read fails, so :315 holds (the control).

## Why the order is otherwise unobservable
Seal and snapshot both run under the close's write guard. No mint can run between them, so with a successful snapshot
read, seal-then-read and read-then-seal leave the same state. Only a failed read tells them apart. (b) pins that case
only, and the close text will say so.

## Run conditions
proxenos-capabilities is an in-process SQLite engine with no cfg gate on the module or the tests, so both run on the
Mac. None of these tests has a timing window. The go names the mac-dev QUIET class, and the batch uses it. Each splice
runs one test. Any DIFF, survivor or instrument_error is a stop for the operator, with no re-run and no re-splice.
