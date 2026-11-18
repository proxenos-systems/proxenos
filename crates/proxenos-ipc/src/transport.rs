// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! The mesh transport seam (ADR 0015) — `MeshTransport` / `MeshConn` /
//! [`MeshStream`] — with [`IrohTransport`] behind it.
//!
//! Graduated from the `spikes/iroh-mesh` evaluation (recorded evidence: H1
//! one-way-door admission, H5 frames-ride-iroh, H9 provision/revoke). The
//! reversibility proof is the composition: a [`MeshStream`]'s bound is exactly
//! the `AsyncReadWriteUnpin` the crate's [`Connection`](crate::Connection)
//! boxes, so `Connection::from_iroh_stream` rides ANY `MeshTransport` impl —
//! the frame model depends on the seam, not on iroh. iroh is the only impl
//! today; the trait exists as ADR 0015's explicit transport-reversibility
//! hedge (a WireGuard/Noise impl would slot in here on a no-go), not as
//! premature abstraction.
//!
//! Two properties this module owns:
//!
//! - **Admission is the one-way door (H1).** [`AdmissionHook`] rejects a peer
//!   whose TLS-verified `EndpointId` is not in the phone-rooted
//!   [`AuthorizedSet`] at iroh's `after_handshake` — before any application
//!   stream can open (`app_bytes_from_unauthorized == 0`, recorded).
//! - **Presence is proxd's, not iroh's (H8).** iroh signals connection state
//!   but performs no liveness detection or offline buffering; keepalive and
//!   presence live above this seam.

use std::net::{Ipv4Addr, SocketAddr};
use std::pin::Pin;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, PoisonError, RwLock};
use std::task::{Context, Poll};

use async_trait::async_trait;
use futures_util::StreamExt;
use futures_util::stream::FuturesUnordered;
use iroh::endpoint::{
    AfterHandshakeOutcome, BeforeConnectOutcome, ConnectingError, Connection, ConnectionError,
    EndpointHooks, RelayMode,
};
use iroh::{Endpoint, EndpointAddr, RelayUrl, SecretKey, TransportAddr};
use proxenos_mesh_cert::AuthorizedSet;
use tokio::io::{AsyncRead, AsyncWrite};

/// Stable mesh identity = the 32-byte Ed25519 `EndpointId` (ADR 0015: the
/// address IS the key; there is no overlay IP).
pub type MeshId = [u8; 32];

/// Mesh transport failure.
#[derive(Debug, thiserror::Error)]
pub enum MeshError {
    /// Binding the local endpoint failed.
    #[error("mesh bind: {0}")]
    Bind(String),
    /// Dialing a peer failed (includes an `after_handshake` rejection by the
    /// remote admission gate, surfaced as a connection error).
    #[error("mesh dial: {0}")]
    Dial(String),
    /// Opening or accepting a stream on an established connection failed.
    #[error("mesh stream: {0}")]
    Stream(String),
    /// The local endpoint has closed; no further connections will be accepted.
    #[error("mesh endpoint closed")]
    Closed,
}

/// The stream error code [`MeshStream::reset`] aborts with. QUIC stream
/// error codes are a SEPARATE space from the connection close codes in
/// `proxenos-mesh`'s table, and like them this value is informational only —
/// never trust-bearing. The number echoes `CLOSE_PROTOCOL_ERROR` because a
/// reset is what a wire violation earns.
pub const STREAM_RESET_PROTOCOL_ERROR: u32 = 4;

/// A mesh bidirectional stream. The read/write bound is identical to the
/// crate's `AsyncReadWriteUnpin`, so any `MeshStream` boxes straight into
/// [`Connection::from_iroh_stream`](crate::Connection::from_iroh_stream) —
/// the H5 seam.
///
/// **Why this is not a blanket impl over every duplex** (gortyn/4.1): the
/// `proxenos/agent/1` tenant's terminal table distinguishes a clean FIN from
/// a wire violation, and the peer must be able to tell them apart. Dropping
/// a QUIC send half calls `finish()` — a clean FIN, which the peer reads as
/// `Ok(0)`/EOF — so "drop the stream on a violation" would make every
/// violation indistinguishable from an orderly end. [`Self::reset`] is the
/// explicit abort: the peer's read fails with
/// [`std::io::ErrorKind::ConnectionReset`] instead. A type that cannot
/// actually reset has to say so ([`PlainMeshStream`]), which is why the
/// blanket impl is gone.
pub trait MeshStream: AsyncRead + AsyncWrite + Unpin + Send {
    /// Abort the stream in BOTH directions, so the peer observes a transport
    /// RESET rather than a FIN. Idempotent, synchronous, and infallible from
    /// the caller's side: a stream already finished, reset, or riding a dead
    /// connection has nothing left to abort, and the caller's next action is
    /// the same either way.
    ///
    /// After `reset` the stream is unusable; reads and writes fail.
    fn reset(&mut self);
}

impl MeshStream for Box<dyn MeshStream> {
    fn reset(&mut self) {
        (**self).reset();
    }
}

/// A [`MeshStream`] over a duplex byte stream with no transport-level reset
/// — an in-memory `tokio::io::duplex` pair, a pipe, a test stub.
///
/// `reset()` records the request and nothing else. **That recording is not
/// evidence that any peer observed a reset**: a fake stream whose reset is a
/// flag (or a drop) proves nothing about the wire, which is exactly why
/// gortyn/4.1's P4-6 reset pin runs over the real iroh adapter and not over
/// this type. Use [`Self::reset_observer`] to assert that the code under
/// test ASKED for a reset; use a real endpoint pair to assert that the peer
/// SAW one.
pub struct PlainMeshStream<T> {
    inner: T,
    reset: Arc<AtomicBool>,
}

impl<T> PlainMeshStream<T> {
    /// Wrap `inner`.
    pub fn new(inner: T) -> Self {
        Self {
            inner,
            reset: Arc::new(AtomicBool::new(false)),
        }
    }

    /// A handle that reads `true` once [`MeshStream::reset`] has been called
    /// on this stream. See the type docs for what it does and does not prove.
    pub fn reset_observer(&self) -> Arc<AtomicBool> {
        self.reset.clone()
    }
}

impl<T: AsyncRead + Unpin> AsyncRead for PlainMeshStream<T> {
    fn poll_read(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &mut tokio::io::ReadBuf<'_>,
    ) -> Poll<std::io::Result<()>> {
        Pin::new(&mut self.inner).poll_read(cx, buf)
    }
}

impl<T: AsyncWrite + Unpin> AsyncWrite for PlainMeshStream<T> {
    fn poll_write(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &[u8],
    ) -> Poll<std::io::Result<usize>> {
        Pin::new(&mut self.inner).poll_write(cx, buf)
    }

    fn poll_flush(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<std::io::Result<()>> {
        Pin::new(&mut self.inner).poll_flush(cx)
    }

    fn poll_shutdown(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<std::io::Result<()>> {
        Pin::new(&mut self.inner).poll_shutdown(cx)
    }
}

impl<T: AsyncRead + AsyncWrite + Unpin + Send> MeshStream for PlainMeshStream<T> {
    fn reset(&mut self) {
        // A duplex has no reset frame, and shutting the write side down
        // needs a poll context this sync method does not have — so the
        // honest act is to record the ask and let the caller drop the
        // stream. See the type docs on what this does not prove.
        self.reset.store(true, Ordering::SeqCst);
    }
}

/// One iroh bidirectional stream: the `(recv, send)` pair joined into the
/// one `AsyncRead + AsyncWrite` the seam speaks, retaining access to both
/// halves so [`MeshStream::reset`] can abort them (gortyn/4.1).
pub struct IrohBiStream {
    inner: tokio::io::Join<iroh::endpoint::RecvStream, iroh::endpoint::SendStream>,
}

impl IrohBiStream {
    fn new(recv: iroh::endpoint::RecvStream, send: iroh::endpoint::SendStream) -> Self {
        Self {
            inner: tokio::io::join(recv, send),
        }
    }
}

impl AsyncRead for IrohBiStream {
    fn poll_read(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &mut tokio::io::ReadBuf<'_>,
    ) -> Poll<std::io::Result<()>> {
        Pin::new(&mut self.inner).poll_read(cx, buf)
    }
}

impl AsyncWrite for IrohBiStream {
    fn poll_write(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &[u8],
    ) -> Poll<std::io::Result<usize>> {
        Pin::new(&mut self.inner).poll_write(cx, buf)
    }

    fn poll_flush(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<std::io::Result<()>> {
        Pin::new(&mut self.inner).poll_flush(cx)
    }

    fn poll_shutdown(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<std::io::Result<()>> {
        Pin::new(&mut self.inner).poll_shutdown(cx)
    }
}

impl MeshStream for IrohBiStream {
    fn reset(&mut self) {
        // RESET_STREAM on our send side is what the peer's reader turns into
        // `ErrorKind::ConnectionReset`; STOP_SENDING on our recv side tells
        // the peer to stop writing at us. Both answer `Err` on an already
        // finished/reset/dead stream, which is nothing left to do.
        let code = iroh::endpoint::VarInt::from_u32(STREAM_RESET_PROTOCOL_ERROR);
        let _ = self.inner.writer_mut().reset(code);
        let _ = self.inner.reader_mut().stop(code);
    }
}

/// How a connection currently reaches its peer.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum PathKind {
    /// Peer-to-peer UDP (possibly after a relay-assisted hole-punch).
    Direct,
    /// Traffic is being forwarded by a (content-blind) relay.
    Relay,
    /// Both path types observed within the sampling window.
    Mixed,
    /// Not yet measured. Measured population of these metrics is the
    /// fleet-gated H4 milestone; local/offline connections report `Unknown`
    /// rather than guessing.
    #[default]
    Unknown,
}

/// Per-connection path observability (the H4 plumbing shape). Fields are
/// populated as far as the transport can honestly report them; the measured
/// values under real NAT/relay are the fleet-gated H4 milestone.
#[derive(Debug, Clone, Default)]
pub struct PathMetrics {
    /// Direct vs relayed (see [`PathKind`]).
    pub path_kind: PathKind,
    /// Smoothed round-trip time, when known.
    pub rtt_ms: Option<f64>,
    /// The relay in use, when the path is (or was) relayed.
    pub relay_url: Option<String>,
    /// Number of observed path migrations on this connection.
    pub path_changes: u32,
}

/// Why a mesh connection ended, as far as the transport can attribute it
/// (byzantion/1.3). Structured rather than a display string: the daemon
/// supervisor's presence machine records `peer_closed{code, reason}` and
/// needs BOTH halves — quinn's `ApplicationClosed` Display prints the reason
/// bytes or the code but not reliably both, so string-parsing would be lossy.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CloseCause {
    /// The peer closed with an application `code` and `reason` (the QUIC
    /// CONNECTION_CLOSE application frame) — H8's fast, informative path.
    Peer {
        /// The peer's application close code.
        code: u64,
        /// The peer's close reason bytes, verbatim.
        reason: Vec<u8>,
    },
    /// This side closed the connection ([`MeshConn::close`], or every local
    /// handle dropped).
    Local,
    /// Transport-level loss the peer did not express as an application
    /// close: idle timeout, reset, or another QUIC error.
    Transport(String),
}

/// A mesh transport: dial-by-identity, yielding multiplexed connections.
///
/// Deliberately iroh-free in its signatures (identity is a raw [`MeshId`],
/// address hints are plain `SocketAddr`s) so the transport choice stays
/// reversible behind this seam (ADR 0015 decision 1).
#[async_trait]
pub trait MeshTransport: Send + Sync {
    /// This endpoint's own mesh identity.
    fn local_id(&self) -> MeshId;

    /// Dial `peer` (with optional direct-address `hints` for offline/LAN
    /// determinism — discovery, hole-punch, and relay fallback are otherwise
    /// the transport's concern). ALPN selects the protocol.
    async fn dial(
        &self,
        peer: MeshId,
        hints: &[SocketAddr],
        alpn: &[u8],
    ) -> Result<Box<dyn MeshConn>, MeshError>;

    /// Accept the next **admitted** inbound connection. A peer refused by the
    /// admission gate never yields a connection here (the H1 property) — its
    /// failed handshake is logged and skipped, not surfaced as an error.
    /// Returns [`MeshError::Closed`] once the endpoint shuts down.
    async fn accept(&self) -> Result<Box<dyn MeshConn>, MeshError>;
}

/// An established mesh connection: one authenticated peer, N bidirectional
/// streams (a concept the single-byte-stream local transports have no analog
/// for).
#[async_trait]
pub trait MeshConn: Send + Sync {
    /// The peer's **TLS-verified** mesh identity.
    fn peer_id(&self) -> MeshId;

    /// The ALPN this connection negotiated.
    fn alpn(&self) -> Vec<u8>;

    /// Current path observability for this connection.
    fn path(&self) -> PathMetrics;

    /// Datagrams this connection has received from its peer so far, on any
    /// path (relayed included); monotonic. A liveness signal, not a metric:
    /// the ssh dial leg reads it to tell a cached connection whose paths died
    /// (nothing arrives — not even the ACK for its own open frame) from one
    /// that is merely slow (owed/release-readiness/t13/12). Required, with
    /// no default: an implementor that read as "never heard" would have every
    /// slow cached connection judged dead and torn down with its sessions.
    fn rx_datagrams(&self) -> u64;

    /// Open a new bidirectional stream. Note QUIC streams are lazy: the peer's
    /// [`accept_stream`](Self::accept_stream) completes only once the first
    /// bytes are sent.
    async fn open_stream(&self) -> Result<Box<dyn MeshStream>, MeshError>;

    /// Accept the next peer-initiated bidirectional stream.
    async fn accept_stream(&self) -> Result<Box<dyn MeshStream>, MeshError>;

    /// Close the connection with an application error `code` and `reason`.
    /// QUIC close — and dropping every handle, which closes implicitly — is
    /// **immediate**: buffered tail data MAY be discarded, including data the
    /// transport already acked. When the tail matters, confirm at the
    /// application layer (await the peer's reply, or drain until the peer
    /// closes) before closing.
    fn close(&self, code: u32, reason: &[u8]);

    /// Resolves when the connection closes; returns the attributed cause.
    /// Fast and informative for a graceful close ([`CloseCause::Peer`]); an
    /// abrupt peer loss is NOT detected promptly (iroh does no liveness — the
    /// H8 finding; presence is proxd's) and surfaces as
    /// [`CloseCause::Transport`] once the QUIC idle timeout fires.
    async fn closed(&self) -> CloseCause;
}

/// The coordination protocol (`proxenos/coord/1`, byzantion/2.1). Under the
/// keyless rule (coordinator-roles part 1) it is the one protocol a seat dials
/// a keyless member for, and the one protocol a keyless seat dials. It lives
/// here because the admission hook decides that rule; `proxenos-mesh`
/// re-exports it as its `COORD_ALPN`.
pub const COORD_ALPN: &[u8] = b"proxenos/coord/1";

/// The hook's close reason (code 1) when it refuses a keyless member: the
/// remote endpoint is a member with no capability key. Informational, never
/// trust-bearing; "not in mesh membership" would be false of it.
pub const KEYLESS_PEER_REASON: &[u8] = b"unauthorized: endpoint has no capability key";

/// The hook's close reason (code 1) when this endpoint is itself a keyless
/// member and refuses its own non-coordination dial after the handshake: true
/// for the keyed endpoint that receives it.
pub const KEYLESS_LOCAL_REASON: &[u8] = b"unauthorized: dialing endpoint has no capability key";

/// The close reason (code 1) of a membership refusal.
const NOT_MEMBER_REASON: &[u8] = b"unauthorized: endpoint not in mesh membership";

/// Which end opened a connection, as the admission hook sees it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ConnSide {
    /// The remote endpoint dialled this one.
    Incoming,
    /// This endpoint dialled the remote one.
    Outgoing,
}

/// A membership view's answer to the keyless rule's question for one
/// connection (coordinator-roles part 1). Every view states one: the
/// question has no default answer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KeylessAnswer {
    /// The view's endpoints carry no keyless restriction; admission is the
    /// view's membership answer alone. `proxenos-agora`'s coordinator and
    /// door endpoints name this exemption.
    Exempt,
    /// The rule applies and allows the connection.
    Allowed,
    /// Refused: the remote endpoint is a keyless member, and the connection
    /// is not an outgoing coordination dial.
    PeerKeyless,
    /// Refused: this endpoint is itself a keyless member, and the connection
    /// is an outgoing dial on a protocol other than coordination.
    LocalKeyless,
}

