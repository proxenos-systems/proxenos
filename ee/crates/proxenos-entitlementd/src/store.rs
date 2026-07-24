// SPDX-License-Identifier: LicenseRef-Proxenos-Commercial
// Copyright 2026 Proxenos Systems PBC

//! The rail-agnostic subscription store (byzantion/10.3): SQLite over this
//! workspace's OWN migration set (append-only from birth; see
//! `migrations/0001_subscriptions.sql` for the schema commentary, including
//! the H5(a) birth constraints).
//!
//! [`SubscriptionRepo`] is the seam the service core consumes — deliberately
//! rail-agnostic (a mint decision never sees which rail paid). The 10.4 rail
//! fold (bind/renew/expire writes) appends methods here; the `comp` CLI's
//! writes are inherent methods on [`SqliteSubscriptionRepo`] because they are
//! operator tooling for ONE rail, not part of the rail-agnostic seam.

use std::path::Path;

use sqlx::sqlite::{SqliteConnectOptions, SqliteJournalMode, SqlitePoolOptions, SqliteRow};
use sqlx::{Row as _, SqlitePool};

/// The two billing rails, from birth (ADR 0028). Store discriminants are the
/// append-only strings `app_store` | `comp` (CHECK-constrained in the schema).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Rail {
    /// The Apple IAP rail (wired at 10.4).
    AppStore,
    /// Operator-granted, time-boxed $0 subscriptions (the on-box CLI).
    Comp,
}

impl Rail {
    /// The append-only store discriminant.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::AppStore => "app_store",
            Self::Comp => "comp",
        }
    }

    fn parse(s: &str) -> Option<Self> {
        match s {
            "app_store" => Some(Self::AppStore),
            "comp" => Some(Self::Comp),
            _ => None,
        }
    }
}

/// Row status. `Inactive` rows are kept, not deleted, on the app_store rail
/// (the H5 rebind bookkeeping needs the prior row); comp removal hard-deletes
/// (the operator is the record there).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SubscriptionStatus {
    /// The row grants entitlement while `current_period_end` covers `now`.
    Active,
    /// Deactivated (lapsed, refunded, or rebound-away at 10.4).
    Inactive,
}

impl SubscriptionStatus {
    /// The append-only store discriminant.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Active => "active",
            Self::Inactive => "inactive",
        }
    }

    fn parse(s: &str) -> Option<Self> {
        match s {
            "active" => Some(Self::Active),
            "inactive" => Some(Self::Inactive),
            _ => None,
        }
    }
}

/// One subscription grant for one mesh root. Timestamps are unix seconds
/// (INTEGER columns; the divergence from the root store's RFC-3339 TEXT
/// convention is deliberate — see the migration header).
#[derive(Debug, Clone)]
pub struct Subscription {
    /// Row id.
    pub id: i64,
    /// 64 lowercase hex chars — SHA-256 over the root's 65-byte SEC1 key.
    pub root_pub_hash: String,
    /// Which rail granted this row.
    pub rail: Rail,
    /// The rail's own id (app_store: originalTransactionId); `None` for comp.
    pub rail_subscription_id: Option<String>,
    /// Active/inactive (see [`Subscription::active_at`] for the full gate).
    pub status: SubscriptionStatus,
    /// Exclusive upper bound, unix seconds; `None` = never expires.
    pub current_period_end: Option<i64>,
    /// H5(a) bookkeeping — how many times the rail id was rebound (10.4 logic).
    pub rebind_count: i64,
    /// H5(a) bookkeeping — when the last rebind happened.
    pub rebound_at: Option<i64>,
    /// Row creation, unix seconds.
    pub created_at: i64,
    /// Last write, unix seconds.
    pub updated_at: i64,
}

