// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! Regression witnesses from the independent gortyn/4.2 security review.

use super::*;
use proxenos_audit::{AuditEntry, AuditError, AuditEvent, ChainVerification};
use std::time::Duration;

struct HeldAudit {
    inner: Arc<SqliteAuditLog>,
    kind: &'static str,
    entered: tokio::sync::Notify,
    release: tokio::sync::Notify,
    appended: tokio::sync::Notify,
}

#[async_trait::async_trait]
impl AuditLog for HeldAudit {
    async fn append(&self, event: AuditEvent) -> Result<AuditEntry, AuditError> {
        if event.kind == self.kind {
            self.entered.notify_one();
            self.release.notified().await;
        }
        let result = self.inner.append(event).await;
        self.appended.notify_one();
        result
    }

    async fn query(&self, query: AuditQuery) -> Result<Vec<AuditEntry>, AuditError> {
        self.inner.query(query).await
    }

    async fn verify_chain(&self, full: bool) -> Result<ChainVerification, AuditError> {
        self.inner.verify_chain(full).await
    }
}

#[tokio::test]
async fn cancelled_verdict_denial_keeps_both_audit_rows() {
    let mut rig = Rig::new(EnforcePosture::On).await;
    rig.install(1, rig.binding(&[PEER]));
    let held = Arc::new(HeldAudit {
        inner: rig.audit.clone(),
        kind: "grant.denied",
        entered: tokio::sync::Notify::new(),
        release: tokio::sync::Notify::new(),
        appended: tokio::sync::Notify::new(),
    });
    Arc::get_mut(&mut rig.handler.inner).unwrap().audit = held.clone();
    let mut session = rig.accept(endpoint(2)).await;
    let set = rig.snapshot();
    let message = sign_request(&rig.key, &sshsig("not-git"));
    let request = tokio::spawn(async move {
        session
            .request(endpoint(2), set, message.into(), &Sink::ok())
            .await
    });
    tokio::time::timeout(Duration::from_secs(2), held.entered.notified())
        .await
        .unwrap();
    request.abort();
    assert!(request.await.err().unwrap().is_cancelled());
    held.release.notify_one();
    tokio::time::timeout(Duration::from_secs(2), async {
        loop {
            held.appended.notified().await;
            if !rig.rows().await.is_empty() {
                break;
            }
        }
    })
    .await
    .expect("a detached denial must finish BOTH audit rows after cancellation");
    let denials = rig.denials().await;
    let rows = rig.rows().await;
    assert_eq!(denials.len(), 1);
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].reason, "no_matching_grant");
    assert_eq!(rows[0].peer_device_uuid, PEER);
    assert_eq!(rows[0].request_index, Some(0));
    assert_eq!(rows[0].correlation_id, open_frame().correlation_id);
    assert_ne!(rows[0].connection_id, rows[0].correlation_id);
    assert_eq!(rows[0].suppressed, denials[0].suppressed);
    assert_eq!(
        rows[0].key_fingerprint,
        Fingerprint::of_blob(&rig.key.public_blob()).to_string()
    );
    assert!(rig.seen.lock().unwrap().is_empty());
}

#[tokio::test]
async fn spent_requests_keep_outcomes_when_upstream_is_unavailable() {
    within_one_window(|| async {
        let rig = Rig::new(EnforcePosture::On).await;
        let count = AGENT_REFUSAL_EVENTS_PER_WINDOW + 2;
        rig.install_marked(1, rig.binding(&[PEER]), false, Some(count));
        std::fs::remove_file(&rig.handler.inner.upstream).unwrap();
        let start = window();
        for _ in 0..count {
            let mut session = rig.accept(endpoint(2)).await;
            let outcome = session.request(endpoint(2), rig.snapshot(),
                sign_request(&rig.key, &sshsig("git")).into(), &Sink::ok()).await;
            assert!(matches!(outcome, AgentOutcome::Refused { reason } | AgentOutcome::RefusedThenEnd { reason } if reason == "upstream_unavailable"));
        }
        if window() != start { return false; }
        let rows = rig.rows().await;
        assert_eq!(rig.allows().await.len(), count as usize);
        assert_eq!(rows.len(), count as usize, "spent requests must never lose their outcome to the refusal budget");
        assert!(rows.iter().all(|row| row.suppressed.is_none()));
        let mut session = rig.accept(endpoint(2)).await;
        let exhausted = session.request(endpoint(2), rig.snapshot(),
            sign_request(&rig.key, &sshsig("git")).into(), &Sink::ok()).await;
        assert!(matches!(exhausted, AgentOutcome::Refused { reason } if reason == "budget_exhausted"));
        true
    }).await;
}

