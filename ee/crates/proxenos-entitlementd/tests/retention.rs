// SPDX-License-Identifier: LicenseRef-Proxenos-Commercial
// Copyright 2026 Proxenos Systems PBC

//! Retention (owed/release-readiness/t13/67): the rule's table, the sweep
//! through the real store, the bytes a delete leaves in the files, and the
//! operator's delete-by-root.

use std::path::Path;

use proxenos_entitlementd::appstore::fold::{NotificationEvent, RowMutation};
use proxenos_entitlementd::appstore::model::{NotificationPayload, TransactionPayload};
use proxenos_entitlementd::store::{
    self, FirstBindLiveness, RETENTION_AFTER_PERIOD_END_SECS, Rail, Retention, RootDelete,
    SqliteSubscriptionRepo, SubscriptionStatus, SweepOutcome, retention,
};

const END: i64 = 1_800_000_000;
const DEADLINE: i64 = END + RETENTION_AFTER_PERIOD_END_SECS;

async fn temp_repo() -> (tempfile::TempDir, SqliteSubscriptionRepo) {
    let dir = tempfile::TempDir::new().expect("tempdir");
    let pool = store::open(&dir.path().join("test.db"))
        .await
        .expect("open store");
    (dir, SqliteSubscriptionRepo::new(pool))
}

fn root(tag: char) -> String {
    tag.to_string().repeat(64)
}

/// A first bind of `txn` to `root`, its period ending at `period_end`.
async fn bind(repo: &SqliteSubscriptionRepo, root: &str, txn: &str, period_end: i64) -> i64 {
    match repo
        .bind_app_store_transaction(
            root,
            txn,
            "systems.proxenos.relay.yearly",
            "Production",
            Some(period_end),
            1_000,
            1_000,
            FirstBindLiveness::Confirmed,
        )
        .await
        .expect("bind")
    {
        store::BindOutcome::Created { id, .. } => id,
        other => panic!("expected a create, got {other:?}"),
    }
}

async fn set_inactive(repo: &SqliteSubscriptionRepo, id: i64) {
    sqlx::query("UPDATE subscriptions SET status = 'inactive' WHERE id = ?")
        .bind(id)
        .execute(repo.pool())
        .await
        .expect("deactivate");
}

async fn ids(repo: &SqliteSubscriptionRepo) -> Vec<i64> {
    repo.list_all()
        .await
        .expect("list")
        .iter()
        .map(|row| row.id)
        .collect()
}

