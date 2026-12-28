// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! The egress proxy's `.mesh` branch over the kernel's adapter (gortyn/5.3
//! P5-2c): a real `EgressProxy` whose dial seam is `EgressMeshAdapter` over
//! the SAME `FakeSshDialer` and `SshPinStore` the host's tag-102 door uses in
//! this harness — one rig, both doors (the kickoff's Q10).
//!
//! The proxy's own rungs (6a's capability, 6b's unset seam, 6e's cap) are
//! pinned in `proxenos-sandbox` over a scripted seam; this file pins what the
//! ADAPTER decides: the self-target and pin rungs before any mesh contact,
//! and step 8's verify-only check after the dial.

#![cfg(unix)]

use crate::handshake::{
    GRANT_LOCAL_SEAT, Harness, enrol_harness_seat, grant_now, issue_capability_frame, open_session,
    recv_frame,
};
use crate::ssh::{
    DOWN, FakeSshDialer, HOSTILE, HOSTILE_REASON, KEY_A, KEY_B, MALFORMED_KEYS, REFUSING, SEAT,
};
use prost::Message as _;
use proxenos_audit::{AuditEntry, AuditQuery};
use proxenos_capabilities::{
    AllowedDestination, CapabilityGrant, DnsHostPattern, NetworkPolicy, Protocol,
};
use proxenos_ipc::Connection;
use proxenos_kernel::ssh::{SshDialActor, SshDialer, SshPinStore};
use proxenos_kernel::ssh_egress::EgressMeshAdapter;
use proxenos_proto::audit as audit_proto;
use proxenos_proto::ipc as proto;
use proxenos_sandbox::egress::{EgressProxy, MeshDialSlot};
use proxenos_sandbox::{EgressCapabilities, SandboxStore};
use proxenos_types::{CapabilityId, SandboxId, SessionId, UserId};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;
use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
use tokio::net::UnixStream;
use uuid::Uuid;

const PATIENCE: Duration = Duration::from_secs(5);

/// How a branch rig is built.
#[derive(Clone, Copy)]
pub(crate) struct Shape {
    /// The fake dialer installed: into the kernel (the host door's seam) AND,
    /// through the adapter, into the proxy's slot — one dialer, both doors.
    pub(crate) mesh: bool,
    /// A grant plane on the kernel (and so the adapter)…
    pub(crate) plane: bool,
    /// …whose snapshot names this seat [`GRANT_LOCAL_SEAT`].
    pub(crate) enrolled: bool,
}

impl Default for Shape {
    fn default() -> Self {
        Self {
            mesh: true,
            plane: false,
            enrolled: false,
        }
    }
}

/// The kernel harness, the shared fake and pin store, and one armed sandbox
/// behind a real egress proxy on a UDS (attributed to this process's pid).
pub(crate) struct BranchRig {
    pub(crate) h: Harness,
    pub(crate) dialer: Arc<FakeSshDialer>,
    pub(crate) pins: Arc<SshPinStore>,
    _pins_dir: tempfile::TempDir,
    _sock_dir: tempfile::TempDir,
    socket: PathBuf,
    /// The session the sandbox's capabilities are bound to; dropping it
    /// would close the session and revoke them.
    _owner_conn: Connection,
    pub(crate) sandbox: SandboxId,
    pub(crate) user: UserId,
    pub(crate) session: SessionId,
    pub(crate) ssh_dial: Option<CapabilityId>,
    _accept: tokio::task::JoinHandle<()>,
}

/// A policy with one well-formed `[Ssh]` row per seat.
pub(crate) fn seats_policy(seats: &[&str]) -> NetworkPolicy {
    NetworkPolicy::new(
        seats
            .iter()
            .map(|seat| seat_row(&format!("{seat}.mesh"), &[], &[Protocol::Ssh]))
            .collect(),
        false,
        false,
        None,
    )
    .unwrap()
}

pub(crate) fn seat_row(host: &str, ports: &[u16], protocols: &[Protocol]) -> AllowedDestination {
    AllowedDestination::new(
        DnsHostPattern::parse(host).unwrap(),
        ports.to_vec(),
        protocols.to_vec(),
    )
    .unwrap()
}

/// Mint `grant` on `conn`'s session over the wire. The shape rule runs at
/// this door, so a malformed `.mesh` policy (row 5's legacy cases) is minted
/// by [`mint_direct`] instead.
async fn mint(conn: &mut Connection, req_id: u64, grant: &CapabilityGrant) -> CapabilityId {
    conn.send(&issue_capability_frame(
        req_id,
        grant,
        "session",
        "",
        "mesh-branch-test",
    ))
    .await
    .unwrap();
    match recv_frame(conn).await.body {
        Some(proto::server_frame::Body::IssueCapability(r)) => {
            CapabilityId(Uuid::parse_str(&r.capability_id).unwrap())
        }
        other => panic!("expected IssueCapability, got {other:?}"),
    }
}

/// Mint through the engine, bypassing the writer door's shape rule — how a
/// legacy row predating it would sit in the store.
async fn mint_direct(
    h: &Harness,
    grant: CapabilityGrant,
    user: UserId,
    session: SessionId,
) -> CapabilityId {
    h.kernel
        .capabilities
        .issue(
            grant,
            proxenos_capabilities::CapabilityBinding::Session(session),
            user,
            session,
            None,
            "mesh-branch-test.legacy".into(),
        )
        .await
        .unwrap()
        .id
}

