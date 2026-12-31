// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! The `proxenos/stoa/1` protocol — the fleet operations, one seat's
//! envelope-gated audit and pool reads of another. Built at byzantion/3.2 on
//! `proxenos/a2a/1`; moved to its own ALPN by stoa (owed release-readiness
//! t13/104) with its frames, envelope and gates unchanged.
//!
//! Every stoa operation presents a signed capability envelope
//! ([`proxenos_mesh_cert::CapabilityEnvelope`]) verified on the serving seat
//! against its OWN installed [`AuthorizedSet`] under the phase-3 PRD's
//! five-clause contract. This crate carries the WIRE (frames + the serving
//! loop + the outbound round-trip) and stays audit-free and grant-blind: the
//! injected [`StoaHandler`] (the daemon, wrapping its kernel) runs the whole
//! gate — clauses 1–4 via [`proxenos_mesh_cert::verify_envelope`], clause 5
//! on the opaque grant bytes — and writes the seat's audit chain. Grant
//! bytes are opaque END TO END here (the mesh-cert posture: no capabilities
//! dependency, no grant decode).
//!
//! Stream semantics (a two-way door behind the ALPN version; tags
//! append-only from birth): ONE request frame → ONE response frame per
//! client-opened bidi stream, or none when the carrier check refuses the
//! peer; a connection may carry sequential streams; an
//! unexpected or absent op refuses, never hangs. Framing is the coord.rs
//! length-prefixed prost discipline ([`crate::coord::MAX_FRAME_LEN`]-capped)
//! — shared helpers, same cap.
//!
//! Connections are REQUEST-SCOPED by design: the outbound side dials, runs
//! one stream, and closes — redial is the posture, nothing assumes a
//! held-open stoa connection. The close is load-bearing: iroh's transport
//! keepalive holds a reachable peer's idle connection open past the QUIC
//! idle timeout (the `inference` module docs; the M1.3 idle-timeout lesson
//! holds only for an unreachable peer), so nothing else would end it.
//! Stoa connections register in the supervisor registry, in both directions,
//! so the epoch sweep tears them down like any other; they carry NO presence
//! machinery (no pinger/attendant, no presence derivation input). The
//! outbound side registers BEFORE it opens its stream and sends nothing until
//! the registration answers yes (the `outbound` module).

use std::net::SocketAddr;
use std::sync::Arc;
use std::time::Duration;

use prost::Message;
use proxenos_ipc::{IrohTransport, MeshConn, MeshId, MeshTransport};
use proxenos_mesh_cert::{AuthorizedSet, CapabilityEnvelope};
use tokio::sync::{mpsc, oneshot};

use crate::carrier::Gated;
use crate::coord::{read_frame, write_frame};
use crate::outbound::{self, RequestConn};
use crate::supervisor::{Event, hex};
use crate::{CLOSE_PROTOCOL_ERROR, MeshCallError, STOA_ALPN};

/// Bound on one stoa phase: outbound the dial, sending the request and the response
/// wait, each by itself; on the serving side a request's arrival and its answer's
/// write. The redial-machinery bound reused; a wedged peer must not park a dispatch
/// arm or a serving loop forever.
const CALL_TIMEOUT: Duration = Duration::from_secs(30);
// A dial under this bound must not outlast the accept side's handshake deadline;
// by relay to a seat it can (`SEAT_RELAYED_HANDSHAKE_DEADLINE`).
const _: () =
    assert!(CALL_TIMEOUT.as_nanos() <= proxenos_ipc::INBOUND_HANDSHAKE_DEADLINE.as_nanos());

/// The requester's close reason for its request-scoped connection — what the
/// serving seat's `conn_closed` line names.
const STOA_DONE: &[u8] = b"stoa-done";

/// One stoa request: the presented capability envelope + the operation it
/// authorizes. Tags append-only from birth.
#[derive(Clone, PartialEq, Message)]
pub struct StoaRequest {
    /// The signed capability envelope (absent = refused `malformed` by the
    /// handler — never a protocol hang).
    #[prost(message, optional, tag = "1")]
    pub envelope: Option<CapabilityEnvelope>,
    /// The requested operation (absent/unknown = refused).
    #[prost(oneof = "stoa_request::Op", tags = "2, 3")]
    pub op: Option<stoa_request::Op>,
}