/// The rule, one row per case. The number is spelled out once here so a change
/// to the constant is a change to this table too.
#[test]
fn the_retention_rule_table() {
    use Rail::{AppStore, Comp};
    use SubscriptionStatus::{Active, Inactive};

    assert_eq!(RETENTION_AFTER_PERIOD_END_SECS, 15_552_000, "180 days");

    // Apple's stamps are milliseconds. IN: the newest artifact was signed
    // inside the period. AT and AFTER: signed at or after its end.
    const IN: Option<i64> = Some(END * 1000 - 1);
    const AT: Option<i64> = Some(END * 1000);
    const AFTER: Option<i64> = Some(END * 1000 + 1);

    #[rustfmt::skip]
    let table = [
        // An ended purchase row: kept to the last second, deleted at the deadline.
        (AppStore, Inactive, Some(END), AFTER, DEADLINE - 1, Retention::Keep),
        (AppStore, Inactive, Some(END), AFTER, DEADLINE,     Retention::Delete),
        (AppStore, Inactive, Some(END), AFTER, i64::MAX,     Retention::Delete),
        // Still live, or only just ended.
        (AppStore, Active,   Some(END), IN,    END - 1,      Retention::Keep),
        (AppStore, Inactive, Some(END), AFTER, END,          Retention::Keep),
        // Due by the clock, marked active, and nothing Apple signed is dated
        // at or after the period end: held, never deleted, at any clock.
        (AppStore, Active,   Some(END), IN,    DEADLINE,     Retention::HeldStillActive),
        (AppStore, Active,   Some(END), IN,    i64::MAX,     Retention::HeldStillActive),
        (AppStore, Active,   Some(END), IN,    DEADLINE - 1, Retention::Keep),
        (AppStore, Active,   Some(END), None,  DEADLINE,     Retention::HeldStillActive),
        // Marked active again, but Apple signed something at or after the
        // period end and the period did not move: ended by Apple's clock.
        (AppStore, Active,   Some(END), AT,    DEADLINE,     Retention::Delete),
        (AppStore, Active,   Some(END), AFTER, DEADLINE,     Retention::Delete),
        (AppStore, Active,   Some(END), AFTER, DEADLINE - 1, Retention::Keep),
        // A real one: the recorded sandbox `transaction-1785978145578.jws` is
        // signed 109 s after the EXPIRED that precedes it and 116 s after its
        // own `expiresDate` (1785978029000), with no `revocationDate`.
        (AppStore, Active,   Some(1_785_978_029), Some(1_785_978_145_578),
            1_785_978_029 + RETENTION_AFTER_PERIOD_END_SECS, Retention::Delete),
        // An inactive row is deleted whatever its stamp says.
        (AppStore, Inactive, Some(END), IN,    DEADLINE,     Retention::Delete),
        (AppStore, Inactive, Some(END), None,  DEADLINE,     Retention::Delete),
        // A dated comp grant takes the same rule; it has no inactive state
        // and no stamp, and is never held.
        (Comp,     Active,   Some(END), None,  DEADLINE - 1, Retention::Keep),
        (Comp,     Active,   Some(END), None,  DEADLINE,     Retention::Delete),
        // No period end: never due, whatever the clock or the status. The
        // open-ended comp grant is the one shape that is written.
        (Comp,     Active,   None,      None,  i64::MAX,     Retention::Keep),
        (AppStore, Inactive, None,      AFTER, i64::MAX,     Retention::Keep),
        // A period end too large to add 180 days to is never due.
        (AppStore, Inactive, Some(i64::MAX), None, i64::MAX, Retention::Keep),
        // A period end before the epoch still follows the arithmetic, and its
        // stamp comparison floors toward the earlier second.
        (Comp,     Active,   Some(-RETENTION_AFTER_PERIOD_END_SECS), None, 0,  Retention::Delete),
        (Comp,     Active,   Some(-RETENTION_AFTER_PERIOD_END_SECS), None, -1, Retention::Keep),
        (AppStore, Active,   Some(-10), Some(-10_001), -10 + RETENTION_AFTER_PERIOD_END_SECS, Retention::HeldStillActive),
        (AppStore, Active,   Some(-10), Some(-10_000), -10 + RETENTION_AFTER_PERIOD_END_SECS, Retention::Delete),
    ];
    for (rail, status, period_end, stamp, now, expected) in table {
        assert_eq!(
            retention(rail, status, period_end, stamp, now),
            expected,
            "{rail:?} {status:?} end {period_end:?} stamp {stamp:?} at {now}"
        );
    }
}