/// Build a rig whose sandbox registers `policy` and, when `dial_seats` is
/// `Some`, the `SshDial` over them (minted as `recipe_launch` mints it).
pub(crate) async fn branch_rig(
    shape: Shape,
    policy: NetworkPolicy,
    dial_seats: Option<&[&str]>,
) -> BranchRig {
    let h = if shape.plane || shape.enrolled {
        Harness::start_with_grant_plane().await
    } else {
        Harness::start().await
    };
    if shape.enrolled {
        let root = proxenos_mesh_cert::MeshRoot::generate();
        enrol_harness_seat(&h, &root, grant_now());
    }
    let dialer = FakeSshDialer::new();
    let pins_dir = tempfile::tempdir().unwrap();
    let pins = Arc::new(SshPinStore::new(pins_dir.path()));
    assert!(h.kernel.ssh_pins.set(pins.clone()).is_ok(), "fresh kernel");
    let slot = MeshDialSlot::default();
    if shape.mesh {
        let seam: Arc<dyn SshDialer> = dialer.clone();
        assert!(
            h.kernel.ssh_dialer.set(seam.clone()).is_ok(),
            "fresh kernel"
        );
        assert!(
            slot.set(Arc::new(EgressMeshAdapter::new(
                &seam,
                pins.clone(),
                h.kernel.grants.clone(),
            )))
            .is_ok(),
            "fresh slot"
        );
    }

    let mut owner_conn = h.connect().await;
    let open = open_session(&mut owner_conn).await;
    let user = UserId(Uuid::parse_str(&open.user_id).unwrap());
    let session = SessionId(Uuid::parse_str(&open.session_id).unwrap());
    let np = match policy.check_mesh_shape() {
        Ok(_) => {
            mint(
                &mut owner_conn,
                2,
                &CapabilityGrant::NetworkPolicy(policy.clone()),
            )
            .await
        }
        Err(_) => {
            mint_direct(
                &h,
                CapabilityGrant::NetworkPolicy(policy.clone()),
                user,
                session,
            )
            .await
        }
    };
    let ssh_dial = match dial_seats {
        None => None,
        Some(seats) => Some(
            mint(
                &mut owner_conn,
                3,
                &CapabilityGrant::SshDial {
                    target_device_uuids: seats.iter().map(|s| s.to_string()).collect(),
                },
            )
            .await,
        ),
    };

    let store = h.store.as_ref().expect("live store");
    let sandbox = SandboxId(Uuid::new_v4());
    let now = time::OffsetDateTime::now_utc()
        .format(&time::format_description::well_known::Rfc3339)
        .unwrap();
    sqlx::query(
        "INSERT INTO sandboxes (id, kind, name, owner_user, created_by_session, \
            authorizing_capability, spec_payload, limits_payload, effective_cpu_millicores, \
            created_at, label) \
         VALUES (?, 'native_linux', 'mesh-branch', ?, ?, ?, ?, ?, 1000, ?, 'mesh-branch')",
    )
    .bind(sandbox.0.to_string())
    .bind(user.0.to_string())
    .bind(session.0.to_string())
    .bind(np.0.to_string())
    .bind(Vec::<u8>::new())
    .bind(Vec::<u8>::new())
    .bind(&now)
    .execute(store.pool())
    .await
    .unwrap();

    let proxy = Arc::new(
        EgressProxy::new(
            h.kernel.capabilities.clone(),
            h.kernel.audit.clone(),
            Arc::new(SandboxStore::new(store.pool().clone())),
        )
        .with_mesh_dial(
            slot,
            tokio_util::sync::CancellationToken::new(),
            tokio_util::task::TaskTracker::new(),
        ),
    );
    proxy
        .register_sandbox_policy(
            sandbox,
            policy,
            EgressCapabilities {
                network_policy: Some(np),
                ssh_dial,
            },
            user,
            session,
            None,
            proxenos_sandbox::egress::EgressNotice::slot().0,
        )
        .await;
    let sock_dir = tempfile::tempdir().unwrap();
    let socket = sock_dir.path().join("egress.sock");
    // The sandbox's own egress listener, as a VM backend runs one.
    let listener = tokio::net::UnixListener::bind(&socket).unwrap();
    let accept = tokio::spawn(async move {
        while let Ok((stream, _)) = listener.accept().await {
            proxy.accept_for_tests(sandbox, stream);
        }
    });
    BranchRig {
        h,
        dialer,
        pins,
        _pins_dir: pins_dir,
        _sock_dir: sock_dir,
        socket,
        _owner_conn: owner_conn,
        sandbox,
        user,
        session,
        ssh_dial,
        _accept: accept,
    }
}

/// A rig declaring `seats`, with the `SshDial` for exactly those seats.
pub(crate) async fn declared(shape: Shape, seats: &[&str]) -> BranchRig {
    branch_rig(shape, seats_policy(seats), Some(seats)).await
}

impl BranchRig {
    /// One CONNECT to `host:port`: the client half and the status line.
    pub(crate) async fn connect(&self, host: &str, port: u16) -> (UnixStream, String) {
        let mut client = UnixStream::connect(&self.socket).await.unwrap();
        client
            .write_all(
                format!("CONNECT {host}:{port} HTTP/1.1\r\nHost: {host}:{port}\r\n\r\n").as_bytes(),
            )
            .await
            .unwrap();
        let mut head = Vec::new();
        let mut byte = [0u8; 1];
        tokio::time::timeout(PATIENCE, async {
            loop {
                if client.read(&mut byte).await.unwrap() == 0 {
                    break;
                }
                head.push(byte[0]);
                if head.ends_with(b"\r\n\r\n") {
                    break;
                }
            }
        })
        .await
        .expect("the proxy answers the CONNECT");
        let status = String::from_utf8_lossy(&head)
            .lines()
            .next()
            .unwrap_or("")
            .to_string();
        (client, status)
    }

    pub(crate) async fn connect_seat(&self, seat: &str) -> (UnixStream, String) {
        self.connect(&format!("{seat}.mesh"), 22).await
    }

    /// Every row of `kind` naming this rig's sandbox, in chain order.
    pub(crate) async fn rows(&self, kind: &str) -> Vec<AuditEntry> {
        let mut rows: Vec<_> = self
            .h
            .kernel
            .audit
            .query(AuditQuery {
                event_kind: Some(kind.into()),
                ..Default::default()
            })
            .await
            .unwrap()
            .into_iter()
            .filter(|e| e.actor_sandbox == Some(self.sandbox))
            .collect();
        rows.sort_by_key(|e| e.sequence);
        rows
    }

