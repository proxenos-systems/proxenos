// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! No connection stays in the store's pool with a sqlx transaction open. One
//! that did would hold the write lock, and every other connection's writes
//! would fail until it was closed.

use std::future::Future;
use std::pin::pin;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::task::{Context, Poll, Wake, Waker};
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

/// A connection outside the pool that never waits for a lock.
async fn probe(dir: &TempDir) -> SqliteConnection {
    let opts = SqliteConnectOptions::new()
        .filename(dir.path().join("state.db"))
        .busy_timeout(Duration::ZERO);
    SqliteConnection::connect_with(&opts).await.unwrap()
}

/// Whether `probe` can take the write lock now.
async fn can_write(probe: &mut SqliteConnection) -> bool {
    match sqlx::query("BEGIN IMMEDIATE").execute(&mut *probe).await {
        Ok(_) => {
            sqlx::query("ROLLBACK").execute(&mut *probe).await.unwrap();
            true
        }
        Err(e) => {
            assert!(e.to_string().contains("database is locked"), "{e}");
            false
        }
    }
}

/// Start `begin_with` on `pool` and drop it after its BEGIN has run and been
/// acknowledged, before it returns its `Transaction`.
///
/// sqlx 0.8 waits twice in there: for the BEGIN, then for a look at the
/// connection. Its own rollback covers only the first wait. The poll that takes
/// the acknowledgement always goes on to the second and stops there: it queues
/// for the connection before it asks the worker to let go of it.
async fn drop_begin_in_its_second_wait(pool: &SqlitePool, probe: &mut SqliteConnection) {
    let wakes = Arc::new(Wakes::default());
    let waker = Waker::from(Arc::clone(&wakes));
    let mut cx = Context::from_waker(&waker);
    let mut begin = pin!(pool.begin_with("BEGIN IMMEDIATE"));
    let mut seen = 0;
    loop {
        let begun = !can_write(probe).await;
        assert!(
            matches!(begin.as_mut().poll(&mut cx), Poll::Pending),
            "the begin finished before it could be dropped"
        );
        if begun {
            return;
        }
        let since = Instant::now();
        while wakes.0.load(Ordering::SeqCst) == seen {
            assert!(since.elapsed() < Duration::from_secs(10), "never woken");
            tokio::time::sleep(Duration::from_millis(1)).await;
        }
        seen = wakes.0.load(Ordering::SeqCst);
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

/// Wait until every connection of `pool` is idle: each one dropped before is
/// back in it, or closed.
async fn settle(pool: &SqlitePool) {
    let since = Instant::now();
    while pool.num_idle() != pool.size() as usize {
        assert!(since.elapsed() < Duration::from_secs(10), "never idle");
        tokio::time::sleep(Duration::from_millis(1)).await;
    }
}
