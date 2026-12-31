// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! What a connection open or closing when proxd stops leaves in the store:
//! its close event and the end of its `network_connections` row.
//!
//! Each test does what proxd's stop does (cancel the token, wait for the
//! closing records, close the store), then reads the state directory through a
//! fresh store.

use std::sync::Arc;
use std::time::Duration;

use proxenos_audit::{
    AuditEntry, AuditError, AuditEvent, AuditLog, AuditQuery, ChainVerification, SqliteAuditLog,
};
use proxenos_store::Store;
use proxenos_types::SandboxId;
use tempfile::TempDir;
use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _, DuplexStream};
use tokio::sync::Notify;
use tokio::task::JoinHandle;

use super::mesh::MeshDialFailure;
use super::mesh_tests::{
    DialScript, PATIENCE, Rig, SEAT, arm, connect, echo_server, echoes, rig_with, settled,
};
use super::wait_for_closing_records;

/// Where [`HeldAudit`] stops a connection.
#[derive(Clone, Copy)]
pub(super) enum Hold {
    /// It is counted, and not in the log as allowed yet.
    BeforeAllowed,
    /// Neither closing write has happened.
    BeforeTheEvent,
    /// The event is in the log, and the row has no end yet.
    BetweenTheTwo,
}

/// An audit log that parks each append its [`Hold`] names until it is released,
/// and passes everything else through.
pub(super) struct HeldAudit {
    inner: Arc<dyn AuditLog>,
    hold: Hold,
    pub(super) parked: Notify,
    pub(super) release: Notify,
}

impl HeldAudit {
    async fn park(&self) {
        self.parked.notify_one();
        self.release.notified().await;
    }
}

#[async_trait::async_trait]
impl AuditLog for HeldAudit {
    async fn append(&self, event: AuditEvent) -> Result<AuditEntry, AuditError> {
        let held = match self.hold {
            Hold::BeforeAllowed => "network.connection_allowed",
            Hold::BeforeTheEvent | Hold::BetweenTheTwo => "network.connection_closed",
        };
        if event.kind != held {
            return self.inner.append(event).await;
        }
        match self.hold {
            Hold::BeforeAllowed | Hold::BeforeTheEvent => {
                self.park().await;
                self.inner.append(event).await
            }
            Hold::BetweenTheTwo => {
                let entry = self.inner.append(event).await;
                self.park().await;
                entry
            }
        }
    }

    async fn query(&self, filter: AuditQuery) -> Result<Vec<AuditEntry>, AuditError> {
        self.inner.query(filter).await
    }

    async fn verify_chain(&self, fast: bool) -> Result<ChainVerification, AuditError> {
        self.inner.verify_chain(fast).await
    }
}

/// A rig whose connections are held at `hold`, and the log that holds them.
pub(super) async fn held_rig(mesh: bool, hold: Hold) -> (Rig, Arc<HeldAudit>) {
    let mut held = None;
    let rig = rig_with(mesh, |mut proxy| {
        let audit = Arc::new(HeldAudit {
            inner: proxy.audit.clone(),
            hold,
            parked: Notify::new(),
            release: Notify::new(),
        });
        proxy.audit = audit.clone();
        held = Some(audit);
        proxy
    })
    .await;
    (rig, held.expect("the rig builds one proxy"))
}

/// What proxd's stop does with its egress connections and its store. Its own
/// bound is shorter; a slow test machine gets [`PATIENCE`]. Returns the rig's
/// TempDir, which holds the state directory.
async fn stop(rig: Rig) -> TempDir {
    let Rig {
        tmp,
        store,
        shutdown,
        proxy,
        ..
    } = rig;
    shutdown.cancel();
    wait_for_closing_records(&proxy.work, PATIENCE).await;
    store.close().await;
    tmp
}

/// How many `kind` events of `sandbox` are in `audit`.
pub(super) async fn events(audit: &dyn AuditLog, kind: &str, sandbox: SandboxId) -> usize {
    audit
        .query(AuditQuery {
            event_kind: Some(kind.into()),
            ..Default::default()
        })
        .await
        .unwrap()
        .into_iter()
        .filter(|e| e.actor_sandbox == Some(sandbox))
        .count()
}