    /// Wait until this sandbox has `n` rows of `kind` (the proxy writes on
    /// its connection's task), then return them.
    pub(crate) async fn await_rows(&self, kind: &str, n: usize) -> Vec<AuditEntry> {
        tokio::time::timeout(PATIENCE, async {
            loop {
                let rows = self.rows(kind).await;
                if rows.len() >= n {
                    return rows;
                }
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
        })
        .await
        .unwrap_or_else(|_| panic!("{n} `{kind}` row(s) for the sandbox"))
    }

    pub(crate) async fn denial_reasons(&self) -> Vec<String> {
        self.rows("network.connection_denied")
            .await
            .iter()
            .map(|e| {
                audit_proto::NetworkConnectionDeniedPayload::decode(e.payload.as_slice())
                    .unwrap()
                    .denial_reason
            })
            .collect()
    }

    pub(crate) async fn closes(
        &self,
        n: usize,
    ) -> Vec<audit_proto::NetworkConnectionClosedPayload> {
        self.await_rows("network.connection_closed", n)
            .await
            .iter()
            .map(|e| {
                audit_proto::NetworkConnectionClosedPayload::decode(e.payload.as_slice()).unwrap()
            })
            .collect()
    }

    /// The pin file's bytes (`None` when absent) — a branch never writes.
    pub(crate) fn pin_file(&self) -> Option<Vec<u8>> {
        std::fs::read(self.pins.path()).ok()
    }

    /// Pin `seat` to `keys` the way the host door's first contact would.
    pub(crate) fn pin(&self, seat: &str, keys: &[&str]) {
        let keys: Vec<String> = keys.iter().map(|k| k.to_string()).collect();
        self.pins.pin_or_verify(seat, &keys).unwrap();
    }

    pub(crate) async fn shutdown(self) {
        drop(self._owner_conn);
        self.h.shutdown().await;
    }
}

/// A local refusal: a 403 with EXACTLY `reason`, before step 7 (no
/// `allowed` row), and the dialer never called.
pub(crate) async fn assert_refused_locally(
    rig: &BranchRig,
    case: &str,
    status: &str,
    reason: &str,
) {
    assert!(status.contains("403"), "{case}: {status}");
    rig.await_rows("network.connection_denied", 1).await;
    assert_eq!(
        rig.denial_reasons().await.last().map(String::as_str),
        Some(reason),
        "{case}"
    );
    assert!(
        rig.rows("network.connection_allowed").await.is_empty(),
        "{case}: refused before step 7"
    );
    assert!(
        rig.dialer.calls().is_empty(),
        "{case}: no mesh contact — the fake counted a dial"
    );
}

/// A step-8 refusal: `502` after the `allowed` row, an unclean zero-byte
/// close, no `denied` row.
async fn assert_refused_after_dial(rig: &BranchRig, case: &str, status: &str, want: &str) {
    assert_eq!(status, want, "{case}");
    assert_eq!(
        rig.rows("network.connection_allowed").await.len(),
        1,
        "{case}"
    );
    let closed = rig.closes(1).await;
    assert!(!closed[0].clean_close, "{case}");
    assert_eq!(
        (closed[0].bytes_uploaded, closed[0].bytes_downloaded),
        (0, 0),
        "{case}"
    );
    assert!(
        rig.denial_reasons().await.is_empty(),
        "{case}: never a retroactive denial"
    );
    assert_eq!(rig.dialer.calls().len(), 1, "{case}: dialed once");
}

// =============================================================================
// The adapter's local rungs (6c, 6d): no mesh contact
// =============================================================================

/// Row 6d: a declared seat the host never pinned is refused
/// `mesh_seat_unpinned` before any dial, and the branch writes no pin — the
/// store stays absent.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn an_unpinned_seat_is_refused_before_any_dial_and_never_pinned() {
    let rig = declared(Shape::default(), &[SEAT]).await;
    let (_client, status) = rig.connect_seat(SEAT).await;
    assert_refused_locally(&rig, "unpinned", &status, "mesh_seat_unpinned").await;
    assert_eq!(rig.pin_file(), None, "the branch never creates a pin");
    rig.shutdown().await;
}

/// Row 6d's fault arm: an unreadable or malformed store answers `internal`,
/// never `mesh_seat_unpinned`, still before any dial.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_pin_store_fault_is_internal_before_any_dial() {
    let rig = declared(Shape::default(), &[SEAT]).await;
    std::fs::create_dir_all(rig.pins.path().parent().unwrap()).unwrap();
    std::fs::write(rig.pins.path(), b"this is not a known_hosts line\n").unwrap();
    let (_client, status) = rig.connect_seat(SEAT).await;
    assert_refused_locally(&rig, "a malformed store", &status, "internal").await;
    rig.shutdown().await;
}

/// Row 6c: the seat's own device is refused `mesh_self_target` before the
/// pin read and any dial (it is pinned here, so only the self rung can
/// refuse it).
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_seats_own_device_is_refused_before_any_dial() {
    let rig = declared(
        Shape {
            enrolled: true,
            ..Shape::default()
        },
        &[GRANT_LOCAL_SEAT],
    )
    .await;
    rig.pin(GRANT_LOCAL_SEAT, &[KEY_A]);
    let (_client, status) = rig.connect_seat(GRANT_LOCAL_SEAT).await;
    assert_refused_locally(&rig, "self", &status, "mesh_self_target").await;
    rig.shutdown().await;
}

