// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! The `proxenos/ssh/1` admission plane + stream bridge (gortyn/1.1 admission,
//! ADR 0029; gortyn/2.1 splice) — **BOUND**.
//!
//! This module carries the wire: the open/decision frames, the serving loop,
//! the splice, and the [`SshHandler`] the daemon injects. Binding is
//! FAIL-CLOSED and opt-in — the supervisor offers `proxenos/ssh/1` iff
//! `[mesh].serve_ssh` resolved a handler, and `register()`'s `None` leg on the
//! serving direction is the refusal gortyn/1.1 shipped.
//!
//! Like the a2a and inference modules, this crate carries the WIRE only and
//! stays audit-free and grant-blind: the injected handler (the daemon) runs
//! the whole gate and writes the seat's audit chain.
//!
//! **What an admitted stream does (gortyn/2.1): splice.** The handler's
//! acceptance names a seat-local TCP destination (dispatched from
//! `target_service` on the daemon side — `"ssh"` → loopback sshd); the serving
//! loop writes the decision frame carrying the seat's sshd host public keys,
//! then goes RAW: bytes are copied both directions between the mesh stream and
//! the destination socket, half-closes propagate, and byte/duration/path
//! telemetry is handed to [`SshHandler::stream_closed`] exactly once per
//! stream, teardown included (a drop guard fires on task abort — the sweep
//! killing a connection must not lose the close record). gortyn/1.1's park is
//! gone: the Chunk D teardown instrument now measures a REAL spliced session.
//!
//! ## The two predicates, and why they are one trait
//!
//! [`SshHandler::admit`] asks `proxenos_grants::verify` — a NEW operation:
//! staleness enforced, counted budget spent. [`SshHandler::retains`] asks
//! `proxenos_grants::covered` — may an ALREADY-ADMITTED stream stay up:
//! ledger and staleness deliberately skipped, because an exhausted budget is
//! not a withdrawal of authorization and tearing down the very stream a
//! count-of-1 grant just admitted is absurd. Swapping them is a fail-open in
//! one direction and a torn-down live stream in the other.
//!
//! They are two methods on ONE trait rather than two independently-`Option`
//! `MeshConfig` fields for a structural reason: two fields can disagree.
//! Handler set and retention unset is "admitted but unsweepable" — a
//! fail-open that no test of either field alone would notice. One trait keeps
//! the alignment a compile-time property.
//!
//! > **The `sweep()` landmine, discharged — and NOT where the plan expected.**
//! > The hazard is real: a grant-coverage clause that applied `ssh-admission`
//! > policy to every connection kind would close presence, a2a, coord and
//! > inference connections, which are not grant-covered in the general case.
//! > The blast radius is the whole mesh.
//! >
//! > The clause IS scoped `c.kind == ConnKind::Ssh` — but that conjunct is
//! > **not the load-bearing control**, and saying otherwise would point a
//! > future reader at the wrong line. The clause only fires on a connection
//! > with a non-empty `admitted_services`, so what actually protects the other
//! > kinds is that their lists stay EMPTY. That guard lives at the one place
//! > the list is written, `Event::SshAdmitted`'s arm, which refuses to record
//! > against a non-`Ssh` entry. Splicing the sweep's kind conjunct out alone
//! > SURVIVES the discriminating test; splicing the record-site guard out
//! > kills it. Both are kept — the sweep conjunct is honest belt-and-braces
//! > and becomes load-bearing the moment any other kind gains an admissions
//! > list — but only one of them is checkable today, and it is not the one
//! > the obvious reading suggests.
//! >
//! > The discriminating test is COMPLEMENTARY to the
//! > `register_routes_*_fail_closed_and_the_sweep_covers_it` family, whose
//! > shape does not help here: every assertion in it concerns the kind under
//! > test, so an ssh clone passes either way. The assertion that catches this
//! > is that a live NON-ssh connection on the SAME peer — one an
//! > `Event::SshAdmitted` was even aimed at — is still REGISTERED after the
//! > sweep
//! > (`the_grant_sweep_kills_a_coverage_lost_ssh_conn_and_spares_every_other_kind`).
//! > No earlier test in this tree asserted anything of the kind.
//!
//! Retention re-checks the RECORDED admissions rather than walking grants
//! peer-wide, and that granularity is a consequence, not a preference:
//! `covered()`'s `SshAdmission` operation requires a concrete
//! `target_service`, `binding_covers` is exact membership, and no wildcard
//! exists. Inventing one would fork the predicate the whole design exists to
//! keep singular. A connection with zero admissions therefore SURVIVES —
//! nothing has been consumed on it, and a new stream re-admits from scratch.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, PoisonError, RwLock};

use prost::Message;
use proxenos_ipc::{MeshConn, MeshId};
use proxenos_mesh_cert::AuthorizedSet;
use tokio::sync::mpsc;

use crate::coord::{read_frame, write_frame};
use crate::supervisor::{ConnKey, Event, hex};

// =============================================================================
// The wire (tags append-only from birth)
// =============================================================================

/// The dialer's open frame: the ONE frame it sends before the decision.
#[derive(Clone, PartialEq, Message)]
pub struct SshOpenFrame {
    /// The service the dialer wants to reach on the accepting seat.
    #[prost(string, tag = "1")]
    pub target_service: String,
}

