// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! The `proxenos/inference/1` data plane (byzantion/4.3, ADR 0017) — the
//! fleet inference wire, consuming the ALPN reserved since byzantion/1.3.
//!
//! Every inference stream presents a signed capability envelope in its
//! header frame, verified at stream START on the serving seat under the
//! five-clause contract (the required grant is `MeshInference` with a
//! pattern admitting the target pool's model); stream LIFE is governed by
//! the epoch sweep — inference connections register in the supervisor
//! registry BOTH directions (`ConnKind::Inference`), so a revoked peer's
//! in-flight generation dies mid-stream. Like the stoa module this crate
//! carries the WIRE only and stays audit-free and grant-blind: the injected
//! [`InferenceHandler`] (the daemon, wrapping its serve-core) runs the whole
//! gate and writes the seat's audit chain.
//!
//! The header is judged before the body is read ([`InferenceHandler::admit`]),
//! and the whole gate runs again once the body is there: authority is never
//! cached. A refusal goes out at once. An older requester writes its whole body
//! before it reads, so what still comes is read and thrown away, for at most a
//! minute; a requester of this build listens while it writes, and stops.
//!
//! Frame protocol (chunked-SYMMETRIC — vision request bodies routinely
//! exceed one frame; tags append-only from birth; the shared framing of
//! [`crate::coord`], read with a limit that is checked before room is made for a
//! frame: 256 KiB for the header, 1 MiB and 1 KiB for a request's other frames, and
//! 2 MiB for a response's): request
//! `InfHeader · InfChunk* · InfEnd`; response `InfProgress* · (InfRefused |
//! InfRespHeader · InfChunk* · InfEnd)`. ONE request per bidi stream; a
//! connection may carry sequential streams (in practice the requester dials
//! per request). The stream semantics are a two-way door behind the ALPN
//! version.
//!
//! Connection lifetime. The requester's connection is request-scoped: it is
//! closed (`inference-done`) on every exit of its one request — the
//! response read through `InfEnd`, a truncation, the caller dropping the
//! reply, any failure before the header, or the caller abandoning the call
//! mid-dial. The serving seat closes an accepted connection that has no
//! stream in progress for [`IDLE_CONNECTION_LINGER`] (`inference-idle`),
//! starting that clock only once the requester has ended ITS half of the
//! last stream — so the close cannot discard response bytes the requester
//! has yet to read. Until 2026-10-01 neither side closed, and nothing else
//! did either (iroh's transport keepalive, below, keeps a reachable peer's
//! idle connection open): every request left one registered connection on
//! both seats. Measured on the fleet (the hermes-daily prove-out): 102
//! requests left 102 `conn_registered` and 0 `conn_closed` on the dialing
//! seat, unchanged 12 min later; ~450 such leftovers held an otherwise idle
//! dialing proxd at 12.5–110.7% CPU, against 0.1–0.8% after a restart of
//! the same build.
//!
//! Timeouts + heartbeats. The serving side emits `InfProgress` on a ~10 s
//! cadence from stream accept until the first response frame; the requester
//! bounds the dial, the stream's open and the wait for the first frame at 30 s
//! each (the stoa parity), then applies a ~60 s per-frame gap timeout reset by
//! ANY frame, `InfProgress` included.
//! `InfRefused` and a pre-header gap timeout are before-first-byte (the
//! requester's chain walks on); after `InfRespHeader` everything is
//! verbatim — a stream that dies mid-body is truncation (no `InfEnd`),
//! never a retry. Post-header the requester has no application timeout; the
//! serving seat ends an answer whose next frame is not taken within 60 s.
//!
//! **Corrected 2026-09-17 by the gortyn/4.1 P4-8 measurement.** This
//! paragraph used to justify the heartbeat with "model load and long
//! prefill are silent windows that WOULD kill a naive stream", and that is
//! not so. The ~30 s QUIC idle timeout is indeed not overridden (noq's
//! `TransportConfig` default, RFC 9308 §3.2) and proxd's own keepalive
//! pingers do exist only on presence connections — but iroh 1.0.1 sets a
//! TRANSPORT-level `keep_alive_interval` of 5 s on every connection
//! (`iroh/src/endpoint/quic.rs`), so the transport PINGs under the
//! application and the idle timer never expires while the peer is
//! reachable. Measured: one accepted stream, silent in both directions for
//! 75 s on a connection with no other traffic, still carried a byte —
//! `measure_a_silent_accepted_stream_against_the_quic_idle_timeout` in the
//! `agent` module. `ssh.rs`'s "iroh keeps a reachable connection alive
//! below this protocol" was the accurate half of the tree's two comments.
//!
//! The heartbeat is NOT thereby unnecessary, and must not be removed: it is
//! what resets the requester's own ~60 s application gap timeout, and it is
//! the requester's only evidence that a silent server is still working
//! rather than wedged. What changed is the REASON, not the design. A
//! stalled silent generation post-header is still reaped — by an
//! UNREACHABLE peer's idle timeout, which is the case `lib.rs`'s
//! "Keepalive vs the QUIC idle timeout" section describes and which this
//! measurement does not touch.

use std::any::Any;
use std::collections::HashMap;
use std::net::SocketAddr;
use std::sync::{Arc, Mutex, PoisonError, Weak};
use std::time::Duration;

use futures_util::StreamExt;
use prost::Message;
use proxenos_ipc::{IrohTransport, MeshConn, MeshId, MeshStream, MeshTransport};
use proxenos_mesh_cert::{AuthorizedSet, CapabilityEnvelope, INFERENCE_ENVELOPE_TTL_SECS};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWriteExt};
use tokio::sync::{OwnedSemaphorePermit, Semaphore, mpsc, oneshot};
use tokio::time::Instant;
use tokio_util::codec::{FramedRead, LengthDelimitedCodec};

use crate::MeshCallError;
use crate::carrier::{Admission, CarrierGate, Gated, SendAdmission};
use crate::coord::{FrameError, write_frame};
use crate::outbound::{self, RequestConn};
use crate::supervisor::{Event, hex};
use crate::{CLOSE_SHUTDOWN, INFERENCE_ALPN};

/// Bound on the dial, on the stream's open and on the wait for the FIRST response
/// frame, each by itself (the stoa `CALL_TIMEOUT` parity) — a wedged peer must not
/// park a dispatch arm.
const FIRST_FRAME_TIMEOUT: Duration = Duration::from_secs(30);
// A dial under this bound must not outlast the accept side's handshake deadline;
// by relay to a seat it can (`SEAT_RELAYED_HANDSHAKE_DEADLINE`).
const _: () =
    assert!(FIRST_FRAME_TIMEOUT.as_nanos() <= proxenos_ipc::INBOUND_HANDSHAKE_DEADLINE.as_nanos());

/// The pre-header per-frame gap timeout, reset by ANY frame (`InfProgress`
/// included — the heartbeat's whole point). Generous against the ~10 s
/// serving cadence: several consecutive lost heartbeats mean the peer is
/// gone, and the reject is still before-first-byte.
const PRE_HEADER_GAP_TIMEOUT: Duration = Duration::from_secs(60);

/// The serving side's `InfProgress` cadence — comfortably inside the
/// requester's ~30 s first-frame window and ~60 s gap timeout, which every
/// heartbeat resets. Not the QUIC idle timeout: on a reachable peer the
/// transport keepalive already outlives that (the module docs).
const PROGRESS_INTERVAL: Duration = Duration::from_secs(10);

/// Outbound chunk size — well under [`crate::coord::MAX_FRAME_LEN`] with
/// prost framing overhead to spare.
const CHUNK_BYTES: usize = 1024 * 1024;

/// How long a requester has for its header, from the moment its stream is accepted.
const HEADER_TIMEOUT: Duration = Duration::from_secs(30);

/// How long the handler may take to judge a header. The body is not read meanwhile,
/// and a requester that has written a small one waits [`FIRST_FRAME_TIMEOUT`] for the
/// first answer, so it is told before that: from here to the first answer nothing else
/// waits but for the body's own frames, and the requester's wait starts when it has
/// written the last of them. As long for the audit row of a refusal, beside the answer.
const JUDGE_TIMEOUT: Duration = Duration::from_secs(20);

/// How long it has for each frame of the body: 1 MiB in that time is about
/// 140 kbit/s.
const BODY_FRAME_TIMEOUT: Duration = Duration::from_secs(60);

/// The largest header frame, without its length prefix. The requester's HTTP
/// headers are in it.
const HEADER_MAX_LEN: usize = 256 * 1024;

/// How many HTTP headers a request or an answer may have. A `HeaderMap` panics when it
/// is given more names than it can hold. No seat sends as many as this: its HTTP server
/// and client take at most 100, or 16 KiB of them over HTTP/2.
pub const MAX_HEADERS: usize = 1024;

/// The largest frame of a request body: every build so far sends chunks of
/// [`CHUNK_BYTES`].
const REQUEST_FRAME_MAX_LEN: usize = CHUNK_BYTES + 1024;

/// The largest response frame that this seat takes for a request of its own. The
/// serving seat sends [`CHUNK_BYTES`] at a time, and the backend's headers in one
/// frame. Up to 16 frames wait for the client.
const RESPONSE_FRAME_MAX_LEN: usize = 2 * 1024 * 1024;

/// How many of one member's connections this seat serves at a time. One request is
/// one connection.
const MEMBER_CONNECTIONS_SERVED: usize = 256;

/// How many it keeps at a time. The requests on those past
/// [`MEMBER_CONNECTIONS_SERVED`] are only told `saturated`; one more is closed.
pub(crate) const MEMBER_CONNECTION_LIMIT: usize = 288;

/// The request bodies of one member together. Each counts by its length until its
/// last copy is gone.
const MEMBER_BODY_BYTES: usize = 256 * 1024 * 1024;

/// A body is gathered in pieces of this size.
const PIECE: usize = 64 * 1024;

/// This member has as much under way here as it may; the requester's chain walks on.
/// The word of a backend whose budget is spent.
const SATURATED: &str = "saturated";

/// The least time between two log lines about one member's limits.
const LOG_EVERY: Duration = Duration::from_secs(60);

/// How long the rest of a refused request is read and thrown away.
const REST_TIMEOUT: Duration = Duration::from_secs(60);

/// How long the serving seat keeps an accepted connection with no stream in
/// progress — before its first stream, and after the requester ended its
/// side of the previous one — before closing it (`inference-idle`).
///
/// An upgraded requester closes its own connection the moment its request
/// ends, so this reaps only what a requester leaves behind (a pre-2026-10-01
/// requester never closes). The value is the ~30 s QUIC idle timeout the
/// original design relied on for exactly this reaping — the timeout that
/// never fires on a reachable peer (see the module docs). Nothing a
/// conforming requester does waits on it: its first stream follows the dial
/// immediately, and no requester reuses a connection.
pub const IDLE_CONNECTION_LINGER: Duration = Duration::from_secs(30);

