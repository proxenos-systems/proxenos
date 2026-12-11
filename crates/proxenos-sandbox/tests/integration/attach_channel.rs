// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

// Uses `tokio::net::UnixStream::pair` as the daemon<->entrypoint fixture —
// Unix-only. The control-channel logic is transport-agnostic and covered on the
// Unix targets; the gate lets the consolidated test binary compile on Windows.
#![cfg(unix)]

//! Hermetic tests for the control channel's PTY-attach plumbing
//! (v1.0/8.1): `LiveControlChannel::start_attach`, the owner task's
//! `PtyOutput`/`ExitFrame` routing into the attach slot, the
//! `AttachSession` frame builders, and the exit-waiter's audit
//! emission.
//!
//! A tokio `UnixStream::pair` stands in for the daemon↔entrypoint
//! control connection (the same wire both backends use — UDS on
//! Linux, vsock on macOS — so these run unprivileged on BOTH
//! platforms; the in-guest half is covered by the agent's own PTY
//! tests and the live e2e twins).

use prost::Message;
use proxenos_audit::{AuditLog, AuditQuery, SqliteAuditLog};
use proxenos_capabilities::{
    CapabilityBinding, CapabilityEngine, CapabilityEngineImpl, CapabilityGrant,
};
use proxenos_proto::sandbox_control::sandbox_control_frame::Body as ScfBody;
use proxenos_proto::sandbox_control::{ExitFrame, PtyInput, PtyOutput, SandboxControlFrame};
use proxenos_sandbox::backend::control_channel::LiveControlChannel;
use proxenos_sandbox::{AttachCommand, AttachEvent};
use proxenos_store::Store;
use proxenos_types::{SandboxId, SessionId, UserId};
use std::sync::Arc;
use std::time::Duration;
use tempfile::TempDir;
use time::OffsetDateTime;
use time::format_description::well_known::Rfc3339;
use uuid::Uuid;

struct Harness<G = proxenos_ipc::Connection> {
    _tmp: TempDir,
    audit: Arc<dyn AuditLog>,
    sandbox_id: SandboxId,
    /// A real session-bound `SandboxExec` capability id — the
    /// `sandboxes` row and `audit_entries.actor_sandbox` FKs need
    /// real identity rows behind them (the egress_uds precedent).
    cap_id: String,
    channel: LiveControlChannel,
    /// The "entrypoint" side of the control connection.
    guest: G,
}

async fn harness() -> Harness {
    harness_with(|guest_side| proxenos_ipc::Connection::from_uds_server(guest_side).unwrap()).await
}

/// [`harness`] with the guest end wrapped by `wrap` (a raw stream, for a
/// guest that writes bytes no `Connection` would).
async fn harness_with<G>(wrap: impl FnOnce(tokio::net::UnixStream) -> G) -> Harness<G> {
    let tmp = TempDir::new().unwrap();
    let store = Store::open(tmp.path()).await.unwrap();
    let audit: Arc<dyn AuditLog> =
        Arc::new(SqliteAuditLog::open(store.pool().clone()).await.unwrap());
    let engine = Arc::new(CapabilityEngineImpl::new(
        store.pool().clone(),
        audit.clone(),
    )) as Arc<dyn CapabilityEngine>;

    // Seed the FK chain the audit attribution needs: user + session,
    // a real capability, then the sandbox row itself.
    let (user, session) = seed_user_session(&store).await;
    let cap = engine
        .issue(
            CapabilityGrant::SandboxExec {
                sandbox_patterns: vec!["*".into()],
            },
            CapabilityBinding::Session(session),
            user,
            session,
            None,
            "attach-test".into(),
        )
        .await
        .unwrap();
    let sandbox_id = SandboxId(Uuid::new_v4());
    seed_sandbox_row(&store, sandbox_id, user, session, &cap.id.0.to_string()).await;

    let (daemon_side, guest_side) = tokio::net::UnixStream::pair().unwrap();
    let daemon_conn = proxenos_ipc::Connection::from_uds_server(daemon_side).unwrap();
    let guest = wrap(guest_side);

    let channel = LiveControlChannel::spawn(sandbox_id, daemon_conn, None, None);
    Harness {
        _tmp: tmp,
        audit,
        sandbox_id,
        cap_id: cap.id.0.to_string(),
        channel,
        guest,
    }
}

