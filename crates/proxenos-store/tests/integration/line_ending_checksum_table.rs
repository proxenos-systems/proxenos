// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! `Store::open` against stores whose recorded migration checksums came from
//! an LF or a CRLF build: deterministic cases, the sibling of
//! `line_ending_checksum_proptest.rs`. An LF-stamped store opens untouched; a
//! CRLF-stamped one opens and is healed; anything else is refused exactly as
//! sqlx refuses it, and a refused open writes nothing.

use proxenos_store::{Store, StoreError};
use sqlx::migrate::MigrateError;

use crate::fixtures::*;

#[tokio::test]
async fn an_lf_stamped_store_opens_untouched() {
    let tmp = tempfile::TempDir::new().unwrap();
    let ours = embedded();
    // Every store an LF build ever stamped, before and after this change.
    stamp(tmp.path(), &lf_stamped(&ours)).await;
    let store = Store::open(tmp.path()).await.unwrap();
    store.close().await;
    assert_eq!(recorded(tmp.path()).await, lf_stamped(&ours));
}

#[tokio::test]
async fn a_crlf_stamped_store_opens_and_is_healed() {
    let tmp = tempfile::TempDir::new().unwrap();
    let ours = embedded();
    let crlf: Vec<_> = ours.iter().map(|m| (m.version, crlf_stamp(m))).collect();
    stamp(tmp.path(), &crlf).await;
    assert_eq!(recorded(tmp.path()).await, crlf);

    let store = Store::open(tmp.path()).await.unwrap();
    store.close().await;
    assert_eq!(recorded(tmp.path()).await, lf_stamped(&ours));
}

#[tokio::test]
async fn a_partly_crlf_stamped_store_opens_and_is_healed() {
    let tmp = tempfile::TempDir::new().unwrap();
    let ours = embedded();
    let odd: Vec<_> = ours
        .iter()
        .filter(|m| m.version % 2 == 1)
        .map(|m| (m.version, crlf_stamp(m)))
        .collect();
    stamp(tmp.path(), &odd).await;

    let store = Store::open(tmp.path()).await.unwrap();
    store.close().await;
    assert_eq!(recorded(tmp.path()).await, lf_stamped(&ours));
}

#[tokio::test]
async fn any_other_checksum_refuses_and_writes_nothing() {
    let ours = embedded();
    let first = &ours[0];
    let target = &ours[2];
    let next = &ours[3];

    let mut flipped = lf_stamp(target);
    flipped[0] ^= 1;
    let lf = target.sql.as_str().replace('\r', "");
    let cases: Vec<(&str, Vec<u8>)> = vec![
        ("one flipped byte", flipped),
        ("the next migration's CRLF stamp", crlf_stamp(next)),
        ("bare CR line endings", stamp_for(target, "\r")),
        (
            "an extra trailing newline",
            checksum_of(target, format!("{lf}\n")),
        ),
        (
            "CRLF on the first line only",
            checksum_of(target, lf.replacen('\n', "\r\n", 1)),
        ),
        ("all zeroes", vec![0u8; 48]),
        ("empty", Vec::new()),
    ];

    for (name, bad) in cases {
        assert_ne!(bad, lf_stamp(target), "{name}");
        assert_ne!(bad, crlf_stamp(target), "{name}");
        let tmp = tempfile::TempDir::new().unwrap();
        // A CRLF stamp on another version shows the heal is all or nothing.
        stamp(
            tmp.path(),
            &[(first.version, crlf_stamp(first)), (target.version, bad)],
        )
        .await;
        let before = recorded(tmp.path()).await;

        // sqlx names the first mismatching version. With nothing healed that
        // is the CRLF-stamped one; a partial heal would have named the target.
        match Store::open(tmp.path()).await {
            Err(StoreError::Migration(MigrateError::VersionMismatch(v))) => {
                assert_eq!(v, first.version, "{name}");
            }
            Err(other) => panic!("{name}: expected VersionMismatch, got {other:?}"),
            Ok(_) => panic!("{name}: expected VersionMismatch, got Ok"),
        }
        assert_eq!(recorded(tmp.path()).await, before, "{name}");
    }
}

/// A store `run` refuses for another reason is never written, even with a
/// CRLF stamp on another version: an applied version this build does not embed
/// (a newer build's store) and a migration sqlx recorded as failed.
#[tokio::test]
async fn a_store_refused_for_another_reason_is_not_written() {
    let ours = embedded();
    let first = &ours[0];
    let last = ours.last().unwrap();

    // A newer build's store: version 9999 is applied but not embedded here.
    let tmp = tempfile::TempDir::new().unwrap();
    stamp(tmp.path(), &[(first.version, crlf_stamp(first))]).await;
    execute(
        tmp.path(),
        "INSERT INTO _sqlx_migrations (version, description, success, checksum, execution_time) \
         VALUES (9999, 'from a newer build', 1, x'00', 0)",
    )
    .await;
    let before = recorded(tmp.path()).await;
    match Store::open(tmp.path()).await {
        Err(StoreError::Migration(MigrateError::VersionMissing(9999))) => {}
        Err(other) => panic!("expected VersionMissing(9999), got {other:?}"),
        Ok(_) => panic!("expected VersionMissing(9999), got Ok"),
    }
    assert_eq!(recorded(tmp.path()).await, before);

    // A failed migration.
    let tmp = tempfile::TempDir::new().unwrap();
    stamp(tmp.path(), &[(first.version, crlf_stamp(first))]).await;
    execute(
        tmp.path(),
        sqlx::AssertSqlSafe(format!(
            "UPDATE _sqlx_migrations SET success = 0 WHERE version = {}",
            last.version
        )),
    )
    .await;
    let before = recorded(tmp.path()).await;
    match Store::open(tmp.path()).await {
        Err(StoreError::Migration(MigrateError::Dirty(v))) => assert_eq!(v, last.version),
        Err(other) => panic!("expected Dirty, got {other:?}"),
        Ok(_) => panic!("expected Dirty, got Ok"),
    }
    assert_eq!(recorded(tmp.path()).await, before);
}