/// The Codex review's F6: with no resolved own-seat uuid, the self rung is
/// SKIPPED, not refused — an otherwise admitted, pinned target reaches the
/// dialer and splices. Both un-named shapes: no grant plane at all, and a
/// plane whose snapshot does not bind this endpoint.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn no_own_seat_uuid_skips_the_self_rung() {
    for (case, plane) in [("no grant plane", false), ("an unenrolled plane", true)] {
        let rig = declared(
            Shape {
                plane,
                ..Shape::default()
            },
            &[SEAT],
        )
        .await;
        assert_eq!(rig.h.kernel.grants.is_some(), plane, "{case}");
        assert_eq!(
            rig.h
                .kernel
                .grants
                .as_ref()
                .and_then(|g| g.seat_device_uuid()),
            None,
            "{case}: the seat cannot name itself"
        );
        rig.pin(SEAT, &[KEY_A]);
        let (_client, status) = rig.connect_seat(SEAT).await;
        assert!(status.contains("200"), "{case}: {status}");
        assert_eq!(rig.dialer.calls().len(), 1, "{case}: dialed");
        rig.shutdown().await;
    }
}

// =============================================================================
// Step 8: the dial, then verify-only
// =============================================================================

/// A declared, pinned seat dials through the shared fake with the branch's
/// principal — the sandbox's owner, its registered session, and the sandbox
/// (P5-4) — and splices both ways.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_pinned_seat_dials_with_the_sandboxs_principal_and_splices() {
    let rig = declared(Shape::default(), &[SEAT]).await;
    rig.pin(SEAT, &[KEY_A]);
    let pins_before = rig.pin_file();
    let (mut client, status) = rig.connect_seat(SEAT).await;
    assert!(status.contains("200"), "{status}");
    assert_eq!(
        rig.dialer.calls(),
        [(
            SEAT.to_owned(),
            "ssh".to_owned(),
            SshDialActor {
                user: Some(rig.user),
                session: Some(rig.session),
                sandbox: Some(rig.sandbox),
            }
        )]
    );
    let mut far = rig.dialer.take_far_end();
    client.write_all(b"guest").await.unwrap();
    let mut up = [0u8; 5];
    far.read_exact(&mut up).await.unwrap();
    assert_eq!(&up, b"guest");
    far.write_all(b"seat").await.unwrap();
    let mut down = [0u8; 4];
    client.read_exact(&mut down).await.unwrap();
    assert_eq!(&down, b"seat");
    assert_eq!(rig.pin_file(), pins_before, "verify never writes");
    rig.shutdown().await;
}

/// Step 8's refusals, each AFTER the dial (the host keys arrive with the
/// admission): a mismatch, a pin removed or corrupted between the pre-check
/// and the verify, and invalid served material. Each answers after `allowed`
/// with an unclean zero-byte close — `403 … mesh_host_key_unverified` for a
/// mismatch or a removed pin, `502 … mesh_dial_failed` for a verify that could
/// not run (`future/0214`, the operator's Q3 ruling, 2026-11-04) — the admitted stream is DROPPED before any splice
/// (the fake's far end reads EOF), and no pin is ever written — the removed
/// pin stays removed and the corrupted file stays as it was.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn step_8_refuses_after_the_dial_and_never_writes_a_pin() {
    // A mismatch: the seat serves KEY_A, the host pinned KEY_B.
    {
        let rig = declared(Shape::default(), &[SEAT]).await;
        rig.pin(SEAT, &[KEY_B]);
        let before = rig.pin_file();
        let (_client, status) = rig.connect_seat(SEAT).await;
        assert_refused_after_dial(
            &rig,
            "a mismatch",
            &status,
            "HTTP/1.1 403 Forbidden (proxenos: mesh_host_key_unverified)",
        )
        .await;
        assert_dropped(&rig).await;
        assert_eq!(rig.pin_file(), before, "a mismatch writes nothing");
        rig.shutdown().await;
    }
    // The pin removed after the pre-check: verify reads the store afresh and
    // finds nothing — never re-pinned.
    {
        let rig = declared(Shape::default(), &[SEAT]).await;
        rig.pin(SEAT, &[KEY_A]);
        let path = rig.pins.path().to_owned();
        rig.dialer
            .during_next_dial(move || std::fs::remove_file(&path).unwrap());
        let (_client, status) = rig.connect_seat(SEAT).await;
        assert_refused_after_dial(
            &rig,
            "a pin removed mid-dial",
            &status,
            "HTTP/1.1 403 Forbidden (proxenos: mesh_host_key_unverified)",
        )
        .await;
        assert_dropped(&rig).await;
        assert_eq!(rig.pin_file(), None, "the removed pin stays removed");
        rig.shutdown().await;
    }
    // The store corrupted after the pre-check: a verification fault.
    {
        let rig = declared(Shape::default(), &[SEAT]).await;
        rig.pin(SEAT, &[KEY_A]);
        let path = rig.pins.path().to_owned();
        rig.dialer
            .during_next_dial(move || std::fs::write(&path, b"garbage\n").unwrap());
        let (_client, status) = rig.connect_seat(SEAT).await;
        assert_refused_after_dial(
            &rig,
            "a store corrupted mid-dial",
            &status,
            "HTTP/1.1 502 Bad Gateway (proxenos: mesh_dial_failed)",
        )
        .await;
        assert_dropped(&rig).await;
        assert_eq!(rig.pin_file().as_deref(), Some(&b"garbage\n"[..]));
        rig.shutdown().await;
    }
    // Invalid served material (a peer-authored comment on the key line).
    {
        let rig = declared(Shape::default(), &[MALFORMED_KEYS]).await;
        rig.pin(MALFORMED_KEYS, &[KEY_A]);
        let before = rig.pin_file();
        let (_client, status) = rig.connect_seat(MALFORMED_KEYS).await;
        assert_refused_after_dial(
            &rig,
            "invalid served keys",
            &status,
            "HTTP/1.1 502 Bad Gateway (proxenos: mesh_dial_failed)",
        )
        .await;
        assert_dropped(&rig).await;
        assert_eq!(rig.pin_file(), before);
        rig.shutdown().await;
    }
}