/// What the state directory in the rig's `dir` holds of `sandbox`'s one
/// connection: how many close events, and whether its row has an end.
async fn left_behind(dir: &std::path::Path, sandbox: SandboxId) -> (usize, bool) {
    let store = Store::open(dir.join("state")).await.unwrap();
    let audit = SqliteAuditLog::open(store.pool().clone()).await.unwrap();
    let closes = events(&audit, "network.connection_closed", sandbox).await;
    let ended: bool = sqlx::query_scalar(
        "SELECT ended_at IS NOT NULL FROM network_connections WHERE sandbox_id = ?",
    )
    .bind(sandbox.0.to_string())
    .fetch_one(store.pool())
    .await
    .unwrap();
    store.close().await;
    (closes, ended)
}

/// A tunnel has ended and its closing writes are held at `hold` when proxd
/// stops. They are let go after a while, or at once if the stop does not wait.
async fn a_close_held_across_the_stop(hold: Hold) -> (usize, bool) {
    let (rig, held) = held_rig(false, hold).await;
    let port = echo_server().await;
    let a = arm(&rig, Some(port)).await;
    let (mut client, status, task) = connect(&rig, a.sandbox, "localhost", port).await;
    assert!(status.contains("200"), "{status}");
    echoes(&mut client).await;
    drop(client);
    tokio::time::timeout(PATIENCE, held.parked.notified())
        .await
        .expect("the close event reaches the log");

    let mut stop = std::pin::pin!(stop(rig));
    let dir = tokio::select! {
        biased;
        dir = &mut stop => {
            held.release.notify_one();
            dir
        }
        () = tokio::time::sleep(Duration::from_millis(200)) => {
            held.release.notify_one();
            stop.await
        }
    };
    settled(task).await;
    left_behind(dir.path(), a.sandbox).await
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_close_held_before_both_writes_is_whole_after_the_stop() {
    let left = a_close_held_across_the_stop(Hold::BeforeTheEvent).await;
    assert_eq!(left, (1, true), "(close events, the row has an end)");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_close_held_between_its_two_writes_is_whole_after_the_stop() {
    let left = a_close_held_across_the_stop(Hold::BetweenTheTwo).await;
    assert_eq!(left, (1, true), "(close events, the row has an end)");
}

/// A plain TCP tunnel nobody closes: the stop ends it.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_plain_tunnel_open_at_the_stop_leaves_a_whole_close() {
    let rig = rig_with(false, |proxy| proxy).await;
    let port = echo_server().await;
    let a = arm(&rig, Some(port)).await;
    let (mut client, status, task) = connect(&rig, a.sandbox, "localhost", port).await;
    assert!(status.contains("200"), "{status}");
    echoes(&mut client).await;

    let dir = stop(rig).await;
    task.abort();
    let left = left_behind(dir.path(), a.sandbox).await;
    assert_eq!(left, (1, true), "(close events, the row has an end)");
}

/// A closing write that never finishes holds the stop to its bound, no longer.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_closing_write_that_hangs_does_not_hold_the_stop() {
    let (rig, held) = held_rig(false, Hold::BeforeTheEvent).await;
    let port = echo_server().await;
    let a = arm(&rig, Some(port)).await;
    let (client, status, task) = connect(&rig, a.sandbox, "localhost", port).await;
    assert!(status.contains("200"), "{status}");
    drop(client);
    tokio::time::timeout(PATIENCE, held.parked.notified())
        .await
        .expect("the close event reaches the log");

    rig.shutdown.cancel();
    tokio::time::timeout(
        PATIENCE,
        wait_for_closing_records(&rig.proxy.work, Duration::from_millis(50)),
    )
    .await
    .expect("the wait ends at its bound");
    assert_eq!(rig.proxy.work.len(), 1, "the write is still held");

    held.release.notify_one();
    settled(task).await;
}

/// Ask for a tunnel, and do not wait for the answer: the serving task and the
/// client's end.
pub(super) async fn ask(
    rig: &Rig,
    sandbox: SandboxId,
    host: &str,
    port: u16,
) -> (DuplexStream, JoinHandle<()>) {
    ask_with_room(rig, sandbox, host, port, 64 * 1024).await
}