/// The sweep applies the rule to every row, on both rails, and leaves the rest.
#[tokio::test]
async fn the_sweep_deletes_only_rows_past_their_deadline() {
    let (_dir, repo) = temp_repo().await;
    let ended = bind(&repo, &root('a'), "txn-ended", END).await;
    set_inactive(&repo, ended).await;
    let recent = bind(&repo, &root('b'), "txn-recent", END + 1).await;
    set_inactive(&repo, recent).await;
    let never_ended = bind(&repo, &root('c'), "txn-never-ended", END).await;
    let comp_ended = repo
        .insert_comp(&root('d'), Some(END), 1_000)
        .await
        .expect("comp");
    let comp_open = repo
        .insert_comp(&root('e'), None, 1_000)
        .await
        .expect("comp");

    // One second early: nothing goes, and nothing is held either.
    let early = repo.sweep_ended_rows(DEADLINE - 1).await.expect("sweep");
    assert_eq!(
        early,
        SweepOutcome {
            wal_truncated: true,
            ..SweepOutcome::default()
        }
    );
    assert_eq!(ids(&repo).await.len(), 5);

    let outcome = repo.sweep_ended_rows(DEADLINE).await.expect("sweep");
    assert_eq!(
        outcome,
        SweepOutcome {
            deleted_app_store: 1,
            deleted_comp: 1,
            held_still_active: 1,
            wal_truncated: true,
        }
    );
    let mut left = ids(&repo).await;
    left.sort_unstable();
    assert_eq!(left, vec![recent, never_ended, comp_open]);
    assert!(!left.contains(&ended) && !left.contains(&comp_ended));

    // A second sweep at the same instant finds nothing more to delete.
    let again = repo.sweep_ended_rows(DEADLINE).await.expect("sweep");
    assert_eq!((again.deleted_app_store, again.deleted_comp), (0, 0));
    assert_eq!(again.held_still_active, 1);
}

/// A host clock far in the future deletes no row Apple never ended: a live
/// subscriber's row (signed inside its period) is still there afterwards.
#[tokio::test]
async fn a_far_future_clock_cannot_delete_a_row_nothing_ended() {
    let (_dir, repo) = temp_repo().await;
    let live = bind(&repo, &root('a'), "txn-live", END).await;

    let outcome = repo.sweep_ended_rows(i64::MAX).await.expect("sweep");
    assert_eq!(outcome.deleted_app_store, 0);
    assert_eq!(outcome.held_still_active, 1);
    assert_eq!(ids(&repo).await, vec![live]);
}

fn contains(haystack: &[u8], needle: &str) -> bool {
    haystack
        .windows(needle.len())
        .any(|window| window == needle.as_bytes())
}

/// Every byte of the database file and its write-ahead log.
fn store_bytes(db: &Path) -> Vec<u8> {
    let mut bytes = std::fs::read(db).expect("read the database file");
    let mut wal = db.as_os_str().to_owned();
    wal.push("-wal");
    // An emptied log may be a zero-length file or absent; both hold nothing.
    bytes.extend(std::fs::read(wal).unwrap_or_default());
    bytes
}

/// A swept row leaves no trace in the store's files: neither its root hash nor
/// its transaction id is in the database file or the write-ahead log.
///
/// Both markers are FOUND before the delete, so a search that could not see
/// them fails here instead of passing.
#[tokio::test]
async fn a_swept_row_leaves_no_bytes_in_the_store_files() {
    let (dir, repo) = temp_repo().await;
    let db = dir.path().join("test.db");
    let marked_root = "5ca1ab1e".repeat(8);
    let marked_txn = "7300000000000042";

    // A neighbour on the same page, so the delete frees a cell, not the page.
    bind(&repo, &root('b'), "txn-neighbour", END + 1).await;
    let marked = bind(&repo, &marked_root, marked_txn, END).await;
    set_inactive(&repo, marked).await;

    let before = store_bytes(&db);
    assert!(
        contains(&before, &marked_root),
        "instrument: the root hash is not in the files before the delete"
    );
    assert!(
        contains(&before, marked_txn),
        "instrument: the transaction id is not in the files before the delete"
    );

    let outcome = repo.sweep_ended_rows(DEADLINE).await.expect("sweep");
    assert_eq!(outcome.deleted_app_store, 1);
    assert!(outcome.wal_truncated);

    let after = store_bytes(&db);
    assert!(
        !contains(&after, &marked_root),
        "the deleted row's root hash is still in the store's files"
    );
    assert!(
        !contains(&after, marked_txn),
        "the deleted row's transaction id is still in the store's files"
    );
}