/// The [`StoaRequest`] operation arms. Tags append-only.
///
/// **Before adding a GRANT-READ op here, mint a narrower grant for it.**
/// (gortyn/1.1, ADR 0029 — the one fail-OPEN coupling in this vocabulary.)
///
/// Each op's envelope must dominate the SAME grant the local gate for that read
/// demands, which is what keeps a delegated read from out-ranking its local
/// twin. The local installed-grants read (IPC tag 99) is gated on
/// `SystemMetadata`, because on a single-operator seat a narrower grant would
/// protect nobody. Adding `QueryInstalledGrants` here under the domination rule
/// would therefore hand it `SystemMetadata` too — and **every fleet peer
/// already holding a `query_audit` envelope would gain the peer seat's binding
/// graph** (which peers may dial SSH in, which providers and models are
/// authorized, every grant's class, subject, window and budget) with no new
/// authorization decision anywhere.
///
/// That is the whole failure: it is not a refusal to write, it is an existing
/// credential silently widening. Mint the narrower grant FIRST, gate tag 99 on
/// it, and only then add the op.
pub mod stoa_request {
    /// One operation kind.
    #[derive(Clone, PartialEq, ::prost::Oneof)]
    pub enum Op {
        /// The cross-node audit read (byzantion/3.2's first op): the
        /// existing `QueryAuditLog` shapes, served under envelope authority.
        #[prost(message, tag = "2")]
        QueryAudit(proxenos_proto::ipc::QueryAuditLogRequest),
        /// The fleet-view pool read (byzantion/4.2): the serving seat's
        /// cross-node backend views + pool projections.
        #[prost(message, tag = "3")]
        QueryPools(super::StoaQueryPoolsRequest),
    }
}

/// One stoa response. Tags append-only.
#[derive(Clone, PartialEq, Message)]
pub struct StoaResponse {
    /// The response body (absent = protocol error on the serving side).
    #[prost(oneof = "stoa_response::Body", tags = "1, 2, 3")]
    pub body: Option<stoa_response::Body>,
}

/// The [`StoaResponse`] body arms. Tags append-only.
pub mod stoa_response {
    /// One response kind.
    #[derive(Clone, PartialEq, ::prost::Oneof)]
    pub enum Body {
        /// The audit read succeeded.
        #[prost(message, tag = "1")]
        QueryAudit(super::StoaQueryAuditResult),
        /// The request was refused (envelope denial, insufficient grant,
        /// unexpected op). `reason` is the append-only denial vocabulary.
        #[prost(message, tag = "2")]
        Refused(super::StoaRefused),
        /// The pool read succeeded (byzantion/4.2).
        #[prost(message, tag = "3")]
        QueryPools(super::StoaQueryPoolsResult),
    }
}

/// A successful cross-node audit read: the serving seat's entries plus its
/// origin identity — added at AGGREGATION time, never stamped into any entry
/// hash (the Amendment 03 rule; entries travel verbatim).
#[derive(Clone, PartialEq, Message)]
pub struct StoaQueryAuditResult {
    /// The serving seat's device UUID (the origin tag on every entry the
    /// caller surfaces).
    #[prost(string, tag = "1")]
    pub origin_device_uuid: String,
    /// The existing wire shape, verbatim from the serving seat's query
    /// internals.
    #[prost(message, optional, tag = "2")]
    pub response: Option<proxenos_proto::ipc::QueryAuditLogResponse>,
}

/// A stoa refusal. `reason` strings are append-only from birth (the
/// `mesh.envelope_denied` vocabulary: the nine
/// [`proxenos_mesh_cert::EnvelopeError::reason`] strings plus the daemon's
/// clause-5 additions).
#[derive(Clone, PartialEq, Message)]
pub struct StoaRefused {
    /// Why (append-only vocabulary).
    #[prost(string, tag = "1")]
    pub reason: String,
}

/// The fleet-view pool read request (byzantion/4.2). Deliberately empty:
/// the serving seat decides what projects (the explicit allowlist); a
/// requester never scopes another seat's offer.
#[derive(Clone, PartialEq, Message)]
pub struct StoaQueryPoolsRequest {}

