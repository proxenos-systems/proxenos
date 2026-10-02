// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! The `proxenos/a2a/1` protocol (byzantion/3.2) — envelope-gated agent-to-
//! agent dispatch, consuming the ALPN reserved since byzantion/1.3.
//!
//! Every a2a operation presents a signed capability envelope
//! ([`proxenos_mesh_cert::CapabilityEnvelope`]) verified on the serving seat
//! against its OWN installed [`AuthorizedSet`] under the phase-3 PRD's
//! five-clause contract. This crate carries the WIRE (frames + the serving
//! loop + the outbound round-trip) and stays audit-free and grant-blind: the
//! injected [`A2aHandler`] (the daemon, wrapping its kernel) runs the whole
//! gate — clauses 1–4 via [`proxenos_mesh_cert::verify_envelope`], clause 5
//! on the opaque grant bytes — and writes the seat's audit chain. Grant
//! bytes are opaque END TO END here (the mesh-cert posture: no capabilities
//! dependency, no grant decode).
//!
//! Stream semantics (a two-way door behind the ALPN version; tags
//! append-only from birth): ONE request frame → ONE response frame per
//! client-opened bidi stream; a connection may carry sequential streams; an
//! unexpected or absent op refuses, never hangs. Framing is the coord.rs
//! length-prefixed prost discipline ([`crate::coord::MAX_FRAME_LEN`]-capped)
//! — shared helpers, same cap.
//!
//! Connections are REQUEST-SCOPED by design: the outbound side dials, runs
//! one stream, and closes — redial is the posture, nothing assumes a
//! held-open a2a connection. The close is load-bearing: iroh's transport
//! keepalive holds a reachable peer's idle connection open past the QUIC
//! idle timeout (the `inference` module docs; the M1.3 idle-timeout lesson
//! holds only for an unreachable peer), so nothing else would end it.
//! Serving-side a2a connections register in the supervisor registry so the
//! epoch sweep tears them down like any other; they carry NO presence
//! machinery (no pinger/attendant, no presence derivation input).

use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::{Arc, PoisonError, RwLock};
use std::time::Duration;

use prost::Message;
use proxenos_ipc::{IrohTransport, MeshConn, MeshId, MeshTransport};
use proxenos_mesh_cert::{AuthorizedSet, CapabilityEnvelope};
use tokio::sync::{mpsc, oneshot};

use crate::coord::{read_frame, write_frame};
use crate::supervisor::{Event, hex};
use crate::{A2A_ALPN, CLOSE_SHUTDOWN};

/// Bound on one outbound a2a phase (dial, and separately the response wait) —
/// the redial-machinery bound reused; a wedged peer must not park a dispatch
/// arm forever.
const CALL_TIMEOUT: Duration = Duration::from_secs(30);

/// One a2a request: the presented capability envelope + the operation it
/// authorizes. Tags append-only from birth.
#[derive(Clone, PartialEq, Message)]
pub struct A2aRequest {
    /// The signed capability envelope (absent = refused `malformed` by the
    /// handler — never a protocol hang).
    #[prost(message, optional, tag = "1")]
    pub envelope: Option<CapabilityEnvelope>,
    /// The requested operation (absent/unknown = refused).
    #[prost(oneof = "a2a_request::Op", tags = "2, 3")]
    pub op: Option<a2a_request::Op>,
}

/// The [`A2aRequest`] operation arms. Tags append-only.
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
pub mod a2a_request {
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
        QueryPools(super::A2aQueryPoolsRequest),
    }
}

/// One a2a response. Tags append-only.
#[derive(Clone, PartialEq, Message)]
pub struct A2aResponse {
    /// The response body (absent = protocol error on the serving side).
    #[prost(oneof = "a2a_response::Body", tags = "1, 2, 3")]
    pub body: Option<a2a_response::Body>,
}

/// The [`A2aResponse`] body arms. Tags append-only.
pub mod a2a_response {
    /// One response kind.
    #[derive(Clone, PartialEq, ::prost::Oneof)]
    pub enum Body {
        /// The audit read succeeded.
        #[prost(message, tag = "1")]
        QueryAudit(super::A2aQueryAuditResult),
        /// The request was refused (envelope denial, insufficient grant,
        /// unexpected op). `reason` is the append-only denial vocabulary.
        #[prost(message, tag = "2")]
        Refused(super::A2aRefused),
        /// The pool read succeeded (byzantion/4.2).
        #[prost(message, tag = "3")]
        QueryPools(super::A2aQueryPoolsResult),
    }
}

