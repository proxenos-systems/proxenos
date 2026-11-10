// SPDX-License-Identifier: LicenseRef-Proxenos-Commercial
// Copyright 2026 Proxenos Systems PBC

//! The comp rail's operator semantics (byzantion/10.3): `comp add | list |
//! remove` — direct store writes, deliberately NO admin HTTP endpoint
//! (ADR 0028: the comp rail is the ONE granting mechanism; a network admin
//! surface for it would be an attack surface for the granting mechanism).
//!
//! The functions here are the CLI's whole logic — main.rs only parses args
//! and prints — so the round-trip tests drive this module, not a subprocess.

use crate::store::{CompDelete, Rail, SqliteSubscriptionRepo, StoreError, Subscription};

/// A comp grant's end: open-ended or a dated exclusive bound.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CompUntil {
    /// Never expires (`--until never`) — the operator's own fleet shape.
    Never,
    /// Exclusive end, unix seconds.
    At(i64),
}

/// Why a comp operation refused.
#[derive(Debug, thiserror::Error)]
pub enum CompError {
    /// The underlying store refused.
    #[error(transparent)]
    Store(#[from] StoreError),
    /// The root hash argument is not 64 hex chars.
    #[error("root_pub_hash must be 64 hex chars (SHA-256 of the root's 65-byte SEC1 key)")]
    BadHash,
    /// The `--until` argument is neither `never` nor a `YYYY-MM-DD` date.
    #[error("--until must be `never` or a YYYY-MM-DD date (UTC midnight, exclusive)")]
    BadUntil,
    /// An active comp row already covers this root — explicit `remove` first
    /// (add is deliberately not an upsert; a silent extension would hide the
    /// operator's own prior grant).
    #[error(
        "an active comp row already exists for {root_pub_hash} (id {id}); `comp remove` it first"
    )]
    AlreadyActive {
        /// The root in question.
        root_pub_hash: String,
        /// The existing row.
        id: i64,
    },
}

/// Normalize a hash argument: exactly 64 hex chars, lowercased (the
/// fingerprint convention; uppercase input is operator-friendly-accepted).
pub fn normalize_hash_hex(s: &str) -> Option<String> {
    if s.len() == 64 && s.bytes().all(|b| b.is_ascii_hexdigit()) {
        Some(s.to_ascii_lowercase())
    } else {
        None
    }
}

/// Parse `--until`: `never` | `YYYY-MM-DD` (that date's 00:00:00 UTC, as the
/// EXCLUSIVE end — the grant covers through the prior day).
pub fn parse_until(s: &str) -> Result<CompUntil, CompError> {
    if s == "never" {
        return Ok(CompUntil::Never);
    }
    let format = time::format_description::parse_borrowed::<2>("[year]-[month]-[day]")
        .expect("static format description");
    let date = time::Date::parse(s, &format).map_err(|_| CompError::BadUntil)?;
    Ok(CompUntil::At(date.midnight().assume_utc().unix_timestamp()))
}

/// Grant a comp subscription. Refuses while an active comp row covers the
/// root; expired/removed grants don't block a re-grant. Returns the row id.
pub async fn add(
    repo: &SqliteSubscriptionRepo,
    root_pub_hash: &str,
    until: CompUntil,
    now_unix: i64,
) -> Result<i64, CompError> {
    let hash = normalize_hash_hex(root_pub_hash).ok_or(CompError::BadHash)?;
    for row in repo.rows_for_root(&hash).await? {
        if row.rail == Rail::Comp && row.active_at(now_unix) {
            return Err(CompError::AlreadyActive {
                root_pub_hash: hash,
                id: row.id,
            });
        }
    }
    let until_unix = match until {
        CompUntil::Never => None,
        CompUntil::At(ts) => Some(ts),
    };
    Ok(repo.insert_comp(&hash, until_unix, now_unix).await?)
}

/// Every row in the store (both rails — the operator sees the whole picture).
pub async fn list(repo: &SqliteSubscriptionRepo) -> Result<Vec<Subscription>, CompError> {
    Ok(repo.list_all().await?)
}

/// Revoke a root's comp grants (hard delete — see the store docs). Returns
/// the number of rows removed (0 = nothing to remove; not an error, the
/// operator's intent is already true) and whether the write-ahead log was
/// emptied behind the delete.
pub async fn remove(
    repo: &SqliteSubscriptionRepo,
    root_pub_hash: &str,
) -> Result<CompDelete, CompError> {
    let hash = normalize_hash_hex(root_pub_hash).ok_or(CompError::BadHash)?;
    Ok(repo.delete_comp_rows(&hash).await?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn until_parses_never_dates_and_junk() {
        assert_eq!(parse_until("never").expect("never"), CompUntil::Never);
        // 2027-01-01T00:00:00Z
        assert_eq!(
            parse_until("2027-01-01").expect("date"),
            CompUntil::At(1_798_761_600)
        );
        assert!(matches!(parse_until("tomorrow"), Err(CompError::BadUntil)));
        assert!(matches!(
            parse_until("2027-13-01"),
            Err(CompError::BadUntil)
        ));
        assert!(matches!(parse_until(""), Err(CompError::BadUntil)));
    }

    #[test]
    fn hash_normalizes_and_refuses() {
        let upper = "AB".repeat(32);
        assert_eq!(
            normalize_hash_hex(&upper).expect("mixed case accepted"),
            "ab".repeat(32)
        );
        assert_eq!(normalize_hash_hex("abc"), None);
        assert_eq!(normalize_hash_hex(&"zz".repeat(32)), None);
    }

    async fn temp_repo() -> (tempfile::TempDir, SqliteSubscriptionRepo) {
        let dir = tempfile::TempDir::new().expect("tempdir");
        let pool = crate::store::open(&dir.path().join("test.db"))
            .await
            .expect("open store");
        (dir, SqliteSubscriptionRepo::new(pool))
    }

    #[tokio::test]
    async fn add_refuses_duplicate_active_but_not_expired() {
        let (_dir, repo) = temp_repo().await;
        let hash = "a".repeat(64);
        add(&repo, &hash, CompUntil::At(2_000), 1_000)
            .await
            .expect("first add");
        let err = add(&repo, &hash, CompUntil::Never, 1_500)
            .await
            .expect_err("active grant must block a second add");
        assert!(matches!(err, CompError::AlreadyActive { .. }));
        // Past the dated end the old grant no longer blocks.
        add(&repo, &hash, CompUntil::Never, 2_000)
            .await
            .expect("re-grant after lapse");
    }

    #[tokio::test]
    async fn remove_deletes_comp_rows_only() {
        let (_dir, repo) = temp_repo().await;
        let hash = "b".repeat(64);
        add(&repo, &hash, CompUntil::Never, 1_000)
            .await
            .expect("add");
        // An app_store row for the same root must survive a comp remove.
        sqlx::query(
            "INSERT INTO subscriptions \
             (root_pub_hash, rail, rail_subscription_id, status, current_period_end, \
              created_at, updated_at) \
             VALUES (?, 'app_store', 'txn-keep', 'active', NULL, 1, 1)",
        )
        .bind(&hash)
        .execute(repo.pool())
        .await
        .expect("seed app_store row");

        assert_eq!(remove(&repo, &hash).await.expect("remove").rows, 1);
        assert_eq!(remove(&repo, &hash).await.expect("idempotent").rows, 0);
        let rows = repo.rows_for_root(&hash).await.expect("rows");
        assert_eq!(rows.len(), 1, "the app_store row survives");
        assert_eq!(rows[0].rail, Rail::AppStore);
    }
}