/// users + auth_methods + sessions fixture rows (the egress_uds
/// seeding, verbatim in shape).
async fn seed_user_session(store: &Store) -> (UserId, SessionId) {
    let pool = store.pool();
    let now = OffsetDateTime::now_utc().format(&Rfc3339).unwrap();
    let later = (OffsetDateTime::now_utc() + time::Duration::days(1))
        .format(&Rfc3339)
        .unwrap();
    let user_id = Uuid::new_v4();
    let auth_id = Uuid::new_v4();
    let session_id = Uuid::new_v4();

    sqlx::query(
        "INSERT INTO users (id, handle, display_name, status, created_at, updated_at) \
         VALUES (?, ?, ?, 'active', ?, ?)",
    )
    .bind(user_id.to_string())
    .bind(format!("user-{}", &user_id.to_string()[..8]))
    .bind("Attach Fixture")
    .bind(&now)
    .bind(&now)
    .execute(pool)
    .await
    .unwrap();

    sqlx::query(
        "INSERT INTO auth_methods (id, user_id, kind, parameters, created_at) \
         VALUES (?, ?, 'local_os', ?, ?)",
    )
    .bind(auth_id.to_string())
    .bind(user_id.to_string())
    .bind(format!("{{\"uid_or_sid\":\"{auth_id}\"}}"))
    .bind(&now)
    .execute(pool)
    .await
    .unwrap();

    sqlx::query(
        "INSERT INTO sessions (id, user_id, auth_method_id, client_name, client_version, \
            client_host, opened_at, expires_at) \
         VALUES (?, ?, ?, 'attach-fixture', '0.0.0', 'localhost', ?, ?)",
    )
    .bind(session_id.to_string())
    .bind(user_id.to_string())
    .bind(auth_id.to_string())
    .bind(&now)
    .bind(&later)
    .execute(pool)
    .await
    .unwrap();

    (UserId(user_id), SessionId(session_id))
}

/// Minimal `sandboxes` row so attach audit events (attributed via
/// `actor_sandbox`) satisfy the FK — in production the create path
/// writes this row.
async fn seed_sandbox_row(
    store: &Store,
    sandbox: SandboxId,
    owner: UserId,
    session: SessionId,
    authorizing_capability: &str,
) {
    let now = OffsetDateTime::now_utc().format(&Rfc3339).unwrap();
    sqlx::query(
        "INSERT INTO sandboxes (id, kind, name, owner_user, created_by_session, \
            authorizing_capability, spec_payload, limits_payload, effective_cpu_millicores, \
            created_at, label) \
         VALUES (?, 'native_linux', 'attach-test-sandbox', ?, ?, ?, ?, ?, 1000, ?, 'attach-test')",
    )
    .bind(sandbox.0.to_string())
    .bind(owner.0.to_string())
    .bind(session.0.to_string())
    .bind(authorizing_capability)
    .bind(Vec::<u8>::new())
    .bind(Vec::<u8>::new())
    .bind(&now)
    .execute(store.pool())
    .await
    .unwrap();
}

fn attach_cmd() -> AttachCommand {
    AttachCommand {
        argv: vec!["/bin/sh".into()],
        env: vec![("FOO".into(), "bar".into())],
        cwd: None,
        rows: 24,
        cols: 80,
        term: String::new(),
    }
}

async fn recv_guest(guest: &mut proxenos_ipc::Connection) -> ScfBody {
    tokio::time::timeout(Duration::from_secs(10), guest.recv::<SandboxControlFrame>())
        .await
        .expect("guest recv timed out")
        .expect("guest recv")
        .expect("guest stream open")
        .body
        .expect("frame body")
}

