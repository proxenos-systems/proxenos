// SPDX-License-Identifier: LicenseRef-Proxenos-Commercial
// Copyright 2026 Proxenos Systems PBC

//! The free relay registrations through the real store (release-readiness
//! T8.5): how long one lasts, what registering, renewing and deleting write,
//! the cap, and the hourly clean-up.

use std::time::Duration;

use proxenos_entitlementd::appstore::model::Environment;
use proxenos_entitlementd::basic_store::{
    self, BasicRegister, MAX_REGISTRATIONS, REGISTRATION_GRID_SECS, REGISTRATION_MIN_SECS,
    registration_end,
};
use proxenos_entitlementd::store::{
    self, FirstBindLiveness, RedemptionPolicy, SqliteSubscriptionRepo,
};

const DAY: i64 = 86_400;
/// On the grid, so the ends below are easy to read.
const NOW: i64 = 600 * REGISTRATION_GRID_SECS;
const PRODUCTION: RedemptionPolicy = RedemptionPolicy {
    app_store_environment: Some(Environment::Production),
};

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

async fn register(repo: &SqliteSubscriptionRepo, root: &str, now: i64) -> BasicRegister {
    repo.register_basic(root, PRODUCTION, now)
        .await
        .expect("register")
}

async fn held(repo: &SqliteSubscriptionRepo, root: &str) -> Option<i64> {
    repo.basic_registration(root).await.expect("read")
}

async fn stored(repo: &SqliteSubscriptionRepo) -> i64 {
    sqlx::query_scalar("SELECT COUNT(*) FROM basic_registrations")
        .fetch_one(repo.pool())
        .await
        .expect("count")
}

/// A yearly purchase bound to `root` in `environment`, ending at `end`.
async fn purchase(repo: &SqliteSubscriptionRepo, root: &str, environment: &str, end: i64) {
    repo.bind_app_store_transaction(
        root,
        &format!("txn-{root}"),
        "systems.proxenos.relay.yearly",
        environment,
        Some(end),
        1_000,
        1_000,
        FirstBindLiveness::Confirmed,
    )
    .await
    .expect("bind");
}

/// The approved numbers, spelled out once: a change to a constant is a change
/// to this test too.
#[test]
fn a_registration_lasts_90_to_120_days_and_ends_on_the_grid() {
    assert_eq!(REGISTRATION_MIN_SECS, 90 * DAY);
    assert_eq!(REGISTRATION_GRID_SECS, 30 * DAY);
    assert_eq!(MAX_REGISTRATIONS, 100_000);

    for (now, end) in [
        (0, 90 * DAY),
        (1, 120 * DAY),
        (30 * DAY - 1, 120 * DAY),
        (30 * DAY, 120 * DAY),
        (30 * DAY + 1, 150 * DAY),
    ] {
        assert_eq!(registration_end(now), end, "at {now}");
    }
    // Two years in steps that hit every hour of the day.
    for step in 0..(2 * 365 * 24) {
        let now = NOW + step * 3_601;
        let end = registration_end(now);
        assert_eq!(end % REGISTRATION_GRID_SECS, 0, "off the grid at {now}");
        assert!(
            (90 * DAY..120 * DAY).contains(&(end - now)),
            "{} days at {now}",
            (end - now) / DAY
        );
    }
}

/// The table holds a hash and an end and no rowid, which would keep the order
/// of the registrations.
#[tokio::test]
async fn the_table_holds_a_hash_and_an_end_and_nothing_else() {
    let (_dir, repo) = temp_repo().await;
    let columns: Vec<String> =
        sqlx::query_scalar("SELECT name FROM pragma_table_info('basic_registrations')")
            .fetch_all(repo.pool())
            .await
            .expect("columns");
    assert_eq!(columns, ["root_pub_hash", "expires_at"]);
    let rowid = sqlx::query("SELECT rowid FROM basic_registrations")
        .fetch_all(repo.pool())
        .await;
    assert!(rowid.is_err(), "the table keeps a rowid");
}