/// A successful fleet-view pool read: the serving seat's cross-node backend
/// views (structurally `endpoint_url`-free — the view proto has no such
/// field to leak) and its pool projections, plus the origin identity added
/// at aggregation time (the [`StoaQueryAuditResult`] discipline).
#[derive(Clone, PartialEq, Message)]
pub struct StoaQueryPoolsResult {
    /// The serving seat's device UUID (the fleet-view slice key on the
    /// requesting side).
    #[prost(string, tag = "1")]
    pub origin_device_uuid: String,
    /// The serving seat's `Local`-sovereignty backend projections.
    #[prost(message, repeated, tag = "2")]
    pub views: Vec<proxenos_proto::pools::CrossNodeBackendViewProto>,
    /// The pools on those backends, through the documented field-by-field
    /// projection (never a reflexive pool encode).
    #[prost(message, repeated, tag = "3")]
    pub pools: Vec<proxenos_proto::pools::PoolProto>,
}

/// The serving-side dispatch seam: injected via
/// [`MeshConfig::stoa_handler`](crate::MeshConfig) by the daemon (which wraps
/// its kernel), keeping the dependency direction intact — this crate never
/// depends on the kernel. **Fail-closed binding**: the supervisor offers the
/// stoa ALPN iff a handler is configured; no handler ⇒ the ALPN is not bound
/// and stoa connections cannot exist.
#[async_trait::async_trait]
pub trait StoaHandler: Send + Sync {
    /// Serve one request from the TLS-verified `peer`. `set` is the seat's
    /// CURRENT installed [`AuthorizedSet`], snapshotted per request — every
    /// request re-verifies against it (revocation = membership epoch;
    /// authority is never cached across requests). The handler runs the full
    /// five-clause contract and owns all auditing.
    async fn handle(&self, peer: MeshId, set: AuthorizedSet, request: StoaRequest) -> StoaResponse;
}

/// Serve sequential request streams on one accepted stoa connection until it
/// closes (peer close, transport loss, or the epoch sweep's teardown — the
/// registry watcher reports closure; this loop just exits).
///
/// A request has [`CALL_TIMEOUT`] to arrive, and its answer as long to leave. A
/// peer that takes longer, or breaks the protocol, has its connection closed here,
/// with the reasons that the coordinator's loop gives
/// ([`crate::coord_server::serve_conn`]): the registry holds the connection too, so
/// a loop that only ended would leave it open, unserved.
pub(crate) async fn serve_conn(conn: Arc<dyn MeshConn>, handler: Gated<dyn StoaHandler>) {
    let peer = conn.peer_id();
    let fault: &[u8] = loop {
        let mut stream = match conn.accept_stream().await {
            Ok(s) => s,
            // Connection closing/closed — the watcher attributes the cause.
            Err(_) => return,
        };
        let request: StoaRequest = match tokio::time::timeout(CALL_TIMEOUT, read_frame(&mut stream))
            .await
        {
            Ok(Ok(r)) => r,
            Ok(Err(e)) => {
                tracing::debug!(target: "mesh", peer = %hex(&peer), error = %e, "stoa request frame error");
                break b"bad-frame";
            }
            Err(_) => {
                tracing::debug!(target: "mesh", peer = %hex(&peer), "stoa request read timed out");
                break b"request-deadline";
            }
        };
        // A refused carrier's stream is dropped unanswered (`crate::carrier`).
        let Some(by) = handler.gate().admit("stoa request") else {
            continue;
        };
        let response = handler.handle(by, request).await;
        match tokio::time::timeout(CALL_TIMEOUT, write_frame(&mut stream, &response)).await {
            Ok(Ok(())) => {}
            Ok(Err(e)) => {
                tracing::debug!(target: "mesh", peer = %hex(&peer), error = %e, "stoa response write error");
                break b"answer-failed";
            }
            Err(_) => {
                tracing::debug!(target: "mesh", peer = %hex(&peer), "stoa response write timed out");
                break b"request-deadline";
            }
        }
    };
    conn.close(CLOSE_PROTOCOL_ERROR, fault);
}

/// The daemon-facing outbound handle: a clonable sender into the supervisor
/// loop, obtained from
/// [`MeshSupervisor::stoa_client`](crate::MeshSupervisor::stoa_client) between
/// `start` and `run`. The supervisor owns the mint (the capability key never
/// leaves the loop), the set resolution, and the dial.
#[derive(Clone)]
pub struct StoaClient {
    pub(crate) tx: mpsc::Sender<Event>,
}

