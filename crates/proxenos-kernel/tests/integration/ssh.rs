// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! Wire-level exercise of the fleet-SSH dial door (IPC tags 102–103,
//! gortyn/2.2) over the shared harness with a scripted `SshDialer`: the
//! refusal ladder (every rung answers pre-switch — the tag-91 contract),
//! the unset-seam refusals, the post-switch relay (bytes both ways, the
//! counts, EOF / shutdown / oversize teardown, the client-EOF FIN), the
//! pin-store semantics over the wire, and the known-hosts read. Unlike tag
//! 91 the success body IS reachable here: the fake hands out one half of an
//! in-memory duplex and the test drives the other half as "the target".

#![cfg(unix)]

use crate::handshake::{
    GRANT_LOCAL_SEAT, Harness, enrol_harness_seat, expect_error, grant_now, issue_capability_frame,
    open_session, recv_frame, revoke_seeded_grant,
};
use proxenos_capabilities::CapabilityGrant;
use proxenos_ipc::Connection;
use proxenos_kernel::error_codes;
use proxenos_kernel::ssh::{SshDialActor, SshDialError, SshDialed, SshDialer, SshPinStore};
use proxenos_proto::ipc as proto;
use proxenos_types::{SessionId, UserId};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _, DuplexStream};
use uuid::Uuid;

/// Dials succeed (a duplex stream + the served host keys).
pub(crate) const SEAT: &str = "6f2a1c3e-9b4d-4e8f-8a1b-2c3d4e5f6a7b";
/// `UnknownPeer`.
pub(crate) const UNKNOWN: &str = "0b1c2d3e-4f5a-4b6c-8d7e-9f0a1b2c3d4e";
/// `Unavailable`.
pub(crate) const DOWN: &str = "9a8b7c6d-5e4f-4a3b-9c2d-1e0f9a8b7c6d";
/// `Refused` with a REGISTERED reason.
pub(crate) const REFUSING: &str = "11111111-1111-4111-8111-111111111111";
/// `Refused` with a peer-authored, unregistered reason.
pub(crate) const HOSTILE: &str = "22222222-2222-4222-8222-222222222222";
/// `Protocol` (the empty-host_keys skew refusal).
pub(crate) const SKEWED: &str = "33333333-3333-4333-8333-333333333333";
/// A successful dial carrying a peer-authored key outside the documented
/// `"<type> <base64>"` shape.
pub(crate) const MALFORMED_KEYS: &str = "55555555-5555-4555-8555-555555555555";
/// A successful dial whose one-byte stream buffer makes partial-write
/// backpressure deterministic.
const BACKPRESSURED: &str = "44444444-4444-4444-8444-444444444444";
pub(crate) const KEY_A: &str = "ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIFakeHostKeyA";
pub(crate) const KEY_B: &str = "ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIFakeHostKeyB";
pub(crate) const HOSTILE_REASON: &str = "\u{1b}[31mpwned\u{1b}[0m";
const PATIENCE: Duration = Duration::from_secs(5);

pub(crate) type Call = (String, String, SshDialActor);

/// A hook the fake runs INSIDE a dial, after the doors' local pre-checks and
/// before the stream is handed back — how a test lands a pin-store change
/// between the egress branch's pre-check and its verify (gortyn/5.3 P5-2c).
type DuringDial = Box<dyn FnOnce() + Send>;

/// A scripted dialer: per-uuid outcomes, rotatable host keys, the far end
/// of every stream it hands out (in dial order), and the recorded calls.
/// Shared with the egress-branch rig (`mesh_branch.rs`): ONE fake behind
/// both doors (gortyn/5.3, the kickoff's Q10).
pub(crate) struct FakeSshDialer {
    host_keys: Mutex<Vec<String>>,
    far_ends: Mutex<Vec<DuplexStream>>,
    calls: Mutex<Vec<Call>>,
    during_dial: Mutex<Option<DuringDial>>,
    hold: Mutex<Option<Arc<DialHold>>>,
}

/// A dial parked inside the fake until released — how a test revokes from
/// another session between the door's capability rung and its switch
/// (owed/release-readiness/t13/14). `during_next_dial` is sync, so it
/// cannot await a revoke.
#[derive(Default)]
pub(crate) struct DialHold {
    pub(crate) entered: tokio::sync::Notify,
    pub(crate) release: tokio::sync::Notify,
}

impl FakeSshDialer {
    pub(crate) fn new() -> Arc<Self> {
        Arc::new(Self {
            host_keys: Mutex::new(vec![KEY_A.to_owned()]),
            far_ends: Mutex::new(Vec::new()),
            calls: Mutex::new(Vec::new()),
            during_dial: Mutex::new(None),
            hold: Mutex::new(None),
        })
    }

    /// Park the NEXT dial inside the fake until `release` is notified.
    pub(crate) fn hold_next_dial(&self) -> Arc<DialHold> {
        let hold = Arc::new(DialHold::default());
        *self.hold.lock().unwrap() = Some(hold.clone());
        hold
    }

    /// Rotate the host keys the target serves from now on.
    pub(crate) fn serve(&self, keys: &[&str]) {
        *self.host_keys.lock().unwrap() = keys.iter().map(|k| k.to_string()).collect();
    }

    /// Run `hook` inside the NEXT dial only.
    pub(crate) fn during_next_dial(&self, hook: impl FnOnce() + Send + 'static) {
        *self.during_dial.lock().unwrap() = Some(Box::new(hook));
    }

    /// The far end of the MOST RECENT dial. A dial the door refused at
    /// the pin rung still handed out a stream (dropped daemon-side), so its
    /// orphaned far end must never be mistaken for a live session's.
    pub(crate) fn take_far_end(&self) -> DuplexStream {
        self.far_ends
            .lock()
            .unwrap()
            .pop()
            .expect("a dial handed out a stream")
    }

    pub(crate) fn calls(&self) -> Vec<Call> {
        self.calls.lock().unwrap().clone()
    }
}

/// The fake's admitted stream: a duplex half that holds the caller's stream
/// slot for its whole life, as `MeshSshDialer`'s guard does (gortyn/5.3 P5-7)
/// — so a rig over this fake sees a slot freed exactly when the stream drops.
struct SlottedStream {
    inner: DuplexStream,
    _slot: Option<proxenos_sandbox::egress::MeshStreamSlot>,
}

impl tokio::io::AsyncRead for SlottedStream {
    fn poll_read(
        mut self: std::pin::Pin<&mut Self>,
        cx: &mut std::task::Context<'_>,
        buf: &mut tokio::io::ReadBuf<'_>,
    ) -> std::task::Poll<std::io::Result<()>> {
        std::pin::Pin::new(&mut self.inner).poll_read(cx, buf)
    }
}

impl tokio::io::AsyncWrite for SlottedStream {
    fn poll_write(
        mut self: std::pin::Pin<&mut Self>,
        cx: &mut std::task::Context<'_>,
        data: &[u8],
    ) -> std::task::Poll<std::io::Result<usize>> {
        std::pin::Pin::new(&mut self.inner).poll_write(cx, data)
    }

    fn poll_flush(
        mut self: std::pin::Pin<&mut Self>,
        cx: &mut std::task::Context<'_>,
    ) -> std::task::Poll<std::io::Result<()>> {
        std::pin::Pin::new(&mut self.inner).poll_flush(cx)
    }