#[tokio::test]
async fn registering_writes_a_row_and_an_end_never_moves_back() {
    let (_dir, repo) = temp_repo().await;
    let end = registration_end(NOW);
    let registered = |expires_at, new| BasicRegister::Registered { expires_at, new };
    assert_eq!(
        register(&repo, &root('a'), NOW).await,
        registered(end, true)
    );
    assert_eq!(
        register(&repo, &root('a'), NOW).await,
        registered(end, false)
    );

    // A day later the grid's next mark: extended.
    let later = registration_end(NOW + DAY);
    assert_eq!(later, end + 30 * DAY);
    assert_eq!(
        register(&repo, &root('a'), NOW + DAY).await,
        registered(later, false)
    );

    // The clock steps back: neither registering nor renewing shortens it.
    assert_eq!(
        register(&repo, &root('a'), NOW).await,
        registered(later, false)
    );
    assert_eq!(
        repo.renew_basic(&root('a'), NOW).await.expect("renew"),
        Some(later)
    );
    assert_eq!(held(&repo, &root('a')).await, Some(later));

    // Once it has expired, registering starts a new one.
    assert_eq!(
        register(&repo, &root('a'), later).await,
        registered(registration_end(later), true)
    );
    assert_eq!(stored(&repo).await, 1);
}

/// Renewal extends a live registration and creates none, and a caller cannot
/// tell a root that never registered from one that let it expire.
#[tokio::test]
async fn renewing_extends_a_live_registration_and_creates_none() {
    let (_dir, repo) = temp_repo().await;
    let end = registration_end(NOW);
    register(&repo, &root('a'), NOW).await;

    let renew = async |root: &str, now| repo.renew_basic(root, now).await.expect("renew");
    assert_eq!(
        renew(&root('a'), end - 1).await,
        Some(registration_end(end - 1)),
        "live to the last second"
    );

    register(&repo, &root('b'), NOW).await;
    assert_eq!(renew(&root('b'), end).await, None, "expired");
    assert_eq!(renew(&root('c'), end).await, None, "never registered");
    assert_eq!(held(&repo, &root('b')).await, Some(end), "left as it was");
    assert_eq!(held(&repo, &root('c')).await, None);
}

/// Registering under an entitled paid row writes nothing. A paid row that this
/// deployment mints nothing for, by its environment or by its plan, does not
/// stand in the way.
#[tokio::test]
async fn a_paid_root_is_not_registered_and_an_unredeemable_one_is() {
    let (_dir, repo) = temp_repo().await;
    purchase(&repo, &root('a'), "Production", NOW + 1).await;
    assert_eq!(
        register(&repo, &root('a'), NOW).await,
        BasicRegister::AlreadyPaid
    );
    assert_eq!(held(&repo, &root('a')).await, None);

    // The last paid second has passed.
    assert!(matches!(
        register(&repo, &root('a'), NOW + 1).await,
        BasicRegister::Registered { new: true, .. }
    ));

    purchase(&repo, &root('b'), "Sandbox", NOW + 1).await;
    purchase(&repo, &root('c'), "Production", NOW + 1).await;
    sqlx::query(
        "UPDATE subscriptions SET plan = 'a.plan.that.buys.nothing' WHERE root_pub_hash = ?",
    )
    .bind(root('c'))
    .execute(repo.pool())
    .await
    .expect("update");
    for tag in ['b', 'c'] {
        assert!(
            matches!(
                register(&repo, &root(tag), NOW).await,
                BasicRegister::Registered { new: true, .. }
            ),
            "{tag}"
        );
    }
}

/// The free row survives a purchase and can still be renewed.
#[tokio::test]
async fn a_purchase_leaves_the_registration_and_its_renewal_alone() {
    let (_dir, repo) = temp_repo().await;
    register(&repo, &root('a'), NOW).await;
    purchase(&repo, &root('a'), "Production", NOW + 365 * DAY).await;
    assert_eq!(
        repo.renew_basic(&root('a'), NOW + DAY)
            .await
            .expect("renew"),
        Some(registration_end(NOW + DAY))
    );
}