/// The requester's close reason for its request-scoped connection (the stoa
/// `stoa-done` mirror) — what the serving seat's `conn_closed` line names.
const INFERENCE_DONE: &[u8] = b"inference-done";

/// The serving seat's close reason for a connection left idle past
/// [`IDLE_CONNECTION_LINGER`].
const INFERENCE_IDLE: &[u8] = b"inference-idle";

// Cap on one collected request body (the sum of `InfChunk` payloads). Exceeding
// it refuses `malformed` (the shape-error reuse). The constant lives in
// `proxenos-types` because the endpoint's two ingresses enforce the SAME bound
// and are CI-forbidden from depending on this crate.
use proxenos_types::MAX_REQUEST_BODY_BYTES;

/// What the supervisor's dial leg hands the client's pump through the
/// oneshot: the loop-minted envelope, the opened bidi stream, and the
/// request's connection (closed when that handle drops).
pub(crate) type DialReply =
    Result<(CapabilityEnvelope, Box<dyn MeshStream>, RequestConn), MeshCallError>;

// =============================================================================
// Frames (tags append-only from birth)
// =============================================================================

/// One inference frame — every message on the wire, both directions, is one
/// of these (the chunked-symmetric shape: `Chunk`/`End` carry the request
/// body requester→server and the response body server→requester).
#[derive(Clone, PartialEq, Message)]
pub struct InfFrame {
    /// The frame body (absent = protocol error).
    #[prost(oneof = "inf_frame::Body", tags = "1, 2, 3, 4, 5, 6")]
    pub body: Option<inf_frame::Body>,
}

/// The [`InfFrame`] body arms. Tags append-only.
pub mod inf_frame {
    /// One frame kind.
    #[derive(Clone, PartialEq, ::prost::Oneof)]
    pub enum Body {
        /// The request header — the FIRST frame of every stream.
        #[prost(message, tag = "1")]
        Header(super::InfHeader),
        /// A body chunk (either direction).
        #[prost(message, tag = "2")]
        Chunk(super::InfChunk),
        /// End of a body (either direction). A response body that ends
        /// WITHOUT one was truncated.
        #[prost(message, tag = "3")]
        End(super::InfEnd),
        /// The serving side's pre-header heartbeat.
        #[prost(message, tag = "4")]
        Progress(super::InfProgress),
        /// The serving side refused (before-first-byte; the requester's
        /// chain walks on).
        #[prost(message, tag = "5")]
        Refused(super::InfRefused),
        /// The response began — the before-first-byte boundary.
        #[prost(message, tag = "6")]
        RespHeader(super::InfRespHeader),
    }
}

/// The request header: the envelope + what to serve. The body follows as
/// `InfChunk* · InfEnd`.
#[derive(Clone, PartialEq, Message)]
pub struct InfHeader {
    /// The signed capability envelope (absent = refused `malformed`).
    #[prost(message, optional, tag = "1")]
    pub envelope: Option<CapabilityEnvelope>,
    /// The target pool on the SERVING seat (UUID string).
    #[prost(string, tag = "2")]
    pub pool_id: String,
    /// The API flavor, as an append-only string (`"anthropic"` /
    /// `"openai_compatible"` — the wire never carries a numeric enum that
    /// could silently renumber).
    #[prost(string, tag = "3")]
    pub flavor: String,
    /// The client's `stream` flag (advisory to the serving seat — it always
    /// relays streaming; the requester's edge shaping keys off its own copy.
    /// Carried for the serving seat's audit honesty).
    #[prost(bool, tag = "4")]
    pub stream: bool,
    /// The requester's post-strip headers (the serving seat RE-runs the
    /// strip regardless — defense in depth).
    #[prost(message, repeated, tag = "5")]
    pub headers: Vec<InfHeaderKv>,
}

/// One HTTP header pair (value as bytes — header values are not guaranteed
/// UTF-8).
#[derive(Clone, PartialEq, Message)]
pub struct InfHeaderKv {
    /// The header name.
    #[prost(string, tag = "1")]
    pub name: String,
    /// The header value bytes.
    #[prost(bytes = "vec", tag = "2")]
    pub value: Vec<u8>,
}

/// A body chunk.
#[derive(Clone, PartialEq, Message)]
pub struct InfChunk {
    /// The chunk bytes.
    #[prost(bytes = "vec", tag = "1")]
    pub data: Vec<u8>,
}

/// End of a body.
#[derive(Clone, PartialEq, Message)]
pub struct InfEnd {}

/// The serving side's pre-header heartbeat (no payload — its arrival IS the
/// signal).
#[derive(Clone, PartialEq, Message)]
pub struct InfProgress {}

/// A refusal. `reason` strings are append-only from birth (the
/// `mesh.inference_denied` vocabulary: the envelope strings + the clause-5
/// additions + the four fast-rejects).
#[derive(Clone, PartialEq, Message)]
pub struct InfRefused {
    /// Why (append-only vocabulary).
    #[prost(string, tag = "1")]
    pub reason: String,
}

/// The response header — everything after it is verbatim.
#[derive(Clone, PartialEq, Message)]
pub struct InfRespHeader {
    /// The upstream HTTP status, verbatim.
    #[prost(uint32, tag = "1")]
    pub status: u32,
    /// The upstream response headers, verbatim.
    #[prost(message, repeated, tag = "2")]
    pub headers: Vec<InfHeaderKv>,
}

/// Reads the wire's frames. The length is checked before room is made for a frame,
/// which [`crate::coord::read_frame`] does not do.
type Frames<R> = FramedRead<R, LengthDelimitedCodec>;

fn frames<R: AsyncRead>(from: R, max_len: usize) -> Frames<R> {
    LengthDelimitedCodec::builder()
        .max_frame_length(max_len)
        .new_read(from)
}

/// The next frame. Nothing is lost if the future is dropped before it is there.
async fn next_frame<R: AsyncRead + Unpin>(frames: &mut Frames<R>) -> Result<InfFrame, FrameError> {
    match frames.next().await {
        Some(frame) => Ok(InfFrame::decode(frame?)?),
        None => Err(std::io::Error::from(std::io::ErrorKind::UnexpectedEof).into()),
    }
}

// =============================================================================
// The serving side
// =============================================================================

/// What one member may have under way at this seat, over all its connections.
pub(crate) struct MemberRoom {
    served: Arc<Semaphore>,
    bytes: Arc<Semaphore>,
    turned_away: Mutex<TurnedAway>,
}

/// What a member was refused since the last line about it in the log, by the limit that
/// it had reached.
#[derive(Default)]
struct TurnedAway {
    connections: u64,
    bodies: u64,
    logged: Option<Instant>,
}

impl MemberRoom {
    fn new(served: usize, bytes: usize) -> Self {
        Self {
            served: Arc::new(Semaphore::new(served)),
            bytes: Arc::new(Semaphore::new(bytes)),
            turned_away: Mutex::default(),
        }
    }

    /// Count one refusal. The counts for a line in the log, at most one a
    /// [`LOG_EVERY`]: a member can cause as many refusals as it likes.
    fn turn_away(&self, count: impl FnOnce(&mut TurnedAway)) -> Option<TurnedAway> {
        let mut away = self
            .turned_away
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        count(&mut away);
        if away.logged.is_some_and(|last| last.elapsed() < LOG_EVERY) {
            return None;
        }
        let logged = Some(Instant::now());
        Some(std::mem::replace(
            &mut *away,
            TurnedAway {
                logged,
                ..Default::default()
            },
        ))
    }

    /// Room for `bytes` more, or none. Nobody waits for it: the requester has other
    /// seats to ask.
    fn take(&self, bytes: usize) -> Option<OwnedSemaphorePermit> {
        let bytes = u32::try_from(bytes).ok()?;
        self.bytes.clone().try_acquire_many_owned(bytes).ok()
    }
}

/// The [`MemberRoom`] of each member that has a connection or a body here. A member
/// that comes back while an old body of its is still held finds the same one.
#[derive(Default)]
pub(crate) struct MemberRooms(HashMap<MeshId, Weak<MemberRoom>>);

impl MemberRooms {
    pub(crate) fn of(&mut self, peer: MeshId) -> Arc<MemberRoom> {
        if let Some(room) = self.0.get(&peer).and_then(Weak::upgrade) {
            return room;
        }
        self.0.retain(|_, room| room.strong_count() > 0);
        let room = MemberRoom::new(MEMBER_CONNECTIONS_SERVED, MEMBER_BODY_BYTES);
        let room = Arc::new(room);
        self.0.insert(peer, Arc::downgrade(&room));
        room
    }
}

/// A request's body, whole.
pub struct RequestBody {
    /// What the requester sent.
    pub bytes: Vec<u8>,
    /// The body's place among its member's. Whoever keeps a copy of the bytes keeps
    /// this as long; the place is free when the last holder has let go.
    pub place: Arc<dyn Any + Send + Sync>,
}

/// What [`RequestBody::place`] is.
struct Place {
    _bytes: OwnedSemaphorePermit,
    _room: Arc<MemberRoom>,
}

/// A body on its way in. It lies in pieces, so one that comes in many small frames
/// takes no more than its length, and none is moved as it grows.
struct Gathered {
    pieces: Vec<Vec<u8>>,
    held: OwnedSemaphorePermit,
}

impl Gathered {
    fn len(&self) -> usize {
        self.held.num_permits()
    }

    /// Keep `data`, and of the room for its frame as much as it needs.
    fn push(&mut self, mut data: &[u8], mut frame: OwnedSemaphorePermit) {
        let needed = frame.split(data.len());
        self.held.merge(needed.expect("a frame holds its data"));
        while !data.is_empty() {
            match self.pieces.last_mut() {
                Some(piece) if piece.len() < PIECE => {
                    let (now, rest) = data.split_at(data.len().min(PIECE - piece.len()));
                    piece.extend_from_slice(now);
                    data = rest;
                }
                _ => self.pieces.push(Vec::with_capacity(PIECE)),
            }
        }
    }

    fn finish(self, room: Arc<MemberRoom>) -> RequestBody {
        RequestBody {
            bytes: self.pieces.concat(),
            place: Arc::new(Place {
                _bytes: self.held,
                _room: room,
            }),
        }
    }
}

