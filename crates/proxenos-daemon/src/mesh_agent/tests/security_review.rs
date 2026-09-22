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
    tracing::subscriber::set_global_default(
        tracing_subscriber::fmt()
            .without_time()
            .with_ansi(false)
            .with_writer(log.reopen().unwrap())
            .finish(),
    )
    .unwrap();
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
                .unwrap();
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
    assert!(request.await.err().unwrap().is_cancelled());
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