/// Step 8's host-key refusals name the remedy that works from a sandbox: the
/// branch never pins and the guest's `known_hosts` was fixed at create, so
/// the operator re-pins FROM THE HOST and then relaunches — never the host
/// door's "dial again to re-pin" (the gortyn/5.3 security review's U12). The text is
/// the proxy's WARN; the adapter is called directly, over the rig's fake and
/// pin store, to read it.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_branchs_host_key_refusals_name_the_host_redial_and_the_relaunch() {
    use proxenos_sandbox::egress::{
        MeshDialActor, MeshDialFailure, MeshDialSeam as _, MeshStreamSlot,
    };

    async fn host_key_refusal(rig: &BranchRig) -> String {
        let dialer: Arc<dyn SshDialer> = rig.dialer.clone();
        let adapter = EgressMeshAdapter::new(&dialer, rig.pins.clone(), None);
        let place = || {
            Arc::new(tokio::sync::Semaphore::new(1))
                .try_acquire_owned()
                .unwrap()
        };
        let slot = MeshStreamSlot::new(place(), place());
        let actor = MeshDialActor {
            user: rig.user,
            session: rig.session,
            sandbox: rig.sandbox,
        };
        match adapter.dial(SEAT, actor, slot).await {
            Err(MeshDialFailure::HostKey(message)) => message,
            Err(other) => panic!("expected a host-key refusal, got {other:?}"),
            Ok(_) => panic!("expected a host-key refusal, got a stream"),
        }
    }

    // A mismatch: the seat serves KEY_A, the host pinned KEY_B.
    let rig = declared(Shape::default(), &[SEAT]).await;
    rig.pin(SEAT, &[KEY_B]);
    let message = host_key_refusal(&rig).await;
    assert!(
        message.starts_with(&format!("host key pin mismatch for {SEAT}.mesh:")),
        "the stable prefix: {message}"
    );
    assert!(
        message.contains(&format!("ssh-keygen -R {SEAT}.mesh")),
        "{message}"
    );
    assert!(
        message.contains(&format!("from the host (ssh {SEAT}.mesh)")),
        "{message}"
    );
    assert!(message.contains("then relaunch the sandbox"), "{message}");
    assert!(
        !message.contains("dial again"),
        "the host door's remedy: {message}"
    );
    rig.shutdown().await;

    // The pin removed after the pre-check.
    let rig = declared(Shape::default(), &[SEAT]).await;
    rig.pin(SEAT, &[KEY_A]);
    let path = rig.pins.path().to_owned();
    rig.dialer
        .during_next_dial(move || std::fs::remove_file(&path).unwrap());
    let message = host_key_refusal(&rig).await;
    assert!(message.contains("no host-key pin any more"), "{message}");
    assert!(message.contains("then relaunch the sandbox"), "{message}");
    rig.shutdown().await;
}

/// The admitted stream was dropped pre-splice: the fake's far end reads EOF.
async fn assert_dropped(rig: &BranchRig) {
    let mut far = rig.dialer.take_far_end();
    let n = tokio::time::timeout(PATIENCE, far.read(&mut [0u8; 8]))
        .await
        .expect("the dropped stream's far end sees EOF")
        .unwrap();
    assert_eq!(n, 0, "no byte crossed");
}

/// A dial error — here, an unreachable seat — is step 8's `502` too.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_dial_error_is_a_502_after_allowed() {
    let rig = declared(Shape::default(), &[DOWN]).await;
    rig.pin(DOWN, &[KEY_A]);
    let (_client, status) = rig.connect_seat(DOWN).await;
    assert_refused_after_dial(
        &rig,
        "unreachable",
        &status,
        "HTTP/1.1 502 Bad Gateway (proxenos: mesh_dial_failed)",
    )
    .await;
    rig.shutdown().await;
}

/// A target seat's refusal is step 8's FINAL class: `403 … mesh_target_refused`
/// after `allowed`, through the real adapter (`SshDialError::Refused` →
/// `MeshDialFailure::Refused`; `future/0214`, the operator's Q3 ruling,
/// 2026-11-04). The target's reason — a registered string, or hostile bytes
/// a lying target sent — never reaches the sandbox's status line.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_target_refusal_is_a_403_after_allowed_naming_no_reason() {
    for (seat, reason) in [(REFUSING, "no_matching_grant"), (HOSTILE, HOSTILE_REASON)] {
        let rig = declared(Shape::default(), &[seat]).await;
        rig.pin(seat, &[KEY_A]);
        let (_client, status) = rig.connect_seat(seat).await;
        assert_refused_after_dial(
            &rig,
            seat,
            &status,
            "HTTP/1.1 403 Forbidden (proxenos: mesh_target_refused)",
        )
        .await;
        assert!(!status.contains(reason), "{seat}: {status}");
        rig.shutdown().await;
    }
}

// =============================================================================
// Row 5, re-run through the dialer (the Codex review's Q4)
// =============================================================================

/// gortyn/5.1's row-5 cases, now with a pinned seat and a live seam: each is
/// still EXACTLY `destination_not_in_policy`, and the fake dialer counts
/// zero opens — row 5 refuses before any rung that could reach it.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn row_five_never_reaches_the_dialer() {
    let seat = format!("{SEAT}.mesh");
    let cases: Vec<(&str, Vec<AllowedDestination>, u16)> = vec![
        (
            "[Https] on 22",
            vec![seat_row(&seat, &[22], &[Protocol::Https])],
            22,
        ),
        (
            "[Ssh] on 2222",
            vec![seat_row(&seat, &[2222], &[Protocol::Ssh])],
            2222,
        ),
        (
            "a *.mesh glob",
            vec![seat_row("*.mesh", &[], &[Protocol::Ssh])],
            22,
        ),
        (
            "a valid seat beside a malformed row",
            vec![
                seat_row(&seat, &[], &[Protocol::Ssh]),
                seat_row("odin-dev.mesh", &[], &[Protocol::Ssh]),
            ],
            22,
        ),
    ];
    for (case, dests, port) in cases {
        let policy = NetworkPolicy::new(dests, false, false, None).unwrap();
        let rig = branch_rig(Shape::default(), policy, Some(&[SEAT])).await;
        rig.pin(SEAT, &[KEY_A]);
        let (_client, status) = rig.connect(&seat, port).await;
        assert_refused_locally(&rig, case, &status, "destination_not_in_policy").await;
        rig.shutdown().await;
    }
}

