// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! No connection stays in the store's pool with a sqlx transaction open. One
//! that did would hold the write lock, and every other connection's writes
//! would fail until it was closed.

use std::future::Future;
use std::pin::pin;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::task::{Context, Wake, Waker};
use std::time::{Duration, Instant};

use proxenos_store::Store;
use sqlx::sqlite::{SqliteConnectOptions, SqliteConnection};
use sqlx::{Connection, SqlitePool};
use tempfile::TempDir;

/// Counts its wakes, so a test polls a future again only when it has news.
#[derive(Default)]
struct Wakes(AtomicUsize);

impl Wake for Wakes {
    fn wake(self: Arc<Self>) {
        self.0.fetch_add(1, Ordering::SeqCst);
    }
}

impl Wakes {
    fn count(&self) -> usize {
        self.0.load(Ordering::SeqCst)
    }

    /// Wait for a wake after the first `seen`, and return the new count.
    async fn past(&self, seen: usize) -> usize {
        let since = Instant::now();
        while self.count() == seen {
            assert!(since.elapsed() < Duration::from_secs(10), "never woken");
            tokio::time::sleep(Duration::from_millis(1)).await;
        }
        self.count()
    }
}

/// A connection outside the pool that never waits for a lock.
async fn probe(dir: &TempDir) -> SqliteConnection {
    let opts = SqliteConnectOptions::new()
        .filename(dir.path().join("state.db"))
        .busy_timeout(Duration::ZERO);
    SqliteConnection::connect_with(&opts).await.unwrap()
}

/// Take the write lock on `probe`, if it is free.
async fn take_write_lock(probe: &mut SqliteConnection) -> bool {
    match sqlx::query("BEGIN IMMEDIATE").execute(probe).await {
        Ok(_) => true,
        Err(e) => {
            assert!(e.to_string().contains("database is locked"), "{e}");
            false
        }
    }
}

/// Give back the write lock that `probe` took.
async fn give_write_lock_back(probe: &mut SqliteConnection) {
    sqlx::query("ROLLBACK").execute(probe).await.unwrap();
}

/// Whether `probe` can take the write lock now.
async fn can_write(probe: &mut SqliteConnection) -> bool {
    let free = take_write_lock(probe).await;
    if free {
        give_write_lock_back(probe).await;
    }
    free
}

/// Start `begin_with` on `pool` and drop it once its BEGIN has run, before the
/// begin is polled again and so before it returns its `Transaction`.
///
/// `probe` tries for the write lock before each poll and keeps it until the
/// poll is over. While it has the lock the BEGIN cannot run, so no poll can
/// take its answer. When it cannot get the lock, the BEGIN has run, and the
/// begin is dropped there.
async fn drop_begin_once_it_has_run(pool: &SqlitePool, probe: &mut SqliteConnection) {
    let wakes = Arc::new(Wakes::default());
    let waker = Waker::from(Arc::clone(&wakes));
    let mut cx = Context::from_waker(&waker);
    let mut begin = pin!(pool.begin_with("BEGIN IMMEDIATE"));
    let mut seen = 0;
    while take_write_lock(probe).await {
        let pending = begin.as_mut().poll(&mut cx).is_pending();
        give_write_lock_back(probe).await;
        assert!(pending, "the begin finished before it could be dropped");
        seen = wakes.past(seen).await;
    }
}