/// `root delete` semantics: a live row refuses without the second flag and
/// nothing is deleted; with it, every row of the root goes, superseded rows
/// included, and another root's rows are untouched.
#[tokio::test]
async fn root_delete_refuses_a_live_row_without_the_flag() {
    let (_dir, repo) = temp_repo().await;
    let now = END - 10;
    // `txn-1` moves from root a to root b: a keeps a superseded row.
    bind(&repo, &root('a'), "txn-1", END).await;
    repo.bind_app_store_transaction(
        &root('b'),
        "txn-1",
        "systems.proxenos.relay.yearly",
        "Production",
        Some(END),
        2_000,
        2_000,
        FirstBindLiveness::NotConsulted,
    )
    .await
    .expect("rebind");
    // Root a also holds a live row of its own, and an expired comp grant.
    bind(&repo, &root('a'), "txn-2", END).await;
    repo.insert_comp(&root('a'), Some(now - 1), 1_000)
        .await
        .expect("comp");
    assert_eq!(repo.rows_for_root(&root('a')).await.expect("rows").len(), 3);

    let refused = repo
        .delete_root_rows(&root('a'), false, now)
        .await
        .expect("delete");
    assert_eq!(refused, RootDelete::RefusedLive { live: 1 });
    assert_eq!(repo.rows_for_root(&root('a')).await.expect("rows").len(), 3);

    let deleted = repo
        .delete_root_rows(&root('a'), true, now)
        .await
        .expect("delete");
    assert_eq!(
        deleted,
        RootDelete::Deleted {
            rows: 3,
            live: 1,
            wal_truncated: true
        }
    );
    assert!(
        repo.rows_for_root(&root('a'))
            .await
            .expect("rows")
            .is_empty()
    );
    assert_eq!(repo.rows_for_root(&root('b')).await.expect("rows").len(), 1);
}

/// Once nothing of the root entitles, the first flag alone deletes: an ended
/// row that is still marked active is not live.
#[tokio::test]
async fn root_delete_takes_ended_rows_without_the_second_flag() {
    let (_dir, repo) = temp_repo().await;
    bind(&repo, &root('a'), "txn-1", END).await;

    let deleted = repo
        .delete_root_rows(&root('a'), false, END)
        .await
        .expect("delete");
    assert_eq!(
        deleted,
        RootDelete::Deleted {
            rows: 1,
            live: 0,
            wal_truncated: true
        }
    );

    let nothing = repo
        .delete_root_rows(&root('a'), false, END)
        .await
        .expect("delete");
    assert_eq!(
        nothing,
        RootDelete::Deleted {
            rows: 0,
            live: 0,
            wal_truncated: true
        }
    );
}

/// The loop `serve` spawns sweeps at once, without waiting a full interval:
/// a row long past its deadline by the real clock is gone shortly after start.
#[tokio::test]
async fn the_sweep_loop_sweeps_at_start() {
    let (_dir, repo) = temp_repo().await;
    let ended = bind(&repo, &root('a'), "txn-ended", 1).await;
    set_inactive(&repo, ended).await;

    let sweeps = tokio::spawn(store::run_retention_sweeps(
        repo.clone(),
        std::time::Duration::from_secs(3_600),
    ));
    let gone = tokio::time::timeout(std::time::Duration::from_secs(10), async {
        while !ids(&repo).await.is_empty() {
            tokio::time::sleep(std::time::Duration::from_millis(10)).await;
        }
    })
    .await;
    sweeps.abort();
    assert!(gone.is_ok(), "the first sweep did not run at start");
}

/// Run the real binary's `root delete` against `db`.
fn root_delete(db: &Path, args: &[&str]) -> std::process::Output {
    std::process::Command::new(env!("CARGO_BIN_EXE_proxenos-entitlementd"))
        .args(["root", "--db"])
        .arg(db)
        .arg("delete")
        .args(args)
        .output()
        .expect("run proxenos-entitlementd")
}