// =============================================================================
// P5-8: close semantics, end to end through the fake dialer
// =============================================================================

/// A REMOTE close ends the guest's tunnel: the seat's side closing (its
/// stream's EOF) reaches the guest as EOF after every byte it sent.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_remote_close_ends_the_guest_tunnel() {
    let rig = declared(Shape::default(), &[SEAT]).await;
    rig.pin(SEAT, &[KEY_A]);
    let (mut client, status) = rig.connect_seat(SEAT).await;
    assert!(status.contains("200"), "{status}");
    let mut far = rig.dialer.take_far_end();
    far.write_all(b"bye").await.unwrap();
    drop(far);
    let mut got = Vec::new();
    tokio::time::timeout(PATIENCE, client.read_to_end(&mut got))
        .await
        .expect("the guest's tunnel ends")
        .unwrap();
    assert_eq!(got, b"bye", "every byte, then EOF");
    drop(client);
    let closed = rig.closes(1).await;
    assert!(closed[0].clean_close);
    assert_eq!(
        (closed[0].bytes_uploaded, closed[0].bytes_downloaded),
        (0, 3)
    );
    rig.shutdown().await;
}

/// A GUEST close ends the mesh stream, and a half-close crosses without
/// ending the other direction: the guest shuts its write half, the seat's
/// side reads EOF, then still delivers its reply, then closes.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_guest_close_ends_the_mesh_stream_and_half_closes_cross() {
    let rig = declared(Shape::default(), &[SEAT]).await;
    rig.pin(SEAT, &[KEY_A]);
    let (mut client, status) = rig.connect_seat(SEAT).await;
    assert!(status.contains("200"), "{status}");
    let mut far = rig.dialer.take_far_end();
    client.write_all(b"last").await.unwrap();
    client.shutdown().await.unwrap();
    let mut up = Vec::new();
    tokio::time::timeout(PATIENCE, far.read_to_end(&mut up))
        .await
        .expect("the mesh stream sees the guest's EOF")
        .unwrap();
    assert_eq!(up, b"last");
    far.write_all(b"reply").await.unwrap();
    drop(far);
    let mut down = Vec::new();
    tokio::time::timeout(PATIENCE, client.read_to_end(&mut down))
        .await
        .expect("the other direction outlives the half-close")
        .unwrap();
    assert_eq!(down, b"reply");
    let closed = rig.closes(1).await;
    assert!(closed[0].clean_close);
    assert_eq!(
        (closed[0].bytes_uploaded, closed[0].bytes_downloaded),
        (4, 5)
    );
    rig.shutdown().await;
}

/// The byte-count caveat, asserted rather than hidden (PRD §Audit): when the
/// splice ends in an I/O error, the proxy's `network.connection_closed`
/// reports ZERO bytes and an unclean close even though bytes crossed — the
/// copy primitive cannot recover its counts — while the dialer's own
/// `ssh.stream_closed` row (the daemon's guard, which counts as bytes pass;
/// `a_dialed_stream_close_report_lands_the_flow_audit_row_with_local_actors`)
/// keeps the real ones. The two correlate by sandbox and time, not by counts.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn an_errored_splice_zeroes_the_proxys_counts() {
    let rig = declared(Shape::default(), &[SEAT]).await;
    rig.pin(SEAT, &[KEY_A]);
    let (mut client, status) = rig.connect_seat(SEAT).await;
    assert!(status.contains("200"), "{status}");
    let mut far = rig.dialer.take_far_end();
    client.write_all(b"hello").await.unwrap();
    let mut up = [0u8; 5];
    far.read_exact(&mut up).await.unwrap();
    far.write_all(b"hi").await.unwrap();
    let mut down = [0u8; 2];
    client.read_exact(&mut down).await.unwrap();
    // The seat's side vanishes; the guest reads EOF, then writes into the
    // dead stream: the splice's upload write fails.
    drop(far);
    let mut rest = Vec::new();
    client.read_to_end(&mut rest).await.unwrap();
    let _ = client.write_all(b"more").await;
    drop(client);
    let closed = rig.closes(1).await;
    assert!(!closed[0].clean_close, "the splice ended in an error");
    assert_eq!(
        (closed[0].bytes_uploaded, closed[0].bytes_downloaded),
        (0, 0),
        "the proxy's counts are zeroed on an errored close (7 bytes crossed)"
    );
    rig.shutdown().await;
}

// =============================================================================
// The two-door table (PRD §The normative surface; P5-2c's last pin)
// =============================================================================
//
// Every row runs against BOTH doors in ONE rig over ONE fake dialer and ONE
// pin store: the host's tag-102 door on a fresh IPC connection, and the
// egress branch on the rig's sandbox. The table's one trust-policy divergence
// (unpinned) is its own test; the rest pin that the doors otherwise agree, and
// each door's own precedence where two faults coincide.

