// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! A live attach holds its `SandboxExec` for its whole life
//! (owed/release-readiness/t13/219): the attach door (IPC tag 91) over the
//! shared harness, a real capability engine and a real `LiveControlChannel`
//! whose far end the test holds as "the guest".

#![cfg(unix)]

use crate::handshake::{Harness, expect_error, issue_capability_frame, open_session, recv_frame};
use crate::recipe_launch::{FAKE_ATTACH_EXEC_ID, FakeSandboxRegistry};
use crate::sandbox::{create_frame, lifecycle_grant, sandbox_seams, wire_issue};
use crate::ssh::{await_checked_summaries, denied_reasons, ping_answers, revoke};
use proxenos_capabilities::CapabilityGrant;
use proxenos_ipc::Connection;
use proxenos_kernel::error_codes;
use proxenos_proto::ipc as proto;
use proxenos_proto::sandbox_control::sandbox_control_frame::Body as ScfBody;
use proxenos_proto::sandbox_control::{PtyInput, PtyResize, SandboxControlFrame};
use proxenos_sandbox::backend::control_channel::LiveControlChannel;
use proxenos_types::SandboxId;
use std::sync::Arc;
use std::time::Duration;
use uuid::Uuid;

const PATIENCE: Duration = Duration::from_secs(5);

/// One owned sandbox, the owner's attach connection in RPC mode, and the
/// guest's end of the control channel.
struct Rig {
    h: Harness,
    conn: Connection,
    guest: Connection,
    sandbox_id: String,
    fake: Arc<FakeSandboxRegistry>,
    channel: LiveControlChannel,
}

/// An attach parked after its program started and before the door has its
/// session.
struct StartHold {
    entered: Arc<tokio::sync::Notify>,
    release: Arc<tokio::sync::Notify>,
}

fn exec_grant() -> CapabilityGrant {
    CapabilityGrant::SandboxExec {
        sandbox_patterns: vec!["tty-0".into()],
    }
}

async fn start_rig() -> Rig {
    let fake = Arc::new(FakeSandboxRegistry::new(0));
    let h = Harness::start_with_seams(sandbox_seams(fake.clone())).await;
    let mut conn = h.connect().await;
    open_session(&mut conn).await;
    let lifecycle = wire_issue(&mut conn, 2, &lifecycle_grant(), "lc").await;
    conn.send(&create_frame(3, &lifecycle, "", "tty"))
        .await
        .unwrap();
    let sandbox_id = match recv_frame(&mut conn).await.body {
        Some(proto::server_frame::Body::SandboxCreate(r)) => r.sandbox_id,
        other => panic!("expected SandboxCreate, got {other:?}"),
    };
    let (daemon_side, guest_side) = tokio::net::UnixStream::pair().unwrap();
    let channel = LiveControlChannel::spawn(
        SandboxId(sandbox_id.parse::<Uuid>().unwrap()),
        Connection::from_uds_server(daemon_side).unwrap(),
        None,
        None,
    );
    fake.serve_attaches(channel.clone(), h.kernel.audit.clone(), None);
    Rig {
        h,
        conn,
        guest: Connection::from_uds_server(guest_side).unwrap(),
        sandbox_id,
        fake,
        channel,
    }
}

impl Rig {
    /// Park every attach from now on during its start.
    fn hold_starts(&self) -> StartHold {
        let hold = StartHold {
            entered: Arc::default(),
            release: Arc::default(),
        };
        self.fake.serve_attaches(
            self.channel.clone(),
            self.h.kernel.audit.clone(),
            Some((hold.entered.clone(), hold.release.clone())),
        );
        hold
    }