    fn poll_shutdown(
        mut self: std::pin::Pin<&mut Self>,
        cx: &mut std::task::Context<'_>,
    ) -> std::task::Poll<std::io::Result<()>> {
        std::pin::Pin::new(&mut self.inner).poll_shutdown(cx)
    }
}

#[async_trait::async_trait]
impl SshDialer for FakeSshDialer {
    async fn open_ssh(
        &self,
        peer_device_uuid: String,
        target_service: String,
        actor: SshDialActor,
        slot: Option<proxenos_sandbox::egress::MeshStreamSlot>,
    ) -> Result<SshDialed, SshDialError> {
        self.calls
            .lock()
            .unwrap()
            .push((peer_device_uuid.clone(), target_service, actor));
        let hook = self.during_dial.lock().unwrap().take();
        if let Some(hook) = hook {
            hook();
        }
        let hold = self.hold.lock().unwrap().take();
        if let Some(hold) = hold {
            hold.entered.notify_one();
            hold.release.notified().await;
        }
        // A failed dial drops `slot` here, with the dial's work.
        match peer_device_uuid.as_str() {
            UNKNOWN => Err(SshDialError::UnknownPeer(peer_device_uuid)),
            DOWN => Err(SshDialError::Unavailable("supervisor stopped".into())),
            REFUSING => Err(SshDialError::Refused("no_matching_grant".into())),
            HOSTILE => Err(SshDialError::Refused(HOSTILE_REASON.into())),
            SKEWED => Err(SshDialError::Protocol(
                "ssh acceptance carried no host keys".into(),
            )),
            _ => {
                let capacity = if peer_device_uuid == BACKPRESSURED {
                    1
                } else {
                    64 * 1024
                };
                let (near, far) = tokio::io::duplex(capacity);
                self.far_ends.lock().unwrap().push(far);
                let host_keys = if peer_device_uuid == MALFORMED_KEYS {
                    vec![format!("{KEY_A} \u{1b}[31mpeer-comment")]
                } else {
                    self.host_keys.lock().unwrap().clone()
                };
                Ok(SshDialed {
                    stream: Box::new(SlottedStream {
                        inner: near,
                        _slot: slot,
                    }),
                    host_keys,
                })
            }
        }
    }
}

struct Rig {
    h: Harness,
    dialer: Arc<FakeSshDialer>,
    pins: Arc<SshPinStore>,
    _pins_dir: tempfile::TempDir,
}

async fn start_rig(with_dialer: bool, with_pins: bool) -> Rig {
    start_rig_on(Harness::start().await, with_dialer, with_pins)
}

/// [`start_rig`] on a harness whose grant plane's snapshot names this seat
/// [`GRANT_LOCAL_SEAT`], so the door's self rung (gortyn/5.3 P5-15) can fire.
async fn start_enrolled_rig() -> Rig {
    let h = Harness::start_with_grant_plane().await;
    enrol_harness_seat(&h, &proxenos_mesh_cert::MeshRoot::generate(), grant_now());
    start_rig_on(h, true, true)
}

fn start_rig_on(h: Harness, with_dialer: bool, with_pins: bool) -> Rig {
    let dialer = FakeSshDialer::new();
    if with_dialer {
        let seam: Arc<dyn SshDialer> = dialer.clone();
        assert!(h.kernel.ssh_dialer.set(seam).is_ok(), "fresh kernel");
    }
    let pins_dir = tempfile::tempdir().unwrap();
    let pins = Arc::new(SshPinStore::new(pins_dir.path()));
    if with_pins {
        assert!(h.kernel.ssh_pins.set(pins.clone()).is_ok(), "fresh kernel");
    }
    Rig {
        h,
        dialer,
        pins,
        _pins_dir: pins_dir,
    }
}

pub(crate) fn dial_grant(targets: &[&str]) -> CapabilityGrant {
    CapabilityGrant::SshDial {
        target_device_uuids: targets.iter().map(|t| t.to_string()).collect(),
    }
}

pub(crate) fn dial_frame(
    req_id: u64,
    target: &str,
    service: &str,
    cap: &str,
) -> proto::ClientFrame {
    proto::ClientFrame {
        request_id: req_id,
        body: Some(proto::client_frame::Body::SshDial(proto::SshDialRequest {
            target_device_uuid: target.into(),
            target_service: service.into(),
            dial_capability_id: cap.into(),
        })),
    }
}

fn known_hosts_frame(req_id: u64, host: &str) -> proto::ClientFrame {
    proto::ClientFrame {
        request_id: req_id,
        body: Some(proto::client_frame::Body::SshKnownHosts(
            proto::SshKnownHostsRequest { host: host.into() },
        )),
    }
}

fn stdin_frame(bytes: &[u8]) -> proto::SshClientFrame {
    proto::SshClientFrame {
        body: Some(proto::ssh_client_frame::Body::StdinChunk(bytes.to_vec())),
    }
}

pub(crate) async fn mint(conn: &mut Connection, req_id: u64, grant: &CapabilityGrant) -> String {
    conn.send(&issue_capability_frame(
        req_id, grant, "session", "", "ssh-test",
    ))
    .await
    .unwrap();
    match recv_frame(conn).await.body {
        Some(proto::server_frame::Body::IssueCapability(r)) => r.capability_id,
        other => panic!("expected IssueCapability, got {other:?}"),
    }
}

async fn known_hosts(conn: &mut Connection, req_id: u64, host: &str) -> Vec<String> {
    conn.send(&known_hosts_frame(req_id, host)).await.unwrap();
    match recv_frame(conn).await.body {
        Some(proto::server_frame::Body::SshKnownHosts(r)) => r.lines,
        other => panic!("expected SshKnownHosts, got {other:?}"),
    }
}

/// Send the dial and expect the empty OK — the mode switch.
pub(crate) async fn dial_and_switch(conn: &mut Connection, req_id: u64, target: &str, cap: &str) {
    conn.send(&dial_frame(req_id, target, "", cap))
        .await
        .unwrap();
    let frame = recv_frame(conn).await;
    assert_eq!(frame.request_id, req_id);
    assert!(
        matches!(frame.body, Some(proto::server_frame::Body::SshDial(_))),
        "expected the SshDial OK (the switch), got {:?}",
        frame.body
    );
}

async fn recv_ssh(conn: &mut Connection) -> proto::SshServerFrame {
    tokio::time::timeout(PATIENCE, conn.recv::<proto::SshServerFrame>())
        .await
        .expect("no post-switch frame within 5s")
        .unwrap()
        .expect("connection closed before the expected frame")
}

pub(crate) async fn expect_closed(conn: &mut Connection) -> proto::SshClosed {
    match recv_ssh(conn).await.body {
        Some(proto::ssh_server_frame::Body::Closed(c)) => c,
        other => panic!("expected Closed, got {other:?}"),
    }
}

pub(crate) async fn expect_connection_end(conn: &mut Connection) {
    let end = tokio::time::timeout(PATIENCE, conn.recv::<proto::SshServerFrame>())
        .await
        .expect("connection did not close within 5s")
        .unwrap();
    assert!(end.is_none(), "closed must be the final frame, got {end:?}");
}