/// A renewal whose commit fails is an error, not a new end that is stored
/// nowhere. A foreign key that is checked at the commit stands in for a disk
/// that is full by then.
#[tokio::test]
async fn a_renewal_that_does_not_commit_is_an_error() {
    let (_dir, repo) = temp_repo().await;
    register(&repo, &root('a'), NOW).await;
    sqlx::raw_sql(
        "CREATE TABLE parent (id INTEGER PRIMARY KEY); \
         CREATE TABLE child (id INTEGER REFERENCES parent (id) DEFERRABLE INITIALLY DEFERRED); \
         CREATE TRIGGER fail_the_commit AFTER UPDATE ON basic_registrations \
         BEGIN INSERT INTO child VALUES (1); END;",
    )
    .execute(repo.pool())
    .await
    .expect("set up");
    let renewed = repo.renew_basic(&root('a'), NOW + 60 * DAY).await;
    assert!(renewed.is_err(), "{renewed:?}");
    assert_eq!(held(&repo, &root('a')).await, Some(registration_end(NOW)));
}

/// A delete or a renewal whose caller hangs up while the database is locked does
/// nothing later: by then the mesh may have registered again, or its
/// registration may have ended. Nor does it leave a lock behind.
#[tokio::test]
async fn an_action_given_up_while_it_waits_does_nothing_later() {
    let (_dir, repo) = temp_repo().await;
    let root = root('a');
    register(&repo, &root, NOW).await;
    let pool = repo.pool();
    let lock = pool.begin_with("BEGIN IMMEDIATE").await.expect("lock");
    let wait = Duration::from_millis(200);
    let delete = tokio::time::timeout(wait, repo.delete_basic(&root)).await;
    assert!(delete.is_err(), "the delete did not wait for the lock");
    let renewal = tokio::time::timeout(wait, repo.renew_basic(&root, NOW + 60 * DAY)).await;
    assert!(renewal.is_err(), "the renewal did not wait for the lock");
    lock.rollback().await.expect("unlock");
    // A connection is idle again only when what it was given has ended.
    tokio::time::timeout(Duration::from_secs(10), async {
        while pool.num_idle() != pool.size() as usize {
            tokio::time::sleep(Duration::from_millis(1)).await;
        }
    })
    .await
    .expect("every connection comes back");
    assert_eq!(held(&repo, &root).await, Some(registration_end(NOW)));
    let write = tokio::time::timeout(Duration::from_secs(2), repo.delete_basic(&root));
    write.await.expect("no lock is left").expect("delete");
}

/// A purchase that commits while a registration is under way is seen by it:
/// the check and the write are one transaction, begun after the purchase's.
#[tokio::test]
async fn a_registration_cannot_slip_past_a_purchase_in_progress() {
    let (_dir, repo) = temp_repo().await;
    let mut buying = repo
        .pool()
        .begin_with("BEGIN IMMEDIATE")
        .await
        .expect("begin");
    sqlx::query(
        "INSERT INTO subscriptions (root_pub_hash, rail, status, created_at, updated_at) \
         VALUES (?, 'comp', 'active', 1, 1)",
    )
    .bind(root('a'))
    .execute(&mut *buying)
    .await
    .expect("insert");

    let registering = tokio::spawn({
        let repo = repo.clone();
        async move { register(&repo, &root('a'), NOW).await }
    });
    // Long enough for a check outside the transaction to have read "not paid".
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert!(!registering.is_finished(), "it did not wait for the lock");
    buying.commit().await.expect("commit");
    assert_eq!(registering.await.expect("join"), BasicRegister::AlreadyPaid);
    assert_eq!(held(&repo, &root('a')).await, None);
}

