// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! `SqliteGrantLedger` over a real store: spike gate G4's two clauses
//! (exactly-one-allow under concurrency; no re-arm across reopen) plus the
//! budget, stamp, and prune contracts of migration 0007.

use proxenos_grants::{GrantLedger, LedgerError};
use proxenos_kernel::SqliteGrantLedger;
use proxenos_kernel::grant_ledger::GRANT_LEDGER_ACCOUNTING_TAIL_SECS;
use proxenos_store::Store;
use std::sync::Arc;
use tempfile::TempDir;

const NOW: u64 = 1_755_000_000;
const EXP: u64 = NOW + 3_600;

/// The incident-review window is exactly 30 days of seconds — pinned as a
/// value, so a slip in the `30 * 24 * 60 * 60` arithmetic (any one factor
/// mis-combined) reads as a changed retention policy, not a silent drift.
#[test]
fn the_accounting_tail_is_thirty_days_of_seconds() {
    assert_eq!(GRANT_LEDGER_ACCOUNTING_TAIL_SECS, 2_592_000);
}

/// A fresh store in a fresh TempDir, so migration 0007 runs on every open.
async fn open_ledger() -> (TempDir, Store, SqliteGrantLedger) {
    let tmp = TempDir::new().unwrap();
    let store = Store::open(tmp.path()).await.unwrap();
    let ledger = SqliteGrantLedger::new(store.pool().clone());
    (tmp, store, ledger)
}

async fn spent_of(store: &Store, grant_id: &str) -> i64 {
    sqlx::query_scalar("SELECT spent FROM grant_use_ledger WHERE grant_id = ?1")
        .bind(grant_id)
        .fetch_one(store.pool())
        .await
        .unwrap()
}

async fn row_count(store: &Store, grant_id: &str) -> i64 {
    sqlx::query_scalar("SELECT COUNT(*) FROM grant_use_ledger WHERE grant_id = ?1")
        .bind(grant_id)
        .fetch_one(store.pool())
        .await
        .unwrap()
}

// G4 clause 1: the obvious read-compare-write decomposition lets N racers all
// observe the same last use; the single conditional upsert must not.
#[tokio::test(flavor = "multi_thread", worker_threads = 8)]
async fn g4_concurrency_a_count_of_one_yields_exactly_one_allow() {
    let (_tmp, _store, ledger) = open_ledger().await;
    let ledger = Arc::new(ledger);
    let barrier = Arc::new(tokio::sync::Barrier::new(32));
    let mut handles = Vec::with_capacity(32);
    for _ in 0..32 {
        let ledger = Arc::clone(&ledger);
        let barrier = Arc::clone(&barrier);
        handles.push(tokio::spawn(async move {
            barrier.wait().await;
            ledger.try_spend("g-race", 1, NOW, EXP).await.unwrap()
        }));
    }
    let mut allows = 0;
    for handle in handles {
        if handle.await.unwrap() {
            allows += 1;
        }
    }
    assert_eq!(
        allows, 1,
        "a budget of 1 under 32 concurrent spenders must admit exactly one"
    );
}

// G4 clause 2: a restart must not re-arm a spent budget (the ADR 0029
// decision-9 defect class a memory ledger exhibits by construction).
#[tokio::test]
async fn g4_persistence_reopen_does_not_rearm_a_spent_count() {
    let tmp = TempDir::new().unwrap();
    {
        let store = Store::open(tmp.path()).await.unwrap();
        let ledger = SqliteGrantLedger::new(store.pool().clone());
        assert!(ledger.try_spend("g-1", 1, NOW, EXP).await.unwrap());
        assert!(!ledger.try_spend("g-1", 1, NOW, EXP).await.unwrap());
        store.close().await;
    }
    let store = Store::open(tmp.path()).await.unwrap();
    let ledger = SqliteGrantLedger::new(store.pool().clone());
    assert!(
        !ledger.try_spend("g-1", 1, NOW, EXP).await.unwrap(),
        "a spent budget must stay spent across a reopen"
    );
    store.close().await;
}