/// One host-door dial (tag 102) on a fresh connection and session, with an
/// `SshDial` minted there for `cap_for`: `Ok(conn)` once switched,
/// `Err((code, message))` on a refusal — after which the connection is
/// still in RPC mode.
async fn host_dial(
    rig: &BranchRig,
    target: &str,
    cap_for: &[&str],
) -> Result<Connection, (String, String)> {
    let mut conn = rig.h.connect().await;
    open_session(&mut conn).await;
    let cap = crate::ssh::mint(&mut conn, 2, &crate::ssh::dial_grant(cap_for)).await;
    conn.send(&crate::ssh::dial_frame(3, target, "", &cap))
        .await
        .unwrap();
    let frame = recv_frame(&mut conn).await;
    match frame.body {
        Some(proto::server_frame::Body::SshDial(_)) => Ok(conn),
        Some(proto::server_frame::Body::Error(e)) => {
            crate::ssh::ping_answers(&mut conn, 4).await;
            Err((e.code, e.message))
        }
        other => panic!("expected the switch or an Error, got {other:?}"),
    }
}

fn refused(result: Result<Connection, (String, String)>) -> (String, String) {
    match result {
        Ok(_) => panic!("the host door switched where it should have refused"),
        Err(refusal) => refusal,
    }
}

/// THE divergence — the one row where the doors' TRUST POLICY differs. An
/// unpinned seat: the branch refuses it `mesh_seat_unpinned` with no mesh
/// contact and writes no pin; the host door dials it and pins on first
/// contact (host-side TOFU). Which is the branch's documented remedy: after
/// the host's dial, the same branch CONNECT is admitted.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn two_door_unpinned_is_the_one_trust_policy_divergence() {
    let rig = declared(Shape::default(), &[SEAT]).await;
    let (_client, status) = rig.connect_seat(SEAT).await;
    assert_refused_locally(&rig, "branch: unpinned", &status, "mesh_seat_unpinned").await;
    assert_eq!(rig.pin_file(), None, "the branch never pins");

    let _relay = host_dial(&rig, SEAT, &[SEAT])
        .await
        .expect("host door: dials an unpinned seat");
    assert_eq!(rig.dialer.calls().len(), 1, "host door: one dial");
    assert_eq!(
        rig.pins.pinned_keys(SEAT).unwrap(),
        [KEY_A],
        "host door: pinned on first contact"
    );

    let (_client, status) = rig.connect_seat(SEAT).await;
    assert!(
        status.contains("200"),
        "branch: admitted once the host pinned: {status}"
    );
    rig.shutdown().await;
}

/// Self target: the host door answers `bad_request` before the seam; the
/// branch answers `mesh_self_target` before any dial. Neither door dials.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn two_door_self_target() {
    let rig = declared(
        Shape {
            enrolled: true,
            ..Shape::default()
        },
        &[GRANT_LOCAL_SEAT],
    )
    .await;
    rig.pin(GRANT_LOCAL_SEAT, &[KEY_A]);
    let (code, message) = refused(host_dial(&rig, GRANT_LOCAL_SEAT, &[GRANT_LOCAL_SEAT]).await);
    assert_eq!(code, proxenos_kernel::error_codes::BAD_REQUEST, "{message}");
    let (_client, status) = rig.connect_seat(GRANT_LOCAL_SEAT).await;
    assert_refused_locally(&rig, "branch: self", &status, "mesh_self_target").await;
    rig.shutdown().await;
}

/// Seam unset (no mesh on this seat): the host door answers `unavailable`,
/// the branch `mesh_unavailable`.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn two_door_seam_unset() {
    let rig = declared(
        Shape {
            mesh: false,
            ..Shape::default()
        },
        &[SEAT],
    )
    .await;
    rig.pin(SEAT, &[KEY_A]);
    let (code, _) = refused(host_dial(&rig, SEAT, &[SEAT]).await);
    assert_eq!(code, proxenos_kernel::error_codes::UNAVAILABLE);
    let (_client, status) = rig.connect_seat(SEAT).await;
    assert_refused_locally(&rig, "branch: no seam", &status, "mesh_unavailable").await;
    rig.shutdown().await;
}

/// Dial errors: the host door answers its documented map (here an
/// unreachable seat, `unavailable`); the branch answers `502 …
/// mesh_dial_failed` after `allowed`. Both dialed.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn two_door_dial_errors() {
    let rig = declared(Shape::default(), &[DOWN]).await;
    rig.pin(DOWN, &[KEY_A]);
    let (_client, status) = rig.connect_seat(DOWN).await;
    assert_refused_after_dial(
        &rig,
        "branch: unreachable",
        &status,
        "HTTP/1.1 502 Bad Gateway (proxenos: mesh_dial_failed)",
    )
    .await;
    let (code, message) = refused(host_dial(&rig, DOWN, &[DOWN]).await);
    assert_eq!(code, proxenos_kernel::error_codes::UNAVAILABLE);
    assert_eq!(message, "supervisor stopped");
    assert_eq!(rig.dialer.calls().len(), 2, "each door dialed once");
    rig.shutdown().await;
}

/// A mismatch: the host door answers `permission_denied` with the
/// `ssh-keygen -R` remedy; the branch answers `403 … mesh_host_key_unverified`
/// after `allowed` (`future/0214`). Neither writes.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn two_door_mismatch() {
    let rig = declared(Shape::default(), &[SEAT]).await;
    rig.pin(SEAT, &[KEY_B]);
    let before = rig.pin_file();
    let (_client, status) = rig.connect_seat(SEAT).await;
    assert_refused_after_dial(
        &rig,
        "branch: mismatch",
        &status,
        "HTTP/1.1 403 Forbidden (proxenos: mesh_host_key_unverified)",
    )
    .await;
    let (code, message) = refused(host_dial(&rig, SEAT, &[SEAT]).await);
    assert_eq!(code, proxenos_kernel::error_codes::PERMISSION_DENIED);
    assert!(
        message.starts_with(&format!("host key pin mismatch for {SEAT}.mesh:")),
        "{message}"
    );
    assert_eq!(rig.pin_file(), before, "neither door writes on a mismatch");
    rig.shutdown().await;
}

