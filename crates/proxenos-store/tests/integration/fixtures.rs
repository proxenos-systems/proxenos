// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! Shared helpers: the embedded migrations, the checksums an LF and a CRLF
//! build stamp for them, and direct reads and writes of `_sqlx_migrations`.

use std::path::Path;

use proxenos_store::Store;
use sqlx::migrate::Migration;
use sqlx::sqlite::{SqliteConnectOptions, SqlitePoolOptions};
use sqlx::{AssertSqlSafe, SqlSafeStr};

pub fn embedded() -> Vec<Migration> {
    sqlx::migrate!("./migrations").iter().cloned().collect()
}

/// The checksum sqlx stamps for `m`'s SQL with every line ending `eol`,
/// derived from whichever form this checkout embeds, so the tests hold on a
/// CRLF checkout too.
pub fn stamp_for(m: &Migration, eol: &str) -> Vec<u8> {
    checksum_of(m, m.sql.as_str().replace('\r', "").replace('\n', eol))
}

/// What an LF build stamps, and what every build records now.
pub fn lf_stamp(m: &Migration) -> Vec<u8> {
    stamp_for(m, "\n")
}

/// What a CRLF checkout's build (the 0.29.0 Windows bundle) stamped.
pub fn crlf_stamp(m: &Migration) -> Vec<u8> {
    stamp_for(m, "\r\n")
}

/// The checksum `m` gets when its SQL is `sql` instead.
pub fn checksum_of(m: &Migration, sql: String) -> Vec<u8> {
    Migration::new(
        m.version,
        m.description.clone(),
        m.migration_type,
        AssertSqlSafe(sql).into_sql_str(),
        m.no_tx,
    )
    .checksum
    .to_vec()
}

pub fn lf_stamped(migrations: &[Migration]) -> Vec<(i64, Vec<u8>)> {
    migrations
        .iter()
        .map(|m| (m.version, lf_stamp(m)))
        .collect()
}

/// Create the store in `dir`, then overwrite the recorded checksum of each
/// listed version.
pub async fn stamp(dir: &Path, checksums: &[(i64, Vec<u8>)]) {
    let store = Store::open(dir).await.unwrap();
    for (version, checksum) in checksums {
        sqlx::query("UPDATE _sqlx_migrations SET checksum = ? WHERE version = ?")
            .bind(checksum)
            .bind(version)
            .execute(store.pool())
            .await
            .unwrap();
    }
    store.close().await;
}

/// Run raw SQL against the store in `dir` past `Store::open`, which refuses
/// some of the shapes the tests arrange.
pub async fn execute(dir: &Path, sql: impl SqlSafeStr) {
    let pool = SqlitePoolOptions::new()
        .connect_with(SqliteConnectOptions::new().filename(dir.join("state.db")))
        .await
        .unwrap();
    sqlx::query(sql).execute(&pool).await.unwrap();
    pool.close().await;
}

/// The recorded checksums, read past `Store::open` so a refused store can be
/// inspected too.
pub async fn recorded(dir: &Path) -> Vec<(i64, Vec<u8>)> {
    let pool = SqlitePoolOptions::new()
        .connect_with(
            SqliteConnectOptions::new()
                .filename(dir.join("state.db"))
                .read_only(true),
        )
        .await
        .unwrap();
    let rows = sqlx::query_as("SELECT version, checksum FROM _sqlx_migrations ORDER BY version")
        .fetch_all(&pool)
        .await
        .unwrap();
    pool.close().await;
    rows
}
