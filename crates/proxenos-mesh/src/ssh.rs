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
//! Like the stoa and inference modules, this crate carries the WIRE only and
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
//! > policy to every connection kind would close presence, stoa, coord and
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

use std::net::SocketAddr;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, SystemTime};

use prost::Message;
use proxenos_ipc::{Candidate, IrohTransport, MeshConn, MeshId, MeshStream, MeshTransport};
use proxenos_mesh_cert::AuthorizedSet;
use tokio::sync::{mpsc, oneshot};

use crate::MeshCallError;
use crate::carrier::Gated;
use crate::coord::{FrameError, read_frame, write_frame};
use crate::supervisor::{ConnKey, Event, hex};
use crate::{CLOSE_SHUTDOWN, SSH_ALPN};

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

/// The accepting seat's decision frame — at most one per stream. Written for
/// an open frame the seat could read, from a peer the carrier check admits; a
/// peer it refuses gets none.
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
/// vocabulary, carried verbatim (the [`crate::stoa::StoaRefused`] discipline).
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
    /// I/O errors, a failed destination connect, and teardown mid-splice.
    ///
    /// Under OpenSSH `false` is STRUCTURAL, on this served row and on the
    /// dialed row alike: ssh ends a session by signal-killing its
    /// ProxyCommand, and the relay then drops its halves, so neither side
    /// sees EOF both ways on a session that worked (gortyn/phase-8 review
    /// W33; the ssh e2e baselines record it and never require it). So `clean`
    /// cannot tell a grant sweep's kill from a normal end. A sweep kill is
    /// distinguishable only in the daemon log (the mesh supervisor's
    /// `grant_revoked` reason, `revoked` when this seat itself is no longer a
    /// member, or `keyless(local)` when it has lost its capability key), not
    /// in this row.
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
/// **Fail-closed binding** (the [`crate::stoa::StoaHandler`] precedent): the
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
    /// set staleness. It must NOT admit by `covered_against`: see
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
    /// teardown triggers are revocation-by-omission, TTL expiry, membership
    /// loss, and a lost capability key at either end.
    ///
    /// `now` is the sweep's instant, the one its other clauses and its close
    /// labels read; the implementor judges at it and reads no clock of its
    /// own, so one instant decides a sweep.
    fn retains(&self, peer: MeshId, set: &AuthorizedSet, target_service: &str, now: u64) -> bool;

    /// Did the connection just made reach the service it was meant for? Asked once
    /// per admitted stream, after the connect to `destination` and before a byte
    /// is copied either way; `ours` is our own end's address. On `false` the
    /// connection is dropped unused and the stream ends; the connection to
    /// `peer` stands (`docs/future/0284`).
    ///
    /// The admission cannot answer it: on a shared machine another program can
    /// take the port between the admission's look and this connect. There is no
    /// default, so no implementor passes over the question in silence.
    async fn destination_confirmed(
        &self,
        peer: MeshId,
        destination: SocketAddr,
        ours: SocketAddr,
    ) -> bool;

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
/// Diverges from [`crate::stoa::serve_conn`]'s shape in exactly one way, and
/// for one reason: **each stream runs in its own task.** An admitted stream
/// SPLICES for the life of an ssh session (see the module docs), so a
/// sequential loop would let the first admitted stream block every later one
/// on the same connection. stoa and inference stay sequential because their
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
    handler: Gated<dyn SshHandler>,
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
                let tx = tx.clone();
                let conn = conn.clone();
                streams.spawn(async move {
                    serve_one_ssh_stream(stream, conn, key, handler, tx).await;
                });
            }
            // Reap finished streams so a long-lived connection does not
            // accumulate completed join handles.
            Some(_) = streams.join_next() => {}
        }
    }
}

/// The largest open frame that a seat reads, without its length prefix. An
/// honest one holds one service name.
const SSH_OPEN_MAX_LEN: u64 = 4_096;

/// One admission stream: open → decision → (splice | finish).
async fn serve_one_ssh_stream(
    stream: Box<dyn proxenos_ipc::MeshStream>,
    conn: Arc<dyn MeshConn>,
    key: ConnKey,
    handler: Gated<dyn SshHandler>,
    tx: mpsc::Sender<Event>,
) {
    let peer = conn.peer_id();
    let dialer_gone = stream.stopped_by_peer();
    let (mut rd, wr) = tokio::io::split(stream);
    // Every stream of a connection reads its open frame at once, so the frame
    // has a limit far below `read_frame`'s 4 MiB. `take` holds no bytes back:
    // what follows the frame is still in `rd` for the splice. `read_frame`
    // still sets aside what the length prefix claims until the read ends: as a
    // rule only address space on Linux and macOS, committed memory on Windows.
    let mut first = tokio::io::AsyncReadExt::take(&mut rd, 4 + SSH_OPEN_MAX_LEN);
    let open: SshOpenFrame = match tokio::time::timeout(FIRST_FRAME_TIMEOUT, read_frame(&mut first))
        .await
    {
        Ok(Ok(f)) => f,
        Ok(Err(e)) => {
            tracing::debug!(target: "mesh", peer = %hex(&peer), error = %e, "ssh open frame error");
            return;
        }
        Err(_) => {
            // iroh keeps a reachable connection alive below this protocol,
            // so its transport idle timeout cannot reclaim a stream whose
            // opener never sends the first frame. Finish only this stream:
            // a broken stream is not authority to close the connection.
            tracing::debug!(target: "mesh", peer = %hex(&peer), "ssh open frame timed out");
            return;
        }
    };
    // The set is snapshotted PER STREAM: authority is never cached across
    // streams, so a revocation that lands between two opens refuses the
    // second (the stoa/inference discipline). A refused carrier's stream ends
    // unanswered at EVERY grant posture: the handler, whose `audit` admits
    // what it denies, is never asked (`crate::carrier`).
    let Some(by) = handler.gate().admit("ssh stream") else {
        return;
    };
    // The dialer's stable name for the close report, resolved from the SAME
    // snapshot the admission is judged against (sole binding — an ambiguous
    // or missing binding records empty; the handler's own admit re-resolves
    // and refuses independently).
    let peer_device_uuid = by
        .set()
        .sole_device_uuid_of(&peer)
        .map(str::to_owned)
        .unwrap_or_default();
    let target_service = open.target_service.clone();
    let decision = handler
        .admit_stream(
            by,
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
            if let Err(e) = write_decision(rd, wr, &frame).await {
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
            let (rd, wr) = match write_decision(rd, wr, &frame).await {
                Ok(halves) => halves,
                Err(e) => {
                    tracing::debug!(target: "mesh", peer = %hex(&peer), error = %e, "ssh acceptance write error");
                    return;
                }
            };
            // Acceptance makes this stream reportable. Own the close guard
            // before the admission-registration wait so connection teardown
            // cannot abort a successfully accepted stream through the one
            // unguarded interval. A send failure or abort reports zero bytes,
            // non-clean; splice still cannot start until the send succeeds.
            let guard = CloseGuard {
                path_open: conn.path().path_kind,
                handler,
                conn,
                target_service: target_service.clone(),
                peer_device_uuid,
                bytes_up: Arc::new(AtomicU64::new(0)),
                bytes_down: Arc::new(AtomicU64::new(0)),
                started_at: SystemTime::now(),
                clean: false,
            };
            // Queue the admission BEFORE splicing. A full channel backpressures
            // this task until the loop makes room; a closed channel means the
            // supervisor is gone and refuses the splice (the guard still
            // reports the accepted stream). When the loop processes the event
            // it records the service and immediately rechecks the current
            // grant set, so an install wake that overtook this send cannot
            // leave the spliced stream unsweepable.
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
            // From here the stream is RAW — the decision frame above was the
            // last framed byte in either direction.
            splice(rd, wr, dialer_gone, destination, guard).await;
        }
    }
}

type StreamHalves = (
    tokio::io::ReadHalf<Box<dyn MeshStream>>,
    tokio::io::WriteHalf<Box<dyn MeshStream>>,
);

/// Write the decision, for at most [`FIRST_FRAME_TIMEOUT`], and hand the stream
/// back. One whose decision did not leave whole is RESET, not finished: the dialer
/// must not read half a frame as an end.
async fn write_decision(
    rd: tokio::io::ReadHalf<Box<dyn MeshStream>>,
    mut wr: tokio::io::WriteHalf<Box<dyn MeshStream>>,
    decision: &SshDecision,
) -> Result<StreamHalves, FrameError> {
    let written = tokio::time::timeout(FIRST_FRAME_TIMEOUT, write_frame(&mut wr, decision))
        .await
        .unwrap_or_else(|_| Err(std::io::Error::from(std::io::ErrorKind::TimedOut).into()));
    if let Err(e) = written {
        rd.unsplit(wr).reset();
        return Err(e);
    }
    Ok((rd, wr))
}

/// Milliseconds on the wall clock since `started_at`: what `duration_ms` of
/// `ssh.stream_closed` means at both ends. Not `Instant`, which leaves out the
/// time the host slept on Linux and macOS and counts it on Windows
/// (owed/release-readiness/t13/207). A clock set back past the start gives 0.
pub fn wall_ms(started_at: SystemTime) -> u64 {
    started_at
        .elapsed()
        .map_or(0, |d| u64::try_from(d.as_millis()).unwrap_or(u64::MAX))
}

/// The exactly-once close report: fires on `Drop`, which covers the normal
/// return, every error path, AND the serve loop aborting the stream task at
/// connection teardown — the sweep's kill must not lose the flow record.
struct CloseGuard {
    handler: Gated<dyn SshHandler>,
    conn: Arc<dyn MeshConn>,
    target_service: String,
    peer_device_uuid: String,
    bytes_up: Arc<AtomicU64>,
    bytes_down: Arc<AtomicU64>,
    started_at: SystemTime,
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
            duration_ms: wall_ms(self.started_at),
            path_kind: combine_path(self.path_open, path_close),
            clean: self.clean,
        };
        self.handler.stream_closed(info);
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

/// How long a splice goes on after its dialer has dropped the stream: time for a
/// destination that reads to take the last bytes and to close.
const DIALER_GONE_GRACE: Duration = Duration::from_secs(5);

/// The raw byte bridge: mesh stream ↔ the seat-local destination, both
/// directions, half-closes propagated, byte counts kept in the guard's
/// atomics so an abort still reports what actually moved.
///
/// Direction lifecycle: a direction ending in EOF (`Ok`) shuts down its write
/// side and the OTHER direction keeps running — `ssh` clients half-close
/// stdin while output is still draining. A direction ending in an ERROR stops
/// the whole splice: the peer or the destination is gone. Dropping both halves then
/// ends the stream for the dialer like any other end, and only the flow report says
/// that it was cut. The one exception is a dialer that has left, below.
/// `clean` is "both directions reached EOF".
///
/// `dialer_gone` ends it too. A destination that neither reads nor writes keeps
/// both pumps waiting, and what it has not read stays in the window that all
/// streams of this connection share (`future/0165`). A dialer whose own direction
/// had ended before it was cut has only this signal left to send. Its code tells
/// that cut, which ends the splice at once, from a dialer that only dropped the
/// stream. The host's own `ssh` does that at the end of every session, so both
/// pumps then have [`DIALER_GONE_GRACE`] to reach their end. What the destination
/// still writes in that time has no reader, and the write that finds this out ends
/// its own direction only. The rest is read, not counted, and thrown away: a socket
/// closed with bytes unread is reset, and the destination may lose the last ones sent
/// to it.
async fn splice(
    rd: tokio::io::ReadHalf<Box<dyn proxenos_ipc::MeshStream>>,
    mut wr: tokio::io::WriteHalf<Box<dyn proxenos_ipc::MeshStream>>,
    mut dialer_gone: std::pin::Pin<Box<dyn Future<Output = u64> + Send>>,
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
    // Before either pump starts, so a stranger on the port sees an empty
    // connection: no banner is sent to it and none of its bytes reach the peer.
    let confirmed = match tcp.local_addr() {
        Ok(ours) => guard.handler.destination_confirmed(destination, ours).await,
        Err(_) => false,
    };
    if !confirmed {
        return; // the handler says why; the guard reports clean = false, zero bytes
    }
    let (mut tcp_rd, tcp_wr) = tcp.into_split();
    let up = pump(rd, tcp_wr, guard.bytes_up.clone());
    let count = guard.bytes_down.clone();
    let down = async move {
        let ended = pump(&mut tcp_rd, &mut wr, count).await;
        // `wr` too: the stream must live until `dialer_gone` has been asked.
        ended.map_err(|broken| (broken, tcp_rd, wr))
    };
    tokio::pin!(up, down);
    let (mut up_done, mut down_done) = (false, false);
    let mut grace = None;
    let grace_after = |code: u64| {
        (code != u64::from(proxenos_ipc::STREAM_RESET_PROTOCOL_ERROR))
            .then(|| tokio::time::Instant::now() + DIALER_GONE_GRACE)
    };
    // The destination's side while nobody takes what it writes.
    let mut unheard = None;
    let mut lost = false;
    let clean = loop {
        if up_done && down_done && unheard.is_none() {
            break !lost;
        }
        tokio::select! {
            r = &mut up, if !up_done => {
                up_done = true;
                if r.is_err() {
                    break false;
                }
            }
            r = &mut down, if !down_done => {
                down_done = true;
                match r {
                    Ok(()) => {}
                    Err((Broken::Sink, rest, _wr)) => {
                        if grace.is_none() {
                            // The write can fail before the loop has seen the stop.
                            grace = tokio::select! {
                                biased;
                                code = &mut dialer_gone => grace_after(code),
                                () = std::future::ready(()) => None,
                            };
                        }
                        if grace.is_none() {
                            break false;
                        }
                        lost = true;
                        unheard = Some(rest);
                    }
                    Err((Broken::Source, ..)) => break false,
                }
            }
            r = async { tokio::io::copy(unheard.as_mut().unwrap(), &mut tokio::io::sink()).await },
                if unheard.is_some() =>
            {
                if r.is_err() {
                    break false;
                }
                unheard = None;
            }
            code = &mut dialer_gone, if grace.is_none() => {
                grace = grace_after(code);
                if grace.is_none() {
                    break false;
                }
            }
            () = tokio::time::sleep_until(grace.unwrap_or_else(tokio::time::Instant::now)),
                if grace.is_some() => break false,
        }
    };
    guard.clean = clean;
    // `guard` drops here: the one report, `clean` as computed.
}

/// The end of a [`pump`] that failed: the one it reads, or the one it writes.
enum Broken {
    Source,
    Sink,
}