/// The accepting seat's decision frame — one per stream, always written.
#[derive(Clone, PartialEq, Message)]
pub struct SshDecision {
    /// The decision (absent = protocol error on the serving side).
    #[prost(oneof = "ssh_decision::Body", tags = "1, 2")]
    pub body: Option<ssh_decision::Body>,
}

/// The [`SshDecision`] arms. Tags append-only.
pub mod ssh_decision {
    /// One decision kind.
    #[derive(Clone, PartialEq, ::prost::Oneof)]
    pub enum Body {
        /// Admitted; the stream splices (gortyn/2.1).
        #[prost(message, tag = "1")]
        Accepted(super::SshAccepted),
        /// Refused; the STREAM finishes and the connection stands.
        #[prost(message, tag = "2")]
        Refused(super::SshRefused),
    }
}

/// An admission. Carries the accepting seat's sshd host public keys so the
/// dialer can pin them under channel auth (gortyn/2.1, the decision-4 pin
/// store's source of truth). Field 1 was appended FROM EMPTY — gortyn/1.1
/// shipped this message with no fields — and an empty list from an old-binary
/// target makes the DIALER refuse pre-splice (version-skew fail-closed; both
/// ends ship together at launch).
#[derive(Clone, PartialEq, Message)]
pub struct SshAccepted {
    /// The accepting seat's sshd host public keys, one `"<type> <base64>"`
    /// line per key, exactly as read from the target's `ssh_host_*_key.pub`
    /// files (public material only; comments stripped).
    #[prost(string, repeated, tag = "1")]
    pub host_keys: Vec<String>,
}

/// A refusal. `reason` is the daemon's append-only `DenyReason::as_str`
/// vocabulary, carried verbatim (the [`crate::a2a::A2aRefused`] discipline).
#[derive(Clone, PartialEq, Message)]
pub struct SshRefused {
    /// Why (append-only vocabulary).
    #[prost(string, tag = "1")]
    pub reason: String,
}

// =============================================================================
// The seam
// =============================================================================

/// What a dialing seat asks for when it opens an ssh stream: the target
/// service on the accepting seat, matched against the `ssh-admission` grant's
/// binding by the handler. The DECODED form of [`SshOpenFrame`] — the seam
/// type the handler sees, kept distinct so the handler never touches prost.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SshOpen {
    /// The service the dialer wants to reach on the accepting seat.
    pub target_service: String,
}

/// The accepting seat's admission verdict for one ssh stream.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SshAdmission {
    /// Admitted — the stream splices to `destination` (gortyn/2.1).
    Accepted {
        /// The seat's sshd host public keys, served to the dialer for
        /// pinning via [`SshAccepted::host_keys`].
        host_keys: Vec<String>,
        /// The seat-local socket the admitted stream splices to. The daemon
        /// dispatches this FROM `target_service` (a one-arm match today:
        /// `"ssh"` → loopback sshd) — a second service is a new arm there,
        /// never a change here (the ADR 0031 devcontainer hook).
        destination: std::net::SocketAddr,
    },
    /// Refused with an append-only reason string.
    Refused {
        /// Why (append-only vocabulary).
        reason: String,
    },
}

/// What one spliced stream's life amounted to — handed to
/// [`SshHandler::stream_closed`] exactly once per admitted stream, teardown
/// and task-abort included (the serving loop's drop guard owns the "exactly
/// once"). Byte directions are named from the DIALER's point of view, the
/// same convention the flow-audit payload will carry on both ends: `up` is
/// dialer→target payload, `down` is target→dialer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SshStreamClosed {
    /// The service the stream was admitted for.
    pub target_service: String,
    /// The dialer's device uuid, resolved from the stream's OWN admission
    /// snapshot by sole binding (never from anything the dialer asserts);
    /// empty when unresolvable.
    pub peer_device_uuid: String,
    /// Dialer→target payload bytes (written to the local destination).
    pub bytes_up: u64,
    /// Target→dialer payload bytes (read from the local destination).
    pub bytes_down: u64,
    /// Wall-clock life of the splice, admission to close.
    pub duration_ms: u64,
    /// The connection's path over the stream's life: the one-shot
    /// [`proxenos_ipc::MeshConn::path`] reads at open and close, combined by
    /// [`combine_path`].
    pub path_kind: proxenos_ipc::PathKind,
    /// Both directions reached EOF and every write landed. `false` covers
    /// I/O errors, a failed destination connect, and teardown mid-splice
    /// (the sweep's kill is deliberately not a clean close).
    pub clean: bool,
}

/// Combine the open- and close-time path reads into the one recorded kind:
/// agreement keeps the kind, a late measurement (`Unknown` on either end)
/// defers to the measured one, and genuine disagreement is `Mixed` — the
/// meaning [`proxenos_ipc::PathKind::Mixed`] already carries.
pub fn combine_path(
    open: proxenos_ipc::PathKind,
    close: proxenos_ipc::PathKind,
) -> proxenos_ipc::PathKind {
    use proxenos_ipc::PathKind::*;
    match (open, close) {
        (a, b) if a == b => a,
        (Unknown, b) => b,
        (a, Unknown) => a,
        _ => Mixed,
    }
}