#[tokio::test]
async fn every_verdict_refusal_warns_even_after_audit_budget_exhaustion() {
    let log = tempfile::NamedTempFile::new().unwrap();
    // Thread-local, never global: a second global install panics under a
    // shared-process runner (plain `cargo test`, `gate.sh`'s fallback), and a
    // global sink would count other tests' lines (gortyn/4.6 review F-51).
    let _subscriber = tracing::subscriber::set_default(
        tracing_subscriber::fmt()
            .without_time()
            .with_ansi(false)
            .with_writer(log.reopen().unwrap())
            .finish(),
    );
    let rig = Rig::new(EnforcePosture::On).await;
    rig.install(1, rig.binding(&[PEER]));
    let mut session = rig.accept(endpoint(2)).await;
    let count = AGENT_REFUSAL_EVENTS_PER_WINDOW + 2;
    for _ in 0..count {
        let _ = session
            .request(
                endpoint(2),
                rig.snapshot(),
                sign_request(&rig.key, &sshsig("not-git")).into(),
                &Sink::ok(),
            )
            .await;
    }
    let logs = std::fs::read_to_string(log.path()).unwrap();
    assert_eq!(
        logs.matches("agent tenant refused a request").count(),
        count as usize,
        "every refusal must WARN even when its audit pair is withheld"
    );
}

#[tokio::test]
async fn cancelled_counted_allow_keeps_spend_and_no_terminal_request_row() {
    for cancel_at_audit in [true, false] {
        let mut rig = Rig::with_members(EnforcePosture::On, &[(SEAT, 1), (PEER, 2)], true).await;
        rig.install_marked(1, rig.binding(&[PEER]), false, Some(1));
        let held = Arc::new(HeldAudit {
            inner: rig.audit.clone(),
            kind: "grant.allowed",
            entered: tokio::sync::Notify::new(),
            release: tokio::sync::Notify::new(),
            appended: tokio::sync::Notify::new(),
        });
        if cancel_at_audit {
            Arc::get_mut(&mut rig.handler.inner).unwrap().audit = held.clone();
        }
        let mut session = rig.accept(endpoint(2)).await;
        let set = rig.snapshot();
        let message = sign_request(&rig.key, &sshsig("git"));
        let request = tokio::spawn(async move {
            session
                .request(endpoint(2), set, message.into(), &Sink::ok())
                .await
        });
        let entered = if cancel_at_audit {
            &held.entered
        } else {
            &rig.entered
        };
        tokio::time::timeout(Duration::from_secs(2), entered.notified())
            .await
            .unwrap();
        request.abort();
        assert!(request.await.err().unwrap().is_cancelled());
        if cancel_at_audit {
            held.release.notify_one();
            tokio::time::timeout(Duration::from_secs(2), held.appended.notified())
                .await
                .expect(
                    "the spend's grant.allowed must still land after the request is \
                     cancelled: the verdict and its row belong to a DETACHED task",
                );
        } else {
            // Let the HELD upstream answer. A forward that outlived the
            // cancellation would now read the signature and write its served
            // row; waiting only while the upstream can never answer would pass
            // it. The upstream connection closing is the forward's end.
            rig.release.notify_one();
            tokio::time::timeout(Duration::from_secs(2), async {
                while rig.upstream_closed.lock().unwrap().is_empty() {
                    tokio::time::sleep(Duration::from_millis(5)).await;
                }
            })
            .await
            .expect("the cancelled forward's upstream connection closes");
            // A forward that outlived the cancellation appends from a detached
            // task after its upstream closes; give it a bounded window to show.
            let quiet = tokio::time::Instant::now() + Duration::from_millis(500);
            while tokio::time::Instant::now() < quiet {
                assert!(
                    rig.rows().await.is_empty(),
                    "a row appeared after the release"
                );
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
        }
        assert_eq!(rig.allows().await.len(), 1);
        assert!(rig.allows().await[0].counted);
        assert!(
            rig.rows().await.is_empty(),
            "an abandoned authorized forward has no terminal outcome"
        );
        let mut retry = rig.accept(endpoint(2)).await;
        let outcome = retry
            .request(
                endpoint(2),
                rig.snapshot(),
                sign_request(&rig.key, &sshsig("git")).into(),
                &Sink::ok(),
            )
            .await;
        assert!(
            matches!(outcome, AgentOutcome::Refused { reason } if reason == "budget_exhausted")
        );
    }
}

/// The control that makes the release above mean something: the SAME held
/// forward, released WITHOUT a cancellation, is served and writes its row. So
/// "released, and still no row" is an observation the rig can make, not a
/// row the upstream could never have produced.
#[tokio::test]
async fn a_held_forward_released_without_cancellation_writes_its_row() {
    let rig = Rig::with_members(EnforcePosture::On, &[(SEAT, 1), (PEER, 2)], true).await;
    rig.install_marked(1, rig.binding(&[PEER]), false, Some(1));
    let mut session = rig.accept(endpoint(2)).await;
    let set = rig.snapshot();
    let message = sign_request(&rig.key, &sshsig("git"));
    let request = tokio::spawn(async move {
        session
            .request(endpoint(2), set, message.into(), &Sink::ok())
            .await
    });
    tokio::time::timeout(Duration::from_secs(2), rig.entered.notified())
        .await
        .unwrap();
    rig.release.notify_one();
    let outcome = tokio::time::timeout(Duration::from_secs(2), request)
        .await
        .unwrap()
        .unwrap();
    assert!(
        matches!(outcome, AgentOutcome::Reply(_)),
        "{}",
        describe(&outcome)
    );
    let rows = rig.rows().await;
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].outcome, "served");
}

