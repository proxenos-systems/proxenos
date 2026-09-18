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
//! in-flight generation dies mid-stream. Like the a2a module this crate
//! carries the WIRE only and stays audit-free and grant-blind: the injected
//! [`InferenceHandler`] (the daemon, wrapping its serve-core) runs the whole
//! gate and writes the seat's audit chain.
//!
//! Frame protocol (chunked-SYMMETRIC — vision request bodies routinely
//! exceed one frame; tags append-only from birth; per-frame cap =
//! [`crate::coord::MAX_FRAME_LEN`], the shared framing): request
//! `InfHeader · InfChunk* · InfEnd`; response `InfProgress* · (InfRefused |
//! InfRespHeader · InfChunk* · InfEnd)`. ONE request per bidi stream; a
//! connection may carry sequential streams (in practice the requester dials
//! per request). The stream semantics are a two-way door behind the ALPN
//! version.
//!
//! Timeouts + heartbeats. The serving side emits `InfProgress` on a ~10 s
//! cadence from stream accept until the first response frame; the requester
//! bounds dial+first-frame at ~30 s (the a2a parity) then applies a ~60 s
//! per-frame gap timeout reset by ANY frame, `InfProgress` included.
//! `InfRefused` and a pre-header gap timeout are before-first-byte (the
//! requester's chain walks on); after `InfRespHeader` everything is
//! verbatim — a stream that dies mid-body is truncation (no `InfEnd`),
//! never a retry. Post-header there is no application timeout.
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

use std::net::SocketAddr;
use std::sync::{Arc, PoisonError, RwLock};
use std::time::Duration;

use prost::Message;
use proxenos_ipc::{IrohTransport, MeshConn, MeshId, MeshStream, MeshTransport};
use proxenos_mesh_cert::{AuthorizedSet, CapabilityEnvelope, INFERENCE_ENVELOPE_TTL_SECS};
use tokio::sync::{mpsc, oneshot};

use crate::a2a::A2aCallError;
use crate::coord::{read_frame, write_frame};
use crate::supervisor::{Event, hex};
use crate::{CLOSE_SHUTDOWN, INFERENCE_ALPN};

/// Bound on the dial and on the wait for the FIRST response frame (the a2a
/// `CALL_TIMEOUT` parity) — a wedged peer must not park a dispatch arm.
const FIRST_FRAME_TIMEOUT: Duration = Duration::from_secs(30);

/// The pre-header per-frame gap timeout, reset by ANY frame (`InfProgress`
/// included — the heartbeat's whole point). Generous against the ~10 s
/// serving cadence: several consecutive lost heartbeats mean the peer is
/// gone, and the reject is still before-first-byte.
const PRE_HEADER_GAP_TIMEOUT: Duration = Duration::from_secs(60);

/// The serving side's `InfProgress` cadence — comfortably inside the ~30 s
/// QUIC idle timeout it exists to outlive.
const PROGRESS_INTERVAL: Duration = Duration::from_secs(10);

/// Outbound chunk size — well under [`crate::coord::MAX_FRAME_LEN`] with
/// prost framing overhead to spare.
const CHUNK_BYTES: usize = 1024 * 1024;

// Cap on one collected request body (the sum of `InfChunk` payloads). Exceeding
// it refuses `malformed` (the shape-error reuse). The constant lives in
// `proxenos-types` because the endpoint's two ingresses enforce the SAME bound
// and are CI-forbidden from depending on this crate.
use proxenos_types::MAX_REQUEST_BODY_BYTES;

/// What the supervisor's dial leg hands the client's pump through the
/// oneshot: the loop-minted envelope + the opened bidi stream.
pub(crate) type DialReply = Result<(CapabilityEnvelope, Box<dyn MeshStream>), A2aCallError>;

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