/// The serving-side admission seam: injected via
/// [`MeshConfig::ssh_handler`](crate::MeshConfig) by the daemon (which wraps
/// its `GrantPlane`), keeping the dependency direction intact — this crate
/// never depends on the kernel and never learns what a grant is.
/// **Fail-closed binding** (the [`crate::a2a::A2aHandler`] precedent): the
/// supervisor offers `proxenos/ssh/1` iff a handler is configured, so no
/// handler means no ALPN and therefore no serving `ConnKind::Ssh` connection
/// can exist — which is also what makes the sweep clause below unreachable
/// rather than merely unused on a seat that does not serve ssh.
#[async_trait::async_trait]
pub trait SshHandler: Send + Sync {
    /// Admit or refuse one stream from the TLS-verified `peer`. `set` is the
    /// seat's CURRENT installed [`AuthorizedSet`], snapshotted per stream —
    /// every stream re-checks against it (authority is never cached).
    ///
    /// Admitting a stream is a NEW operation, so the daemon's implementor
    /// evaluates `ClassOperation::SshAdmission` through the grant plane's
    /// `verify_against` — the path that spends the counted budget and enforces
    /// set staleness. It must NOT use `covered_against`: see
    /// [`Self::retains`].
    ///
    /// The handler owns all auditing.
    async fn admit(&self, peer: MeshId, set: AuthorizedSet, open: SshOpen) -> SshAdmission;

    /// May a live connection that was admitted for `target_service` STAY up?
    ///
    /// **Sync, and deliberately so**: this runs inside `sweep()`, on the
    /// supervisor loop, once per admitted service per tick. An async predicate
    /// here would put an await on the teardown path and invite exactly the
    /// I/O this answer must not do — the daemon's implementor consults the
    /// installed set and nothing else.
    ///
    /// Asks `covered_against`, NOT `verify_against`: the ledger and staleness
    /// are skipped by design. Budgets gate NEW operations, so an exhausted
    /// count is not a withdrawal of authorization, and consulting it here
    /// would tear down the very stream a count-of-1 grant just admitted. The
    /// teardown triggers are revocation-by-omission, TTL expiry, and
    /// membership loss.
    fn retains(&self, peer: MeshId, set: &AuthorizedSet, target_service: &str) -> bool;

    /// One admitted stream closed (gortyn/2.1): the serving loop reports the
    /// flow's metadata — bytes, duration, path, clean flag — EXACTLY once,
    /// through a drop guard, so teardown and task abort report like a normal
    /// EOF. The daemon's implementor owns what becomes of it (the flow-audit
    /// row); this crate stays audit-free.
    ///
    /// **Sync, and called from `Drop`**: the implementor must not block —
    /// hand the work to a task (or a channel) and return. A guard can fire
    /// while the runtime is tearing the task down, so an implementor that
    /// spawns must tolerate a missing runtime context.
    fn stream_closed(&self, peer: MeshId, info: SshStreamClosed);
}

// =============================================================================
// The serving loop
// =============================================================================

/// Serve admission streams on one accepted ssh connection until it closes.
///
/// Diverges from [`crate::a2a::serve_conn`]'s shape in exactly one way, and
/// for one reason: **each stream runs in its own task.** An admitted stream
/// SPLICES for the life of an ssh session (see the module docs), so a
/// sequential loop would let the first admitted stream block every later one
/// on the same connection. a2a and inference stay sequential because their
/// streams are short by protocol; this one's are long-lived by design.
///
/// The child tasks live in a local [`tokio::task::JoinSet`], so returning
/// from this function aborts every live splice — the connection is going
/// away anyway, and leaking a splice past its connection would keep a
/// registry-less byte path alive. The abort races the splice's own
/// error-observation of the closing connection; the close-report drop guard
/// makes the race unobservable (either path reports exactly once).
///
/// `key` + `tx` are the second divergence: an accepted stream must reach the
/// supervisor loop so the connection records what it admitted (the sweep's
/// input). Holding a send handle in a spawned serve task is the
/// `CoordInstallSink` precedent.
pub(crate) async fn serve_ssh_conn(
    conn: Arc<dyn MeshConn>,
    handler: Arc<dyn SshHandler>,
    authorized: Arc<RwLock<AuthorizedSet>>,
    key: ConnKey,
    tx: mpsc::Sender<Event>,
) {
    let mut streams = tokio::task::JoinSet::new();
    loop {
        tokio::select! {
            accepted = conn.accept_stream() => {
                let Ok(stream) = accepted else {
                    // Connection closing/closed — the watcher attributes the
                    // cause; dropping `streams` aborts every splice (each
                    // one's guard reports on the way down).
                    return;
                };
                let handler = handler.clone();
                let authorized = authorized.clone();
                let tx = tx.clone();
                let conn = conn.clone();
                streams.spawn(async move {
                    serve_one_ssh_stream(stream, conn, key, handler, authorized, tx).await;
                });
            }
            // Reap finished streams so a long-lived connection does not
            // accumulate completed join handles.
            Some(_) = streams.join_next() => {}
        }
    }
}