/// One splice direction: read → count → write(+flush), EOF propagated as a
/// write-side shutdown. The count lands BEFORE the write so an abort
/// mid-write over-reports by at most one chunk rather than losing it —
/// flow-audit rounds up, never silently down.
async fn pump<R, W>(mut rd: R, mut wr: W, count: Arc<AtomicU64>) -> Result<(), Broken>
where
    R: tokio::io::AsyncRead + Unpin,
    W: tokio::io::AsyncWrite + Unpin,
{
    use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
    let mut buf = vec![0u8; SPLICE_BUF_BYTES];
    loop {
        let n = rd.read(&mut buf).await.map_err(|_| Broken::Source)?;
        if n == 0 {
            return wr.shutdown().await.map_err(|_| Broken::Sink);
        }
        count.fetch_add(n as u64, Ordering::Relaxed);
        wr.write_all(&buf[..n]).await.map_err(|_| Broken::Sink)?;
        // Interactive latency: a keystroke must not sit in a buffer waiting
        // for a full chunk (no-op on TCP, load-bearing on buffered writers).
        wr.flush().await.map_err(|_| Broken::Sink)?;
    }
}

// =============================================================================
// The dial plane (gortyn/2.1 P2-2)
// =============================================================================

/// Bound on each first protocol exchange, each by itself: the serving open-frame
/// read and the write of its decision, the fresh dial, the open of the dialer's
/// stream, and its open frame together with the decision (the inference leg's
/// parity). A wedged peer must not park either end. Module-local: inference's
/// constant is module-private by the same reasoning.
const FIRST_FRAME_TIMEOUT: Duration = Duration::from_secs(30);
// A dial under this bound must not outlast the accept side's handshake deadline;
// by relay to a seat it can (`SEAT_RELAYED_HANDSHAKE_DEADLINE`).
const _: () =
    assert!(FIRST_FRAME_TIMEOUT.as_nanos() <= proxenos_ipc::INBOUND_HANDSHAKE_DEADLINE.as_nanos());

/// How long a reused cached connection may stay SILENT before it is
/// treated as dead (owed/release-readiness/t13/12). After a network move a
/// cached connection whose paths died can still open a stream locally (QUIC
/// needs no round trip for that), and then nothing ever answers; without a
/// bound every dial waited out `FIRST_FRAME_TIMEOUT`, after the client's own
/// give-up, until QUIC's idle timeout closed the connection.
///
/// Silence, not slowness, is the test: at this bound the leg falls through
/// to a fresh dial ONLY if the connection has received nothing from its peer
/// since the exchange began ([`MeshConn::rx_datagrams`]). A connection that
/// has heard from its peer keeps waiting, up to `FIRST_FRAME_TIMEOUT` from
/// the start, and is never cut: a fall-through closes the cached connection
/// and with it every other ssh session riding it, and on a throttled relay
/// the fresh dial shares the same queue, so cutting a slow one gains nothing.
///
/// Why 10 s (the operator's ruling, rr-t13-12-4): a LIVE connection can be
/// silent too. On a rate-limited relay with a bulk transfer on another
/// connection to the same peer, its first receive after the open frame took
/// up to 7.6 s at 125 kB/s and 19.9 s at 50 kB/s (the
/// `relay_liveness` rig in `proxenos-agora`, 2026-10-29); idle, under
/// 100 ms. 10 s covers the 125 kB/s case and keeps a wedged connection's
/// recovery (the bound plus one fresh dial) inside the client's 30 s.
///
/// The agent leg (`ssh_agent::reuse`) runs its cached exchange under the same
/// test and the same bound (owed/release-readiness/t13/23), but for one step: a
/// connection that was heard and still opens no stream by
/// `FIRST_FRAME_TIMEOUT` is a miss there (rr-1015-review1-triage-1).
pub(crate) const CACHED_ANSWER_TIMEOUT: Duration = Duration::from_secs(10);

/// The dial leg's success payload: the RAW admitted stream (raw from byte 0
/// past the decision frame — proxd never terminates SSH, the caller pumps),
/// the target's pin material, and the connection's open-time path read (the
/// dialed flow row's path datum; the conn itself stays with the registry, so
/// this is the one path read the dialer's audit row gets).
pub struct SshDialed {
    /// The admitted stream, raw both ways.
    pub stream: Box<dyn MeshStream>,
    /// The target's sshd host public keys ([`SshAccepted::host_keys`]),
    /// non-empty by construction — an empty set refused pre-splice.
    pub host_keys: Vec<String>,
    /// The connection's `path()` read at handshake success.
    pub path_open: proxenos_ipc::PathKind,
    /// Whether the stream rode a connection to the peer that ALREADY
    /// existed (`true`: the registry's cached `WeDialed` conn) or a
    /// connection dialed for this request (`false`). Defined by the
    /// observable, not the mechanism: a stale-cache fall-through and a
    /// coalesced-loser dial both dialed, so both are `false`, and so is a
    /// request that waited for the peer's one shared dial — the dialed
    /// flow row's `dial_kind` datum (gortyn/2.3 P2-13).
    pub reused: bool,
}

/// What the dial leg hands back through the oneshot.
pub type SshDialReply = Result<SshDialed, MeshCallError>;

/// The leg of a request that was handed the loop's cached live `WeDialed` conn. It
/// answers the request, or on a miss sends it back to the loop as
/// `Event::SshDial` with that connection as `stale`: only the loop can put the
/// fresh dial in the peer's single flight, at the address and under the relay
/// ceiling as they are now (`crate::ssh_agent::reuse`, the same leg).
///
/// A connection whose stream open fails, or that stays SILENT through
/// `CACHED_ANSWER_TIMEOUT` (nothing received from its peer), is dying (or dead
/// after a network move) under us: a miss. One that was heard is never a miss
/// (`cached_exchange`). A decoded decision, a refusal included, is final.
///
/// `returned` says the request has been sent back once already. A second miss is its
/// answer, so every request ends. `waited` says it waited for another one's fresh dial.
/// Either way this connection came up after the request had come, not before.
/// `answered_from` goes back with the request ([`Event::SshDial`]).
#[allow(clippy::too_many_arguments)]
pub(crate) async fn reuse(
    conn: Arc<dyn MeshConn>,
    others: Vec<Arc<dyn MeshConn>>,
    returned: bool,
    waited: bool,
    answered_from: u64,
    peer_device_uuid: String,
    target_service: String,
    loop_tx: mpsc::Sender<Event>,
    reply: oneshot::Sender<SshDialReply>,
) {
    if let Some(answer) = cached_exchange(&*conn, &others, &target_service).await {
        let reused = !returned && !waited;
        let _ = reply.send(answer.map(|dialed| SshDialed { reused, ..dialed }));
        return;
    }
    if returned {
        let _ = reply.send(Err(MeshCallError::Unreachable(
            "a second cached ssh connection did not answer".into(),
        )));
        return;
    }
    let _ = loop_tx
        .send(Event::SshDial {
            peer_device_uuid,
            target_service,
            stale: Some(conn),
            waited_for: None,
            answered_from: Some(answered_from),
            reply,
        })
        .await;
}

/// The fresh dial leg — spawned by the supervisor loop (which resolved
/// membership and the dial address; NO mint — admission authority lives on
/// the target). Dials `proxenos/ssh/1` and funnels that
/// physical candidate back into the loop. The loop either registers it as
/// the canonical `ConnKind::Ssh` connection (membership/ceiling-sweep
/// covered, with insert-then-check against a mid-dial revocation) or selects
/// a concurrent winner. The leg then opens the bidi stream, runs the one-frame
/// open/decision handshake, and hands [`SshDialed`] to the caller's pump
/// through the oneshot.
///
/// `stale` is the connection this request already missed on, if any. It is handed on
/// to the registration: if it is STILL canonical the loop removes it before
/// installing the candidate; if another dial already replaced it, this leg joins
/// that newer winner instead. A dial that fails leaves it standing.
///
/// Returns why this leg got no stream, for the requests that wait for its dial.
/// `None`: it got one, or the supervisor has stopped.
#[allow(clippy::too_many_arguments)]
pub(crate) async fn dial(
    transport: Arc<IrohTransport>,
    peer: MeshId,
    relay_url: Option<String>,
    hints: Vec<SocketAddr>,
    stale: Option<Arc<dyn MeshConn>>,
    peer_device_uuid: String,
    target_service: String,
    loop_tx: mpsc::Sender<Event>,
    reply: oneshot::Sender<SshDialReply>,
) -> Option<String> {
    let dial = async {
        match &relay_url {
            Some(url) => transport.dial_with_relay(peer, url, &hints, SSH_ALPN).await,
            None => transport.dial(peer, &hints, SSH_ALPN).await,
        }
    };
    let conn = match tokio::time::timeout(FIRST_FRAME_TIMEOUT, dial).await {
        Ok(Ok(c)) => c,
        failed => {
            let why = match failed {
                Ok(Err(e)) => e.to_string(),
                _ => "dial timed out".into(),
            };
            let _ = reply.send(Err(MeshCallError::Unreachable(why.clone())));
            return Some(why);
        }
    };
    let conn = Arc::new(conn);
    // Register BEFORE first use (the inference leg's discipline): the sweep
    // must cover the stream's whole life. `register()`'s insert-then-check
    // tears down a revoked peer's fresh conn immediately, and then there is no
    // connection to open a stream on.
    match open_registered_stream(conn, stale, &peer_device_uuid, &loop_tx).await {
        Ok((registered_conn, stream)) => {
            let _ = reply.send(handshake(&*registered_conn, stream, &target_service).await);
            None
        }
        Err(e) => {
            let why = match &e {
                MeshCallError::Unreachable(why) => Some(why.clone()),
                _ => None,
            };
            let _ = reply.send(Err(e));
            why
        }
    }
    // The registry owns the selected connection (watcher + sweep). A losing
    // physical candidate is closed inside `open_registered_stream`, or by the
    // loop when the device has left this endpoint; a retained one deliberately
    // survives for later streams.
}

/// Funnel a fresh ssh connection through the supervisor's canonical cache
/// selection before any stream is opened. The acknowledgment is the ordering
/// boundary: a successful channel send only queues the event and says nothing
/// about whether a candidate was registered or an existing canonical was
/// selected. A racing candidate stays unused until that canonical proves it
/// can open; failure retries with exact stale-Arc evidence, while success
/// retires the candidate and returns the canonical stream.
pub(crate) async fn open_registered_stream(
    candidate: Arc<Candidate>,
    mut stale: Option<Arc<dyn MeshConn>>,
    peer_device_uuid: &str,
    loop_tx: &mpsc::Sender<Event>,
) -> Result<(Arc<dyn MeshConn>, Box<dyn MeshStream>), MeshCallError> {
    loop {
        let (registration_complete, registered) = oneshot::channel();
        if loop_tx
            .send(Event::SshOutbound {
                conn: candidate.clone(),
                peer_device_uuid: peer_device_uuid.to_owned(),
                stale: stale.take(),
                registered: registration_complete,
            })
            .await
            .is_err()
        {
            candidate.close(CLOSE_SHUTDOWN, b"shutdown");
            return Err(MeshCallError::SupervisorStopped);
        }
        let selected = tokio::select! {
            result = registered => match result {
                Ok(selected) => selected,
                Err(_) => {
                    candidate.close(CLOSE_SHUTDOWN, b"shutdown");
                    return Err(MeshCallError::SupervisorStopped);
                }
            },
            // `run()` closes the receiver before draining leaf tasks. Observe
            // that directly so a queued SshOutbound cannot make shutdown wait
            // for the drain timeout while this task waits on its undelivered ack.
            _ = loop_tx.closed() => {
                candidate.close(CLOSE_SHUTDOWN, b"shutdown");
                return Err(MeshCallError::SupervisorStopped);
            }
        };
        let Some(selected) = selected else {
            // The loop has dealt with the candidate: `register()` closed it, or it
            // is registered for the device that this endpoint has now. Keep the
            // dial leg from touching it, and classify the change of the list
            // as reachability rather than target refusal.
            return Err(MeshCallError::Unreachable(
                "the installed authorized set stopped admitting this connection for this device \
                 during ssh dial"
                    .into(),
            ));
        };

        // Bounded: a connection whose peer grants no stream credit would
        // otherwise park the caller here with no deadline at all (the agent
        // leg's F-56 bound, on this leg).
        let opened = tokio::select! {
            opened = tokio::time::timeout(FIRST_FRAME_TIMEOUT, selected.open_stream()) => {
                opened.unwrap_or_else(|_| Err(proxenos_ipc::MeshError::Stream("ssh stream open timed out".into())))
            }
            _ = loop_tx.closed() => {
                // `selected` is registry-owned and shutdown closes it there;
                // this unused candidate is not, so this leg must close it.
                if !candidate.is(&selected) {
                    candidate.close(CLOSE_SHUTDOWN, b"shutdown");
                }
                return Err(MeshCallError::SupervisorStopped);
            }
        };
        match opened {
            Ok(stream) => {
                if !candidate.is(&selected) {
                    // A competing cold dial won. Retire this never-registered
                    // physical candidate only after the canonical proved it
                    // can open the stream; until then it is the safe fallback.
                    candidate.close(CLOSE_SHUTDOWN, b"ssh-cache-coalesced");
                }
                return Ok((selected, stream));
            }
            Err(e) if candidate.is(&selected) => {
                // The connection was registered before this attempt, so its
                // watcher owns removal. There is no second unused candidate
                // to fall back to.
                return Err(MeshCallError::Unreachable(e.to_string()));
            }
            Err(_) => {
                // The canonical died after selection. Re-submit the still
                // unused candidate and name the exact failed Arc. The loop
                // replaces it only if it is still canonical; otherwise a
                // newer winner is selected and tried on the next iteration.
                stale = Some(selected);
            }
        }
    }
}

/// The dialer's half of the one-frame handshake on a FRESH connection:
/// write [`SshOpenFrame`] and read [`SshDecision`] under ONE
/// `FIRST_FRAME_TIMEOUT`, then [`decide`]. The cached path runs the same
/// exchange under its own bound ([`cached_exchange`]).
async fn handshake(
    conn: &dyn MeshConn,
    mut stream: Box<dyn MeshStream>,
    target_service: &str,
) -> SshDialReply {
    let open = SshOpenFrame {
        target_service: target_service.to_owned(),
    };
    // A target that stops reading parks the write as one that never answers
    // parks the read, so the write is under the deadline too.
    let exchanged = tokio::time::timeout(FIRST_FRAME_TIMEOUT, async {
        write_frame(&mut *stream, &open).await?;
        read_frame::<_, SshDecision>(&mut *stream).await
    })
    .await;
    let failure = match exchanged {
        Ok(Ok(decision)) => return decide(conn, stream, decision, false),
        Ok(Err(e)) => e.to_string(),
        Err(_) => "ssh decision timed out".into(),
    };
    // Every abandoned stream is RESET, as on the cached path, so the target
    // ends its half instead of holding an admission for a dialer that left.
    stream.reset();
    Err(MeshCallError::Unreachable(failure))
}