    /// Ask for an attach with `cap` and see the program start in the guest.
    async fn start_attach(&mut self, req_id: u64, cap: &str) {
        self.conn
            .send(&proto::ClientFrame {
                request_id: req_id,
                body: Some(proto::client_frame::Body::SandboxAttach(
                    proto::SandboxAttachRequest {
                        sandbox_id: self.sandbox_id.clone(),
                        exec_capability_id: cap.into(),
                        argv: vec!["sh".into()],
                        env: vec![],
                        working_dir: String::new(),
                        rows: 24,
                        cols: 80,
                        term: String::new(),
                    },
                )),
            })
            .await
            .unwrap();
        match self.guest_frame(PATIENCE).await {
            Some(ScfBody::ExecRequest(r)) => assert!(r.tty, "an attach starts a tty exec"),
            other => panic!("expected ExecRequest in the guest, got {other:?}"),
        }
    }

    /// Attach with `cap`, see the door's OK, then prove the terminal live:
    /// typed input reaches the guest.
    async fn attach(&mut self, req_id: u64, cap: &str) {
        self.start_attach(req_id, cap).await;
        let frame = recv_frame(&mut self.conn).await;
        assert!(
            matches!(
                frame.body,
                Some(proto::server_frame::Body::SandboxAttach(_))
            ),
            "the attach is accepted, got {:?}",
            frame.body
        );
        self.type_in(b"before").await;
        assert_eq!(self.guest_input(PATIENCE).await, Some(b"before".to_vec()));
    }

    async fn type_in(&mut self, bytes: &[u8]) {
        self.try_type_in(bytes).await.unwrap();
    }

    /// [`Self::type_in`] on a connection that the door may have closed.
    async fn try_type_in(&mut self, bytes: &[u8]) -> Result<(), proxenos_ipc::IpcError> {
        self.conn
            .send(&proto::AttachClientFrame {
                body: Some(proto::attach_client_frame::Body::StdinChunk(bytes.to_vec())),
            })
            .await
    }

    /// The next frame the guest reads, or `None` if none came in `within`.
    async fn guest_frame(&mut self, within: Duration) -> Option<ScfBody> {
        tokio::time::timeout(within, self.guest.recv::<SandboxControlFrame>())
            .await
            .ok()
            .map(|frame| {
                frame
                    .unwrap()
                    .expect("the control channel stays open")
                    .body
                    .expect("a frame has a body")
            })
    }

    async fn guest_input(&mut self, within: Duration) -> Option<Vec<u8>> {
        match self.guest_frame(within).await {
            Some(ScfBody::PtyInput(input)) => {
                assert_eq!(input.exec_id, FAKE_ATTACH_EXEC_ID);
                Some(input.chunk)
            }
            None => None,
            other => panic!("expected PtyInput in the guest, got {other:?}"),
        }
    }

    /// The guest's next frame is the hang-up of the attach's terminal.
    async fn expect_hang_up(&mut self, within: Duration) {
        match self.guest_frame(within).await {
            Some(ScfBody::PtyClose(close)) => assert_eq!(close.exec_id, FAKE_ATTACH_EXEC_ID),
            Some(other) => panic!("expected PtyClose in the guest, got {other:?}"),
            None => panic!("no hang-up reached the guest in {within:?}"),
        }
    }

    /// The door closed the attach's connection, with no further frame.
    async fn expect_connection_end(&mut self) {
        let end = tokio::time::timeout(PATIENCE, self.conn.recv::<proto::AttachServerFrame>())
            .await
            .expect("the connection stayed open");
        assert!(
            matches!(end, Ok(None) | Err(_)),
            "the connection closes with no further frame, got {end:?}"
        );
    }

    /// Nothing more reached the guest: a frame queued now is its next one.
    async fn expect_guest_quiet(&mut self) {
        const OTHER_EXEC_ID: i64 = FAKE_ATTACH_EXEC_ID + 1;
        self.channel
            .outgoing
            .send(SandboxControlFrame {
                body: Some(ScfBody::PtyResize(PtyResize {
                    exec_id: OTHER_EXEC_ID,
                    rows: 1,
                    cols: 1,
                })),
            })
            .await
            .unwrap();
        match self.guest_frame(PATIENCE).await {
            Some(ScfBody::PtyResize(r)) => assert_eq!(r.exec_id, OTHER_EXEC_ID),
            other => panic!("expected only the test's own frame in the guest, got {other:?}"),
        }
    }