/// One admission stream: open → decision → (splice | finish).
async fn serve_one_ssh_stream(
    stream: Box<dyn proxenos_ipc::MeshStream>,
    conn: Arc<dyn MeshConn>,
    key: ConnKey,
    handler: Arc<dyn SshHandler>,
    authorized: Arc<RwLock<AuthorizedSet>>,
    tx: mpsc::Sender<Event>,
) {
    let peer = conn.peer_id();
    let (mut rd, mut wr) = tokio::io::split(stream);
    let open: SshOpenFrame = match read_frame(&mut rd).await {
        Ok(f) => f,
        Err(e) => {
            tracing::debug!(target: "mesh", peer = %hex(&peer), error = %e, "ssh open frame error");
            return;
        }
    };
    // The set is snapshotted PER STREAM: authority is never cached across
    // streams, so a revocation that lands between two opens refuses the
    // second (the a2a/inference discipline).
    let set = authorized
        .read()
        .unwrap_or_else(PoisonError::into_inner)
        .clone();
    // The dialer's stable name for the close report, resolved from the SAME
    // snapshot the admission is judged against (sole binding — an ambiguous
    // or missing binding records empty; the handler's own admit re-resolves
    // and refuses independently).
    let peer_device_uuid = set
        .sole_device_uuid_of(&peer)
        .map(str::to_owned)
        .unwrap_or_default();
    let target_service = open.target_service.clone();
    let decision = handler
        .admit(
            peer,
            set,
            SshOpen {
                target_service: target_service.clone(),
            },
        )
        .await;

    match decision {
        SshAdmission::Refused { reason } => {
            // The decision is written, then the STREAM finishes and the
            // CONNECTION stands. The inference plane's "a broken stream is not
            // a broken connection" discipline applies a fortiori to a policy
            // refusal: teardown authority belongs to the sweep, and closing
            // the connection here would also hand any peer a way to drop its
            // own live admitted streams by opening one it knows will refuse.
            let frame = SshDecision {
                body: Some(ssh_decision::Body::Refused(SshRefused { reason })),
            };
            if let Err(e) = write_frame(&mut wr, &frame).await {
                tracing::debug!(target: "mesh", peer = %hex(&peer), error = %e, "ssh refusal write error");
            }
        }
        SshAdmission::Accepted {
            host_keys,
            destination,
        } => {
            let frame = SshDecision {
                body: Some(ssh_decision::Body::Accepted(SshAccepted { host_keys })),
            };
            if let Err(e) = write_frame(&mut wr, &frame).await {
                tracing::debug!(target: "mesh", peer = %hex(&peer), error = %e, "ssh acceptance write error");
                return;
            }
            // Queue the admission BEFORE splicing. A full channel backpressures
            // this task until the loop makes room; a closed channel means the
            // supervisor is gone and refuses the splice. When the loop
            // processes the event it records the service and immediately
            // rechecks the current grant set, so an install wake that overtook
            // this send cannot leave the spliced stream unsweepable.
            if tx
                .send(Event::SshAdmitted {
                    key,
                    target_service: target_service.clone(),
                })
                .await
                .is_err()
            {
                return;
            }
            // The close-report guard exists from BEFORE the destination
            // connect (its open-time path read included), so a dead sshd
            // still leaves a (clean = false, zero-byte) record; and it
            // reports through `Drop`, so the serve loop aborting this task at
            // connection teardown reports exactly like an observed error
            // would have. From here the stream is RAW — the decision frame
            // above was the last framed byte in either direction.
            let guard = CloseGuard {
                path_open: conn.path().path_kind,
                handler,
                conn,
                target_service,
                peer_device_uuid,
                bytes_up: Arc::new(AtomicU64::new(0)),
                bytes_down: Arc::new(AtomicU64::new(0)),
                started: std::time::Instant::now(),
                clean: false,
            };
            splice(rd, wr, destination, guard).await;
        }
    }
}

/// The exactly-once close report: fires on `Drop`, which covers the normal
/// return, every error path, AND the serve loop aborting the stream task at
/// connection teardown — the sweep's kill must not lose the flow record.
struct CloseGuard {
    handler: Arc<dyn SshHandler>,
    conn: Arc<dyn MeshConn>,
    target_service: String,
    peer_device_uuid: String,
    bytes_up: Arc<AtomicU64>,
    bytes_down: Arc<AtomicU64>,
    started: std::time::Instant,
    /// The one-shot open-time `conn.path()` read (its close-time twin
    /// happens in `Drop`).
    path_open: proxenos_ipc::PathKind,
    /// Set by `splice` just before its normal return; an abort or early
    /// return leaves it `false`.
    clean: bool,
}

impl Drop for CloseGuard {
    fn drop(&mut self) {
        let path_close = self.conn.path().path_kind;
        let info = SshStreamClosed {
            target_service: std::mem::take(&mut self.target_service),
            peer_device_uuid: std::mem::take(&mut self.peer_device_uuid),
            bytes_up: self.bytes_up.load(Ordering::Relaxed),
            bytes_down: self.bytes_down.load(Ordering::Relaxed),
            duration_ms: u64::try_from(self.started.elapsed().as_millis()).unwrap_or(u64::MAX),
            path_kind: combine_path(self.path_open, path_close),
            clean: self.clean,
        };
        self.handler.stream_closed(self.conn.peer_id(), info);
    }
}

/// How long the destination connect may take before the stream is closed
/// non-clean. Loopback connects settle in microseconds; this bounds the
/// pathological case (a firewalled non-loopback destination black-holing the
/// SYN) so the serve task never wedges pre-splice.
const DESTINATION_CONNECT_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(10);

/// Copy chunk size for each splice direction: 32 KiB, comfortably under the
/// relay plan's 64 KiB IPC-chunk ceiling; interactive traffic never fills
/// it. (A literal, not `32 * 1024`: any positive size here is semantically
/// equivalent, so an arithmetic mutant on it is an unkillable survivor —
/// the one the first sweep classified.)
const SPLICE_BUF_BYTES: usize = 32_768;