/// A full table refuses new roots and nothing else.
#[tokio::test]
async fn the_cap_refuses_new_registrations_and_no_renewal() {
    let (_dir, repo) = temp_repo().await;
    let end = registration_end(NOW);
    register(&repo, &root('a'), NOW).await;
    register(&repo, &root('b'), NOW - 60 * DAY).await;
    sqlx::query(
        "WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i + 1 FROM n WHERE i < ?1) \
         INSERT INTO basic_registrations SELECT printf('%064x', i), ?2 FROM n",
    )
    .bind(MAX_REGISTRATIONS - 3)
    .bind(end)
    .execute(repo.pool())
    .await
    .expect("fill");

    // One place is left, and then none.
    assert!(matches!(
        register(&repo, &root('c'), NOW).await,
        BasicRegister::Registered { new: true, .. }
    ));
    assert_eq!(stored(&repo).await, MAX_REGISTRATIONS);
    assert_eq!(register(&repo, &root('d'), NOW).await, BasicRegister::Full);
    assert_eq!(held(&repo, &root('d')).await, None);

    // Those that are in keep working, one that has expired in place included.
    assert!(matches!(
        register(&repo, &root('a'), NOW + DAY).await,
        BasicRegister::Registered { new: false, .. }
    ));
    assert!(
        repo.renew_basic(&root('a'), NOW + DAY)
            .await
            .expect("renew")
            .is_some()
    );
    let expired = held(&repo, &root('b')).await.expect("still stored");
    assert!(matches!(
        register(&repo, &root('b'), expired).await,
        BasicRegister::Registered { new: true, .. }
    ));

    // A delete makes room for one.
    repo.delete_basic(&root('a')).await.expect("delete");
    assert!(matches!(
        register(&repo, &root('d'), NOW).await,
        BasicRegister::Registered { new: true, .. }
    ));
    assert_eq!(register(&repo, &root('a'), NOW).await, BasicRegister::Full);
}

fn contains(haystack: &[u8], needle: &str) -> bool {
    haystack
        .windows(needle.len())
        .any(|window| window == needle.as_bytes())
}

/// A write-ahead log's bytes: none when there is no such file.
fn log_bytes(path: &std::path::Path) -> Vec<u8> {
    match std::fs::read(path) {
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Vec::new(),
        read => read.expect("the write-ahead log"),
    }
}

/// The clean-up deletes at the end and not a second before, and an expired or
/// deleted registration leaves no bytes in the store's files.
#[tokio::test]
async fn the_clean_up_deletes_expired_registrations_and_their_bytes() {
    let (dir, repo) = temp_repo().await;
    let files = || {
        let mut bytes = std::fs::read(dir.path().join("test.db")).expect("database file");
        bytes.extend(log_bytes(&dir.path().join("test.db-wal")));
        bytes
    };
    let expiring = "5ca1ab1e".repeat(8);
    let leaving = "0ddba11c".repeat(8);
    let end = registration_end(NOW);
    register(&repo, &expiring, NOW).await;
    register(&repo, &leaving, NOW).await;
    register(&repo, &root('b'), NOW + DAY).await;

    assert!(
        repo.sweep_basic_registrations(end - 1)
            .await
            .expect("sweep")
    );
    assert_eq!(stored(&repo).await, 3);
    for marked in [&expiring, &leaving] {
        assert!(contains(&files(), marked), "instrument: not in the files");
    }

    repo.delete_basic(&leaving).await.expect("delete");
    assert_eq!(held(&repo, &leaving).await, None);
    assert!(repo.sweep_basic_registrations(end).await.expect("sweep"));
    assert_eq!(held(&repo, &expiring).await, None);
    assert_eq!(held(&repo, &root('b')).await, Some(end + 30 * DAY));
    for marked in [&expiring, &leaving] {
        assert!(!contains(&files(), marked), "{marked} is still there");
    }
}