impl StoaClient {
    /// The outbound cross-node audit read: mint an envelope wrapping
    /// `grant_payload` (the capabilities codec's stable encoding — the
    /// caller has ALREADY performed the grant-kind pre-check: envelopes
    /// never wrap `CapabilityIssue`), dial `peer_device_uuid` on
    /// `proxenos/stoa/1`, run one request stream, and return the
    /// origin-tagged result. `on_behalf_of` is the calling session on THIS
    /// seat (the attribution datum inside the signed payload).
    pub async fn query_peer_audit(
        &self,
        peer_device_uuid: String,
        grant_payload: Vec<u8>,
        on_behalf_of: String,
        request: proxenos_proto::ipc::QueryAuditLogRequest,
    ) -> Result<StoaQueryAuditResult, MeshCallError> {
        match self
            .call(
                peer_device_uuid,
                grant_payload,
                on_behalf_of,
                proxenos_mesh_cert::ENVELOPE_DEFAULT_TTL_SECS,
                stoa_request::Op::QueryAudit(request),
            )
            .await?
        {
            stoa_response::Body::QueryAudit(r) => Ok(r),
            _ => Err(MeshCallError::Protocol("unexpected response body".into())),
        }
    }

    /// The outbound fleet-view pool read (byzantion/4.2): same envelope
    /// discipline as [`Self::query_peer_audit`], at the SHORT per-op TTL
    /// ([`proxenos_mesh_cert::FLEET_VIEW_ENVELOPE_TTL_SECS`] — a
    /// write-capable `PoolManage` grant never rides a standing 24 h bearer
    /// window; the mint is daemon-internal on a timer). `on_behalf_of` is
    /// the nil-UUID sentinel for the kernel-initiated puller.
    pub async fn query_peer_pools(
        &self,
        peer_device_uuid: String,
        grant_payload: Vec<u8>,
        on_behalf_of: String,
    ) -> Result<StoaQueryPoolsResult, MeshCallError> {
        match self
            .call(
                peer_device_uuid,
                grant_payload,
                on_behalf_of,
                proxenos_mesh_cert::FLEET_VIEW_ENVELOPE_TTL_SECS,
                stoa_request::Op::QueryPools(StoaQueryPoolsRequest {}),
            )
            .await?
        {
            stoa_response::Body::QueryPools(r) => Ok(r),
            _ => Err(MeshCallError::Protocol("unexpected response body".into())),
        }
    }

    /// The shared loop round-trip: per-op TTLs live in the typed methods
    /// above (protocol policy — a caller cannot mismatch an op and a
    /// window), and each method narrows the returned body arm.
    async fn call(
        &self,
        peer_device_uuid: String,
        grant_payload: Vec<u8>,
        on_behalf_of: String,
        ttl_secs: u64,
        op: stoa_request::Op,
    ) -> Result<stoa_response::Body, MeshCallError> {
        let (reply, rx) = oneshot::channel();
        self.tx
            .send(Event::StoaCall {
                peer_device_uuid,
                grant_payload,
                on_behalf_of,
                ttl_secs,
                op,
                reply,
            })
            .await
            .map_err(|_| MeshCallError::SupervisorStopped)?;
        rx.await.map_err(|_| MeshCallError::SupervisorStopped)?
    }
}

/// The outbound leg: dial, register, one request stream, close. Spawned by the
/// supervisor loop (which minted `frame`'s envelope); the reply channel
/// carries the outcome back to the dispatch arm. Op-agnostic since
/// byzantion/4.2 — the typed [`StoaClient`] methods narrow the body.
pub(crate) async fn call(
    transport: Arc<IrohTransport>,
    peer: MeshId,
    relay_url: Option<String>,
    hints: Vec<SocketAddr>,
    frame: StoaRequest,
    loop_tx: mpsc::Sender<Event>,
    reply: oneshot::Sender<Result<stoa_response::Body, MeshCallError>>,
) {
    let _ = reply.send(call_inner(transport, peer, relay_url, hints, frame, &loop_tx).await);
}