/// A write dropped just after its BEGIN gives the write lock back: another
/// connection can write, and so can the pool.
///
/// This pins the outcome, not what brings it about: sqlx 0.9 rolls back a
/// dropped `begin_with` by itself, and the pool's check would close a connection
/// that came back with its transaction still open. With one of the two broken,
/// this stays green. The check's own test is
/// `a_connection_given_back_inside_a_transaction_is_closed`.
#[tokio::test]
async fn a_begin_dropped_before_it_returns_gives_the_write_lock_back() {
    let dir = TempDir::new().unwrap();
    let store = Store::open(dir.path()).await.unwrap();
    let mut probe = probe(&dir).await;
    assert!(can_write(&mut probe).await, "the fixture: nothing writes");

    drop_begin_once_it_has_run(store.pool(), &mut probe).await;

    let since = Instant::now();
    while !can_write(&mut probe).await {
        assert!(
            since.elapsed() < Duration::from_secs(10),
            "the dropped begin still holds the write lock"
        );
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    let tx = store.pool().begin_with("BEGIN IMMEDIATE").await.unwrap();
    tx.commit().await.unwrap();
}

/// An ordinary transaction dropped uncommitted rolls back and keeps its
/// connection: the pool closes only one that is still inside a transaction
/// after its queued rollback has run.
#[tokio::test]
async fn a_dropped_transaction_keeps_its_connection() {
    let dir = TempDir::new().unwrap();
    let store = Store::open(dir.path()).await.unwrap();
    let pool = store.pool();
    settle(pool).await;
    let size = pool.size();
    for round in 0..50 {
        drop(pool.begin_with("BEGIN IMMEDIATE").await.unwrap());
        settle(pool).await;
        assert_eq!(pool.size(), size, "round {round}: a connection was closed");
    }
}

/// A transaction that SQLite itself rolled back, as it can on a full disk,
/// keeps its connection too: when the dropped `Transaction`'s rollback runs,
/// sqlx sees that nothing is open and sets its count to zero. Here a failed
/// `INSERT OR ROLLBACK` stands for the full disk.
#[tokio::test]
async fn a_transaction_that_sqlite_rolled_back_keeps_its_connection() {
    let dir = TempDir::new().unwrap();
    let store = Store::open(dir.path()).await.unwrap();
    let pool = store.pool();
    let mut probe = probe(&dir).await;
    sqlx::query("CREATE TABLE only_one (id INTEGER PRIMARY KEY)")
        .execute(&mut probe)
        .await
        .unwrap();
    settle(pool).await;
    let size = pool.size();
    for round in 0..50 {
        let mut tx = pool.begin_with("BEGIN IMMEDIATE").await.unwrap();
        sqlx::query("INSERT INTO only_one VALUES (1)")
            .execute(&mut *tx)
            .await
            .unwrap();
        sqlx::query("INSERT OR ROLLBACK INTO only_one VALUES (1)")
            .execute(&mut *tx)
            .await
            .unwrap_err();
        assert!(
            can_write(&mut probe).await,
            "round {round}: the fixture: SQLite did not roll back"
        );
        assert!(
            tx.is_in_transaction(),
            "round {round}: the fixture: sqlx no longer counts the transaction"
        );
        drop(tx);
        settle(pool).await;
        assert_eq!(pool.size(), size, "round {round}: a connection was closed");
    }
    let tx = pool.begin_with("BEGIN IMMEDIATE").await.unwrap();
    tx.commit().await.unwrap();
}

/// A connection given back inside a transaction is closed, and a write can
/// start. The transaction is forgotten, not dropped, so no rollback is queued.
#[tokio::test]
async fn a_connection_given_back_inside_a_transaction_is_closed() {
    let dir = TempDir::new().unwrap();
    let store = Store::open(dir.path()).await.unwrap();
    let pool = store.pool();
    settle(pool).await;
    let size = pool.size();
    let mut conn = pool.acquire().await.unwrap();
    std::mem::forget(conn.begin_with("BEGIN IMMEDIATE").await.unwrap());
    drop(conn);
    settle(pool).await;
    assert_eq!(pool.size(), size - 1, "the pool kept the connection");
    let tx = pool.begin_with("BEGIN IMMEDIATE").await.unwrap();
    tx.commit().await.unwrap();
}

/// Wait until every connection of `pool` is idle: each one dropped before is
/// back in it, or closed.
async fn settle(pool: &SqlitePool) {
    let since = Instant::now();
    while pool.num_idle() != pool.size() as usize {
        assert!(since.elapsed() < Duration::from_secs(10), "never idle");
        tokio::time::sleep(Duration::from_millis(1)).await;
    }
}