/// A pin-store fault: the host door answers `internal` AFTER its dial; the
/// branch answers 403 `internal` at its LOCAL read, before any dial.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn two_door_pin_store_fault() {
    let rig = declared(Shape::default(), &[SEAT]).await;
    std::fs::create_dir_all(rig.pins.path().parent().unwrap()).unwrap();
    std::fs::write(rig.pins.path(), b"not a pin line\n").unwrap();
    let (_client, status) = rig.connect_seat(SEAT).await;
    assert_refused_locally(&rig, "branch: store fault", &status, "internal").await;
    let (code, _) = refused(host_dial(&rig, SEAT, &[SEAT]).await);
    assert_eq!(code, proxenos_kernel::error_codes::INTERNAL);
    assert_eq!(
        rig.dialer.calls().len(),
        1,
        "the host door faulted after its dial"
    );
    rig.shutdown().await;
}

/// The per-sandbox cap is the branch's alone: the host door holds five
/// concurrent relays to one seat, where the branch refuses its fifth stream
/// `mesh_stream_limit` without dialing it.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn two_door_the_cap_is_the_branchs_alone() {
    let rig = declared(Shape::default(), &[SEAT]).await;
    rig.pin(SEAT, &[KEY_A]);
    let mut relays = Vec::new();
    for n in 1..=5 {
        relays.push(
            host_dial(&rig, SEAT, &[SEAT])
                .await
                .unwrap_or_else(|e| panic!("host door dial {n}: {e:?}")),
        );
    }
    let mut tunnels = Vec::new();
    for n in 1..=4 {
        let (client, status) = rig.connect_seat(SEAT).await;
        assert!(status.contains("200"), "branch stream {n}: {status}");
        tunnels.push(client);
    }
    let (_client, status) = rig.connect_seat(SEAT).await;
    assert!(status.contains("403"), "branch stream 5: {status}");
    rig.await_rows("network.connection_denied", 1).await;
    assert_eq!(rig.denial_reasons().await, ["mesh_stream_limit"]);
    assert_eq!(
        rig.dialer.calls().len(),
        9,
        "five host dials and four branch dials"
    );
    rig.shutdown().await;
}

/// The capability row: the host door checks the CLIENT-supplied `SshDial`
/// with no sandbox (`calling_sandbox` empty, `actor_sandbox` NULL); the
/// branch checks the REGISTRY-held one for the sandbox.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn two_door_the_capability_each_door_checks() {
    let rig = declared(Shape::default(), &[SEAT]).await;
    rig.pin(SEAT, &[KEY_A]);
    let (_client, status) = rig.connect_seat(SEAT).await;
    assert!(status.contains("200"), "{status}");
    let _relay = host_dial(&rig, SEAT, &[SEAT]).await.expect("switched");
    let dial_checks: Vec<_> = rig
        .h
        .kernel
        .audit
        .query(AuditQuery {
            event_kind: Some("capability.checked".into()),
            ..Default::default()
        })
        .await
        .unwrap()
        .into_iter()
        .filter_map(|e| {
            let p = audit_proto::CapabilityCheckedPayload::decode(e.payload.as_slice()).unwrap();
            (p.required_grant_kind == "ssh_dial").then_some((p, e.actor_sandbox))
        })
        .collect();
    assert_eq!(dial_checks.len(), 2, "one SshDial check per door");
    let branch_id = rig.ssh_dial.expect("minted").0.to_string();
    let (branch, host): (Vec<_>, Vec<_>) = dial_checks
        .into_iter()
        .partition(|(p, _)| p.capability_id == branch_id);
    assert_eq!(branch.len(), 1, "the branch checked its registered id");
    assert_eq!(branch[0].0.calling_sandbox, rig.sandbox.0.to_string());
    assert_eq!(branch[0].1, Some(rig.sandbox));
    assert_eq!(host.len(), 1, "the host door checked the client's own id");
    assert!(host[0].0.calling_sandbox.is_empty());
    assert_eq!(host[0].1, None);
    rig.shutdown().await;
}

/// Rung ORDER, where two faults coincide — recorded, not reconciled (the
/// Codex review's Q2): the host door checks self and the seam BEFORE the
/// capability; the branch checks its capabilities FIRST.
/// - self + a capability that does not cover the target: host `bad_request`
///   (self wins); branch `policy_disagrees_with_capability` (6a wins).
/// - seam unset + the same: host `unavailable` (the seam wins); branch
///   `policy_disagrees_with_capability`.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn two_door_each_doors_precedence_where_two_faults_coincide() {
    // Self, with the dial authority naming another seat.
    let rig = branch_rig(
        Shape {
            enrolled: true,
            ..Shape::default()
        },
        seats_policy(&[GRANT_LOCAL_SEAT]),
        Some(&[SEAT]),
    )
    .await;
    rig.pin(GRANT_LOCAL_SEAT, &[KEY_A]);
    let (code, _) = refused(host_dial(&rig, GRANT_LOCAL_SEAT, &[SEAT]).await);
    assert_eq!(
        code,
        proxenos_kernel::error_codes::BAD_REQUEST,
        "host: self wins"
    );
    let (_client, status) = rig.connect_seat(GRANT_LOCAL_SEAT).await;
    assert_refused_locally(
        &rig,
        "branch: the capability wins",
        &status,
        "policy_disagrees_with_capability",
    )
    .await;
    rig.shutdown().await;

    // No seam, with no dial authority at all on the branch and a
    // non-covering one on the host door.
    let rig = branch_rig(
        Shape {
            mesh: false,
            ..Shape::default()
        },
        seats_policy(&[SEAT]),
        None,
    )
    .await;
    let (code, _) = refused(host_dial(&rig, SEAT, &[DOWN]).await);
    assert_eq!(
        code,
        proxenos_kernel::error_codes::UNAVAILABLE,
        "host: the seam wins"
    );
    let (_client, status) = rig.connect_seat(SEAT).await;
    assert_refused_locally(
        &rig,
        "branch: the capability wins",
        &status,
        "policy_disagrees_with_capability",
    )
    .await;
    rig.shutdown().await;
}