async fn call_inner(
    transport: Arc<IrohTransport>,
    peer: MeshId,
    relay_url: Option<String>,
    hints: Vec<SocketAddr>,
    frame: StoaRequest,
    loop_tx: &mpsc::Sender<Event>,
) -> Result<stoa_response::Body, MeshCallError> {
    let dial = async {
        match &relay_url {
            Some(url) => {
                transport
                    .dial_with_relay(peer, url, &hints, STOA_ALPN)
                    .await
            }
            None => transport.dial(peer, &hints, STOA_ALPN).await,
        }
    };
    let conn = tokio::time::timeout(CALL_TIMEOUT, dial)
        .await
        .map_err(|_| MeshCallError::Unreachable("dial timed out".into()))?
        .map_err(|e| MeshCallError::Unreachable(e.to_string()))?;
    // Request-scoped by design: `conn` closes the connection when it drops,
    // which is on every exit below, before the outcome reaches the caller.
    let conn = outbound::register(conn, STOA_DONE, loop_tx).await?;
    match exchange(&conn, &frame).await?.body {
        Some(stoa_response::Body::Refused(r)) => Err(MeshCallError::Refused(r.reason)),
        Some(body) => Ok(body),
        None => Err(MeshCallError::Protocol("missing response body".into())),
    }
}

/// One request out on the registered connection, and its answer in.
async fn exchange(conn: &RequestConn, frame: &StoaRequest) -> Result<StoaResponse, MeshCallError> {
    // One deadline over the open and the write: a peer that grants no stream and
    // one that does not read park the caller alike.
    let sent = tokio::time::timeout(CALL_TIMEOUT, async {
        let mut stream = conn.open_stream().await?;
        write_frame(&mut stream, frame)
            .await
            .map_err(|e| MeshCallError::Unreachable(e.to_string()))?;
        Ok::<_, MeshCallError>(stream)
    });
    let mut stream = sent
        .await
        .map_err(|_| MeshCallError::Unreachable("request timed out".into()))??;
    tokio::time::timeout(CALL_TIMEOUT, read_frame(&mut stream))
        .await
        .map_err(|_| MeshCallError::Unreachable("response timed out".into()))?
        .map_err(|e| MeshCallError::Unreachable(e.to_string()))
}

#[cfg(test)]
mod tests {
    use std::sync::RwLock;

    use proxenos_ipc::{MeshStream, PlainMeshStream};
    use tokio::io::AsyncWriteExt;

    use super::*;
    use crate::CLOSE_SHUTDOWN;
    use crate::carrier::{Served, testing};
    use crate::outbound::testing::{Stalling, registered};

    /// A peer that grants no stream, and one that takes the stream and never
    /// reads the request, hold the caller for [`CALL_TIMEOUT`] and no longer.
    #[tokio::test(start_paused = true)]
    async fn a_peer_that_takes_no_request_is_given_up_after_thirty_seconds() {
        for grants_a_stream in [false, true] {
            // Less than the length prefix fits, so the write waits for a reader.
            let (_unread, ours) = tokio::io::duplex(2);
            let ours: Box<dyn MeshStream> = Box::new(PlainMeshStream::new(ours));
            let peer = Stalling::after(grants_a_stream.then_some(ours).into_iter().collect());
            let conn = registered(peer.clone(), STOA_DONE);
            let started = tokio::time::Instant::now();
            // The outer limit turns a missing one into a failure, not a hang.
            let request = StoaRequest::default();
            let outcome = tokio::time::timeout(CALL_TIMEOUT * 2, exchange(&conn, &request))
                .await
                .unwrap_or_else(|_| panic!("grants_a_stream={grants_a_stream}: no limit"));
            assert!(
                matches!(&outcome, Err(MeshCallError::Unreachable(m)) if m == "request timed out"),
                "grants_a_stream={grants_a_stream}: {outcome:?}"
            );
            assert_eq!(started.elapsed(), CALL_TIMEOUT);
            drop(conn);
            assert_eq!(peer.closes(), [(CLOSE_SHUTDOWN, STOA_DONE.to_vec())]);
        }
    }

    /// Answers every request with more than the test's stream holds.
    struct Wordy;

    #[async_trait::async_trait]
    impl StoaHandler for Wordy {
        async fn handle(&self, _: MeshId, _: AuthorizedSet, _: StoaRequest) -> StoaResponse {
            StoaResponse {
                body: Some(stoa_response::Body::Refused(StoaRefused {
                    reason: "x".repeat(4096),
                })),
            }
        }
    }

