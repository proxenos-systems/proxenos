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

/// Start `begin_with` on `pool` and drop it after its BEGIN has run and been
/// acknowledged, before it returns its `Transaction`.
///
/// sqlx 0.8 waits twice in there: for the BEGIN, then for a look at the
/// connection. Its own rollback covers only the first wait. The poll that takes
/// the acknowledgement always goes on to the second and stops there: it queues
/// for the connection before it asks the worker to let go of it.
///
/// So the drop must follow that poll. `probe` tries for the write lock before
/// each poll and keeps it until the poll is over. While it has the lock the
/// BEGIN cannot run, so no such poll can take the acknowledgement. When it
/// cannot get the lock, the BEGIN has run, and the last poll waits for a wake
/// that came after the lock was given back: the acknowledgement's.
///
/// One gap stays. An older wake, for the answer that let the BEGIN be sent, can
/// come late enough to be taken for that one. If the acknowledgement is not in
/// by then, the drop falls in the first wait and sqlx rolls back by itself. So
/// a rare trial can pass on a pool that keeps the transaction. The gap never
/// makes one fail on a pool that does not.
async fn drop_begin_in_its_second_wait(pool: &SqlitePool, probe: &mut SqliteConnection) {
    let wakes = Arc::new(Wakes::default());
    let waker = Waker::from(Arc::clone(&wakes));
    let mut cx = Context::from_waker(&waker);
    let mut begin = pin!(pool.begin_with("BEGIN IMMEDIATE"));
    let (mut seen, mut given_back) = (0, 0);
    loop {
        let begun = !take_write_lock(probe).await;
        if begun {
            wakes.past(given_back).await;
        }
        let pending = begin.as_mut().poll(&mut cx).is_pending();
        if !begun {
            given_back = wakes.count();
            give_write_lock_back(probe).await;
        }
        assert!(pending, "the begin finished before it could be dropped");
        if begun {
            return;
        }
        seen = wakes.past(seen).await;
    }
}

/// A write dropped just after its BEGIN gives the write lock back: another
/// connection can write, and so can the pool.
#[tokio::test]
async fn a_begin_dropped_before_it_returns_gives_the_write_lock_back() {
    let dir = TempDir::new().unwrap();
    let store = Store::open(dir.path()).await.unwrap();
    let mut probe = probe(&dir).await;
    assert!(can_write(&mut probe).await, "the fixture: nothing writes");

    drop_begin_in_its_second_wait(store.pool(), &mut probe).await;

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

/// A connection given back inside a transaction is closed, and a write can
/// start. The transaction is forgotten, not dropped, so no rollback is queued:
/// the state a begin dropped in its second wait leaves, with no timing in it.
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