pub(crate) async fn ping_answers(conn: &mut Connection, req_id: u64) {
    conn.send(&proto::ClientFrame {
        request_id: req_id,
        body: Some(proto::client_frame::Body::Ping(proto::PingRequest {})),
    })
    .await
    .unwrap();
    let frame = recv_frame(conn).await;
    assert!(
        matches!(frame.body, Some(proto::server_frame::Body::Ping(_))),
        "every refusal returns Ok(false) with the connection still dispatching"
    );
}

/// One complete successful session on a FRESH connection (the switch
/// consumes a connection): mint, dial, let the target close, read the
/// `closed{eof}`. Returns the closed frame.
async fn dial_session(rig: &Rig, target: &str) -> proto::SshClosed {
    let mut conn = rig.h.connect().await;
    open_session(&mut conn).await;
    let cap = mint(&mut conn, 2, &dial_grant(&[target])).await;
    dial_and_switch(&mut conn, 3, target, &cap).await;
    drop(rig.dialer.take_far_end());
    let closed = expect_closed(&mut conn).await;
    expect_connection_end(&mut conn).await;
    closed
}

/// The ladder: every refusal answers an Error frame BEFORE any mode switch
/// — code AND message pinned per rung — and the connection stays in RPC
/// mode afterwards (the follow-up Ping still answers).
#[tokio::test]
async fn ssh_dial_refusals_come_before_any_mode_switch() {
    let rig = start_enrolled_rig().await;
    let mut conn = rig.h.connect().await;
    open_session(&mut conn).await;
    let seat_cap = mint(&mut conn, 2, &dial_grant(&[SEAT])).await;

    // Rung: not a uuid.
    conn.send(&dial_frame(10, "not-a-uuid", "", &seat_cap))
        .await
        .unwrap();
    let msg = expect_error(&mut conn, 10, error_codes::BAD_REQUEST).await;
    assert_eq!(msg, "target_device_uuid is not a UUID");

    // Rung: an unknown service (the vocabulary has one home).
    conn.send(&dial_frame(11, SEAT, "telnet", &seat_cap))
        .await
        .unwrap();
    let msg = expect_error(&mut conn, 11, error_codes::BAD_REQUEST).await;
    assert_eq!(msg, "target_service is not a known fleet-SSH service");

    // Rung (gortyn/5.3 P5-15): this seat's own device, after UUID and
    // service validation and before the seam — and so before the capability
    // too: `seat_cap` does not cover it, and self still wins.
    conn.send(&dial_frame(40, GRANT_LOCAL_SEAT, "", &seat_cap))
        .await
        .unwrap();
    let msg = expect_error(&mut conn, 40, error_codes::BAD_REQUEST).await;
    assert_eq!(
        msg,
        "target_device_uuid is this seat's own device; a seat never dials itself"
    );

    // Rungs: the supplied capability — not a uuid / not found (opacity) /
    // a cap for ANOTHER target / a cap of another kind.
    conn.send(&dial_frame(12, SEAT, "", "not-a-uuid"))
        .await
        .unwrap();
    let msg = expect_error(&mut conn, 12, error_codes::BAD_REQUEST).await;
    assert_eq!(msg, "capability_id is not a UUID");
    conn.send(&dial_frame(13, SEAT, "", &Uuid::new_v4().to_string()))
        .await
        .unwrap();
    let msg = expect_error(&mut conn, 13, error_codes::NOT_FOUND).await;
    assert_eq!(msg, "capability not found");
    let other_cap = mint(&mut conn, 14, &dial_grant(&[UNKNOWN])).await;
    conn.send(&dial_frame(15, SEAT, "", &other_cap))
        .await
        .unwrap();
    let msg = expect_error(&mut conn, 15, error_codes::PERMISSION_DENIED).await;
    assert_eq!(msg, "requested grant exceeds capability");
    let foreign_cap = mint(
        &mut conn,
        16,
        &CapabilityGrant::MeshInference {
            model_patterns: vec!["**".into()],
        },
    )
    .await;
    conn.send(&dial_frame(17, SEAT, "", &foreign_cap))
        .await
        .unwrap();
    let msg = expect_error(&mut conn, 17, error_codes::PERMISSION_DENIED).await;
    assert_eq!(msg, "requested grant exceeds capability");

    // Rungs: the seam's documented map.
    let unknown_cap = mint(&mut conn, 18, &dial_grant(&[UNKNOWN])).await;
    conn.send(&dial_frame(19, UNKNOWN, "", &unknown_cap))
        .await
        .unwrap();
    let msg = expect_error(&mut conn, 19, error_codes::NOT_FOUND).await;
    assert_eq!(
        msg,
        format!("peer device {UNKNOWN} is not in the installed authorized set")
    );
    let down_cap = mint(&mut conn, 20, &dial_grant(&[DOWN])).await;
    conn.send(&dial_frame(21, DOWN, "", &down_cap))
        .await
        .unwrap();
    let msg = expect_error(&mut conn, 21, error_codes::UNAVAILABLE).await;
    assert_eq!(msg, "supervisor stopped");
    let refusing_cap = mint(&mut conn, 22, &dial_grant(&[REFUSING])).await;
    conn.send(&dial_frame(23, REFUSING, "", &refusing_cap))
        .await
        .unwrap();
    let msg = expect_error(&mut conn, 23, error_codes::PERMISSION_DENIED).await;
    assert_eq!(
        msg,
        format!("target {REFUSING} refused the ssh dial: no_matching_grant"),
        "a registered reason relays byte-exact"
    );
    let hostile_cap = mint(&mut conn, 24, &dial_grant(&[HOSTILE])).await;
    conn.send(&dial_frame(25, HOSTILE, "", &hostile_cap))
        .await
        .unwrap();
    let msg = expect_error(&mut conn, 25, error_codes::PERMISSION_DENIED).await;
    assert_eq!(
        msg,
        format!("target {HOSTILE} refused the ssh dial: unregistered_refusal_reason"),
        "a peer-authored string never reaches the client"
    );
    assert!(!msg.contains('\u{1b}'));
    let skewed_cap = mint(&mut conn, 26, &dial_grant(&[SKEWED])).await;
    conn.send(&dial_frame(27, SKEWED, "", &skewed_cap))
        .await
        .unwrap();
    let msg = expect_error(&mut conn, 27, error_codes::INTERNAL).await;
    assert_eq!(
        msg,
        "ssh dial protocol fault: ssh acceptance carried no host keys"
    );

    // Rung: the pin mismatch — pin SEAT through a successful session on
    // another connection, rotate the served keys, then dial here.
    let closed = dial_session(&rig, SEAT).await;
    assert_eq!(closed.reason, "eof");
    rig.dialer.serve(&[KEY_B]);
    conn.send(&dial_frame(28, SEAT, "", &seat_cap))
        .await
        .unwrap();
    let msg = expect_error(&mut conn, 28, error_codes::PERMISSION_DENIED).await;
    assert!(
        msg.starts_with(&format!("host key pin mismatch for {SEAT}.mesh:")),
        "{msg}"
    );
    assert!(
        msg.contains(&rig.pins.path().display().to_string()),
        "{msg}"
    );
    assert!(
        msg.contains(&format!("ssh-keygen -R {SEAT}.mesh -f")),
        "{msg}"
    );

    // Still in RPC mode after every rung.
    ping_answers(&mut conn, 29).await;

    // Every refused dial reached the seam with the REAL actor tuple; the
    // pin-refused one too (its stream was dropped pre-splice).
    let calls = rig.dialer.calls();
    assert_eq!(calls.len(), 7, "{calls:?}");
    assert!(calls.iter().all(|c| c.1 == "ssh"
        && c.2.user.is_some()
        && c.2.session.is_some()
        && c.2.sandbox.is_none()));

    drop(conn);
    rig.h.shutdown().await;
}