/// The admission predicate the [`AdmissionHook`] gates on. Two questions:
/// may this TLS-verified `EndpointId` complete a handshake at all
/// ([`admits`](Self::admits)), and what does the keyless rule answer for this
/// connection ([`keyless_answer`](Self::keyless_answer))?
///
/// The single-mesh view is the blanket impl over the one phone-rooted
/// [`AuthorizedSet`] below: membership, and the keyless rule. The hosted relay
/// (`proxenos-agora`, byzantion/10.2) supplies a multi-slot view that widens
/// admission to "member of any registered slot ∪ any endpoint while a slot
/// warms" (ADR 0028 decision 7 — deliberately coarse at the transport layer;
/// the per-slot authority resolution and verify-on-ingest carry the security
/// at the stream level) and names its exemption from the keyless rule.
/// Fail closed: a poisoned lock denies.
pub trait MembershipView: Send + Sync + std::fmt::Debug {
    /// Whether `id` may be admitted at `after_handshake`.
    fn admits(&self, id: &MeshId) -> bool;

    /// The keyless rule's answer for a connection between `local` (the
    /// endpoint carrying the hook) and `peer`, on protocol `alpn`, opened from
    /// `side`. Asked after the handshake, and before an outgoing connect sends
    /// a packet. A `peer` that is not a member is not keyless; membership is
    /// [`admits`](Self::admits)'s question. Required, with no default, so a
    /// view added later states its answer or does not compile.
    fn keyless_answer(
        &self,
        peer: &MeshId,
        alpn: &[u8],
        side: ConnSide,
        local: &MeshId,
    ) -> KeylessAnswer;
}

/// The keyless rule over one installed set (coordinator-roles part 1): a
/// keyless member's incoming connection is refused on every protocol,
/// coordination included; an outgoing dial is allowed on [`COORD_ALPN`]
/// whoever is keyless, and on any other protocol only when neither end is a
/// keyless member. A local endpoint absent from the set is not keyless. The
/// single-mesh view answers with it, and so does any view that carries the
/// seat's rule.
pub fn keyless_rule(
    set: &AuthorizedSet,
    peer: &MeshId,
    alpn: &[u8],
    side: ConnSide,
    local: &MeshId,
) -> KeylessAnswer {
    match side {
        ConnSide::Incoming if set.is_keyless(peer) => KeylessAnswer::PeerKeyless,
        ConnSide::Incoming => KeylessAnswer::Allowed,
        ConnSide::Outgoing if alpn == COORD_ALPN => KeylessAnswer::Allowed,
        ConnSide::Outgoing if set.is_keyless(local) => KeylessAnswer::LocalKeyless,
        ConnSide::Outgoing if set.is_keyless(peer) => KeylessAnswer::PeerKeyless,
        ConnSide::Outgoing => KeylessAnswer::Allowed,
    }
}

/// The single-mesh view: admit iff `id` is in the one phone-rooted set, and
/// answer [`keyless_rule`] from the same set. Every seat / supervisor /
/// BYO-relay caller of [`AdmissionHook::new`] carries the rule; an
/// `Arc<RwLock<AuthorizedSet>>` coerces straight through it.
impl MembershipView for RwLock<AuthorizedSet> {
    fn admits(&self, id: &MeshId) -> bool {
        self.read().map(|s| s.contains(id)).unwrap_or(false)
    }

    fn keyless_answer(
        &self,
        peer: &MeshId,
        alpn: &[u8],
        side: ConnSide,
        local: &MeshId,
    ) -> KeylessAnswer {
        // A poisoned lock refuses, as `admits` does.
        self.read()
            .map(|s| keyless_rule(&s, peer, alpn, side, local))
            .unwrap_or(KeylessAnswer::PeerKeyless)
    }
}

/// The H1 one-way door: an `EndpointHooks` impl that admits a peer iff its
/// TLS-verified `EndpointId` is in the validated, unrevoked [`AuthorizedSet`],
/// and otherwise rejects at `after_handshake` — **before any application
/// stream can open**. The set is behind an `RwLock` so a rebuilt set applies
/// to every SUBSEQUENT handshake (H9's refuse half).
///
/// **The hook alone does not tear down established connections.** A
/// newly-revoked peer's live connections keep flowing until closed — tearing
/// them down on revocation is the daemon layer's job (it owns the connection
/// registry; the spike's H9 existing-connection teardown lived exactly there,
/// above this seam), the same ownership split as presence (H8).
///
/// **Enforcement is symmetric**: iroh runs `after_handshake` for outgoing
/// connections too, so every endpoint installs the hook whether it dials,
/// accepts, or both — otherwise a revoked-but-live peer keeps receiving
/// frames from healthy nodes that dial it off a stale `name→EndpointId`
/// mapping. Since byzantion/1.2 (freeze item ④) the hook is a REQUIRED
/// constructor parameter: a hookless mesh endpoint is unrepresentable
/// through the seam (see [`IrohTransport::bind`]).
///
/// **The keyless rule (coordinator-roles part 1).** The hook also asks its
/// view [`MembershipView::keyless_answer`], after the handshake and, with the
/// same predicate, before an outgoing connect sends a packet. Over the
/// single-mesh set that refuses a keyless member's incoming connection on
/// every protocol, dials a keyless member for [`COORD_ALPN`] only, and, while
/// this endpoint is itself a keyless member, refuses every dial but
/// [`COORD_ALPN`]. The plain constructor carries the rule; an endpoint that
/// must not (agora's coordinator and door endpoints) binds a view that names
/// its exemption. The bind supplies this endpoint's own id
/// ([`for_endpoint`](Self::for_endpoint)), and a rebind keeps it.
#[derive(Clone, Debug)]
pub struct AdmissionHook {
    view: Arc<dyn MembershipView>,
}

impl AdmissionHook {
    /// Gate admissions against the single phone-rooted `authorized` set (shared
    /// with whatever component rebuilds it from signed state — provision/revoke
    /// distribution is distinct from enforcement, and they meet here). The
    /// `Arc<RwLock<AuthorizedSet>>` coerces to the [`MembershipView`] seam via
    /// the blanket single-mesh impl, which answers the keyless rule.
    pub fn new(authorized: Arc<RwLock<AuthorizedSet>>) -> Self {
        Self { view: authorized }
    }

    /// Gate admissions against an arbitrary [`MembershipView`] — the hosted
    /// multi-slot relay's widened gate (byzantion/10.2), agora's single-mesh
    /// coordinator view, the door's. The view states its own keyless answer.
    pub fn with_view(view: Arc<dyn MembershipView>) -> Self {
        Self { view }
    }

    /// This hook bound to the endpoint `local` that carries it: the form iroh
    /// installs. [`IrohTransport`]'s binds do this with the bind's own key; a
    /// raw iroh endpoint built outside the seam (a spike) does it by hand.
    pub fn for_endpoint(&self, local: MeshId) -> BoundAdmissionHook {
        BoundAdmissionHook {
            view: self.view.clone(),
            local,
        }
    }
}

/// An [`AdmissionHook`] bound to the endpoint that carries it (see
/// [`AdmissionHook::for_endpoint`]). The keyless rule's local half needs that
/// endpoint's id, and a hook must never hold the endpoint itself.
#[derive(Clone, Debug)] // Debug is an `EndpointHooks` supertrait bound
pub struct BoundAdmissionHook {
    view: Arc<dyn MembershipView>,
    local: MeshId,
}

impl EndpointHooks for BoundAdmissionHook {
    fn before_connect<'a>(
        &'a self,
        remote_addr: &'a EndpointAddr,
        alpn: &'a [u8],
    ) -> impl Future<Output = BeforeConnectOutcome> + Send + 'a {
        // Only the keyless rule is asked here: a non-member target is still
        // refused after the handshake, as before.
        let peer = *remote_addr.id.as_bytes();
        let answer = self
            .view
            .keyless_answer(&peer, alpn, ConnSide::Outgoing, &self.local);
        async move {
            match answer {
                KeylessAnswer::Exempt | KeylessAnswer::Allowed => BeforeConnectOutcome::Accept,
                refused => {
                    tracing::debug!(
                        answer = ?refused,
                        "mesh dial refused before connect by the keyless rule"
                    );
                    BeforeConnectOutcome::Reject
                }
            }
        }
    }

    fn after_handshake<'a>(
        &'a self,
        conn: &'a Connection,
    ) -> impl Future<Output = AfterHandshakeOutcome> + Send + 'a {
        // Everything here is synchronous: the remote EndpointId is known
        // post-handshake and the decision is a set lookup. No lock is held
        // across an await point. A poisoned lock fails closed (deny).
        let id = *conn.remote_id().as_bytes();
        let reason: Option<&'static [u8]> = if !self.view.admits(&id) {
            Some(NOT_MEMBER_REASON)
        } else {
            let side = if conn.side().is_client() {
                ConnSide::Outgoing
            } else {
                ConnSide::Incoming
            };
            match self
                .view
                .keyless_answer(&id, conn.alpn(), side, &self.local)
            {
                KeylessAnswer::Exempt | KeylessAnswer::Allowed => None,
                KeylessAnswer::PeerKeyless => Some(KEYLESS_PEER_REASON),
                KeylessAnswer::LocalKeyless => Some(KEYLESS_LOCAL_REASON),
            }
        };
        async move {
            match reason {
                None => AfterHandshakeOutcome::Accept,
                Some(reason) => AfterHandshakeOutcome::Reject {
                    error_code: 1u32.into(),
                    reason: reason.to_vec(),
                },
            }
        }
    }
}