/// What the serving-side handler produced for one stream.
pub enum InferenceOutcome {
    /// Refused with an append-only reason string (written as `InfRefused` —
    /// before-first-byte for the requester).
    Refused {
        /// The append-only refusal reason.
        reason: String,
    },
    /// The backend response began: status/headers verbatim + a channel of
    /// body chunks. An `Err` item aborts the stream WITHOUT `InfEnd` —
    /// truncation on the wire, never a retry. Dropping the receiver (the
    /// requester vanished) must propagate to the handler's upstream (the
    /// three-hop cancel).
    Response {
        /// The upstream HTTP status.
        status: u16,
        /// The upstream response headers, verbatim.
        headers: Vec<(String, Vec<u8>)>,
        /// The response body chunks; closed-without-`Err` = clean end.
        body: mpsc::Receiver<Result<Vec<u8>, String>>,
    },
}

/// The serving-side dispatch seam: injected via
/// [`MeshConfig::inference_handler`](crate::MeshConfig) by the daemon (which
/// wraps its serve-core), keeping the dependency direction intact — this
/// crate never depends on the kernel or the endpoint. **Fail-closed
/// binding**: the supervisor offers the inference ALPN iff a handler is
/// configured; no handler ⇒ the ALPN is not bound and inference connections
/// cannot exist.
#[async_trait::async_trait]
pub trait InferenceHandler: Send + Sync {
    /// Judge a request by its header, before a byte of its body is read. `Err` is
    /// the refusal's append-only reason; the handler has audited it. `Ok` is no
    /// licence and leaves no row: [`Self::serve`] judges the request again.
    async fn admit(
        &self,
        peer: MeshId,
        set: AuthorizedSet,
        header: &InfHeader,
    ) -> Result<(), String>;