/// The unset-seam posture is fail-closed and ordered: no dialer answers
/// `unavailable` naming the mesh (before any capability is consulted), no
/// pin store answers `unavailable` naming the store on BOTH doors, and the
/// dialer check precedes the pin-store check.
#[tokio::test]
async fn ssh_doors_are_unavailable_without_a_dialer_or_a_pin_store() {
    const NO_DIALER: &str =
        "ssh dialing is not configured on this seat (no [mesh] config, or a mesh-less build)";
    const NO_PINS: &str = "the ssh host-key pin store is not available on this daemon";

    // Dialer unset, pins set: the dial refuses; the read still answers.
    let rig = start_rig(false, true).await;
    let mut conn = rig.h.connect().await;
    open_session(&mut conn).await;
    conn.send(&dial_frame(2, SEAT, "", "not-consulted"))
        .await
        .unwrap();
    assert_eq!(
        expect_error(&mut conn, 2, error_codes::UNAVAILABLE).await,
        NO_DIALER
    );
    assert!(known_hosts(&mut conn, 3, SEAT).await.is_empty());
    ping_answers(&mut conn, 4).await;
    drop(conn);
    rig.h.shutdown().await;

    // Dialer set, pins unset: both doors refuse.
    let rig = start_rig(true, false).await;
    let mut conn = rig.h.connect().await;
    open_session(&mut conn).await;
    conn.send(&dial_frame(2, SEAT, "", "not-consulted"))
        .await
        .unwrap();
    assert_eq!(
        expect_error(&mut conn, 2, error_codes::UNAVAILABLE).await,
        NO_PINS
    );
    conn.send(&known_hosts_frame(3, SEAT)).await.unwrap();
    assert_eq!(
        expect_error(&mut conn, 3, error_codes::UNAVAILABLE).await,
        NO_PINS
    );
    assert!(rig.dialer.calls().is_empty(), "no dial without a pin store");
    drop(conn);
    rig.h.shutdown().await;

    // Neither: the dialer rung answers first.
    let rig = start_rig(false, false).await;
    let mut conn = rig.h.connect().await;
    open_session(&mut conn).await;
    conn.send(&dial_frame(2, SEAT, "", "not-consulted"))
        .await
        .unwrap();
    assert_eq!(
        expect_error(&mut conn, 2, error_codes::UNAVAILABLE).await,
        NO_DIALER
    );
    drop(conn);
    rig.h.shutdown().await;
}

/// The happy path: the OK switches the connection; stdin chunks reach the
/// target and target bytes come back as output chunks; the target's EOF
/// ends the relay with `closed{eof}` carrying the door's own counts, then
/// the connection closes; the seam saw the REAL actor tuple; the pin was
/// written.
#[tokio::test]
async fn ssh_dial_switches_relays_both_ways_and_closes_with_counts() {
    let rig = start_rig(true, true).await;
    let mut conn = rig.h.connect().await;
    let open = open_session(&mut conn).await;
    let cap = mint(&mut conn, 2, &dial_grant(&[SEAT])).await;
    dial_and_switch(&mut conn, 3, SEAT, &cap).await;
    let mut far = rig.dialer.take_far_end();

    conn.send(&stdin_frame(b"hello")).await.unwrap();
    let mut buf = [0u8; 5];
    tokio::time::timeout(PATIENCE, far.read_exact(&mut buf))
        .await
        .expect("stdin chunk did not reach the target")
        .unwrap();
    assert_eq!(&buf, b"hello");

    far.write_all(b"world!!").await.unwrap();
    match recv_ssh(&mut conn).await.body {
        Some(proto::ssh_server_frame::Body::OutputChunk(chunk)) => assert_eq!(chunk, b"world!!"),
        other => panic!("expected OutputChunk, got {other:?}"),
    }

    drop(far);
    let closed = expect_closed(&mut conn).await;
    assert_eq!(closed.reason, "eof");
    assert_eq!(closed.bytes_up, 5);
    assert_eq!(closed.bytes_down, 7);
    expect_connection_end(&mut conn).await;

    let calls = rig.dialer.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].0, SEAT);
    assert_eq!(calls[0].1, "ssh");
    assert_eq!(
        calls[0].2,
        SshDialActor {
            user: Some(UserId(Uuid::parse_str(&open.user_id).unwrap())),
            session: Some(SessionId(Uuid::parse_str(&open.session_id).unwrap())),
            // gortyn/5.3 P5-4: the host door dials for no sandbox, so its
            // flow row keeps `actor_sandbox` NULL.
            sandbox: None,
        },
        "the door hands the seam the REAL caller, and no sandbox"
    );
    assert_eq!(rig.pins.pinned_keys(SEAT).unwrap(), vec![KEY_A.to_owned()]);
    rig.h.shutdown().await;
}

/// The client vanishing (drop, no frame) tears the mesh stream down: the
/// target reads EOF promptly (the door's courtesy FIN + drop), nothing hangs.
#[tokio::test]
async fn ssh_dial_client_eof_tears_the_stream_down() {
    let rig = start_rig(true, true).await;
    let mut conn = rig.h.connect().await;
    open_session(&mut conn).await;
    let cap = mint(&mut conn, 2, &dial_grant(&[SEAT])).await;
    dial_and_switch(&mut conn, 3, SEAT, &cap).await;
    let mut far = rig.dialer.take_far_end();
    drop(conn);
    let mut buf = [0u8; 16];
    let n = tokio::time::timeout(PATIENCE, far.read(&mut buf))
        .await
        .expect("the target did not see EOF within 5s")
        .unwrap();
    assert_eq!(n, 0, "the target reads EOF, not bytes");
    rig.h.shutdown().await;
}

/// Daemon shutdown mid-relay ends the session with `closed{shutdown}`.
#[tokio::test]
async fn ssh_dial_shutdown_ends_the_relay_with_reason_shutdown() {
    let rig = start_rig(true, true).await;
    let mut conn = rig.h.connect().await;
    open_session(&mut conn).await;
    let cap = mint(&mut conn, 2, &dial_grant(&[SEAT])).await;
    dial_and_switch(&mut conn, 3, SEAT, &cap).await;
    let _far = rig.dialer.take_far_end();
    rig.h.shutdown.cancel();
    let closed = expect_closed(&mut conn).await;
    assert_eq!(closed.reason, "shutdown");
    drop(conn);
    rig.h.shutdown().await;
}

/// A non-conforming client (a stdin chunk over the 64 KiB bound) ends the
/// relay with `closed{error}`; the bytes are not forwarded.
#[tokio::test]
async fn ssh_dial_an_oversize_stdin_chunk_ends_the_relay_with_error() {
    let rig = start_rig(true, true).await;
    let mut conn = rig.h.connect().await;
    open_session(&mut conn).await;
    let cap = mint(&mut conn, 2, &dial_grant(&[SEAT])).await;
    dial_and_switch(&mut conn, 3, SEAT, &cap).await;
    let _far = rig.dialer.take_far_end();
    conn.send(&stdin_frame(&vec![0u8; 64 * 1024 + 1]))
        .await
        .unwrap();
    let closed = expect_closed(&mut conn).await;
    assert_eq!(closed.reason, "error");
    assert_eq!(closed.bytes_up, 0);
    expect_connection_end(&mut conn).await;
    rig.h.shutdown().await;
}