/// [`ask`], where the client holds at most `room` bytes it has not read.
pub(super) async fn ask_with_room(
    rig: &Rig,
    sandbox: SandboxId,
    host: &str,
    port: u16,
    room: usize,
) -> (DuplexStream, JoinHandle<()>) {
    let (mut client, server) = tokio::io::duplex(room);
    let permit = rig.proxy.try_acquire_connection().expect("under the cap");
    let proxy = rig.proxy.clone();
    let task = tokio::spawn(async move {
        super::proxy::serve(&proxy, sandbox, server, permit).await;
    });
    client
        .write_all(format!("CONNECT {host}:{port} HTTP/1.1\r\n\r\n").as_bytes())
        .await
        .unwrap();
    (client, task)
}

/// Everything the client was sent before its connection ended.
pub(super) async fn answer_to(mut client: DuplexStream) -> String {
    let mut sent = String::new();
    tokio::time::timeout(PATIENCE, client.read_to_string(&mut sent))
        .await
        .expect("the connection ends")
        .unwrap();
    sent
}

/// Wait until `sandbox`'s one connection is allowed: only its upstream is
/// still to come.
pub(super) async fn allowed(rig: &Rig, sandbox: SandboxId) {
    tokio::time::timeout(PATIENCE, async {
        while events(rig.audit.as_ref(), "network.connection_allowed", sandbox).await == 0 {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    })
    .await
    .expect("the connection is allowed");
}

/// An address whose TCP connect never answers, and what keeps it so. The lo0 of
/// macOS holds 127.0.0.1 alone, and a connect to a neighbour gets no answer.
#[cfg(target_os = "macos")]
pub(super) async fn a_silent_address() -> (std::net::SocketAddr, ()) {
    (([127, 0, 0, 2], 9).into(), ())
}

/// An address whose TCP connect never answers, and what keeps it so. Linux
/// drops a connect to a listener whose queue is full; macOS and Windows refuse
/// it.
#[cfg(target_os = "linux")]
pub(super) async fn a_silent_address() -> (
    std::net::SocketAddr,
    (tokio::net::TcpListener, Vec<tokio::net::TcpStream>),
) {
    let socket = tokio::net::TcpSocket::new_v4().unwrap();
    socket.bind(([127, 0, 0, 1], 0).into()).unwrap();
    let listener = socket.listen(1).unwrap();
    let addr = listener.local_addr().unwrap();
    let mut queued = Vec::new();
    while let Ok(stream) = tokio::time::timeout(
        Duration::from_millis(300),
        tokio::net::TcpStream::connect(addr),
    )
    .await
    {
        queued.push(stream.unwrap());
        assert!(queued.len() < 64, "the listener's queue never fills");
    }
    (addr, (listener, queued))
}

/// The stop ends a connection that still waits for its upstream to answer the
/// TCP connect, and does not say that the upstream failed.
#[cfg(any(target_os = "linux", target_os = "macos"))]
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_connect_waiting_at_the_stop_leaves_a_whole_close() {
    let (silent, _kept) = a_silent_address().await;
    let rig = rig_with(false, |proxy| {
        proxy.with_resolver_for_tests(move |_host, _port| std::future::ready(Ok(vec![silent])))
    })
    .await;
    let a = arm(&rig, Some(silent.port())).await;
    let (client, task) = ask(&rig, a.sandbox, "localhost", silent.port()).await;
    allowed(&rig, a.sandbox).await;

    let dir = stop(rig).await;
    task.abort();
    let left = left_behind(dir.path(), a.sandbox).await;
    assert_eq!(left, (1, true), "(close events, the row has an end)");
    assert_eq!(answer_to(client).await, "", "the upstream did not fail");
}

/// The stop ends a connection that still waits for its mesh dial, and does not
/// say that the dial failed.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_mesh_dial_waiting_at_the_stop_leaves_a_whole_close() {
    let rig = rig_with(true, |proxy| proxy).await;
    let _never = rig.seam.hold_dials();
    let a = arm(&rig, None).await;
    let (client, task) = ask(&rig, a.sandbox, &format!("{SEAT}.mesh"), 22).await;
    allowed(&rig, a.sandbox).await;

    let dir = stop(rig).await;
    task.abort();
    let left = left_behind(dir.path(), a.sandbox).await;
    assert_eq!(left, (1, true), "(close events, the row has an end)");
    assert_eq!(answer_to(client).await, "", "the upstream did not fail");
}

