// SPDX-License-Identifier: LicenseRef-Proxenos-Commercial
// Copyright 2026 Proxenos Systems PBC

//! The free relay registrations in the store (release-readiness T8.5, ADR 0028
//! rule 6): one row per root, its hash and its end, nothing else.
//!
//! Nothing here logs what it did, to whom or how often ([`crate::basic`] says
//! why). The hourly clean-up is not a route, and it names only a failure.

use std::sync::Arc;

use sqlx::{QueryBuilder, Row as _, Sqlite};

use crate::basic_routes::BasicRelays;
use crate::signer::VoucherSigner;
use crate::store::{RedemptionPolicy, SqliteSubscriptionRepo, StoreError, paid_at};

/// How long a registration lasts at least: 90 days, the longest device
/// certificate, so each signing on the phone comes in time to renew it.
pub const REGISTRATION_MIN_SECS: i64 = 90 * 86_400;

/// The grid a registration's end is rounded up to: 30 days. A row then shows
/// when its mesh registered to 30 days, never to the day.
pub const REGISTRATION_GRID_SECS: i64 = 30 * 86_400;

/// The most registrations stored. A full table refuses new ones and still
/// renews; it protects the disk that the paid rows are written to.
pub const MAX_REGISTRATIONS: i64 = 100_000;

/// How often `serve` cleans up the table, after once at start.
pub const HOUSEKEEPING_INTERVAL: std::time::Duration = std::time::Duration::from_secs(3_600);

/// How often what the routes keep in memory is cleaned up: a caller's address
/// goes at most this long after its window, whether or not anybody asks again.
pub const MEMORY_INTERVAL: std::time::Duration = std::time::Duration::from_secs(60);

/// How many registrations one statement of the clean-up writes. Two values
/// each, far below the 32,766 that SQLite takes.
const ROWS_PER_INSERT: usize = 1_000;

/// The end of a registration made or renewed at `now`: 90 days on, then up to
/// the grid, so 90 to 120 days.
pub fn registration_end(now_unix: i64) -> i64 {
    let earliest = now_unix.saturating_add(REGISTRATION_MIN_SECS);
    match earliest.rem_euclid(REGISTRATION_GRID_SECS) {
        0 => earliest,
        past => earliest.saturating_add(REGISTRATION_GRID_SECS - past),
    }
}

/// What [`SqliteSubscriptionRepo::register_basic`] did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BasicRegister {
    /// The root is registered until `expires_at`.
    Registered {
        /// Unix seconds, exclusive.
        expires_at: i64,
        /// It held no live registration before. What the daily total counts.
        new: bool,
    },
    /// The root is entitled to paid relays; nothing was written.
    AlreadyPaid,
    /// [`MAX_REGISTRATIONS`] are stored and this would add one.
    Full,
}

impl SqliteSubscriptionRepo {
    /// Register a root, or extend the registration it holds; an end is never
    /// moved back.
    ///
    /// Whether the root has paid, whether there is room, and the write are one
    /// transaction, IMMEDIATE for the reason on
    /// [`SqliteSubscriptionRepo::bind_app_store_transaction`]: a purchase or
    /// another registration cannot land between them.
    ///
    /// "Paid" is what `/v1/voucher` would mint for, not any live row: a mesh
    /// whose row this deployment does not redeem gets no paid voucher, so it
    /// must not be refused the free relays because of it.
    pub async fn register_basic(
        &self,
        root_pub_hash: &str,
        policy: RedemptionPolicy,
        now_unix: i64,
    ) -> Result<BasicRegister, StoreError> {
        let mut tx = self.pool().begin_with("BEGIN IMMEDIATE").await?;
        if paid_at(&mut tx, root_pub_hash, now_unix, policy).await? {
            return Ok(BasicRegister::AlreadyPaid);
        }
        let held: Option<i64> =
            sqlx::query("SELECT expires_at FROM basic_registrations WHERE root_pub_hash = ?")
                .bind(root_pub_hash)
                .fetch_optional(&mut *tx)
                .await?
                .map(|row| row.try_get(0))
                .transpose()?;
        // A row that has expired and is not deleted yet is reused, so it needs
        // no room; every other new registration does.
        if held.is_none() {
            let stored: i64 = sqlx::query("SELECT COUNT(*) FROM basic_registrations")
                .fetch_one(&mut *tx)
                .await?
                .try_get(0)?;
            if stored >= MAX_REGISTRATIONS {
                return Ok(BasicRegister::Full);
            }
        }
        let end = registration_end(now_unix);
        let expires_at = held.map_or(end, |held| held.max(end));
        sqlx::query(
            "INSERT INTO basic_registrations (root_pub_hash, expires_at) VALUES (?1, ?2) \
             ON CONFLICT (root_pub_hash) DO UPDATE SET expires_at = excluded.expires_at",
        )
        .bind(root_pub_hash)
        .bind(expires_at)
        .execute(&mut *tx)
        .await?;
        tx.commit().await?;
        Ok(BasicRegister::Registered {
            expires_at,
            new: held.is_none_or(|held| held <= now_unix),
        })
    }