/// The command as the operator meets it: a listing that deletes nothing, a
/// refusal for a live row that says why and names the flag, then the delete.
#[tokio::test]
async fn the_root_delete_command_lists_then_refuses_then_deletes() {
    let (dir, repo) = temp_repo().await;
    let db = dir.path().join("test.db");
    let far_future = 32_503_680_000; // year 3000: live by any real clock
    bind(&repo, &root('a'), "txn-live", far_future).await;
    let rows = async || repo.rows_for_root(&root('a')).await.expect("rows").len();

    // No --yes: the row is listed, marked live, and nothing is deleted.
    let listed = root_delete(&db, &[&root('a')]);
    assert!(!listed.status.success());
    let stdout = String::from_utf8_lossy(&listed.stdout);
    assert!(
        stdout.contains("rail=app_store") && stdout.contains("LIVE"),
        "{stdout}"
    );
    let stderr = String::from_utf8_lossy(&listed.stderr);
    assert!(
        stderr.contains("nothing deleted: re-run with --yes"),
        "{stderr}"
    );
    assert_eq!(rows().await, 1);

    // --yes alone on a live row: refused, with the reason and the flag.
    let refused = root_delete(&db, &[&root('a'), "--yes"]);
    assert!(!refused.status.success());
    let stderr = String::from_utf8_lossy(&refused.stderr);
    for expected in [
        "nothing deleted: 1 row(s) of this root entitle right now",
        "Apple keeps billing",
        "comes back when the phone next presents the purchase",
        "re-run with --yes --include-live",
    ] {
        assert!(
            stderr.contains(expected),
            "missing {expected:?} in: {stderr}"
        );
    }
    assert_eq!(rows().await, 1);

    // The second flag without the first is a usage error, not a delete.
    let usage = root_delete(&db, &[&root('a'), "--include-live"]);
    assert!(!usage.status.success());
    assert_eq!(rows().await, 1);

    // Both flags: gone.
    let deleted = root_delete(&db, &[&root('a'), "--yes", "--include-live"]);
    assert!(
        deleted.status.success(),
        "{}",
        String::from_utf8_lossy(&deleted.stderr)
    );
    assert!(String::from_utf8_lossy(&deleted.stdout).contains("deleted 1 row(s)"));
    assert_eq!(rows().await, 0);

    // A malformed hash never reaches the store.
    let malformed = root_delete(&db, &["not-a-hash", "--yes"]);
    assert!(!malformed.status.success());
    assert!(String::from_utf8_lossy(&malformed.stderr).contains("64 hex characters"));
}

fn notification(kind: &str) -> NotificationPayload {
    NotificationPayload {
        notification_type: kind.to_string(),
        subtype: None,
        signed_date: 0,
        data: None,
    }
}

fn transaction(txn: &str, signed_ms: i64, expires_s: i64) -> TransactionPayload {
    TransactionPayload {
        bundle_id: "systems.proxenos.Example".to_string(),
        product_id: "systems.proxenos.relay.yearly".to_string(),
        original_transaction_id: txn.to_string(),
        transaction_id: format!("{txn}-1"),
        environment: "Production".to_string(),
        signed_date: signed_ms,
        expires_date: Some(expires_s * 1000),
        revocation_date: None,
    }
}