// =============================================================================
// The serving side
// =============================================================================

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
    /// Serve one stream from the TLS-verified `peer`. `set` is the seat's
    /// CURRENT installed [`AuthorizedSet`], snapshotted per stream — every
    /// stream start re-verifies against it (authority is never cached).
    /// The handler runs the full gate (clauses 1–4, the two-phase clause 5,
    /// target validation, saturation) and owns all auditing; `body` is the
    /// collected request body, forwarded to the handler VERBATIM (the
    /// handler's serve-core does the ONE model rewrite).
    async fn serve(
        &self,
        peer: MeshId,
        set: AuthorizedSet,
        header: InfHeader,
        body: Vec<u8>,
    ) -> InferenceOutcome;
}

/// Serve sequential inference streams on one accepted connection until it
/// closes (peer close, idle timeout, or the epoch sweep's teardown — the
/// registry watcher reports closure; this loop just exits).
pub(crate) async fn serve_inference_conn(
    conn: Arc<dyn MeshConn>,
    handler: Arc<dyn InferenceHandler>,
    authorized: Arc<RwLock<AuthorizedSet>>,
) {
    let peer = conn.peer_id();
    loop {
        let stream = match conn.accept_stream().await {
            Ok(s) => s,
            // Connection closing/closed — the watcher attributes the cause.
            Err(_) => return,
        };
        // Per-stream errors drop THAT stream and keep accepting: a broken
        // stream is not a broken connection (conn death surfaces at the
        // accept above).
        serve_one_stream(stream, peer, &handler, &authorized).await;
    }
}