    /// Extend a live registration and return its end; an end is never moved
    /// back. `None` for a root that has none, and just the same for one whose
    /// registration has expired: nothing is written for either.
    ///
    /// A root that has paid since is extended too (ADR 0028 rule 6: the free
    /// row survives a purchase).
    ///
    /// A transaction for one statement, for the reason on
    /// [`SqliteSubscriptionRepo::delete_basic`]. The commit is a step of its own,
    /// so one that fails, on a full disk say, is an error here.
    pub async fn renew_basic(
        &self,
        root_pub_hash: &str,
        now_unix: i64,
    ) -> Result<Option<i64>, StoreError> {
        let mut tx = self.pool().begin_with("BEGIN IMMEDIATE").await?;
        let mut renewed = sqlx::query(
            "UPDATE basic_registrations SET expires_at = MAX(expires_at, ?1) \
             WHERE root_pub_hash = ?2 AND expires_at > ?3 RETURNING expires_at",
        )
        .bind(registration_end(now_unix))
        .bind(root_pub_hash)
        .bind(now_unix)
        .fetch_all(&mut *tx)
        .await?;
        tx.commit().await?;
        Ok(renewed.pop().map(|row| row.try_get(0)).transpose()?)
    }

    /// Delete a root's registration, if it has one. Whether it had is not
    /// returned: the answer to the caller must not say.
    ///
    /// The row's bytes stay until the write-ahead log is written back: the page
    /// that zeroes them goes to the log first. The hourly clean-up does that and
    /// empties the log, never this function: a caller could make the service do
    /// it at will.
    ///
    /// A transaction for one statement, because a caller can hang up while the
    /// database is locked. The driver takes back a BEGIN that nobody waits for
    /// any more; a lone DELETE would still run once the lock is free, and could
    /// take a registration made in the meantime.
    pub async fn delete_basic(&self, root_pub_hash: &str) -> Result<(), StoreError> {
        let mut tx = self.pool().begin_with("BEGIN IMMEDIATE").await?;
        sqlx::query("DELETE FROM basic_registrations WHERE root_pub_hash = ?")
            .bind(root_pub_hash)
            .execute(&mut *tx)
            .await?;
        tx.commit().await?;
        Ok(())
    }

    /// The end of the registration stored for a root, live or expired.
    pub async fn basic_registration(&self, root_pub_hash: &str) -> Result<Option<i64>, StoreError> {
        let row = sqlx::query("SELECT expires_at FROM basic_registrations WHERE root_pub_hash = ?")
            .bind(root_pub_hash)
            .fetch_optional(self.pool())
            .await?;
        Ok(row.map(|row| row.try_get(0)).transpose()?)
    }