/// Upper bound on concurrently-driven inbound handshakes. Bounds the memory a
/// handshake flood can pin while still preventing a single stalled peer from
/// head-of-line-blocking admissions (a real rate limit is a mesh-phase
/// concern; this only keeps the accept path un-wedgeable and bounded).
const MAX_INFLIGHT_HANDSHAKES: usize = 64;

// Boxed because iroh's `Incoming` is `IntoFuture` (its concrete future type is
// not re-exported); one allocation per inbound handshake is negligible.
type InflightHandshake =
    std::pin::Pin<Box<dyn Future<Output = Result<Connection, ConnectingError>> + Send>>;

/// The bind inputs [`IrohTransport::rebind`] must reproduce (byzantion/10.5a):
/// everything the original bind consumed EXCEPT the relay posture (supplied
/// per rebind — it is the thing that changed) and the secret key (read back
/// from the live endpoint — identity is permanent across rebinds).
struct BindRecipe {
    alpns: Vec<Vec<u8>>,
    admission: AdmissionHook,
    loopback_only: bool,
    lan_service: Option<String>,
}

/// The iroh implementation of the seam (ADR 0015: QUIC/TLS 1.3,
/// dial-by-`EndpointId`, hole-punch + relay fallback).
pub struct IrohTransport {
    // `(endpoint, generation)` — swapped atomically by `rebind`, read (and
    // cloned out — iroh's `Endpoint` is an Arc-backed handle) by every other
    // method. The generation lets `accept` distinguish "MY endpoint closed
    // because a rebind replaced it" (follow the successor) from "the
    // transport closed" (report `Closed`). One lock holds both so a reader
    // can never pair a new endpoint with a stale generation. Never held
    // across an await.
    endpoint: RwLock<(Endpoint, u64)>,
    // The construction recipe `rebind` rebuilds from. Retained rather than
    // re-derived: ALPNs and the mDNS service name are not readable back off
    // a bound endpoint, and the admission hook must be the SAME hook (the
    // shared membership view) or a rebind would silently fork enforcement.
    recipe: BindRecipe,
    // In-flight inbound handshakes, driven concurrently by `accept`. An
    // un-polled iroh `Incoming` makes no handshake progress, so awaiting them
    // one at a time would serialize every admission behind the slowest peer —
    // a silent dialer would hold the loop for the full QUIC idle timeout
    // (~30 s). Behind a tokio Mutex: concurrent `accept` callers serialize,
    // which matches the one-accept-loop usage.
    inflight: tokio::sync::Mutex<FuturesUnordered<InflightHandshake>>,
    // Serializes rebinds. The supervisor's ordered relay-op executor is the
    // one production caller, so this is belt-and-suspenders — but two
    // concurrent rebinds interleaving build/swap/close would leak a live
    // endpoint, which is worth a Mutex to make unrepresentable.
    rebind_serial: tokio::sync::Mutex<()>,
}

impl IrohTransport {
    /// Bind an offline, direct-only endpoint (loopback, `RelayMode::Disabled`,
    /// no discovery) — deterministic for local/same-host use and tests, and it
    /// contacts no n0 infrastructure (the H3a posture). `admission` is
    /// required exactly as on [`bind`](Self::bind).
    pub async fn bind_local(
        secret: SecretKey,
        alpns: Vec<Vec<u8>>,
        admission: AdmissionHook,
    ) -> Result<Self, MeshError> {
        Self::bind(secret, alpns, RelayMode::Disabled, admission, true, None).await
    }

    /// General bind on the `Minimal` preset. `relay` selects the relay
    /// posture; `loopback_only` binds `127.0.0.1:0` (no LAN exposure);
    /// `admission` installs the H1 gate — REQUIRED since byzantion/1.2
    /// (freeze item ④: enforcement is symmetric, so a hookless mesh endpoint
    /// is unrepresentable through the seam; see [`AdmissionHook`]). A fresh
    /// deny-all endpoint binds over an empty [`AuthorizedSet`] — the
    /// fail-closed boot posture — never without a hook.
    ///
    /// `lan_discovery` (byzantion/2.1, the ratified mDNS rider): a
    /// `Some(service_name)` adds mDNS address lookup under that name —
    /// link-local multicast by protocol, ADDRESSING ONLY (lookup feeds dial
    /// candidates; `after_handshake` admission still gates every connection,
    /// dial-side included). The name is wire-visible on the local segment
    /// forever — callers pass a registry constant, never an ad-hoc string.
    /// [`bind_local`](Self::bind_local) never enables it (hermetic tests
    /// must not broadcast).
    ///
    /// The signature is the real guard; this doctest documents it and
    /// catches an `Option`/default creeping back:
    ///
    /// ```compile_fail,E0308
    /// # async fn hookless() {
    /// // `None` (the pre-byzantion/1.2 Option shape) is not an
    /// // AdmissionHook: a hookless bind does not typecheck.
    /// let _ = proxenos_ipc::IrohTransport::bind(
    ///     iroh::SecretKey::from_bytes(&[7u8; 32]),
    ///     vec![b"proxenos-mesh/0".to_vec()],
    ///     iroh::endpoint::RelayMode::Disabled,
    ///     None,
    ///     true,
    ///     None,
    /// )
    /// .await;
    /// # }
    /// ```
    pub async fn bind(
        secret: SecretKey,
        alpns: Vec<Vec<u8>>,
        relay: RelayMode,
        admission: AdmissionHook,
        loopback_only: bool,
        lan_discovery: Option<&str>,
    ) -> Result<Self, MeshError> {
        let recipe = BindRecipe {
            alpns: alpns.clone(),
            admission: admission.clone(),
            loopback_only,
            lan_service: lan_discovery.map(str::to_string),
        };
        let endpoint = Self::build_endpoint(
            secret,
            alpns,
            relay,
            admission,
            loopback_only,
            lan_discovery,
        )
        .await?;
        Ok(Self {
            endpoint: RwLock::new((endpoint, 0)),
            recipe,
            inflight: tokio::sync::Mutex::new(FuturesUnordered::new()),
            rebind_serial: tokio::sync::Mutex::new(()),
        })
    }

    /// The one endpoint constructor — `bind` and `rebind` MUST produce
    /// identically configured endpoints (same preset, same hook, same
    /// discovery posture) or a rebind would be a silent posture change.
    async fn build_endpoint(
        secret: SecretKey,
        alpns: Vec<Vec<u8>>,
        relay: RelayMode,
        admission: AdmissionHook,
        loopback_only: bool,
        lan_discovery: Option<&str>,
    ) -> Result<Endpoint, MeshError> {
        // The hook is bound to this key's id: the keyless rule's local half.
        // A rebind passes the same key, so the successor answers identically.
        let local = *secret.public().as_bytes();
        let mut builder = Endpoint::builder(iroh::endpoint::presets::Minimal)
            .secret_key(secret)
            .alpns(alpns)
            .relay_mode(relay)
            // owed/release-readiness/t13/66: system nameservers ONLY. iroh's
            // default resolver keeps a tier of public resolvers (Cloudflare,
            // Google, Quad9) behind the system's and asks them once the
            // system's fail — a relay's hostname, from this seat's address,
            // sent to a third party nobody chose. With the tier off a system
            // resolver failure is a resolution failure: relayed paths wait
            // for DNS, direct paths are unaffected.
            .dns_resolver(
                iroh::dns::DnsResolver::builder()
                    .with_system_defaults()
                    .disable_fallback()
                    .build(),
            )
            .hooks(admission.for_endpoint(local));
        if let Some(service_name) = lan_discovery {
            builder = builder.address_lookup(
                iroh_mdns_address_lookup::MdnsAddressLookup::builder()
                    .service_name(service_name.to_string()),
            );
        }
        if loopback_only {
            builder = builder
                .bind_addr((Ipv4Addr::LOCALHOST, 0))
                .map_err(|e| MeshError::Bind(format!("bind_addr: {e}")))?;
        }
        builder
            .bind()
            .await
            .map_err(|e| MeshError::Bind(e.to_string()))
    }

    /// The current endpoint handle (cloned out — never hold the slot lock
    /// across an await).
    fn current(&self) -> Endpoint {
        self.endpoint
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .0
            .clone()
    }

    /// The current endpoint with its rebind generation — `accept`'s basis for
    /// telling a replaced endpoint from a closed transport.
    fn current_with_generation(&self) -> (Endpoint, u64) {
        let slot = self.endpoint.read().unwrap_or_else(PoisonError::into_inner);
        (slot.0.clone(), slot.1)
    }

    /// Replace the inner endpoint with a freshly bound one carrying `relay`
    /// as its relay posture (byzantion/10.5a — the seat-side voucher-refresh
    /// cure). Identity (the secret key), ALPNs, the admission hook, and the
    /// discovery posture are preserved from the original bind; ONLY the relay
    /// posture changes.
    ///
    /// This exists because iroh resolves a relay's `auth_token` ONCE, at
    /// `ActiveRelayActor` creation, and `insert_relay`/`remove_relay` never
    /// restart a live actor — so a rotated credential is unpresentable on a
    /// running endpoint (measured live by `proxenos-agora`'s
    /// `local_twin::a_live_relay_auth_swap_never_re_authenticates`; a
    /// relay-side disconnect does not help either, per its sibling arm).
    /// Rebinding is the one client-side lever that reaches the actor.
    ///
    /// Every clone of this transport heals automatically: the swap happens
    /// beneath the shared handle, in-flight `accept` follows the successor by
    /// generation, and the next dial/status call reads the new endpoint. The
    /// cost is real and deliberate: every live QUIC connection on the old
    /// endpoint drops (callers re-dial by their existing machinery) and the
    /// local sockets re-bind to fresh ephemeral ports (peers re-learn them
    /// from the next directory publish).
    ///
    /// Failure ordering is fail-safe: the new endpoint is FULLY bound before
    /// the swap, so a bind error leaves the old endpoint live and untouched.
    pub async fn rebind(&self, relay: RelayMode) -> Result<(), MeshError> {
        let _serial = self.rebind_serial.lock().await;
        let secret = self.current().secret_key().clone();
        let fresh = Self::build_endpoint(
            secret,
            self.recipe.alpns.clone(),
            relay,
            self.recipe.admission.clone(),
            self.recipe.loopback_only,
            self.recipe.lan_service.as_deref(),
        )
        .await?;
        let (old, generation) = {
            let mut slot = self
                .endpoint
                .write()
                .unwrap_or_else(PoisonError::into_inner);
            let old = std::mem::replace(&mut slot.0, fresh);
            slot.1 += 1;
            (old, slot.1)
        };
        old.close().await;
        tracing::info!(target: "mesh", generation, "mesh endpoint rebound");
        Ok(())
    }

    /// Escape hatch to the underlying iroh endpoint for iroh-specific
    /// configuration the seam deliberately does not model (e.g. custom relay
    /// or discovery wiring). Code that only speaks the seam never needs it.
    /// A clone of the CURRENT endpoint (an Arc-backed handle): a
    /// [`rebind`](Self::rebind) replaces the inner endpoint, so a held return
    /// value can go stale — re-call rather than retain.
    pub fn endpoint(&self) -> Endpoint {
        self.current()
    }

    /// Dial `peer` with its home-relay URL as the addressing hint
    /// (byzantion/1.3, a recorded M1.3 deviation): iroh requires SOME
    /// addressing information on a dial — under the `Minimal` preset there is
    /// no discovery, so a peer beyond direct `hints` is reachable only when
    /// the `EndpointAddr` carries its relay. Inherent rather than on
    /// [`MeshTransport`] deliberately: a relay URL is an iroh-shaped concept
    /// and the trait stays transport-neutral (the m11 spike reached this via
    /// the raw [`endpoint()`](Self::endpoint) escape hatch, which cannot
    /// re-enter the seam). This adds addressing, never authority — admission
    /// still gates symmetrically at `after_handshake`.
    pub async fn dial_with_relay(
        &self,
        peer: MeshId,
        relay_url: &str,
        hints: &[SocketAddr],
        alpn: &[u8],
    ) -> Result<Box<dyn MeshConn>, MeshError> {
        let id = iroh::PublicKey::from_bytes(&peer)
            .map_err(|e| MeshError::Dial(format!("bad peer id: {e}")))?;
        let url: RelayUrl = relay_url
            .parse()
            .map_err(|e| MeshError::Dial(format!("bad relay url {relay_url:?}: {e}")))?;
        let mut addr = EndpointAddr::new(id).with_relay_url(url);
        for hint in hints {
            addr = addr.with_ip_addr(*hint);
        }
        let conn = self
            .current()
            .connect(addr, alpn)
            .await
            .map_err(|e| MeshError::Dial(e.to_string()))?;
        Ok(Box::new(IrohConn { conn }))
    }