    /// The terminal is hung up within `within` and the client's connection is
    /// closed. A terminal still up is typed into, so that the failure says
    /// whether the input still reaches the guest.
    async fn expect_cut(&mut self, within: Duration) {
        match self.guest_frame(within).await {
            Some(ScfBody::PtyClose(close)) => assert_eq!(close.exec_id, FAKE_ATTACH_EXEC_ID),
            Some(other) => panic!("expected PtyClose in the guest, got {other:?}"),
            None => {
                let _ = self.try_type_in(b"after").await;
                let input = self
                    .guest_input(PATIENCE)
                    .await
                    .map(|i| String::from_utf8_lossy(&i).into_owned());
                panic!("no hang-up in {within:?}; input typed then reached the guest: {input:?}");
            }
        }
        self.expect_connection_end().await;
        self.expect_guest_quiet().await;
    }

    /// Fill the sandbox's outgoing FIFO behind a guest that reads nothing,
    /// with input that was taken before the test's trigger.
    async fn fill_fifo(&self) {
        use tokio::sync::mpsc::error::TrySendError;
        let queued = SandboxControlFrame {
            body: Some(ScfBody::PtyInput(PtyInput {
                exec_id: FAKE_ATTACH_EXEC_ID,
                chunk: vec![b'q'; 16 * 1024],
            })),
        };
        tokio::time::timeout(PATIENCE, async {
            // Full for ten polls in a row: the owner is blocked on the
            // guest's socket, not between two frames.
            let mut full = 0;
            while full < 10 {
                match self.channel.outgoing.try_send(queued.clone()) {
                    Ok(()) => full = 0,
                    Err(TrySendError::Full(_)) => {
                        full += 1;
                        tokio::time::sleep(Duration::from_millis(10)).await;
                    }
                    Err(TrySendError::Closed(_)) => panic!("the control channel is gone"),
                }
            }
        })
        .await
        .expect("the FIFO never stayed full: the test means nothing");
    }

    /// Issue the attach's capability with an expiry `window` from now.
    async fn issue_expiring(&mut self, req_id: u64, window: Duration) -> String {
        use time::format_description::well_known::Rfc3339;
        let expires_at = (time::OffsetDateTime::now_utc() + window)
            .format(&Rfc3339)
            .unwrap();
        self.conn
            .send(&issue_capability_frame(
                req_id,
                &exec_grant(),
                "session",
                &expires_at,
                "exec",
            ))
            .await
            .unwrap();
        match recv_frame(&mut self.conn).await.body {
            Some(proto::server_frame::Body::IssueCapability(r)) => r.capability_id,
            other => panic!("expected IssueCapability, got {other:?}"),
        }
    }

    /// Revoke `cap` from a new session of the same owner.
    async fn revoke_elsewhere(&self, cap: &str) {
        let mut owner = self.h.connect().await;
        open_session(&mut owner).await;
        revoke(&mut owner, 2, cap).await;
    }
}

/// The owner revokes the attach's `SandboxExec` from ANOTHER session: the
/// terminal is hung up and the connection closed.
#[tokio::test]
async fn a_live_attach_is_cut_when_its_exec_capability_is_revoked_from_another_session() {
    let mut rig = start_rig().await;
    let cap = wire_issue(&mut rig.conn, 4, &exec_grant(), "exec").await;
    rig.attach(5, &cap).await;

    rig.revoke_elsewhere(&cap).await;

    rig.expect_cut(PATIENCE).await;
    assert_eq!(
        denied_reasons(&rig.h, &cap).await,
        vec!["revoked".to_owned()]
    );
    rig.h.shutdown().await;
}

/// How long an expiring capability lives, and the slice its expiry is waited
/// in: the ssh door's
/// (`a_live_ssh_relay_is_cut_when_its_dial_capability_expires`).
const EXPIRY_WINDOW: Duration = Duration::from_secs(6);
const EXPIRY_SLICE: Duration = Duration::from_secs(1);