/// The gap the stamp closes, through the real fold and the real bind: a row
/// Apple EXPIRED is re-marked active when its own mesh presents a strictly
/// newer copy of the same ended purchase, and the sweep still deletes it.
/// A stale copy changes nothing; a row whose EXPIRED never arrived is held.
#[tokio::test]
async fn a_row_its_own_mesh_re_marked_active_is_still_deleted() {
    let (_dir, repo) = temp_repo().await;
    let re_marked = bind(&repo, &root('a'), "txn-re-marked", END).await;
    let never_told = bind(&repo, &root('b'), "txn-never-told", END).await;

    // Apple's EXPIRED for the first row, signed just after the period end.
    let expired_ms = END * 1000 + 8_000;
    let txn = transaction("txn-re-marked", expired_ms, END);
    let expired = notification("EXPIRED");
    let applied = repo
        .apply_notification(
            &NotificationEvent {
                notification: &expired,
                transaction: Some(&txn),
            },
            END + 8,
        )
        .await
        .expect("fold");
    assert_eq!(applied.mutation, RowMutation::Deactivate);

    let present = async |signed_ms: i64| {
        repo.bind_app_store_transaction(
            &root('a'),
            "txn-re-marked",
            "systems.proxenos.relay.yearly",
            "Production",
            Some(END),
            signed_ms,
            END + 200,
            FirstBindLiveness::NotConsulted,
        )
        .await
        .expect("bind")
    };
    let status = async || repo.rows_for_root(&root('a')).await.expect("rows")[0].status;

    // A copy no newer than the EXPIRED is a no-op: the row stays inactive.
    assert!(matches!(
        present(expired_ms).await,
        store::BindOutcome::Unchanged { .. }
    ));
    assert_eq!(status().await, SubscriptionStatus::Inactive);

    // A strictly newer copy of the same ended purchase re-marks it active.
    assert!(matches!(
        present(expired_ms + 109_000).await,
        store::BindOutcome::Updated { .. }
    ));
    assert_eq!(status().await, SubscriptionStatus::Active);

    let outcome = repo.sweep_ended_rows(DEADLINE).await.expect("sweep");
    assert_eq!(outcome.deleted_app_store, 1, "the re-marked row is deleted");
    assert_eq!(
        outcome.held_still_active, 1,
        "the row Apple never ended is held"
    );
    assert_eq!(ids(&repo).await, vec![never_told]);
    assert!(!ids(&repo).await.contains(&re_marked));
}

/// A renewal the service learns of only through a renewal-status change: the
/// `DID_RENEW` is not folded yet, and the status change that overtakes it
/// carries the renewed period. The fold moves the period with the stamp, so
/// the row is not due at its OLD deadline, and at any clock it is held.
/// (Before that fold rule the row kept its old period with a stamp dated after
/// it, and the sweep deleted a subscription that was paid up.)
#[tokio::test]
async fn a_renewal_seen_only_through_a_status_change_keeps_its_row() {
    let (_dir, repo) = temp_repo().await;
    let id = bind(&repo, &root('a'), "txn-renewed", END).await;
    let renewed_end = END + 365 * 86_400;
    let txn = transaction("txn-renewed", END * 1000 + 1_800_000, renewed_end);
    let status_change = notification("DID_CHANGE_RENEWAL_STATUS");
    let applied = repo
        .apply_notification(
            &NotificationEvent {
                notification: &status_change,
                transaction: Some(&txn),
            },
            END + 1_800,
        )
        .await
        .expect("fold");
    assert!(matches!(applied.mutation, RowMutation::Renew { .. }));
    let row = repo
        .rows_for_root(&root('a'))
        .await
        .expect("rows")
        .remove(0);
    assert_eq!(row.current_period_end, Some(renewed_end));
    assert_eq!(row.last_event_signed_date, Some(END * 1000 + 1_800_000));

    // The old period's deadline: the row is not even due.
    let at_old_deadline = repo.sweep_ended_rows(DEADLINE).await.expect("sweep");
    assert_eq!(
        (
            at_old_deadline.deleted_app_store,
            at_old_deadline.held_still_active
        ),
        (0, 0)
    );
    // Any clock at all: due, and held, because its stamp is inside its period.
    let far_ahead = repo.sweep_ended_rows(i64::MAX).await.expect("sweep");
    assert_eq!(
        (far_ahead.deleted_app_store, far_ahead.held_still_active),
        (0, 1)
    );
    assert_eq!(ids(&repo).await, vec![id]);
}