/// A successful cross-node audit read: the serving seat's entries plus its
/// origin identity — added at AGGREGATION time, never stamped into any entry
/// hash (the Amendment 03 rule; entries travel verbatim).
#[derive(Clone, PartialEq, Message)]
pub struct A2aQueryAuditResult {
    /// The serving seat's device UUID (the origin tag on every entry the
    /// caller surfaces).
    #[prost(string, tag = "1")]
    pub origin_device_uuid: String,
    /// The existing wire shape, verbatim from the serving seat's query
    /// internals.
    #[prost(message, optional, tag = "2")]
    pub response: Option<proxenos_proto::ipc::QueryAuditLogResponse>,
}

/// An a2a refusal. `reason` strings are append-only from birth (the
/// `mesh.envelope_denied` vocabulary: the nine
/// [`proxenos_mesh_cert::EnvelopeError::reason`] strings plus the daemon's
/// clause-5 additions).
#[derive(Clone, PartialEq, Message)]
pub struct A2aRefused {
    /// Why (append-only vocabulary).
    #[prost(string, tag = "1")]
    pub reason: String,
}

/// The fleet-view pool read request (byzantion/4.2). Deliberately empty:
/// the serving seat decides what projects (the explicit allowlist); a
/// requester never scopes another seat's offer.
#[derive(Clone, PartialEq, Message)]
pub struct A2aQueryPoolsRequest {}