    /// Insert `url` into the endpoint's live relay map (byzantion/5.3),
    /// optionally carrying `auth_token` as this relay's connect-time bearer
    /// credential (byzantion/10.5a). A purely mechanical seam — the policy
    /// deciding WHAT may be inserted (the signed relay ceiling) and WHICH
    /// relays deserve a token (the managed-suffix match) lives entirely above
    /// it, in the supervisor. Returns whether an existing configuration was
    /// replaced. No-op once the endpoint closed.
    ///
    /// Note the recorded posture floor: an endpoint bound
    /// `RelayMode::Disabled` constructs no relay transport, so inserts only
    /// take live effect on an endpoint bound with a relay posture — the
    /// caller stages the 0→n flip until rebind.
    pub async fn insert_relay(&self, url: RelayUrl, auth_token: Option<&str>) -> bool {
        let config = iroh::RelayConfig::from(url.clone());
        let config = match auth_token {
            Some(token) => config.with_auth_token(token),
            None => config,
        };
        self.current()
            .insert_relay(url, Arc::new(config))
            .await
            .is_some()
    }

    /// Remove `url` from the endpoint's live relay map (byzantion/5.3) — the
    /// mechanical twin of [`insert_relay`](Self::insert_relay). Returns
    /// whether an entry existed. No-op once the endpoint closed.
    pub async fn remove_relay(&self, url: &RelayUrl) -> bool {
        self.current().remove_relay(url).await.is_some()
    }

    /// The locally bound socket addresses — usable as dial `hints` by peers
    /// that can reach this endpoint directly (same host / LAN), keeping
    /// offline operation deterministic without discovery.
    pub fn bound_sockets(&self) -> Vec<SocketAddr> {
        self.current().bound_sockets().into_iter().collect()
    }

    /// A point-in-time sample of each home relay's connection state
    /// (byzantion/10.5a): `(url, connected, last_error)`. iroh exposes this as
    /// a `Watcher`; the supervisor samples it on its existing tick rather than
    /// holding a watch task, so this flattens to the current value and the
    /// error to its display string.
    ///
    /// `last_error` is the relay's own refusal text when it refused — which is
    /// where the entitlement gate's `entitlement:` / `unauthorized:` grammar
    /// reaches the seat. It is REMOTE-SUPPLIED and carries no authority: the
    /// seat classifies it for display and never branches admission on it.
    pub fn home_relay_status(&self) -> Vec<(RelayUrl, bool, Option<String>)> {
        use iroh::Watcher as _;
        self.current()
            .home_relay_status()
            .get()
            .into_iter()
            .map(|s| {
                (
                    s.url().clone(),
                    s.is_connected(),
                    // ALTERNATE formatting is load-bearing, not cosmetic: an
                    // `AnyError`'s plain `Display` renders only the FIRST
                    // non-transparent frame, and iroh's outermost frame is the
                    // generic "Failed to connect to relay server". The relay's
                    // typed `entitlement:` / `unauthorized:` reason sits three
                    // frames down, so `{}` silently discards exactly the text
                    // the seat classifies on — shipped that way until the
                    // byzantion/10.5a twin captured it live.
                    //
                    // The guard is CROSS-CRATE by necessity: reconstructing a
                    // layered `AnyError` needs `n0-error`, which is only a
                    // transitive dependency here. Reverting this to
                    // `ToString::to_string` compiles clean and fails
                    // `proxenos-agora`'s `local_twin::no_voucher_denied_at_connect`
                    // and `local_twin::typed_reason_prefix_stable`.
                    s.last_error().map(|e| format!("{e:#}")),
                )
            })
            .collect()
    }
}

#[async_trait]
impl MeshTransport for IrohTransport {
    fn local_id(&self) -> MeshId {
        // Invariant across rebinds: `rebind` re-uses the live endpoint's
        // secret key, so either generation answers identically.
        *self.current().id().as_bytes()
    }

    async fn dial(
        &self,
        peer: MeshId,
        hints: &[SocketAddr],
        alpn: &[u8],
    ) -> Result<Box<dyn MeshConn>, MeshError> {
        let id = iroh::PublicKey::from_bytes(&peer)
            .map_err(|e| MeshError::Dial(format!("bad peer id: {e}")))?;
        let mut addr = EndpointAddr::new(id);
        for hint in hints {
            addr = addr.with_ip_addr(*hint);
        }
        let conn = self
            .current()
            .connect(addr, alpn)
            .await
            .map_err(|e| MeshError::Dial(e.to_string()))?;
        Ok(Box::new(IrohConn { conn }))
    }

    async fn accept(&self) -> Result<Box<dyn MeshConn>, MeshError> {
        // A peer rejected by the AdmissionHook errors during establishment and
        // never yields a Connection — its failure is logged and skipped (H1:
        // the rejected peer cannot reach the application layer). Handshakes
        // are driven CONCURRENTLY (bounded by MAX_INFLIGHT_HANDSHAKES): a
        // stalled or slow peer cannot head-of-line-block admissions, because
        // the next incoming is polled while earlier ones are still shaking.
        let mut inflight = self.inflight.lock().await;
        let (mut endpoint, mut generation) = self.current_with_generation();
        loop {
            tokio::select! {
                maybe = endpoint.accept(), if inflight.len() < MAX_INFLIGHT_HANDSHAKES => {
                    match maybe {
                        Some(incoming) => inflight.push(Box::pin(incoming.into_future())),
                        None => {
                            // Endpoint closed: drain what's already
                            // handshaking, then either follow a rebind's
                            // successor endpoint (byzantion/10.5a — the swap
                            // is invisible to accept-loop callers, whose
                            // "accept() only errs when the endpoint closed"
                            // invariant must keep meaning THE TRANSPORT) or
                            // report closure.
                            while let Some(res) = inflight.next().await {
                                match res {
                                    Ok(conn) => return Ok(Box::new(IrohConn { conn })),
                                    Err(e) => tracing::debug!(
                                        error = %e,
                                        "mesh inbound handshake failed (admission reject or transport error)"
                                    ),
                                }
                            }
                            let (successor, current_generation) = self.current_with_generation();
                            if current_generation > generation {
                                endpoint = successor;
                                generation = current_generation;
                                continue;
                            }
                            return Err(MeshError::Closed);
                        }
                    }
                }
                Some(res) = inflight.next() => match res {
                    Ok(conn) => return Ok(Box::new(IrohConn { conn })),
                    // An intended H1 rejection and a systemic failure (ALPN
                    // mismatch, clock skew rejecting every member) look the
                    // same to a silent loop — keep the error visible.
                    Err(e) => tracing::debug!(
                        error = %e,
                        "mesh inbound handshake failed (admission reject or transport error)"
                    ),
                },
            }
        }
    }
}

/// An iroh connection behind the [`MeshConn`] seam.
pub struct IrohConn {
    conn: Connection,
}

#[async_trait]
impl MeshConn for IrohConn {
    fn peer_id(&self) -> MeshId {
        *self.conn.remote_id().as_bytes()
    }

    fn alpn(&self) -> Vec<u8> {
        self.conn.alpn().to_vec()
    }

    fn path(&self) -> PathMetrics {
        // A snapshot of iroh's live path list (the m11 `path_report` pattern,
        // byzantion/1.3). Advisory observability only — never a presence or
        // admission input; the MEASURED direct-vs-relay ratios under real
        // NAT/relay stay the fleet-gated H4/M1.4 milestone.
        let paths = self.conn.paths();
        let (mut ip, mut relay) = (0usize, 0usize);
        let mut selected_kind: Option<PathKind> = None;
        let mut rtt_ms: Option<f64> = None;
        let mut relay_url: Option<String> = None;
        for p in paths.iter() {
            if p.is_ip() {
                ip += 1;
            }
            if p.is_relay() {
                relay += 1;
                // Prefer the selected relay path's URL; else the first seen.
                if (relay_url.is_none() || p.is_selected())
                    && let TransportAddr::Relay(url) = p.remote_addr()
                {
                    relay_url = Some(url.to_string());
                }
            }
            if p.is_selected() {
                rtt_ms = Some(p.rtt().as_secs_f64() * 1000.0);
                selected_kind = Some(if p.is_relay() {
                    PathKind::Relay
                } else if p.is_ip() {
                    PathKind::Direct
                } else {
                    PathKind::Unknown
                });
            }
        }
        // The selected path is what carries application data, so it names the
        // kind; without one, all we can honestly say is which kinds exist.
        let path_kind = selected_kind.unwrap_or(match (ip > 0, relay > 0) {
            (true, true) => PathKind::Mixed,
            (true, false) => PathKind::Direct,
            (false, true) => PathKind::Relay,
            (false, false) => PathKind::Unknown,
        });
        PathMetrics {
            path_kind,
            rtt_ms,
            relay_url,
            // Migration counting needs state across snapshots; this stateless
            // accessor reports 0 rather than guessing (H4 measures for real).
            path_changes: 0,
        }
    }

    fn rx_datagrams(&self) -> u64 {
        // noq counts every datagram it decodes for this connection, on every
        // path, into the connection-wide total.
        self.conn.stats().udp_rx.datagrams
    }

    async fn open_stream(&self) -> Result<Box<dyn MeshStream>, MeshError> {
        let (send, recv) = self
            .conn
            .open_bi()
            .await
            .map_err(|e| MeshError::Stream(format!("open_bi: {e}")))?;
        Ok(Box::new(IrohBiStream::new(recv, send)))
    }

    async fn accept_stream(&self) -> Result<Box<dyn MeshStream>, MeshError> {
        let (send, recv) = self
            .conn
            .accept_bi()
            .await
            .map_err(|e| MeshError::Stream(format!("accept_bi: {e}")))?;
        Ok(Box::new(IrohBiStream::new(recv, send)))
    }

    fn close(&self, code: u32, reason: &[u8]) {
        self.conn.close(code.into(), reason);
    }

    async fn closed(&self) -> CloseCause {
        match self.conn.closed().await {
            ConnectionError::ApplicationClosed(ac) => CloseCause::Peer {
                code: ac.error_code.into_inner(),
                reason: ac.reason.to_vec(),
            },
            ConnectionError::LocallyClosed => CloseCause::Local,
            e => CloseCause::Transport(e.to_string()),
        }
    }
}

// The graduated H1 gate, proven in-tree: an authorized member completes a real
// proxd-frame round-trip over iroh through `Connection::from_iroh_stream`
// (H5), while a non-member is refused at `after_handshake` and never reaches
// the server's application layer (H1). Offline-deterministic: loopback,
// RelayMode::Disabled, explicit dial hints — no discovery, no n0 contact.
#[cfg(test)]
mod tests {
    use super::*;
    use crate::Connection as IpcConnection;
    use proxenos_mesh_cert::{AuthorizedSet, MeshRoot, VerifierPolicy};
    use proxenos_proto::ipc::PingResponse;
    use std::sync::atomic::AtomicUsize;
    use std::time::Duration;

    const ALPN: &[u8] = b"proxenos-mesh-test/0";
    const NOW: u64 = 1;
    const VALID_UNTIL: u64 = NOW + 30 * 86_400;

    fn random_secret() -> SecretKey {
        let mut seed = [0u8; 32];
        rand_core::RngCore::fill_bytes(&mut rand_core::OsRng, &mut seed);
        SecretKey::from_bytes(&seed)
    }

    /// The stranger's endpoint: RAW iroh, same posture as `bind_local` but no
    /// hooks — the faithful attacker model (real strangers don't run our
    /// constructor, which since byzantion/1.2 cannot be built hookless).
    async fn raw_stranger_endpoint(secret: SecretKey) -> Endpoint {
        Endpoint::builder(iroh::endpoint::presets::Minimal)
            .secret_key(secret)
            .alpns(vec![ALPN.to_vec()])
            .relay_mode(RelayMode::Disabled)
            .bind_addr((Ipv4Addr::LOCALHOST, 0))
            .unwrap()
            .bind()
            .await
            .unwrap()
    }

    /// A stranger's best attempt at the member round-trip, straight on the
    /// raw iroh API.
    async fn try_raw_roundtrip(
        endpoint: &Endpoint,
        peer: MeshId,
        hints: &[SocketAddr],
    ) -> Result<(), String> {
        let d = Duration::from_secs(10);
        let id = iroh::PublicKey::from_bytes(&peer).map_err(|e| e.to_string())?;
        let mut addr = EndpointAddr::new(id);
        for hint in hints {
            addr = addr.with_ip_addr(*hint);
        }
        let conn = tokio::time::timeout(d, endpoint.connect(addr, ALPN))
            .await
            .map_err(|_| "dial timed out".to_string())?
            .map_err(|e| e.to_string())?;
        let (send, recv) = tokio::time::timeout(d, conn.open_bi())
            .await
            .map_err(|_| "open_bi timed out".to_string())?
            .map_err(|e| e.to_string())?;
        let mut framed = IpcConnection::from_iroh_stream(
            tokio::io::join(recv, send),
            *conn.remote_id().as_bytes(),
        );
        let ping = PingResponse {
            daemon_version: "raw-stranger".into(),
        };
        tokio::time::timeout(d, framed.send(&ping))
            .await
            .map_err(|_| "send timed out".to_string())?
            .map_err(|e| e.to_string())?;
        let echoed: Option<PingResponse> = tokio::time::timeout(d, framed.recv())
            .await
            .map_err(|_| "recv timed out".to_string())?
            .map_err(|e| e.to_string())?;
        if echoed.as_ref() == Some(&ping) {
            Ok(())
        } else {
            Err(format!("echo mismatch: {echoed:?}"))
        }
    }