impl Subscription {
    /// The ONE definition of "this row entitles at `now`": active status AND
    /// (`current_period_end` absent OR strictly in the future — the exclusive
    /// bound, matching the voucher payload's grain).
    pub fn active_at(&self, now_unix: i64) -> bool {
        self.status == SubscriptionStatus::Active
            && self.current_period_end.is_none_or(|end| now_unix < end)
    }
}

/// What the store knows about a root at `now` — the `/v1/voucher` decision
/// input. The two refusal arms are deliberately distinct (PRD 10.3): the
/// caller holds the full root key (the hash preimage — the 0046 §11 Q3 auth
/// bar), so lapsed-vs-never is not an oracle worth collapsing.
#[derive(Debug)]
pub enum RootStatus {
    /// No row exists for this root — never subscribed (the 404 arm).
    Unknown,
    /// Rows exist but none entitles at `now` (the 403 arm).
    Inactive,
    /// At least one row entitles at `now`; carries one such row.
    Active(Subscription),
}

/// Store faults. `UnknownDiscriminant` means a row written by a NEWER schema
/// vocabulary reached this binary — refuse the row loudly, never coerce.
#[derive(Debug, thiserror::Error)]
pub enum StoreError {
    /// Query/connection failure.
    #[error("subscription store: {0}")]
    Db(#[from] sqlx::Error),
    /// Migration failure at open.
    #[error("subscription store migration: {0}")]
    Migrate(#[from] sqlx::migrate::MigrateError),
    /// A row carries a discriminant this binary does not know.
    #[error("subscription row {id} carries an unknown {column} discriminant")]
    UnknownDiscriminant {
        /// The offending row.
        id: i64,
        /// Which column refused.
        column: &'static str,
    },
}

/// Open (creating if missing) + migrate the store at `path`. The only door to
/// a pool — every caller (serve, the comp CLI, tests) gets the same WAL +
/// migration treatment.
pub async fn open(path: &Path) -> Result<SqlitePool, StoreError> {
    let opts = SqliteConnectOptions::new()
        .filename(path)
        .create_if_missing(true)
        .journal_mode(SqliteJournalMode::Wal);
    let pool = SqlitePoolOptions::new().connect_with(opts).await?;
    sqlx::migrate!("./migrations").run(&pool).await?;
    Ok(pool)
}

/// The rail-agnostic seam the service core consumes. Object-safe (the router
/// state could hold it as a trait object beside [`crate::signer::VoucherSigner`];
/// today the state holds the concrete SQLite impl and calls through the trait).
#[async_trait::async_trait]
pub trait SubscriptionRepo: Send + Sync {
    /// Classify a root at `now` — see [`RootStatus`].
    async fn root_status(
        &self,
        root_pub_hash: &str,
        now_unix: i64,
    ) -> Result<RootStatus, StoreError>;
}

/// The SQLite implementation (the only one; a second arrives with 10.4's
/// hermetic rail tests if a fake proves worth it).
#[derive(Clone)]
pub struct SqliteSubscriptionRepo {
    pool: SqlitePool,
}

impl SqliteSubscriptionRepo {
    /// Wrap an [`open`]ed pool.
    pub fn new(pool: SqlitePool) -> Self {
        Self { pool }
    }

    /// The underlying pool — for tests seeding rows the 10.3 surface has no
    /// writer for (app_store rows arrive with the 10.4 rail).
    pub fn pool(&self) -> &SqlitePool {
        &self.pool
    }

    /// Every row for a root, oldest first.
    pub async fn rows_for_root(
        &self,
        root_pub_hash: &str,
    ) -> Result<Vec<Subscription>, StoreError> {
        let rows = sqlx::query(
            "SELECT id, root_pub_hash, rail, rail_subscription_id, status, \
             current_period_end, rebind_count, rebound_at, created_at, updated_at \
             FROM subscriptions WHERE root_pub_hash = ? ORDER BY id",
        )
        .bind(root_pub_hash)
        .fetch_all(&self.pool)
        .await?;
        rows.iter().map(row_to_subscription).collect()
    }

    /// Every row in the store, for operator eyes (`comp list`).
    pub async fn list_all(&self) -> Result<Vec<Subscription>, StoreError> {
        let rows = sqlx::query(
            "SELECT id, root_pub_hash, rail, rail_subscription_id, status, \
             current_period_end, rebind_count, rebound_at, created_at, updated_at \
             FROM subscriptions ORDER BY root_pub_hash, id",
        )
        .fetch_all(&self.pool)
        .await?;
        rows.iter().map(row_to_subscription).collect()
    }

    /// Insert an active comp row (`until` = exclusive end, `None` = never).
    /// Semantics (duplicate refusal, hash validation) live in [`crate::comp`];
    /// this is the bare write.
    pub async fn insert_comp(
        &self,
        root_pub_hash: &str,
        until_unix: Option<i64>,
        now_unix: i64,
    ) -> Result<i64, StoreError> {
        let result = sqlx::query(
            "INSERT INTO subscriptions \
             (root_pub_hash, rail, rail_subscription_id, status, current_period_end, \
              created_at, updated_at) \
             VALUES (?, 'comp', NULL, 'active', ?, ?, ?)",
        )
        .bind(root_pub_hash)
        .bind(until_unix)
        .bind(now_unix)
        .bind(now_unix)
        .execute(&self.pool)
        .await?;
        Ok(result.last_insert_rowid())
    }

    /// Hard-delete a root's comp rows (comp rows carry no billing history —
    /// the operator is the record; app_store rows are never touched here).
    /// Returns the number removed.
    pub async fn delete_comp_rows(&self, root_pub_hash: &str) -> Result<u64, StoreError> {
        let result =
            sqlx::query("DELETE FROM subscriptions WHERE rail = 'comp' AND root_pub_hash = ?")
                .bind(root_pub_hash)
                .execute(&self.pool)
                .await?;
        Ok(result.rows_affected())
    }
}

#[async_trait::async_trait]
impl SubscriptionRepo for SqliteSubscriptionRepo {
    async fn root_status(
        &self,
        root_pub_hash: &str,
        now_unix: i64,
    ) -> Result<RootStatus, StoreError> {
        let rows = self.rows_for_root(root_pub_hash).await?;
        if rows.is_empty() {
            return Ok(RootStatus::Unknown);
        }
        match rows.into_iter().find(|row| row.active_at(now_unix)) {
            Some(row) => Ok(RootStatus::Active(row)),
            None => Ok(RootStatus::Inactive),
        }
    }
}

fn row_to_subscription(row: &SqliteRow) -> Result<Subscription, StoreError> {
    let id: i64 = row.try_get("id")?;
    let rail_str: String = row.try_get("rail")?;
    let rail =
        Rail::parse(&rail_str).ok_or(StoreError::UnknownDiscriminant { id, column: "rail" })?;
    let status_str: String = row.try_get("status")?;
    let status = SubscriptionStatus::parse(&status_str).ok_or(StoreError::UnknownDiscriminant {
        id,
        column: "status",
    })?;
    Ok(Subscription {
        id,
        root_pub_hash: row.try_get("root_pub_hash")?,
        rail,
        rail_subscription_id: row.try_get("rail_subscription_id")?,
        status,
        current_period_end: row.try_get("current_period_end")?,
        rebind_count: row.try_get("rebind_count")?,
        rebound_at: row.try_get("rebound_at")?,
        created_at: row.try_get("created_at")?,
        updated_at: row.try_get("updated_at")?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    async fn temp_repo() -> (tempfile::TempDir, SqliteSubscriptionRepo) {
        let dir = tempfile::TempDir::new().expect("tempdir");
        let pool = open(&dir.path().join("test.db")).await.expect("open store");
        (dir, SqliteSubscriptionRepo::new(pool))
    }

    #[tokio::test]
    async fn fresh_root_is_unknown() {
        let (_dir, repo) = temp_repo().await;
        let status = repo
            .root_status(&"0".repeat(64), 1_000)
            .await
            .expect("status");
        assert!(matches!(status, RootStatus::Unknown));
    }

    #[tokio::test]
    async fn comp_row_activates_and_dates_are_exclusive() {
        let (_dir, repo) = temp_repo().await;
        let hash = "a".repeat(64);
        repo.insert_comp(&hash, Some(2_000), 1_000)
            .await
            .expect("insert");

        // Strictly before the end: active.
        assert!(matches!(
            repo.root_status(&hash, 1_999).await.expect("status"),
            RootStatus::Active(_)
        ));
        // AT the end (exclusive bound): inactive, and distinguishable from unknown.
        assert!(matches!(
            repo.root_status(&hash, 2_000).await.expect("status"),
            RootStatus::Inactive
        ));
        // Open-ended comp never lapses.
        let hash2 = "b".repeat(64);
        repo.insert_comp(&hash2, None, 1_000).await.expect("insert");
        assert!(matches!(
            repo.root_status(&hash2, i64::MAX - 1)
                .await
                .expect("status"),
            RootStatus::Active(_)
        ));
    }

    #[tokio::test]
    async fn h5a_unique_rail_subscription_id() {
        let (_dir, repo) = temp_repo().await;
        let insert_app_store = |sub_id: &'static str| {
            let pool = repo.pool().clone();
            async move {
                sqlx::query(
                    "INSERT INTO subscriptions \
                     (root_pub_hash, rail, rail_subscription_id, status, current_period_end, \
                      created_at, updated_at) \
                     VALUES (?, 'app_store', ?, 'active', NULL, 1, 1)",
                )
                .bind("c".repeat(64))
                .bind(sub_id)
                .execute(&pool)
                .await
            }
        };
        insert_app_store("txn-1").await.expect("first bind");
        // H5(a): one Apple transaction binds at most one row.
        insert_app_store("txn-1")
            .await
            .expect_err("duplicate rail id must refuse");
        // Comp rows (NULL rail id) coexist freely — NULL-distinct semantics.
        let hash = "d".repeat(64);
        repo.insert_comp(&hash, None, 1).await.expect("comp one");
        repo.delete_comp_rows(&hash).await.expect("clear");
        repo.insert_comp(&hash, None, 1).await.expect("comp again");
        repo.insert_comp(&"e".repeat(64), None, 1)
            .await
            .expect("another comp");
    }

    #[tokio::test]
    async fn rebind_bookkeeping_defaults_from_birth() {
        let (_dir, repo) = temp_repo().await;
        let hash = "f".repeat(64);
        repo.insert_comp(&hash, None, 42).await.expect("insert");
        let rows = repo.rows_for_root(&hash).await.expect("rows");
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].rebind_count, 0);
        assert_eq!(rows[0].rebound_at, None);
        assert_eq!(rows[0].created_at, 42);
        assert_eq!(rows[0].rail, Rail::Comp);
        assert_eq!(rows[0].rail_subscription_id, None);
    }

    #[tokio::test]
    async fn unknown_discriminant_refuses_loudly() {
        let (_dir, repo) = temp_repo().await;
        // A future-vocabulary row (bypassing the CHECK via a direct PRAGMA-free
        // path is impossible — so simulate by widening: drop into raw SQL with
        // the CHECK satisfied but parse refusing is unreachable today. Assert
        // the CHECK itself instead: an out-of-vocabulary rail refuses at write.
        let result = sqlx::query(
            "INSERT INTO subscriptions \
             (root_pub_hash, rail, rail_subscription_id, status, current_period_end, \
              created_at, updated_at) \
             VALUES (?, 'stripe', NULL, 'active', NULL, 1, 1)",
        )
        .bind("9".repeat(64))
        .execute(repo.pool())
        .await;
        result.expect_err("out-of-vocabulary rail must refuse at the CHECK");
    }
}