    /// Whatever goes wrong on a served connection closes it, with a reason, and
    /// nothing that the peer leaves undone holds the loop for longer than
    /// [`CALL_TIMEOUT`].
    #[tokio::test(start_paused = true)]
    async fn a_served_stoa_connection_closes_on_any_fault() {
        const NOW: Duration = Duration::ZERO;
        let whole: &[u8] = &[0, 0, 0, 0];
        for (at, sent, stays, reason, after) in [
            (
                "no request",
                &[0, 0, 0, 1, 0xff][..],
                true,
                &b"bad-frame"[..],
                NOW,
            ),
            (
                "half a length",
                &[0, 0],
                true,
                b"request-deadline",
                CALL_TIMEOUT,
            ),
            (
                "answer unread",
                whole,
                true,
                b"request-deadline",
                CALL_TIMEOUT,
            ),
            ("answer not wanted", whole, false, b"answer-failed", NOW),
        ] {
            let (mut theirs, ours) = tokio::io::duplex(64);
            let conn = Stalling::after(vec![Box::new(PlainMeshStream::new(ours))]);
            let set = Arc::new(RwLock::new(AuthorizedSet::default()));
            let handler: Arc<dyn StoaHandler> = Arc::new(Wordy);
            let handler = Served::new(handler).behind(testing::gate(conn.peer_id(), set));
            theirs.write_all(sent).await.unwrap();
            let held = stays.then_some(theirs);
            let started = tokio::time::Instant::now();
            // The outer limit turns a missing one into a failure, not a hang.
            tokio::time::timeout(CALL_TIMEOUT * 2, serve_conn(conn.clone(), handler))
                .await
                .unwrap_or_else(|_| panic!("{at}: the loop still waits"));
            assert_eq!(started.elapsed(), after, "{at}");
            assert_eq!(
                conn.closes(),
                [(CLOSE_PROTOCOL_ERROR, reason.to_vec())],
                "{at}"
            );
            drop(held);
        }
    }

    /// Round-trip every stoa frame arm through the shared framing — the
    /// encode/decode contract (the coord.rs test idiom). A new op or body
    /// arm MUST be added here (the wire tags are append-only from birth).
    #[tokio::test]
    async fn frames_round_trip_every_arm() {
        let envelope = CapabilityEnvelope {
            payload: vec![1, 2, 3],
            sig: vec![9; 64],
        };
        let requests = vec![
            StoaRequest {
                envelope: Some(envelope.clone()),
                op: Some(stoa_request::Op::QueryAudit(
                    proxenos_proto::ipc::QueryAuditLogRequest {
                        since_sequence: Some(7),
                        limit: 100,
                        event_kind_filter: "mesh.stoa_served".into(),
                    },
                )),
            },
            StoaRequest {
                envelope: Some(envelope),
                op: Some(stoa_request::Op::QueryPools(StoaQueryPoolsRequest {})),
            },
        ];
        let responses = vec![
            StoaResponse {
                body: Some(stoa_response::Body::QueryAudit(StoaQueryAuditResult {
                    origin_device_uuid: "dev-b".into(),
                    response: Some(proxenos_proto::ipc::QueryAuditLogResponse::default()),
                })),
            },
            StoaResponse {
                body: Some(stoa_response::Body::Refused(StoaRefused {
                    reason: "insufficient_grant".into(),
                })),
            },
            StoaResponse {
                body: Some(stoa_response::Body::QueryPools(StoaQueryPoolsResult {
                    origin_device_uuid: "dev-b".into(),
                    views: vec![proxenos_proto::pools::CrossNodeBackendViewProto {
                        id: "00000000-0000-4000-8000-000000000001".into(),
                        node: "odin".into(),
                        kind: 1,
                        paging_policy: 2,
                        sovereignty_default: 1,
                        trust_class_isolation: 1,
                        reachability: 1,
                        concurrency_budget: 4,
                    }],
                    pools: vec![proxenos_proto::pools::PoolProto {
                        id: "00000000-0000-4000-8000-000000000002".into(),
                        model_variant_id: "some-model".into(),
                        ..Default::default()
                    }],
                })),
            },
        ];

        let (mut a, mut b) = tokio::io::duplex(64 * 1024);
        for req in &requests {
            write_frame(&mut a, req).await.unwrap();
            let got: StoaRequest = read_frame(&mut b).await.unwrap();
            assert_eq!(&got, req);
        }
        for resp in &responses {
            write_frame(&mut b, resp).await.unwrap();
            let got: StoaResponse = read_frame(&mut a).await.unwrap();
            assert_eq!(&got, resp);
        }
    }
}