/// A target that violates the host-key line shape is refused before the mode
/// switch or any pin write. The error is project-authored and identifies only
/// the position, never the target-authored bytes; the connection stays RPC.
#[tokio::test]
async fn ssh_dial_refuses_malformed_peer_keys_without_poisoning_the_store() {
    let rig = start_rig(true, true).await;
    let mut conn = rig.h.connect().await;
    open_session(&mut conn).await;
    let cap = mint(&mut conn, 2, &dial_grant(&[MALFORMED_KEYS])).await;
    conn.send(&dial_frame(3, MALFORMED_KEYS, "", &cap))
        .await
        .unwrap();
    let message = expect_error(&mut conn, 3, error_codes::INTERNAL).await;
    assert_eq!(
        message,
        "ssh host-key pin store fault: target served malformed ssh host key at position 1; \
         expected <type> <base64>"
    );
    assert!(
        !message.contains('\u{1b}'),
        "peer bytes must not be relayed"
    );
    assert!(!rig.pins.path().exists(), "no poisoned pin file");
    ping_answers(&mut conn, 4).await;

    let mut far = rig.dialer.take_far_end();
    let mut byte = [0];
    assert_eq!(far.read(&mut byte).await.unwrap(), 0, "no bytes crossed");
    drop(conn);
    rig.h.shutdown().await;
}

/// The chunk bound is EXACTLY 64 KiB: a stdin chunk of that size relays
/// intact (one byte more ends the relay — the oversize test), and the
/// target's bytes come back whole.
#[tokio::test]
async fn ssh_dial_relays_a_chunk_of_exactly_the_bound() {
    let rig = start_rig(true, true).await;
    let mut conn = rig.h.connect().await;
    open_session(&mut conn).await;
    let cap = mint(&mut conn, 2, &dial_grant(&[SEAT])).await;
    dial_and_switch(&mut conn, 3, SEAT, &cap).await;
    let mut far = rig.dialer.take_far_end();

    let payload: Vec<u8> = (0..64 * 1024).map(|i| (i % 251) as u8).collect();
    conn.send(&stdin_frame(&payload)).await.unwrap();
    let mut got = vec![0u8; payload.len()];
    tokio::time::timeout(PATIENCE, far.read_exact(&mut got))
        .await
        .expect("a 64 KiB chunk must relay")
        .unwrap();
    assert_eq!(got, payload);

    far.write_all(&payload).await.unwrap();
    let mut back = Vec::new();
    while back.len() < payload.len() {
        match recv_ssh(&mut conn).await.body {
            Some(proto::ssh_server_frame::Body::OutputChunk(chunk)) => {
                assert!(chunk.len() <= 64 * 1024, "output chunks respect the bound");
                back.extend_from_slice(&chunk);
            }
            other => panic!("expected OutputChunk, got {other:?}"),
        }
    }
    assert_eq!(back, payload);

    drop(far);
    let closed = expect_closed(&mut conn).await;
    assert_eq!(closed.reason, "eof");
    assert_eq!(closed.bytes_up, payload.len() as u64);
    assert_eq!(closed.bytes_down, payload.len() as u64);
    rig.h.shutdown().await;
}

/// A blocked target write must not stop the independent target-to-client
/// direction. One byte read from the target side proves the daemon selected
/// and began the large stdin write; the one-byte duplex buffer then keeps
/// that write pending while reverse-direction output has to cross.
#[tokio::test]
async fn ssh_dial_keeps_output_flowing_while_target_input_is_backpressured() {
    let rig = start_rig(true, true).await;
    let mut conn = rig.h.connect().await;
    open_session(&mut conn).await;
    let cap = mint(&mut conn, 2, &dial_grant(&[BACKPRESSURED])).await;
    dial_and_switch(&mut conn, 3, BACKPRESSURED, &cap).await;
    let mut far = rig.dialer.take_far_end();

    let payload = vec![0x5a; 4096];
    conn.send(&stdin_frame(&payload)).await.unwrap();
    let mut received = vec![0; payload.len()];
    tokio::time::timeout(PATIENCE, far.read_exact(&mut received[..1]))
        .await
        .expect("the daemon never began the backpressured target write")
        .unwrap();

    far.write_all(b"!").await.unwrap();
    match recv_ssh(&mut conn).await.body {
        Some(proto::ssh_server_frame::Body::OutputChunk(chunk)) => assert_eq!(chunk, b"!"),
        other => panic!("expected OutputChunk during the blocked write, got {other:?}"),
    }

    tokio::time::timeout(PATIENCE, far.read_exact(&mut received[1..]))
        .await
        .expect("the target write did not resume after backpressure cleared")
        .unwrap();
    assert_eq!(received, payload);
    drop(far);

    let closed = expect_closed(&mut conn).await;
    assert_eq!(closed.reason, "eof");
    assert_eq!(closed.bytes_up, payload.len() as u64);
    assert_eq!(closed.bytes_down, 1);
    rig.h.shutdown().await;
}

/// Shutdown must win while a target write is STALLED — the half the
/// backpressure test above does not pin (there the write resumes because
/// the target keeps reading). The one-byte duplex holds the write pending;
/// cancelling the daemon's token still ends the relay with
/// `closed{shutdown}` carrying the bytes the door actually wrote, and the
/// connection closes behind it. Against the pre-rewrite single-loop relay
/// this hangs: the pending write is awaited inside the same loop that polls
/// shutdown.
#[tokio::test]
async fn ssh_dial_shutdown_ends_a_stalled_target_write() {
    let rig = start_rig(true, true).await;
    let mut conn = rig.h.connect().await;
    open_session(&mut conn).await;
    let cap = mint(&mut conn, 2, &dial_grant(&[BACKPRESSURED])).await;
    dial_and_switch(&mut conn, 3, BACKPRESSURED, &cap).await;
    let mut far = rig.dialer.take_far_end();

    conn.send(&stdin_frame(&vec![0x5a; 4096])).await.unwrap();
    let mut byte = [0u8; 1];
    tokio::time::timeout(PATIENCE, far.read_exact(&mut byte))
        .await
        .expect("the daemon never began the backpressured target write")
        .unwrap();

    rig.h.shutdown.cancel();
    let closed = expect_closed(&mut conn).await;
    assert_eq!(closed.reason, "shutdown");
    assert_eq!(closed.bytes_down, 0);
    expect_connection_end(&mut conn).await;

    // The tally is reconciled against the target rather than guessed: the
    // door counts a target write as it SUCCEEDS, so everything counted is
    // the byte read above plus whatever the one-byte buffer still holds —
    // and the rest of the 4096-byte chunk, still pending when the token
    // fired, is never counted. Reading to EOF (the door FINs the stream on
    // the way out) makes that exact without depending on whether the woken
    // write landed one more byte before the cancel.
    let mut leftover = Vec::new();
    tokio::time::timeout(PATIENCE, far.read_to_end(&mut leftover))
        .await
        .expect("the target never saw the door's FIN")
        .unwrap();
    assert!(leftover.len() <= 1, "the write was stalled: {leftover:?}");
    assert_eq!(
        closed.bytes_up,
        1 + leftover.len() as u64,
        "every counted byte reached the target, and nothing more was counted"
    );
    rig.h.shutdown().await;
}