/// The cached path's exchange: open, write [`SshOpenFrame`], read
/// [`SshDecision`], each step under [`wait_heard`]. `None` is a cache miss:
/// the open failed, or the connection received nothing from its peer —
/// silence at [`CACHED_ANSWER_TIMEOUT`], or an exchange error while still
/// silent. `Some` is the caller's answer — a decision, or the failure of a
/// connection that HAS heard from its peer (an exchange error, or no answer
/// by `FIRST_FRAME_TIMEOUT`), which is NOT a stale connection and so is
/// never cut. A stream that was opened and abandoned is
/// RESET first, so the target ends its half instead of holding an admission
/// for a dialer that has gone.
///
/// `others` are the peer's other registered connections. Their receive count
/// is LOGGED beside this connection's at each decision, never decided on:
/// arm 2 of the t13/12 repro reads it to show whether a per-peer silence test
/// would also catch a wedged connection (rr-t13-12-4).
async fn cached_exchange(
    conn: &dyn MeshConn,
    others: &[Arc<dyn MeshConn>],
    target_service: &str,
) -> Option<SshDialReply> {
    let started = tokio::time::Instant::now();
    let others = Some(others);
    let heard = Heard::now(conn, others);
    let opened = wait_heard("ssh", conn, others, heard, started, conn.open_stream()).await;
    let mut stream = match opened {
        Waited::Done(Ok(stream)) => stream,
        Waited::Done(Err(_)) | Waited::Silent => return None,
        Waited::Unanswered => {
            return Some(Err(MeshCallError::Unreachable(
                "ssh stream open timed out".into(),
            )));
        }
    };
    let open = SshOpenFrame {
        target_service: target_service.to_owned(),
    };
    let exchanged = wait_heard("ssh", conn, others, heard, started, async {
        write_frame(&mut *stream, &open).await?;
        read_frame::<_, SshDecision>(&mut *stream).await
    })
    .await;
    match exchanged {
        Waited::Done(Ok(decision)) => Some(decide(conn, stream, decision, true)),
        // A stream error from a connection that has heard from its peer is
        // that STREAM's failure (a malformed frame, a reset), not evidence
        // the connection is dead: answer it, as the fresh path does, rather
        // than fall through and close every session riding the connection.
        // A CONNECTION_CLOSE or a stateless reset is itself a received
        // datagram, so a connection the peer just closed reads as heard: its
        // close is checked first, and a closed connection is a miss.
        Waited::Done(Err(e)) if conn.rx_datagrams() != heard.this && !is_closed(conn).await => {
            stream.reset();
            Some(Err(MeshCallError::Unreachable(e.to_string())))
        }
        Waited::Done(Err(_)) | Waited::Silent => {
            stream.reset();
            None
        }
        Waited::Unanswered => {
            stream.reset();
            Some(Err(MeshCallError::Unreachable(
                "ssh decision timed out".into(),
            )))
        }
    }
}

/// Whether `conn` has already closed — one poll of [`MeshConn::closed`],
/// never a wait (`timeout` polls the inner future before its deadline).
pub(crate) async fn is_closed(conn: &dyn MeshConn) -> bool {
    tokio::time::timeout(Duration::ZERO, conn.closed())
        .await
        .is_ok()
}

/// Receive counts at one moment: the cached connection's own, and the sum
/// over the peer's other registered connections, where the leg was given them.
#[derive(Clone, Copy)]
pub(crate) struct Heard {
    pub(crate) this: u64,
    others: Option<u64>,
}

impl Heard {
    pub(crate) fn now(conn: &dyn MeshConn, others: Option<&[Arc<dyn MeshConn>]>) -> Self {
        Self {
            this: conn.rx_datagrams(),
            others: others.map(|o| o.iter().map(|c| c.rx_datagrams()).sum()),
        }
    }
}

/// How a cached-path step ended under [`wait_heard`].
pub(crate) enum Waited<T> {
    Done(T),
    /// Nothing arrived from the peer by [`CACHED_ANSWER_TIMEOUT`]: dead.
    Silent,
    /// The peer was heard, yet the step did not finish by
    /// `FIRST_FRAME_TIMEOUT`: alive, unanswered.
    Unanswered,
}

/// Run one cached-path step: to [`CACHED_ANSWER_TIMEOUT`] from `started`,
/// then — only if the connection has received anything since `heard` was
/// read — on to `FIRST_FRAME_TIMEOUT` from `started`. The step's future is
/// kept across the two waits, never dropped and restarted, so a frame half
/// read at the first deadline is not lost.
///
/// `leg` names the caller in the two log lines. `others` is `None` for a leg
/// that was not given the peer's other connections: the lines then leave those
/// fields out, rather than print a count nobody took.
pub(crate) async fn wait_heard<F: std::future::Future>(
    leg: &str,
    conn: &dyn MeshConn,
    others: Option<&[Arc<dyn MeshConn>]>,
    heard: Heard,
    started: tokio::time::Instant,
    step: F,
) -> Waited<F::Output> {
    tokio::pin!(step);
    if let Ok(out) = tokio::time::timeout_at(started + CACHED_ANSWER_TIMEOUT, &mut step).await {
        return Waited::Done(out);
    }
    let now = Heard::now(conn, others);
    let path_kind = crate::supervisor::path_kind_str(conn.path().path_kind);
    if now.this == heard.this {
        tracing::info!(
            target: "mesh",
            peer = %hex(&conn.peer_id()),
            rx_datagrams = now.this,
            others = others.map(<[_]>::len),
            others_rx_before = heard.others,
            others_rx = now.others,
            path_kind,
            "{leg} cached connection silent at the cached bound; dialing fresh"
        );
        return Waited::Silent;
    }
    tracing::info!(
        target: "mesh",
        peer = %hex(&conn.peer_id()),
        rx_datagrams_before = heard.this,
        rx_datagrams = now.this,
        others = others.map(<[_]>::len),
        others_rx_before = heard.others,
        others_rx = now.others,
        path_kind,
        "{leg} cached connection slow but heard from its peer; waiting on it"
    );
    match tokio::time::timeout_at(started + FIRST_FRAME_TIMEOUT, &mut step).await {
        Ok(out) => Waited::Done(out),
        Err(_) => Waited::Unanswered,
    }
}

/// Map a decoded [`SshDecision`] to the leg's reply — shared by both paths,
/// so a cached decision is exactly as final as a fresh one. Only a
/// non-empty acceptance yields a stream. Every refusal outcome leaves the
/// CONNECTION standing (the serving side's own doctrine — teardown authority
/// is the sweep's, and no splice has begun):
///
/// - `Refused` carries the target's append-only reason VERBATIM
///   (future/0096) — the 2.2 door relays it unedited.
/// - `Accepted` with EMPTY `host_keys` is the version-skew fail-closed
///   refusal (gortyn/2.1 P2-4, dialer half): an old-binary target that
///   predates field 1 admits without pin material, and splicing anyway would
///   hand the 2.2 client an unpinnable session.
fn decide(
    conn: &dyn MeshConn,
    stream: Box<dyn MeshStream>,
    decision: SshDecision,
    reused: bool,
) -> SshDialReply {
    match decision.body {
        None => Err(MeshCallError::Protocol("empty ssh decision".into())),
        Some(ssh_decision::Body::Refused(r)) => Err(MeshCallError::Refused(r.reason)),
        Some(ssh_decision::Body::Accepted(a)) if a.host_keys.is_empty() => {
            Err(MeshCallError::Protocol(
                "ssh acceptance carried no host keys (version-skew fail-closed; upgrade the target)"
                    .into(),
            ))
        }
        Some(ssh_decision::Body::Accepted(a)) => Ok(SshDialed {
            path_open: conn.path().path_kind,
            stream,
            host_keys: a.host_keys,
            reused,
        }),
    }
}

/// The daemon-facing outbound ssh handle (gortyn/2.1 P2-2): a clonable
/// sender into the supervisor loop, obtained from
/// [`MeshSupervisor::ssh_client`](crate::MeshSupervisor::ssh_client) between
/// `start` and `run` — the [`crate::StoaClient`] pattern. The loop owns
/// membership + address resolution and the dial-leg spawn; the PUMP runs on
/// the caller's task (the supervisor loop never pumps ssh bytes, and proxd
/// never terminates SSH).
#[derive(Clone)]
pub struct SshClient {
    pub(crate) tx: mpsc::Sender<Event>,
}

/// The reply half of an ssh dial that has been successfully enqueued into the
/// supervisor loop. The split is load-bearing for cancellation ownership:
/// before this value exists, dropping [`SshClient::enqueue_open`] cancels a
/// backpressured send and no operation reaches the supervisor; afterward the
/// supervisor owns the dial, so a caller that needs cleanup for an orphaned
/// success can move this value into an independently-owned task.
#[must_use = "an enqueued ssh dial's reply must be awaited or deliberately abandoned"]
pub struct EnqueuedSshDial {
    reply: oneshot::Receiver<SshDialReply>,
}

impl EnqueuedSshDial {
    /// Wait for the supervisor-owned dial leg's result.
    pub async fn wait(self) -> SshDialReply {
        self.reply
            .await
            .map_err(|_| MeshCallError::SupervisorStopped)?
    }
}

impl SshClient {
    /// Enqueue one ssh open request and return its reply half. The channel send
    /// deliberately remains in the caller's future: cancellation while the
    /// loop is backpressured must cancel the operation, not detach a task that
    /// dials later. A successful return is the precise ownership boundary —
    /// the supervisor now owns `Event::SshDial` and may finish it even if the
    /// original caller disappears.
    pub async fn enqueue_open(
        &self,
        peer_device_uuid: String,
        target_service: String,
    ) -> Result<EnqueuedSshDial, MeshCallError> {
        let (reply, rx) = oneshot::channel();
        self.tx
            .send(Event::SshDial {
                peer_device_uuid,
                target_service,
                stale: None,
                waited_for: None,
                answered_from: None,
                reply,
            })
            .await
            .map_err(|_| MeshCallError::SupervisorStopped)?;
        Ok(EnqueuedSshDial { reply: rx })
    }