    /// Audit a refusal that this crate makes itself. `reason` is of the append-only
    /// vocabulary.
    async fn refused(&self, peer: MeshId, header: &InfHeader, reason: &'static str);

    /// Serve one stream from the TLS-verified `peer`. `set` is the seat's
    /// CURRENT installed [`AuthorizedSet`], snapshotted when the body is there
    /// (authority is never cached).
    /// The handler runs the full gate (clauses 1–4, the two-phase clause 5,
    /// target validation, saturation) and owns all auditing; `body` is the
    /// collected request body, forwarded to the handler VERBATIM (the
    /// handler's serve-core does the ONE model rewrite).
    async fn serve(
        &self,
        peer: MeshId,
        set: AuthorizedSet,
        header: InfHeader,
        body: RequestBody,
    ) -> InferenceOutcome;
}

/// Serve sequential inference streams on one accepted connection until it
/// closes (peer close, the epoch sweep's teardown, transport loss — the
/// registry watcher reports closure; this loop just exits) or sits with no
/// stream in progress for `idle_linger` (production:
/// [`IDLE_CONNECTION_LINGER`]), which this loop closes itself. `room` is the peer's.
pub(crate) async fn serve_inference_conn(
    conn: Arc<dyn MeshConn>,
    handler: Gated<dyn InferenceHandler>,
    room: Arc<MemberRoom>,
    idle_linger: Duration,
) {
    let peer = conn.peer_id();
    // For the connection's whole life. Without it, its requests are only refused.
    let served = room.served.clone().try_acquire_owned().ok();
    loop {
        // The linger runs only BETWEEN streams: once a request reached the
        // handler, `serve_one_stream` returns only after the requester has
        // ended its half of the stream (or the stream broke), so a
        // requester still reading the response holds the clock off.
        let stream = match tokio::time::timeout(idle_linger, conn.accept_stream()).await {
            Ok(Ok(s)) => s,
            // Connection closing/closed — the watcher attributes the cause.
            Ok(Err(_)) => return,
            // Left idle — by a requester that never closes, or one that
            // dialed and never opened a stream. The watcher deregisters it.
            Err(_) => {
                conn.close(CLOSE_SHUTDOWN, INFERENCE_IDLE);
                return;
            }
        };
        // Per-stream errors drop THAT stream and keep accepting: a broken
        // stream is not a broken connection (conn death surfaces at the
        // accept above).
        serve_one_stream(stream, peer, &handler, &room, served.is_some()).await;
    }
}

/// One stream: header → judge it → collect body → gate+serve under heartbeats → relay.
///
/// The stream is SPLIT (read/write halves) so the relay loop can hold a
/// read probe while writing: after the requester's `InfEnd` nothing more
/// legitimately arrives inbound, so ANY probe completion — reset, close,
/// or a protocol-violating frame — aborts the relay. That is the middle
/// hop of the three-hop cancel: a vanished requester is noticed while the
/// backend is silent, not just at the next write.
///
/// After its last frame (`InfRefused`, `InfEnd`, or a truncated body) the
/// stream finishes its half and then waits on that same probe: the return
/// starts the connection's idle linger, and a close before the requester
/// has read everything could discard the tail. A requester ends its half
/// only once it is done — an upgraded one closes the connection, a
/// pre-2026-10-01 one drops the stream (a FIN) — so the wait is unbounded
/// by design, as the stream's life was before it.
async fn serve_one_stream(
    stream: Box<dyn MeshStream>,
    peer: MeshId,
    handler: &Gated<dyn InferenceHandler>,
    room: &Arc<MemberRoom>,
    served: bool,
) {
    let (rd, mut wr) = tokio::io::split(stream);
    let mut inbound = frames(rd, HEADER_MAX_LEN);
    // The transport's keepalive holds a silent requester's connection open (the
    // module docs), so each wait for it has its own end.
    let first = match tokio::time::timeout(HEADER_TIMEOUT, next_frame(&mut inbound)).await {
        Ok(Ok(f)) => f,
        Ok(Err(e)) => {
            tracing::debug!(target: "mesh", peer = %hex(&peer), error = %e, "inference header frame error");
            return;
        }
        Err(_) => {
            tracing::debug!(target: "mesh", peer = %hex(&peer), "inference header timed out");
            return;
        }
    };
    let Some(inf_frame::Body::Header(header)) = first.body else {
        drop(first); // the drain takes up to a minute
        refuse_malformed(inbound.into_inner(), wr, handler.gate()).await;
        return;
    };
    // The header says all that a refusal needs, so nobody fills this seat's memory
    // with the body of a request that it does not serve. A refused carrier's stream
    // is dropped unanswered (`crate::carrier`).
    let Some(by) = handler.gate().admit("inference header") else {
        return;
    };
    if !served {
        let away = room.turn_away(|away| away.connections += 1);
        refuse_saturated(inbound.into_inner(), wr, peer, handler, by, header, away).await;
        return;
    }
    let judged = tokio::time::timeout(JUDGE_TIMEOUT, handler.admit(by, &header)).await;
    // A fault of this seat, as the handler's own faults are.
    let judged = judged.unwrap_or_else(|_| {
        tracing::warn!(target: "mesh", peer = %hex(&peer), "an inference request could not be judged in 20 s; it is refused, and its audit row may be missing");
        Err("internal".to_string())
    });
    if let Err(reason) = judged {
        drop(header); // the drain takes up to a minute
        refuse(inbound.into_inner(), wr, &reason).await;
        return;
    }

    // Collect the request body. The size cap covers a runaway requester. Each frame has
    // its room before it is read: the largest one's, for its length is not known yet.
    inbound
        .decoder_mut()
        .set_max_frame_length(REQUEST_FRAME_MAX_LEN);
    let mut body = Gathered {
        pieces: Vec::new(),
        held: room.take(0).expect("no bytes always fit"),
    };
    loop {
        let Some(frame_room) = room.take(REQUEST_FRAME_MAX_LEN) else {
            drop(body);
            let Some(by) = handler.gate().admit("inference request") else {
                return;
            };
            let away = room.turn_away(|away| away.bodies += 1);
            refuse_saturated(inbound.into_inner(), wr, peer, handler, by, header, away).await;
            return;
        };
        let frame = match tokio::time::timeout(BODY_FRAME_TIMEOUT, next_frame(&mut inbound)).await {
            Ok(Ok(f)) => f,
            Ok(Err(e)) => {
                tracing::debug!(target: "mesh", peer = %hex(&peer), error = %e, "inference body frame error");
                return;
            }
            Err(_) => {
                tracing::debug!(target: "mesh", peer = %hex(&peer), "inference body timed out");
                return;
            }
        };
        match frame.body {
            Some(inf_frame::Body::Chunk(c))
                if body.len().saturating_add(c.data.len()) <= MAX_REQUEST_BODY_BYTES =>
            {
                body.push(&c.data, frame_room);
            }
            Some(inf_frame::Body::End(_)) => break,
            _ => {
                // The frame too: its room is given back here, and the drain below takes
                // up to a minute.
                drop((body, frame, frame_room));
                refuse_malformed(inbound.into_inner(), wr, handler.gate()).await;
                return;
            }
        }
    }

    // Post-`InfEnd`, the inbound half goes silent by protocol: this probe
    // completes ONLY on reset/close/violation — the requester-vanished
    // signal for both loops below. The frame reader ends here, because its buffer
    // may be as large as a frame and the answer may take long. What it has read
    // past the end is a violation too.
    if !inbound.read_buffer().is_empty() {
        tracing::debug!(target: "mesh", peer = %hex(&peer), "inference request goes on past its end");
        return;
    }
    let mut rd = inbound.into_inner();
    let mut past_the_end = [0u8; 1];
    let reset_probe = rd.read(&mut past_the_end);
    tokio::pin!(reset_probe);

    // The gate + serve run under the heartbeat: `InfProgress` every ~10 s
    // from here until the first response frame resets the requester's
    // first-frame/gap timeout through the silent windows (envelope gate,
    // ensure_loaded, backend first-byte) and is its evidence that this seat
    // is still working. The QUIC idle timeout is not the reason: the
    // transport keepalive outlives it on a reachable peer (the module docs).
    //
    // The request is judged anew, against the set of now: the body may have taken
    // long. The heartbeats and the response belong to this one admission.
    let Some(by) = handler.gate().admit("inference request") else {
        return;
    };
    let handler_fut = handler.serve(by, header, body.finish(room.clone()));
    tokio::pin!(handler_fut);
    let mut ticker = tokio::time::interval(PROGRESS_INTERVAL);
    let outcome = loop {
        tokio::select! {
            out = &mut handler_fut => break out,
            // The requester vanished pre-header: dropping the handler
            // future cancels the serve (its in-flight guard drops; a
            // launched upstream request aborts).
            _ = &mut reset_probe => return,
            _ = ticker.tick() => {
                if send_in_time(&mut wr, &progress_frame()).await.is_err() {
                    return;
                }
            }
        }
    };

    match outcome {
        InferenceOutcome::Refused { reason } => {
            if send_in_time(&mut wr, &refused_frame(&reason))
                .await
                .is_err()
            {
                return;
            }
        }
        InferenceOutcome::Response {
            status,
            headers,
            mut body,
        } => {
            let head = InfFrame {
                body: Some(inf_frame::Body::RespHeader(InfRespHeader {
                    status: u32::from(status),
                    headers: headers
                        .into_iter()
                        .map(|(name, value)| InfHeaderKv { name, value })
                        .collect(),
                })),
            };
            if send_in_time(&mut wr, &head).await.is_err() {
                return;
            }
            loop {
                let item = tokio::select! {
                    item = body.recv() => item,
                    // Requester gone mid-relay (noticed while the backend
                    // is silent): dropping the receiver propagates the
                    // abort upstream (the three-hop cancel).
                    _ = &mut reset_probe => return,
                };
                match item {
                    Some(Ok(data)) => {
                        for chunk in data.chunks(CHUNK_BYTES) {
                            let frame = InfFrame {
                                body: Some(inf_frame::Body::Chunk(InfChunk {
                                    data: chunk.to_vec(),
                                })),
                            };
                            if send_in_time(&mut wr, &frame).await.is_err() {
                                return;
                            }
                        }
                    }
                    // Upstream truncation: end the stream WITHOUT InfEnd
                    // (the FIN below) — the requester surfaces it as
                    // truncation, never a retry.
                    Some(Err(e)) => {
                        tracing::debug!(target: "mesh", peer = %hex(&peer), error = %e, "inference upstream truncated");
                        break;
                    }
                    None => {
                        let end = InfFrame {
                            body: Some(inf_frame::Body::End(InfEnd {})),
                        };
                        if send_in_time(&mut wr, &end).await.is_err() {
                            return;
                        }
                        break;
                    }
                }
            }
        }
    }

    // FIN our half (load-bearing on the truncation arm: it is how the
    // requester's read ends), then hold the stream until the requester ends
    // its half — see the doc comment for why the return must wait.
    let _ = wr.shutdown().await;
    let _ = (&mut reset_probe).await;
}

/// Refuse a request whose body has not been read, or not to its end. The answer goes
/// out at once; what still comes is read and thrown away, so that a requester that
/// writes to the end before it reads gets to the answer.
async fn refuse(mut rd: RequestHalf, mut wr: AnswerHalf, reason: &str) {
    let answer_and_drain = async {
        if write_frame(&mut wr, &refused_frame(reason)).await.is_ok() && wr.shutdown().await.is_ok()
        {
            let most = (MAX_REQUEST_BODY_BYTES + REQUEST_FRAME_MAX_LEN) as u64;
            let _ = tokio::io::copy(&mut (&mut rd).take(most), &mut tokio::io::sink()).await;
        }
    };
    let _ = tokio::time::timeout(REST_TIMEOUT, answer_and_drain).await;
}

/// Refuse a request because its member has as much under way as it may.
async fn refuse_saturated(
    rd: RequestHalf,
    wr: AnswerHalf,
    peer: MeshId,
    handler: &Gated<dyn InferenceHandler>,
    by: Admission,
    header: InfHeader,
    away: Option<TurnedAway>,
) {
    if let Some(away) = away {
        tracing::warn!(target: "mesh", peer = %hex(&peer), connections = away.connections, bodies = away.bodies, "a member has as much inference under way here as it may: requests refused since the last such line, by the limit they met");
    }
    let row = async move {
        let row = handler.refused(by, &header, SATURATED);
        if tokio::time::timeout(JUDGE_TIMEOUT, row).await.is_err() {
            tracing::warn!(target: "mesh", peer = %hex(&peer), "the audit row of a refused inference request could not be written in 20 s; it may be missing");
        }
    };
    // Side by side: the header may have taken [`JUDGE_TIMEOUT`] already, and the
    // requester hears nothing while the row is written.
    tokio::join!(row, refuse(rd, wr, SATURATED));
}

/// Answer a stream this layer refuses before the handler serves it. The answer is
/// an application response, so it takes its own admission.
async fn refuse_malformed(rd: RequestHalf, wr: AnswerHalf, gate: &CarrierGate) {
    let Some(SendAdmission { .. }) = gate.admit_send("inference malformed answer") else {
        return;
    };
    refuse(rd, wr, "malformed").await;
}

type RequestHalf = tokio::io::ReadHalf<Box<dyn MeshStream>>;
type AnswerHalf = tokio::io::WriteHalf<Box<dyn MeshStream>>;

fn refused_frame(reason: &str) -> InfFrame {
    InfFrame {
        body: Some(inf_frame::Body::Refused(InfRefused {
            reason: reason.to_string(),
        })),
    }
}

fn progress_frame() -> InfFrame {
    InfFrame {
        body: Some(inf_frame::Body::Progress(InfProgress {})),
    }
}

// =============================================================================
// The requester side
// =============================================================================

/// The requester's half of one remote inference stream (everything the
/// `InfHeader` carries, minus the envelope — the supervisor loop mints
/// that).
pub struct RemoteInferenceRequest {
    /// The owning peer's device UUID (canonical mesh identity).
    pub peer_device_uuid: String,
    /// The `MeshInference` grant to wrap, in the capabilities codec's stable
    /// encoding — opaque here (the caller performed the grant-kind
    /// pre-check).
    pub grant_payload: Vec<u8>,
    /// The originating session, or the nil-UUID sentinel for
    /// daemon-initiated work (the endpoint dispatch path).
    pub on_behalf_of: String,
    /// The target pool on the serving seat (UUID string).
    pub pool_id: String,
    /// The API flavor string (`InfHeader.flavor`).
    pub flavor: String,
    /// The client's `stream` flag (`InfHeader.stream`).
    pub stream: bool,
    /// The requester's post-strip headers.
    pub headers: Vec<(String, Vec<u8>)>,
    /// The client body, VERBATIM (the ONE rewrite is the serving seat's).
    pub body: Vec<u8>,
}

/// A begun remote response: the `InfRespHeader` + the body channel.
#[derive(Debug)]
pub struct RemoteInferenceReply {
    /// The upstream HTTP status, verbatim.
    pub status: u16,
    /// The upstream response headers, verbatim.
    pub headers: Vec<(String, Vec<u8>)>,
    /// Body chunks after the header. Closed-without-`Err` = clean end; an
    /// `Err` item is truncation (never retried). Dropping the receiver
    /// aborts the mesh stream (cancel propagation).
    pub body: mpsc::Receiver<Result<Vec<u8>, String>>,
}

/// The daemon-facing outbound handle (byzantion/4.3): a clonable sender into
/// the supervisor loop, obtained from
/// [`MeshSupervisor::inference_client`](crate::MeshSupervisor::inference_client)
/// between `start` and `run` — the [`crate::StoaClient`] pattern. The loop
/// owns the mint and the dial-leg spawn; the PUMP runs on the caller's task
/// (the supervisor loop never pumps inference bytes).
#[derive(Clone)]
pub struct InferenceClient {
    pub(crate) tx: mpsc::Sender<Event>,
}

impl InferenceClient {
    /// Serve one request on a remote peer over `proxenos/inference/1`.
    ///
    /// Returns at the FIRST response byte (`InfRespHeader`); every failure
    /// before that — `InfRefused`, dial/mint failure, a pre-header gap
    /// timeout — is `Err` (before-first-byte: the caller's chain walks on).
    /// The dialed connection REGISTERS in the supervisor
    /// (`ConnKind::Inference`) so the epoch sweep governs its whole life,
    /// and is closed (`inference-done`) when the request ends: the body read
    /// through `InfEnd`, a truncation, the caller dropping
    /// [`RemoteInferenceReply::body`], any `Err` above, or the caller
    /// dropping this future. Its registry watcher then deregisters it.
    pub async fn serve_remote(
        &self,
        request: RemoteInferenceRequest,
    ) -> Result<RemoteInferenceReply, MeshCallError> {
        let (reply, rx) = oneshot::channel();
        self.tx
            .send(Event::InferenceDial {
                peer_device_uuid: request.peer_device_uuid,
                grant_payload: request.grant_payload,
                on_behalf_of: request.on_behalf_of,
                ttl_secs: INFERENCE_ENVELOPE_TTL_SECS,
                reply,
            })
            .await
            .map_err(|_| MeshCallError::SupervisorStopped)?;
        // From here every early return — and the caller dropping this
        // future — drops `conn`, closing the connection.
        let (envelope, stream, conn) = rx.await.map_err(|_| MeshCallError::SupervisorStopped)??;

        let head = InfHeader {
            envelope: Some(envelope),
            pool_id: request.pool_id,
            flavor: request.flavor,
            stream: request.stream,
            headers: request
                .headers
                .into_iter()
                .map(|(name, value)| InfHeaderKv { name, value })
                .collect(),
        };
        // The pump — on THIS task, never the loop's.
        exchange(stream, conn, head, &request.body).await
    }
}

/// Write one frame. A peer that stops reading would else hold the writer for as long
/// as its connection lives, and with it, at the serving seat, a place in the backend's
/// budget. A frame of a request has as much time to come in.
async fn send_in_time(
    wr: &mut tokio::io::WriteHalf<Box<dyn MeshStream>>,
    frame: &InfFrame,
) -> Result<(), FrameError> {
    let written = tokio::time::timeout(BODY_FRAME_TIMEOUT, write_frame(wr, frame)).await;
    written.unwrap_or_else(|_| Err(std::io::Error::from(std::io::ErrorKind::TimedOut).into()))
}

/// One request out on `stream` and its answer in, up to the response header; a task
/// reads the rest. `conn` is the request's connection, closed when it drops.
async fn exchange(
    stream: Box<dyn MeshStream>,
    conn: impl Send + 'static,
    head: InfHeader,
    body: &[u8],
) -> Result<RemoteInferenceReply, MeshCallError> {
    let head = InfFrame {
        body: Some(inf_frame::Body::Header(head)),
    };
    // A seat of this build would drop the stream, which reads like a peer that is
    // not there.
    if head.encoded_len() > HEADER_MAX_LEN {
        return Err(MeshCallError::Protocol(
            "the request's headers are too large for a mesh request".into(),
        ));
    }
    let (rd, mut wr) = tokio::io::split(stream);
    let mut inbound = frames(rd, RESPONSE_FRAME_MAX_LEN);
    let write = async {
        send_in_time(&mut wr, &head).await?;
        for chunk in body.chunks(CHUNK_BYTES) {
            let frame = InfFrame {
                body: Some(inf_frame::Body::Chunk(InfChunk {
                    data: chunk.to_vec(),
                })),
            };
            send_in_time(&mut wr, &frame).await?;
        }
        let end = InfFrame {
            body: Some(inf_frame::Body::End(InfEnd {})),
        };
        send_in_time(&mut wr, &end).await
    };
    tokio::pin!(write);
    // The peer may refuse from the header alone, so listen while the body goes out.
    // First, because a refusal is worth more than the write that it ends.
    loop {
        tokio::select! {
            biased;
            frame = next_frame(&mut inbound) => {
                let frame = frame.map_err(|e| MeshCallError::Unreachable(e.to_string()))?;
                match frame.body {
                    Some(inf_frame::Body::Refused(r)) => return Err(MeshCallError::Refused(r.reason)),
                    Some(inf_frame::Body::Progress(_)) => {}
                    _ => {
                        return Err(MeshCallError::Protocol(
                            "an answer before the end of the request".into(),
                        ));
                    }
                }
            }
            written = &mut write => {
                written.map_err(|e| MeshCallError::Unreachable(e.to_string()))?;
                break;
            }
        }
    }

    // Response in: dial+first-frame ≈30 s, then the ~60 s gap reset by
    // any frame (heartbeats included) until the header.
    let mut window = FIRST_FRAME_TIMEOUT;
    let resp_header = loop {
        let frame: InfFrame = tokio::time::timeout(window, next_frame(&mut inbound))
            .await
            .map_err(|_| MeshCallError::Unreachable("inference response timed out".into()))?
            .map_err(|e| MeshCallError::Unreachable(e.to_string()))?;
        match frame.body {
            Some(inf_frame::Body::Progress(_)) => {
                window = PRE_HEADER_GAP_TIMEOUT;
            }
            Some(inf_frame::Body::Refused(r)) => return Err(MeshCallError::Refused(r.reason)),
            Some(inf_frame::Body::RespHeader(h)) => break h,
            _ => {
                return Err(MeshCallError::Protocol(
                    "unexpected frame before the response header".into(),
                ));
            }
        }
    };
    let status = u16::try_from(resp_header.status)
        .map_err(|_| MeshCallError::Protocol("response status out of range".into()))?;
    if resp_header.headers.len() > MAX_HEADERS {
        return Err(MeshCallError::Protocol("too many response headers".into()));
    }

    // After the header everything is verbatim: a reader task feeds the
    // channel until InfEnd (clean) or an error (truncation — no retry,
    // no application timeout). The QUIC idle timeout ends a stalled
    // stream only when the peer is UNREACHABLE: a reachable seat whose
    // backend stalls mid-body holds it until the caller drops the body
    // (`docs/future/0174`). Receiver drop stops the reader.
    // However the reader ends, `conn` drops with it and closes the
    // connection — only AFTER the last frame it needed was read, since
    // a close discards anything still unread.
    let (tx_body, rx_body) = mpsc::channel::<Result<Vec<u8>, String>>(16);
    tokio::spawn(async move {
        let _conn = conn;
        loop {
            // Notice the consumer walking away even while blocked on a
            // silent read (the first hop of the three-hop cancel):
            // returning closes the connection, which the serving seat's
            // read probe observes as the abort. (The abandoned partial
            // read is never resumed — the stream drops with it.)
            let frame: InfFrame = tokio::select! {
                _ = tx_body.closed() => return,
                frame = next_frame(&mut inbound) => match frame {
                    Ok(f) => f,
                    Err(e) => {
                        let _ = tx_body
                            .send(Err(format!("mesh inference stream truncated: {e}")))
                            .await;
                        return;
                    }
                },
            };
            match frame.body {
                Some(inf_frame::Body::Chunk(c)) => {
                    if tx_body.send(Ok(c.data)).await.is_err() {
                        // The consumer walked away: stop (the return
                        // closes the connection).
                        return;
                    }
                }
                Some(inf_frame::Body::End(_)) => return,
                // Tolerated post-header (harmless keepalive).
                Some(inf_frame::Body::Progress(_)) => {}
                _ => {
                    let _ = tx_body
                        .send(Err("unexpected frame in the response body".into()))
                        .await;
                    return;
                }
            }
        }
    });
    Ok(RemoteInferenceReply {
        status,
        headers: resp_header
            .headers
            .into_iter()
            .map(|kv| (kv.name, kv.value))
            .collect(),
        body: rx_body,
    })
}

#[cfg(any(test, feature = "test-registry-count"))]
impl InferenceClient {
    /// The supervisor's count of registered inference connections, both
    /// directions (test builds only: the `test-registry-count` feature).
    /// Every connection is request-scoped, so a seat with no request in
    /// flight answers 0 once its watchers have reported; anything else is a
    /// connection some exit path left open.
    pub async fn registered_connections(&self) -> Result<usize, MeshCallError> {
        let (reply, rx) = oneshot::channel();
        self.tx
            .send(Event::InferenceConnCount { reply })
            .await
            .map_err(|_| MeshCallError::SupervisorStopped)?;
        rx.await.map_err(|_| MeshCallError::SupervisorStopped)
    }
}

/// The outbound dial leg — spawned by the supervisor loop (which minted
/// `envelope`). Dials `proxenos/inference/1`, registers the connection with
/// the loop and waits for its answer (`ConnKind::Inference` — sweep coverage;
/// a mid-dial revocation is the answer no), opens the bidi stream, and hands
/// `(envelope, stream, conn)` to the caller's pump through the oneshot.
///
/// The leg ends when its caller has left, wherever it stands: dropping it ends the
/// dial, and closes the connection once there is one.
pub(crate) async fn dial(
    transport: Arc<IrohTransport>,
    peer: MeshId,
    relay_url: Option<String>,
    hints: Vec<SocketAddr>,
    envelope: CapabilityEnvelope,
    loop_tx: mpsc::Sender<Event>,
    mut reply: oneshot::Sender<DialReply>,
) {
    let leg = dial_and_open(transport, peer, relay_url, hints, envelope, &loop_tx);
    tokio::select! {
        dialed = leg => {
            // Undeliverable, the reply comes back inside the `Err`, which drops the
            // connection with it.
            let _ = reply.send(dialed);
        }
        () = reply.closed() => {}
    }
}

async fn dial_and_open(
    transport: Arc<IrohTransport>,
    peer: MeshId,
    relay_url: Option<String>,
    hints: Vec<SocketAddr>,
    envelope: CapabilityEnvelope,
    loop_tx: &mpsc::Sender<Event>,
) -> DialReply {
    let dial = async {
        match &relay_url {
            Some(url) => {
                transport
                    .dial_with_relay(peer, url, &hints, INFERENCE_ALPN)
                    .await
            }
            None => transport.dial(peer, &hints, INFERENCE_ALPN).await,
        }
    };
    let conn = tokio::time::timeout(FIRST_FRAME_TIMEOUT, dial)
        .await
        .map_err(|_| MeshCallError::Unreachable("dial timed out".into()))?
        .map_err(|e| MeshCallError::Unreachable(e.to_string()))?;
    // Register BEFORE first use: the sweep must cover the stream's whole life,
    // and no stream opens for a peer that left the set during the dial.
    let conn = outbound::register(conn, INFERENCE_DONE, loop_tx).await?;
    // The registry's handle governs the sweep and the watcher's
    // deregistration, and `conn` is the request's: it closes the connection
    // when dropped. A failed open drops it here.
    let stream = open(&conn).await?;
    Ok((envelope, stream, conn))
}

/// The request's stream. A peer that grants none is given as long as one that
/// does not answer.
async fn open(conn: &RequestConn) -> Result<Box<dyn MeshStream>, MeshCallError> {
    tokio::time::timeout(FIRST_FRAME_TIMEOUT, conn.open_stream())
        .await
        .unwrap_or_else(|_| Err(MeshCallError::Unreachable("stream open timed out".into())))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::outbound::testing::{Stalling, registered};

    /// A peer that grants no stream holds the caller for [`FIRST_FRAME_TIMEOUT`]
    /// and no longer.
    #[tokio::test(start_paused = true)]
    async fn a_peer_that_grants_no_stream_is_given_up_after_thirty_seconds() {
        let conn = registered(Stalling::after(Vec::new()), INFERENCE_DONE);
        let started = Instant::now();
        // The outer limit turns a missing one into a failure, not a hang.
        let outcome = tokio::time::timeout(FIRST_FRAME_TIMEOUT * 2, open(&conn))
            .await
            .expect("the open has a limit")
            .map(|_| ());
        assert!(
            matches!(&outcome, Err(MeshCallError::Unreachable(m)) if m == "stream open timed out"),
            "{outcome:?}"
        );
        assert_eq!(started.elapsed(), FIRST_FRAME_TIMEOUT);
    }

    /// Round-trip every inference frame arm through the shared framing —
    /// the encode/decode contract (the stoa `frames_round_trip_every_arm`
    /// idiom). A new frame arm MUST be added here (the wire tags are
    /// append-only from birth).
    #[tokio::test]
    async fn frames_round_trip_every_arm() {
        let frames = vec![
            InfFrame {
                body: Some(inf_frame::Body::Header(InfHeader {
                    envelope: Some(CapabilityEnvelope {
                        payload: vec![1, 2, 3],
                        sig: vec![9; 64],
                    }),
                    pool_id: "00000000-0000-4000-8000-000000000001".into(),
                    flavor: "anthropic".into(),
                    stream: true,
                    headers: vec![InfHeaderKv {
                        name: "anthropic-beta".into(),
                        value: b"context-1".to_vec(),
                    }],
                })),
            },
            InfFrame {
                body: Some(inf_frame::Body::Chunk(InfChunk {
                    data: vec![0xAB; 4096],
                })),
            },
            InfFrame {
                body: Some(inf_frame::Body::End(InfEnd {})),
            },
            InfFrame {
                body: Some(inf_frame::Body::Progress(InfProgress {})),
            },
            InfFrame {
                body: Some(inf_frame::Body::Refused(InfRefused {
                    reason: "insufficient_grant".into(),
                })),
            },
            InfFrame {
                body: Some(inf_frame::Body::RespHeader(InfRespHeader {
                    status: 200,
                    headers: vec![InfHeaderKv {
                        name: "content-type".into(),
                        value: b"text/event-stream".to_vec(),
                    }],
                })),
            },
        ];
        let (mut a, b) = tokio::io::duplex(64 * 1024);
        let mut b = super::frames(b, RESPONSE_FRAME_MAX_LEN);
        for frame in &frames {
            write_frame(&mut a, frame).await.unwrap();
            let got = next_frame(&mut b).await.unwrap();
            assert_eq!(&got, frame);
        }
    }

    /// One stream at the serving seat, and one request at the requester, each against
    /// a peer that the test plays itself.
    mod one_request {
        use std::sync::{Mutex, RwLock};

        use proxenos_ipc::PlainMeshStream;
        use tokio::io::DuplexStream;
        use tokio::time::Instant;

        use super::*;
        use crate::carrier::{Served, testing};
        use crate::coord::{MAX_FRAME_LEN, read_frame};

        const PEER: MeshId = [9; 32];
        const MIB: usize = 1024 * 1024;

        /// Refuses early or late, if it is told to, and says what it was asked.
        #[derive(Default)]
        struct Asked {
            refuse_header: bool,
            refuse_whole: bool,
            /// Never judges a header.
            stalls: bool,
            /// Never gets a refusal's row written.
            slow_row: bool,
            calls: Mutex<Vec<String>>,
            /// Answers without an end.
            talks: bool,
            /// Keeps the places of the bodies it gets, as a copy of one would.
            keeps: Option<Mutex<Vec<Arc<dyn Any + Send + Sync>>>>,
        }

        #[async_trait::async_trait]
        impl InferenceHandler for Asked {
            async fn admit(
                &self,
                peer: MeshId,
                _set: AuthorizedSet,
                header: &InfHeader,
            ) -> Result<(), String> {
                assert_eq!(peer, PEER);
                let call = format!("header {}", header.pool_id);
                self.calls.lock().unwrap().push(call);
                if self.stalls {
                    std::future::pending::<()>().await;
                }
                match self.refuse_header {
                    true => Err("early".to_string()),
                    false => Ok(()),
                }
            }

            async fn refused(&self, peer: MeshId, header: &InfHeader, reason: &'static str) {
                assert_eq!(peer, PEER);
                let call = format!("{reason} {}", header.pool_id);
                self.calls.lock().unwrap().push(call);
                if self.slow_row {
                    std::future::pending::<()>().await;
                }
            }

            async fn serve(
                &self,
                _peer: MeshId,
                _set: AuthorizedSet,
                _header: InfHeader,
                body: RequestBody,
            ) -> InferenceOutcome {
                let call = format!("body {}", body.bytes.len());
                self.calls.lock().unwrap().push(call);
                if let Some(kept) = &self.keeps {
                    kept.lock().unwrap().push(body.place);
                }
                if self.refuse_whole {
                    let reason = "late".to_string();
                    return InferenceOutcome::Refused { reason };
                }
                let (tx, body) = mpsc::channel(1);
                tx.try_send(Ok(b"answer".to_vec())).unwrap();
                if self.talks {
                    tokio::spawn(
                        async move { while tx.send(Ok(vec![b'x'; PIECE])).await.is_ok() {} },
                    );
                }
                InferenceOutcome::Response {
                    status: 200,
                    headers: vec![],
                    body,
                }
            }
        }

        type Serving = (DuplexStream, Arc<Asked>, tokio::task::JoinHandle<()>);

        fn gated(handler: &Arc<Asked>, set: AuthorizedSet) -> Gated<dyn InferenceHandler> {
            let handler: Arc<dyn InferenceHandler> = handler.clone();
            Served::new(handler).behind(testing::gate(PEER, Arc::new(RwLock::new(set))))
        }

        /// The serving seat at work on one stream; the test has the other end. `set`
        /// is the installed one; an empty one admits [`PEER`].
        fn serve_in(set: AuthorizedSet, room: Arc<MemberRoom>, handler: Asked) -> Serving {
            let (theirs, ours) = tokio::io::duplex(64 * 1024);
            let handler = Arc::new(handler);
            let gated = gated(&handler, set);
            let stream = Box::new(PlainMeshStream::new(ours));
            let task = tokio::spawn(async move {
                serve_one_stream(stream, PEER, &gated, &room, true).await;
            });
            (theirs, handler, task)
        }

        fn serve_for(room: &Arc<MemberRoom>, handler: Asked) -> Serving {
            serve_in(AuthorizedSet::default(), room.clone(), handler)
        }

        fn serve(handler: Asked) -> Serving {
            serve_for(&MemberRooms::default().of(PEER), handler)
        }

        impl MemberRoom {
            fn free(&self) -> usize {
                self.bytes.available_permits()
            }

            async fn until_free(&self, wanted: usize) {
                for _ in 0..1000 {
                    if self.free() == wanted {
                        return;
                    }
                    tokio::time::sleep(Duration::from_millis(1)).await;
                }
                panic!("{} free, wanted {wanted}", self.free());
            }
        }

        fn frame(body: inf_frame::Body) -> InfFrame {
            InfFrame { body: Some(body) }
        }

        fn header() -> InfHeader {
            InfHeader {
                pool_id: "p".into(),
                ..Default::default()
            }
        }

        fn chunk(len: usize) -> InfFrame {
            let data = vec![b'x'; len];
            frame(inf_frame::Body::Chunk(InfChunk { data }))
        }

        fn end() -> InfFrame {
            frame(inf_frame::Body::End(InfEnd {}))
        }

        async fn send(to: &mut DuplexStream, frame: &InfFrame) {
            write_frame(to, frame).await.unwrap();
        }

        /// What the seat says next, heartbeats left out.
        async fn next(from: &mut DuplexStream) -> inf_frame::Body {
            loop {
                match read_frame::<_, InfFrame>(from).await.unwrap().body.unwrap() {
                    inf_frame::Body::Progress(_) => {}
                    said => return said,
                }
            }
        }

        fn refused(reason: &str) -> inf_frame::Body {
            let reason = reason.to_string();
            inf_frame::Body::Refused(InfRefused { reason })
        }

        async fn send_header(to: &mut DuplexStream) {
            send(to, &frame(inf_frame::Body::Header(header()))).await;
        }

        /// The seat ends the stream and has said nothing but heartbeats.
        async fn ends_unanswered(mut stream: DuplexStream) {
            loop {
                match read_frame::<_, InfFrame>(&mut stream).await {
                    Ok(frame) => assert_eq!(frame, progress_frame()),
                    Err(_) => return,
                }
            }
        }

        /// The header alone gets the refusal: no byte of the body has to come.
        #[tokio::test(start_paused = true)]
        async fn a_header_is_judged_before_its_body_is_read() {
            let (mut peer, handler, task) = serve(Asked {
                refuse_header: true,
                ..Default::default()
            });
            let started = Instant::now();
            send_header(&mut peer).await;
            assert_eq!(next(&mut peer).await, refused("early"));
            assert_eq!(started.elapsed(), Duration::ZERO);
            drop(peer);
            task.await.unwrap();
            assert_eq!(*handler.calls.lock().unwrap(), ["header p"]);
        }

        /// A seat that cannot judge says so before the requester stops waiting.
        #[tokio::test(start_paused = true)]
        async fn a_header_that_is_not_judged_in_time_is_refused() {
            let (mut peer, _, _task) = serve(Asked {
                stalls: true,
                ..Default::default()
            });
            let started = Instant::now();
            send_header(&mut peer).await;
            assert_eq!(next(&mut peer).await, refused("internal"));
            assert_eq!(started.elapsed(), Duration::from_secs(20));
        }

        /// Nor does it wait for the audit row of a refusal: judging the header may have
        /// taken 20 s already.
        #[tokio::test(start_paused = true)]
        async fn a_refusal_does_not_wait_for_its_row() {
            let slow = Asked {
                slow_row: true,
                ..Default::default()
            };
            let (mut peer, handler, task) = serve_for(&Arc::new(MemberRoom::new(9, 0)), slow);
            let started = Instant::now();
            send_header(&mut peer).await;
            assert_eq!(next(&mut peer).await, refused("saturated"));
            assert_eq!(started.elapsed(), Duration::ZERO);
            assert_eq!(*handler.calls.lock().unwrap(), ["header p", "saturated p"]);
            // The row has its 20 s all the same.
            drop(peer);
            task.await.unwrap();
            assert_eq!(started.elapsed(), JUDGE_TIMEOUT);
        }

        /// A member that is refused all the time gets one line a minute, which says how
        /// often and by which limit.
        #[tokio::test(start_paused = true)]
        async fn the_log_has_one_line_a_minute_about_a_member() {
            let room = MemberRoom::new(9, 9);
            let counts = |away: TurnedAway| (away.connections, away.bodies);
            let first = room.turn_away(|away| away.bodies += 1);
            assert_eq!(first.map(counts), Some((0, 1)));
            for _ in 0..59 {
                tokio::time::advance(Duration::from_secs(1)).await;
                assert!(room.turn_away(|away| away.connections += 1).is_none());
            }
            tokio::time::advance(Duration::from_secs(1)).await;
            let next = room.turn_away(|away| away.bodies += 1);
            assert_eq!(next.map(counts), Some((59, 1)));
        }

        /// What is admitted by its header is judged again with its body.
        #[tokio::test(start_paused = true)]
        async fn a_request_is_judged_again_when_its_body_is_there() {
            for refuse_whole in [true, false] {
                let (mut peer, handler, task) = serve(Asked {
                    refuse_whole,
                    ..Default::default()
                });
                send_header(&mut peer).await;
                send(&mut peer, &chunk(MIB)).await;
                send(&mut peer, &chunk(5)).await;
                send(&mut peer, &end()).await;
                if refuse_whole {
                    assert_eq!(next(&mut peer).await, refused("late"));
                } else {
                    let said = next(&mut peer).await;
                    assert!(matches!(said, inf_frame::Body::RespHeader(_)), "{said:?}");
                }
                drop(peer);
                task.await.unwrap();
                let calls = ["header p", "body 1048581"];
                assert_eq!(*handler.calls.lock().unwrap(), calls);
            }
        }

        /// A requester of an older build writes its whole body before it reads. This
        /// is its code; the pipe holds far less than the body.
        #[tokio::test(start_paused = true)]
        async fn an_older_requester_still_reads_an_early_refusal() {
            let (mut peer, _, task) = serve(Asked {
                refuse_header: true,
                ..Default::default()
            });
            send_header(&mut peer).await;
            for _ in 0..3 {
                send(&mut peer, &chunk(MIB)).await;
            }
            send(&mut peer, &end()).await;
            assert_eq!(next(&mut peer).await, refused("early"));
            // It is done with the stream, and so is the seat.
            let done = Instant::now();
            drop(peer);
            task.await.unwrap();
            assert_eq!(done.elapsed(), Duration::ZERO);
        }

        /// A requester may pause for a minute in the middle of an answer. After that the
        /// seat lets go of it, and with it of the backend.
        #[tokio::test(start_paused = true)]
        async fn a_reader_that_stops_is_let_go_after_a_minute() {
            let (mut peer, _, task) = serve(Asked {
                talks: true,
                ..Default::default()
            });
            send_header(&mut peer).await;
            send(&mut peer, &end()).await;
            let said = next(&mut peer).await;
            assert!(matches!(said, inf_frame::Body::RespHeader(_)), "{said:?}");
            for _ in 0..4 {
                tokio::time::sleep(Duration::from_secs(59)).await;
                // As much as the pipe holds, and more, so that the seat gets on.
                for _ in 0..4 {
                    next(&mut peer).await;
                }
            }
            assert!(!task.is_finished());
            let stopped = Instant::now();
            task.await.unwrap();
            assert_eq!(stopped.elapsed(), Duration::from_secs(60));
        }

        /// A carrier that this seat has taken out of its set is not judged and not
        /// answered.
        #[tokio::test(start_paused = true)]
        async fn a_refused_carrier_s_header_is_not_judged() {
            let another = testing::keyed_set([7; 32]);
            let room = MemberRooms::default().of(PEER);
            let (mut peer, handler, _task) = serve_in(another, room, Asked::default());
            send_header(&mut peer).await;
            ends_unanswered(peer).await;
            assert!(handler.calls.lock().unwrap().is_empty());
        }

        /// Each wait for the requester ends by itself: for the header, for a frame of
        /// the body, whole or in part, and for the rest of what was refused.
        #[tokio::test(start_paused = true)]
        async fn a_silent_header_or_body_ends() {
            let started = Instant::now();
            let (peer, _, _task) = serve(Asked::default());
            ends_unanswered(peer).await;
            assert_eq!(started.elapsed(), Duration::from_secs(30));

            for part in [0, 100] {
                let (mut peer, handler, _task) = serve(Asked::default());
                send_header(&mut peer).await;
                // A frame that comes in time starts the clock anew.
                for _ in 0..2 {
                    tokio::time::sleep(Duration::from_secs(59)).await;
                    send(&mut peer, &chunk(1)).await;
                }
                let bytes = chunk(1000).encode_to_vec();
                if part > 0 {
                    peer.write_u32(bytes.len() as u32).await.unwrap();
                    peer.write_all(&bytes[..part]).await.unwrap();
                }
                let started = Instant::now();
                ends_unanswered(peer).await;
                assert_eq!(started.elapsed(), Duration::from_secs(60), "{part}");
                assert_eq!(*handler.calls.lock().unwrap(), ["header p"]);
            }

            let (mut peer, _, task) = serve(Asked {
                refuse_header: true,
                ..Default::default()
            });
            send_header(&mut peer).await;
            let started = Instant::now();
            task.await.unwrap();
            assert_eq!(started.elapsed(), Duration::from_secs(60));
            assert_eq!(next(&mut peer).await, refused("early"));
        }

        /// A header of exactly `len` bytes, without its length prefix.
        fn header_of(len: usize) -> InfFrame {
            let with = |value: usize| {
                let value = vec![b'x'; value];
                let kv = InfHeaderKv {
                    name: "x".into(),
                    value,
                };
                frame(inf_frame::Body::Header(InfHeader {
                    headers: vec![kv],
                    ..header()
                }))
            };
            let sized = with(len - (with(len).encoded_len() - len));
            assert_eq!(sized.encoded_len(), len);
            sized
        }

        /// A chunk frame of exactly `len` bytes, without its length prefix.
        fn chunk_of(len: usize) -> InfFrame {
            let mut near = (0..32).map(|less| chunk(len - less));
            near.find(|frame| frame.encoded_len() == len).unwrap()
        }

        /// The largest header and the largest frame of a body are served; one byte
        /// more ends the stream, and the claim alone is enough for that.
        #[tokio::test(start_paused = true)]
        async fn a_frame_over_its_limit_ends_the_stream() {
            let (mut peer, handler, _task) = serve(Asked::default());
            send(&mut peer, &header_of(HEADER_MAX_LEN)).await;
            send(&mut peer, &chunk_of(REQUEST_FRAME_MAX_LEN)).await;
            send(&mut peer, &end()).await;
            let said = next(&mut peer).await;
            assert!(matches!(said, inf_frame::Body::RespHeader(_)), "{said:?}");
            assert_eq!(handler.calls.lock().unwrap().len(), 2);

            for claimed in [HEADER_MAX_LEN + 1, MAX_FRAME_LEN as usize] {
                let (mut peer, handler, _task) = serve(Asked::default());
                let started = Instant::now();
                peer.write_u32(claimed as u32).await.unwrap();
                ends_unanswered(peer).await;
                assert_eq!(started.elapsed(), Duration::ZERO);
                assert!(handler.calls.lock().unwrap().is_empty());
            }
            for claimed in [REQUEST_FRAME_MAX_LEN + 1, MAX_FRAME_LEN as usize] {
                let (mut peer, handler, _task) = serve(Asked::default());
                send_header(&mut peer).await;
                let started = Instant::now();
                peer.write_u32(claimed as u32).await.unwrap();
                ends_unanswered(peer).await;
                assert_eq!(started.elapsed(), Duration::ZERO);
                assert_eq!(*handler.calls.lock().unwrap(), ["header p"]);
            }
        }

        /// Nothing may follow the end of a request, not even in the same packet.
        #[tokio::test(start_paused = true)]
        async fn a_request_that_goes_on_past_its_end_is_not_served() {
            let (mut peer, handler, _task) = serve(Asked::default());
            send_header(&mut peer).await;
            let end = end().encode_to_vec();
            let mut bytes = (end.len() as u32).to_be_bytes().to_vec();
            bytes.extend(end);
            bytes.push(0);
            peer.write_all(&bytes).await.unwrap();
            ends_unanswered(peer).await;
            assert_eq!(*handler.calls.lock().unwrap(), ["header p"]);
        }

        /// The numbers that every member gets, and that each has its own.
        #[test]
        fn a_member_has_256_connections_and_256_mib() {
            let mut rooms = MemberRooms::default();
            let room = rooms.of(PEER);
            assert_eq!(room.served.available_permits(), 256);
            assert_eq!(room.free(), 256 * MIB);
            assert_eq!(MEMBER_CONNECTION_LIMIT, 288);
            assert!(Arc::ptr_eq(&room, &rooms.of(PEER)));
            assert!(!Arc::ptr_eq(&room, &rooms.of([7; 32])));
        }

        /// Room for two frames: one that has come, and the next one's. A second request
        /// finds none, and nobody waits; another member has its own.
        #[tokio::test(start_paused = true)]
        async fn a_member_over_its_bytes_is_told_saturated() {
            let all = 2 * REQUEST_FRAME_MAX_LEN;
            let room = Arc::new(MemberRoom::new(9, all));
            let (mut first, first_handler, _task) = serve_for(&room, Asked::default());
            send_header(&mut first).await;
            send(&mut first, &chunk(MIB)).await;
            room.until_free(all - MIB - REQUEST_FRAME_MAX_LEN).await;

            let started = Instant::now();
            let (mut second, handler, _task) = serve_for(&room, Asked::default());
            send_header(&mut second).await;
            assert_eq!(next(&mut second).await, refused("saturated"));
            assert_eq!(started.elapsed(), Duration::ZERO);
            assert_eq!(*handler.calls.lock().unwrap(), ["header p", "saturated p"]);

            let another = Arc::new(MemberRoom::new(9, all));
            let (mut third, _, _task) = serve_for(&another, Asked::default());
            send_header(&mut third).await;
            send(&mut third, &chunk(MIB)).await;
            send(&mut third, &end()).await;
            let said = next(&mut third).await;
            assert!(matches!(said, inf_frame::Body::RespHeader(_)), "{said:?}");

            // The first one's next frame still fits, and the one after it does not.
            send(&mut first, &chunk(MIB)).await;
            assert_eq!(next(&mut first).await, refused("saturated"));
            let calls = ["header p", "saturated p"];
            assert_eq!(*first_handler.calls.lock().unwrap(), calls);
            assert_eq!(room.free(), all, "its body is gone, though it still writes");
        }

        /// However a request ends, its member's room is whole again.
        #[tokio::test(start_paused = true)]
        async fn each_end_of_a_request_gives_its_room_back() {
            for end_by in ["served", "refused", "malformed", "past", "silent", "gone"] {
                let room = MemberRooms::default().of(PEER);
                let (mut peer, _, task) = serve_for(
                    &room,
                    Asked {
                        refuse_whole: end_by == "refused",
                        ..Default::default()
                    },
                );
                send_header(&mut peer).await;
                send(&mut peer, &chunk(5)).await;
                room.until_free(256 * MIB - 5 - REQUEST_FRAME_MAX_LEN).await;
                match end_by {
                    "served" | "refused" => {
                        send(&mut peer, &end()).await;
                        next(&mut peer).await;
                    }
                    "malformed" => {
                        send_header(&mut peer).await;
                        assert_eq!(next(&mut peer).await, refused("malformed"));
                    }
                    "past" => {
                        send(&mut peer, &end()).await;
                        send(&mut peer, &chunk(1)).await;
                    }
                    "silent" => ends_unanswered(peer).await,
                    _ => drop(peer),
                }
                room.until_free(256 * MIB).await;
                task.abort();
            }
        }

        /// A copy of a body may outlive its request and its connection. It keeps its
        /// place, also for a member that comes back.
        #[tokio::test(start_paused = true)]
        async fn a_body_keeps_its_place_while_somebody_holds_it() {
            let mut rooms = MemberRooms::default();
            let (mut peer, handler, task) = serve_for(
                &rooms.of(PEER),
                Asked {
                    keeps: Some(Mutex::default()),
                    ..Default::default()
                },
            );
            send_header(&mut peer).await;
            send(&mut peer, &chunk(MIB)).await;
            send(&mut peer, &end()).await;
            next(&mut peer).await;
            drop(peer);
            task.await.unwrap();
            assert_eq!(rooms.of(PEER).free(), 255 * MIB);

            handler.keeps.as_ref().unwrap().lock().unwrap().clear();
            assert_eq!(rooms.of(PEER).free(), 256 * MIB);
            // Who has nothing here takes no room in the map either.
            rooms.of([7; 32]);
            assert_eq!(rooms.0.len(), 1);
        }

        /// A connection that hands out one stream, and ends when the test says so.
        struct OneStream {
            stream: Mutex<Option<Box<dyn MeshStream>>>,
            over: Semaphore,
        }

        #[async_trait::async_trait]
        impl MeshConn for OneStream {
            fn peer_id(&self) -> MeshId {
                PEER
            }
            fn alpn(&self) -> Vec<u8> {
                INFERENCE_ALPN.to_vec()
            }
            fn path(&self) -> proxenos_ipc::PathMetrics {
                proxenos_ipc::PathMetrics::default()
            }
            fn rx_datagrams(&self) -> u64 {
                0
            }
            async fn open_stream(&self) -> Result<Box<dyn MeshStream>, proxenos_ipc::MeshError> {
                unreachable!("a serving seat opens none")
            }
            async fn accept_stream(&self) -> Result<Box<dyn MeshStream>, proxenos_ipc::MeshError> {
                if let Some(stream) = self.stream.lock().unwrap().take() {
                    return Ok(stream);
                }
                let _over = self.over.acquire().await;
                Err(proxenos_ipc::MeshError::Stream("over".into()))
            }
            fn close(&self, _code: u32, _reason: &[u8]) {}
            async fn closed(&self) -> proxenos_ipc::CloseCause {
                std::future::pending().await
            }
        }

        /// Past the connections that are served, a request is told so from its header,
        /// and is not judged. A connection that ends makes room for the next.
        #[tokio::test(start_paused = true)]
        async fn a_member_over_its_connections_is_told_saturated() {
            let room = Arc::new(MemberRoom::new(1, MEMBER_BODY_BYTES));
            let handler = Arc::new(Asked::default());
            let connect = || {
                let (theirs, ours) = tokio::io::duplex(64 * 1024);
                let conn = Arc::new(OneStream {
                    stream: Mutex::new(Some(Box::new(PlainMeshStream::new(ours)))),
                    over: Semaphore::new(0),
                });
                let task = tokio::spawn(serve_inference_conn(
                    conn.clone(),
                    gated(&handler, AuthorizedSet::default()),
                    room.clone(),
                    IDLE_CONNECTION_LINGER,
                ));
                (theirs, conn, task)
            };
            let (first, conn, task) = connect();
            tokio::time::sleep(Duration::from_millis(1)).await;
            let (mut second, ..) = connect();
            send_header(&mut second).await;
            assert_eq!(next(&mut second).await, refused("saturated"));
            assert_eq!(*handler.calls.lock().unwrap(), ["saturated p"]);

            drop(first);
            conn.over.add_permits(1);
            task.await.unwrap();
            let (mut third, ..) = connect();
            send_header(&mut third).await;
            send(&mut third, &end()).await;
            let said = next(&mut third).await;
            assert!(matches!(said, inf_frame::Body::RespHeader(_)), "{said:?}");
        }

        /// A body in frames of one byte takes no more memory than its length and one
        /// piece, and comes out as it went in.
        #[test]
        fn a_body_in_tiny_frames_takes_its_length() {
            let room = MemberRooms::default().of(PEER);
            let mut body = Gathered {
                pieces: Vec::new(),
                held: room.take(0).unwrap(),
            };
            let sent: Vec<u8> = (0..300_000u32).map(|n| n as u8).collect();
            let (tiny, large) = sent.split_at(100_000);
            for part in tiny.chunks(1).chain(large.chunks(150_000)) {
                body.push(part, room.take(REQUEST_FRAME_MAX_LEN).unwrap());
            }
            assert_eq!(body.len(), sent.len());
            assert_eq!(room.free(), 256 * MIB - sent.len());
            let taken: usize = body.pieces.iter().map(Vec::capacity).sum();
            assert!(taken < sent.len() + PIECE, "{taken}");
            assert_eq!(body.finish(room).bytes, sent);
        }

        /// Our own request over a stream whose other end is the test.
        fn ask(
            head: InfHeader,
            body: usize,
        ) -> (
            DuplexStream,
            tokio::task::JoinHandle<Result<RemoteInferenceReply, MeshCallError>>,
        ) {
            let (theirs, ours) = tokio::io::duplex(64 * 1024);
            let stream = Box::new(PlainMeshStream::new(ours));
            let task =
                tokio::spawn(async move { exchange(stream, (), head, &vec![b'x'; body]).await });
            (theirs, task)
        }

        /// A peer that refuses and reads no further ends the upload.
        #[tokio::test(start_paused = true)]
        async fn a_refusal_ends_our_upload() {
            let (mut peer, asked) = ask(header(), 3 * MIB);
            let first: InfFrame = read_frame(&mut peer).await.unwrap();
            assert_eq!(first, frame(inf_frame::Body::Header(header())));
            send(&mut peer, &progress_frame()).await;
            send(&mut peer, &refused_frame("early")).await;
            let got = tokio::time::timeout(Duration::from_secs(1), asked).await;
            let got = got.expect("it goes on writing").unwrap();
            assert!(
                matches!(&got, Err(MeshCallError::Refused(r)) if r == "early"),
                "{got:?}"
            );
        }

        /// A peer that stops reading and says nothing ends it too, after 60 s.
        #[tokio::test(start_paused = true)]
        async fn a_peer_that_stops_reading_ends_our_upload() {
            let (mut peer, asked) = ask(header(), 3 * MIB);
            next(&mut peer).await;
            // Each frame has its own 60 s.
            tokio::time::sleep(Duration::from_secs(59)).await;
            next(&mut peer).await;
            let started = Instant::now();
            let got = tokio::time::timeout(Duration::from_secs(600), asked).await;
            let got = got.expect("it goes on writing").unwrap();
            assert!(matches!(got, Err(MeshCallError::Unreachable(_))), "{got:?}");
            assert_eq!(started.elapsed(), Duration::from_secs(60));
        }

        /// The 30 s for the first answer start when the body is written: a slow line
        /// does not use them up.
        #[tokio::test(start_paused = true)]
        async fn a_slow_upload_leaves_the_whole_wait_for_the_answer() {
            let (mut peer, asked) = ask(header(), 2 * MIB);
            // The header and two parts. The end is written as soon as they are read.
            for _ in 0..3 {
                tokio::time::sleep(Duration::from_secs(20)).await;
                read_frame::<_, InfFrame>(&mut peer).await.unwrap();
            }
            assert_eq!(read_frame::<_, InfFrame>(&mut peer).await.unwrap(), end());
            tokio::time::sleep(Duration::from_secs(29)).await;
            let head = InfRespHeader {
                status: 200,
                headers: vec![],
            };
            send(&mut peer, &frame(inf_frame::Body::RespHeader(head))).await;
            assert_eq!(asked.await.unwrap().unwrap().status, 200);
        }

        /// A frame of 2 MiB is taken. One byte more is a broken answer: before the
        /// response header the request has failed, after it the body is cut off.
        #[tokio::test(start_paused = true)]
        async fn a_response_frame_over_two_mib_is_a_broken_answer() {
            let response = || {
                frame(inf_frame::Body::RespHeader(InfRespHeader {
                    status: 200,
                    headers: vec![],
                }))
            };
            let over = 2 * MIB as u32 + 1;
            // The answer comes when the request is there.
            let asked_whole = async || {
                let (mut peer, asked) = ask(header(), 0);
                next(&mut peer).await;
                assert_eq!(next(&mut peer).await, inf_frame::Body::End(InfEnd {}));
                (peer, asked)
            };
            // From the length alone: nothing more of the frame is sent.
            let at_once = Duration::from_secs(1);
            let (mut peer, asked) = asked_whole().await;
            peer.write_u32(over).await.unwrap();
            let got = tokio::time::timeout(at_once, asked).await;
            let got = got.expect("it waits for the frame").unwrap();
            assert!(matches!(got, Err(MeshCallError::Unreachable(_))), "{got:?}");

            let (mut peer, asked) = asked_whole().await;
            send(&mut peer, &response()).await;
            let mut body = asked.await.unwrap().unwrap().body;
            let largest = chunk_of(2 * MIB);
            send(&mut peer, &largest).await;
            let Some(inf_frame::Body::Chunk(sent)) = largest.body else {
                unreachable!()
            };
            // Not assert_eq, which would print 2 MiB.
            assert!(body.recv().await == Some(Ok(sent.data)), "a frame of 2 MiB");
            peer.write_u32(over).await.unwrap();
            let got = tokio::time::timeout(at_once, body.recv()).await;
            let got = got.expect("it waits for the rest of the frame");
            assert!(matches!(got, Some(Err(_))), "{got:?}");
            assert_eq!(body.recv().await, None);
        }

        /// An answer may have 1024 headers. With one more the request has failed.
        #[tokio::test(start_paused = true)]
        async fn an_answer_with_too_many_headers_is_a_broken_one() {
            for (count, taken) in [(1024, true), (1025, false)] {
                let (mut peer, asked) = ask(header(), 0);
                next(&mut peer).await;
                next(&mut peer).await;
                let one = InfHeaderKv {
                    name: "x".into(),
                    value: vec![],
                };
                let answer = inf_frame::Body::RespHeader(InfRespHeader {
                    status: 200,
                    headers: vec![one; count],
                });
                send(&mut peer, &frame(answer)).await;
                match asked.await.unwrap() {
                    Ok(reply) => assert!(taken && reply.headers.len() == count),
                    Err(e) => assert!(!taken && matches!(e, MeshCallError::Protocol(_)), "{e:?}"),
                }
            }
        }

        /// Headers that no seat would read are not sent.
        #[tokio::test(start_paused = true)]
        async fn our_own_header_over_the_limit_is_a_local_error() {
            for (len, sent) in [(HEADER_MAX_LEN, true), (HEADER_MAX_LEN + 1, false)] {
                let Some(inf_frame::Body::Header(head)) = header_of(len).body else {
                    unreachable!()
                };
                let (mut peer, asked) = ask(head, 0);
                let first = read_frame::<_, InfFrame>(&mut peer).await;
                assert_eq!(first.is_ok(), sent, "{len}");
                if !sent {
                    let got = asked.await.unwrap();
                    assert!(matches!(got, Err(MeshCallError::Protocol(_))), "{got:?}");
                }
            }
        }
    }

    /// The frame codec property block (the standing table+proptest pair; the
    /// stoa in-module precedent keeps it out of a new test binary — the macOS
    /// test-binary budget).
    mod frame_proptest {
        use super::*;
        use proptest::prelude::*;

        proptest! {
            #![proptest_config(ProptestConfig::with_cases(256))]

            #[test]
            fn header_kv_and_chunks_round_trip(
                name in "[a-z-]{1,24}",
                value in proptest::collection::vec(any::<u8>(), 0..512),
                data in proptest::collection::vec(any::<u8>(), 0..4096),
                pool in "[0-9a-f-]{1,36}",
                flavor in "[a-z_]{1,24}",
                stream in any::<bool>(),
                status in any::<u16>(),
                reason in "[a-z_]{1,24}",
            ) {
                let rt = tokio::runtime::Builder::new_current_thread()
                    .enable_all()
                    .build()
                    .unwrap();
                rt.block_on(async {
                    let frames = vec![
                        InfFrame { body: Some(inf_frame::Body::Header(InfHeader {
                            envelope: None,
                            pool_id: pool.clone(),
                            flavor: flavor.clone(),
                            stream,
                            headers: vec![InfHeaderKv { name: name.clone(), value: value.clone() }],
                        })) },
                        InfFrame { body: Some(inf_frame::Body::Chunk(InfChunk { data: data.clone() })) },
                        InfFrame { body: Some(inf_frame::Body::RespHeader(InfRespHeader {
                            status: u32::from(status),
                            headers: vec![InfHeaderKv { name: name.clone(), value: value.clone() }],
                        })) },
                        InfFrame { body: Some(inf_frame::Body::Refused(InfRefused { reason: reason.clone() })) },
                    ];
                    let (mut a, b) = tokio::io::duplex(64 * 1024);
                    let mut b = super::super::frames(b, RESPONSE_FRAME_MAX_LEN);
                    for frame in &frames {
                        write_frame(&mut a, frame).await.unwrap();
                        let got = next_frame(&mut b).await.unwrap();
                        assert_eq!(&got, frame);
                    }
                });
            }
        }
    }
}