#[tokio::test]
async fn a_budget_of_n_allows_exactly_n_spends() {
    let (_tmp, store, ledger) = open_ledger().await;
    for i in 0..3 {
        assert!(
            ledger.try_spend("g-n", 3, NOW + i, EXP).await.unwrap(),
            "spend {i} of 3 must be admitted"
        );
    }
    assert!(!ledger.try_spend("g-n", 3, NOW + 3, EXP).await.unwrap());
    assert_eq!(
        spent_of(&store, "g-n").await,
        3,
        "the refused fourth spend must not have bumped the count"
    );
}

#[tokio::test]
async fn first_and_last_use_stamps_bracket_the_draws() {
    let (_tmp, store, ledger) = open_ledger().await;
    assert!(ledger.try_spend("g-t", 5, NOW, EXP).await.unwrap());
    assert!(ledger.try_spend("g-t", 5, NOW + 50, EXP).await.unwrap());
    let (first, last): (i64, i64) = sqlx::query_as(
        "SELECT first_used_unix, last_used_unix FROM grant_use_ledger WHERE grant_id = ?1",
    )
    .bind("g-t")
    .fetch_one(store.pool())
    .await
    .unwrap();
    assert_eq!(first as u64, NOW, "first_used_unix is never updated");
    assert_eq!(
        last as u64,
        NOW + 50,
        "last_used_unix tracks the latest draw"
    );
}

// The format refuses use_count = Some(0) upstream, but the counter must not
// inherit a parse invariant: the INSERT arm would admit the first spend.
#[tokio::test]
async fn a_zero_limit_never_spends_and_writes_no_row() {
    let (_tmp, store, ledger) = open_ledger().await;
    assert!(!ledger.try_spend("g-z", 0, NOW, EXP).await.unwrap());
    assert_eq!(row_count(&store, "g-z").await, 0);
}

#[tokio::test]
async fn budgets_are_independent_per_grant_id() {
    let (_tmp, _store, ledger) = open_ledger().await;
    assert!(ledger.try_spend("g-a", 1, NOW, EXP).await.unwrap());
    assert!(!ledger.try_spend("g-a", 1, NOW, EXP).await.unwrap());
    assert!(
        ledger.try_spend("g-b", 1, NOW, EXP).await.unwrap(),
        "exhausting g-a must not touch g-b's budget"
    );
}

// The Ok(false)-vs-Err distinction verify relies on: "out of budget" and
// "could not read the budget" call for different operator responses.
#[tokio::test]
async fn a_closed_pool_reports_backend_not_refusal() {
    let (_tmp, store, ledger) = open_ledger().await;
    store.pool().close().await;
    assert!(matches!(
        ledger.try_spend("g-x", 1, NOW, EXP).await,
        Err(LedgerError::Backend(_))
    ));
}

#[tokio::test]
async fn prune_removes_rows_only_past_expiry_plus_tail() {
    let (_tmp, store, ledger) = open_ledger().await;
    // Two rows one second apart in expiry; the prune instant lands exactly on
    // the first one's expiry + tail, so <= removes it and spares the second.
    assert!(ledger.try_spend("g-old", 2, 900, 1_000).await.unwrap());
    assert!(ledger.try_spend("g-fresh", 2, 900, 1_001).await.unwrap());
    let removed = ledger
        .prune_expired(1_000 + GRANT_LEDGER_ACCOUNTING_TAIL_SECS)
        .await
        .unwrap();
    assert_eq!(removed, 1);
    assert_eq!(row_count(&store, "g-old").await, 0);
    assert_eq!(row_count(&store, "g-fresh").await, 1);
}

// The decision-9 regression: pruning must never delete the row of a
// still-valid grant — that would silently re-arm a spent budget.
#[tokio::test]
async fn prune_never_rearms_an_unexpired_budget() {
    let (_tmp, store, ledger) = open_ledger().await;
    assert!(
        ledger
            .try_spend("g-live", 1, NOW, NOW + 10_000)
            .await
            .unwrap()
    );
    assert!(
        !ledger
            .try_spend("g-live", 1, NOW, NOW + 10_000)
            .await
            .unwrap()
    );
    assert_eq!(ledger.prune_expired(NOW).await.unwrap(), 0);
    assert_eq!(row_count(&store, "g-live").await, 1);
    assert!(
        !ledger
            .try_spend("g-live", 1, NOW, NOW + 10_000)
            .await
            .unwrap(),
        "a pruned-over unexpired budget must stay spent"
    );
}