/// The attach's `SandboxExec` expires while the terminal is open: the
/// terminal is hung up and the connection closed.
#[tokio::test]
async fn a_live_attach_is_cut_when_its_exec_capability_expires() {
    let mut rig = start_rig().await;
    let cap = rig.issue_expiring(4, EXPIRY_WINDOW).await;
    rig.attach(5, &cap).await;

    rig.expect_cut(EXPIRY_WINDOW + EXPIRY_SLICE + PATIENCE)
        .await;
    assert_eq!(
        denied_reasons(&rig.h, &cap).await,
        vec!["expired".to_owned()]
    );
    rig.h.shutdown().await;
}

/// A re-check that cannot read the store ends the terminal too: the expiry
/// wakes it, and the store is gone.
#[tokio::test]
async fn a_live_attach_is_cut_when_the_re_check_meets_a_store_fault() {
    let mut rig = start_rig().await;
    let cap = rig.issue_expiring(4, EXPIRY_WINDOW).await;
    rig.attach(5, &cap).await;
    rig.h.store.as_ref().unwrap().pool().close().await;

    rig.expect_cut(EXPIRY_WINDOW + EXPIRY_SLICE + PATIENCE)
        .await;
}

/// The cascade reaches the attach's capability: revoking the PARENT of the
/// `SandboxExec` a live attach holds ends the terminal.
#[tokio::test]
async fn revoking_the_parent_of_the_exec_capability_cuts_a_live_attach() {
    let mut rig = start_rig().await;
    let parent = wire_issue(&mut rig.conn, 4, &exec_grant(), "exec").await;
    rig.conn
        .send(&proto::ClientFrame {
            request_id: 5,
            body: Some(proto::client_frame::Body::AttenuateCapability(
                proto::AttenuateCapabilityRequest {
                    parent_id: parent.clone(),
                    child_grant_payload: proxenos_capabilities::encode_grant(&exec_grant()),
                    binding: "session".into(),
                    expires_at: String::new(),
                    label: "exec.child".into(),
                },
            )),
        })
        .await
        .unwrap();
    let child = match recv_frame(&mut rig.conn).await.body {
        Some(proto::server_frame::Body::AttenuateCapability(r)) => r.capability_id,
        other => panic!("expected AttenuateCapability, got {other:?}"),
    };
    rig.attach(6, &child).await;

    rig.revoke_elsewhere(&parent).await;

    rig.expect_cut(PATIENCE).await;
    assert_eq!(
        denied_reasons(&rig.h, &child).await,
        vec!["revoked".to_owned()]
    );
    rig.h.shutdown().await;
}

/// The control: a revocation of ANOTHER capability makes the attach check
/// its own again, and the terminal stays up. The re-check's own row is
/// awaited first, so an attach that never checks again fails here.
#[tokio::test]
async fn a_revoke_elsewhere_leaves_a_live_attach_up() {
    let mut rig = start_rig().await;
    let cap = wire_issue(&mut rig.conn, 4, &exec_grant(), "exec").await;
    let other = wire_issue(&mut rig.conn, 5, &exec_grant(), "other").await;
    rig.attach(6, &cap).await;

    rig.revoke_elsewhere(&other).await;
    assert_eq!(
        await_checked_summaries(&rig.h, &cap, 2).await[..2],
        [
            "sandbox_attach".to_owned(),
            "sandbox_attach re-check".to_owned()
        ],
        "the attach's check, then its passing re-check"
    );

    rig.type_in(b"still here").await;
    assert_eq!(
        rig.guest_input(PATIENCE).await,
        Some(b"still here".to_vec())
    );
    assert!(denied_reasons(&rig.h, &cap).await.is_empty());
    rig.h.shutdown().await;
}