async fn next_event_timeout(session: &mut proxenos_sandbox::AttachSession) -> Option<AttachEvent> {
    tokio::time::timeout(Duration::from_secs(10), session.next_event())
        .await
        .expect("next_event timed out")
}

/// Poll the audit log for `kind` until it appears (the exit-waiter
/// appends asynchronously) — the `egress_uds` wait pattern.
async fn wait_for_kind(audit: &Arc<dyn AuditLog>, kind: &str) -> Vec<proxenos_audit::AuditEntry> {
    for _ in 0..100 {
        let entries = audit
            .query(AuditQuery {
                event_kind: Some(kind.to_string()),
                ..Default::default()
            })
            .await
            .unwrap();
        if !entries.is_empty() {
            return entries;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    panic!("audit kind {kind} never appeared");
}

#[tokio::test]
async fn attach_round_trip_frames_events_and_audit() {
    let mut h = harness().await;

    let mut session = h
        .channel
        .start_attach(
            h.sandbox_id,
            7,
            &attach_cmd(),
            h.audit.clone(),
            h.cap_id.clone(),
        )
        .await
        .expect("start_attach");

    // 1. The guest sees ExecRequest{tty} with the initial size, the
    //    literal env, and the guaranteed TERM appended LAST (so it
    //    wins over any caller-supplied TERM).
    let body = recv_guest(&mut h.guest).await;
    let req = match body {
        ScfBody::ExecRequest(r) => r,
        other => panic!("expected ExecRequest, got {other:?}"),
    };
    assert_eq!(req.exec_id, 7);
    assert!(req.tty);
    assert_eq!((req.init_rows, req.init_cols), (24, 80));
    assert_eq!(req.wall_time_ms, 0);
    assert_eq!(req.env.first().map(String::as_str), Some("FOO=bar"));
    assert_eq!(
        req.env.last().map(String::as_str),
        Some("TERM=xterm-256color"),
        "TERM default must be appended last"
    );

    // 2. PtyOutput routes to AttachEvent::Output.
    h.guest
        .send(&SandboxControlFrame {
            body: Some(ScfBody::PtyOutput(PtyOutput {
                exec_id: 7,
                chunk: b"hi from guest".to_vec(),
            })),
        })
        .await
        .unwrap();
    match next_event_timeout(&mut session).await {
        Some(AttachEvent::Output(chunk)) => assert_eq!(chunk, b"hi from guest"),
        other => panic!("expected Output, got {other:?}"),
    }

    // 3. The session's frame builders pin exec_id 7.
    session.send_stdin(b"ls\n".to_vec()).await.unwrap();
    match recv_guest(&mut h.guest).await {
        ScfBody::PtyInput(pi) => {
            assert_eq!(pi.exec_id, 7);
            assert_eq!(pi.chunk, b"ls\n");
        }
        other => panic!("expected PtyInput, got {other:?}"),
    }
    session.resize(40, 100).await.unwrap();
    match recv_guest(&mut h.guest).await {
        ScfBody::PtyResize(pr) => assert_eq!((pr.exec_id, pr.rows, pr.cols), (7, 40, 100)),
        other => panic!("expected PtyResize, got {other:?}"),
    }
    session.close().await;
    match recv_guest(&mut h.guest).await {
        ScfBody::PtyClose(pc) => assert_eq!(pc.exec_id, 7),
        other => panic!("expected PtyClose, got {other:?}"),
    }

    // 4. ExitFrame → the final Exit event, then the stream ends.
    h.guest
        .send(&SandboxControlFrame {
            body: Some(ScfBody::ExitFrame(ExitFrame {
                exec_id: 7,
                exit_code: 0,
                signal: 0,
            })),
        })
        .await
        .unwrap();
    match next_event_timeout(&mut session).await {
        Some(AttachEvent::Exit { exit_code, signal }) => {
            assert_eq!((exit_code, signal), (0, 0));
        }
        other => panic!("expected Exit, got {other:?}"),
    }
    assert!(
        next_event_timeout(&mut session).await.is_none(),
        "event stream must end after Exit"
    );

    // 5. Audit: exec_started carries tty=true + the attributing cap;
    //    the zero exit lands exec_completed.
    let started = wait_for_kind(&h.audit, "sandbox.exec_started").await;
    let payload =
        proxenos_proto::audit::SandboxExecStartedPayload::decode(started[0].payload.as_slice())
            .unwrap();
    assert!(payload.tty, "attach exec_started must carry tty=true");
    assert_eq!(payload.authorizing_capability, h.cap_id);
    assert_eq!(payload.wall_time_ms, 0);
    let completed = wait_for_kind(&h.audit, "sandbox.exec_completed").await;
    let payload =
        proxenos_proto::audit::SandboxExecCompletedPayload::decode(completed[0].payload.as_slice())
            .unwrap();
    assert_eq!(payload.exit_code, 0);
}

#[tokio::test]
async fn signal_exit_audits_exec_failed_with_signal_detail() {
    let mut h = harness().await;
    let mut session = h
        .channel
        .start_attach(
            h.sandbox_id,
            9,
            &attach_cmd(),
            h.audit.clone(),
            h.cap_id.clone(),
        )
        .await
        .expect("start_attach");
    let _ = recv_guest(&mut h.guest).await; // ExecRequest

    h.guest
        .send(&SandboxControlFrame {
            body: Some(ScfBody::ExitFrame(ExitFrame {
                exec_id: 9,
                exit_code: -1,
                signal: 1,
            })),
        })
        .await
        .unwrap();
    match next_event_timeout(&mut session).await {
        Some(AttachEvent::Exit { exit_code, signal }) => {
            assert_eq!((exit_code, signal), (-1, 1));
        }
        other => panic!("expected Exit, got {other:?}"),
    }

    // The exec_in mapping verbatim: killed-by-signal → exec_failed
    // reason child_spawn, detail signal=N.
    let failed = wait_for_kind(&h.audit, "sandbox.exec_failed").await;
    let payload =
        proxenos_proto::audit::SandboxExecFailedPayload::decode(failed[0].payload.as_slice())
            .unwrap();
    assert_eq!(payload.reason, "child_spawn");
    assert_eq!(payload.detail, "signal=1");
}

#[tokio::test]
async fn channel_death_ends_stream_and_audits_disconnect() {
    let mut h = harness().await;
    let mut session = h
        .channel
        .start_attach(
            h.sandbox_id,
            11,
            &attach_cmd(),
            h.audit.clone(),
            h.cap_id.clone(),
        )
        .await
        .expect("start_attach");
    let _ = recv_guest(&mut h.guest).await; // ExecRequest

    // The entrypoint vanishes (sandbox teardown): the owner task's
    // cleanup must end the attach stream without an Exit event and
    // the exit-waiter must record entrypoint_disconnected.
    drop(h.guest);
    assert!(
        next_event_timeout(&mut session).await.is_none(),
        "stream must end on channel death"
    );
    let failed = wait_for_kind(&h.audit, "sandbox.exec_failed").await;
    let payload =
        proxenos_proto::audit::SandboxExecFailedPayload::decode(failed[0].payload.as_slice())
            .unwrap();
    assert_eq!(payload.reason, "entrypoint_disconnected");
}

/// The deadline P1, P3 and P5 hold the channel to: far above the time 8 MiB
/// takes through a socket pair, far below "never".
const STALL_DEADLINE: Duration = Duration::from_secs(20);
const ECHO_INPUT_BYTES: usize = 4 * 1024 * 1024;
const ECHO_CHUNK_BYTES: usize = 4 * 1024;

/// A one-loop guest like the real control loop: it reads one frame and,
/// for a `PtyInput`, sends its bytes back twice (a cooked terminal's echo
/// plus the program's own output) before it reads again, so its output
/// outruns its input. After `total` input bytes it sends the exit.
async fn echo_twice_guest(mut guest: proxenos_ipc::Connection, exec_id: i64, total: usize) {
    let _ = guest.recv::<SandboxControlFrame>().await; // ExecRequest
    let mut seen = 0;
    while seen < total {
        let Ok(Some(frame)) = guest.recv::<SandboxControlFrame>().await else {
            return;
        };
        let Some(ScfBody::PtyInput(input)) = frame.body else {
            continue;
        };
        seen += input.chunk.len();
        for _ in 0..2 {
            let out = SandboxControlFrame {
                body: Some(ScfBody::PtyOutput(PtyOutput {
                    exec_id,
                    chunk: input.chunk.clone(),
                })),
            };
            if guest.send(&out).await.is_err() {
                return;
            }
        }
    }
    let _ = guest
        .send(&SandboxControlFrame {
            body: Some(ScfBody::ExitFrame(ExitFrame {
                exec_id,
                exit_code: 0,
                signal: 0,
            })),
        })
        .await;
    // Stay open until the daemon side is done with the attach.
    let _ = guest.recv::<SandboxControlFrame>().await;
}

fn pty_input(exec_id: i64, chunk: Vec<u8>) -> SandboxControlFrame {
    SandboxControlFrame {
        body: Some(ScfBody::PtyInput(PtyInput { exec_id, chunk })),
    }
}

/// t13/151 (P1): the owner task reads the guest while a send to it waits.
/// The input goes onto the outgoing FIFO from its own task (as the attach
/// relay's `send_stdin` does) and the events are drained here, so only the
/// owner can be the bottleneck. With one owner loop the owner blocks in a
/// send to a guest that is itself blocked sending output the owner no
/// longer reads, and nothing moves until the deadline.
#[tokio::test]
async fn owner_reads_the_guest_while_a_send_to_it_waits() {
    let h = harness().await;
    let exec_id = 13;
    let mut session = h
        .channel
        .start_attach(
            h.sandbox_id,
            exec_id,
            &attach_cmd(),
            h.audit.clone(),
            h.cap_id.clone(),
        )
        .await
        .expect("start_attach");
    let guest = tokio::spawn(echo_twice_guest(h.guest, exec_id, ECHO_INPUT_BYTES));
    let outgoing = h.channel.outgoing.clone();
    let input = tokio::spawn(async move {
        for _ in 0..ECHO_INPUT_BYTES / ECHO_CHUNK_BYTES {
            let frame = pty_input(exec_id, vec![b'x'; ECHO_CHUNK_BYTES]);
            if outgoing.send(frame).await.is_err() {
                return;
            }
        }
    });

    let drained = tokio::time::timeout(STALL_DEADLINE, async {
        let mut output = 0usize;
        loop {
            match session.next_event().await {
                Some(AttachEvent::Output(chunk)) => output += chunk.len(),
                Some(AttachEvent::Exit { exit_code, signal }) => {
                    return (output, Some((exit_code, signal)));
                }
                None => return (output, None),
            }
        }
    })
    .await;
    input.abort();
    guest.abort();
    let (output, exit) = drained.expect(
        "the attach stalled: the owner stopped routing the guest's output while it waited \
         to send the guest input",
    );
    assert_eq!(output, 2 * ECHO_INPUT_BYTES, "every echoed byte arrives");
    assert_eq!(exit, Some((0, 0)), "the exit follows the output");
}

/// t13/151 (P3): the owner ends on a receive error while a send waits. The
/// guest stops reading, the FIFO fills behind a send the owner cannot
/// finish, then the guest writes one frame that does not decode and stays
/// open. The reader loop's end must end the owner (its writer is dropped
/// mid-send) and run the cleanup: the attach's event stream ends and its
/// exit-waiter audits `entrypoint_disconnected`. Waiting for BOTH loops
/// would wait forever on the blocked send.
#[tokio::test]
async fn owner_ends_on_a_receive_error_while_a_send_waits() {
    use tokio::io::AsyncWriteExt;

    let mut h = harness_with(|guest_side| guest_side).await;
    let exec_id = 17;
    let mut session = h
        .channel
        .start_attach(
            h.sandbox_id,
            exec_id,
            &attach_cmd(),
            h.audit.clone(),
            h.cap_id.clone(),
        )
        .await
        .expect("start_attach");

    // Fill the socket and then the FIFO: a send that waits this long means
    // the FIFO is full, so the owner's send to the guest is blocked.
    let mut blocked = false;
    for _ in 0..100_000 {
        let frame = pty_input(exec_id, vec![b'y'; ECHO_CHUNK_BYTES]);
        let sent =
            tokio::time::timeout(Duration::from_millis(500), h.channel.outgoing.send(frame)).await;
        if sent.is_err() {
            blocked = true;
            break;
        }
    }
    assert!(
        blocked,
        "the owner's send never blocked: the test means nothing"
    );

    // A length prefix and a body that is not a `SandboxControlFrame`: field 1,
    // length-delimited, five bytes long, with none following.
    let malformed: [u8; 6] = [0, 0, 0, 2, 0x0A, 0x05];
    h.guest.write_all(&malformed).await.unwrap();
    h.guest.flush().await.unwrap();

    let ended = tokio::time::timeout(STALL_DEADLINE, session.next_event()).await;
    assert!(
        matches!(ended, Ok(None)),
        "the owner must end on the receive error and close the attach, got {ended:?}"
    );
    let failed = wait_for_kind(&h.audit, "sandbox.exec_failed").await;
    let payload =
        proxenos_proto::audit::SandboxExecFailedPayload::decode(failed[0].payload.as_slice())
            .unwrap();
    assert_eq!(payload.reason, "entrypoint_disconnected");
    // The guest end stays open to here: a close would fail the blocked send.
    drop(h.guest);
}

/// t13/151 (P5): the owner ends when its WRITER ends first. One frame over
/// the frame cap: the write half refuses it in the encoder before writing a
/// byte (`FrameTooLarge`), so the writer loop ends on a send error while the
/// guest stays open and the reader keeps waiting. The cleanup must still
/// run: the attach's event stream ends and its exit-waiter audits
/// `entrypoint_disconnected`. P3 pins the reader-first exit.
#[tokio::test]
async fn owner_ends_when_its_writer_ends_first() {
    let mut h = harness().await;
    let exec_id = 19;
    let mut session = h
        .channel
        .start_attach(
            h.sandbox_id,
            exec_id,
            &attach_cmd(),
            h.audit.clone(),
            h.cap_id.clone(),
        )
        .await
        .expect("start_attach");
    let _ = recv_guest(&mut h.guest).await; // ExecRequest

    let over_cap = pty_input(exec_id, vec![0; proxenos_ipc::MAX_FRAME_BYTES]);
    assert!(over_cap.encoded_len() > proxenos_ipc::MAX_FRAME_BYTES);
    h.channel.outgoing.send(over_cap).await.unwrap();

    let ended = tokio::time::timeout(STALL_DEADLINE, session.next_event()).await;
    assert!(
        matches!(ended, Ok(None)),
        "the owner must end on the writer's send error and close the attach, got {ended:?}"
    );
    let failed = wait_for_kind(&h.audit, "sandbox.exec_failed").await;
    let payload =
        proxenos_proto::audit::SandboxExecFailedPayload::decode(failed[0].payload.as_slice())
            .unwrap();
    assert_eq!(payload.reason, "entrypoint_disconnected");
    // The guest end stays open to here: its close would end the reader too.
    drop(h.guest);
}