    /// Open one admitted ssh stream to `target_service` on
    /// `peer_device_uuid`, reusing a live outbound connection when the
    /// registry holds one. The returned stream is RAW from byte 0 — the
    /// caller pumps. The dialed connection registers in the supervisor
    /// (`ConnKind::Ssh`) so the membership/ceiling sweeps govern its life;
    /// it is never explicitly closed here. It is the peer's ONE cached
    /// canonical connection, which the next open reuses, so an idle one
    /// stays open — iroh's transport keepalive holds a reachable peer's
    /// connection past the QUIC idle timeout (the `inference` module docs) —
    /// bounded at one per peer, and deregisters via its watcher once it
    /// does close.
    pub async fn open(
        &self,
        peer_device_uuid: String,
        target_service: String,
    ) -> Result<SshDialed, MeshCallError> {
        self.enqueue_open(peer_device_uuid, target_service)
            .await?
            .wait()
            .await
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

        fn retains(
            &self,
            _peer: MeshId,
            _set: &AuthorizedSet,
            target_service: &str,
            _now: u64,
        ) -> bool {
            target_service == "ssh"
        }

        async fn destination_confirmed(&self, _: MeshId, _: SocketAddr, _: SocketAddr) -> bool {
            true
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

    /// The PRE-enqueue cancellation boundary: a full supervisor channel must
    /// keep the request in the caller's future. Poll it into backpressure,
    /// drop it, then free the slot — no detached sender may wake later and
    /// turn that canceled request into a real `Event::SshDial`.
    #[tokio::test]
    async fn a_canceled_backpressured_enqueue_never_reaches_the_supervisor() {
        let (tx, mut rx) = mpsc::channel(1);
        tx.send(Event::GrantSetInstalled)
            .await
            .expect("seed the one-slot channel");
        let client = SshClient { tx };

        {
            let enqueue = client.enqueue_open("peer-canceled".into(), "ssh".into());
            tokio::pin!(enqueue);
            tokio::select! {
                biased;
                _ = &mut enqueue => panic!("a full channel cannot accept the ssh dial"),
                () = std::future::ready(()) => {}
            }
        } // dropping the pending send is the caller cancellation

        assert!(
            matches!(rx.recv().await, Some(Event::GrantSetInstalled)),
            "the seed event occupied the only slot"
        );
        assert!(
            tokio::time::timeout(Duration::from_millis(100), rx.recv())
                .await
                .is_err(),
            "freeing the slot after cancellation must not wake a detached ssh dial"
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

    use proxenos_ipc::{
        AdmissionHook, CloseCause, IrohTransport, MeshConn, MeshError, MeshId, MeshStream,
        PathMetrics, PlainMeshStream,
    };
    use proxenos_mesh_cert::MeshRoot;
    use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
    use tokio::sync::mpsc;

    use std::sync::RwLock;

    use super::*;
    use crate::carrier::{Served, testing};
    use crate::supervisor::ConnKey;

    /// `serve_ssh_conn` as these tests call it: a handler and a set, which the
    /// supervisor joins as `Served::behind` does here.
    async fn serve_ssh_conn(
        conn: Arc<dyn MeshConn>,
        handler: Arc<dyn SshHandler>,
        authorized: Arc<RwLock<AuthorizedSet>>,
        key: ConnKey,
        tx: mpsc::Sender<Event>,
    ) {
        let handler = Served::new(handler).behind(testing::gate(key.peer, authorized));
        super::serve_ssh_conn(conn, handler, key, tx).await;
    }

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
        fn rx_datagrams(&self) -> u64 {
            0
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

    /// Every `(destination, ours)` that `destination_confirmed` was asked about.
    type Asked = Arc<Mutex<Vec<(SocketAddr, SocketAddr)>>>;

    /// A handler with fixed answers that records every connection it is asked
    /// about and every `stream_closed` report.
    struct Recording {
        admit: bool,
        destination: std::net::SocketAddr,
        confirm: bool,
        asked: Asked,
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
        fn retains(&self, _: MeshId, _: &AuthorizedSet, _: &str, _now: u64) -> bool {
            true
        }
        async fn destination_confirmed(
            &self,
            _: MeshId,
            destination: SocketAddr,
            ours: SocketAddr,
        ) -> bool {
            self.asked.lock().unwrap().push((destination, ours));
            self.confirm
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
        drive_confirming(admit, destination, true, Asked::default()).await
    }

    /// [`drive`], with the handler's answer about the connection it makes.
    async fn drive_confirming(
        admit: bool,
        destination: std::net::SocketAddr,
        confirm: bool,
        asked: Asked,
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
            streams: Mutex::new(vec![
                Box::new(PlainMeshStream::new(ours)) as Box<dyn MeshStream>
            ]),
            closes: closes.clone(),
        });
        let (tx, rx) = mpsc::channel(8);
        let key = ConnKey { peer: PEER, id: 1 };
        let task = tokio::spawn(serve_ssh_conn(
            conn,
            Arc::new(Recording {
                admit,
                destination,
                confirm,
                asked,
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
    async fn open_admitted<S>(theirs: &mut S) -> Vec<String>
    where
        S: tokio::io::AsyncRead + tokio::io::AsyncWrite + Unpin,
    {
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

    /// A peer that opens a bidi stream but never sends `SshOpenFrame` cannot
    /// hold one of the transport's finite concurrent-stream slots forever.
    /// The deadline reaps only that stream: a sibling still receives its
    /// refusal, the connection stands, and no never-admitted flow is reported.
    ///
    /// Paused time makes the production 30 s deadline deterministic. Removing
    /// the inner timeout leaves `silent` pending until the 31 s outer bound and
    /// fails this test, rather than turning the regression into a suite hang.
    #[tokio::test(start_paused = true)]
    async fn a_silent_opener_is_reaped_without_affecting_a_sibling_stream() {
        let (mut silent, silent_ours) = tokio::io::duplex(64 * 1024);
        let (mut sibling, sibling_ours) = tokio::io::duplex(64 * 1024);
        let closes = Arc::new(Mutex::new(Vec::new()));
        let closed = Arc::new(Mutex::new(Vec::new()));
        let conn = Arc::new(DuplexConn {
            // `accept_stream` pops: take the silent stream first, then prove
            // its pending read does not head-of-line-block this sibling.
            streams: Mutex::new(vec![
                Box::new(PlainMeshStream::new(sibling_ours)) as Box<dyn MeshStream>,
                Box::new(PlainMeshStream::new(silent_ours)) as Box<dyn MeshStream>,
            ]),
            closes: closes.clone(),
        });
        let (tx, mut rx) = mpsc::channel(8);
        let task = tokio::spawn(serve_ssh_conn(
            conn,
            Arc::new(Recording {
                admit: false,
                // Refusal never consults the destination.
                destination: ([127, 0, 0, 1], 22).into(),
                confirm: true,
                asked: Asked::default(),
                closed: closed.clone(),
            }),
            Arc::new(RwLock::new(AuthorizedSet::default())),
            ConnKey { peer: PEER, id: 1 },
            tx,
        ));

        write_frame(
            &mut sibling,
            &SshOpenFrame {
                target_service: "ssh".into(),
            },
        )
        .await
        .unwrap();
        let decision: SshDecision =
            tokio::time::timeout(Duration::from_secs(5), read_frame(&mut sibling))
                .await
                .expect("the silent opener does not block a sibling stream")
                .unwrap();
        assert_eq!(
            decision.body,
            Some(ssh_decision::Body::Refused(SshRefused {
                reason: "budget_exhausted".into(),
            }))
        );

        let mut byte = [0u8; 1];
        let n = tokio::time::timeout(
            FIRST_FRAME_TIMEOUT + Duration::from_secs(1),
            silent.read(&mut byte),
        )
        .await
        .expect("the silent stream is reaped at the first-frame deadline")
        .unwrap();
        assert_eq!(n, 0, "reaping drops the stream without a decision frame");
        assert!(
            closes.lock().unwrap().is_empty(),
            "a silent stream is not authority to close its connection"
        );
        assert!(
            closed.lock().unwrap().is_empty(),
            "neither silent nor refused streams were admitted"
        );
        assert!(rx.try_recv().is_err(), "no admission was recorded");
        assert!(!task.is_finished(), "the connection continues serving");
        task.abort();
    }

    /// A dialer that does not read its decision, a refusal or an acceptance, has its
    /// stream reset after [`FIRST_FRAME_TIMEOUT`]. The connection stands and goes on
    /// serving, and nothing is recorded: the sweep has no stream to know of and the
    /// flow report none to tell.
    #[tokio::test(start_paused = true)]
    async fn a_decision_that_nobody_reads_ends_its_stream_after_thirty_seconds() {
        for admit in [false, true] {
            // The open frame fits, a decision does not.
            let (mut theirs, ours) = tokio::io::duplex(16);
            let ours = PlainMeshStream::new(ours);
            let reset = ours.reset_observer();
            let closes = Arc::new(Mutex::new(Vec::new()));
            let closed = Arc::new(Mutex::new(Vec::new()));
            let conn = Arc::new(DuplexConn {
                streams: Mutex::new(vec![Box::new(ours) as Box<dyn MeshStream>]),
                closes: closes.clone(),
            });
            let (tx, mut rx) = mpsc::channel(8);
            let task = tokio::spawn(serve_ssh_conn(
                conn,
                Arc::new(Recording {
                    admit,
                    destination: ([127, 0, 0, 1], 22).into(),
                    confirm: true,
                    asked: Asked::default(),
                    closed: closed.clone(),
                }),
                Arc::new(RwLock::new(AuthorizedSet::default())),
                ConnKey { peer: PEER, id: 1 },
                tx,
            ));
            let open = SshOpenFrame {
                target_service: "ssh".into(),
            };
            write_frame(&mut theirs, &open).await.unwrap();

            let moment = Duration::from_millis(1);
            tokio::time::sleep(FIRST_FRAME_TIMEOUT - moment).await;
            assert!(!reset.load(Ordering::SeqCst), "admit={admit}: too soon");
            tokio::time::sleep(moment * 2).await;
            assert!(reset.load(Ordering::SeqCst), "admit={admit}");
            assert!(closes.lock().unwrap().is_empty(), "admit={admit}");
            assert!(!task.is_finished(), "admit={admit}");
            assert!(rx.try_recv().is_err(), "admit={admit}: recorded");
            assert!(closed.lock().unwrap().is_empty(), "admit={admit}");
            task.abort();
        }
    }

    /// An open frame of `len` bytes, its length prefix in front.
    async fn open_frame_of(len: u64) -> Vec<u8> {
        let open = SshOpenFrame {
            // Three bytes go to the field's tag and length.
            target_service: "s".repeat(usize::try_from(len).unwrap() - 3),
        };
        assert_eq!(open.encoded_len() as u64, len);
        let mut wire = Vec::new();
        write_frame(&mut wire, &open).await.unwrap();
        wire
    }

    /// The largest open frame is served, and bytes that arrive right behind it,
    /// in the same write, reach the destination: the limited read keeps none.
    #[tokio::test]
    async fn an_open_frame_at_the_limit_is_served_and_the_bytes_behind_it_are_spliced() {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let destination = listener.local_addr().unwrap();
        let (mut theirs, _rx, _closes, _closed, task) = drive(true, destination).await;
        let mut wire = open_frame_of(SSH_OPEN_MAX_LEN).await;
        wire.extend_from_slice(b"right behind");
        theirs.write_all(&wire).await.unwrap();

        let decision: SshDecision = bounded(read_frame(&mut theirs)).await.unwrap();
        assert!(
            matches!(decision.body, Some(ssh_decision::Body::Accepted(_))),
            "{decision:?}"
        );
        let (mut reached, _) = bounded(listener.accept()).await.unwrap();
        let mut got = [0u8; 12];
        bounded(reached.read_exact(&mut got)).await.unwrap();
        assert_eq!(&got, b"right behind");
        task.abort();
    }

    /// One byte more and the stream ends without a decision; a sibling is still
    /// answered, and the connection stands.
    #[tokio::test]
    async fn an_open_frame_over_the_limit_ends_only_its_own_stream() {
        let (mut large, large_ours) = tokio::io::duplex(64 * 1024);
        let (mut sibling, sibling_ours) = tokio::io::duplex(64 * 1024);
        let closes = Closes::default();
        let (tx, mut rx) = mpsc::channel(8);
        let task = tokio::spawn(serve_ssh_conn(
            Arc::new(DuplexConn {
                // `accept_stream` pops: the large one comes first.
                streams: Mutex::new(vec![
                    Box::new(PlainMeshStream::new(sibling_ours)) as Box<dyn MeshStream>,
                    Box::new(PlainMeshStream::new(large_ours)) as Box<dyn MeshStream>,
                ]),
                closes: closes.clone(),
            }),
            Arc::new(Recording {
                admit: false,
                // Refusal never consults the destination.
                destination: ([127, 0, 0, 1], 22).into(),
                confirm: true,
                asked: Asked::default(),
                closed: ClosedRecords::default(),
            }),
            Arc::new(RwLock::new(AuthorizedSet::default())),
            ConnKey { peer: PEER, id: 1 },
            tx,
        ));

        let wire = open_frame_of(SSH_OPEN_MAX_LEN + 1).await;
        large.write_all(&wire).await.unwrap();
        let mut answer = Vec::new();
        bounded(large.read_to_end(&mut answer)).await.unwrap();
        assert_eq!(answer, b"", "no decision for a frame over the limit");

        let open = SshOpenFrame {
            target_service: "ssh".into(),
        };
        write_frame(&mut sibling, &open).await.unwrap();
        let decision: SshDecision = bounded(read_frame(&mut sibling)).await.unwrap();
        assert!(
            matches!(decision.body, Some(ssh_decision::Body::Refused(_))),
            "{decision:?}"
        );
        assert!(closes.lock().unwrap().is_empty(), "the connection stands");
        assert!(rx.try_recv().is_err(), "no admission was recorded");
        assert!(!task.is_finished(), "and goes on serving");
        task.abort();
    }

    /// future/0284: an unconfirmed destination gets nothing. The dialer writes
    /// before the answer is there; the listener still reads an empty connection,
    /// and what it sends does not reach the dialer. One flow row, unclean, with
    /// zero bytes; the peer's connection stands. The handler was asked about the
    /// very connection the listener accepted.
    #[tokio::test]
    async fn an_unconfirmed_destination_gets_no_byte_and_leaves_the_connection_up() {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let destination = listener.local_addr().unwrap();
        let asked = Asked::default();
        let (mut theirs, _rx, closes, closed, task) =
            drive_confirming(true, destination, false, asked.clone()).await;
        open_admitted(&mut theirs).await;
        theirs.write_all(b"SSH-2.0-client\r\n").await.unwrap();

        let (mut stranger, accepted_from) = bounded(listener.accept()).await.unwrap();
        // It may be gone already: only what reaches the dialer counts.
        let _ = stranger.write_all(b"SSH-2.0-stranger\r\n").await;
        let mut seen = Vec::new();
        // A reset is an end too: what was read before it is what counts.
        let _ = bounded(stranger.read_to_end(&mut seen)).await;
        assert_eq!(seen, b"", "the stranger reads nothing of the dialer's");
        let mut answer = Vec::new();
        let _ = bounded(theirs.read_to_end(&mut answer)).await;
        assert_eq!(answer, b"", "the dialer reads nothing of the stranger's");

        let (_, row) = await_record(&closed).await;
        assert_eq!((row.bytes_up, row.bytes_down, row.clean), (0, 0, false));
        assert_eq!(closed.lock().unwrap().len(), 1, "one flow row");
        assert_eq!(
            *asked.lock().unwrap(),
            [(destination, accepted_from)],
            "asked once, about this connection"
        );
        assert!(closes.lock().unwrap().is_empty(), "the connection stands");
        assert!(!task.is_finished(), "and goes on serving");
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
            info.peer_device_uuid,
            testing::DEVICE_UUID,
            "the name the admitting set binds the dialer to"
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

    /// `duration_ms` of a close report for a stream admitted at `started_at`.
    fn reported_ms(started_at: SystemTime) -> u64 {
        let closed = ClosedRecords::default();
        let handler: Arc<dyn SshHandler> = Arc::new(Recording {
            admit: true,
            destination: ([127, 0, 0, 1], 22).into(),
            confirm: true,
            asked: Asked::default(),
            closed: closed.clone(),
        });
        let set = Arc::new(RwLock::new(AuthorizedSet::default()));
        drop(CloseGuard {
            handler: crate::carrier::Served::new(handler)
                .behind(crate::carrier::CarrierGate::new(PEER, set)),
            conn: Arc::new(DuplexConn {
                streams: Mutex::default(),
                closes: Closes::default(),
            }),
            target_service: "ssh".into(),
            peer_device_uuid: String::new(),
            bytes_up: Arc::default(),
            bytes_down: Arc::default(),
            started_at,
            path_open: PathMetrics::default().path_kind,
            clean: false,
        });
        let records = closed.lock().unwrap();
        assert_eq!(records.len(), 1, "exactly one report");
        records[0].1.duration_ms
    }

    /// A start an hour back that this process did not live through stands for
    /// an hour of host sleep (owed/release-readiness/t13/207).
    #[test]
    fn a_served_close_counts_wall_time_the_process_did_not_see() {
        let hour = Duration::from_secs(3600);
        let recorded = Duration::from_millis(reported_ms(SystemTime::now() - hour));
        assert!(
            (hour..hour + Duration::from_secs(60)).contains(&recorded),
            "{recorded:?}"
        );
        // The clock was set back while the stream was open.
        assert_eq!(reported_ms(SystemTime::now() + hour), 0);
    }

    /// Acceptance makes the stream reportable even while admission
    /// registration is backpressured. The full event channel parks the child
    /// before splice; tearing down the serving connection at that exact point
    /// must still emit one zero-byte, non-clean close record. Move the guard
    /// back below the send and this times out waiting for the record.
    #[tokio::test]
    async fn teardown_while_admission_registration_is_backpressured_still_reports() {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let destination = listener.local_addr().unwrap();
        let (mut theirs, ours) = tokio::io::duplex(64 * 1024);
        let closes = Arc::new(Mutex::new(Vec::new()));
        let closed = Arc::new(Mutex::new(Vec::new()));
        let conn = Arc::new(DuplexConn {
            streams: Mutex::new(vec![
                Box::new(PlainMeshStream::new(ours)) as Box<dyn MeshStream>
            ]),
            closes: closes.clone(),
        });
        let key = ConnKey { peer: PEER, id: 1 };
        let (tx, mut rx) = mpsc::channel(1);
        tx.try_send(Event::SshAdmitted {
            key,
            target_service: "occupies-channel".into(),
        })
        .unwrap();
        let task = tokio::spawn(serve_ssh_conn(
            conn,
            Arc::new(Recording {
                admit: true,
                destination,
                confirm: true,
                asked: Asked::default(),
                closed: closed.clone(),
            }),
            Arc::new(RwLock::new(AuthorizedSet::default())),
            key,
            tx,
        ));

        let host_keys = open_admitted(&mut theirs).await;
        assert_eq!(host_keys, vec![HOST_KEY.to_string()]);

        // The child is parked sending the real admission behind the sentinel.
        // Killing the parent drops its JoinSet and aborts that child exactly as
        // connection teardown does in production.
        task.abort();
        assert!(task.await.unwrap_err().is_cancelled());

        let (peer, info) = await_record(&closed).await;
        assert_eq!(peer, PEER);
        assert_eq!(info.target_service, "ssh");
        assert_eq!(info.bytes_up, 0);
        assert_eq!(info.bytes_down, 0);
        assert!(!info.clean, "registration-wait teardown is not clean");
        assert_eq!(closed.lock().unwrap().len(), 1, "exactly one report");
        assert!(closes.lock().unwrap().is_empty());

        match rx.try_recv().unwrap() {
            Event::SshAdmitted { target_service, .. } => {
                assert_eq!(target_service, "occupies-channel")
            }
            _ => panic!("the sentinel must remain at the head of the full channel"),
        }
        assert!(
            rx.try_recv().is_err(),
            "the parked admission never bypasses registration"
        );
        assert!(
            tokio::time::timeout(Duration::from_millis(100), listener.accept())
                .await
                .is_err(),
            "splice must not connect before admission registration"
        );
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

    /// A dialer's connection to a target that serves it through `serve_ssh_conn`,
    /// over two real endpoints: an in-memory stream has no stop to send.
    struct OverQuic {
        dialer: Arc<dyn MeshConn>,
        closed: ClosedRecords,
        _served: tokio::task::JoinHandle<()>,
        _events: mpsc::Receiver<Event>,
        _endpoints: [IrohTransport; 2],
    }

    impl OverQuic {
        async fn start(destination: SocketAddr) -> Self {
            let (ours, theirs) = (dial_tests::random_secret(), dial_tests::random_secret());
            let (id_ours, id_theirs) = (*ours.public().as_bytes(), *theirs.public().as_bytes());
            let set = dial_tests::two_member_set(&MeshRoot::generate(), id_ours, id_theirs);
            let set = Arc::new(RwLock::new(set));
            let bind = |secret| {
                IrohTransport::bind_local(
                    secret,
                    vec![SSH_ALPN.to_vec()],
                    AdmissionHook::new(set.clone()),
                )
            };
            let (ours, _) = bind(ours).await.unwrap();
            let (theirs, registrar) = bind(theirs).await.unwrap();
            let hints = theirs.bound_sockets();
            let (dialer, candidate) = bounded(async {
                tokio::join!(
                    ours.dial_for_test(id_theirs, &hints, SSH_ALPN),
                    theirs.accept()
                )
            })
            .await;
            let served = registrar.promote(&candidate.unwrap()).unwrap();
            let closed = ClosedRecords::default();
            let (tx, events) = mpsc::channel(64);
            let _served = tokio::spawn(serve_ssh_conn(
                served,
                Arc::new(Recording {
                    admit: true,
                    destination,
                    confirm: true,
                    asked: Asked::default(),
                    closed: closed.clone(),
                }),
                set,
                ConnKey {
                    peer: id_ours,
                    id: 1,
                },
                tx,
            ));
            Self {
                dialer: dialer.unwrap(),
                closed,
                _served,
                _events: events,
                _endpoints: [ours, theirs],
            }
        }

        /// An admitted stream, and the destination's end of its splice.
        async fn open(
            &self,
            listener: &tokio::net::TcpListener,
        ) -> (Box<dyn MeshStream>, tokio::net::TcpStream) {
            let mut stream = bounded(self.dialer.open_stream()).await.unwrap();
            bounded(open_admitted(&mut stream)).await;
            let (reached, _) = bounded(listener.accept()).await.unwrap();
            (stream, reached)
        }
    }

    /// `future/0165`: 32 streams whose destination reads nothing fill the window that
    /// the connection's other streams share, and one more stands still. Each has ended
    /// its own direction before it is cut, so no reset can reach the target any more:
    /// its splice ends because the dialer stops reading, and the other one goes on.
    /// 24 would be enough if each held all that a stream may; here each may miss the
    /// last eighth, the step in which noq announces a stream's new room.
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn a_target_lets_go_of_a_stream_whose_dialer_is_gone() {
        const FULL: usize = 32;
        const MORE: usize = 8 * 1024 * 1024;
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let quic = OverQuic::start(listener.local_addr().unwrap()).await;
        let (mut cut, mut unread) = (vec![], vec![]);
        for _ in 0..FULL {
            let (stream, reached) = quic.open(&listener).await;
            cut.push(stream);
            unread.push(reached);
        }
        let (mut other, mut reached) = quic.open(&listener).await;

        // Each writes until the other stream stands still, and not until it stalls
        // itself: a socket may take more later, and what that frees must be filled.
        let (full, _) = tokio::sync::watch::channel(false);
        let filled = cut.into_iter().map(|mut stream| {
            let mut full = full.subscribe();
            tokio::spawn(async move {
                let piece = vec![7u8; 64 * 1024];
                loop {
                    tokio::select! {
                        written = stream.write_all(&piece) => written.unwrap(),
                        _ = full.changed() => break,
                    }
                }
                stream.shutdown().await.unwrap();
                stream
            })
        });
        let filled: Vec<_> = filled.collect();
        // It stands still once a byte on it has not arrived after 2 s.
        tokio::time::timeout(Duration::from_secs(60), async {
            let mut got = [0u8];
            loop {
                let byte =
                    async { tokio::join!(other.write_all(&[5]), reached.read_exact(&mut got)) };
                let Ok((sent, read)) = tokio::time::timeout(Duration::from_secs(2), byte).await
                else {
                    break;
                };
                sent.and(read.map(|_| ())).unwrap();
            }
        })
        .await
        .expect("the full streams leave room for the other one");

        full.send_replace(true);
        let mut cut = vec![];
        for stream in filled {
            cut.push(bounded(stream).await.unwrap());
        }
        // Time for the acknowledgement of each end to reach the dialer.
        tokio::time::sleep(Duration::from_millis(500)).await;
        for mut stream in cut {
            stream.reset();
        }
        // Sooner than `DIALER_GONE_GRACE`, and before the other stream is asked: the
        // sockets of a splice that goes on may still take bytes and make room for it.
        tokio::time::timeout(Duration::from_secs(3), async {
            while quic.closed.lock().unwrap().len() < FULL {
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
        })
        .await
        .expect("the target holds on to streams whose dialer is gone");
        let asked = tokio::spawn(async move {
            other.write_all(&vec![5u8; MORE]).await.unwrap();
            other
        });
        let mut more = vec![0u8; MORE];
        tokio::time::timeout(Duration::from_secs(30), reached.read_exact(&mut more))
            .await
            .expect("the other stream has no room")
            .unwrap();
        assert!(more.iter().all(|byte| *byte == 5), "the bytes changed");
        let _other = asked.await.unwrap();
        let closed = quic.closed.lock().unwrap();
        assert_eq!(closed.len(), FULL, "the other stream runs on");
        assert!(closed.iter().all(|(_, info)| !info.clean));
        drop(unread);
    }

    /// The host's `ssh` ends every session like this: its last bytes, the end of its
    /// direction, and a stream that is dropped, which also tells the target to stop.
    /// Answers the destination's end of the splice, which has read nothing.
    async fn an_ordinary_end(
        quic: &OverQuic,
        listener: &tokio::net::TcpListener,
        last: &[u8],
    ) -> tokio::net::TcpStream {
        let (mut stream, reached) = quic.open(listener).await;
        bounded(stream.write_all(last)).await.unwrap();
        stream.shutdown().await.unwrap();
        drop(stream);
        // Time for the stop to reach the target.
        tokio::time::sleep(Duration::from_millis(500)).await;
        reached
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn a_dialer_that_ends_and_leaves_loses_no_byte_and_closes_clean() {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let quic = OverQuic::start(listener.local_addr().unwrap()).await;
        let last = vec![3u8; 1024 * 1024];
        let mut reached = an_ordinary_end(&quic, &listener, &last).await;

        let mut got = Vec::new();
        bounded(reached.read_to_end(&mut got)).await.unwrap();
        assert!(got == last, "{} of {} bytes arrived", got.len(), last.len());
        drop(reached);
        let (_, info) = await_record(&quic.closed).await;
        assert_eq!((info.bytes_up, info.clean), (last.len() as u64, true));
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn a_destination_that_never_reads_is_let_go_after_the_dialer_has_left() {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let quic = OverQuic::start(listener.local_addr().unwrap()).await;
        let last = vec![3u8; 1024 * 1024];
        let _reached = an_ordinary_end(&quic, &listener, &last).await;

        tokio::time::sleep(Duration::from_secs(2)).await;
        let early = quic.closed.lock().unwrap().len();
        assert_eq!(early, 0, "it had no time to read the last bytes");
        let (_, info) = await_record(&quic.closed).await;
        assert!(!info.clean);
    }

    /// An `sshd` also writes while it reads the last bytes, and nobody is left to take
    /// that: it costs the clean record, and none of the bytes on their way to it.
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn a_destination_that_writes_after_the_dialer_has_left_still_gets_every_byte() {
        const TAIL: usize = 16 * 1024;
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let quic = OverQuic::start(listener.local_addr().unwrap()).await;
        let last = vec![3u8; 1024 * 1024];
        let mut reached = an_ordinary_end(&quic, &listener, &last).await;

        // The first write finds the dialer gone, the second comes after that.
        for _ in 0..2 {
            bounded(reached.write_all(b"late")).await.unwrap();
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
        // The pause lets the splice hand over its last byte while the tail is unread:
        // a socket it closed then, with "late" unread, would be reset.
        let mut got = vec![0u8; last.len() - TAIL];
        let read = bounded(reached.read_exact(&mut got)).await;
        read.expect("the splice ended before the last bytes were read");
        tokio::time::sleep(Duration::from_millis(300)).await;
        let read = bounded(reached.read_to_end(&mut got)).await;
        read.expect("the splice closed its socket with bytes unread");
        assert!(got == last, "{} of {} bytes arrived", got.len(), last.len());
        drop(reached);
        let (_, info) = await_record(&quic.closed).await;
        assert_eq!((info.bytes_up, info.clean), (last.len() as u64, false));
    }

    /// The other side of it: a target whose own direction has ended, with all of it
    /// acknowledged, still delivers what the dialer sends after that.
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn a_destination_that_ends_first_still_gets_the_rest() {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let quic = OverQuic::start(listener.local_addr().unwrap()).await;
        let (mut stream, mut reached) = quic.open(&listener).await;
        reached.write_all(b"xyz").await.unwrap();
        reached.shutdown().await.unwrap();
        let mut answer = Vec::new();
        bounded(stream.read_to_end(&mut answer)).await.unwrap();
        assert_eq!(answer, b"xyz");
        // Time for the acknowledgement to reach the target, and more than a target
        // gives a dialer that has left: this one has not.
        tokio::time::sleep(DIALER_GONE_GRACE + Duration::from_millis(500)).await;

        stream.write_all(b"the rest").await.unwrap();
        stream.shutdown().await.unwrap();
        let mut got = Vec::new();
        bounded(reached.read_to_end(&mut got)).await.unwrap();
        assert_eq!(got, b"the rest");
        let (_, info) = await_record(&quic.closed).await;
        assert_eq!((info.bytes_up, info.bytes_down, info.clean), (8, 3, true));
    }
}

#[cfg(test)]
mod dial_tests {
    use std::sync::{Arc, Mutex, RwLock};
    use std::time::Duration;

    use proxenos_ipc::{
        AdmissionHook, CloseCause, IrohTransport, MeshConn, MeshError, MeshId, MeshStream,
        MeshTransport, PathMetrics, PlainMeshStream,
    };
    use proxenos_mesh_cert::{
        AuthorizedSet, CertPayload, MeshRoot, SignedSnapshot, VerifierPolicy,
    };
    use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
    use tokio::sync::{mpsc, oneshot};

    use super::*;
    use crate::MeshCallError;

    const HOST_KEY: &str = "ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIFakeFakeFake";
    /// Generous outer bound for dial-completing awaits (the supervisor
    /// tests' ~20x multiplier discipline).
    const PATIENCE: Duration = Duration::from_secs(15);
    /// The supervisor tests' `CloseRecord` shape, restated locally.
    type Closes = Arc<Mutex<Vec<(u32, Vec<u8>)>>>;

    pub(super) fn random_secret() -> iroh::SecretKey {
        let mut seed = [0u8; 32];
        rand_core::RngCore::fill_bytes(&mut rand_core::OsRng, &mut seed);
        iroh::SecretKey::from_bytes(&seed)
    }

    fn member_payload(id: [u8; 32], device: &str) -> CertPayload {
        CertPayload {
            endpoint_id: id.to_vec(),
            device_uuid: device.to_string(),
            user_id: "u".to_string(),
            role: "member".to_string(),
            chain_depth: 1,
            allowed_routes: vec![],
            not_after_unix: crate::supervisor::now_unix() + 30 * 86_400,
            format_version: 0, // stamped by mint
            // Keyed: the keyless rule (coordinator-roles part 1) refuses a member
            // with an empty slot on every protocol but coordination.
            capability_pubkey: proxenos_mesh_cert::CapabilityKey::generate()
                .public_bytes()
                .to_vec(),
            transport_key_kind: 0, // stamped by mint
            not_before_unix: 0,
            key_provenance: 0,       // stamped by mint
            issuer_key_sec1: vec![], // stamped by mint
        }
    }

    /// A two-member set over one dev root (the dial-side membership gate
    /// applies symmetrically, so BOTH transports' hooks verify it).
    pub(super) fn two_member_set(root: &MeshRoot, a: MeshId, b: MeshId) -> AuthorizedSet {
        let certs = vec![
            root.mint(member_payload(a, "00000000-0000-4000-8000-0000000000aa"))
                .unwrap(),
            root.mint(member_payload(b, "00000000-0000-4000-8000-0000000000bb"))
                .unwrap(),
        ];
        let snap = root.sign_snapshot(1, &certs, &[]).unwrap().encode_to_vec();
        AuthorizedSet::from_snapshot(
            &SignedSnapshot::decode(snap.as_slice()).unwrap(),
            &root.root_public_sec1(),
            crate::supervisor::now_unix(),
            VerifierPolicy::AllowDevSoftware,
        )
        .unwrap()
    }

    /// A transport the cached-path tests never actually dial through: bound
    /// local with an empty admission set. `dial()` requires one; a mutant
    /// that fresh-dials through it wedges into `FIRST_FRAME_TIMEOUT` and
    /// fails the test's bound.
    async fn inert_transport() -> Arc<IrohTransport> {
        Arc::new(
            IrohTransport::bind_local(
                random_secret(),
                vec![SSH_ALPN.to_vec()],
                AdmissionHook::new(Arc::new(RwLock::new(AuthorizedSet::default()))),
            )
            .await
            .unwrap()
            .0,
        )
    }

    /// A `MeshConn` whose `open_stream` hands out pre-seeded in-memory
    /// streams — the cached-conn shape from the DIALER's side (the serving
    /// rig's `DuplexConn` pops from `accept_stream` instead). Empty = a
    /// dying conn: `open_stream` errs, the fall-through trigger. Records
    /// closes.
    struct DialerConn {
        streams: Mutex<Vec<Box<dyn MeshStream>>>,
        closes: Closes,
        /// What `rx_datagrams` reports; a test bumps it to say "heard".
        rx: std::sync::atomic::AtomicU64,
        /// Once set, `closed()` resolves at once (the peer closed the conn).
        peer_closed: std::sync::atomic::AtomicBool,
    }

    impl DialerConn {
        fn new(streams: Vec<Box<dyn MeshStream>>) -> (Arc<Self>, Closes) {
            let closes = Arc::new(Mutex::new(Vec::new()));
            (
                Arc::new(Self {
                    streams: Mutex::new(streams),
                    closes: closes.clone(),
                    rx: std::sync::atomic::AtomicU64::new(0),
                    peer_closed: std::sync::atomic::AtomicBool::new(false),
                }),
                closes,
            )
        }
    }

    #[async_trait::async_trait]
    impl MeshConn for DialerConn {
        fn peer_id(&self) -> MeshId {
            [9u8; 32]
        }
        fn alpn(&self) -> Vec<u8> {
            SSH_ALPN.to_vec()
        }
        fn path(&self) -> PathMetrics {
            PathMetrics::default()
        }
        fn rx_datagrams(&self) -> u64 {
            self.rx.load(Ordering::SeqCst)
        }
        async fn open_stream(&self) -> Result<Box<dyn MeshStream>, MeshError> {
            // Guard dropped before any await (Send-future discipline).
            let next = self.streams.lock().unwrap().pop();
            next.ok_or_else(|| MeshError::Stream("seeded streams exhausted".into()))
        }
        async fn accept_stream(&self) -> Result<Box<dyn MeshStream>, MeshError> {
            std::future::pending().await
        }
        fn close(&self, code: u32, reason: &[u8]) {
            self.closes.lock().unwrap().push((code, reason.to_vec()));
        }
        async fn closed(&self) -> CloseCause {
            if self.peer_closed.load(Ordering::SeqCst) {
                return CloseCause::Peer {
                    code: 0,
                    reason: b"closed".to_vec(),
                };
            }
            std::future::pending().await
        }
    }

    /// The completion acknowledgment, not the channel enqueue, is the
    /// register-before-first-use boundary. Holding that acknowledgment must
    /// leave the seeded stream untouched; a mutant that opens immediately
    /// after `send()` pops it before the assertion and is convicted without
    /// relying on scheduler timing.
    #[tokio::test]
    async fn a_fresh_stream_stays_unopened_until_registration_completes() {
        let (_theirs, ours) = tokio::io::duplex(64);
        let (conn, _closes) = DialerConn::new(vec![
            Box::new(PlainMeshStream::new(ours)) as Box<dyn MeshStream>
        ]);
        let (loop_tx, mut loop_rx) = mpsc::channel(1);
        let conn_for_open: Arc<dyn MeshConn> = conn.clone();
        let acknowledged = conn_for_open.clone();
        let open = tokio::spawn(async move {
            open_registered_stream(
                crate::outbound::dialed(conn_for_open),
                None,
                "the-peer",
                &loop_tx,
            )
            .await
        });

        let event = tokio::time::timeout(PATIENCE, loop_rx.recv())
            .await
            .expect("the registration event is queued within the bound")
            .expect("the registration channel stays open");
        let Event::SshOutbound { registered, .. } = event else {
            panic!("expected SshOutbound");
        };
        assert_eq!(
            conn.streams.lock().unwrap().len(),
            1,
            "no stream opens while registration is merely queued"
        );
        assert!(
            !open.is_finished(),
            "the fresh-open task remains parked on registration completion"
        );

        assert!(registered.send(Some(acknowledged)).is_ok());
        let (_registered_conn, stream) = tokio::time::timeout(PATIENCE, open)
            .await
            .expect("the acknowledged open completes within the bound")
            .unwrap()
            .expect("a retained connection opens its first stream");
        assert!(
            conn.streams.lock().unwrap().is_empty(),
            "the stream opens only after the positive acknowledgment"
        );
        drop(stream);
    }

    /// Rejection is also a completed registration outcome: `register()` has
    /// already removed and closed the fresh connection, so the dial leg must
    /// refuse without attempting a stream on it.
    #[tokio::test]
    async fn a_rejected_fresh_registration_never_opens_a_stream() {
        let (_theirs, ours) = tokio::io::duplex(64);
        let (conn, _closes) = DialerConn::new(vec![
            Box::new(PlainMeshStream::new(ours)) as Box<dyn MeshStream>
        ]);
        let (loop_tx, mut loop_rx) = mpsc::channel(1);
        let conn_for_open: Arc<dyn MeshConn> = conn.clone();
        let open = tokio::spawn(async move {
            open_registered_stream(
                crate::outbound::dialed(conn_for_open),
                None,
                "the-peer",
                &loop_tx,
            )
            .await
        });
        let event = loop_rx.recv().await.unwrap();
        let Event::SshOutbound { registered, .. } = event else {
            panic!("expected SshOutbound");
        };

        assert!(registered.send(None).is_ok());
        let outcome = tokio::time::timeout(PATIENCE, open)
            .await
            .expect("the rejected open completes within the bound")
            .unwrap();
        assert!(
            matches!(outcome, Err(MeshCallError::Unreachable(_))),
            "registration rejection is an unreachable peer, never a raw stream"
        );
        assert_eq!(
            conn.streams.lock().unwrap().len(),
            1,
            "a rejected connection's stream is never opened"
        );
    }

    /// A REGISTERED candidate whose own `open_stream` fails is terminal:
    /// there is no second unused candidate to fall back to, so the leg
    /// returns `Unreachable` without re-submitting itself. A mutant that
    /// drops the self-identity guard on the failure arm re-enters the loop
    /// with itself as its own stale evidence, terminating and re-registering
    /// its dead connection forever — under it, this pin sees a second
    /// `SshOutbound` and the open never resolves inside the bound.
    #[tokio::test]
    async fn a_registered_candidates_own_open_failure_is_terminal_not_a_retry() {
        let (conn, closes) = DialerConn::new(vec![]);
        let (loop_tx, mut loop_rx) = mpsc::channel(2);
        let conn_for_open: Arc<dyn MeshConn> = conn.clone();
        let open = tokio::spawn(async move {
            open_registered_stream(
                crate::outbound::dialed(conn_for_open),
                None,
                "the-peer",
                &loop_tx,
            )
            .await
        });
        let event = tokio::time::timeout(PATIENCE, loop_rx.recv())
            .await
            .expect("the registration event is queued within the bound")
            .expect("the registration channel stays open");
        let Event::SshOutbound { registered, .. } = event else {
            panic!("expected SshOutbound");
        };
        assert!(registered.send(Some(conn)).is_ok());

        let outcome = tokio::time::timeout(PATIENCE, open)
            .await
            .expect("the failed open resolves within the bound")
            .unwrap();
        assert!(
            matches!(outcome, Err(MeshCallError::Unreachable(_))),
            "a registered candidate's own open failure is unreachable, never a retry"
        );
        assert!(
            loop_rx.try_recv().is_err(),
            "no second SshOutbound: the leg never re-submits itself as stale evidence"
        );
        assert!(
            closes.lock().unwrap().is_empty(),
            "the registered connection is watcher-owned; the leg never closes it"
        );
    }

    /// A `MeshConn` whose `open_stream` never completes: a peer that grants
    /// no stream credit. `rx` is what `rx_datagrams` reports.
    #[derive(Default)]
    struct WedgedConn {
        rx: std::sync::atomic::AtomicU64,
    }

    #[async_trait::async_trait]
    impl MeshConn for WedgedConn {
        fn peer_id(&self) -> MeshId {
            [9u8; 32]
        }
        fn alpn(&self) -> Vec<u8> {
            SSH_ALPN.to_vec()
        }
        fn path(&self) -> PathMetrics {
            PathMetrics::default()
        }
        fn rx_datagrams(&self) -> u64 {
            self.rx.load(Ordering::SeqCst)
        }
        async fn open_stream(&self) -> Result<Box<dyn MeshStream>, MeshError> {
            std::future::pending().await
        }
        async fn accept_stream(&self) -> Result<Box<dyn MeshStream>, MeshError> {
            std::future::pending().await
        }
        fn close(&self, _code: u32, _reason: &[u8]) {}
        async fn closed(&self) -> CloseCause {
            std::future::pending().await
        }
    }

    /// The agent leg's F-56 twin: a registered candidate whose
    /// `open_stream` never completes ends the leg `Unreachable` at the
    /// first-frame deadline rather than parking the caller forever.
    #[tokio::test(start_paused = true)]
    async fn a_wedged_stream_open_on_a_registered_ssh_candidate_times_out() {
        let candidate: Arc<dyn MeshConn> = Arc::new(WedgedConn::default());
        let (loop_tx, mut loop_rx) = mpsc::channel(1);
        let open = {
            let candidate = candidate.clone();
            tokio::spawn(async move {
                open_registered_stream(
                    crate::outbound::dialed(candidate),
                    None,
                    "the-peer",
                    &loop_tx,
                )
                .await
            })
        };
        let Some(Event::SshOutbound { registered, .. }) = loop_rx.recv().await else {
            panic!("expected SshOutbound");
        };
        let started = tokio::time::Instant::now();
        assert!(registered.send(Some(candidate)).is_ok());
        let outcome = tokio::time::timeout(FIRST_FRAME_TIMEOUT * 2, open)
            .await
            .expect("no deadline fired on the wedged open")
            .unwrap();
        assert!(
            matches!(&outcome, Err(MeshCallError::Unreachable(m)) if m.contains("timed out")),
            "got {:?}",
            outcome.map(|_| ())
        );
        assert_eq!(started.elapsed(), FIRST_FRAME_TIMEOUT);
    }

    /// A CACHED conn whose stream open never completes is bounded like
    /// the rest of the cached exchange: silent, it falls through at exactly
    /// `CACHED_ANSWER_TIMEOUT` (the inert transport's `mesh dial` error);
    /// heard, it ends at `FIRST_FRAME_TIMEOUT` with "ssh stream open timed
    /// out" and no fall-through.
    #[tokio::test(start_paused = true)]
    async fn a_cached_conn_whose_open_never_completes_is_bounded() {
        for (case, heard, expected, message) in [
            ("silent", false, CACHED_ANSWER_TIMEOUT, "mesh dial"),
            (
                "heard",
                true,
                FIRST_FRAME_TIMEOUT,
                "ssh stream open timed out",
            ),
        ] {
            let conn = Arc::new(WedgedConn::default());
            if heard {
                let conn = conn.clone();
                tokio::spawn(async move {
                    tokio::time::sleep(Duration::from_secs(1)).await;
                    conn.rx.fetch_add(1, Ordering::SeqCst);
                });
            }
            let (loop_tx, mut loop_rx) = mpsc::channel(8);
            let (reply, rx) = oneshot::channel();
            let started = tokio::time::Instant::now();
            let leg = tokio::spawn(dial_through_cache(
                inert_transport().await,
                [7u8; 32],
                None,
                vec![],
                Some(conn),
                vec![],
                "ssh".into(),
                loop_tx,
                reply,
            ));
            let answer = tokio::time::timeout(FIRST_FRAME_TIMEOUT * 3, rx)
                .await
                .expect("the leg answers")
                .unwrap();
            assert_eq!(started.elapsed(), expected, "{case}: the moment");
            assert!(
                matches!(&answer, Err(MeshCallError::Unreachable(m)) if m.starts_with(message)),
                "{case}: got {:?}",
                answer.map(|_| ())
            );
            assert!(loop_rx.try_recv().is_err(), "{case}: nothing registered");
            leg.abort();
        }
    }

    /// An exchange ERROR on a cached conn that has heard from its peer is
    /// that stream's failure, answered as-is — never a fall-through that
    /// would close the connection and every session riding it. (Silent, the
    /// same error falls through: `a_cached_conn_without_a_decision_…`'s eof
    /// case.)
    #[tokio::test(start_paused = true)]
    async fn a_stream_error_on_a_heard_cached_conn_is_answered_not_a_fall_through() {
        let (mut theirs, ours) = tokio::io::duplex(64 * 1024);
        let ours = PlainMeshStream::new(ours);
        let reset = ours.reset_observer();
        let (conn, closes) = DialerConn::new(vec![Box::new(ours) as Box<dyn MeshStream>]);
        let heard = conn.clone();
        // The far end: heard at once, then a garbage length prefix.
        let served = tokio::spawn(async move {
            let _: SshOpenFrame = read_frame(&mut theirs).await.unwrap();
            heard.rx.fetch_add(1, Ordering::SeqCst);
            theirs.write_all(&[0xff; 8]).await.unwrap();
            theirs
        });
        let (loop_tx, mut loop_rx) = mpsc::channel(8);
        let (reply, rx) = oneshot::channel();
        let leg = tokio::spawn(dial_through_cache(
            inert_transport().await,
            [7u8; 32],
            None,
            vec![],
            Some(conn),
            vec![],
            "ssh".into(),
            loop_tx,
            reply,
        ));
        let answer = tokio::time::timeout(FIRST_FRAME_TIMEOUT * 2, rx)
            .await
            .expect("the leg answers")
            .unwrap();
        assert!(
            matches!(&answer, Err(MeshCallError::Unreachable(m)) if !m.starts_with("mesh dial")),
            "a heard conn's stream error is answered, got {:?}",
            answer.map(|_| ())
        );
        assert!(reset.load(Ordering::SeqCst), "the failed stream is reset");
        assert!(
            loop_rx.try_recv().is_err(),
            "no SshOutbound: no fall-through"
        );
        assert!(closes.lock().unwrap().is_empty());
        let _theirs = served.await.unwrap();
        leg.await.unwrap();
    }

    /// A peer that CLOSES the cached conn mid-exchange is heard (its
    /// CONNECTION_CLOSE is a datagram), yet the connection is dead, not one
    /// stream: the leg falls through to a fresh dial (here the inert
    /// transport's `mesh dial` error) rather than answer the stream error.
    #[tokio::test(start_paused = true)]
    async fn a_cached_conn_the_peer_closed_falls_through_although_heard() {
        let (mut theirs, ours) = tokio::io::duplex(64 * 1024);
        let (conn, _closes) = DialerConn::new(vec![
            Box::new(PlainMeshStream::new(ours)) as Box<dyn MeshStream>
        ]);
        let peer = conn.clone();
        let served = tokio::spawn(async move {
            let _: SshOpenFrame = read_frame(&mut theirs).await.unwrap();
            peer.rx.fetch_add(1, Ordering::SeqCst);
            peer.peer_closed.store(true, Ordering::SeqCst);
            drop(theirs);
        });
        let (loop_tx, _loop_rx) = mpsc::channel(8);
        let (reply, rx) = oneshot::channel();
        let leg = tokio::spawn(dial_through_cache(
            inert_transport().await,
            [7u8; 32],
            None,
            vec![],
            Some(conn),
            vec![],
            "ssh".into(),
            loop_tx,
            reply,
        ));
        let answer = tokio::time::timeout(FIRST_FRAME_TIMEOUT * 2, rx)
            .await
            .expect("the leg answers")
            .unwrap();
        assert!(
            matches!(&answer, Err(MeshCallError::Unreachable(m)) if m.starts_with("mesh dial")),
            "a closed cached conn must fall through, got {:?}",
            answer.map(|_| ())
        );
        served.await.unwrap();
        leg.abort();
    }

    /// The FRESH path resets a stream it abandons, like the cached path:
    /// a decision that never comes ends at `FIRST_FRAME_TIMEOUT` with the
    /// stream reset, so the target does not hold an admission for a dialer
    /// that left.
    #[tokio::test(start_paused = true)]
    async fn the_fresh_handshake_resets_a_stream_whose_decision_never_comes() {
        let (theirs, ours) = tokio::io::duplex(64 * 1024);
        let ours = PlainMeshStream::new(ours);
        let reset = ours.reset_observer();
        let (conn, _closes) = DialerConn::new(vec![]);
        let started = tokio::time::Instant::now();
        let answer = handshake(&*conn, Box::new(ours), "ssh").await;
        assert_eq!(started.elapsed(), FIRST_FRAME_TIMEOUT);
        assert!(
            matches!(&answer, Err(MeshCallError::Unreachable(m)) if m == "ssh decision timed out"),
            "got {:?}",
            answer.map(|_| ())
        );
        assert!(
            reset.load(Ordering::SeqCst),
            "the abandoned stream is reset"
        );
        drop(theirs);
    }

    /// One deadline holds for the open frame and the decision together: a target
    /// that never reads the frame, and one that takes 10 s to read it and then
    /// says nothing, are both given up after 30 s, their stream reset and the
    /// connection left standing.
    #[tokio::test(start_paused = true)]
    async fn the_fresh_handshake_has_one_deadline_for_its_write_and_its_read() {
        for reads_after in [None, Some(Duration::from_secs(10))] {
            // Only the length prefix fits, so the write waits for the target.
            let (mut theirs, ours) = tokio::io::duplex(4);
            let ours = PlainMeshStream::new(ours);
            let reset = ours.reset_observer();
            let target = tokio::spawn(async move {
                if let Some(wait) = reads_after {
                    tokio::time::sleep(wait).await;
                    read_frame::<_, SshOpenFrame>(&mut theirs).await.unwrap();
                }
                std::future::pending::<()>().await;
                drop(theirs);
            });
            let (conn, closes) = DialerConn::new(vec![]);
            let started = tokio::time::Instant::now();
            let answer = tokio::time::timeout(
                FIRST_FRAME_TIMEOUT * 2,
                handshake(&*conn, Box::new(ours), "ssh"),
            )
            .await
            .unwrap_or_else(|_| panic!("reads_after={reads_after:?}: no deadline"));
            assert_eq!(started.elapsed(), FIRST_FRAME_TIMEOUT, "{reads_after:?}");
            assert!(
                matches!(&answer, Err(MeshCallError::Unreachable(m)) if m == "ssh decision timed out"),
                "reads_after={reads_after:?}: {:?}",
                answer.map(|_| ())
            );
            assert!(reset.load(Ordering::SeqCst), "{reads_after:?}");
            assert!(closes.lock().unwrap().is_empty(), "{reads_after:?}");
            target.abort();
        }
    }

    /// Supervisor shutdown can win with `SshOutbound` still queued. Closing
    /// the receiver must wake the acknowledgment wait, explicitly close the
    /// unregistered connection, and leave its first stream unopened.
    #[tokio::test]
    async fn supervisor_shutdown_while_registration_is_queued_closes_without_opening() {
        let (_theirs, ours) = tokio::io::duplex(64);
        let (conn, closes) = DialerConn::new(vec![
            Box::new(PlainMeshStream::new(ours)) as Box<dyn MeshStream>
        ]);
        let (loop_tx, mut loop_rx) = mpsc::channel(1);
        let conn_for_open: Arc<dyn MeshConn> = conn.clone();
        let open = tokio::spawn(async move {
            open_registered_stream(
                crate::outbound::dialed(conn_for_open),
                None,
                "the-peer",
                &loop_tx,
            )
            .await
        });
        let queued = loop_rx.recv().await.unwrap();
        let Event::SshOutbound { registered, .. } = queued else {
            panic!("expected SshOutbound");
        };

        loop_rx.close();
        let outcome = tokio::time::timeout(PATIENCE, open)
            .await
            .expect("loop closure wakes the registration wait within the bound")
            .unwrap();
        assert!(
            matches!(outcome, Err(MeshCallError::SupervisorStopped)),
            "shutdown preserves the supervisor-stopped error"
        );
        assert_eq!(
            closes.lock().unwrap().as_slice(),
            &[(CLOSE_SHUTDOWN, b"shutdown".to_vec())]
        );
        assert_eq!(conn.streams.lock().unwrap().len(), 1);
        drop(registered);
    }

    /// A request that finds `cached`, with the loop's part played here: a miss comes
    /// back and gets its fresh dial, whose own events go to `loop_tx`.
    #[allow(clippy::too_many_arguments)]
    async fn dial_through_cache(
        transport: Arc<IrohTransport>,
        peer: MeshId,
        relay_url: Option<String>,
        hints: Vec<SocketAddr>,
        cached: Option<Arc<dyn MeshConn>>,
        others: Vec<Arc<dyn MeshConn>>,
        target_service: String,
        loop_tx: mpsc::Sender<Event>,
        reply: oneshot::Sender<SshDialReply>,
    ) {
        let Some(conn) = cached else {
            dial(
                transport,
                peer,
                relay_url,
                hints,
                None,
                "the-peer".into(),
                target_service,
                loop_tx,
                reply,
            )
            .await;
            return;
        };
        let (back, mut returned) = mpsc::channel(1);
        let uuid = "the-peer".to_string();
        reuse(
            conn,
            others,
            false,
            false,
            0,
            uuid,
            target_service,
            back,
            reply,
        )
        .await;
        if let Some(event) = returned.recv().await {
            let Event::SshDial {
                target_service,
                stale: stale @ Some(_),
                reply,
                ..
            } = event
            else {
                panic!("a miss sends the request back, naming the connection");
            };
            dial(
                transport,
                peer,
                relay_url,
                hints,
                stale,
                "the-peer".into(),
                target_service,
                loop_tx,
                reply,
            )
            .await;
        }
    }

    /// One return per request: a second cached connection that says nothing is the
    /// request's answer.
    #[tokio::test(start_paused = true)]
    async fn a_second_silent_ssh_conn_is_the_requests_answer() {
        let (loop_tx, mut loop_rx) = mpsc::channel(8);
        let (reply, rx) = oneshot::channel();
        let conn = Arc::new(WedgedConn::default());
        let (uuid, service) = ("the-peer".to_string(), "ssh".to_string());
        let leg = reuse(conn, vec![], true, false, 0, uuid, service, loop_tx, reply);
        tokio::time::timeout(PATIENCE, leg)
            .await
            .expect("the leg has ended");
        let answer = tokio::time::timeout(PATIENCE, rx)
            .await
            .expect("the leg has answered")
            .unwrap();
        assert!(
            matches!(&answer, Err(MeshCallError::Unreachable(m))
                if m == "a second cached ssh connection did not answer"),
            "got {:?}",
            answer.map(|_| ())
        );
        assert!(
            loop_rx.recv().await.is_none(),
            "a second miss is not sent back"
        );
    }

    /// Run the dial leg over a seeded cached conn against a scripted far
    /// end, returning the reply and every observation channel.
    async fn drive_cached(
        far_end: impl FnOnce(tokio::io::DuplexStream) -> tokio::task::JoinHandle<()>,
    ) -> (
        SshDialReply,
        Closes,
        mpsc::Receiver<Event>,
        tokio::task::JoinHandle<()>,
    ) {
        let (theirs, ours) = tokio::io::duplex(64 * 1024);
        let (conn, closes) = DialerConn::new(vec![
            Box::new(PlainMeshStream::new(ours)) as Box<dyn MeshStream>
        ]);
        let served = far_end(theirs);
        let transport = inert_transport().await;
        let (loop_tx, loop_rx) = mpsc::channel(8);
        let (reply, rx) = oneshot::channel();
        dial_through_cache(
            transport,
            [7u8; 32], // unreachable: only the cached path can answer in bound
            None,
            vec![],
            Some(conn),
            vec![],
            "ssh".into(),
            loop_tx,
            reply,
        )
        .await;
        let reply = tokio::time::timeout(PATIENCE, rx)
            .await
            .expect("the cached path answers within the bound")
            .unwrap();
        (reply, closes, loop_rx, served)
    }

    /// A refusal crosses the leg VERBATIM (future/0096 — the 2.2 door
    /// relays it unedited) and leaves the cached CONNECTION standing: no
    /// close, no registration event, the stream simply finished.
    #[tokio::test]
    async fn the_dial_leg_carries_a_refusal_reason_verbatim_and_leaves_the_conn_standing() {
        let (reply, closes, mut loop_rx, served) = drive_cached(|mut theirs| {
            tokio::spawn(async move {
                let open: SshOpenFrame = read_frame(&mut theirs).await.unwrap();
                assert_eq!(open.target_service, "ssh");
                write_frame(
                    &mut theirs,
                    &SshDecision {
                        body: Some(ssh_decision::Body::Refused(SshRefused {
                            reason: "budget_exhausted".into(),
                        })),
                    },
                )
                .await
                .unwrap();
            })
        })
        .await;
        match reply {
            Err(MeshCallError::Refused(reason)) => assert_eq!(
                reason, "budget_exhausted",
                "the append-only denial reason crosses verbatim"
            ),
            other => panic!("expected Refused, got {:?}", other.map(|_| ())),
        }
        served.await.unwrap();
        assert!(
            closes.lock().unwrap().is_empty(),
            "a refused STREAM must not close the cached CONNECTION"
        );
        assert!(
            loop_rx.try_recv().is_err(),
            "the cached path registers nothing — the conn already is"
        );
    }

    /// **The P2-4 dialer half: an acceptance with EMPTY `host_keys` refuses
    /// pre-splice** (version-skew fail-closed — an old-binary target that
    /// predates field 1 admits without pin material, and splicing anyway
    /// would hand the 2.2 client an unpinnable session). The connection
    /// stands; the far end sees the stream finish without one raw byte.
    #[tokio::test]
    async fn the_dial_leg_refuses_an_acceptance_with_empty_host_keys_pre_splice() {
        let (reply, closes, _loop_rx, served) = drive_cached(|mut theirs| {
            tokio::spawn(async move {
                let _open: SshOpenFrame = read_frame(&mut theirs).await.unwrap();
                write_frame(
                    &mut theirs,
                    &SshDecision {
                        body: Some(ssh_decision::Body::Accepted(SshAccepted {
                            host_keys: vec![],
                        })),
                    },
                )
                .await
                .unwrap();
                // The dialer refused pre-splice: EOF, never a raw byte.
                let mut buf = [0u8; 1];
                let n = tokio::time::timeout(Duration::from_secs(5), theirs.read(&mut buf))
                    .await
                    .expect("the refusing dialer drops the stream within the bound")
                    .unwrap_or(0);
                assert_eq!(n, 0, "no raw byte ever crossed");
            })
        })
        .await;
        match reply {
            Err(MeshCallError::Protocol(msg)) => assert!(
                msg.contains("no host keys"),
                "the skew refusal names the cause: {msg}"
            ),
            other => panic!("expected Protocol, got {:?}", other.map(|_| ())),
        }
        served.await.unwrap();
        assert!(
            closes.lock().unwrap().is_empty(),
            "the skew refusal leaves the connection standing"
        );
    }

    /// A live cached conn is REUSED: the handshake and the raw phase run on
    /// its stream, no fresh dial happens (the leg's peer id is unreachable —
    /// a cache-missing mutant wedges into `FIRST_FRAME_TIMEOUT` and fails
    /// the bound), and no registration event is sent.
    #[tokio::test]
    async fn the_dial_leg_reuses_a_live_cached_conn_without_a_fresh_dial() {
        let (reply, closes, mut loop_rx, served) = drive_cached(|mut theirs| {
            tokio::spawn(async move {
                let _open: SshOpenFrame = read_frame(&mut theirs).await.unwrap();
                write_frame(
                    &mut theirs,
                    &SshDecision {
                        body: Some(ssh_decision::Body::Accepted(SshAccepted {
                            host_keys: vec![HOST_KEY.into()],
                        })),
                    },
                )
                .await
                .unwrap();
                let mut buf = [0u8; 4];
                theirs.read_exact(&mut buf).await.unwrap();
                theirs.write_all(&buf).await.unwrap();
            })
        })
        .await;
        let mut dialed = reply.expect("the cached-conn handshake succeeds");
        assert_eq!(dialed.host_keys, vec![HOST_KEY.to_string()]);
        assert!(
            dialed.reused,
            "a cache hit reports the stream as riding an existing connection"
        );
        dialed.stream.write_all(b"ping").await.unwrap();
        let mut echo = [0u8; 4];
        tokio::time::timeout(Duration::from_secs(5), dialed.stream.read_exact(&mut echo))
            .await
            .expect("the raw phase answers within the bound")
            .unwrap();
        assert_eq!(&echo, b"ping", "raw bytes cross the cached conn's stream");
        served.await.unwrap();
        assert!(closes.lock().unwrap().is_empty());
        assert!(
            loop_rx.try_recv().is_err(),
            "a cache hit sends no SshOutbound"
        );
    }

    /// **The fall-through and the register-before-first-use ordering (the
    /// async-evidence pair's ordering B setup): a dead cached conn is a
    /// cache miss IN THE SAME request** — the leg falls through to a fresh
    /// dial, funnels `Event::SshOutbound` to the loop BEFORE opening the
    /// stream, and the fresh handshake + raw phase succeed end to end over
    /// a real iroh pair.
    #[tokio::test]
    async fn a_dead_cached_conn_falls_through_to_a_fresh_dial_in_the_same_request() {
        // The dead cached conn: no seeded streams, `open_stream` errs.
        let (dead, dead_closes) = DialerConn::new(vec![]);
        fall_through_from(dead).await;
        assert!(
            dead_closes.lock().unwrap().is_empty(),
            "the dying cached conn is never closed by the leg — the \
             watcher owns its removal"
        );
    }

    /// The cached arm's bound and its two non-answers, on paused time, with
    /// NOTHING heard from the peer (`rx_datagrams` stays 0): a far end that
    /// stays silent is abandoned at EXACTLY `CACHED_ANSWER_TIMEOUT`, one that ends the stream at once falls
    /// through at once, and both answer with the FRESH dial's error (the
    /// inert transport's `mesh dial` failure), never the cached decision
    /// timeout — a leg that kept today's 30 s wait would say "timed out".
    #[tokio::test(start_paused = true)]
    async fn a_cached_conn_without_a_decision_is_abandoned_at_the_cached_bound() {
        for (case, far_end_stays, expected) in [
            ("silent", true, CACHED_ANSWER_TIMEOUT),
            ("eof", false, Duration::ZERO),
        ] {
            let (far_end, ours) = tokio::io::duplex(64 * 1024);
            let ours = PlainMeshStream::new(ours);
            let reset = ours.reset_observer();
            let (conn, _closes) = DialerConn::new(vec![Box::new(ours) as Box<dyn MeshStream>]);
            let held = if far_end_stays {
                Some(far_end)
            } else {
                drop(far_end);
                None
            };
            let (loop_tx, _loop_rx) = mpsc::channel(8);
            let (reply, rx) = oneshot::channel();
            let started = tokio::time::Instant::now();
            let leg = tokio::spawn(dial_through_cache(
                inert_transport().await,
                [7u8; 32],
                None,
                vec![],
                Some(conn),
                vec![],
                "ssh".into(),
                loop_tx,
                reply,
            ));
            let answer = tokio::time::timeout(FIRST_FRAME_TIMEOUT * 3, rx)
                .await
                .expect("the leg answers")
                .unwrap();
            assert_eq!(
                started.elapsed(),
                expected,
                "{case}: the fall-through's moment"
            );
            assert!(
                matches!(&answer, Err(MeshCallError::Unreachable(m)) if m.starts_with("mesh dial")),
                "{case}: the leg must fall through to a fresh dial, got {:?}",
                answer.map(|_| ())
            );
            assert!(
                reset.load(Ordering::SeqCst),
                "{case}: the abandoned stream is reset"
            );
            drop(held);
            leg.abort();
        }
    }

    /// One event's message and the names of the other fields it recorded.
    type Seen = (String, Vec<String>);

    #[derive(Clone, Default)]
    struct Events(Arc<Mutex<Vec<Seen>>>);

    struct Fields<'a>(&'a mut Seen);

    impl tracing::field::Visit for Fields<'_> {
        fn record_debug(&mut self, field: &tracing::field::Field, value: &dyn std::fmt::Debug) {
            match field.name() {
                "message" => self.0.0 = format!("{value:?}"),
                name => self.0.1.push(name.to_string()),
            }
        }
    }

    impl tracing::Subscriber for Events {
        fn enabled(&self, _: &tracing::Metadata<'_>) -> bool {
            true
        }
        fn new_span(&self, _: &tracing::span::Attributes<'_>) -> tracing::span::Id {
            tracing::span::Id::from_u64(1)
        }
        fn record(&self, _: &tracing::span::Id, _: &tracing::span::Record<'_>) {}
        fn record_follows_from(&self, _: &tracing::span::Id, _: &tracing::span::Id) {}
        fn event(&self, event: &tracing::Event<'_>) {
            let mut seen = (String::new(), Vec::new());
            event.record(&mut Fields(&mut seen));
            self.0.lock().unwrap().push(seen);
        }
        fn enter(&self, _: &tracing::span::Id) {}
        fn exit(&self, _: &tracing::span::Id) {}
    }

    /// The silence test's two lines name the leg that waited. A leg that was
    /// not given the peer's other connections leaves their fields out; one
    /// that was, and found none, logs the zero it counted.
    #[tokio::test(start_paused = true)]
    async fn the_silence_lines_name_the_leg_and_only_the_counts_it_took() {
        const COUNTS: [&str; 3] = ["others", "others_rx_before", "others_rx"];
        let agent_open = crate::ssh_agent::AgentOpen {
            correlation_id: "a-test".into(),
            principal: None,
        };
        for (leg, counted) in [("ssh", true), ("agent", false)] {
            for (heard, line) in [
                (
                    false,
                    "cached connection silent at the cached bound; dialing fresh",
                ),
                (
                    true,
                    "cached connection slow but heard from its peer; waiting on it",
                ),
            ] {
                let events = Events::default();
                let _logged = tracing::subscriber::set_default(events.clone());
                let conn = WedgedConn::default();
                let hears = async {
                    tokio::time::sleep(Duration::from_secs(1)).await;
                    conn.rx.fetch_add(u64::from(heard), Ordering::SeqCst);
                };
                let waits = async {
                    match leg {
                        "ssh" => drop(cached_exchange(&conn, &[], "ssh").await),
                        _ => drop(crate::ssh_agent::cached_exchange(&conn, &agent_open).await),
                    }
                };
                tokio::join!(hears, waits);
                let events = events.0.lock().unwrap().clone();
                let (_, fields) = events
                    .iter()
                    .find(|(message, _)| *message == format!("{leg} {line}"))
                    .unwrap_or_else(|| panic!("{leg}, heard={heard}: got {events:?}"));
                for count in COUNTS {
                    assert_eq!(
                        fields.iter().any(|f| f == count),
                        counted,
                        "{leg}, heard={heard}: {count} in {fields:?}"
                    );
                }
            }
        }
    }

    /// The silence test's other half (rr-t13-12-2): a cached conn that is
    /// SLOW but has heard from its peer since the exchange began is never
    /// cut. Past `CACHED_ANSWER_TIMEOUT` the leg keeps waiting on it, takes
    /// its decision as a reuse, and neither falls through (no `SshOutbound`)
    /// nor resets the stream — a busy or throttled relay keeps the session
    /// riding it.
    #[tokio::test(start_paused = true)]
    async fn a_slow_cached_conn_that_hears_from_its_peer_is_not_cut() {
        let (mut theirs, ours) = tokio::io::duplex(64 * 1024);
        let ours = PlainMeshStream::new(ours);
        let reset = ours.reset_observer();
        let (conn, closes) = DialerConn::new(vec![Box::new(ours) as Box<dyn MeshStream>]);
        let heard = conn.clone();
        // The far end: the transport hears the peer at once (the open
        // frame's ACK), the decision arrives at 12 s — past the cached bound.
        let served = tokio::spawn(async move {
            let open: SshOpenFrame = read_frame(&mut theirs).await.unwrap();
            assert_eq!(open.target_service, "ssh");
            heard.rx.fetch_add(1, Ordering::SeqCst);
            tokio::time::sleep(Duration::from_secs(12)).await;
            write_frame(
                &mut theirs,
                &SshDecision {
                    body: Some(ssh_decision::Body::Accepted(SshAccepted {
                        host_keys: vec![HOST_KEY.into()],
                    })),
                },
            )
            .await
            .unwrap();
            theirs
        });
        let (loop_tx, mut loop_rx) = mpsc::channel(8);
        let (reply, rx) = oneshot::channel();
        let started = tokio::time::Instant::now();
        let leg = tokio::spawn(dial_through_cache(
            inert_transport().await,
            [7u8; 32],
            None,
            vec![],
            Some(conn),
            vec![],
            "ssh".into(),
            loop_tx,
            reply,
        ));
        let dialed = tokio::time::timeout(FIRST_FRAME_TIMEOUT * 2, rx)
            .await
            .expect("the leg answers")
            .unwrap()
            .unwrap_or_else(|e| panic!("the slow cached conn's decision is taken: {e}"));
        assert_eq!(started.elapsed(), Duration::from_secs(12));
        assert!(dialed.reused, "the decision rode the cached conn");
        assert!(!reset.load(Ordering::SeqCst), "the stream is not reset");
        assert!(
            loop_rx.try_recv().is_err(),
            "no SshOutbound: a heard connection never falls through"
        );
        assert!(closes.lock().unwrap().is_empty());
        let _theirs = served.await.unwrap();
        leg.await.unwrap();
    }

    /// A cached conn that heard from its peer yet never answers ends the
    /// request at `FIRST_FRAME_TIMEOUT` with today's "ssh decision timed
    /// out" — a live connection is not stale, so no fall-through replaces
    /// (and closes) it — and the abandoned stream is reset.
    #[tokio::test(start_paused = true)]
    async fn a_heard_but_unanswered_cached_conn_times_out_without_a_fall_through() {
        let (mut theirs, ours) = tokio::io::duplex(64 * 1024);
        let ours = PlainMeshStream::new(ours);
        let reset = ours.reset_observer();
        let (conn, closes) = DialerConn::new(vec![Box::new(ours) as Box<dyn MeshStream>]);
        let heard = conn.clone();
        let served = tokio::spawn(async move {
            let _: SshOpenFrame = read_frame(&mut theirs).await.unwrap();
            heard.rx.fetch_add(1, Ordering::SeqCst);
            theirs
        });
        let (loop_tx, mut loop_rx) = mpsc::channel(8);
        let (reply, rx) = oneshot::channel();
        let started = tokio::time::Instant::now();
        let leg = tokio::spawn(dial_through_cache(
            inert_transport().await,
            [7u8; 32],
            None,
            vec![],
            Some(conn),
            vec![],
            "ssh".into(),
            loop_tx,
            reply,
        ));
        let answer = tokio::time::timeout(FIRST_FRAME_TIMEOUT * 2, rx)
            .await
            .expect("the leg answers")
            .unwrap();
        assert_eq!(started.elapsed(), FIRST_FRAME_TIMEOUT);
        assert!(
            matches!(&answer, Err(MeshCallError::Unreachable(m)) if m == "ssh decision timed out"),
            "got {:?}",
            answer.map(|_| ())
        );
        assert!(
            reset.load(Ordering::SeqCst),
            "the abandoned stream is reset"
        );
        assert!(
            loop_rx.try_recv().is_err(),
            "no SshOutbound: a heard connection never falls through"
        );
        assert!(closes.lock().unwrap().is_empty());
        let _theirs = served.await.unwrap();
        leg.await.unwrap();
    }

    /// Drive the dial leg from `cached` over a real iroh pair whose target
    /// serves one acceptance and echoes 4 bytes; assert the registration
    /// carries `cached` as exact stale evidence and the fresh dial completes
    /// end to end in the SAME request.
    async fn fall_through_from(cached: Arc<DialerConn>) {
        let root = MeshRoot::generate();
        let sk_dialer = random_secret();
        let sk_target = random_secret();
        let id_dialer = *sk_dialer.public().as_bytes();
        let id_target = *sk_target.public().as_bytes();
        let set = two_member_set(&root, id_dialer, id_target);
        let (dialer_transport, registrar) = IrohTransport::bind_local(
            sk_dialer,
            vec![SSH_ALPN.to_vec()],
            AdmissionHook::new(Arc::new(RwLock::new(set.clone()))),
        )
        .await
        .unwrap();
        let dialer_transport = Arc::new(dialer_transport);
        let target_transport = Arc::new(
            IrohTransport::bind_local(
                sk_target,
                vec![SSH_ALPN.to_vec()],
                AdmissionHook::new(Arc::new(RwLock::new(set))),
            )
            .await
            .unwrap()
            .0,
        );
        let hints = target_transport.bound_sockets();

        // The far end: accept one conn, serve one acceptance, echo 4 bytes.
        let served = tokio::spawn(async move {
            let conn = target_transport
                .accept()
                .await
                .unwrap()
                .into_conn_for_test();
            let mut stream = conn.accept_stream().await.unwrap();
            let open: SshOpenFrame = read_frame(&mut *stream).await.unwrap();
            assert_eq!(open.target_service, "ssh");
            write_frame(
                &mut *stream,
                &SshDecision {
                    body: Some(ssh_decision::Body::Accepted(SshAccepted {
                        host_keys: vec![HOST_KEY.into()],
                    })),
                },
            )
            .await
            .unwrap();
            let mut buf = [0u8; 4];
            stream.read_exact(&mut buf).await.unwrap();
            stream.write_all(&buf).await.unwrap();
            // Hold the conn open until the dialer is done with the stream.
            let mut fin = [0u8; 1];
            let _ = stream.read(&mut fin).await;
        });

        let cached_for_assert: Arc<dyn MeshConn> = cached.clone();
        let (loop_tx, mut loop_rx) = mpsc::channel(8);
        let (reply, rx) = oneshot::channel();
        let dial_task = tokio::spawn(dial_through_cache(
            // The clone keeps the endpoint driver alive past the leg's
            // return (production's supervisor holds the transport; the
            // leg dropping ITS handle must not kill the conn).
            dialer_transport.clone(),
            id_target,
            None,
            hints,
            Some(cached),
            vec![],
            "ssh".into(),
            loop_tx,
            reply,
        ));

        // Register-before-first-use: the leg parks until the loop confirms
        // that register + insert-then-current-set validation completed.
        match tokio::time::timeout(PATIENCE, loop_rx.recv())
            .await
            .expect("the registration request arrives within the bound")
        {
            Some(Event::SshOutbound {
                conn,
                stale,
                registered,
                ..
            }) => {
                assert_eq!(conn.peer_id(), id_target);
                assert_eq!(conn.alpn(), SSH_ALPN.to_vec());
                assert!(
                    stale
                        .as_ref()
                        .is_some_and(|stale| Arc::ptr_eq(stale, &cached_for_assert)),
                    "the failed cached Arc is carried as exact replacement evidence"
                );
                assert!(registered.send(registrar.promote(&conn)).is_ok());
            }
            Some(_) => panic!("expected the queued SshOutbound, got another event"),
            None => panic!("registration channel closed before SshOutbound"),
        }
        tokio::time::timeout(PATIENCE, dial_task)
            .await
            .expect("the fall-through dial completes after registration")
            .unwrap();
        let mut dialed = rx
            .await
            .unwrap()
            .expect("the fresh dial succeeds in the SAME request");

        assert_eq!(dialed.host_keys, vec![HOST_KEY.to_string()]);
        assert!(
            !dialed.reused,
            "a stale-cache fall-through DIALED: the stream is not a reuse"
        );
        dialed.stream.write_all(b"ping").await.unwrap();
        let mut echo = [0u8; 4];
        tokio::time::timeout(Duration::from_secs(5), dialed.stream.read_exact(&mut echo))
            .await
            .expect("the raw phase answers within the bound")
            .unwrap();
        assert_eq!(&echo, b"ping", "raw bytes cross the fresh conn's stream");
        drop(dialed);
        served.await.unwrap();
    }
}