/// A JUDGED row outlives its request's cancellation: `record_request` writes
/// from a detached task, so a FIN, reset or second frame — the requester's to
/// send — cannot delete the served row of a signature that was released. Held
/// at the `agent.request` append itself, the request is aborted, and the row
/// still lands once the append is released.
#[tokio::test]
async fn a_judged_row_survives_its_requests_cancellation() {
    let mut rig = Rig::new(EnforcePosture::On).await;
    rig.install(1, rig.binding(&[PEER]));
    let held = Arc::new(HeldAudit {
        inner: rig.audit.clone(),
        kind: "agent.request",
        entered: tokio::sync::Notify::new(),
        release: tokio::sync::Notify::new(),
        appended: tokio::sync::Notify::new(),
    });
    Arc::get_mut(&mut rig.handler.inner).unwrap().audit = held.clone();
    let mut session = rig.accept(endpoint(2)).await;
    let set = rig.snapshot();
    let message = sign_request(&rig.key, &sshsig("git"));
    let request = tokio::spawn(async move {
        session
            .request(endpoint(2), set, message.into(), &Sink::ok())
            .await
    });
    tokio::time::timeout(Duration::from_secs(2), held.entered.notified())
        .await
        .expect("the served row reaches its append");
    request.abort();
    // Also the "row BEFORE the reply" pin: the request must still be parked
    // on its row's append when it is aborted. One that had already returned
    // released its reply before its row was written.
    assert!(
        request
            .await
            .err()
            .expect("the reply must not be released before its row is written")
            .is_cancelled()
    );
    held.release.notify_one();
    tokio::time::timeout(Duration::from_secs(2), async {
        while rig.rows().await.is_empty() {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    })
    .await
    .expect("a judged row must land after its request is cancelled");
    let rows = rig.rows().await;
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].outcome, "served");
}

#[tokio::test]
async fn uncounted_upstream_refusals_still_obey_the_budget() {
    within_one_window(|| async {
        let rig = Rig::new(EnforcePosture::On).await;
        rig.install(1, rig.binding(&[PEER]));
        std::fs::remove_file(&rig.handler.inner.upstream).unwrap();
        let start = window();
        for _ in 0..AGENT_REFUSAL_EVENTS_PER_WINDOW + 2 {
            let mut session = rig.accept(endpoint(2)).await;
            let _ = session
                .request(
                    endpoint(2),
                    rig.snapshot(),
                    sign_request(&rig.key, &sshsig("git")).into(),
                    &Sink::ok(),
                )
                .await;
        }
        if window() != start {
            return false;
        }
        assert_eq!(
            rig.rows().await.len(),
            AGENT_REFUSAL_EVENTS_PER_WINDOW as usize
        );
        assert!(rig.rows().await.iter().all(|row| row.suppressed == Some(0)));
        true
    })
    .await;
}

