// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! What `duration_ms` of `network.connection_closed` measures: wall-clock time
//! from the attempt to the close (owed/release-readiness/t13/16).
//!
//! No test here can put the host to sleep. A start moved back stands in for it:
//! time that passed on the wall clock and that this process never saw.

use std::time::Duration;

use time::OffsetDateTime;
use time::format_description::well_known::Rfc3339;

use super::mesh_tests::{PATIENCE, arm, closes, connect, echo_server, rig, rig_with, settled};
use super::proxy::emit_closed;
use super::stop_tests::{Hold, held_rig};

/// The `duration_ms` of a close whose connection started at `started_at`.
async fn recorded_for(started_at: OffsetDateTime) -> u64 {
    let rig = rig(false).await;
    let a = arm(&rig, None).await;
    let reg = rig.proxy.registry.get(a.sandbox).await.unwrap();
    emit_closed(&rig.proxy, a.sandbox, &reg, "e-1", 0, 0, started_at, true).await;
    let closed = closes(&rig, a.sandbox).await;
    assert_eq!(closed.len(), 1);
    closed[0].duration_ms
}

#[tokio::test]
async fn a_close_counts_wall_time_the_process_did_not_see() {
    let hour = Duration::from_secs(3600);
    let recorded = recorded_for(OffsetDateTime::now_utc() - hour).await;
    let recorded = Duration::from_millis(recorded);
    assert!(
        (hour..hour + Duration::from_secs(60)).contains(&recorded),
        "{recorded:?}"
    );
}

/// The wall clock was set back while the connection was open.
#[tokio::test]
async fn a_close_that_reads_before_its_start_records_zero() {
    let ahead = OffsetDateTime::now_utc() + Duration::from_secs(3600);
    assert_eq!(recorded_for(ahead).await, 0);
}

/// The name lookup comes after the attempt and before the `allowed` row.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_tunnels_duration_starts_at_the_attempt() {
    const LOOKUP: Duration = Duration::from_millis(300);
    let rig = rig_with(false, |proxy| {
        proxy.with_resolver_for_tests(|_host, port| async move {
            tokio::time::sleep(LOOKUP).await;
            Ok(vec![([127, 0, 0, 1], port).into()])
        })
    })
    .await;
    let port = echo_server().await;
    let a = arm(&rig, Some(port)).await;
    let (client, status, task) = connect(&rig, a.sandbox, "localhost", port).await;
    assert!(status.contains("200"), "{status}");
    let answered = OffsetDateTime::now_utc();
    drop(client);
    settled(task).await;
    let after_the_answer = OffsetDateTime::now_utc() - answered;

    let recorded = Duration::from_millis(closes(&rig, a.sandbox).await[0].duration_ms);
    // The wall clock may be slewed against the timer: allow it a tenth.
    assert!(
        recorded >= LOOKUP * 9 / 10,
        "{recorded:?}, of which {after_the_answer} came after the answer"
    );
}

/// A reader can check the field: it is the row's end minus its start, however
/// long the audit log takes to write the close.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_duration_is_its_rows_end_minus_its_start() {
    let (rig, held) = held_rig(false, Hold::BeforeTheEvent).await;
    let port = echo_server().await;
    let a = arm(&rig, Some(port)).await;
    let (client, status, task) = connect(&rig, a.sandbox, "localhost", port).await;
    assert!(status.contains("200"), "{status}");
    drop(client);
    tokio::time::timeout(PATIENCE, held.parked.notified())
        .await
        .expect("the close event reaches the log");
    tokio::time::sleep(Duration::from_millis(50)).await;
    held.release.notify_one();
    settled(task).await;

    let (started_at, ended_at): (String, String) =
        sqlx::query_as("SELECT started_at, ended_at FROM network_connections WHERE sandbox_id = ?")
            .bind(a.sandbox.0.to_string())
            .fetch_one(rig.store.pool())
            .await
            .unwrap();
    let at = |s: &str| OffsetDateTime::parse(s, &Rfc3339).unwrap();
    let span = (at(&ended_at) - at(&started_at)).whole_milliseconds();
    assert_eq!(
        i128::from(closes(&rig, a.sandbox).await[0].duration_ms),
        span
    );
}