/// A revoke that lands while the attach starts is judged before the OK: an
/// Error frame, the connection still in RPC mode, and the program that was
/// started is hung up.
#[tokio::test]
async fn a_revoke_during_the_start_refuses_before_the_switch_and_hangs_up() {
    let mut rig = start_rig().await;
    let cap = wire_issue(&mut rig.conn, 4, &exec_grant(), "exec").await;
    let hold = rig.hold_starts();
    rig.start_attach(5, &cap).await;
    tokio::time::timeout(PATIENCE, hold.entered.notified())
        .await
        .expect("the attach reaches the seam");

    rig.revoke_elsewhere(&cap).await;
    hold.release.notify_one();

    let message = expect_error(&mut rig.conn, 5, error_codes::REVOKED).await;
    assert_eq!(message, "capability revoked");
    ping_answers(&mut rig.conn, 6).await;
    rig.expect_hang_up(PATIENCE).await;
    rig.expect_guest_quiet().await;
    assert_eq!(
        denied_reasons(&rig.h, &cap).await,
        vec!["revoked".to_owned()]
    );
    rig.h.shutdown().await;
}

/// A client that leaves while its attach starts leaves no program behind:
/// the OK cannot be sent, and the terminal is hung up.
#[tokio::test]
async fn a_client_gone_during_the_start_is_hung_up() {
    let mut rig = start_rig().await;
    let cap = wire_issue(&mut rig.conn, 4, &exec_grant(), "exec").await;
    let hold = rig.hold_starts();
    rig.start_attach(5, &cap).await;
    tokio::time::timeout(PATIENCE, hold.entered.notified())
        .await
        .expect("the attach reaches the seam");

    rig.conn = rig.h.connect().await; // the attach's connection is dropped
    hold.release.notify_one();

    rig.expect_hang_up(PATIENCE).await;
    rig.h.shutdown().await;
}

/// The same with the capability revoked during the start: the refusal cannot
/// be answered either, and the terminal is hung up all the same.
#[tokio::test]
async fn a_client_gone_before_the_refusal_is_answered_is_hung_up() {
    let mut rig = start_rig().await;
    let cap = wire_issue(&mut rig.conn, 4, &exec_grant(), "exec").await;
    let hold = rig.hold_starts();
    rig.start_attach(5, &cap).await;
    tokio::time::timeout(PATIENCE, hold.entered.notified())
        .await
        .expect("the attach reaches the seam");

    rig.revoke_elsewhere(&cap).await;
    rig.conn = rig.h.connect().await; // the attach's connection is dropped
    hold.release.notify_one();

    rig.expect_hang_up(PATIENCE).await;
    assert_eq!(
        denied_reasons(&rig.h, &cap).await,
        vec!["revoked".to_owned()]
    );
    rig.h.shutdown().await;
}

/// A refusal with the outgoing FIFO full and a guest that reads nothing: the
/// connection closes at once. When the guest reads again it gets the input
/// taken before, then the hang-up, and never the input typed after the
/// revoke (with no room in the FIFO, the relay could not pass it on before
/// its re-check refused).
#[tokio::test]
async fn a_refusal_closes_the_connection_while_the_hang_up_waits_for_room() {
    let mut rig = start_rig().await;
    let cap = wire_issue(&mut rig.conn, 4, &exec_grant(), "exec").await;
    rig.attach(5, &cap).await;
    rig.fill_fifo().await;

    rig.revoke_elsewhere(&cap).await;
    // The door may have closed the connection already.
    let _ = rig.try_type_in(b"after").await;
    rig.expect_connection_end().await;

    loop {
        match rig.guest_frame(PATIENCE).await {
            Some(ScfBody::PtyInput(input)) => assert!(
                input.chunk.iter().all(|b| *b == b'q'),
                "input typed after the revoke reached the guest"
            ),
            Some(ScfBody::PtyClose(close)) => {
                assert_eq!(close.exec_id, FAKE_ATTACH_EXEC_ID);
                break;
            }
            other => panic!("expected the queued input, then PtyClose, got {other:?}"),
        }
    }
    rig.expect_guest_quiet().await;
    rig.h.shutdown().await;
}