    async fn try_roundtrip(
        t: &IrohTransport,
        peer: MeshId,
        hints: &[SocketAddr],
    ) -> Result<(), String> {
        let d = Duration::from_secs(10);
        let conn = tokio::time::timeout(d, t.dial(peer, hints, ALPN))
            .await
            .map_err(|_| "dial timed out".to_string())?
            .map_err(|e| e.to_string())?;
        let stream = tokio::time::timeout(d, conn.open_stream())
            .await
            .map_err(|_| "open_stream timed out".to_string())?
            .map_err(|e| e.to_string())?;
        let mut framed = IpcConnection::from_iroh_stream(stream, conn.peer_id());
        let ping = PingResponse {
            daemon_version: "mesh-graduation".into(),
        };
        tokio::time::timeout(d, framed.send(&ping))
            .await
            .map_err(|_| "send timed out".to_string())?
            .map_err(|e| e.to_string())?;
        let echoed: Option<PingResponse> = tokio::time::timeout(d, framed.recv())
            .await
            .map_err(|_| "recv timed out".to_string())?
            .map_err(|e| e.to_string())?;
        if echoed.as_ref() == Some(&ping) {
            Ok(())
        } else {
            Err(format!("echo mismatch: {echoed:?}"))
        }
    }

    fn member_payload(id: [u8; 32], device: &str) -> proxenos_mesh_cert::CertPayload {
        proxenos_mesh_cert::CertPayload {
            endpoint_id: id.to_vec(),
            device_uuid: device.to_string(),
            user_id: "u".to_string(),
            role: "member".to_string(),
            chain_depth: 1,
            allowed_routes: vec![],
            not_after_unix: VALID_UNTIL,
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

    #[tokio::test]
    async fn admits_member_rejects_nonmember_before_any_stream() {
        // A phone-root stand-in mints certs for A (server) and B (member);
        // C binds a valid iroh endpoint but holds no cert.
        let (sk_a, sk_b, sk_c) = (random_secret(), random_secret(), random_secret());
        let (id_a, id_b) = (*sk_a.public().as_bytes(), *sk_b.public().as_bytes());

        let root = MeshRoot::generate();
        let certs = vec![
            root.mint(member_payload(id_a, "00000000-0000-4000-8000-0000000000da"))
                .unwrap(),
            root.mint(member_payload(id_b, "00000000-0000-4000-8000-0000000000db"))
                .unwrap(),
        ];
        // Membership arrives as the byzantion/1.2 signed snapshot (epoch 1);
        // the software root's certs carry dev_software provenance, so the
        // verifier states AllowDevSoftware explicitly.
        let snapshot = root.sign_snapshot(1, &certs, &[]).expect("sign snapshot");
        let set = AuthorizedSet::from_snapshot(
            &snapshot,
            &root.root_public_sec1(),
            NOW,
            VerifierPolicy::AllowDevSoftware,
        )
        .unwrap();
        assert_eq!(set.len(), 2);
        let authorized = Arc::new(RwLock::new(set));

        // Enforcement is symmetric: BOTH members carry the (now mandatory)
        // hook (A gates its accepts; B gates its own dials — B's dial to A
        // succeeds because A is in the set). C holds no cert and binds a RAW
        // iroh endpoint outside the seam.
        let a = IrohTransport::bind_local(
            sk_a,
            vec![ALPN.to_vec()],
            AdmissionHook::new(authorized.clone()),
        )
        .await
        .unwrap();
        let b =
            IrohTransport::bind_local(sk_b, vec![ALPN.to_vec()], AdmissionHook::new(authorized))
                .await
                .unwrap();
        let c = raw_stranger_endpoint(sk_c).await;

        let a_id = a.local_id();
        let a_hints = a.bound_sockets();
        assert!(!a_hints.is_empty());

        // Server: accept ONE admitted connection, echo one frame through the
        // real proxd Connection, report who it was. After echoing, drain until
        // the client closes — dropping the QUIC send-half un-drained would
        // RESET the stream and could discard the not-yet-acked echo.
        let server = tokio::spawn(async move {
            let conn = a.accept().await.unwrap();
            let peer = conn.peer_id();
            let stream = conn.accept_stream().await.unwrap();
            let mut framed = IpcConnection::from_iroh_stream(stream, peer);
            assert_eq!(framed.peer().mesh_id, Some(peer));
            let msg: PingResponse = framed.recv().await.unwrap().unwrap();
            framed.send(&msg).await.unwrap();
            let _ = framed.recv::<PingResponse>().await; // wait for client close
            peer
        });

        // Unauthorized C first: the round-trip MUST fail (rejected at
        // after_handshake — surfaced to the dialer as a dial/stream error).
        let denied = try_raw_roundtrip(&c, a_id, &a_hints).await;
        assert!(denied.is_err(), "unauthorized peer completed a round-trip");

        // Member B: byte-identical echo through the graduated seam.
        try_roundtrip(&b, a_id, &a_hints).await.unwrap();

        // The server's application layer only ever saw B — never C (H1).
        let admitted = server.await.unwrap();
        assert_eq!(admitted, id_b);
    }

    #[tokio::test]
    async fn close_cause_is_structured_and_loopback_path_is_direct() {
        // byzantion/1.3: the supervisor's presence machine records
        // peer_closed{code, reason}, so `closed()` must carry BOTH halves
        // structurally (quinn's ApplicationClosed Display prints one or the
        // other, never reliably both). A closes with an application
        // code+reason; B observes CloseCause::Peer with both; A's own view of
        // its local close is CloseCause::Local. The same loopback pair pins
        // the populated path(): a RelayMode::Disabled direct connection
        // reports PathKind::Direct and no relay_url.
        let (sk_a, sk_b) = (random_secret(), random_secret());
        let (id_a, id_b) = (*sk_a.public().as_bytes(), *sk_b.public().as_bytes());
        let root = MeshRoot::generate();
        let certs = vec![
            root.mint(member_payload(id_a, "00000000-0000-4000-8000-0000000000da"))
                .unwrap(),
            root.mint(member_payload(id_b, "00000000-0000-4000-8000-0000000000db"))
                .unwrap(),
        ];
        let snapshot = root.sign_snapshot(1, &certs, &[]).expect("sign snapshot");
        let set = AuthorizedSet::from_snapshot(
            &snapshot,
            &root.root_public_sec1(),
            NOW,
            VerifierPolicy::AllowDevSoftware,
        )
        .unwrap();
        let authorized = Arc::new(RwLock::new(set));

        let a = IrohTransport::bind_local(
            sk_a,
            vec![ALPN.to_vec()],
            AdmissionHook::new(authorized.clone()),
        )
        .await
        .unwrap();
        let b =
            IrohTransport::bind_local(sk_b, vec![ALPN.to_vec()], AdmissionHook::new(authorized))
                .await
                .unwrap();

        let a_id = a.local_id();
        let a_hints = a.bound_sockets();
        let d = Duration::from_secs(10);

        // Keep A's endpoint alive until B has OBSERVED the close: a closing
        // endpoint only re-sends its CONNECTION_CLOSE in response to incoming
        // packets, and B is idle — if A drops immediately after the local
        // close resolves, an unflushed close leaves B waiting for the idle
        // timeout instead.
        let (done_tx, done_rx) = tokio::sync::oneshot::channel::<()>();
        let server = tokio::spawn(async move {
            let conn = a.accept().await.unwrap();
            conn.close(2, b"revoked");
            // The local close is attributed as Local, not Peer.
            let cause = tokio::time::timeout(d, conn.closed()).await.unwrap();
            let _ = done_rx.await;
            cause
        });

        let conn = tokio::time::timeout(d, b.dial(a_id, &a_hints, ALPN))
            .await
            .unwrap()
            .unwrap();

        // Loopback, RelayMode::Disabled: the only paths are direct IP.
        let metrics = conn.path();
        assert_eq!(metrics.path_kind, PathKind::Direct);
        assert!(metrics.relay_url.is_none());
        // The handshake's packets from A were received: the liveness count
        // the ssh dial leg decides on is live, not the trait's default 0
        // (owed/release-readiness/t13/12; the relayed and dead-path halves
        // are pinned on raw iroh in proxenos-agora's `relay_liveness`).
        assert!(
            conn.rx_datagrams() > 0,
            "IrohConn::rx_datagrams must count the peer's datagrams"
        );

        let cause = tokio::time::timeout(d, conn.closed()).await.unwrap();
        assert_eq!(
            cause,
            CloseCause::Peer {
                code: 2,
                reason: b"revoked".to_vec(),
            }
        );
        let _ = done_tx.send(());
        assert_eq!(server.await.unwrap(), CloseCause::Local);
    }

    /// gortyn/4.1 P4-6, the SEAM half: over the REAL iroh adapter, a
    /// `MeshStream::reset()` makes the peer's read fail
    /// `ConnectionReset`, while dropping the stream makes the same read
    /// return EOF. Both legs run on one connection pair, because the claim
    /// is the DIFFERENCE between them — a test that only proved "reset ends
    /// the stream" would pass against the pre-4.1 drop-is-finish behaviour
    /// the tenant's terminal table cannot live with.
    ///
    /// This is deliberately not a stub test. `PlainMeshStream::reset` sets a
    /// flag and `Drop` on a duplex half yields EOF for both cases, so a fake
    /// stream cannot tell these two apart at all: only a real QUIC pair
    /// carries RESET_STREAM.
    #[tokio::test]
    async fn reset_is_observed_as_a_transport_reset_and_drop_as_eof() {
        use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};

        let (sk_a, sk_b) = (random_secret(), random_secret());
        let (id_a, id_b) = (*sk_a.public().as_bytes(), *sk_b.public().as_bytes());
        let root = MeshRoot::generate();
        let certs = vec![
            root.mint(member_payload(id_a, "00000000-0000-4000-8000-0000000000ca"))
                .unwrap(),
            root.mint(member_payload(id_b, "00000000-0000-4000-8000-0000000000cb"))
                .unwrap(),
        ];
        let snapshot = root.sign_snapshot(1, &certs, &[]).expect("sign snapshot");
        let set = AuthorizedSet::from_snapshot(
            &snapshot,
            &root.root_public_sec1(),
            NOW,
            VerifierPolicy::AllowDevSoftware,
        )
        .unwrap();
        let authorized = Arc::new(RwLock::new(set));

        let a = IrohTransport::bind_local(
            sk_a,
            vec![ALPN.to_vec()],
            AdmissionHook::new(authorized.clone()),
        )
        .await
        .unwrap();
        let b =
            IrohTransport::bind_local(sk_b, vec![ALPN.to_vec()], AdmissionHook::new(authorized))
                .await
                .unwrap();
        let (a_id, a_hints) = (a.local_id(), a.bound_sockets());
        let d = Duration::from_secs(10);

        // The accepting side: two streams, the first reset, the second
        // dropped. A byte is written on each first so the lazy QUIC stream
        // actually reaches the peer's `accept_stream`.
        //
        // `primed` / `observed` remove two confounds a blind sleep leaves
        // in: the dialer reads its priming bytes BEFORE either ending is
        // issued (so an ending cannot race ahead of the data), and the
        // endpoint stays alive until the dialer has observed both (so the
        // no-reset splice below produces a clean EOF — the exact wrong
        // behaviour — instead of an endpoint-drop transport error).
        let (primed_tx, primed_rx) = tokio::sync::oneshot::channel::<()>();
        let (observed_tx, observed_rx) = tokio::sync::oneshot::channel::<()>();
        let server = tokio::spawn(async move {
            let conn = a.accept().await.unwrap();
            let mut reset_me = conn.accept_stream().await.unwrap();
            reset_me.write_all(b"x").await.unwrap();
            reset_me.flush().await.unwrap();
            let mut drop_me = conn.accept_stream().await.unwrap();
            drop_me.write_all(b"y").await.unwrap();
            drop_me.flush().await.unwrap();
            primed_rx.await.expect("dialer read its priming bytes");
            reset_me.reset();
            drop(reset_me);
            drop(drop_me);
            let _ = observed_rx.await;
            conn
        });

        let conn = tokio::time::timeout(d, b.dial(a_id, &a_hints, ALPN))
            .await
            .unwrap()
            .unwrap();
        let mut reset_side = conn.open_stream().await.unwrap();
        reset_side.write_all(b"1").await.unwrap();
        reset_side.flush().await.unwrap();
        let mut drop_side = conn.open_stream().await.unwrap();
        drop_side.write_all(b"2").await.unwrap();
        drop_side.flush().await.unwrap();

        let mut one = [0u8; 1];
        reset_side.read_exact(&mut one).await.unwrap();
        assert_eq!(&one, b"x");
        drop_side.read_exact(&mut one).await.unwrap();
        assert_eq!(&one, b"y");
        primed_tx.send(()).expect("server awaiting the priming ack");

        // The reset stream: the next read is an ERROR, and specifically
        // ConnectionReset — not EOF, not a generic failure.
        let err = tokio::time::timeout(d, reset_side.read(&mut one))
            .await
            .expect("reset read timed out")
            .expect_err("a reset stream must not read EOF");
        assert_eq!(
            err.kind(),
            std::io::ErrorKind::ConnectionReset,
            "reset must surface as ConnectionReset, got {err:?}"
        );

        // The dropped stream: the next read is a clean EOF. This is the
        // discriminating half — it is what makes "drop the stream" the WRONG
        // answer for a wire violation.
        let n = tokio::time::timeout(d, drop_side.read(&mut one))
            .await
            .expect("drop read timed out")
            .expect("a finished stream reads EOF, not an error");
        assert_eq!(n, 0, "a dropped send half FINISHES: the peer reads EOF");

        let _ = observed_tx.send(());
        drop(server.await.unwrap());
    }

    #[tokio::test]
    async fn empty_authorized_set_denies_all_dials() {
        // The fail-closed boot posture: an EMPTY AuthorizedSet is a legal —
        // and the intended initial — hook state (deny-all until the first
        // snapshot installs). Nothing is admitted, not even another
        // hook-carrying endpoint.
        let (sk_a, sk_b) = (random_secret(), random_secret());
        let empty = Arc::new(RwLock::new(AuthorizedSet::default()));
        let a =
            IrohTransport::bind_local(sk_a, vec![ALPN.to_vec()], AdmissionHook::new(empty.clone()))
                .await
                .unwrap();
        let b = IrohTransport::bind_local(sk_b, vec![ALPN.to_vec()], AdmissionHook::new(empty))
            .await
            .unwrap();
        let denied = try_roundtrip(&b, a.local_id(), &a.bound_sockets()).await;
        assert!(denied.is_err(), "deny-all boot posture admitted a peer");
    }

    /// What the endpoint's resolver would query, as its `Debug` prints it.
    fn resolver_shape(transport: &IrohTransport) -> String {
        let endpoint = transport.current();
        format!(
            "{:?}",
            endpoint
                .dns_resolver()
                .expect("a live endpoint has a resolver")
        )
    }

    /// owed/release-readiness/t13/66: the endpoint's resolver reads the
    /// system's nameservers and has NO fallback tier, on the first bind and
    /// on a rebind (one constructor serves both).
    ///
    /// Read through `Debug` because iroh exposes no nameserver getter. The two
    /// POSITIVE anchors are the pin; they also make an upstream change to the
    /// `Debug` shape fail here rather than pass unseen. Not observed: that the
    /// system read yields a nameserver on this host (the ignored test below).
    #[tokio::test]
    async fn the_endpoint_resolver_has_no_public_fallback() {
        let empty = Arc::new(RwLock::new(AuthorizedSet::default()));
        let t = IrohTransport::bind_local(
            random_secret(),
            vec![ALPN.to_vec()],
            AdmissionHook::new(empty),
        )
        .await
        .unwrap();
        let first = resolver_shape(&t);
        t.rebind(RelayMode::Disabled).await.unwrap();
        let rebound = resolver_shape(&t);

        for (which, shape) in [("bind", first), ("rebind", rebound)] {
            assert!(
                shape.contains("use_system_config: true"),
                "{which}: the resolver does not read the system configuration: {shape}"
            );
            assert!(
                shape.contains("fallback_nameservers: []"),
                "{which}: the resolver has a fallback tier: {shape}"
            );
            for public in ["1.1.1.1", "8.8.8.8", "9.9.9.9"] {
                assert!(
                    !shape.contains(public),
                    "{which}: the resolver names the public resolver {public}: {shape}"
                );
            }
        }
    }

    /// The positive half of t13/66: with the fallback off, a name resolves
    /// only if the system read yielded a nameserver that answers. Ignored
    /// because it queries the host's real nameservers; run by hand on each OS
    /// (`--run-ignored only`), cited in the T13p record.
    #[tokio::test]
    #[ignore = "queries the host's system nameservers for a public name"]
    async fn the_endpoint_resolver_resolves_through_the_system_nameservers() {
        let empty = Arc::new(RwLock::new(AuthorizedSet::default()));
        let t = IrohTransport::bind_local(
            random_secret(),
            vec![ALPN.to_vec()],
            AdmissionHook::new(empty),
        )
        .await
        .unwrap();
        let endpoint = t.current();
        let addrs: Vec<_> = endpoint
            .dns_resolver()
            .expect("a live endpoint has a resolver")
            .lookup_ipv4_ipv6("example.com", Duration::from_secs(10))
            .await
            .expect("the system nameservers resolve a public name")
            .collect();
        assert!(!addrs.is_empty(), "the lookup returned no address");
        println!("example.com resolved to {addrs:?}");
    }

    #[tokio::test]
    async fn relay_map_seam_inserts_and_removes_live() {
        // byzantion/5.3's mechanical seam: the endpoint's live relay map is
        // observable through the insert/remove returns (replaced/existed) —
        // iroh exposes no direct map getter. Loopback relay URLs only: the
        // relay transport's background connect attempts fail fast locally
        // and the test stays hermetic (no external contact).
        let a: RelayUrl = "https://127.0.0.1:1".parse().unwrap();
        let b: RelayUrl = "https://127.0.0.1:2".parse().unwrap();
        let map = iroh::RelayMap::try_from_iter(["https://127.0.0.1:1"]).unwrap();
        let empty = Arc::new(RwLock::new(AuthorizedSet::default()));
        let t = IrohTransport::bind(
            random_secret(),
            vec![ALPN.to_vec()],
            RelayMode::Custom(map),
            AdmissionHook::new(empty),
            true,
            None,
        )
        .await
        .unwrap();

        assert!(t.remove_relay(&a).await, "the bind-time relay exists");
        assert!(!t.remove_relay(&a).await, "a second removal finds nothing");
        assert!(
            !t.insert_relay(b.clone(), None).await,
            "a fresh insert replaces nothing"
        );
        assert!(
            t.insert_relay(b.clone(), None).await,
            "a re-insert replaces the existing config"
        );
        // byzantion/10.5a: the same seam carries an optional bearer token —
        // the Remove+Insert ratchet cycle's insert half.
        assert!(
            t.insert_relay(b.clone(), Some("voucher")).await,
            "a credentialed re-insert replaces the bare config"
        );
        assert!(t.remove_relay(&b).await);
    }

    /// byzantion/10.5a: `rebind` swaps the inner endpoint beneath the shared
    /// handle — identity is preserved, a PENDING `accept` follows the
    /// successor endpoint by generation, and a post-rebind dial to the fresh
    /// sockets lands through the SAME accept call chain. This is the
    /// mechanism the supervisor's voucher-refresh rebind rides; without the
    /// generation-follow, every accept loop in the codebase would read a
    /// rebind as transport shutdown.
    #[tokio::test]
    async fn rebind_preserves_identity_and_accept_follows_the_successor() {
        let (sk_a, sk_b) = (random_secret(), random_secret());
        let (id_a, id_b) = (*sk_a.public().as_bytes(), *sk_b.public().as_bytes());
        let root = MeshRoot::generate();
        let certs = vec![
            root.mint(member_payload(id_a, "00000000-0000-4000-8000-0000000000da"))
                .unwrap(),
            root.mint(member_payload(id_b, "00000000-0000-4000-8000-0000000000db"))
                .unwrap(),
        ];
        let snapshot = root.sign_snapshot(1, &certs, &[]).expect("sign snapshot");
        let set = AuthorizedSet::from_snapshot(
            &snapshot,
            &root.root_public_sec1(),
            NOW,
            VerifierPolicy::AllowDevSoftware,
        )
        .unwrap();
        let authorized = Arc::new(RwLock::new(set));

        let a = Arc::new(
            IrohTransport::bind_local(
                sk_a,
                vec![ALPN.to_vec()],
                AdmissionHook::new(authorized.clone()),
            )
            .await
            .unwrap(),
        );
        let b =
            IrohTransport::bind_local(sk_b, vec![ALPN.to_vec()], AdmissionHook::new(authorized))
                .await
                .unwrap();

        // One long-lived accept task echoing every admitted connection — the
        // supervisor's accept-loop shape. It must survive the rebind: exactly
        // two echoes, no `Closed` in between.
        let (served_tx, mut served_rx) = tokio::sync::mpsc::unbounded_channel();
        let server = a.clone();
        let accept_task = tokio::spawn(async move {
            while let Ok(conn) = server.accept().await {
                let peer = conn.peer_id();
                let stream = conn.accept_stream().await.unwrap();
                let mut framed = IpcConnection::from_iroh_stream(stream, peer);
                let msg: PingResponse = framed.recv().await.unwrap().unwrap();
                framed.send(&msg).await.unwrap();
                let _ = framed.recv::<PingResponse>().await; // client close
                let _ = served_tx.send(peer);
            }
        });

        let d = Duration::from_secs(10);
        let pre_hints = a.bound_sockets();
        try_roundtrip(&b, id_a, &pre_hints).await.unwrap();
        assert_eq!(
            tokio::time::timeout(d, served_rx.recv()).await.unwrap(),
            Some(id_b)
        );

        // The rebind: same identity, fresh endpoint (and, on loopback,
        // fresh ephemeral ports).
        a.rebind(RelayMode::Disabled).await.unwrap();
        assert_eq!(a.local_id(), id_a, "identity is permanent across rebinds");

        // The dial targets the NEW sockets — a peer re-learning the seat's
        // address, as the directory publish cycle does in production.
        let post_hints = a.bound_sockets();
        assert!(!post_hints.is_empty());
        try_roundtrip(&b, id_a, &post_hints).await.unwrap();
        assert_eq!(
            tokio::time::timeout(d, served_rx.recv()).await.unwrap(),
            Some(id_b),
            "the SAME accept task serves across the rebind"
        );

        // And the rebound side's OWN outbound dial rides the new endpoint —
        // the supervisor's redial machinery depends on exactly this.
        let (b_served_tx, mut b_served_rx) = tokio::sync::mpsc::unbounded_channel();
        let b = Arc::new(b);
        {
            let b = b.clone();
            tokio::spawn(async move {
                if let Ok(conn) = b.accept().await {
                    let peer = conn.peer_id();
                    let stream = conn.accept_stream().await.unwrap();
                    let mut framed = IpcConnection::from_iroh_stream(stream, peer);
                    let msg: PingResponse = framed.recv().await.unwrap().unwrap();
                    framed.send(&msg).await.unwrap();
                    let _ = framed.recv::<PingResponse>().await;
                    let _ = b_served_tx.send(peer);
                }
            });
        }
        try_roundtrip(&a, id_b, &b.bound_sockets()).await.unwrap();
        assert_eq!(
            tokio::time::timeout(d, b_served_rx.recv()).await.unwrap(),
            Some(id_a)
        );

        assert!(
            !accept_task.is_finished(),
            "a rebind must never read as transport shutdown to an accept loop"
        );
        accept_task.abort();
    }

    /// LIVE-gated (real mDNS multicast on the local segment — deliberately
    /// never a default-gate dependency, and never a silent pass: the skip
    /// prints loudly). Run:
    ///
    /// ```text
    /// PROXENOS_MESH_LAN_DISCOVERY_LIVE=1 cargo nextest run -p proxenos-ipc \
    ///     --features mesh lan_discovery
    /// ```
    ///
    /// Proves the byzantion/2.1 rider end-to-end: a peer resolves with NO
    /// hints and NO relay (mDNS address lookup under a TEST service name —
    /// the production `proxenosv1` namespace is never polluted from test
    /// runs), and admission still gates a discovered stranger (discovery
    /// adds addressing, never authority).
    #[tokio::test]
    async fn lan_discovery_live_resolves_without_hints_and_admission_gates() {
        if std::env::var_os("PROXENOS_MESH_LAN_DISCOVERY_LIVE").is_none() {
            eprintln!(
                "SKIPPED lan_discovery_live_resolves_without_hints_and_admission_gates: \
                 set PROXENOS_MESH_LAN_DISCOVERY_LIVE=1 (broadcasts mDNS on the local segment)"
            );
            return;
        }
        const TEST_SERVICE: &str = "proxenosv1-test";
        let (sk_a, sk_b, sk_c) = (random_secret(), random_secret(), random_secret());
        // The stranger's id deliberately never enters a cert.
        let (id_a, id_b) = (*sk_a.public().as_bytes(), *sk_b.public().as_bytes());
        let root = MeshRoot::generate();
        let certs = vec![
            root.mint(member_payload(id_a, "00000000-0000-4000-8000-0000000000da"))
                .unwrap(),
            root.mint(member_payload(id_b, "00000000-0000-4000-8000-0000000000db"))
                .unwrap(),
        ];
        let snapshot = root.sign_snapshot(1, &certs, &[]).expect("sign snapshot");
        let set = AuthorizedSet::from_snapshot(
            &snapshot,
            &root.root_public_sec1(),
            NOW,
            VerifierPolicy::AllowDevSoftware,
        )
        .unwrap();
        let authorized = Arc::new(RwLock::new(set));
        // Real-interface binds (mDNS advertises the bound addrs); the
        // stranger ALSO discovers via mDNS — reaching the handshake is the
        // point: the refusal must be admission, not addressing.
        let a = IrohTransport::bind(
            sk_a,
            vec![ALPN.to_vec()],
            RelayMode::Disabled,
            AdmissionHook::new(authorized.clone()),
            false,
            Some(TEST_SERVICE),
        )
        .await
        .unwrap();
        let b = IrohTransport::bind(
            sk_b,
            vec![ALPN.to_vec()],
            RelayMode::Disabled,
            AdmissionHook::new(authorized.clone()),
            false,
            Some(TEST_SERVICE),
        )
        .await
        .unwrap();
        let c = IrohTransport::bind(
            sk_c,
            vec![ALPN.to_vec()],
            RelayMode::Disabled,
            AdmissionHook::new(authorized),
            false,
            Some(TEST_SERVICE),
        )
        .await
        .unwrap();

        // The server side accepts (admission-gated) and holds.
        tokio::spawn(async move {
            while let Ok(conn) = a.accept().await {
                tokio::spawn(async move {
                    let _ = conn.closed().await;
                });
            }
        });

        // Member: NO hints, NO relay — the address came from mDNS alone.
        let conn = tokio::time::timeout(Duration::from_secs(30), b.dial(id_a, &[], ALPN))
            .await
            .expect("mDNS resolve+dial timed out")
            .expect("member dial via mDNS");
        assert_eq!(conn.peer_id(), id_a);
        conn.close(0, b"done");

        // Stranger (valid endpoint, same service name, NOT in the set):
        // discovery finds the address; admission refuses the connection.
        match tokio::time::timeout(Duration::from_secs(30), c.dial(id_a, &[], ALPN)).await {
            Err(_) => panic!("stranger dial should resolve via mDNS and be REFUSED, not hang"),
            Ok(Err(_)) => {} // surfaced as a dial error
            Ok(Ok(conn)) => {
                let cause = tokio::time::timeout(Duration::from_secs(10), conn.closed())
                    .await
                    .expect("refused stranger conn must die");
                assert!(
                    matches!(cause, CloseCause::Peer { code: 1, .. }),
                    "the refusal is admission: {cause:?}"
                );
            }
        }
    }

    // ---- coordinator-roles part 1: the keyless rule at the hook ----

    /// The six production ALPNs (`proxenos-mesh`'s registry), spelled here
    /// because this crate sits below it.
    const SEAT_ALPNS: [&[u8]; 6] = [
        b"proxenos/presence/1",
        COORD_ALPN,
        b"proxenos/a2a/1",
        b"proxenos/inference/1",
        b"proxenos/ssh/1",
        b"proxenos/agent/1",
    ];

    fn seat_alpns() -> Vec<Vec<u8>> {
        SEAT_ALPNS.iter().map(|a| a.to_vec()).collect()
    }

    /// One signed set over `members`, each `(endpoint id, keyed)`; a keyless
    /// member's cert carries an empty capability slot.
    fn rule_set(members: &[([u8; 32], bool)]) -> Arc<RwLock<AuthorizedSet>> {
        let root = MeshRoot::generate();
        let certs: Vec<_> = members
            .iter()
            .enumerate()
            .map(|(i, (id, keyed))| {
                let device = format!("00000000-0000-4000-8000-{:012x}", 0xc0 + i);
                let mut payload = member_payload(*id, &device);
                if !keyed {
                    payload.capability_pubkey = vec![];
                }
                root.mint(payload).unwrap()
            })
            .collect();
        let snapshot = root.sign_snapshot(1, &certs, &[]).expect("sign snapshot");
        let set = AuthorizedSet::from_snapshot(
            &snapshot,
            &root.root_public_sec1(),
            NOW,
            VerifierPolicy::AllowDevSoftware,
        )
        .unwrap();
        assert_eq!(set.len(), members.len());
        Arc::new(RwLock::new(set))
    }

    fn id_of(secret: &SecretKey) -> MeshId {
        *secret.public().as_bytes()
    }

    /// A raw iroh endpoint on every seat ALPN: an endpoint that runs no rule
    /// of its own (an older build), so its attempts reach the seat's hook.
    async fn raw_endpoint(secret: SecretKey) -> Endpoint {
        Endpoint::builder(iroh::endpoint::presets::Minimal)
            .secret_key(secret)
            .alpns(seat_alpns())
            .relay_mode(RelayMode::Disabled)
            .bind_addr((Ipv4Addr::LOCALHOST, 0))
            .unwrap()
            .bind()
            .await
            .unwrap()
    }

    /// A raw target on every seat ALPN that counts each incoming attempt
    /// when `accept()` yields it, before its handshake, while driven
    /// concurrently; a completed connection echoes one byte. Raw, so the
    /// target's own admission cannot hide an attempt.
    async fn counting_target(secret: SecretKey) -> (Vec<SocketAddr>, Arc<AtomicUsize>) {
        let endpoint = raw_endpoint(secret).await;
        let hints: Vec<SocketAddr> = endpoint.bound_sockets().into_iter().collect();
        let attempts = Arc::new(AtomicUsize::new(0));
        let counter = attempts.clone();
        tokio::spawn(async move {
            while let Some(incoming) = endpoint.accept().await {
                counter.fetch_add(1, Ordering::SeqCst);
                tokio::spawn(async move {
                    let Ok(conn) = incoming.await else { return };
                    if let Ok((mut send, mut recv)) = conn.accept_bi().await {
                        let mut byte = [0u8; 1];
                        if recv.read_exact(&mut byte).await.is_ok() {
                            let _ = send.write_all(&byte).await;
                            let _ = send.finish();
                        }
                    }
                    let _ = conn.closed().await;
                });
            }
        });
        (hints, attempts)
    }

    /// One byte out and back on a fresh stream.
    async fn one_byte_roundtrip(conn: &dyn MeshConn) -> Result<(), String> {
        use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
        let d = Duration::from_secs(10);
        let mut stream = tokio::time::timeout(d, conn.open_stream())
            .await
            .map_err(|_| "open_stream timed out".to_string())?
            .map_err(|e| e.to_string())?;
        stream.write_all(b"k").await.map_err(|e| e.to_string())?;
        stream.flush().await.map_err(|e| e.to_string())?;
        let mut byte = [0u8; 1];
        tokio::time::timeout(d, stream.read_exact(&mut byte))
            .await
            .map_err(|_| "read timed out".to_string())?
            .map_err(|e| e.to_string())?;
        if byte == *b"k" {
            Ok(())
        } else {
            Err(format!("echo mismatch: {byte:?}"))
        }
    }

    /// An accept loop that reports each yielded connection's peer and ALPN,
    /// and echoes one byte on its first stream.
    fn yield_recorder(
        seat: Arc<IrohTransport>,
    ) -> (
        tokio::sync::mpsc::UnboundedReceiver<(MeshId, Vec<u8>)>,
        tokio::task::JoinHandle<()>,
    ) {
        let (tx, rx) = tokio::sync::mpsc::unbounded_channel();
        let task = tokio::spawn(async move {
            while let Ok(conn) = seat.accept().await {
                let _ = tx.send((conn.peer_id(), conn.alpn()));
                tokio::spawn(async move {
                    use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
                    if let Ok(mut stream) = conn.accept_stream().await {
                        let mut byte = [0u8; 1];
                        if stream.read_exact(&mut byte).await.is_ok() {
                            let _ = stream.write_all(&byte).await;
                            let _ = stream.flush().await;
                        }
                    }
                    let _ = conn.closed().await;
                });
            }
        });
        (rx, task)
    }

    /// A raw keyless dialer's attempt on `alpn`: the seat refuses it after
    /// the handshake with code 1 and the keyless reason. A remote refusal may
    /// also surface as the dial's own error.
    async fn assert_refused_as_keyless(
        raw: &Endpoint,
        seat: MeshId,
        hints: &[SocketAddr],
        alpn: &[u8],
    ) {
        let d = Duration::from_secs(10);
        let mut addr = EndpointAddr::new(iroh::PublicKey::from_bytes(&seat).unwrap());
        for hint in hints {
            addr = addr.with_ip_addr(*hint);
        }
        let label = String::from_utf8_lossy(alpn).into_owned();
        match tokio::time::timeout(d, raw.connect(addr, alpn)).await {
            Err(_) => panic!("{label}: the attempt hung instead of being refused"),
            // A refusal that surfaces as the dial's own error must still be
            // this one: a refusal for another reason does not pass.
            Ok(Err(e)) => {
                let text = format!("{e:?}");
                let reason = std::str::from_utf8(KEYLESS_PEER_REASON).unwrap();
                assert!(text.contains(reason), "{label}: refused otherwise: {text}");
            }
            Ok(Ok(conn)) => match tokio::time::timeout(d, conn.closed()).await {
                Err(_) => panic!("{label}: the seat admitted a keyless member"),
                Ok(ConnectionError::ApplicationClosed(close)) => {
                    assert_eq!(close.error_code.into_inner(), 1, "{label}: close code");
                    assert_eq!(
                        &close.reason[..],
                        KEYLESS_PEER_REASON,
                        "{label}: close reason"
                    );
                }
                Ok(other) => panic!("{label}: closed otherwise: {other:?}"),
            },
        }
    }

    /// D1's two code-1 reason strings, pinned literally: they are the bytes
    /// a peer's log shows (informational, never trust-bearing).
    #[test]
    fn the_keyless_peer_close_reason_is_pinned() {
        assert_eq!(
            KEYLESS_PEER_REASON,
            b"unauthorized: endpoint has no capability key"
        );
    }

    #[test]
    fn the_keyless_local_close_reason_is_pinned() {
        assert_eq!(
            KEYLESS_LOCAL_REASON,
            b"unauthorized: dialing endpoint has no capability key"
        );
    }

    /// A view whose local slot empties between the two checks: before
    /// connect it allows, after the handshake it answers LocalKeyless. It
    /// stands in for an install that empties the local slot mid-handshake.
    #[derive(Debug, Default)]
    struct LocalSlotEmptiesMidHandshake {
        asked: AtomicUsize,
    }

    impl MembershipView for LocalSlotEmptiesMidHandshake {
        fn admits(&self, _: &MeshId) -> bool {
            true
        }

        fn keyless_answer(&self, _: &MeshId, _: &[u8], _: ConnSide, _: &MeshId) -> KeylessAnswer {
            if self.asked.fetch_add(1, Ordering::SeqCst) == 0 {
                KeylessAnswer::Allowed
            } else {
                KeylessAnswer::LocalKeyless
            }
        }
    }

    /// The hook's own refusal when this endpoint is keyless after the
    /// handshake sends code 1 with the local reason, which is true for the
    /// keyed target that receives it.
    #[tokio::test]
    async fn a_keyless_seats_refusal_after_the_handshake_sends_the_local_reason() {
        let d = Duration::from_secs(10);
        let view = Arc::new(LocalSlotEmptiesMidHandshake::default());
        let seat = IrohTransport::bind_local(
            random_secret(),
            seat_alpns(),
            AdmissionHook::with_view(view.clone()),
        )
        .await
        .unwrap();
        let sk_t = random_secret();
        let id_t = id_of(&sk_t);
        let target = raw_endpoint(sk_t).await;
        let t_hints: Vec<SocketAddr> = target.bound_sockets().into_iter().collect();
        let observed = tokio::spawn(async move {
            let incoming = target.accept().await.expect("the dial reaches the target");
            let conn = incoming.await.expect("the target completes its handshake");
            tokio::time::timeout(Duration::from_secs(10), conn.closed()).await
        });

        let _ = tokio::time::timeout(d, seat.dial(id_t, &t_hints, b"proxenos/presence/1")).await;
        match observed.await.unwrap() {
            Ok(ConnectionError::ApplicationClosed(close)) => {
                assert_eq!(close.error_code.into_inner(), 1);
                assert_eq!(&close.reason[..], KEYLESS_LOCAL_REASON);
            }
            other => panic!("the target saw no local-keyless refusal: {other:?}"),
        }
        assert!(
            view.asked.load(Ordering::SeqCst) >= 2,
            "both checks were asked"
        );
    }

    /// The rule itself, row by row: who is keyless, which side, which
    /// protocol. `A` names no member.
    #[test]
    fn the_keyless_rule_table() {
        let (s, l, p, k, a) = ([1u8; 32], [2u8; 32], [3u8; 32], [4u8; 32], [5u8; 32]);
        let set = rule_set(&[(s, true), (l, false), (p, true), (k, false)]);
        let set = set.read().unwrap();
        let a2a: &[u8] = b"proxenos/a2a/1";
        use ConnSide::{Incoming, Outgoing};
        use KeylessAnswer::{Allowed, LocalKeyless, PeerKeyless};
        type Row<'a> = (&'a str, ConnSide, &'a [u8], MeshId, MeshId, KeylessAnswer);
        let rows: &[Row] = &[
            (
                "a keyless member's incoming coordination",
                Incoming,
                COORD_ALPN,
                k,
                s,
                PeerKeyless,
            ),
            (
                "a keyless member's incoming a2a",
                Incoming,
                a2a,
                k,
                s,
                PeerKeyless,
            ),
            (
                "a keyed member's incoming coordination",
                Incoming,
                COORD_ALPN,
                p,
                s,
                Allowed,
            ),
            (
                "a keyed member's incoming a2a to a keyless seat",
                Incoming,
                a2a,
                p,
                l,
                Allowed,
            ),
            (
                "an absent peer is membership's question",
                Incoming,
                a2a,
                a,
                s,
                Allowed,
            ),
            (
                "coordination dial to a keyless member",
                Outgoing,
                COORD_ALPN,
                k,
                s,
                Allowed,
            ),
            (
                "a keyless seat's coordination dial",
                Outgoing,
                COORD_ALPN,
                p,
                l,
                Allowed,
            ),
            (
                "both keyless, coordination",
                Outgoing,
                COORD_ALPN,
                k,
                l,
                Allowed,
            ),
            (
                "a2a dial to a keyless member",
                Outgoing,
                a2a,
                k,
                s,
                PeerKeyless,
            ),
            (
                "a keyless seat's a2a dial",
                Outgoing,
                a2a,
                p,
                l,
                LocalKeyless,
            ),
            ("both keyless, a2a", Outgoing, a2a, k, l, LocalKeyless),
            ("both keyed, a2a", Outgoing, a2a, p, s, Allowed),
            (
                "a local id absent from the set is not keyless",
                Outgoing,
                a2a,
                p,
                a,
                Allowed,
            ),
        ];
        for (what, side, alpn, peer, local, want) in rows {
            assert_eq!(
                keyless_rule(&set, peer, alpn, *side, local),
                *want,
                "{what}"
            );
        }

        // Every cell, against the approved clauses: (a) a keyless member's
        // incoming connection is refused on every protocol; (b) a coordination
        // dial is never refused; (c) every refusal names an end that is a
        // keyless member; (d) an incoming answer never depends on the local
        // slot.
        let unknown: &[u8] = b"proxenos/unregistered/9";
        let ends = [s, l, p, k, a];
        for alpn in SEAT_ALPNS.iter().copied().chain([unknown]) {
            for peer in &ends {
                for local in &ends {
                    for side in [Incoming, Outgoing] {
                        let got = keyless_rule(&set, peer, alpn, side, local);
                        let cell = format!(
                            "{side:?} {} peer {peer:?} local {local:?}",
                            String::from_utf8_lossy(alpn)
                        );
                        if side == Incoming && set.is_keyless(peer) {
                            assert_eq!(got, PeerKeyless, "(a) {cell}");
                        }
                        if side == Outgoing && alpn == COORD_ALPN {
                            assert_eq!(got, Allowed, "(b) {cell}");
                        }
                        match got {
                            PeerKeyless => assert!(set.is_keyless(peer), "(c) {cell}"),
                            LocalKeyless => assert!(set.is_keyless(local), "(c) {cell}"),
                            _ => {}
                        }
                        if side == Incoming {
                            assert_eq!(got, keyless_rule(&set, peer, alpn, side, &s), "(d) {cell}");
                        }
                    }
                }
            }
        }
    }

    /// coordinator-roles part 1, pin 1 (the transport half): the seat's
    /// transport never yields a keyless member's connection, on any of the
    /// six production protocols, coordination included, and the refusal
    /// says why (D1). A keyed member's coordination connection is yielded
    /// and carries a request: the positive control.
    #[tokio::test]
    async fn a_keyless_members_connection_is_never_yielded_on_any_protocol() {
        let (sk_s, sk_k, sk_m) = (random_secret(), random_secret(), random_secret());
        let (id_s, id_k, id_m) = (id_of(&sk_s), id_of(&sk_k), id_of(&sk_m));
        let set = rule_set(&[(id_s, true), (id_k, false), (id_m, true)]);
        let seat = Arc::new(
            IrohTransport::bind_local(sk_s, seat_alpns(), AdmissionHook::new(set.clone()))
                .await
                .unwrap(),
        );
        let hints = seat.bound_sockets();
        let (mut yielded, accept_task) = yield_recorder(seat.clone());

        let keyless = raw_endpoint(sk_k).await;
        for alpn in SEAT_ALPNS {
            assert_refused_as_keyless(&keyless, id_s, &hints, alpn).await;
        }

        let member =
            IrohTransport::bind_local(sk_m, vec![COORD_ALPN.to_vec()], AdmissionHook::new(set))
                .await
                .unwrap();
        let conn = tokio::time::timeout(
            Duration::from_secs(10),
            member.dial(id_s, &hints, COORD_ALPN),
        )
        .await
        .unwrap()
        .expect("a keyed member's coordination dial");
        one_byte_roundtrip(&*conn).await.unwrap();

        let first = tokio::time::timeout(Duration::from_secs(10), yielded.recv())
            .await
            .unwrap()
            .unwrap();
        assert_eq!(
            first,
            (id_m, COORD_ALPN.to_vec()),
            "the first yield is the keyed member's"
        );
        assert!(yielded.try_recv().is_err(), "nothing else was yielded");
        accept_task.abort();
    }

    /// coordinator-roles part 1, pin 2: both dial calls refuse a keyless
    /// target on every protocol but coordination before an attempt reaches
    /// it. The target counts each attempt as its `accept()` yields it; the
    /// coordination dials, which reach it and are answered, prove the
    /// counter and the target live.
    #[tokio::test]
    async fn both_dial_calls_reach_a_keyless_target_for_coordination_only() {
        let (sk_s, sk_t) = (random_secret(), random_secret());
        let (id_s, id_t) = (id_of(&sk_s), id_of(&sk_t));
        let set = rule_set(&[(id_s, true), (id_t, false)]);
        let seat = IrohTransport::bind_local(sk_s, seat_alpns(), AdmissionHook::new(set))
            .await
            .unwrap();
        let (t_hints, attempts) = counting_target(sk_t).await;
        let relay = "https://127.0.0.1:1";
        let d = Duration::from_secs(10);

        for alpn in SEAT_ALPNS.iter().filter(|a| **a != COORD_ALPN) {
            let label = String::from_utf8_lossy(alpn).into_owned();
            let dial = tokio::time::timeout(d, seat.dial(id_t, &t_hints, alpn)).await;
            assert!(matches!(dial, Ok(Err(_))), "{label}: dial");
            let dial =
                tokio::time::timeout(d, seat.dial_with_relay(id_t, relay, &t_hints, alpn)).await;
            assert!(matches!(dial, Ok(Err(_))), "{label}: dial_with_relay");
        }

        let conn = tokio::time::timeout(d, seat.dial(id_t, &t_hints, COORD_ALPN))
            .await
            .unwrap()
            .expect("coordination dial");
        one_byte_roundtrip(&*conn).await.unwrap();
        let conn = tokio::time::timeout(d, seat.dial_with_relay(id_t, relay, &t_hints, COORD_ALPN))
            .await
            .unwrap()
            .expect("coordination dial_with_relay");
        one_byte_roundtrip(&*conn).await.unwrap();
        assert_eq!(
            attempts.load(Ordering::SeqCst),
            2,
            "only the two coordination dials reached the target"
        );
    }

    /// coordinator-roles part 1, pin 8: after a rebind the successor endpoint
    /// carries the same rule: a keyless member's incoming attempt is refused
    /// and not yielded, a dial to a keyless target never reaches it, and a
    /// keyless seat's own dial reaches a keyed target for coordination only.
    #[tokio::test]
    async fn the_keyless_rule_survives_a_rebind() {
        let (sk_s, sk_l, sk_k, sk_t, sk_u, sk_m) = (
            random_secret(),
            random_secret(),
            random_secret(),
            random_secret(),
            random_secret(),
            random_secret(),
        );
        let (id_s, id_l, id_k, id_t, id_u, id_m) = (
            id_of(&sk_s),
            id_of(&sk_l),
            id_of(&sk_k),
            id_of(&sk_t),
            id_of(&sk_u),
            id_of(&sk_m),
        );
        let set = rule_set(&[
            (id_s, true),
            (id_l, false),
            (id_k, false),
            (id_t, false),
            (id_u, true),
            (id_m, true),
        ]);
        let seat = Arc::new(
            IrohTransport::bind_local(sk_s, seat_alpns(), AdmissionHook::new(set.clone()))
                .await
                .unwrap(),
        );
        let keyless_seat =
            IrohTransport::bind_local(sk_l, seat_alpns(), AdmissionHook::new(set.clone()))
                .await
                .unwrap();
        seat.rebind(RelayMode::Disabled).await.unwrap();
        keyless_seat.rebind(RelayMode::Disabled).await.unwrap();
        let d = Duration::from_secs(10);
        let presence: &[u8] = b"proxenos/presence/1";

        // Incoming, on the successor endpoint.
        let hints = seat.bound_sockets();
        let (mut yielded, accept_task) = yield_recorder(seat.clone());
        let keyless = raw_endpoint(sk_k).await;
        assert_refused_as_keyless(&keyless, id_s, &hints, presence).await;
        assert_refused_as_keyless(&keyless, id_s, &hints, COORD_ALPN).await;
        let member =
            IrohTransport::bind_local(sk_m, vec![COORD_ALPN.to_vec()], AdmissionHook::new(set))
                .await
                .unwrap();
        let conn = tokio::time::timeout(d, member.dial(id_s, &hints, COORD_ALPN))
            .await
            .unwrap()
            .expect("a keyed member's coordination dial");
        one_byte_roundtrip(&*conn).await.unwrap();
        let first = tokio::time::timeout(d, yielded.recv())
            .await
            .unwrap()
            .unwrap();
        assert_eq!(
            first,
            (id_m, COORD_ALPN.to_vec()),
            "only the keyed member is yielded"
        );
        assert!(yielded.try_recv().is_err());
        accept_task.abort();

        // Outgoing to a keyless target, from the successor endpoint, by both
        // dial calls.
        let relay = "https://127.0.0.1:1";
        let (t_hints, t_attempts) = counting_target(sk_t).await;
        let dial = tokio::time::timeout(d, seat.dial(id_t, &t_hints, presence)).await;
        assert!(matches!(dial, Ok(Err(_))), "dial to a keyless target");
        let dial =
            tokio::time::timeout(d, seat.dial_with_relay(id_t, relay, &t_hints, presence)).await;
        assert!(
            matches!(dial, Ok(Err(_))),
            "dial_with_relay to a keyless target"
        );
        let conn = tokio::time::timeout(d, seat.dial(id_t, &t_hints, COORD_ALPN))
            .await
            .unwrap()
            .expect("coordination dial to a keyless target");
        one_byte_roundtrip(&*conn).await.unwrap();
        assert_eq!(
            t_attempts.load(Ordering::SeqCst),
            1,
            "only coordination reached it"
        );

        // The keyless seat's own dials, from its successor endpoint.
        let (u_hints, u_attempts) = counting_target(sk_u).await;
        let dial = tokio::time::timeout(d, keyless_seat.dial(id_u, &u_hints, presence)).await;
        assert!(matches!(dial, Ok(Err(_))), "a keyless seat's presence dial");
        let dial = tokio::time::timeout(
            d,
            keyless_seat.dial_with_relay(id_u, relay, &u_hints, presence),
        )
        .await;
        assert!(
            matches!(dial, Ok(Err(_))),
            "a keyless seat's presence dial_with_relay"
        );
        let conn = tokio::time::timeout(d, keyless_seat.dial(id_u, &u_hints, COORD_ALPN))
            .await
            .unwrap()
            .expect("a keyless seat's coordination dial");
        one_byte_roundtrip(&*conn).await.unwrap();
        assert_eq!(
            u_attempts.load(Ordering::SeqCst),
            1,
            "only coordination reached it"
        );
    }
}