/// One stream: header → collect body → gate+serve under heartbeats → relay.
///
/// The stream is SPLIT (read/write halves) so the relay loop can hold a
/// read probe while writing: after the requester's `InfEnd` nothing more
/// legitimately arrives inbound, so ANY probe completion — reset, close,
/// or a protocol-violating frame — aborts the relay. That is the middle
/// hop of the three-hop cancel: a vanished requester is noticed while the
/// backend is silent, not just at the next write.
async fn serve_one_stream(
    stream: Box<dyn MeshStream>,
    peer: MeshId,
    handler: &Arc<dyn InferenceHandler>,
    authorized: &Arc<RwLock<AuthorizedSet>>,
) {
    let (mut rd, mut wr) = tokio::io::split(stream);
    let first: InfFrame = match read_frame(&mut rd).await {
        Ok(f) => f,
        Err(e) => {
            tracing::debug!(target: "mesh", peer = %hex(&peer), error = %e, "inference header frame error");
            return;
        }
    };
    let Some(inf_frame::Body::Header(header)) = first.body else {
        let _ = write_frame(&mut wr, &refused_frame("malformed")).await;
        return;
    };

    // Collect the request body. The requester is actively writing here, so
    // the QUIC idle timeout covers a vanished peer; the size cap covers a
    // runaway one.
    let mut body: Vec<u8> = Vec::new();
    loop {
        let frame: InfFrame = match read_frame(&mut rd).await {
            Ok(f) => f,
            Err(e) => {
                tracing::debug!(target: "mesh", peer = %hex(&peer), error = %e, "inference body frame error");
                return;
            }
        };
        match frame.body {
            Some(inf_frame::Body::Chunk(c)) => {
                if body.len().saturating_add(c.data.len()) > MAX_REQUEST_BODY_BYTES {
                    let _ = write_frame(&mut wr, &refused_frame("malformed")).await;
                    return;
                }
                body.extend_from_slice(&c.data);
            }
            Some(inf_frame::Body::End(_)) => break,
            _ => {
                let _ = write_frame(&mut wr, &refused_frame("malformed")).await;
                return;
            }
        }
    }

    // Post-`InfEnd`, the inbound half goes silent by protocol: this probe
    // completes ONLY on reset/close/violation — the requester-vanished
    // signal for both loops below. (Its partial state is never resumed
    // after a cancel-less select win, because every completion aborts.)
    let reset_probe = read_frame::<_, InfFrame>(&mut rd);
    tokio::pin!(reset_probe);

    // The gate + serve run under the heartbeat: `InfProgress` every ~10 s
    // from here until the first response frame keeps the silent windows
    // (envelope gate, ensure_loaded, backend first-byte) alive past the
    // untouched QUIC idle timeout.
    let set = authorized
        .read()
        .unwrap_or_else(PoisonError::into_inner)
        .clone();
    let handler_fut = handler.serve(peer, set, header, body);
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
                if write_frame(&mut wr, &progress_frame()).await.is_err() {
                    return;
                }
            }
        }
    };

    match outcome {
        InferenceOutcome::Refused { reason } => {
            let _ = write_frame(&mut wr, &refused_frame(&reason)).await;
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
            if write_frame(&mut wr, &head).await.is_err() {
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
                            if write_frame(&mut wr, &frame).await.is_err() {
                                return;
                            }
                        }
                    }
                    // Upstream truncation: end the stream WITHOUT InfEnd —
                    // the requester surfaces it as truncation, never a
                    // retry.
                    Some(Err(e)) => {
                        tracing::debug!(target: "mesh", peer = %hex(&peer), error = %e, "inference upstream truncated");
                        return;
                    }
                    None => break,
                }
            }
            let _ = write_frame(
                &mut wr,
                &InfFrame {
                    body: Some(inf_frame::Body::End(InfEnd {})),
                },
            )
            .await;
        }
    }
}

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
/// between `start` and `run` — the [`crate::A2aClient`] pattern. The loop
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
    /// (`ConnKind::Inference`) so the epoch sweep governs its life; it is
    /// never explicitly closed here (an idle survivor dies to the untouched
    /// QUIC idle timeout and deregisters via its watcher).
    pub async fn serve_remote(
        &self,
        request: RemoteInferenceRequest,
    ) -> Result<RemoteInferenceReply, A2aCallError> {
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
            .map_err(|_| A2aCallError::SupervisorStopped)?;
        let (envelope, mut stream) = rx.await.map_err(|_| A2aCallError::SupervisorStopped)??;

        // The pump — on THIS task, never the loop's. Request out:
        let head = InfFrame {
            body: Some(inf_frame::Body::Header(InfHeader {
                envelope: Some(envelope),
                pool_id: request.pool_id,
                flavor: request.flavor,
                stream: request.stream,
                headers: request
                    .headers
                    .into_iter()
                    .map(|(name, value)| InfHeaderKv { name, value })
                    .collect(),
            })),
        };
        write_frame(&mut stream, &head)
            .await
            .map_err(|e| A2aCallError::Unreachable(e.to_string()))?;
        for chunk in request.body.chunks(CHUNK_BYTES) {
            let frame = InfFrame {
                body: Some(inf_frame::Body::Chunk(InfChunk {
                    data: chunk.to_vec(),
                })),
            };
            write_frame(&mut stream, &frame)
                .await
                .map_err(|e| A2aCallError::Unreachable(e.to_string()))?;
        }
        write_frame(
            &mut stream,
            &InfFrame {
                body: Some(inf_frame::Body::End(InfEnd {})),
            },
        )
        .await
        .map_err(|e| A2aCallError::Unreachable(e.to_string()))?;

        // Response in: dial+first-frame ≈30 s, then the ~60 s gap reset by
        // any frame (heartbeats included) until the header.
        let mut window = FIRST_FRAME_TIMEOUT;
        let resp_header = loop {
            let frame: InfFrame = tokio::time::timeout(window, read_frame(&mut stream))
                .await
                .map_err(|_| A2aCallError::Unreachable("inference response timed out".into()))?
                .map_err(|e| A2aCallError::Unreachable(e.to_string()))?;
            match frame.body {
                Some(inf_frame::Body::Progress(_)) => {
                    window = PRE_HEADER_GAP_TIMEOUT;
                }
                Some(inf_frame::Body::Refused(r)) => return Err(A2aCallError::Refused(r.reason)),
                Some(inf_frame::Body::RespHeader(h)) => break h,
                _ => {
                    return Err(A2aCallError::Protocol(
                        "unexpected frame before the response header".into(),
                    ));
                }
            }
        };
        let status = u16::try_from(resp_header.status)
            .map_err(|_| A2aCallError::Protocol("response status out of range".into()))?;

        // After the header everything is verbatim: a reader task feeds the
        // channel until InfEnd (clean) or an error (truncation — no retry,
        // no application timeout; a stalled stream is the QUIC idle
        // timeout's to kill). Receiver drop stops the reader, dropping the
        // stream — the QUIC reset propagates the cancel to the serving
        // seat.
        let (tx_body, rx_body) = mpsc::channel::<Result<Vec<u8>, String>>(16);
        tokio::spawn(async move {
            loop {
                // Notice the consumer walking away even while blocked on a
                // silent read (the first hop of the three-hop cancel):
                // returning drops the stream, and the QUIC reset carries the
                // abort to the serving seat. (The abandoned partial read is
                // never resumed — the stream drops with it.)
                let frame: InfFrame = tokio::select! {
                    _ = tx_body.closed() => return,
                    frame = read_frame(&mut stream) => match frame {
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
                            // The consumer walked away: drop the stream (the
                            // reset propagates) and stop.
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
}

/// The outbound dial leg — spawned by the supervisor loop (which minted
/// `envelope`). Dials `proxenos/inference/1`, funnels the connection back
/// into the loop for registration (`ConnKind::Inference` — sweep coverage;
/// the loop's insert-then-check covers a mid-dial revocation), opens the
/// bidi stream, and hands `(envelope, stream)` to the caller's pump through
/// the oneshot.
pub(crate) async fn dial(
    transport: Arc<IrohTransport>,
    peer: MeshId,
    relay_url: Option<String>,
    hints: Vec<SocketAddr>,
    envelope: CapabilityEnvelope,
    loop_tx: mpsc::Sender<Event>,
    reply: oneshot::Sender<DialReply>,
) {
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
    let conn = match tokio::time::timeout(FIRST_FRAME_TIMEOUT, dial).await {
        Ok(Ok(c)) => c,
        Ok(Err(e)) => {
            let _ = reply.send(Err(A2aCallError::Unreachable(e.to_string())));
            return;
        }
        Err(_) => {
            let _ = reply.send(Err(A2aCallError::Unreachable("dial timed out".into())));
            return;
        }
    };
    let conn: Arc<dyn MeshConn> = Arc::from(conn);
    // Register BEFORE first use: the sweep must cover the stream's whole
    // life (register()'s insert-then-check tears down a revoked peer's
    // fresh conn immediately, killing the stream below).
    if loop_tx
        .send(Event::InferenceOutbound { conn: conn.clone() })
        .await
        .is_err()
    {
        conn.close(CLOSE_SHUTDOWN, b"shutdown");
        let _ = reply.send(Err(A2aCallError::SupervisorStopped));
        return;
    }
    match conn.open_stream().await {
        Ok(stream) => {
            let _ = reply.send(Ok((envelope, stream)));
        }
        Err(e) => {
            let _ = reply.send(Err(A2aCallError::Unreachable(e.to_string())));
        }
    }
    // The registry owns the connection from here (watcher + sweep); this
    // leg deliberately drops its handle without closing.
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Round-trip every inference frame arm through the shared framing —
    /// the encode/decode contract (the a2a `frames_round_trip_every_arm`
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
        let (mut a, mut b) = tokio::io::duplex(64 * 1024);
        for frame in &frames {
            write_frame(&mut a, frame).await.unwrap();
            let got: InfFrame = read_frame(&mut b).await.unwrap();
            assert_eq!(&got, frame);
        }
    }

    /// The frame codec property block (the standing table+proptest pair; the
    /// a2a in-module precedent keeps it out of a new test binary — the macOS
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
                    let (mut a, mut b) = tokio::io::duplex(64 * 1024);
                    for frame in &frames {
                        write_frame(&mut a, frame).await.unwrap();
                        let got: InfFrame = read_frame(&mut b).await.unwrap();
                        assert_eq!(&got, frame);
                    }
                });
            }
        }
    }
}