/// Use a separate tracker from the fixture's handler. Otherwise retaining
/// `rig` to query its store would keep its producer token live and make a
/// missing writer registration look like a successful shutdown drain.
fn shutdown_handler(
    rig: &Rig,
    held: &Arc<HeldAudit>,
    work: &tokio_util::task::TaskTracker,
) -> KernelAgentHandler {
    KernelAgentHandler::new(
        rig.plane.clone(),
        held.clone(),
        rig.handler.inner.pins.clone(),
        rig.handler.inner.upstream.clone(),
        endpoint(1),
        work.clone(),
    )
}

fn hold_shutdown_row(rig: &Rig, kind: &'static str) -> Arc<HeldAudit> {
    Arc::new(HeldAudit {
        inner: rig.audit.clone(),
        kind,
        entered: tokio::sync::Notify::new(),
        release: tokio::sync::Notify::new(),
        appended: tokio::sync::Notify::new(),
    })
}

async fn drain_is_pending<F: std::future::Future>(mut drain: std::pin::Pin<&mut F>) {
    // Poll exactly once: no sleep or scheduler window stands in for the
    // producer/worker still owning its shutdown registration.
    let state = std::future::poll_fn(|cx| {
        std::task::Poll::Ready(std::future::Future::poll(drain.as_mut(), cx))
    })
    .await;
    assert!(
        state.is_pending(),
        "shutdown passed an unfinished agent writer or producer"
    );
}

#[tokio::test]
async fn shutdown_keeps_a_cancelled_counted_verdict_before_pool_close() {
    let mut rig = Rig::new(EnforcePosture::On).await;
    rig.install_marked(1, rig.binding(&[PEER]), false, Some(1));
    let work = tokio_util::task::TaskTracker::new();
    let held = hold_shutdown_row(&rig, "grant.allowed");
    let handler = shutdown_handler(&rig, &held, &work);
    let AgentOpenVerdict::Accepted(mut session) = handler
        .open(endpoint(2), rig.snapshot(), open_frame())
        .await
    else {
        panic!("the counted requester must be admitted");
    };
    let set = rig.snapshot();
    let message = sign_request(&rig.key, &sshsig("git"));
    let stopping = tokio_util::sync::CancellationToken::new();
    let stop_request = stopping.clone();
    let request = tokio::spawn(async move {
        let sink = Sink::ok();
        tokio::select! {
            _ = stop_request.cancelled() => {},
            _ = session.request(endpoint(2), set, message.into(), &sink) => {
                panic!("the verdict append is held");
            }
        }
        session.ended(AgentStreamEnd::MeshClosed, 1).await;
    });
    tokio::time::timeout(Duration::from_secs(2), held.entered.notified())
        .await
        .unwrap();
    let spent: i64 = sqlx::query_scalar("SELECT SUM(spent) FROM grant_use_ledger")
        .fetch_one(rig._store.pool())
        .await
        .unwrap();
    assert_eq!(
        spent, 1,
        "the real ledger commit precedes the held verdict row"
    );
    stopping.cancel();
    request.await.unwrap();
    drop(handler);
    assert!(rig.seen.lock().unwrap().is_empty());
    assert!(rig.rows().await.is_empty());

    // The stream and every tracked handler/session producer are gone. Only
    // the detached verdict may keep this drain from closing the real pool.
    let placeholder_dir = tempfile::tempdir().unwrap();
    let placeholder = proxenos_store::Store::open(placeholder_dir.path())
        .await
        .unwrap();
    let store = std::mem::replace(&mut rig._store, placeholder);
    let drain = async {
        work.close();
        work.wait().await;
        store.close().await;
    };
    tokio::pin!(drain);
    drain_is_pending(drain.as_mut()).await;
    held.release.notify_one();
    tokio::time::timeout(Duration::from_secs(2), drain)
        .await
        .unwrap();
    // Under the untracked-worker splice the drain can finish before that
    // worker. Observe its actual exit before reopening the persisted chain.
    tokio::time::timeout(Duration::from_secs(2), async {
        while Arc::strong_count(&held) > 1 {
            tokio::task::yield_now().await;
        }
    })
    .await
    .unwrap();
    let reopened = proxenos_store::Store::open(rig._dir.path()).await.unwrap();
    let audit = SqliteAuditLog::open(reopened.pool().clone()).await.unwrap();
    let rows = audit.query(AuditQuery::default()).await.unwrap();
    assert_eq!(
        rows.iter()
            .filter(|row| row.event_kind == "grant.allowed")
            .count(),
        1,
        "a counted spend must keep its grant.allowed through orderly shutdown"
    );
    assert_eq!(
        rows.iter()
            .filter(|row| row.event_kind == "agent.connection_closed")
            .count(),
        1
    );
    assert!(!rows.iter().any(|row| row.event_kind == "agent.request"));
    let spent: i64 = sqlx::query_scalar("SELECT SUM(spent) FROM grant_use_ledger")
        .fetch_one(reopened.pool())
        .await
        .unwrap();
    assert_eq!(spent, 1);
    reopened.close().await;
}