/// The ordering + tally property the split-sink rewrite rests on: with the
/// client reading nothing, the door's output frames queue in the split
/// sink; shutdown ends the relay mid-send, and the `closed` frame is
/// APPENDED behind whatever is queued — never interleaved into a
/// half-written frame. A client that only then drains sees every counted
/// byte first and `closed` LAST.
///
/// The tally survives the cancellation because each `send` flushes to
/// completion before it returns: a chunk is therefore either not taken
/// from the future yet (and not counted) or already whole in the sink, so
/// a send dropped mid-flush leaves the counted bytes queued for the final
/// `closed` send to flush out.
#[tokio::test]
async fn ssh_dial_shutdown_appends_closed_behind_the_buffered_output() {
    let rig = start_rig(true, true).await;
    let mut conn = rig.h.connect().await;
    open_session(&mut conn).await;
    let cap = mint(&mut conn, 2, &dial_grant(&[SEAT])).await;
    dial_and_switch(&mut conn, 3, SEAT, &cap).await;
    let mut far = rig.dialer.take_far_end();

    // Far more than any socket buffer, written while the client reads
    // nothing: the door's sends stall with frames still queued.
    let pump = tokio::spawn(async move {
        let _ = far.write_all(&vec![0xa5; 512 * 1024]).await;
        far
    });
    tokio::time::sleep(Duration::from_millis(100)).await;
    rig.h.shutdown.cancel();

    let mut received = 0u64;
    let closed = loop {
        match recv_ssh(&mut conn).await.body {
            Some(proto::ssh_server_frame::Body::OutputChunk(chunk)) => {
                received += chunk.len() as u64;
            }
            Some(proto::ssh_server_frame::Body::Closed(c)) => break c,
            other => panic!("expected OutputChunk or Closed, got {other:?}"),
        }
    };
    assert_eq!(closed.reason, "shutdown");
    assert!(received > 0, "the target output never reached the client");
    assert_eq!(
        closed.bytes_down, received,
        "every byte the door counted must reach the client before `closed`"
    );
    expect_connection_end(&mut conn).await;
    pump.abort();
    rig.h.shutdown().await;
}

/// A pin store that cannot be read (a directory squats on the pin path) is
/// an `internal` fault on BOTH doors — named as the pin store's, never
/// "no pin": the dial refuses pre-switch after the stream was handed out
/// (dropped daemon-side), and the read refuses instead of answering empty.
#[tokio::test]
async fn ssh_doors_report_a_pin_store_fault_as_internal() {
    let rig = start_rig(true, true).await;
    std::fs::create_dir_all(rig.pins.path()).unwrap();
    let mut conn = rig.h.connect().await;
    open_session(&mut conn).await;
    let cap = mint(&mut conn, 2, &dial_grant(&[SEAT])).await;

    conn.send(&dial_frame(3, SEAT, "", &cap)).await.unwrap();
    let msg = expect_error(&mut conn, 3, error_codes::INTERNAL).await;
    assert!(msg.starts_with("ssh host-key pin store fault: "), "{msg}");
    assert!(
        msg.contains(&rig.pins.path().display().to_string()),
        "{msg}"
    );
    assert_eq!(
        rig.dialer.calls().len(),
        1,
        "the dial happened; the pin rung refused"
    );

    conn.send(&known_hosts_frame(4, SEAT)).await.unwrap();
    let msg = expect_error(&mut conn, 4, error_codes::INTERNAL).await;
    assert!(msg.starts_with("ssh host-key pin store fault: "), "{msg}");

    ping_answers(&mut conn, 5).await;
    drop(conn);
    rig.h.shutdown().await;
}

/// The node.rs table over the wire: first connect pins; a matching second
/// dial verifies; a rotation refuses pre-switch (the connection still
/// dispatches); removing the pin file re-pins the new set, which the
/// known-hosts read then serves.
#[tokio::test]
async fn ssh_dial_pin_semantics_first_pins_mismatch_refuses_removal_repins() {
    let rig = start_rig(true, true).await;
    let mut reader = rig.h.connect().await;
    open_session(&mut reader).await;
    assert!(known_hosts(&mut reader, 2, SEAT).await.is_empty());

    assert_eq!(dial_session(&rig, SEAT).await.reason, "eof");
    assert_eq!(known_hosts(&mut reader, 3, SEAT).await, vec![KEY_A]);
    let pinned = std::fs::read_to_string(rig.pins.path()).unwrap();

    assert_eq!(dial_session(&rig, SEAT).await.reason, "eof");
    assert_eq!(
        std::fs::read_to_string(rig.pins.path()).unwrap(),
        pinned,
        "a verify never rewrites the pin"
    );

    rig.dialer.serve(&[KEY_B]);
    let mut conn = rig.h.connect().await;
    open_session(&mut conn).await;
    let cap = mint(&mut conn, 2, &dial_grant(&[SEAT])).await;
    conn.send(&dial_frame(3, SEAT, "", &cap)).await.unwrap();
    let msg = expect_error(&mut conn, 3, error_codes::PERMISSION_DENIED).await;
    assert!(msg.starts_with("host key pin mismatch for"), "{msg}");
    ping_answers(&mut conn, 4).await;
    assert_eq!(
        known_hosts(&mut reader, 4, SEAT).await,
        vec![KEY_A],
        "a mismatch never touches the pin"
    );

    std::fs::remove_file(rig.pins.path()).unwrap();
    assert_eq!(dial_session(&rig, SEAT).await.reason, "eof");
    assert_eq!(known_hosts(&mut reader, 5, SEAT).await, vec![KEY_B]);

    drop(conn);
    drop(reader);
    rig.h.shutdown().await;
}

/// The known-hosts read: `SystemMetadata`-gated, tolerant of the bare and
/// `.mesh` host forms, `bad_request` on anything else, and an empty answer
/// for an unpinned seat.
#[tokio::test]
async fn ssh_known_hosts_is_system_metadata_gated_and_tolerates_both_host_forms() {
    let rig = start_rig(true, true).await;
    let mut conn = rig.h.connect().await;
    open_session(&mut conn).await;
    assert!(known_hosts(&mut conn, 2, SEAT).await.is_empty());
    assert!(known_hosts(&mut conn, 3, UNKNOWN).await.is_empty());

    assert_eq!(dial_session(&rig, SEAT).await.reason, "eof");
    assert_eq!(known_hosts(&mut conn, 4, SEAT).await, vec![KEY_A]);
    assert_eq!(
        known_hosts(&mut conn, 5, &format!("{SEAT}.mesh")).await,
        vec![KEY_A]
    );
    assert_eq!(
        known_hosts(&mut conn, 6, &format!("{}.MESH", SEAT.to_uppercase())).await,
        vec![KEY_A]
    );
    assert!(known_hosts(&mut conn, 7, UNKNOWN).await.is_empty());

    conn.send(&known_hosts_frame(8, "mac-dev.mesh"))
        .await
        .unwrap();
    assert_eq!(
        expect_error(&mut conn, 8, error_codes::BAD_REQUEST).await,
        "host is not a device uuid (bare or <uuid>.mesh)"
    );

    revoke_seeded_grant(&mut conn, 9, "system_metadata").await;
    conn.send(&known_hosts_frame(11, SEAT)).await.unwrap();
    expect_error(&mut conn, 11, error_codes::PERMISSION_DENIED).await;

    drop(conn);
    rig.h.shutdown().await;
}