/// `serve` starts this clean-up and the paid rows' sweep together. Neither may
/// find the other emptying the log and report that it was not emptied.
#[tokio::test]
async fn clean_ups_at_the_same_time_all_empty_the_log() {
    let (_dir, repo) = temp_repo().await;
    for round in 0..50 {
        register(&repo, &root('a'), NOW + round).await;
        let (first, second, third, paid) = tokio::join!(
            repo.sweep_basic_registrations(NOW),
            repo.sweep_basic_registrations(NOW),
            repo.sweep_basic_registrations(NOW),
            repo.sweep_ended_rows(NOW),
        );
        let emptied = [
            first.expect("sweep"),
            second.expect("sweep"),
            third.expect("sweep"),
            paid.expect("sweep").wal_truncated,
        ];
        assert_eq!(emptied, [true; 4], "round {round}");
    }
}

/// Write one registration per hash, in the order given, all with one end.
async fn fill(repo: &SqliteSubscriptionRepo, hashes: &[String]) {
    let mut tx = repo.pool().begin().await.expect("begin");
    for hash in hashes {
        sqlx::query("INSERT INTO basic_registrations VALUES (?, ?)")
            .bind(hash)
            .bind(registration_end(NOW))
            .execute(&mut *tx)
            .await
            .expect("insert");
    }
    tx.commit().await.expect("commit");
}

/// `count` hashes, scattered as real ones are.
fn hashes(count: u64) -> Vec<String> {
    (1..=count)
        .map(|n| format!("{:016x}", n.wrapping_mul(0x9e37_79b9_7f4a_7c15)).repeat(4))
        .collect()
}

/// Two copies of one new store get the same meshes in opposite orders. After a
/// clean-up nothing about a mesh tells their files apart: byte for byte the same
/// up to 500 rows. In a larger table SQLite may put the same pages in other
/// places, so there the leaf pages, which hold almost every row, are compared
/// as a set.
/// And no row is in a file a second time.
#[tokio::test]
async fn the_clean_up_leaves_no_trace_of_the_order() {
    for count in [10, 45, 500, 3_000] {
        let dir = tempfile::TempDir::new().expect("tempdir");
        let path = |name: &str| dir.path().join(name);
        store::open(&path("a.db"))
            .await
            .expect("open store")
            .close()
            .await;
        std::fs::copy(path("a.db"), path("b.db")).expect("copy");

        let forward = hashes(count);
        let backward: Vec<String> = forward.iter().rev().cloned().collect();
        let mut files = Vec::new();
        for (name, order) in [("a.db", &forward), ("b.db", &backward)] {
            let repo = SqliteSubscriptionRepo::new(store::open(&path(name)).await.expect("open"));
            let read = || {
                let log = log_bytes(&path(&format!("{name}-wal")));
                (std::fs::read(path(name)).expect("database file"), log)
            };
            fill(&repo, order).await;
            // A checkpoint alone, to see what the file would keep.
            sqlx::query("PRAGMA wal_checkpoint(TRUNCATE)")
                .execute(repo.pool())
                .await
                .expect("checkpoint");
            let (kept, _) = read();
            assert!(repo.sweep_basic_registrations(NOW).await.expect("sweep"));
            let (cleaned, log) = read();
            assert!(log.is_empty(), "{count} rows: the log is not empty");
            files.push((kept, cleaned));
        }
        let (a, b) = (&files[0], &files[1]);
        assert!(
            leaf_pages(&a.0) != leaf_pages(&b.0),
            "instrument: {count} rows, no order to remove"
        );
        assert!(
            leaf_pages(&a.1) == leaf_pages(&b.1),
            "{count} rows: a page shows the order"
        );
        if count <= 500 {
            assert!(a.1 == b.1, "{count} rows: the files differ");
        }
        for (_, cleaned) in &files {
            assert_eq!(rows_in(cleaned), count, "{count} rows");
        }
    }
}

