// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! Table twin of `time_sort_key_proptest.rs` (owed release-readiness/t13/174):
//! stored timestamps whose texts differ in length, in the order of their
//! instants. SQLite must order and compare them so by `time_sort_key`.

use proxenos_store::{format_rfc3339, parse_rfc3339, time_sort_key};
use sqlx::sqlite::SqlitePoolOptions;

/// Ascending. Each neighbour pair is one case.
const ASCENDING: [&str; 9] = [
    "2026-12-24T10:00:04.999999999Z",
    "2026-12-24T10:00:05Z",
    "2026-12-24T10:00:05.000000001Z",
    "2026-12-24T10:00:05.12Z",
    "2026-12-24T10:00:05.123456Z",
    "2026-12-24T10:00:05.1234567Z",
    "2026-12-24T10:00:05.9Z",
    "2026-12-24T10:00:06Z",
    "2027-01-01T00:00:00Z",
];

#[tokio::test]
async fn stored_times_sort_and_compare_as_instants_table() {
    // One connection: each `sqlite::memory:` connection is its own database.
    let pool = SqlitePoolOptions::new()
        .max_connections(1)
        .connect("sqlite::memory:")
        .await
        .unwrap();
    sqlx::query("CREATE TABLE t (at TEXT NOT NULL)")
        .execute(&pool)
        .await
        .unwrap();
    for text in ASCENDING.iter().rev() {
        // The rows hold what a store writes: this formatter's text.
        let stored = format_rfc3339(parse_rfc3339(text).unwrap()).unwrap();
        assert_eq!(&stored, text, "INSTRUMENT: not a stored form");
        sqlx::query("INSERT INTO t (at) VALUES (?)")
            .bind(stored)
            .execute(&pool)
            .await
            .unwrap();
    }
    let sorted: Vec<String> = sqlx::query_scalar(&format!(
        "SELECT at FROM t ORDER BY {}",
        time_sort_key("at")
    ))
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(sorted, ASCENDING);

    let key = time_sort_key("?");
    for (i, a) in ASCENDING.iter().enumerate() {
        for (j, b) in ASCENDING.iter().enumerate() {
            let (less, equal): (bool, bool) =
                sqlx::query_as(&format!("SELECT {key} < {key}, {key} = {key}"))
                    .bind(a)
                    .bind(b)
                    .bind(a)
                    .bind(b)
                    .fetch_one(&pool)
                    .await
                    .unwrap();
            assert_eq!((less, equal), (i < j, i == j), "{a} and {b}");
        }
    }
}
