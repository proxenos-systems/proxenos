// SPDX-License-Identifier: LicenseRef-Proxenos-Commercial
// Copyright 2026 Proxenos Systems PBC

//! Retention (owed/release-readiness/t13/67): the rule's table, the sweep
//! through the real store, the bytes a delete leaves in the files, and the
//! operator's delete-by-root.

use std::path::Path;

use proxenos_entitlementd::appstore::fold::{NotificationEvent, RowMutation};
use proxenos_entitlementd::appstore::model::{NotificationPayload, TransactionPayload};
use proxenos_entitlementd::store::{
    self, FirstBindLiveness, LiveRows, RETENTION_AFTER_PERIOD_END_SECS, Rail, Retention,
    RootDelete, SqliteSubscriptionRepo, SubscriptionStatus, SweepOutcome, retention,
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
///
/// Read by another process, never by this one: closing a file drops every lock
/// the closing process holds on it, SQLite's own included, and a command that a
/// test runs next would then work on a store this process still has open as if
/// nobody had.
fn store_bytes(db: &Path) -> Vec<u8> {
    let read = |path: &std::ffi::OsStr| {
        std::process::Command::new("cat")
            .arg(path)
            .output()
            .expect("run cat")
    };
    let file = read(db.as_os_str());
    assert!(file.status.success(), "read the database file");
    let mut bytes = file.stdout;
    let mut wal = db.as_os_str().to_owned();
    wal.push("-wal");
    // An emptied log may be a zero-length file or absent; both hold nothing.
    if Path::new(&wal).exists() {
        let log = read(&wal);
        assert!(log.status.success(), "read the write-ahead log");
        bytes.extend(log.stdout);
    }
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

/// Move `txn` to `root`: a rebind on a copy signed at `signed_ms` that names no
/// period, which the store reads as the held purchase's, so the new row holds the
/// period the purchase already had.
async fn rebind(repo: &SqliteSubscriptionRepo, root: &str, txn: &str, signed_ms: i64) -> i64 {
    match repo
        .bind_app_store_transaction(
            root,
            txn,
            "systems.proxenos.relay.yearly",
            "Production",
            None,
            signed_ms,
            signed_ms,
            FirstBindLiveness::NotConsulted,
        )
        .await
        .expect("rebind")
    {
        store::BindOutcome::Rebound { id, .. } => id,
        other => panic!("expected a rebind, got {other:?}"),
    }
}

const NO_LIVE: LiveRows = LiveRows {
    this_root: false,
    other_roots: false,
};

/// A moved purchase leaves a row under each root it was bound to, all holding
/// its one Apple id. A deletion request on any of those roots takes them all,
/// and nothing else: not another root's comp grant, another purchase of a root
/// in the chain, or an unrelated root (t13/80).
#[tokio::test]
async fn a_deletion_request_takes_every_row_of_a_moved_purchase() {
    let moved = "7300000000000080";
    for requested in ['a', 'b', 'c'] {
        let (dir, repo) = temp_repo().await;
        let db = dir.path().join("test.db");
        let comp = async |tag: char| {
            repo.insert_comp(&root(tag), Some(END), 1_000)
                .await
                .expect("comp")
        };
        bind(&repo, &root('a'), moved, END).await;
        rebind(&repo, &root('b'), moved, 2_000).await;
        let current = rebind(&repo, &root('c'), moved, 3_000).await;
        set_inactive(&repo, current).await; // as Apple's EXPIRED does
        let a_other = bind(&repo, &root('a'), "txn-a-other", END).await;
        let c_other = bind(&repo, &root('c'), "txn-c-other", END).await;
        let d_own = bind(&repo, &root('d'), "txn-d", END).await;
        let (a_comp, c_comp, d_comp) = (comp('a').await, comp('c').await, comp('d').await);
        assert!(contains(&store_bytes(&db), moved), "instrument");

        let mut survivors = match requested {
            'a' => vec![c_other, c_comp, d_own, d_comp],
            'b' => vec![a_other, a_comp, c_other, c_comp, d_own, d_comp],
            _ => vec![a_other, a_comp, d_own, d_comp],
        };
        let outcome = repo
            .delete_root_rows(&root(requested), NO_LIVE, END)
            .await
            .expect("delete");
        assert_eq!(
            outcome,
            RootDelete::Deleted {
                rows: 9 - survivors.len() as u64,
                live: 0,
                other_roots: 2,
                basic_registration: false,
                wal_truncated: true
            },
            "requested root {requested}"
        );
        let mut left = ids(&repo).await;
        left.sort_unstable();
        survivors.sort_unstable();
        assert_eq!(left, survivors, "requested root {requested}");
        assert!(
            !contains(&store_bytes(&db), moved),
            "requested root {requested}: the purchase's Apple id is still in the files"
        );
    }
}

/// Why one level of matching is enough: however often a purchase moves, back
/// to an earlier root included, each of its rows holds exactly one Apple id.
#[tokio::test]
async fn a_moved_purchase_leaves_one_apple_id_on_each_row() {
    for requested in ['a', 'b', 'c'] {
        let (_dir, repo) = temp_repo().await;
        bind(&repo, &root('a'), "txn-1", END).await;
        rebind(&repo, &root('b'), "txn-1", 2_000).await;
        rebind(&repo, &root('c'), "txn-1", 3_000).await;
        let current = rebind(&repo, &root('a'), "txn-1", 4_000).await;
        set_inactive(&repo, current).await;

        let rows = repo.list_all().await.expect("rows");
        assert_eq!(rows.len(), 4);
        for row in &rows {
            let held = [
                row.rail_subscription_id.as_deref(),
                row.superseded_rail_subscription_id.as_deref(),
            ];
            assert_eq!(
                held.into_iter().flatten().collect::<Vec<_>>(),
                ["txn-1"],
                "row {}",
                row.id
            );
        }

        repo.delete_root_rows(&root(requested), NO_LIVE, END)
            .await
            .expect("delete");
        assert!(ids(&repo).await.is_empty(), "requested root {requested}");
    }
}

/// What the row under the other root is when the request comes.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Elsewhere {
    /// Apple ended it.
    Inactive,
    /// It entitles right now.
    Live,
    /// Its period has ended, but nothing Apple signed says it did: the renewal
    /// may still be on its way.
    EndedButActive,
}

/// Which rows each permission covers (rr-entitlement-delete-1 and -2): this
/// root's live rows and other roots' active rows are separate, and neither
/// permission reaches the other's. One row not covered refuses the whole
/// request, and the refusal counts only the rows not covered.
///
/// This root also holds a `comp` row. When it is not live it is still marked
/// active, so every case shows that a row of this root's own in that state
/// needs no permission.
#[tokio::test]
async fn each_permission_covers_only_its_own_rows() {
    use Elsewhere::{EndedButActive, Inactive, Live};
    // This root live, the other root's row, then the refusal for each
    // permission: none, this root's, other roots', both.
    type Refusal = Option<(u64, u64)>;
    let table: [(bool, Elsewhere, [Refusal; 4]); 6] = [
        (false, Inactive, [None, None, None, None]),
        (true, Inactive, [Some((1, 0)), None, Some((1, 0)), None]),
        (false, Live, [Some((0, 1)), Some((0, 1)), None, None]),
        (
            false,
            EndedButActive,
            [Some((0, 1)), Some((0, 1)), None, None],
        ),
        (true, Live, [Some((1, 1)), Some((0, 1)), Some((1, 0)), None]),
        (
            true,
            EndedButActive,
            [Some((1, 1)), Some((0, 1)), Some((1, 0)), None],
        ),
    ];
    for (live_here, elsewhere, refusals) in table {
        let now = if elsewhere == Live { END - 1 } else { END };
        for (i, refusal) in refusals.into_iter().enumerate() {
            let allow = LiveRows {
                this_root: i & 1 != 0,
                other_roots: i & 2 != 0,
            };
            let case = format!("live here {live_here}, elsewhere {elsewhere:?}, {allow:?}");
            let (_dir, repo) = temp_repo().await;
            bind(&repo, &root('a'), "txn-1", END).await;
            let moved = rebind(&repo, &root('b'), "txn-1", 2_000).await;
            if elsewhere == Inactive {
                set_inactive(&repo, moved).await;
            }
            let until = (!live_here).then_some(now);
            repo.insert_comp(&root('a'), until, 1_000)
                .await
                .expect("comp");

            let outcome = repo
                .delete_root_rows(&root('a'), allow, now)
                .await
                .expect("delete");
            let (expected, left) = match refusal {
                Some((this_root, other_roots)) => (
                    RootDelete::Refused {
                        this_root,
                        other_roots,
                        basic_registration: false,
                    },
                    3,
                ),
                None => (
                    RootDelete::Deleted {
                        rows: 3,
                        live: u64::from(live_here) + u64::from(elsewhere == Live),
                        other_roots: 1,
                        basic_registration: false,
                        wal_truncated: true,
                    },
                    0,
                ),
            };
            assert_eq!(outcome, expected, "{case}");
            assert_eq!(ids(&repo).await.len(), left, "{case}");
        }
    }
}

/// Once nothing of the root entitles, the first flag alone deletes: an ended
/// row that is still marked active is not live.
#[tokio::test]
async fn root_delete_takes_ended_rows_without_the_second_flag() {
    let (_dir, repo) = temp_repo().await;
    bind(&repo, &root('a'), "txn-1", END).await;

    let deleted = repo
        .delete_root_rows(&root('a'), NO_LIVE, END)
        .await
        .expect("delete");
    assert_eq!(
        deleted,
        RootDelete::Deleted {
            rows: 1,
            live: 0,
            other_roots: 0,
            basic_registration: false,
            wal_truncated: true
        }
    );

    let nothing = repo
        .delete_root_rows(&root('a'), NO_LIVE, END)
        .await
        .expect("delete");
    assert_eq!(
        nothing,
        RootDelete::Deleted {
            rows: 0,
            live: 0,
            other_roots: 0,
            basic_registration: false,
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

/// The free relay registration, as the operator meets it: listed, behind the
/// same flag while it is live, then gone from the files. Another root's stays.
#[tokio::test]
async fn the_root_delete_command_takes_the_free_relay_registration() {
    let (dir, repo) = temp_repo().await;
    let db = dir.path().join("test.db");
    let marked = "5ca1ab1e".repeat(8);
    let far_future = 32_503_680_000; // year 3000: live by any real clock
    for root in [&marked, &root('b')] {
        sqlx::query("INSERT INTO basic_registrations VALUES (?, ?)")
            .bind(root)
            .bind(far_future)
            .execute(repo.pool())
            .await
            .expect("register");
    }
    let held = async |root: &str| repo.basic_registration(root).await.expect("read");
    assert!(
        contains(&store_bytes(&db), &marked),
        "instrument: the root hash is not in the files before the delete"
    );

    let listed = root_delete(&db, &[&marked]);
    assert!(!listed.status.success());
    let stdout = String::from_utf8_lossy(&listed.stdout);
    assert!(
        stdout.contains("free relay registration  until=3000-01-01T00:00:00Z  LIVE"),
        "{stdout}"
    );
    assert!(String::from_utf8_lossy(&listed.stderr).contains("these 1 row(s)"));

    let refused = root_delete(&db, &[&marked, "--yes"]);
    assert!(!refused.status.success());
    let stderr = String::from_utf8_lossy(&refused.stderr);
    for expected in [
        "nothing deleted: this root's free relay registration is live",
        "comes back when the phone registers the mesh again",
        "re-run with --yes --include-live",
    ] {
        assert!(
            stderr.contains(expected),
            "missing {expected:?} in: {stderr}"
        );
    }
    assert!(!stderr.contains("Apple"), "nothing was bought: {stderr}");
    assert_eq!(held(&marked).await, Some(far_future));

    let deleted = root_delete(&db, &[&marked, "--yes", "--include-live"]);
    assert!(
        deleted.status.success(),
        "{}",
        String::from_utf8_lossy(&deleted.stderr)
    );
    let stdout = String::from_utf8_lossy(&deleted.stdout);
    assert!(
        stdout.contains("deleted this root's free relay registration"),
        "{stdout}"
    );
    assert_eq!(held(&marked).await, None);
    assert_eq!(held(&root('b')).await, Some(far_future));
    assert!(
        !contains(&store_bytes(&db), &marked),
        "the deleted registration's root hash is still in the store's files"
    );
}

/// An expired registration needs no second flag, and a refusal over a paid row
/// leaves the registration in place too: all or nothing.
#[tokio::test]
async fn a_root_delete_takes_the_registration_with_the_rows_or_not_at_all() {
    let (_dir, repo) = temp_repo().await;
    bind(&repo, &root('a'), "txn-1", END).await;
    sqlx::query("INSERT INTO basic_registrations VALUES (?, ?)")
        .bind(root('a'))
        .bind(END - 10)
        .execute(repo.pool())
        .await
        .expect("register");

    let refused = repo
        .delete_root_rows(&root('a'), NO_LIVE, END - 1)
        .await
        .expect("delete");
    assert_eq!(
        refused,
        RootDelete::Refused {
            this_root: 1,
            other_roots: 0,
            basic_registration: false,
        }
    );
    assert_eq!(
        repo.basic_registration(&root('a')).await.expect("read"),
        Some(END - 10)
    );

    let deleted = repo
        .delete_root_rows(&root('a'), NO_LIVE, END)
        .await
        .expect("delete");
    assert_eq!(
        deleted,
        RootDelete::Deleted {
            rows: 1,
            live: 0,
            other_roots: 0,
            basic_registration: true,
            wal_truncated: true
        }
    );
    assert_eq!(
        repo.basic_registration(&root('a')).await.expect("read"),
        None
    );
}

/// The command when the live row is another mesh's: the listing marks it, each
/// refusal names exactly the flags the delete needs and the way to delete only
/// the named root's rows, and no output holds the Apple id.
#[tokio::test]
async fn the_root_delete_command_keeps_another_mesh_behind_its_own_flag() {
    let (dir, repo) = temp_repo().await;
    let db = dir.path().join("test.db");
    let far_future = 32_503_680_000; // year 3000: live by any real clock
    let apple_id = "7300000000000081";
    bind(&repo, &root('a'), apple_id, far_future).await;
    rebind(&repo, &root('b'), apple_id, 2_000).await;
    let run = |args: &[&str]| {
        let output = root_delete(&db, args);
        let stdout = String::from_utf8_lossy(&output.stdout).into_owned();
        let stderr = String::from_utf8_lossy(&output.stderr).into_owned();
        assert!(!stdout.contains(apple_id) && !stderr.contains(apple_id));
        (output.status.success(), stdout, stderr)
    };

    let (ok, listed, _) = run(&[&root('a')]);
    assert!(!ok);
    let lines: Vec<&str> = listed.lines().collect();
    assert_eq!(lines.len(), 2, "{listed}");
    assert!(!lines[0].contains("LIVE") && !lines[0].contains("root="));
    assert!(
        lines[1].ends_with(&format!(
            "LIVE  same Apple purchase, under root={}",
            root('b')
        )),
        "{listed}"
    );

    for (args, flags) in [
        (&["--yes"][..], "--yes --include-other-root-live"),
        (
            &["--yes", "--include-live"][..],
            "--yes --include-live --include-other-root-live",
        ),
    ] {
        let (ok, _, refused) = run(&[&[root('a').as_str()], args].concat());
        assert!(!ok);
        for expected in [
            "nothing deleted: 1 row(s) under other roots that hold the same Apple purchase are \
             still marked active.",
            "even if the row's period has ended, because Apple's renewal notice can still be on \
             its way",
            "Another root is another mesh, which a request for this root does not prove",
            "To delete only this root's rows, use the by-hand procedure",
            "the rows under other roots then keep the Apple id, and this command no longer \
             finds them from this root. Afterwards run this command again: it then reaches only \
             this root's free relay registration, if it has one.",
        ] {
            assert!(
                refused.contains(expected),
                "missing {expected:?} in: {refused}"
            );
        }
        assert!(
            refused
                .trim_end()
                .ends_with(&format!("re-run with {flags}")),
            "{refused}"
        );
        assert_eq!(ids(&repo).await.len(), 2);
    }

    // The new flag without --yes is a usage error, not a delete.
    let (ok, _, _) = run(&[&root('a'), "--include-other-root-live"]);
    assert!(!ok);
    assert_eq!(ids(&repo).await.len(), 2);

    let (ok, deleted, _) = run(&[&root('a'), "--yes", "--include-other-root-live"]);
    assert!(ok);
    assert!(
        deleted.contains("deleted 2 row(s) (1 were live), 1 of them under other roots"),
        "{deleted}"
    );
    assert!(ids(&repo).await.is_empty());
}

/// The same row once its period has ended: still marked active, so the listing
/// says so, `--yes` alone still refuses, and the flag deletes it.
#[tokio::test]
async fn the_root_delete_command_asks_for_a_row_still_marked_active() {
    let (dir, repo) = temp_repo().await;
    let db = dir.path().join("test.db");
    let ended = 1_000_000_000; // 2001: ended by any real clock
    bind(&repo, &root('a'), "txn-1", ended).await;
    rebind(&repo, &root('b'), "txn-1", 2_000).await;

    let listed = root_delete(&db, &[&root('a')]);
    let stdout = String::from_utf8_lossy(&listed.stdout);
    assert!(
        stdout.contains("PERIOD ENDED, STILL MARKED ACTIVE  same Apple purchase, under root=")
            && !stdout.contains("LIVE"),
        "{stdout}"
    );

    let refused = root_delete(&db, &[&root('a'), "--yes"]);
    assert!(!refused.status.success());
    let stderr = String::from_utf8_lossy(&refused.stderr);
    assert!(
        stderr.contains("are still marked active")
            && stderr
                .trim_end()
                .ends_with("--yes --include-other-root-live"),
        "{stderr}"
    );
    assert_eq!(ids(&repo).await.len(), 2);

    let deleted = root_delete(&db, &[&root('a'), "--yes", "--include-other-root-live"]);
    assert!(deleted.status.success());
    assert!(ids(&repo).await.is_empty());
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
        .delete_root_rows(
            &deleted_root,
            LiveRows {
                this_root: true,
                other_roots: false,
            },
            END - 1,
        )
        .await
        .expect("delete");
    assert_eq!(
        outcome,
        RootDelete::Deleted {
            rows: 1,
            live: 1,
            other_roots: 0,
            basic_registration: false,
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
    assert!(
        removed.status.success(),
        "{}\nstdout: {}\nstderr: {}",
        removed.status,
        String::from_utf8_lossy(&removed.stdout),
        String::from_utf8_lossy(&removed.stderr)
    );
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