/// The operator's deletes leave no bytes either: `root delete` and `comp
/// remove` each empty the log themselves, so a row's bytes are gone as soon as
/// the delete returns.
#[tokio::test]
async fn an_operator_delete_leaves_no_bytes_in_the_store_files() {
    let (dir, repo) = temp_repo().await;
    let db = dir.path().join("test.db");
    let deleted_root = "0ddba11c".repeat(8);
    let comp_root = "c0ffee11".repeat(8);
    let marked_txn = "7300000000000077";
    bind(&repo, &root('b'), "txn-neighbour", END).await;
    bind(&repo, &deleted_root, marked_txn, END).await;
    repo.insert_comp(&comp_root, Some(END), 1_000)
        .await
        .expect("comp");

    let before = store_bytes(&db);
    for marker in [deleted_root.as_str(), comp_root.as_str(), marked_txn] {
        assert!(contains(&before, marker), "instrument: {marker} not found");
    }

    // `root delete`: nothing else truncates the log before the bytes are read.
    let outcome = repo
        .delete_root_rows(&deleted_root, true, END - 1)
        .await
        .expect("delete");
    assert_eq!(
        outcome,
        RootDelete::Deleted {
            rows: 1,
            live: 1,
            wal_truncated: true
        }
    );
    let after_root_delete = store_bytes(&db);
    for marker in [deleted_root.as_str(), marked_txn] {
        assert!(
            !contains(&after_root_delete, marker),
            "{marker} is still in the files after root delete"
        );
    }
    assert!(
        contains(&after_root_delete, &comp_root),
        "instrument: the comp row should still be there"
    );

    // `comp remove`: the delete empties the log itself, like `root delete`.
    assert_eq!(
        repo.delete_comp_rows(&comp_root).await.expect("remove"),
        store::CompDelete {
            rows: 1,
            wal_truncated: true
        }
    );
    assert!(
        !contains(&store_bytes(&db), &comp_root),
        "the comp row's root hash is still in the files"
    );
}

/// `comp remove` through the real binary: the grant's root hash is gone from
/// the store's files when the command returns, and the command says nothing
/// about the log when it emptied it.
///
/// This does NOT pin the delete's own log truncation: the command holds the
/// only connection here, and SQLite checkpoints and removes the log when the
/// last connection closes, so the bytes go either way. The store-level test
/// above pins the truncation, with the pool still open.
#[tokio::test]
async fn the_comp_remove_command_leaves_no_bytes_in_the_store_files() {
    let (dir, repo) = temp_repo().await;
    let db = dir.path().join("test.db");
    let comp_root = "c0ffee22".repeat(8);
    repo.insert_comp(&root('b'), None, 1_000)
        .await
        .expect("comp");
    repo.insert_comp(&comp_root, Some(END), 1_000)
        .await
        .expect("comp");
    // Release this process's connections: the command is the only one open,
    // as on a box where the operator runs it against a stopped service.
    repo.pool().close().await;
    assert!(
        contains(&store_bytes(&db), &comp_root),
        "instrument: the grant is not in the files before the remove"
    );

    let removed = std::process::Command::new(env!("CARGO_BIN_EXE_proxenos-entitlementd"))
        .args(["comp", "--db"])
        .arg(&db)
        .args(["remove", &comp_root])
        .output()
        .expect("run proxenos-entitlementd");
    assert!(removed.status.success());
    assert!(String::from_utf8_lossy(&removed.stdout).contains("removed 1 comp row(s)"));
    assert!(
        !String::from_utf8_lossy(&removed.stderr).contains("write-ahead log"),
        "the command reported the log not emptied: {}",
        String::from_utf8_lossy(&removed.stderr)
    );
    assert!(
        !contains(&store_bytes(&db), &comp_root),
        "the removed grant's root hash is still in the store's files"
    );
}