/// A successful fleet-view pool read: the serving seat's cross-node backend
/// views (structurally `endpoint_url`-free — the view proto has no such
/// field to leak) and its pool projections, plus the origin identity added
/// at aggregation time (the [`A2aQueryAuditResult`] discipline).
#[derive(Clone, PartialEq, Message)]
pub struct A2aQueryPoolsResult {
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
/// [`MeshConfig::a2a_handler`](crate::MeshConfig) by the daemon (which wraps
/// its kernel), keeping the dependency direction intact — this crate never
/// depends on the kernel. **Fail-closed binding**: the supervisor offers the
/// a2a ALPN iff a handler is configured; no handler ⇒ the ALPN is not bound
/// and a2a connections cannot exist.
#[async_trait::async_trait]
pub trait A2aHandler: Send + Sync {
    /// Serve one request from the TLS-verified `peer`. `set` is the seat's
    /// CURRENT installed [`AuthorizedSet`], snapshotted per request — every
    /// request re-verifies against it (revocation = membership epoch;
    /// authority is never cached across requests). The handler runs the full
    /// five-clause contract and owns all auditing.
    async fn handle(&self, peer: MeshId, set: AuthorizedSet, request: A2aRequest) -> A2aResponse;
}

/// Serve sequential request streams on one accepted a2a connection until it
/// closes (peer close, transport loss, or the epoch sweep's teardown — the
/// registry watcher reports closure; this loop just exits).
pub(crate) async fn serve_conn(
    conn: Arc<dyn MeshConn>,
    handler: Arc<dyn A2aHandler>,
    authorized: Arc<RwLock<AuthorizedSet>>,
) {
    let peer = conn.peer_id();
    loop {
        let mut stream = match conn.accept_stream().await {
            Ok(s) => s,
            // Connection closing/closed — the watcher attributes the cause.
            Err(_) => return,
        };
        let request: A2aRequest = match read_frame(&mut stream).await {
            Ok(r) => r,
            Err(e) => {
                tracing::debug!(target: "mesh", peer = %hex(&peer), error = %e, "a2a request frame error");
                return;
            }
        };
        let set = authorized
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .clone();
        let response = handler.handle(peer, set, request).await;
        if let Err(e) = write_frame(&mut stream, &response).await {
            tracing::debug!(target: "mesh", peer = %hex(&peer), error = %e, "a2a response write error");
            return;
        }
    }
}

/// Why an outbound a2a call failed. The daemon maps these onto the eight
/// wire error codes at the dispatch site (no new codes — the standing rule).
#[derive(Debug, thiserror::Error)]
pub enum A2aCallError {
    /// This seat has no capability signing key — the phase-3 rider's
    /// outbound-refusal posture; the message names the keyfile to provision.
    #[error("no capability key at {}: provision the seat's capability key to enable outbound a2a", path.display())]
    NoCapabilityKey {
        /// The configured keyfile path.
        path: PathBuf,
    },
    /// The named peer device is not in OUR installed authorized set.
    #[error("peer device {0} is not in the installed authorized set")]
    UnknownPeer(String),
    /// Our own endpoint has no cert in the installed set (a bootstrap-order
    /// posture: an issuer outside the fleet can mint nothing verifiable).
    #[error("this seat's endpoint has no cert in the installed authorized set")]
    SelfNotInSet,
    /// The envelope mint refused the payload shape (a structural bug — a
    /// well-formed dispatch arm never produces one).
    #[error("envelope mint refused: {0}")]
    Mint(&'static str),
    /// Dial / stream / timeout failure.
    #[error("peer unreachable: {0}")]
    Unreachable(String),
    /// The serving seat refused (envelope denial or insufficient grant);
    /// carries the append-only denial reason.
    #[error("peer refused the request: {0}")]
    Refused(String),
    /// The peer answered outside the protocol (missing body). On the agent
    /// dial, any wire violation on the decision frame, after the stream is
    /// reset.
    #[error("a2a protocol error: {0}")]
    Protocol(String),
    /// The mesh supervisor is not running (shutdown race).
    #[error("mesh supervisor stopped")]
    SupervisorStopped,
}

/// The daemon-facing outbound handle: a clonable sender into the supervisor
/// loop, obtained from
/// [`MeshSupervisor::a2a_client`](crate::MeshSupervisor::a2a_client) between
/// `start` and `run`. The supervisor owns the mint (the capability key never
/// leaves the loop), the set resolution, and the dial.
#[derive(Clone)]
pub struct A2aClient {
    pub(crate) tx: mpsc::Sender<Event>,
}

impl A2aClient {
    /// The outbound cross-node audit read: mint an envelope wrapping
    /// `grant_payload` (the capabilities codec's stable encoding — the
    /// caller has ALREADY performed the grant-kind pre-check: envelopes
    /// never wrap `CapabilityIssue`), dial `peer_device_uuid` on
    /// `proxenos/a2a/1`, run one request stream, and return the
    /// origin-tagged result. `on_behalf_of` is the calling session on THIS
    /// seat (the attribution datum inside the signed payload).
    pub async fn query_peer_audit(
        &self,
        peer_device_uuid: String,
        grant_payload: Vec<u8>,
        on_behalf_of: String,
        request: proxenos_proto::ipc::QueryAuditLogRequest,
    ) -> Result<A2aQueryAuditResult, A2aCallError> {
        match self
            .call(
                peer_device_uuid,
                grant_payload,
                on_behalf_of,
                proxenos_mesh_cert::ENVELOPE_DEFAULT_TTL_SECS,
                a2a_request::Op::QueryAudit(request),
            )
            .await?
        {
            a2a_response::Body::QueryAudit(r) => Ok(r),
            _ => Err(A2aCallError::Protocol("unexpected response body".into())),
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
    ) -> Result<A2aQueryPoolsResult, A2aCallError> {
        match self
            .call(
                peer_device_uuid,
                grant_payload,
                on_behalf_of,
                proxenos_mesh_cert::FLEET_VIEW_ENVELOPE_TTL_SECS,
                a2a_request::Op::QueryPools(A2aQueryPoolsRequest {}),
            )
            .await?
        {
            a2a_response::Body::QueryPools(r) => Ok(r),
            _ => Err(A2aCallError::Protocol("unexpected response body".into())),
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
        op: a2a_request::Op,
    ) -> Result<a2a_response::Body, A2aCallError> {
        let (reply, rx) = oneshot::channel();
        self.tx
            .send(Event::A2aCall {
                peer_device_uuid,
                grant_payload,
                on_behalf_of,
                ttl_secs,
                op,
                reply,
            })
            .await
            .map_err(|_| A2aCallError::SupervisorStopped)?;
        rx.await.map_err(|_| A2aCallError::SupervisorStopped)?
    }
}

/// The outbound leg: dial, one request stream, close. Spawned by the
/// supervisor loop (which minted `frame`'s envelope); the reply channel
/// carries the outcome back to the dispatch arm. Op-agnostic since
/// byzantion/4.2 — the typed [`A2aClient`] methods narrow the body.
pub(crate) async fn call(
    transport: Arc<IrohTransport>,
    peer: MeshId,
    relay_url: Option<String>,
    hints: Vec<SocketAddr>,
    frame: A2aRequest,
    reply: oneshot::Sender<Result<a2a_response::Body, A2aCallError>>,
) {
    let _ = reply.send(call_inner(transport, peer, relay_url, hints, frame).await);
}

async fn call_inner(
    transport: Arc<IrohTransport>,
    peer: MeshId,
    relay_url: Option<String>,
    hints: Vec<SocketAddr>,
    frame: A2aRequest,
) -> Result<a2a_response::Body, A2aCallError> {
    let dial = async {
        match &relay_url {
            Some(url) => transport.dial_with_relay(peer, url, &hints, A2A_ALPN).await,
            None => transport.dial(peer, &hints, A2A_ALPN).await,
        }
    };
    let conn = tokio::time::timeout(CALL_TIMEOUT, dial)
        .await
        .map_err(|_| A2aCallError::Unreachable("dial timed out".into()))?
        .map_err(|e| A2aCallError::Unreachable(e.to_string()))?;
    let result = async {
        let mut stream = conn
            .open_stream()
            .await
            .map_err(|e| A2aCallError::Unreachable(e.to_string()))?;
        write_frame(&mut stream, &frame)
            .await
            .map_err(|e| A2aCallError::Unreachable(e.to_string()))?;
        let response: A2aResponse = tokio::time::timeout(CALL_TIMEOUT, read_frame(&mut stream))
            .await
            .map_err(|_| A2aCallError::Unreachable("response timed out".into()))?
            .map_err(|e| A2aCallError::Unreachable(e.to_string()))?;
        match response.body {
            Some(a2a_response::Body::Refused(r)) => Err(A2aCallError::Refused(r.reason)),
            Some(body) => Ok(body),
            None => Err(A2aCallError::Protocol("missing response body".into())),
        }
    }
    .await;
    // Request-scoped by design: close before returning. Nothing else would:
    // iroh's transport keepalive holds a reachable peer's idle connection
    // open past the QUIC idle timeout.
    conn.close(CLOSE_SHUTDOWN, b"a2a-done");
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Round-trip every a2a frame arm through the shared framing — the
    /// encode/decode contract (the coord.rs test idiom). A new op or body
    /// arm MUST be added here (the wire tags are append-only from birth).
    #[tokio::test]
    async fn frames_round_trip_every_arm() {
        let envelope = CapabilityEnvelope {
            payload: vec![1, 2, 3],
            sig: vec![9; 64],
        };
        let requests = vec![
            A2aRequest {
                envelope: Some(envelope.clone()),
                op: Some(a2a_request::Op::QueryAudit(
                    proxenos_proto::ipc::QueryAuditLogRequest {
                        since_sequence: Some(7),
                        limit: 100,
                        event_kind_filter: "mesh.a2a_served".into(),
                    },
                )),
            },
            A2aRequest {
                envelope: Some(envelope),
                op: Some(a2a_request::Op::QueryPools(A2aQueryPoolsRequest {})),
            },
        ];
        let responses = vec![
            A2aResponse {
                body: Some(a2a_response::Body::QueryAudit(A2aQueryAuditResult {
                    origin_device_uuid: "dev-b".into(),
                    response: Some(proxenos_proto::ipc::QueryAuditLogResponse::default()),
                })),
            },
            A2aResponse {
                body: Some(a2a_response::Body::Refused(A2aRefused {
                    reason: "insufficient_grant".into(),
                })),
            },
            A2aResponse {
                body: Some(a2a_response::Body::QueryPools(A2aQueryPoolsResult {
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
            let got: A2aRequest = read_frame(&mut b).await.unwrap();
            assert_eq!(&got, req);
        }
        for resp in &responses {
            write_frame(&mut b, resp).await.unwrap();
            let got: A2aResponse = read_frame(&mut a).await.unwrap();
            assert_eq!(&got, resp);
        }
    }
}