/// The raw byte bridge: mesh stream ↔ the seat-local destination, both
/// directions, half-closes propagated, byte counts kept in the guard's
/// atomics so an abort still reports what actually moved.
///
/// Direction lifecycle: a direction ending in EOF (`Ok`) shuts down its write
/// side and the OTHER direction keeps running — `ssh` clients half-close
/// stdin while output is still draining. A direction ending in an ERROR stops
/// the whole splice: the peer or the destination is gone, and dropping both
/// halves propagates the reset. `clean` is "both directions reached EOF".
async fn splice(
    rd: tokio::io::ReadHalf<Box<dyn proxenos_ipc::MeshStream>>,
    wr: tokio::io::WriteHalf<Box<dyn proxenos_ipc::MeshStream>>,
    destination: std::net::SocketAddr,
    mut guard: CloseGuard,
) {
    let peer = guard.conn.peer_id();
    let tcp = match tokio::time::timeout(
        DESTINATION_CONNECT_TIMEOUT,
        tokio::net::TcpStream::connect(destination),
    )
    .await
    {
        Ok(Ok(t)) => t,
        Ok(Err(e)) => {
            tracing::warn!(
                target: "mesh",
                peer = %hex(&peer),
                %destination,
                error = %e,
                "ssh splice destination connect failed; closing the admitted stream"
            );
            return; // the guard reports clean = false, zero bytes
        }
        Err(_) => {
            tracing::warn!(
                target: "mesh",
                peer = %hex(&peer),
                %destination,
                "ssh splice destination connect timed out; closing the admitted stream"
            );
            return;
        }
    };
    let (tcp_rd, tcp_wr) = tcp.into_split();
    let up = pump(rd, tcp_wr, guard.bytes_up.clone());
    let down = pump(tcp_rd, wr, guard.bytes_down.clone());
    tokio::pin!(up, down);
    let (mut up_done, mut down_done) = (false, false);
    let clean = loop {
        tokio::select! {
            r = &mut up, if !up_done => {
                up_done = true;
                if r.is_err() {
                    break false;
                }
            }
            r = &mut down, if !down_done => {
                down_done = true;
                if r.is_err() {
                    break false;
                }
            }
            else => break true,
        }
    };
    guard.clean = clean;
    // `guard` drops here: the one report, `clean` as computed.
}