/// The leaf pages of the tables without a rowid, sorted.
fn leaf_pages(file: &[u8]) -> Vec<&[u8]> {
    const PAGE: usize = 4_096;
    const LEAF: u8 = 0x0a;
    let mut pages: Vec<&[u8]> = file.chunks(PAGE).filter(|page| page[0] == LEAF).collect();
    pages.sort_unstable();
    pages
}

/// How many hashes made by [`hashes`] a file holds, in any page.
fn rows_in(file: &[u8]) -> u64 {
    let is_one = |text: &[u8]| {
        text.iter().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
            && text[..16] == text[16..32]
            && text[..32] == text[32..]
    };
    let (mut at, mut rows) = (0, 0);
    while at + 64 <= file.len() {
        if is_one(&file[at..at + 64]) {
            rows += 1;
            at += 64;
        } else {
            at += 1;
        }
    }
    rows
}

/// The clean-up takes every row out and puts it back. Whatever stops it on the
/// way, a refused row, a row that is silently not written or a drop, the table
/// is as it was.
#[tokio::test]
async fn a_clean_up_that_does_not_finish_changes_nothing() {
    let (_dir, repo) = temp_repo().await;
    let hashes = hashes(1_500);
    fill(&repo, &hashes).await;
    let rows = || async {
        sqlx::query_as::<_, (String, i64)>(
            "SELECT root_pub_hash, expires_at FROM basic_registrations ORDER BY root_pub_hash",
        )
        .fetch_all(repo.pool())
        .await
        .expect("read")
    };
    let before = rows().await;
    assert_eq!(before.len(), hashes.len());

    // A name each: another connection may still know a trigger that is gone.
    for (name, stop) in [
        ("refuse", "RAISE(ABORT, 'refused')"),
        ("skip", "RAISE(IGNORE)"),
    ] {
        sqlx::query(sqlx::AssertSqlSafe(format!(
            "CREATE TRIGGER {name} BEFORE INSERT ON basic_registrations \
             WHEN NEW.root_pub_hash = '{}' BEGIN SELECT {stop}; END",
            hashes[700]
        )))
        .execute(repo.pool())
        .await
        .expect("trigger");
        assert!(repo.sweep_basic_registrations(NOW).await.is_err(), "{stop}");
        assert_eq!(rows().await, before, "{stop}");
        sqlx::query(sqlx::AssertSqlSafe(format!("DROP TRIGGER {name}")))
            .execute(repo.pool())
            .await
            .expect("drop");
    }

    // Dropped at its first wait, then at its second, until it gets through.
    let mut waits = 0;
    loop {
        waits += 1;
        let mut left = waits;
        let mut sweep = Box::pin(repo.sweep_basic_registrations(NOW));
        let finished = std::future::poll_fn(|cx| {
            if left == 0 {
                return std::task::Poll::Ready(false);
            }
            left -= 1;
            sweep.as_mut().poll(cx).map(|swept| swept.is_ok())
        })
        .await;
        drop(sweep);
        assert_eq!(rows().await, before, "dropped at wait {waits}");
        if finished {
            break;
        }
    }
    assert!(waits > 5, "instrument: it was never dropped on the way");
}

/// `serve` waits for the first clean-up, and the loop after it goes on.
#[tokio::test]
async fn the_clean_up_runs_at_start_and_then_again() {
    let (_dir, repo) = temp_repo().await;
    register(&repo, &root('a'), 0).await; // long expired by the real clock
    let (basic, cleaning) =
        basic_store::start_basic_relays(repo.clone(), None, Duration::from_millis(20)).await;
    assert!(basic.is_none(), "no key, no routes");
    assert_eq!(stored(&repo).await, 0, "the start did not wait for it");
    register(&repo, &root('b'), 0).await;
    let gone = tokio::time::timeout(Duration::from_secs(10), async {
        while stored(&repo).await > 0 {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await;
    cleaning.abort();
    assert!(gone.is_ok(), "no second clean-up");
}