// --- owed/release-readiness/t13/14: the relay re-judges its `SshDial` ---

/// Revoke `cap` from `conn`'s session (the owner's, a DIFFERENT session from
/// the relay's) and expect the success frame.
pub(crate) async fn revoke(conn: &mut Connection, req_id: u64, cap: &str) {
    conn.send(&proto::ClientFrame {
        request_id: req_id,
        body: Some(proto::client_frame::Body::RevokeCapability(
            proto::RevokeCapabilityRequest {
                capability_id: cap.into(),
                reason: "t13/14".into(),
            },
        )),
    })
    .await
    .unwrap();
    let frame = recv_frame(conn).await;
    assert!(
        matches!(
            frame.body,
            Some(proto::server_frame::Body::RevokeCapability(_))
        ),
        "the owner's revoke from another session is accepted, got {:?}",
        frame.body
    );
}

/// The `capability.denied` reasons the engine wrote for `cap`, in chain order.
pub(crate) async fn denied_reasons(h: &Harness, cap: &str) -> Vec<String> {
    use prost::Message as _;
    let mut rows = h
        .kernel
        .audit
        .query(proxenos_audit::AuditQuery {
            event_kind: Some("capability.denied".into()),
            ..Default::default()
        })
        .await
        .unwrap();
    rows.sort_by_key(|e| e.sequence);
    rows.iter()
        .map(|e| {
            proxenos_proto::audit::CapabilityDeniedPayload::decode(e.payload.as_slice()).unwrap()
        })
        .filter(|p| p.capability_id == cap)
        .map(|p| p.reason)
        .collect()
}