    /// Delete every registration that has expired at `now`, write the others
    /// again in the order of their hashes, then empty the write-ahead log.
    /// Returns whether the log was emptied.
    ///
    /// The table is written again because SQLite puts each new row in front of
    /// the last one in its page: beside the daily totals, a copy of the file
    /// would show on which day a mesh registered (ADR 0028 rule 6). It is one
    /// transaction, so a failure or a drop on the way leaves every row.
    ///
    /// A clock that is wrong and far ahead deletes live registrations. Unlike a
    /// paid row they are not held against that: nothing was paid, and the phone
    /// registers the mesh again.
    pub async fn sweep_basic_registrations(&self, now_unix: i64) -> Result<bool, StoreError> {
        let mut tx = self.pool().begin_with("BEGIN IMMEDIATE").await?;
        sqlx::query("DELETE FROM basic_registrations WHERE expires_at <= ?")
            .bind(now_unix)
            .execute(&mut *tx)
            .await?;
        // Held here and not in a temporary table, which SQLite may put in a file.
        let rows: Vec<(String, i64)> = sqlx::query_as(
            "SELECT root_pub_hash, expires_at FROM basic_registrations ORDER BY root_pub_hash",
        )
        .fetch_all(&mut *tx)
        .await?;
        sqlx::query("DELETE FROM basic_registrations")
            .execute(&mut *tx)
            .await?;
        for some in rows.chunks(ROWS_PER_INSERT) {
            QueryBuilder::<Sqlite>::new(
                "INSERT INTO basic_registrations (root_pub_hash, expires_at) ",
            )
            .push_values(some, |mut row, (root_pub_hash, expires_at)| {
                row.push_bind(root_pub_hash).push_bind(expires_at);
            })
            .build()
            .persistent(false)
            .execute(&mut *tx)
            .await?;
        }
        let stored: i64 = sqlx::query("SELECT COUNT(*) FROM basic_registrations")
            .fetch_one(&mut *tx)
            .await?
            .try_get(0)?;
        if usize::try_from(stored) != Ok(rows.len()) {
            return Err(StoreError::RegistrationsLost);
        }
        tx.commit().await?;
        Ok(self.truncate_wal().await)
    }
}

/// Make what the free routes need, if `signer` configures them, and start the
/// clean-ups in a task that lives as long as the process: of their memory every
/// [`MEMORY_INTERVAL`], and of the table once before this returns and then every
/// `every`. `serve` calls this once, before it takes a request. The table is
/// cleaned without a `signer` too, so that switching the routes off leaves no row
/// behind its end.
///
/// One function for both, so that `serve` cannot mount the routes and forget to
/// clean their memory.
pub async fn start_basic_relays(
    repo: SqliteSubscriptionRepo,
    signer: Option<Arc<dyn VoucherSigner>>,
    every: std::time::Duration,
) -> (Option<Arc<BasicRelays>>, tokio::task::JoinHandle<()>) {
    let basic = signer.map(|signer| Arc::new(BasicRelays::new(signer, &repo)));
    clean_up(&repo).await;
    let cleaned = basic.clone();
    let cleaning = tokio::spawn(async move {
        let after = |wait| tokio::time::interval_at(tokio::time::Instant::now() + wait, wait);
        let (mut table, mut memory) = (after(every), after(MEMORY_INTERVAL));
        loop {
            tokio::select! {
                _ = table.tick() => clean_up(&repo).await,
                _ = memory.tick() => {
                    if let Some(basic) = &cleaned {
                        basic.forget_elapsed(crate::routes::now_unix());
                    }
                }
            }
        }
    });
    (basic, cleaning)
}

/// How many rows went is not logged: with an hourly line, a small number would
/// say when single meshes ended.
async fn clean_up(repo: &SqliteSubscriptionRepo) {
    let Ok(now) = i64::try_from(crate::routes::now_unix()) else {
        return;
    };
    match repo.sweep_basic_registrations(now).await {
        Ok(true) => {}
        Ok(false) => tracing::warn!(
            event = "basic_housekeeping",
            "the write-ahead log was not emptied; the next clean-up tries again"
        ),
        Err(error) => tracing::warn!(
            event = "basic_housekeeping_failed",
            %error,
            "cleaning up the free relay registrations failed; the next clean-up retries"
        ),
    }
}
