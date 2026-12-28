// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! Any two stored timestamps compare in SQLite, by `time_sort_key`, as the
//! instants they name (owed release-readiness/t13/174).

use proptest::prelude::*;
use proxenos_store::{format_rfc3339, time_sort_key};
use sqlx::sqlite::SqlitePoolOptions;
use time::OffsetDateTime;

/// A whole second, or a fraction of exactly 1 to 9 digits (the last one is not
/// zero), each length as likely as the others. The digits before the last are
/// all the same, and the seconds are few, so one text is often the beginning of
/// the other.
fn instant() -> impl Strategy<Value = OffsetDateTime> {
    (0i128..2, 0u32..=9, 0i128..3, 1i128..=9).prop_map(|(second, digits, digit, last)| {
        let fraction = match digits {
            0 => 0,
            n => {
                let before = (1..n).fold(0, |sum, _| sum * 10 + digit);
                (before * 10 + last) * 10i128.pow(9 - n)
            }
        };
        let at = (1_798_106_405 + second) * 1_000_000_000 + fraction;
        OffsetDateTime::from_unix_timestamp_nanos(at).unwrap()
    })
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(1024))]
    #[test]
    fn stored_times_compare_as_instants(a in instant(), b in instant()) {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        let (x, y) = (format_rfc3339(a).unwrap(), format_rfc3339(b).unwrap());
        let key = time_sort_key("?");
        let (less, equal): (bool, bool) = runtime.block_on(async {
            let pool = SqlitePoolOptions::new()
                .max_connections(1)
                .connect("sqlite::memory:")
                .await
                .unwrap();
            sqlx::query_as(sqlx::AssertSqlSafe(format!("SELECT {key} < {key}, {key} = {key}")))
                .bind(&x)
                .bind(&y)
                .bind(&x)
                .bind(&y)
                .fetch_one(&pool)
                .await
                .unwrap()
        });
        prop_assert_eq!((less, equal), (a < b, a == b), "{} and {}", x, y);
    }
}