#[tokio::test]
async fn shutdown_waits_for_a_session_before_its_last_close_writer_exists() {
    let rig = Rig::new(EnforcePosture::On).await;
    rig.install(1, rig.binding(&[PEER]));
    let work = tokio_util::task::TaskTracker::new();
    let held = hold_shutdown_row(&rig, "agent.connection_closed");
    let handler = shutdown_handler(&rig, &held, &work);
    let AgentOpenVerdict::Accepted(session) = handler
        .open(endpoint(2), rig.snapshot(), open_frame())
        .await
    else {
        panic!("the requester must be admitted");
    };
    drop(handler);
    work.close();
    let drain = work.wait();
    tokio::pin!(drain);
    drain_is_pending(drain.as_mut()).await;

    // Shutdown has already started waiting, but no writer existed yet. The
    // session is a producer until ended registers the final append. Then
    // abort its caller as the supervisor's bounded stream drain may do.
    let ending = tokio::spawn(session.ended(AgentStreamEnd::MeshClosed, 1));
    tokio::time::timeout(Duration::from_secs(2), held.entered.notified())
        .await
        .unwrap();
    ending.abort();
    assert!(ending.await.unwrap_err().is_cancelled());
    drain_is_pending(drain.as_mut()).await;
    held.release.notify_one();
    tokio::time::timeout(Duration::from_secs(2), drain)
        .await
        .unwrap();
    let rows = rig.closed().await;
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].reason, "mesh_closed");
}

#[tokio::test]
async fn shutdown_drains_detached_request_and_open_refusal_rows() {
    // Three distinct writers: a judged sign, a tenant-authored open refusal,
    // and a grant-plane open denial. All callers are dropped before asking
    // whether the detached append remains registered with shutdown.
    for case in ["judged", "self_dial", "peer_not_member"] {
        let rig = Rig::new(EnforcePosture::On).await;
        rig.install(1, rig.binding(&[PEER]));
        let work = tokio_util::task::TaskTracker::new();
        let kind = if case == "peer_not_member" {
            "grant.denied"
        } else {
            "agent.request"
        };
        let held = hold_shutdown_row(&rig, kind);
        let handler = shutdown_handler(&rig, &held, &work);
        let set = rig.snapshot();
        let message = sign_request(&rig.key, &sshsig("git"));
        let request = tokio::spawn(async move {
            if case == "judged" {
                let AgentOpenVerdict::Accepted(mut session) =
                    handler.open(endpoint(2), set.clone(), open_frame()).await
                else {
                    panic!("the requester must be admitted");
                };
                drop(handler);
                session
                    .request(endpoint(2), set, message.into(), &Sink::ok())
                    .await;
            } else {
                let peer = if case == "self_dial" {
                    endpoint(1)
                } else {
                    endpoint(99)
                };
                handler.open(peer, set, open_frame()).await;
            }
        });
        tokio::time::timeout(Duration::from_secs(2), held.entered.notified())
            .await
            .unwrap();
        request.abort();
        assert!(request.await.unwrap_err().is_cancelled());
        work.close();
        let drain = work.wait();
        tokio::pin!(drain);
        drain_is_pending(drain.as_mut()).await;
        held.release.notify_one();
        tokio::time::timeout(Duration::from_secs(2), drain)
            .await
            .unwrap();
        if case == "peer_not_member" {
            let rows = rig.denials().await;
            assert_eq!(rows.len(), 1);
            assert_eq!(rows[0].reason, "peer_not_member");
        } else {
            let rows = rig.rows().await;
            assert_eq!(rows.len(), 1, "{case}");
            if case == "judged" {
                assert_eq!(rows[0].outcome, "served");
            } else {
                assert_eq!(rows[0].reason, "self_dial");
            }
        }
    }
}