/// One mesh dial that fails with `failure` once the stop has begun, and what the
/// client was sent. The stop's own arm and the failed dial are ready together,
/// and either can win: a test of the failed dial needs many rounds.
async fn a_dial_that_fails_at_the_stop(round: usize, failure: MeshDialFailure) -> String {
    let (rig, held) = held_rig(true, Hold::BeforeAllowed).await;
    rig.seam.script_dial(DialScript::Fail(failure));
    let a = arm(&rig, None).await;
    let (client, task) = ask(&rig, a.sandbox, &format!("{SEAT}.mesh"), 22).await;
    tokio::time::timeout(PATIENCE, held.parked.notified())
        .await
        .expect("the allowed event reaches the log");
    rig.shutdown.cancel();
    held.release.notify_one();

    let dir = stop(rig).await;
    task.abort();
    let left = left_behind(dir.path(), a.sandbox).await;
    assert_eq!(
        left,
        (1, true),
        "round {round}: (close events, the row has an end)"
    );
    answer_to(client).await
}

/// The stop fails the dial itself: it closes the mesh too. That is not reported
/// as a failed dial either.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_dial_the_stop_fails_is_not_reported_as_failed() {
    for round in 0..20 {
        let failure = MeshDialFailure::Dial("closed".into());
        assert_eq!(
            a_dial_that_fails_at_the_stop(round, failure).await,
            "",
            "round {round}: the dial did not fail"
        );
    }
}

/// The stop cannot make a seat's host key wrong, so that failure is still
/// reported during the stop. At least one round, not each: the stop's own arm
/// wins the others, and they are sent nothing.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_host_key_failure_during_the_stop_is_still_reported() {
    let mut answers = Vec::new();
    for round in 0..20 {
        let failure = MeshDialFailure::HostKey("host key pin mismatch".into());
        answers.push(a_dial_that_fails_at_the_stop(round, failure).await);
    }
    assert!(
        answers.iter().any(|answer| answer
            .starts_with("HTTP/1.1 403 Forbidden (proxenos: mesh_host_key_unverified)")),
        "no round reported the host key: {answers:?}"
    );
}

/// The stop ends a connection whose client stops reading inside its status
/// line.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_status_line_nobody_reads_at_the_stop_leaves_a_whole_close() {
    let rig = rig_with(false, |proxy| proxy).await;
    let port = echo_server().await;
    let a = arm(&rig, Some(port)).await;
    // Less room than the rest of the line needs, once its start is read.
    let (mut client, task) = ask_with_room(&rig, a.sandbox, "localhost", port, 16).await;
    let mut start = [0; 12];
    tokio::time::timeout(PATIENCE, client.read_exact(&mut start))
        .await
        .expect("the status line begins")
        .unwrap();
    assert_eq!(&start, b"HTTP/1.1 200");

    let dir = stop(rig).await;
    task.abort();
    let left = left_behind(dir.path(), a.sandbox).await;
    assert_eq!(left, (1, true), "(close events, the row has an end)");
}

/// proxd still serves while it stops. A connection that reaches its `allowed`
/// after the stop began is never allowed: the wait may be over by then, so
/// nothing would write its close.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_connection_that_sees_the_stop_is_never_allowed() {
    let (asked, answer) = (Arc::new(Notify::new()), Arc::new(Notify::new()));
    let port = echo_server().await;
    let rig = rig_with(false, |proxy| {
        let (asked, answer) = (asked.clone(), answer.clone());
        proxy.with_resolver_for_tests(move |_host, port| {
            let (asked, answer) = (asked.clone(), answer.clone());
            async move {
                asked.notify_one();
                answer.notified().await;
                Ok(vec![([127, 0, 0, 1], port).into()])
            }
        })
    })
    .await;
    let a = arm(&rig, Some(port)).await;
    let (_client, task) = ask(&rig, a.sandbox, "localhost", port).await;
    tokio::time::timeout(PATIENCE, asked.notified())
        .await
        .expect("the name is looked up");

    rig.shutdown.cancel();
    tokio::time::timeout(
        PATIENCE,
        wait_for_closing_records(&rig.proxy.work, PATIENCE),
    )
    .await
    .expect("nothing is counted yet");
    answer.notify_one();
    settled(task).await;

    let allowed = events(rig.audit.as_ref(), "network.connection_allowed", a.sandbox).await;
    assert_eq!(allowed, 0, "allowed after the stop began");
}