/// One splice direction: read → count → write(+flush), EOF propagated as a
/// write-side shutdown. The count lands BEFORE the write so an abort
/// mid-write over-reports by at most one chunk rather than losing it —
/// flow-audit rounds up, never silently down.
async fn pump<R, W>(mut rd: R, mut wr: W, count: Arc<AtomicU64>) -> std::io::Result<()>
where
    R: tokio::io::AsyncRead + Unpin,
    W: tokio::io::AsyncWrite + Unpin,
{
    use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
    let mut buf = vec![0u8; SPLICE_BUF_BYTES];
    loop {
        let n = rd.read(&mut buf).await?;
        if n == 0 {
            wr.shutdown().await?;
            return Ok(());
        }
        count.fetch_add(n as u64, Ordering::Relaxed);
        wr.write_all(&buf[..n]).await?;
        // Interactive latency: a keystroke must not sit in a buffer waiting
        // for a full chunk (no-op on TCP, load-bearing on buffered writers).
        wr.flush().await?;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Stub;

    #[async_trait::async_trait]
    impl SshHandler for Stub {
        async fn admit(&self, _peer: MeshId, _set: AuthorizedSet, open: SshOpen) -> SshAdmission {
            // `proxenos_grants::binding::TARGET_SERVICES` is the frozen
            // vocabulary and holds exactly `["ssh"]`.
            if open.target_service == "ssh" {
                SshAdmission::Accepted {
                    host_keys: vec!["ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIFake".into()],
                    destination: ([127, 0, 0, 1], 22).into(),
                }
            } else {
                SshAdmission::Refused {
                    reason: "unknown_service".into(),
                }
            }
        }

        fn retains(&self, _peer: MeshId, _set: &AuthorizedSet, target_service: &str) -> bool {
            target_service == "ssh"
        }

        fn stream_closed(&self, _peer: MeshId, _info: SshStreamClosed) {}
    }

    /// The ONE property worth pinning at the seam alone: it can be held
    /// exactly as the supervisor holds it — `Arc<dyn SshHandler>`,
    /// `Send + Sync`. Dyn-compatibility is easy to lose to a signature change
    /// and expensive to discover in the PR that depends on it.
    #[tokio::test]
    async fn the_seam_is_dyn_compatible_and_round_trips() {
        fn assert_send_sync<T: Send + Sync>(_: &T) {}

        let handler: Arc<dyn SshHandler> = Arc::new(Stub);
        assert_send_sync(&handler);

        let admitted = handler
            .admit(
                [0u8; 32],
                AuthorizedSet::default(),
                SshOpen {
                    target_service: "ssh".into(),
                },
            )
            .await;
        match admitted {
            SshAdmission::Accepted {
                host_keys,
                destination,
            } => {
                assert_eq!(host_keys.len(), 1);
                assert_eq!(destination.port(), 22);
            }
            other => panic!("expected acceptance, got {other:?}"),
        }

        let refused = handler
            .admit(
                [0u8; 32],
                AuthorizedSet::default(),
                SshOpen {
                    target_service: "telnet".into(),
                },
            )
            .await;
        assert_eq!(
            refused,
            SshAdmission::Refused {
                reason: "unknown_service".into()
            }
        );
    }

    /// The open/close path combination rule: agreement keeps the kind, an
    /// `Unknown` on either end defers to the measured one, and genuine
    /// disagreement is `Mixed`.
    #[test]
    fn combine_path_table() {
        use proxenos_ipc::PathKind::*;
        let rows = [
            (Direct, Direct, Direct),
            (Relay, Relay, Relay),
            (Unknown, Unknown, Unknown),
            (Unknown, Direct, Direct),
            (Relay, Unknown, Relay),
            (Direct, Relay, Mixed),
            (Relay, Direct, Mixed),
            (Direct, Mixed, Mixed),
            (Mixed, Relay, Mixed),
        ];
        for (open, close, want) in rows {
            assert_eq!(
                combine_path(open, close),
                want,
                "combine_path({open:?}, {close:?})"
            );
        }
    }
}

#[cfg(test)]
mod wire_tests {
    use std::sync::{Arc, Mutex};
    use std::time::Duration;

    use proxenos_ipc::{CloseCause, MeshConn, MeshError, MeshId, MeshStream, PathMetrics};
    use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
    use tokio::sync::mpsc;

    use super::*;
    use crate::supervisor::ConnKey;

    const PEER: MeshId = [9u8; 32];
    const HOST_KEY: &str = "ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIFakeFakeFake";

    /// The supervisor's `CloseRecord` shape, restated locally.
    type Closes = Arc<Mutex<Vec<(u32, Vec<u8>)>>>;
    /// Everything `stream_closed` was handed, in arrival order.
    type ClosedRecords = Arc<Mutex<Vec<(MeshId, SshStreamClosed)>>>;

    /// A connection that hands out pre-seeded in-memory streams, then pends.
    /// Records closes like the supervisor's own `StubConn`.
    struct DuplexConn {
        streams: Mutex<Vec<Box<dyn MeshStream>>>,
        closes: Closes,
    }

    #[async_trait::async_trait]
    impl MeshConn for DuplexConn {
        fn peer_id(&self) -> MeshId {
            PEER
        }
        fn alpn(&self) -> Vec<u8> {
            crate::SSH_ALPN.to_vec()
        }
        fn path(&self) -> PathMetrics {
            PathMetrics::default()
        }
        async fn open_stream(&self) -> Result<Box<dyn MeshStream>, MeshError> {
            Err(MeshError::Stream("stub".into()))
        }
        async fn accept_stream(&self) -> Result<Box<dyn MeshStream>, MeshError> {
            // The guard is dropped BEFORE the await: holding a std Mutex
            // across a suspension point makes the future `!Send`, which the
            // supervisor's `spawn` rejects.
            let next = self.streams.lock().unwrap().pop();
            match next {
                Some(s) => Ok(s),
                // Every seeded stream consumed: behave like a live connection
                // with no further opens rather than ending the serve loop, so
                // the splice under test is not raced by a loop exit.
                None => std::future::pending().await,
            }
        }
        fn close(&self, code: u32, reason: &[u8]) {
            self.closes.lock().unwrap().push((code, reason.to_vec()));
        }
        async fn closed(&self) -> CloseCause {
            std::future::pending().await
        }
    }

    /// A handler with a fixed admission answer that records every
    /// `stream_closed` report.
    struct Recording {
        admit: bool,
        destination: std::net::SocketAddr,
        closed: ClosedRecords,
    }

    #[async_trait::async_trait]
    impl SshHandler for Recording {
        async fn admit(&self, _: MeshId, _: AuthorizedSet, _: SshOpen) -> SshAdmission {
            if self.admit {
                SshAdmission::Accepted {
                    host_keys: vec![HOST_KEY.into()],
                    destination: self.destination,
                }
            } else {
                SshAdmission::Refused {
                    reason: "budget_exhausted".into(),
                }
            }
        }
        fn retains(&self, _: MeshId, _: &AuthorizedSet, _: &str) -> bool {
            true
        }
        fn stream_closed(&self, peer: MeshId, info: SshStreamClosed) {
            self.closed.lock().unwrap().push((peer, info));
        }
    }

    /// Drive one stream through `serve_ssh_conn` against `destination` and
    /// return the peer's half plus every observation channel.
    async fn drive(
        admit: bool,
        destination: std::net::SocketAddr,
    ) -> (
        tokio::io::DuplexStream,
        mpsc::Receiver<Event>,
        Closes,
        ClosedRecords,
        tokio::task::JoinHandle<()>,
    ) {
        let (theirs, ours) = tokio::io::duplex(64 * 1024);
        let closes = Arc::new(Mutex::new(Vec::new()));
        let closed = Arc::new(Mutex::new(Vec::new()));
        let conn = Arc::new(DuplexConn {
            streams: Mutex::new(vec![Box::new(ours) as Box<dyn MeshStream>]),
            closes: closes.clone(),
        });
        let (tx, rx) = mpsc::channel(8);
        let key = ConnKey { peer: PEER, id: 1 };
        let task = tokio::spawn(serve_ssh_conn(
            conn,
            Arc::new(Recording {
                admit,
                destination,
                closed: closed.clone(),
            }),
            Arc::new(RwLock::new(AuthorizedSet::default())),
            key,
            tx,
        ));
        (theirs, rx, closes, closed, task)
    }

    /// A destination nothing listens on: bind, capture the port, drop the
    /// listener — connects there are refused.
    async fn dead_destination() -> std::net::SocketAddr {
        let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = l.local_addr().unwrap();
        drop(l);
        addr
    }

    /// Open a stream, be admitted, and return the decision's host keys.
    async fn open_admitted(theirs: &mut tokio::io::DuplexStream) -> Vec<String> {
        write_frame(
            theirs,
            &SshOpenFrame {
                target_service: "ssh".into(),
            },
        )
        .await
        .unwrap();
        let decision: SshDecision = read_frame(theirs).await.unwrap();
        match decision.body {
            Some(ssh_decision::Body::Accepted(a)) => a.host_keys,
            other => panic!("expected acceptance, got {other:?}"),
        }
    }

    /// Bound a raw-phase read: a wedged splice must FAIL the test, never
    /// hang the suite (a hung test reads as `mutant_timeout` — incomplete
    /// evidence — where a failing one convicts the mutant; the `pump`
    /// EOF-inversion mutant is the case in point).
    async fn bounded<T>(fut: impl std::future::Future<Output = T>) -> T {
        tokio::time::timeout(Duration::from_secs(5), fut)
            .await
            .expect("raw-phase I/O completes within the bound")
    }

    /// Await the exactly-once close report.
    async fn await_record(closed: &ClosedRecords) -> (MeshId, SshStreamClosed) {
        tokio::time::timeout(Duration::from_secs(5), async {
            loop {
                if let Some(r) = closed.lock().unwrap().first().cloned() {
                    return r;
                }
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
        })
        .await
        .expect("the close report arrives")
    }

    /// A REFUSAL finishes the stream and leaves the connection standing. The
    /// inference plane's "a broken stream is not a broken connection"
    /// discipline applies a fortiori to a policy refusal: teardown authority
    /// belongs to the sweep, and closing here would also hand any peer a way
    /// to drop its own live admitted streams by opening one it knows refuses.
    /// A refused stream never spliced, so it reports NO close record.
    #[tokio::test]
    async fn a_refusal_answers_on_the_stream_and_leaves_the_connection_up() {
        let (mut theirs, mut rx, closes, closed, task) =
            drive(false, dead_destination().await).await;
        write_frame(
            &mut theirs,
            &SshOpenFrame {
                target_service: "ssh".into(),
            },
        )
        .await
        .unwrap();
        let decision: SshDecision = read_frame(&mut theirs).await.unwrap();
        assert_eq!(
            decision.body,
            Some(ssh_decision::Body::Refused(SshRefused {
                reason: "budget_exhausted".into()
            })),
            "the append-only denial reason crosses verbatim"
        );
        assert!(
            closes.lock().unwrap().is_empty(),
            "a refused STREAM must not close the CONNECTION"
        );
        assert!(
            rx.try_recv().is_err(),
            "a refusal records no admission, so the sweep has nothing to \
             re-check and the connection survives it"
        );
        assert!(
            closed.lock().unwrap().is_empty(),
            "no splice, no flow record"
        );
        task.abort();
    }

    /// The happy splice: the acceptance serves the handler's host keys
    /// verbatim, queues the admission BEFORE going raw, then bytes cross both
    /// directions and the half-closed teardown reports a clean, fully-counted
    /// flow record.
    #[tokio::test]
    async fn an_acceptance_serves_host_keys_then_splices_raw_bytes_both_ways() {
        // A fake sshd: echo every accepted socket.
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let destination = listener.local_addr().unwrap();
        tokio::spawn(async move {
            while let Ok((mut sock, _)) = listener.accept().await {
                tokio::spawn(async move {
                    let (mut r, mut w) = sock.split();
                    let _ = tokio::io::copy(&mut r, &mut w).await;
                });
            }
        });

        let (mut theirs, mut rx, closes, closed, task) = drive(true, destination).await;
        let host_keys = open_admitted(&mut theirs).await;
        assert_eq!(
            host_keys,
            vec![HOST_KEY.to_string()],
            "the acceptance serves the handler's host keys verbatim"
        );
        let event = tokio::time::timeout(Duration::from_secs(5), rx.recv())
            .await
            .expect("the admission reaches the loop")
            .expect("channel open");
        match event {
            Event::SshAdmitted {
                key,
                target_service,
            } => {
                assert_eq!(key, ConnKey { peer: PEER, id: 1 });
                assert_eq!(target_service, "ssh");
            }
            _ => panic!("the loop must be sent SshAdmitted, not another event"),
        }

        // RAW bytes from here: the decision frame was the last framed byte.
        theirs.write_all(b"ping-1").await.unwrap();
        theirs.flush().await.unwrap();
        let mut echo = [0u8; 6];
        bounded(theirs.read_exact(&mut echo)).await.unwrap();
        assert_eq!(&echo, b"ping-1", "bytes cross the splice and come back");

        // Half-close the dialer side: EOF propagates to the destination, the
        // echo drains, and the splice ends cleanly.
        theirs.shutdown().await.unwrap();
        let mut rest = Vec::new();
        bounded(theirs.read_to_end(&mut rest)).await.unwrap();
        assert!(rest.is_empty(), "nothing unread after the echo drained");

        let (peer, info) = await_record(&closed).await;
        assert_eq!(peer, PEER);
        assert_eq!(info.target_service, "ssh");
        assert_eq!(
            info.peer_device_uuid, "",
            "an empty admission snapshot resolves no name; the field is empty, never invented"
        );
        assert_eq!(info.bytes_up, 6, "dialer→target payload counted");
        assert_eq!(info.bytes_down, 6, "target→dialer payload counted");
        assert!(info.clean, "both directions reached EOF");
        assert_eq!(
            info.path_kind,
            proxenos_ipc::PathKind::Unknown,
            "the stub conn never measures a path; unknown is reported, not invented"
        );
        assert_eq!(closed.lock().unwrap().len(), 1, "exactly one report");
        assert!(closes.lock().unwrap().is_empty());
        task.abort();
    }

    /// The half-close matrix: whichever side sends EOF first, the other
    /// direction keeps flowing until its own EOF, and the flow record counts
    /// both payloads. Row A: the dialer half-closes first and the destination
    /// still answers. Row B: the destination half-closes first and the dialer
    /// still sends.
    #[tokio::test]
    async fn half_close_matrix_either_side_first_delivers_the_other_directions_bytes() {
        for client_first in [true, false] {
            let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
            let destination = listener.local_addr().unwrap();
            tokio::spawn(async move {
                let (mut sock, _) = listener.accept().await.unwrap();
                if client_first {
                    // Read to the client's EOF, THEN answer.
                    let mut got = Vec::new();
                    let (mut r, mut w) = sock.split();
                    r.read_to_end(&mut got).await.unwrap();
                    assert_eq!(got, b"abc");
                    w.write_all(b"xyz").await.unwrap();
                    w.shutdown().await.unwrap();
                } else {
                    // Answer and half-close FIRST, then read the client out.
                    let (mut r, mut w) = sock.split();
                    w.write_all(b"xyz").await.unwrap();
                    w.shutdown().await.unwrap();
                    let mut got = Vec::new();
                    r.read_to_end(&mut got).await.unwrap();
                    assert_eq!(got, b"abc");
                }
            });

            let (mut theirs, _rx, _closes, closed, task) = drive(true, destination).await;
            let _ = open_admitted(&mut theirs).await;
            if client_first {
                theirs.write_all(b"abc").await.unwrap();
                theirs.shutdown().await.unwrap();
                let mut got = Vec::new();
                bounded(theirs.read_to_end(&mut got)).await.unwrap();
                assert_eq!(got, b"xyz", "the late direction still delivers");
            } else {
                let mut got = [0u8; 3];
                bounded(theirs.read_exact(&mut got)).await.unwrap();
                assert_eq!(&got, b"xyz");
                theirs.write_all(b"abc").await.unwrap();
                theirs.shutdown().await.unwrap();
                let mut rest = Vec::new();
                bounded(theirs.read_to_end(&mut rest)).await.unwrap();
                assert!(rest.is_empty());
            }
            let (_, info) = await_record(&closed).await;
            assert_eq!(info.bytes_up, 3, "client_first={client_first}");
            assert_eq!(info.bytes_down, 3, "client_first={client_first}");
            assert!(
                info.clean,
                "client_first={client_first}: both EOFs are a clean close"
            );
            task.abort();
        }
    }

    /// A dead destination: the acceptance is already on the wire (admission
    /// preceded the connect), the stream then just ends, and the flow record
    /// says what happened — zero bytes, not clean. The connection stands.
    #[tokio::test]
    async fn a_dead_destination_closes_the_admitted_stream_nonclean_with_zero_bytes() {
        let (mut theirs, _rx, closes, closed, task) = drive(true, dead_destination().await).await;
        let host_keys = open_admitted(&mut theirs).await;
        assert_eq!(host_keys, vec![HOST_KEY.to_string()]);
        // The splice never starts: EOF, no bytes.
        let mut rest = Vec::new();
        bounded(theirs.read_to_end(&mut rest)).await.unwrap();
        assert!(rest.is_empty());
        let (_, info) = await_record(&closed).await;
        assert_eq!(info.bytes_up, 0);
        assert_eq!(info.bytes_down, 0);
        assert!(
            !info.clean,
            "a failed destination connect is not a clean close"
        );
        assert!(
            closes.lock().unwrap().is_empty(),
            "a dead LOCAL destination is a stream fault, never a connection close"
        );
        task.abort();
    }

    /// **The teardown-report guarantee.** Aborting the serve task mid-splice —
    /// exactly what the sweep's connection close does through the serve
    /// loop's JoinSet — still yields the flow record, with the bytes that
    /// actually moved and `clean = false`. Splice the `CloseGuard` out of the
    /// splice path (report only on the normal return) and this fails.
    #[tokio::test]
    async fn teardown_mid_splice_still_reports_the_flow_record() {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let destination = listener.local_addr().unwrap();
        tokio::spawn(async move {
            while let Ok((mut sock, _)) = listener.accept().await {
                tokio::spawn(async move {
                    let (mut r, mut w) = sock.split();
                    let _ = tokio::io::copy(&mut r, &mut w).await;
                });
            }
        });
        let (mut theirs, _rx, _closes, closed, task) = drive(true, destination).await;
        let _ = open_admitted(&mut theirs).await;
        theirs.write_all(b"ping-1").await.unwrap();
        let mut echo = [0u8; 6];
        bounded(theirs.read_exact(&mut echo)).await.unwrap();

        // The mid-splice kill: the serve task's JoinSet aborts the stream
        // task without it ever observing an I/O error.
        task.abort();
        let (_, info) = await_record(&closed).await;
        assert_eq!(info.bytes_up, 6, "the bytes that moved are reported");
        assert_eq!(info.bytes_down, 6);
        assert!(!info.clean, "an aborted splice is not a clean close");
        assert_eq!(closed.lock().unwrap().len(), 1, "exactly one report");
    }
}