/// The `operation_summary` of every `capability.checked` row for `cap`, in
/// chain order, once there are at least `n` (the relay writes its re-check's
/// row on its own task).
pub(crate) async fn await_checked_summaries(h: &Harness, cap: &str, n: usize) -> Vec<String> {
    use prost::Message as _;
    tokio::time::timeout(PATIENCE, async {
        loop {
            let mut rows = h
                .kernel
                .audit
                .query(proxenos_audit::AuditQuery {
                    event_kind: Some("capability.checked".into()),
                    ..Default::default()
                })
                .await
                .unwrap();
            rows.sort_by_key(|e| e.sequence);
            let summaries: Vec<String> = rows
                .iter()
                .map(|e| {
                    proxenos_proto::audit::CapabilityCheckedPayload::decode(e.payload.as_slice())
                        .unwrap()
                })
                .filter(|p| p.capability_id == cap)
                .map(|p| p.operation_summary)
                .collect();
            if summaries.len() >= n {
                return summaries;
            }
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    })
    .await
    .expect("the capability.checked rows did not land within 5s")
}

/// Bytes both ways over a live relay: proves it is still up.
async fn relay_round_trip(conn: &mut Connection, far: &mut DuplexStream, up: &[u8], down: &[u8]) {
    conn.send(&stdin_frame(up)).await.unwrap();
    let mut buf = vec![0u8; up.len()];
    tokio::time::timeout(PATIENCE, far.read_exact(&mut buf))
        .await
        .expect("stdin chunk did not reach the target")
        .unwrap();
    assert_eq!(buf, up);
    far.write_all(down).await.unwrap();
    match recv_ssh(conn).await.body {
        Some(proto::ssh_server_frame::Body::OutputChunk(chunk)) => assert_eq!(chunk, down),
        other => panic!("expected OutputChunk, got {other:?}"),
    }
}

/// The far end reads EOF: the door dropped (or FIN'd) the dialed stream.
async fn expect_far_eof(far: &mut DuplexStream) {
    let mut buf = [0u8; 16];
    let n = tokio::time::timeout(PATIENCE, far.read(&mut buf))
        .await
        .expect("the target did not see EOF within 5s")
        .unwrap();
    assert_eq!(n, 0, "the target reads EOF, not bytes");
}

/// The ordering AFTER the switch: an owner's revoke from ANOTHER session
/// cuts a live relay with `closed{capability_revoked}` and the door's counts;
/// the target reads EOF; the engine's re-check wrote the `revoked` denial.
#[tokio::test]
async fn a_live_ssh_relay_is_cut_when_its_dial_capability_is_revoked_from_another_session() {
    let rig = start_rig(true, true).await;
    let mut relay = rig.h.connect().await;
    open_session(&mut relay).await;
    let cap = mint(&mut relay, 2, &dial_grant(&[SEAT])).await;
    dial_and_switch(&mut relay, 3, SEAT, &cap).await;
    let mut far = rig.dialer.take_far_end();
    relay_round_trip(&mut relay, &mut far, b"hello", b"world!!").await;

    let mut owner = rig.h.connect().await;
    open_session(&mut owner).await;
    revoke(&mut owner, 2, &cap).await;

    let closed = expect_closed(&mut relay).await;
    assert_eq!(closed.reason, "capability_revoked");
    assert_eq!(closed.bytes_up, 5);
    assert_eq!(closed.bytes_down, 7);
    expect_connection_end(&mut relay).await;
    expect_far_eof(&mut far).await;
    assert_eq!(
        denied_reasons(&rig.h, &cap).await,
        vec!["revoked".to_owned()]
    );
    rig.h.shutdown().await;
}

/// The ordering BEFORE the switch: a revoke landing while the dial is in
/// flight (past the capability rung) is judged before the OK — an Error
/// frame `revoked`, no switch, the connection still dispatching, and the
/// dialed stream dropped pre-splice.
#[tokio::test]
async fn a_revoke_during_the_dial_refuses_before_the_switch() {
    let rig = start_rig(true, true).await;
    let mut relay = rig.h.connect().await;
    open_session(&mut relay).await;
    let cap = mint(&mut relay, 2, &dial_grant(&[SEAT])).await;
    let hold = rig.dialer.hold_next_dial();
    relay.send(&dial_frame(3, SEAT, "", &cap)).await.unwrap();
    tokio::time::timeout(PATIENCE, hold.entered.notified())
        .await
        .expect("the dial reaches the seam");

    let mut owner = rig.h.connect().await;
    open_session(&mut owner).await;
    revoke(&mut owner, 2, &cap).await;
    hold.release.notify_one();

    let message = expect_error(&mut relay, 3, error_codes::REVOKED).await;
    assert_eq!(message, "capability revoked");
    ping_answers(&mut relay, 4).await;
    let mut far = rig.dialer.take_far_end();
    expect_far_eof(&mut far).await;
    assert_eq!(
        denied_reasons(&rig.h, &cap).await,
        vec!["revoked".to_owned()]
    );
    rig.h.shutdown().await;
}

/// The control: a revocation ELSEWHERE moves the generation, the relay
/// re-checks, passes, and keeps carrying bytes both ways; a later target EOF
/// still closes `eof`. The re-check's own `capability.checked` row is awaited
/// before the round trip, so a relay that never re-checks fails here, and one
/// that cuts on a passing re-check has cut before the bytes move.
#[tokio::test]
async fn a_revoke_elsewhere_leaves_a_live_ssh_relay_up() {
    let rig = start_rig(true, true).await;
    let mut relay = rig.h.connect().await;
    open_session(&mut relay).await;
    let cap = mint(&mut relay, 2, &dial_grant(&[SEAT])).await;
    let other = mint(&mut relay, 3, &dial_grant(&[SEAT])).await;
    dial_and_switch(&mut relay, 4, SEAT, &cap).await;
    let mut far = rig.dialer.take_far_end();

    let mut owner = rig.h.connect().await;
    open_session(&mut owner).await;
    revoke(&mut owner, 2, &other).await;
    assert_eq!(
        await_checked_summaries(&rig.h, &cap, 2).await,
        vec!["ssh_dial".to_owned(), "ssh_dial re-check".to_owned()],
        "the dial's check, then the relay's passing re-check"
    );

    relay_round_trip(&mut relay, &mut far, b"after", b"revoke").await;
    drop(far);
    let closed = expect_closed(&mut relay).await;
    assert_eq!(closed.reason, "eof");
    expect_connection_end(&mut relay).await;
    assert!(denied_reasons(&rig.h, &cap).await.is_empty());
    rig.h.shutdown().await;
}

/// The expiry arm: a relay whose `SshDial` expires mid-session is cut with
/// `closed{capability_expired}` once the wall clock passes the expiry the
/// dial's own pass read; the engine's re-check wrote the `expired` denial.
///
/// The capability lives [`EXPIRY_WINDOW`]: the mint, the dial, the switch and
/// one round trip must all land inside it, and a daemon test has overrun a
/// 3 s deadline under the gate's shared load (owed/release-readiness/t13/112),
/// so 6 s keeps that work inside the window with room to spare. The close then
/// lands at the expiry, or at most one 1 s poll slice after it when a re-check
/// at the edge still passes, so its wait is bounded by the window, that slice
/// and [`PATIENCE`], not by `PATIENCE` alone.
#[tokio::test]
async fn a_live_ssh_relay_is_cut_when_its_dial_capability_expires() {
    use time::format_description::well_known::Rfc3339;
    const EXPIRY_WINDOW: Duration = Duration::from_secs(6);
    const EXPIRY_SLICE: Duration = Duration::from_secs(1);
    let rig = start_rig(true, true).await;
    let mut relay = rig.h.connect().await;
    open_session(&mut relay).await;
    let expires_at = (time::OffsetDateTime::now_utc() + EXPIRY_WINDOW)
        .format(&Rfc3339)
        .unwrap();
    relay
        .send(&issue_capability_frame(
            2,
            &dial_grant(&[SEAT]),
            "session",
            &expires_at,
            "ssh-test",
        ))
        .await
        .unwrap();
    let cap = match recv_frame(&mut relay).await.body {
        Some(proto::server_frame::Body::IssueCapability(r)) => r.capability_id,
        other => panic!("expected IssueCapability, got {other:?}"),
    };
    dial_and_switch(&mut relay, 3, SEAT, &cap).await;
    let mut far = rig.dialer.take_far_end();
    relay_round_trip(&mut relay, &mut far, b"hi", b"there").await;

    let frame = tokio::time::timeout(
        EXPIRY_WINDOW + EXPIRY_SLICE + PATIENCE,
        relay.recv::<proto::SshServerFrame>(),
    )
    .await
    .expect("no closed frame within the expiry window, one poll slice and the patience")
    .unwrap()
    .expect("connection closed before the closed frame");
    let closed = match frame.body {
        Some(proto::ssh_server_frame::Body::Closed(c)) => c,
        other => panic!("expected Closed, got {other:?}"),
    };
    assert_eq!(closed.reason, "capability_expired");
    expect_connection_end(&mut relay).await;
    expect_far_eof(&mut far).await;
    assert_eq!(
        denied_reasons(&rig.h, &cap).await,
        vec!["expired".to_owned()]
    );
    rig.h.shutdown().await;
}

/// Attenuate `parent` into a child `SshDial` with the same targets, bound to
/// `conn`'s session, and return the child's id.
async fn attenuate(conn: &mut Connection, req_id: u64, parent: &str) -> String {
    conn.send(&proto::ClientFrame {
        request_id: req_id,
        body: Some(proto::client_frame::Body::AttenuateCapability(
            proto::AttenuateCapabilityRequest {
                parent_id: parent.into(),
                child_grant_payload: proxenos_capabilities::encode_grant(&dial_grant(&[SEAT])),
                binding: "session".into(),
                expires_at: String::new(),
                label: "ssh-test.child".into(),
            },
        )),
    })
    .await
    .unwrap();
    match recv_frame(conn).await.body {
        Some(proto::server_frame::Body::AttenuateCapability(r)) => r.capability_id,
        other => panic!("expected AttenuateCapability, got {other:?}"),
    }
}

/// The cascade reaches the dial's capability: revoking the PARENT of the
/// `SshDial` a live relay was dialed with, from another session, cuts the
/// relay with `closed{capability_revoked}`; the re-check of the child wrote
/// the `revoked` denial.
#[tokio::test]
async fn revoking_the_parent_of_the_dial_capability_cuts_a_live_ssh_relay() {
    let rig = start_rig(true, true).await;
    let mut relay = rig.h.connect().await;
    open_session(&mut relay).await;
    let parent = mint(&mut relay, 2, &dial_grant(&[SEAT])).await;
    let child = attenuate(&mut relay, 3, &parent).await;
    dial_and_switch(&mut relay, 4, SEAT, &child).await;
    let mut far = rig.dialer.take_far_end();
    relay_round_trip(&mut relay, &mut far, b"up", b"down").await;

    let mut owner = rig.h.connect().await;
    open_session(&mut owner).await;
    revoke(&mut owner, 2, &parent).await;

    let closed = expect_closed(&mut relay).await;
    assert_eq!(closed.reason, "capability_revoked");
    expect_connection_end(&mut relay).await;
    expect_far_eof(&mut far).await;
    assert_eq!(
        denied_reasons(&rig.h, &child).await,
        vec!["revoked".to_owned()]
    );
    rig.h.shutdown().await;
}

/// A session close that is not the relay's own: the parent is bound to
/// ANOTHER session, the relay dials with a child bound to its own, and that
/// other session's close revokes its root and the cascade reaches the child,
/// so the live relay is cut with `closed{capability_revoked}`.
#[tokio::test]
async fn closing_the_session_that_holds_the_parent_cuts_a_live_ssh_relay() {
    let rig = start_rig(true, true).await;
    let mut owner = rig.h.connect().await;
    open_session(&mut owner).await;
    let parent = mint(&mut owner, 2, &dial_grant(&[SEAT])).await;

    let mut relay = rig.h.connect().await;
    open_session(&mut relay).await;
    let child = attenuate(&mut relay, 2, &parent).await;
    dial_and_switch(&mut relay, 3, SEAT, &child).await;
    let mut far = rig.dialer.take_far_end();
    relay_round_trip(&mut relay, &mut far, b"up", b"down").await;

    drop(owner);

    let closed = expect_closed(&mut relay).await;
    assert_eq!(closed.reason, "capability_revoked");
    expect_connection_end(&mut relay).await;
    expect_far_eof(&mut far).await;
    assert_eq!(
        denied_reasons(&rig.h, &child).await,
        vec!["revoked".to_owned()]
    );
    rig.h.shutdown().await;
}
