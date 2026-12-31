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
//!   byte is read (`app_bytes_from_unauthorized == 0`, recorded). Before
//!   that, the accept loop leaves unanswered a dial that a relay attributes
//!   to a non-member, by the hook's own decision (`early_admission`).
//! - **Presence is proxd's, not iroh's (H8).** iroh signals connection state
//!   but performs no liveness detection or offline buffering; keepalive and
//!   presence live above this seam.

use std::collections::{HashMap, VecDeque};
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::pin::Pin;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, PoisonError, RwLock};
use std::task::{Context, Poll};
use std::time::{Duration, Instant};

use async_trait::async_trait;
use futures_util::StreamExt;
use futures_util::stream::{BoxStream, FuturesUnordered};
use iroh::address_lookup::{
    AddrFilter, AddressLookup, AddressLookupBuilderError, EndpointData, EndpointInfo,
    Error as LookupError, Item as LookupItem,
};
use iroh::endpoint::{
    AfterHandshakeOutcome, BeforeConnectOutcome, ConnectError, ConnectingError, Connection,
    ConnectionError, EndpointHooks, Incoming, IncomingAddr, RelayMode,
};
use iroh::{Endpoint, EndpointAddr, EndpointId, RelayUrl, SecretKey, TransportAddr};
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
    /// The peer does not offer the protocol the dial asked for. NOT proven to
    /// come from the peer: the answer is sent before the peer has shown its
    /// certificate, so whoever is on the path, a relay among them, can forge it.
    /// A hint for a person, never a reason to use another protocol or an older
    /// form.
    #[error("mesh dial: the peer does not offer this protocol")]
    ProtocolRefused,
    /// Opening or accepting a stream on an established connection failed.
    #[error("mesh stream: {0}")]
    Stream(String),
    /// The local endpoint has closed; no further connections will be accepted.
    #[error("mesh endpoint closed")]
    Closed,
}

/// TLS alert 120, `no_application_protocol`, as QUIC carries it: 0x100 plus the
/// alert (RFC 9001 §4.8).
const NO_APPLICATION_PROTOCOL: u64 = 0x178;

/// iroh's connect error as ours. The refused protocol is told by its code and
/// only in the transport's own close: an application close carries a number that
/// the peer chooses freely.
fn dial_error(error: &ConnectError) -> MeshError {
    let lost = match error {
        ConnectError::Connecting {
            source: ConnectingError::ConnectionError { source, .. },
            ..
        }
        | ConnectError::Connection { source, .. } => Some(source),
        _ => None,
    };
    match lost {
        Some(ConnectionError::ConnectionClosed(close))
            if u64::from(close.error_code) == NO_APPLICATION_PROTOCOL =>
        {
            MeshError::ProtocolRefused
        }
        _ => MeshError::Dial(error.to_string()),
    }
}

/// The stream error code [`MeshStream::reset`] aborts with. QUIC stream
/// error codes are a SEPARATE space from the connection close codes in
/// `proxenos-mesh`'s table, and like them this value is never trust-bearing.
/// It does tell an ssh target that its dialer has cut the stream, and not only
/// dropped it (code 0), so it cannot change. The number echoes
/// `CLOSE_PROTOCOL_ERROR` because a reset is what a wire violation earns.
pub const STREAM_RESET_PROTOCOL_ERROR: u32 = 4;

/// A mesh bidirectional stream. The read/write bound is identical to the
/// crate's `AsyncReadWriteUnpin`, so any `MeshStream` boxes straight into
/// [`Connection::from_iroh_stream`](crate::Connection::from_iroh_stream) —
/// the H5 seam.
///
/// **Why this is not a blanket impl over every duplex** (gortyn/4.1): the
/// `proxenos/ssh-agent/1` tenant's terminal table distinguishes a clean FIN from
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

    /// Resolves once the peer has told us to stop sending: nobody there reads this
    /// stream any more. The code is [`STREAM_RESET_PROTOCOL_ERROR`] from a
    /// [`Self::reset`], and 0 from a peer that dropped its end. It does not resolve
    /// because our own direction ended, and never on a transport without such a
    /// signal. Owned, so that it is taken before the stream is split.
    fn stopped_by_peer(&self) -> Pin<Box<dyn Future<Output = u64> + Send>> {
        Box::pin(std::future::pending())
    }
}

impl MeshStream for Box<dyn MeshStream> {
    fn reset(&mut self) {
        (**self).reset();
    }

    fn stopped_by_peer(&self) -> Pin<Box<dyn Future<Output = u64> + Send>> {
        (**self).stopped_by_peer()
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

    fn stopped_by_peer(&self) -> Pin<Box<dyn Future<Output = u64> + Send>> {
        let stopped = self.inner.writer().stopped();
        Box::pin(async move {
            // `None` is our own end, finished and acknowledged; an error is the
            // connection's end, which the stream's reads and writes report.
            let Ok(Some(code)) = stopped.await else {
                return std::future::pending().await;
            };
            code.into_inner()
        })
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
    /// the transport's concern). ALPN selects the protocol. The connection
    /// comes back as a [`Candidate`], like an accepted one: it carries no
    /// stream until the [`Registrar`] of this endpoint's bind promotes it.
    async fn dial(
        &self,
        peer: MeshId,
        hints: &[SocketAddr],
        alpn: &[u8],
    ) -> Result<Candidate, MeshError>;

    /// Accept the next **admitted** inbound connection, as a [`Candidate`]:
    /// it carries no stream until the [`Registrar`] of this endpoint's bind
    /// promotes it. A peer refused by the admission gate never yields one
    /// here (the H1 property) — its failed handshake is logged and skipped,
    /// not surfaced as an error.
    /// Returns [`MeshError::Closed`] once the endpoint shuts down.
    async fn accept(&self) -> Result<Candidate, MeshError>;
}

/// Which bind a [`Candidate`] and a [`Registrar`] come from: one allocation
/// per bind, compared by address. It belongs to the transport and not to its
/// inner endpoint, so a rebind keeps it.
type BindMark = Arc<()>;

/// A connection, accepted or dialed, that nothing may use yet
/// (coordinator-roles part 1, H1 and J1). The handshake admitted its peer by
/// the set of that moment; an install can change the set before the connection
/// is registered. So it can be identified, observed and closed, and it has no
/// stream: only [`Registrar::promote`] gives the usable connection, and
/// registration calls that after its check of the current set. A caller that
/// forgets the step holds something it can neither serve nor send on.
///
/// Dropped before a promotion, it closes its connection.
///
/// It has no stream methods:
///
/// ```compile_fail,E0599
/// # async fn serve(candidate: proxenos_ipc::Candidate) {
/// let _ = candidate.accept_stream().await;
/// # }
/// ```
///
/// ```compile_fail,E0599
/// # async fn serve(candidate: proxenos_ipc::Candidate) {
/// let _ = candidate.open_stream().await;
/// # }
/// ```
///
/// and it is not a [`MeshConn`], which is what every serving loop takes:
///
/// ```compile_fail,E0277
/// fn usable<T: proxenos_ipc::MeshConn>() {}
/// usable::<proxenos_ipc::Candidate>();
/// ```
///
/// Both dials return one, so a dialer has no stream before registration
/// either:
///
/// ```compile_fail,E0599
/// use proxenos_ipc::{IrohTransport, MeshError, MeshTransport};
/// # async fn send(seat: IrohTransport) -> Result<(), MeshError> {
/// let _ = seat.dial([0; 32], &[], b"alpn").await?.open_stream().await;
/// # Ok(())
/// # }
/// ```
///
/// ```compile_fail,E0599
/// use proxenos_ipc::{IrohTransport, MeshError};
/// # async fn send(seat: IrohTransport) -> Result<(), MeshError> {
/// let _ = seat.dial_with_relay([0; 32], "url", &[], b"alpn").await?.open_stream().await;
/// # Ok(())
/// # }
/// ```
pub struct Candidate {
    conn: Arc<dyn MeshConn>,
    side: ConnSide,
    bind: BindMark,
    /// Of an accepted connection alone.
    arrival: Option<Arrival>,
}

/// What counting an accepted connection takes, also after its end.
#[derive(Clone, Debug)]
pub struct Arrival {
    /// Says how long the library has it.
    pub remains: ConnRemains,
    /// Whom its dial was let in for. `None` for one that came by no relay.
    pub let_in: Option<LetIn>,
}

/// The endpoint id that the relay named for a dial, and the meshes that let it in
/// then ([`MembershipView::relayed_meshes`]). The handshake can have finished under
/// another key, and the meshes can have changed since.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LetIn {
    /// The named id.
    pub machine: MeshId,
    /// By root key hash.
    pub meshes: Vec<[u8; 32]>,
}

/// Says whether the QUIC library still has a connection, without keeping it: a
/// closed one can still be there.
#[derive(Clone, Debug)]
pub struct ConnRemains(iroh::endpoint::WeakConnectionHandle);

impl ConnRemains {
    /// To be asked of a connection that is closed or that its user lets go: the
    /// answer takes a handle for a moment, and a connection closes with its last
    /// handle.
    pub fn still_there(&self) -> bool {
        self.0.upgrade().is_some()
    }
}

impl Candidate {
    /// The peer's **TLS-verified** mesh identity.
    pub fn peer_id(&self) -> MeshId {
        self.conn.peer_id()
    }

    /// The ALPN this connection negotiated.
    pub fn alpn(&self) -> Vec<u8> {
        self.conn.alpn()
    }

    /// Which end opened it: the remote one for an accepted connection, this
    /// one for a dialed one.
    pub fn side(&self) -> ConnSide {
        self.side
    }

    /// Whether `conn` is the connection under this candidate, as opposed to
    /// another one to the same peer.
    pub fn is(&self, conn: &Arc<dyn MeshConn>) -> bool {
        Arc::ptr_eq(&self.conn, conn)
    }

    /// Current path observability for this connection.
    pub fn path(&self) -> PathMetrics {
        self.conn.path()
    }

    /// Close the connection ([`MeshConn::close`]).
    pub fn close(&self, code: u32, reason: &[u8]) {
        self.conn.close(code, reason);
    }

    /// The connection, with no registration: for a test that plays the peer
    /// and serves or sends by hand, and for the `spikes/` binaries, which run
    /// no supervisor.
    #[cfg(any(test, feature = "test-seams", feature = "raw-endpoint"))]
    pub fn into_conn_for_test(self) -> Arc<dyn MeshConn> {
        self.conn
    }
}

/// The right to turn a bind's [`Candidate`]s into usable connections
/// (coordinator-roles part 1, H1 and J1). Binding returns the transport
/// together with its one `Registrar`, so whoever binds decides who holds it: on
/// a seat, the supervisor's registration, which promotes only after its check
/// passes.
///
/// It is neither `Clone` nor constructible outside this crate, and it promotes
/// no other bind's candidates. It outlives a
/// [`rebind`](IrohTransport::rebind), which replaces the endpoint and not the
/// bind.
///
/// ```compile_fail,E0451
/// // Its one field is private: nothing outside the crate builds one.
/// let _ = proxenos_ipc::Registrar { bind: Default::default() };
/// ```
///
/// ```compile_fail,E0277
/// fn cloned<T: Clone>() {}
/// cloned::<proxenos_ipc::Registrar>();
/// ```
pub struct Registrar {
    bind: BindMark,
}

impl Registrar {
    /// The usable connection under `candidate`, or `None` when it came from
    /// another bind. The caller has made its check; this asks nothing about the
    /// peer.
    pub fn promote(&self, candidate: &Candidate) -> Option<Arc<dyn MeshConn>> {
        Arc::ptr_eq(&self.bind, &candidate.bind).then(|| candidate.conn.clone())
    }

    /// A registrar of no bind, for a test that promotes only its own
    /// [`candidate_over`](Self::candidate_over).
    #[cfg(any(test, feature = "test-seams"))]
    pub fn detached() -> Self {
        Self {
            bind: BindMark::default(),
        }
    }

    /// A candidate of this registrar's bind over a test's own connection.
    #[cfg(any(test, feature = "test-seams"))]
    pub fn candidate_over(&self, conn: Arc<dyn MeshConn>, side: ConnSide) -> Candidate {
        Candidate {
            conn,
            side,
            bind: self.bind.clone(),
            arrival: None,
        }
    }
}

/// Why an endpoint's accepted connections need no registration
/// (coordinator-roles part 1, H1): the one list of exemptions. Each is agora's,
/// which keeps its own membership, slot and entitlement checks and holds no
/// registry.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RegistrationExemption {
    /// The single-mesh coordinator.
    SingleMeshCoordinator,
    /// The hosted relay's coordinator, which learns a connection's slot from
    /// its first stream.
    HostedCoordinator,
    /// The hosted relay's snapshot door, whose peers are strangers.
    SnapshotDoor,
}

impl RegistrationExemption {
    /// The one protocol an endpoint bound under it offers. The caller does not
    /// choose, so no exempt endpoint can offer presence, stoa, inference, ssh
    /// or ssh-agent. Coordination is the exception: a seat with the
    /// coordinator role serves it too, on its own endpoint, where registration
    /// applies.
    pub fn alpn(self) -> &'static [u8] {
        match self {
            Self::SingleMeshCoordinator | Self::HostedCoordinator => COORD_ALPN,
            Self::SnapshotDoor => SUBMIT_ALPN,
        }
    }
}

/// A transport bound under a [`RegistrationExemption`]: it offers that
/// exemption's one protocol, and its [`accept`](Self::accept) yields usable
/// connections. Only the exempt binds
/// ([`IrohTransport::bind_exempt`], [`IrohTransport::bind_door`]) return one,
/// and nothing turns a seat's transport into one.
#[derive(Clone)]
pub struct ExemptTransport {
    transport: Arc<IrohTransport>,
}

impl ExemptTransport {
    /// The transport, for everything but accepting: its own
    /// [`accept`](MeshTransport::accept) yields candidates nobody can promote,
    /// and so do its dials, but for
    /// [`dial_coordination`](IrohTransport::dial_coordination).
    pub fn transport(&self) -> &Arc<IrohTransport> {
        &self.transport
    }

    /// Accept the next admitted inbound connection, usable at once.
    pub async fn accept(&self) -> Result<Arc<dyn MeshConn>, MeshError> {
        Ok(self.transport.accept().await?.conn)
    }

    /// [`accept`](Self::accept), with what counting the connection takes.
    pub async fn accept_with_arrival(
        &self,
    ) -> Result<(Arc<dyn MeshConn>, Option<Arrival>), MeshError> {
        let Candidate { conn, arrival, .. } = self.transport.accept().await?;
        Ok((conn, arrival))
    }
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

/// The hosted relay's snapshot-door protocol (`proxenos/submit/1`,
/// join-ceremony). It lives here because the door's
/// [`RegistrationExemption`] names it; `proxenos-mesh` re-exports it.
pub const SUBMIT_ALPN: &[u8] = b"proxenos/submit/1";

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

    /// Whether `id` is a member of a mesh that this view knows, which is
    /// narrower than [`admits`](Self::admits) where a view lets in others too: a
    /// hosted relay while a slot warms, the snapshot door always. A finished
    /// handshake under a member's id gives its slot back at once; see
    /// `ENDED_HANDSHAKE_HOLD` for the others. It admits nobody. Required, with
    /// no default, as the keyless answer is.
    fn is_member(&self, id: &MeshId) -> bool;

    /// The meshes that a relayed dial from `id` may be counted in before its
    /// handshake, each as a key of the view's own: the hosted relay names the
    /// slots that let `id` in. A view that does not tell meshes apart names
    /// none, and its endpoint then shares out no handshake slots by mesh. `id`
    /// is the relay's word, not verified yet: the answer chooses a count and
    /// admits nobody. Required, with no default, as the keyless answer is.
    fn relayed_meshes(&self, id: &MeshId) -> Vec<[u8; 32]>;

    /// Whether a new dial may go on to its handshake: from the endpoint id that the
    /// relay named for it, not verified yet, or `None` for a dial that came by no
    /// relay. `false` leaves it unanswered, and its dialer sends again by itself.
    /// The hosted relay's coordinator says so while too many closed sessions still
    /// count; every other view has room always. It admits nobody. Required, with no
    /// default, as the keyless answer is.
    fn has_room(&self, relay_named: Option<&MeshId>) -> bool;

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

/// The single-mesh view: admit iff `id` is a member of the one phone-rooted
/// set AT THIS INSTANT ([`AuthorizedSet::contains_at`] on the wall clock), so a
/// cert that lapsed since the install is refused here, on both sides of every
/// handshake and before it (`future/0120`), and answer [`keyless_rule`] from the
/// same set. Every caller of [`AdmissionHook::new`] gets both through this impl — an
/// `Arc<RwLock<AuthorizedSet>>` coerces straight through it.
impl MembershipView for RwLock<AuthorizedSet> {
    /// It lets in members alone.
    fn is_member(&self, id: &MeshId) -> bool {
        self.admits(id)
    }

    fn admits(&self, id: &MeshId) -> bool {
        // A clock before the epoch reads 0, which admits every in-set member:
        // the install itself judged those certs, so 0 widens nothing.
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_secs());
        self.read().map(|s| s.contains_at(id, now)).unwrap_or(false)
    }

    /// One mesh: there is nothing to share out between meshes.
    fn relayed_meshes(&self, _: &MeshId) -> Vec<[u8; 32]> {
        Vec::new()
    }

    fn has_room(&self, _: Option<&MeshId>) -> bool {
        true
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
/// byte is read**. The set is behind an `RwLock` so a rebuilt set applies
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
            hook: self.clone(),
            local,
        }
    }

    /// Whether the hook refuses `id` as a non-member: the ONE membership
    /// decision. `after_handshake` asks it of the TLS-verified id; the accept
    /// loop asks it of a relay-attributed id before the handshake
    /// (`early_admission`), where a refusal only turns the dial away and an
    /// admission still meets this hook. A refusal that needs the handshake
    /// (the negotiated ALPN, the connection's side) is never added here: it
    /// goes in `after_handshake`, after this answer, so the early check stays
    /// the non-member case. A poisoned set refuses (the view fails closed).
    pub(crate) fn refuses_non_member(&self, id: &MeshId) -> bool {
        !self.view.admits(id)
    }
}

/// An [`AdmissionHook`] bound to the endpoint that carries it (see
/// [`AdmissionHook::for_endpoint`]). The keyless rule's local half needs that
/// endpoint's id, and a hook must never hold the endpoint itself.
#[derive(Clone, Debug)] // Debug is an `EndpointHooks` supertrait bound
pub struct BoundAdmissionHook {
    hook: AdmissionHook,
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
            .hook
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
        let reason: Option<&'static [u8]> = if self.hook.refuses_non_member(&id) {
            Some(NOT_MEMBER_REASON)
        } else {
            let side = if conn.side().is_client() {
                ConnSide::Outgoing
            } else {
                ConnSide::Incoming
            };
            match self
                .hook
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

/// The per-source cap on live connections (join-ceremony R2b; ADR 0028's
/// door amendment, rule 7): before any handshake, a new DIRECT connection
/// from a validated source that already holds its share of live connections
/// is refused. An unvalidated source is first asked to prove it receives at
/// its address (QUIC retry), so a spoofed address cannot spend a real one's
/// share. A relayed connection has no source address of its own and is not
/// counted. A source is an IPv4 address, or an IPv6 /64: so machines behind
/// one address (one NAT, one prefix) SHARE one allowance, and a flood from
/// many addresses still defeats it.
///
/// Counts live connections only: a source's count falls when its handshake
/// fails, its deadline ends it, or its connection closes, but no sooner than
/// the handshake's slot comes back (`ENDED_HANDSHAKE_HOLD`), and an address
/// that holds nothing is forgotten. The release runs on a task woken by the
/// close; an attempt gated inside that wake still counts the closed
/// connection, and is refused if that leaves its source at its share. A
/// share of 0 is off: the accept path is then exactly the uncapped
/// one, and nothing is counted. The share is changed live through any clone
/// ([`set_share`](Self::set_share)); it applies to the next connection, so a
/// cap turned on counts only the connections accepted after it, and a source's
/// connections from while it was off are not in its count.
///
/// A connection keeps charging the address that admitted it, even after it
/// moves to another path. A handshake in flight holds its source's charge
/// in the transport, not in the [`accept`](MeshTransport::accept) future:
/// if a caller drops that future and keeps the transport, a handshake that
/// then fails keeps its source charged until `accept` is polled again and
/// `ENDED_HANDSHAKE_HOLD` has passed from there, or the transport is dropped.
/// Every agora accept loop polls until its shutdown
/// and then drops its transport. Seats bind with [`SourceCap::off`]: their limit
/// is on handshakes in flight, not on connections (`HandshakeShares`), and
/// what it turns away shows only at debug level.
///
/// A dial's first flight can span two datagrams (iroh 1.7's post-quantum
/// ClientHello does), and each datagram that finds no attempt starts one. If
/// a place frees between the two, the second can be taken on its own: a half
/// hello that holds its source's place until [`INBOUND_HANDSHAKE_DEADLINE`]
/// ends it, and `ENDED_HANDSHAKE_HOLD` after that. A seat that redials while
/// its previous connection's close is still freeing the place can meet this:
/// its dials are then refused until the half hello's place comes back.
#[derive(Clone, Debug, Default)]
pub struct SourceCap {
    inner: Arc<SourceCapInner>,
}

#[derive(Debug, Default)]
struct SourceCapInner {
    share: AtomicUsize,
    live: Mutex<HashMap<IpAddr, usize>>,
    refused: AtomicU64,
    retried: AtomicU64,
}

/// What the cap, or a seat's [`HandshakeShares`], decides for one incoming
/// attempt.
enum SourceGate {
    /// Handshake it; `Some` holds a place of the source's share until the
    /// connection has ended and the handshake's slot has come back.
    Take(Option<Arc<SourceSlot>>),
    /// Ask the sender to prove its address first.
    Retry,
    /// Over its share: refuse before any handshake.
    Refuse,
    /// A relayed dial over its share: no answer, and no handshake.
    LeaveUnanswered,
    /// Every handshake slot is held: no answer, and no handshake.
    Full,
    /// A direct dial while [`MAX_DIRECT_HANDSHAKES`] are held: the same.
    DirectFull,
}

/// One place of a source's share, for a handshake and its connection; released
/// when the last of its holders drops it.
#[derive(Debug)]
struct SourceSlot {
    cap: Arc<SourceCapInner>,
    source: IpAddr,
}

impl Drop for SourceSlot {
    fn drop(&mut self) {
        let mut live = self.cap.live.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(n) = live.get_mut(&self.source) {
            *n -= 1;
            if *n == 0 {
                live.remove(&self.source);
            }
        }
    }
}

impl SourceCap {
    /// No cap: every attempt is handshaked, as before the cap existed.
    pub fn off() -> Self {
        Self::default()
    }

    /// A cap of `share` live connections per source (0 = off).
    pub fn new(share: usize) -> Self {
        let cap = Self::default();
        cap.set_share(share);
        cap
    }

    /// Change the share for every endpoint bound with this cap; 0 turns it
    /// off. Connections already live are not closed.
    pub fn set_share(&self, share: usize) {
        self.inner.share.store(share, Ordering::Relaxed);
    }

    /// The current share (0 = off).
    pub fn share(&self) -> usize {
        self.inner.share.load(Ordering::Relaxed)
    }

    /// Sources that hold at least one place of their share now, for a live
    /// connection or for the slot of an ended handshake.
    pub fn live_sources(&self) -> usize {
        self.inner
            .live
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .len()
    }

    /// Attempts refused over their share, since bind. One dial can count
    /// twice: when its first flight spans two datagrams (iroh 1.7's
    /// post-quantum ClientHello), refusing the first forgets its connection
    /// id, so the second starts a new attempt, refused in turn.
    pub fn refused(&self) -> u64 {
        self.inner.refused.load(Ordering::Relaxed)
    }

    /// Attempts asked to prove their address, since bind.
    pub fn retried(&self) -> u64 {
        self.inner.retried.load(Ordering::Relaxed)
    }

    fn gate(&self, incoming: &Incoming) -> SourceGate {
        let share = self.share();
        if share == 0 {
            return SourceGate::Take(None);
        }
        let IncomingAddr::Ip(addr) = incoming.remote_addr() else {
            return SourceGate::Take(None);
        };
        if !incoming.remote_addr_validated() {
            return SourceGate::Retry;
        }
        let source = source_of(addr.ip());
        let mut live = self
            .inner
            .live
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        let n = live.entry(source).or_insert(0);
        if *n >= share {
            // `*n >= share >= 1` here, so the entry holds a place and stays.
            return SourceGate::Refuse;
        }
        *n += 1;
        SourceGate::Take(Some(Arc::new(SourceSlot {
            cap: self.inner.clone(),
            source,
        })))
    }
}

/// The unit a share is counted in: an IPv4 address (an IPv4-mapped IPv6
/// address counts as its IPv4), or an IPv6 /64.
fn source_of(ip: IpAddr) -> IpAddr {
    match ip {
        IpAddr::V4(v4) => IpAddr::V4(v4),
        IpAddr::V6(v6) => match v6.to_ipv4_mapped() {
            Some(v4) => IpAddr::V4(v4),
            None => {
                let bits = u128::from(v6) & !((1u128 << 64) - 1);
                IpAddr::V6(bits.into())
            }
        },
    }
}

/// How a seat shares out its [`MAX_INFLIGHT_HANDSHAKES`] slots by source (owed
/// release-readiness/t13/109), so that one network address cannot hold them
/// all, not even with forged addresses beside it.
///
/// It counts the handshakes that hold a slot, never connections. A relayed dial
/// is not counted by address: it has none, and the relay's word for who dials is
/// not verified before the handshake. A dial's first flight spans two datagrams
/// (see [`SourceCap`]), so the second can be taken alone when a place frees
/// between them; that half hello then holds a place until its deadline. Like
/// the slot itself, a place comes back at the handshake's end or
/// [`ENDED_HANDSHAKE_HOLD`] after it, once `accept` is polled, or when the
/// transport is dropped.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct HandshakeShares {
    /// Slots for direct dialers whose address is not proven. Past it, a direct
    /// dialer proves its address (QUIC Retry) before it takes a slot.
    unproven: usize,
    /// Slots one proven source may hold; past it, it is refused.
    per_source: usize,
}

/// A seat's shares. Both numbers are choices, not measurements: half of the
/// slots, and just above the six mesh protocols one peer can dial at once.
///
/// `unproven` is not 0, though that would leave forged addresses no slot: a
/// member that dials by relay and directly at once, and is asked for the
/// proof, leaves a handshake that only its deadline ends each time (measured at
/// iroh 1.7.0 by agora's `door_slots_measure`).
const SEAT_HANDSHAKE_SHARES: HandshakeShares = HandshakeShares {
    unproven: 32,
    per_source: 8,
};

/// Where an inbound dial comes from, as far as is known before its handshake.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum DialedFrom {
    /// Directly, from an address that may be forged.
    Unproven,
    /// Directly, from an address the dialer receives at.
    Proven(IpAddr),
    /// Over a relay, from the endpoint id that the relay names. A custom
    /// transport's address falls here too, with no id, as it is no IP address;
    /// no endpoint of ours has such a transport.
    Relayed(Option<MeshId>),
}

impl DialedFrom {
    fn of(addr: &IncomingAddr, validated: bool) -> Self {
        match addr {
            IncomingAddr::Ip(addr) if validated => Self::Proven(handshake_source_of(addr.ip())),
            IncomingAddr::Ip(_) => Self::Unproven,
            IncomingAddr::Relay { endpoint_id, .. } => Self::Relayed(Some(*endpoint_id.as_bytes())),
            _ => Self::Relayed(None),
        }
    }
}

/// The unit a seat's handshakes are counted in: [`source_of`]'s, but an IPv6
/// /48, since one home line often has 256 networks of /64.
fn handshake_source_of(ip: IpAddr) -> IpAddr {
    match source_of(ip) {
        IpAddr::V6(v6) => IpAddr::V6((u128::from(v6) & !((1u128 << 80) - 1)).into()),
        v4 => v4,
    }
}

/// The handshakes that hold a slot, in flight or ended ([`ENDED_HANDSHAKE_HOLD`]),
/// by where they came from.
#[derive(Debug, Default)]
struct HandshakeCounts {
    unproven: usize,
    proven: HashMap<IpAddr, usize>,
    relayed: HashMap<Option<MeshId>, usize>,
    /// The relayed ones again, by the mesh each is counted in, where the view
    /// names one.
    meshes: HashMap<[u8; 32], usize>,
}

impl HandshakeCounts {
    /// Every handshake that holds a slot, wherever it came from.
    fn all(&self) -> usize {
        self.direct() + self.relayed.values().sum::<usize>()
    }

    /// Those that came directly.
    fn direct(&self) -> usize {
        self.unproven + self.proven.values().sum::<usize>()
    }
}

/// Counts one more of `key`'s handshakes.
fn count_one<K: Eq + std::hash::Hash>(held: &mut HashMap<K, usize>, key: K) {
    *held.entry(key).or_insert(0) += 1;
}

/// Gives one of `key`'s handshakes back; a key with none left is forgotten.
fn give_one_back<K: Eq + std::hash::Hash>(held: &mut HashMap<K, usize>, key: &K) {
    if let Some(n) = held.get_mut(key) {
        *n -= 1;
        if *n == 0 {
            held.remove(key);
        }
    }
}

/// One handshake's place in the counts; released on drop. Its future holds it,
/// then what keeps it after the handshake's end, if anything does.
struct HandshakePlace {
    counts: Arc<Mutex<HandshakeCounts>>,
    from: DialedFrom,
    /// The mesh it is counted in.
    mesh: Option<[u8; 32]>,
    /// Every mesh that let it in.
    let_in_by: Vec<[u8; 32]>,
}

impl HandshakePlace {
    /// Counts a dial from `from`, or says why `shares`, the direct dials' part of
    /// the slots, or the share of one relayed endpoint id or of its mesh, turns it
    /// away. `meshes` is asked only once the id's share has room: on a hosted relay
    /// it walks every slot, and a dial over its share must not cost that here
    /// ([`MembershipView::has_room`], asked before, can walk them too). A dial
    /// that several of them let in is counted in the one that holds the fewest: so
    /// a mesh that lists another's machine takes nothing from that machine.
    fn take(
        counts: &Arc<Mutex<HandshakeCounts>>,
        from: DialedFrom,
        shares: Option<HandshakeShares>,
        relayed_per_id: Option<usize>,
        meshes: impl FnOnce() -> Vec<[u8; 32]>,
    ) -> Result<Self, SourceGate> {
        let mut held = counts.lock().unwrap_or_else(PoisonError::into_inner);
        let mut mesh = None;
        let mut let_in_by = Vec::new();
        let share = |of: fn(HandshakeShares) -> usize| shares.map_or(usize::MAX, of);
        // Asked before a direct dial's own share: a refusal would end the dial,
        // and a proof of its address would find no slot either.
        if !matches!(from, DialedFrom::Relayed(_))
            && relayed_per_id.is_some()
            && held.direct() >= MAX_DIRECT_HANDSHAKES
        {
            return Err(SourceGate::DirectFull);
        }
        match from {
            DialedFrom::Unproven => {
                if held.unproven >= share(|s| s.unproven) {
                    return Err(SourceGate::Retry);
                }
                held.unproven += 1;
            }
            DialedFrom::Proven(source) => {
                let n = held.proven.get(&source).copied().unwrap_or(0);
                if n >= share(|s| s.per_source) {
                    return Err(SourceGate::Refuse);
                }
                count_one(&mut held.proven, source);
            }
            DialedFrom::Relayed(id) => {
                let n = held.relayed.get(&id).copied().unwrap_or(0);
                if id.is_some() && relayed_per_id.is_some_and(|share| n >= share) {
                    return Err(SourceGate::LeaveUnanswered);
                }
                let of = |mesh: &[u8; 32]| held.meshes.get(mesh).copied().unwrap_or(0);
                let_in_by = meshes();
                mesh = let_in_by.iter().copied().min_by_key(of);
                if let Some(mesh) = mesh {
                    let few_left =
                        held.all() >= MAX_INFLIGHT_HANDSHAKES - LAST_SLOTS_FOR_NEW_MESHES;
                    let share = if few_left {
                        1
                    } else {
                        COORDINATOR_RELAYED_PER_MESH
                    };
                    if of(&mesh) >= share {
                        return Err(SourceGate::LeaveUnanswered);
                    }
                }
                count_one(&mut held.relayed, id);
                if let Some(mesh) = mesh {
                    count_one(&mut held.meshes, mesh);
                }
            }
        }
        Ok(Self {
            counts: counts.clone(),
            from,
            mesh,
            let_in_by,
        })
    }
}

impl Drop for HandshakePlace {
    fn drop(&mut self) {
        let mut held = self.counts.lock().unwrap_or_else(PoisonError::into_inner);
        match self.from {
            DialedFrom::Unproven => held.unproven -= 1,
            DialedFrom::Proven(source) => give_one_back(&mut held.proven, &source),
            DialedFrom::Relayed(id) => give_one_back(&mut held.relayed, &id),
        }
        if let Some(mesh) = self.mesh {
            give_one_back(&mut held.meshes, &mesh);
        }
    }
}

/// Handshake slots that one endpoint id may hold by relay on a relay box's
/// coordinator. A choice, not a measurement: a seat has one coordinator dial at a
/// time, and the rest is room for dials it gave up, whose handshakes
/// [`INBOUND_HANDSHAKE_DEADLINE`] has yet to end or that still keep their slot
/// ([`ENDED_HANDSHAKE_HOLD`]).
///
/// Past it a dial is left unanswered, not refused. Its dialer sends again after
/// waits that grow from one second to seven, and gets in on the same dial if a slot
/// frees in time, otherwise on its next one; a refusal would end the dial. The id
/// is the relay's word, not verified yet: a wrong one can cost the endpoint it
/// names its share, and admits nobody.
const COORDINATOR_RELAYED_PER_ID: usize = 4;

/// The same on a seat. Half of the slots, as for direct dialers that have proved
/// nothing: one member may open many inference and stoa connections at once. A seat
/// has one mesh, so nothing is shared out by mesh.
const SEAT_RELAYED_PER_ID: usize = 32;

/// Handshake slots that one mesh may hold by relay on a hosted relay's
/// coordinator, whichever of its endpoints dial. A choice, not a measurement: four
/// endpoints at their own share. After a relay restart all of a mesh's seats dial at
/// once; those past it get in when they send again, or on their next dial.
const COORDINATOR_RELAYED_PER_MESH: usize = 16;

/// The last of [`MAX_INFLIGHT_HANDSHAKES`] on a hosted relay's coordinator: once
/// only these are free, a relayed dial is taken only if its mesh holds no place. So
/// a few meshes at their share leave room for one that has nothing yet. What is
/// taken counts whole, direct dials too; the rule itself is asked only where the
/// view names a mesh.
const LAST_SLOTS_FOR_NEW_MESHES: usize = 16;

/// Handshake slots that direct dials may hold together on an endpoint that takes
/// dials by relay: a seat's or a coordinator's, whether or not a relay is set. The
/// rest of [`MAX_INFLIGHT_HANDSHAKES`] is for dials by relay, which may use all of
/// them. Such a dial takes a slot only if the membership view admits the id that
/// the relay names. The snapshot door is on no relay and has no such part. A
/// choice, not a measurement.
///
/// Past it a direct dial is left unanswered, as when every slot is held.
const MAX_DIRECT_HANDSHAKES: usize = 48;

/// Where an endpoint's IP sockets bind.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BindAddr {
    /// iroh's defaults: `0.0.0.0` and `[::]`, each at an OS-chosen port.
    Default,
    /// `127.0.0.1` at an OS-chosen port in place of `0.0.0.0`; iroh's `[::]`
    /// bind is left as it is (as `bind`'s `loopback_only` always has).
    LoopbackOnly,
    /// Exactly this one socket and no other IP socket (the relay's snapshot
    /// door at its fixed address).
    Exactly(SocketAddr),
}

/// Upper bound on concurrently-driven inbound handshakes. Bounds the memory a
/// handshake flood can pin while still preventing a single stalled peer from
/// head-of-line-blocking admissions. A seat shares the slots out by source
/// ([`SEAT_HANDSHAKE_SHARES`]), and dials that come over a relay have shares of
/// their own ([`SEAT_RELAYED_PER_ID`], [`COORDINATOR_RELAYED_PER_ID`],
/// [`COORDINATOR_RELAYED_PER_MESH`]). On both, direct dials together hold no more
/// than [`MAX_DIRECT_HANDSHAKES`].
///
/// A handshake that ended can keep its slot a while longer
/// ([`ENDED_HANDSHAKE_HOLD`]) and counts here too. While all slots are held, a
/// new dial is left unanswered, and its dialer sends again by itself.
const MAX_INFLIGHT_HANDSHAKES: usize = 64;

/// How long a handshake keeps its slot after its END, unless it finished under a
/// member's id or, by relay, under the very id that the relay named. So one that
/// fails, that the hook refuses or that the deadline ends keeps it, and so does
/// every handshake of the snapshot door, which knows no members.
///
/// With [`MAX_INFLIGHT_HANDSHAKES`] it bounds how many attempts that keep their
/// slot an endpoint takes in a given time.
const ENDED_HANDSHAKE_HOLD: Duration = Duration::from_secs(3);

/// How long one inbound handshake may hold its slot before the accept loop
/// abandons it (owed release-readiness/t13/108). The QUIC idle timeout does not
/// bound a handshake a peer keeps from completing, so without this a slot
/// could be held for good.
///
/// The value is a stated reason, not a measurement: it equals proxenos-mesh's
/// `DIAL_BOUND`, the bound every outbound proxenos redial runs under (presence
/// and coordinator alike), and an accept-side window opens no earlier than the
/// dial it answers, so an honest proxenos dial, directly or to a relay's
/// coordinator, that is still trying when the deadline fires has nothing left to
/// wait for.
/// proxenos-mesh asserts at compile time that its dial bound, and each per-call
/// dial bound (stoa, keryx, ssh, ssh-agent, inference), is not above this. By relay to
/// a seat a handshake has less time (`SEAT_RELAYED_HANDSHAKE_DEADLINE`).
///
/// It bounds how long ONE handshake goes on (its slot can come back a little
/// later, `ENDED_HANDSHAKE_HOLD`), not how many new handshakes a peer opens: a
/// seat's `HandshakeShares`, or a [`SourceCap`] that is not off,
/// bounds how many one direct source has at once, and `SEAT_RELAYED_PER_ID`,
/// `COORDINATOR_RELAYED_PER_ID` and `COORDINATOR_RELAYED_PER_MESH` how many one
/// endpoint id or one mesh has by relay.
pub const INBOUND_HANDSHAKE_DEADLINE: Duration = Duration::from_secs(30);

/// The same at a seat for a handshake whose first message came by relay. A choice,
/// not a measurement: a member that dials by relay and directly at once can leave
/// its relayed copy unfinished, and that copy holds a slot until this ends it.
///
/// It is below proxenos-mesh's dial bounds on purpose. An honest dial by relay can
/// take longer on a very slow or lossy way, and then fails: a standing connection
/// is dialed again by itself, a single call can return an error.
const SEAT_RELAYED_HANDSHAKE_DEADLINE: Duration = Duration::from_secs(10);

/// The least time between two of one endpoint's lines that every handshake
/// slot, or the direct dials' part of them, is held, between two on relayed
/// dials left unanswered, and between two on dials that found no room: whoever
/// fills the slots must not choose how fast the log grows.
const FULL_SLOTS_LINE_EVERY: Duration = Duration::from_secs(60);

/// Writes such a line where the endpoint's operator reads it: a seat's (one that
/// has `HandshakeShares`) under `mesh`, a relay box's under `agora`, the only
/// target of ours that its journal shows. That journal prints only the fields in
/// agora's `JOURNAL_FIELDS`, so a field new to such a line goes there too.
macro_rules! warn_on_slots {
    ($seat:expr, $($line:tt)+) => {
        if $seat {
            tracing::warn!(target: "mesh", $($line)+);
        } else {
            tracing::warn!(target: "agora", $($line)+);
        }
    };
}

/// Whether such a line is due at `now`, the previous one written at `last`.
fn full_slots_line_due(last: Option<Instant>, now: Instant) -> bool {
    last.is_none_or(|last| now.duration_since(last) >= FULL_SLOTS_LINE_EVERY)
}

/// The handshakes in flight, the slots that ended ones still hold (in the order
/// they come back), when the line that every slot, or the direct dials' part of
/// them, is held was last written, and the lines on relayed dials left unanswered
/// for a share of the slots and on dials that found no room.
#[derive(Default)]
struct Inflight {
    handshakes: FuturesUnordered<InflightHandshake>,
    held: VecDeque<HeldSlot>,
    full_line_at: Option<Instant>,
    over_share: UnansweredLine,
    no_room: UnansweredLine,
}

/// When a line on dials left unanswered was last written, and the number of
/// attempts left so since: a dial counts again each time it sends again, and can
/// count twice for one flight (see [`SourceCap::refused`]).
#[derive(Default)]
struct UnansweredLine {
    at: Option<Instant>,
    count: u64,
}

impl UnansweredLine {
    /// One more attempt. `Some`: the line is due, with the count since the last one.
    fn one_more(&mut self) -> Option<u64> {
        self.count += 1;
        let now = Instant::now();
        full_slots_line_due(self.at, now).then(|| {
            self.at = Some(now);
            std::mem::take(&mut self.count)
        })
    }
}

/// The slot of a handshake that ended, held until `until`. It is kept beside the
/// handshakes in flight, not among them: an `accept` that follows a rebind waits
/// for those to end first.
struct HeldSlot {
    until: Instant,
    _place: Option<HandshakePlace>,
    _source: Option<Arc<SourceSlot>>,
}

/// What the accept loop does with an `Incoming` before its handshake.
#[derive(Debug, PartialEq, Eq)]
enum Early {
    /// Leave the dial unanswered: no packet in reply and no handshake slot.
    Ignore,
    /// The same, because the view has no room for it now.
    NoRoom,
    /// Drive the handshake; the admission hook decides at `after_handshake`.
    Handshake,
}

/// Whether an ended handshake gives its slot back at once: it finished under
/// `completed_as`, which is the very id that the relay named or a member's.
/// Otherwise the slot comes back [`ENDED_HANDSHAKE_HOLD`] later.
fn slot_comes_back_at_once(
    relay_named: Option<EndpointId>,
    completed_as: Option<EndpointId>,
    is_member: impl FnOnce(&MeshId) -> bool,
) -> bool {
    completed_as.is_some_and(|id| relay_named == Some(id) || is_member(id.as_bytes()))
}

/// Whether a handshake that ended by itself counts beside the relay's own
/// count of connections: `relay_named` is the id the relay attributes the dial
/// to (`None` for one that came by no relay), `completed_as` the id its TLS
/// proved (`None` when it was refused or failed). The two ids are separate
/// claims, and one relay connection can carry handshakes under many keys. So
/// a dial by relay is left out only when it completed under the id the relay
/// named.
fn counts_apart(relay_named: Option<EndpointId>, completed_as: Option<EndpointId>) -> bool {
    relay_named.is_none() || completed_as != relay_named
}

/// The pre-handshake decision (owed release-readiness/t8/11). A dial that the
/// relay attributes to an endpoint id the hook refuses is left unanswered, so
/// over that relay a non-member never completes a handshake and never receives
/// the seat's address candidates, which iroh queues when it registers a
/// connection, before `after_handshake` runs. The relay's attribution is not
/// TLS-verified: it can only turn a dial away, never admit one, and every dial
/// that goes on still meets the hook on its verified id. A direct (`Ip`) dial
/// carries no id before the handshake, and neither does a custom transport's
/// address, so both go to the handshake, as does any variant iroh adds later.
/// A gate on `IncomingAddr::Ip` (a per-source cap) goes after this check.
///
/// Whoever is not refused is asked for room ([`MembershipView::has_room`]).
fn early_admission(addr: &IncomingAddr, hook: &AdmissionHook) -> Early {
    let relay_named = match addr {
        IncomingAddr::Relay { endpoint_id, .. } => Some(endpoint_id.as_bytes()),
        _ => None,
    };
    if relay_named.is_some_and(|id| hook.refuses_non_member(id)) {
        Early::Ignore
    } else if !hook.view.has_room(relay_named) {
        Early::NoRoom
    } else {
        Early::Handshake
    }
}

/// Streams both ways that a peer may have open at once on one mesh connection.
/// noq's default, set here because the `proxenos/ssh-agent/1` bounds count on
/// it and `proxenos/ssh/1` has no number of its own.
pub const MESH_CONNECTION_STREAMS: u32 = 100;

/// Bytes that a peer may have sent on one stream of a mesh connection and
/// nobody has read yet. noq's default, set here because it decides how fast a
/// single transfer can be on a long path.
pub const MESH_STREAM_WINDOW: u32 = 1_250_000;

/// Bytes that a peer may have sent on one mesh connection and nobody has read
/// yet, all its streams together: 26 full streams fit.
///
/// The number is a trade. One cached connection carries all SSH from this seat
/// to another, so streams that nobody reads take from what the other sessions
/// have. noq tells the peer of new room only in steps of an eighth of this
/// window, 4 MiB (noq-proto 1.7.0, `StreamsState::add_read_credits`). So once
/// more than 28 MiB stays unread, the others use up what room is left and then
/// stand still, until enough is read or closed: 23 full streams leave them
/// running, 24 do not. A suspended ssh client holds one such stream. Sandboxes
/// together hold at most 16 to one target (`MESH_TARGET_STREAM_LIMIT`), so the
/// ones they hold cannot do it alone.
pub const MESH_CONNECTION_WINDOW: u32 = 32 * 1024 * 1024;

/// Bytes that a peer may have sent on one mesh connection and nobody has read yet,
/// for as long as the admission hook has not let it in; [`MESH_CONNECTION_WINDOW`]
/// from then on. A choice, not a measurement: a sender's first congestion window is
/// 12,000 bytes (noq-proto 1.7.0, `CubicConfig`), and it hears of the larger window
/// one round trip after its handshake, so this leaves room for a lost packet.
const MESH_WINDOW_UNTIL_LET_IN: u32 = 64 * 1024;

/// Streams both ways that a peer may have open at once on one mesh connection, for
/// as long as the admission hook has not let it in; [`MESH_CONNECTION_STREAMS`] from
/// then on. A peer that opens two at once on a new connection waits for the second
/// one until the first answer could be back, once in the connection's life.
const MESH_STREAMS_UNTIL_LET_IN: u32 = 1;

/// The QUIC limits of a peer that is let in, on every mesh endpoint but a hosted
/// relay's two, for the connections it accepts and the ones it dials. No one-way
/// stream and no datagram: nothing here uses them. The rest stays iroh's: the
/// builder starts from its values, the keep-alive and the idle times among them.
///
/// An endpoint of ours binds with less (`MESH_WINDOW_UNTIL_LET_IN`,
/// `MESH_STREAMS_UNTIL_LET_IN`), because the first limits go out in the handshake,
/// before the hook is asked, and QUIC cannot take back what a peer was once allowed.
/// Each connection gets these once the hook has let its peer in.
pub fn mesh_transport_config() -> iroh::endpoint::QuicTransportConfig {
    mesh_config(MESH_CONNECTION_STREAMS, MESH_CONNECTION_WINDOW)
}

fn mesh_config(streams: u32, window: u32) -> iroh::endpoint::QuicTransportConfig {
    iroh::endpoint::QuicTransportConfig::builder()
        .max_concurrent_bidi_streams(streams.into())
        .max_concurrent_uni_streams(0u32.into())
        .stream_receive_window(MESH_STREAM_WINDOW.into())
        .receive_window(window.into())
        .datagram_receive_buffer_size(None)
        .build()
}

/// Bytes that wait on one connection of the hosted relay's coordinator, in each
/// direction: sent by the peer and not read yet, all its streams together, and
/// sent to the peer and not confirmed yet.
pub const HOSTED_COORDINATOR_WINDOW: u32 = 64 * 1024;

/// Streams that a peer of the hosted relay's coordinator may have open at once. A
/// seat uses one at a time.
pub const HOSTED_COORDINATOR_STREAMS: u32 = 4;

/// The QUIC limits of the hosted relay's coordinator, which serves many meshes in
/// one process: the mesh's, with less that waits. A list of 1 MiB takes about 20
/// round trips, up or down.
fn hosted_coordinator_transport_config() -> iroh::endpoint::QuicTransportConfig {
    let window = HOSTED_COORDINATOR_WINDOW;
    iroh::endpoint::QuicTransportConfig::builder()
        .max_concurrent_bidi_streams(HOSTED_COORDINATOR_STREAMS.into())
        .max_concurrent_uni_streams(0u32.into())
        .stream_receive_window(window.into())
        .receive_window(window.into())
        .send_window(window.into())
        .datagram_receive_buffer_size(None)
        .build()
}

/// Whose QUIC limits an endpoint gets.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum QuicLimits {
    Mesh,
    HostedCoordinator,
    /// The snapshot door's, for its largest request. It gets no port mapping
    /// either.
    Door {
        request_cap: usize,
    },
}

impl QuicLimits {
    /// What an endpoint binds with: the limits that go out in each handshake.
    fn config(self) -> iroh::endpoint::QuicTransportConfig {
        match self {
            Self::Mesh => mesh_config(MESH_STREAMS_UNTIL_LET_IN, MESH_WINDOW_UNTIL_LET_IN),
            Self::HostedCoordinator => hosted_coordinator_transport_config(),
            Self::Door { request_cap } => door_transport_config(request_cap),
        }
    }

    /// The admission hook has let the peer of `conn` in: a mesh connection gets its
    /// whole limits ([`mesh_transport_config`]). A hosted relay's two endpoints keep
    /// the ones they bound with.
    fn raise_for(self, conn: &Connection) {
        match self {
            Self::Mesh => {
                conn.set_receive_window(MESH_CONNECTION_WINDOW.into());
                conn.set_max_concurrent_bi_streams(MESH_CONNECTION_STREAMS.into());
            }
            Self::HostedCoordinator | Self::Door { .. } => {}
        }
    }
}

/// The snapshot door's QUIC limits, for a request of at most `request_cap`
/// bytes: one bidirectional stream, no unidirectional stream, receive
/// windows (the stream's and the connection's) of `request_cap + 1` bytes,
/// or QUIC's largest value where that is larger, no incoming datagram
/// buffer, and the fewest NAT-traversal addresses a peer may name (8, the
/// library's floor); iroh's other defaults are kept. The door reads as data
/// arrives, so the windows bound the stream data a peer may send unread (the
/// defaults: 100 + 100 streams of about 1.25 MB each, an unbounded
/// connection window), not a request's size. They do not reach the queue of
/// waiting attempts: at noq-proto 1.7.0's defaults (config/mod.rs 254-256)
/// 65,536 attempts per endpoint, each holding its first datagram, and a
/// buffer for the datagrams after it of 10 MiB per attempt and 100 MiB per
/// endpoint. Attempts wait there while nothing polls accept, as from the bind
/// to the first accept. iroh 1.7.0 builds the endpoint's server config itself, at
/// those defaults; its `ServerConfigBuilder::set_max_incoming` reaches only
/// `Incoming::accept_with`, after an attempt has left the queue. Unmeasured.
fn door_transport_config(request_cap: usize) -> iroh::endpoint::QuicTransportConfig {
    let window = iroh::endpoint::VarInt::from_u64((request_cap as u64).saturating_add(1))
        .unwrap_or(iroh::endpoint::VarInt::MAX);
    iroh::endpoint::QuicTransportConfig::builder()
        .max_concurrent_bidi_streams(1u32.into())
        .max_concurrent_uni_streams(0u32.into())
        .stream_receive_window(window)
        .receive_window(window)
        .datagram_receive_buffer_size(None)
        // The fewest addresses a peer may name for NAT traversal: the door
        // is dialled directly and gains nothing from more (owed t9/100).
        .max_remote_nat_traversal_addresses(8)
        .build()
}

// Boxed because iroh's `Incoming` is `IntoFuture` (its concrete future type is
// not re-exported); one allocation per inbound handshake is negligible.
type InflightHandshake = std::pin::Pin<Box<dyn Future<Output = EndedHandshake> + Send>>;

/// An inbound handshake that ended, with what it held.
struct EndedHandshake {
    /// The outer `Err` is the handshake's deadline elapsing.
    outcome: Result<Result<Connection, ConnectingError>, tokio::time::error::Elapsed>,
    /// The id that the relay attributed the dial to, if it came by one.
    relay_named: Option<EndpointId>,
    place: Option<HandshakePlace>,
    /// The source's hold on its share, if the cap counted it.
    source: Option<Arc<SourceSlot>>,
}

/// Where an endpoint's LAN discovery gets its answers. Kept in the recipe, so a
/// rebind starts the same one again.
#[derive(Clone)]
enum LanSource {
    /// mDNS under this service name.
    Mdns(String),
    /// Answers a test wrote down: no multicast.
    #[cfg(test)]
    Fixed(Arc<tests::FixedLookup>),
}

impl LanSource {
    /// Start the lookup for the endpoint `id`, not yet held to
    /// [`DirectAddrsOnly`].
    fn start(&self, id: EndpointId) -> Result<Box<dyn AddressLookup>, AddressLookupBuilderError> {
        match self {
            Self::Mdns(service_name) => {
                let lookup = iroh_mdns_address_lookup::MdnsAddressLookup::builder()
                    .service_name(service_name.clone())
                    .build(id)?;
                Ok(Box::new(lookup))
            }
            #[cfg(test)]
            Self::Fixed(lookup) => Ok(Box::new(lookup.clone())),
        }
    }
}

/// A lookup whose answers and announcements lose every relay URL and keep the
/// rest.
///
/// An mDNS record is not signed, and iroh uses a relay that a lookup names
/// whether or not it is in the endpoint's relay map. The seat's relay ceiling
/// cannot see such a URL, so none reaches a dial, permitted or not. iroh's own
/// `FilteredAddressLookup` filters what is announced, not what is answered.
/// This seat's own relay is not announced: no seat that filters answers would
/// use it, and it would only tell the LAN which relay this machine uses.
#[derive(Debug)]
struct DirectAddrsOnly(Box<dyn AddressLookup>);

impl AddressLookup for DirectAddrsOnly {
    fn publish(&self, data: &EndpointData) {
        self.0.publish(&data.apply_filter(&AddrFilter::ip_only()));
    }

    fn resolve(
        &self,
        id: EndpointId,
    ) -> Option<BoxStream<'static, Result<LookupItem, LookupError>>> {
        let answers = self.0.resolve(id)?;
        Some(answers.map(|answer| answer.map(without_relays)).boxed())
    }
}

/// `item` with its relay URLs gone. One that named only relays stays, with no
/// address: iroh then ends the dial for want of one when the lookup ends.
fn without_relays(item: LookupItem) -> LookupItem {
    let data = item.apply_filter(&AddrFilter::ip_only()).into_owned();
    LookupItem::new(
        EndpointInfo::from_parts(item.endpoint_id(), data),
        item.provenance(),
        item.last_updated(),
    )
}

/// The bind inputs [`IrohTransport::rebind`] must reproduce (byzantion/10.5a):
/// everything the original bind consumed EXCEPT the relay posture (supplied
/// per rebind — it is the thing that changed) and the secret key (read back
/// from the live endpoint — identity is permanent across rebinds).
struct BindRecipe {
    alpns: Vec<Vec<u8>>,
    admission: AdmissionHook,
    bind_addr: BindAddr,
    lan_source: Option<LanSource>,
    source_cap: SourceCap,
    /// `Some` on a seat's endpoint only; a relay's endpoints have
    /// `source_cap`.
    handshake_shares: Option<HandshakeShares>,
    /// Handshake slots that one endpoint id may hold by relay; `None` on the
    /// snapshot door's endpoint, which is on no relay.
    relayed_per_id: Option<usize>,
    quic_limits: QuicLimits,
}

/// The iroh implementation of the seam (ADR 0015: QUIC/TLS 1.3,
/// dial-by-`EndpointId`, hole-punch + relay fallback).
///
/// The endpoint inside is not reachable from outside: it would accept with no
/// [`Candidate`].
///
/// ```compile_fail,E0599
/// fn raw(transport: &proxenos_ipc::IrohTransport) {
///     let _ = transport.endpoint();
/// }
/// ```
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
    // Shared with this bind's one `Registrar` and every candidate it accepts
    // or dials.
    bind: BindMark,
    // In-flight inbound handshakes, driven concurrently by `accept`. An
    // un-polled iroh `Incoming` makes no handshake progress, so awaiting them
    // one at a time would serialize every admission behind the slowest peer.
    // The QUIC idle timeout does not bound a handshake a peer keeps from
    // completing; each one ends by `INBOUND_HANDSHAKE_DEADLINE` or
    // `SEAT_RELAYED_HANDSHAKE_DEADLINE` instead. The slots that ended ones keep
    // (`ENDED_HANDSHAKE_HOLD`) are here too. Behind a tokio Mutex: concurrent
    // `accept` callers serialize, which matches the one-accept-loop usage.
    inflight: tokio::sync::Mutex<Inflight>,
    // Where those came from: what `MAX_DIRECT_HANDSHAKES`, `handshake_shares`,
    // `relayed_per_id` and the shares by mesh limit, and what the line that
    // every slot, or the direct dials' part of them, is held reports. Never
    // held across an await.
    handshake_counts: Arc<Mutex<HandshakeCounts>>,
    // Serializes rebinds. The supervisor's ordered relay-op executor is the
    // one production caller, so this is belt-and-suspenders — but two
    // concurrent rebinds interleaving build/swap/close would leak a live
    // endpoint, which is worth a Mutex to make unrepresentable.
    rebind_serial: tokio::sync::Mutex<()>,
    // Inbound handshakes that ended other than by their deadline, as
    // `counts_apart` says. Each handshake's future holds a clone and counts
    // itself, so the count is taken in one place however the accept loop
    // reads the result.
    handshakes_counted: Arc<AtomicU64>,
    // A test's shorter stand-in for `INBOUND_HANDSHAKE_DEADLINE`; absent from
    // every non-test build, where the constant is the only value.
    #[cfg(test)]
    handshake_deadline: Duration,
    // The same for `ENDED_HANDSHAKE_HOLD`: a longer one, for a test that looks at
    // slots while ended handshakes keep them.
    #[cfg(test)]
    ended_handshake_hold: Mutex<Duration>,
    // Test-only counts of the handshakes the accept loop started and of those
    // that ended by the deadline, so a test can check that more started than
    // there are slots and that the deadline ended one.
    #[cfg(test)]
    handshakes_started: std::sync::atomic::AtomicUsize,
    #[cfg(test)]
    handshakes_expired: std::sync::atomic::AtomicUsize,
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
    ) -> Result<(Self, Registrar), MeshError> {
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
    /// candidates, direct addresses and never a relay; `after_handshake`
    /// admission still gates every connection, dial-side included). The name
    /// is wire-visible on the local segment forever — callers pass a registry
    /// constant, never an ad-hoc string.
    /// [`bind_local`](Self::bind_local) never enables it (hermetic tests
    /// must not broadcast).
    ///
    /// The [`Registrar`] it returns is the only one this bind will have: a
    /// caller that drops it has an endpoint that serves nothing and dials for
    /// coordination only ([`dial_coordination`](Self::dial_coordination)).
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
    ) -> Result<(Self, Registrar), MeshError> {
        let bind_addr = if loopback_only {
            BindAddr::LoopbackOnly
        } else {
            BindAddr::Default
        };
        let transport = Self::bind_at(
            secret,
            alpns,
            relay,
            admission,
            bind_addr,
            lan_discovery,
            SourceCap::off(),
            Some(SEAT_HANDSHAKE_SHARES),
        )
        .await?;
        let registrar = Registrar {
            bind: transport.bind.clone(),
        };
        Ok((transport, registrar))
    }

    /// A coordinator of agora's: [`bind`](Self::bind) at `bind_addr` with a
    /// per-source cap, gated by agora's own `view`, its accepted connections
    /// exempt from registration for the reason `exemption` names.
    ///
    /// A relay box's two endpoints each bind with a [`SourceCap`] of their own
    /// (a hosted box passes its `BoxCaps::coordinator` here and its
    /// `BoxCaps::door` to [`bind_door`](Self::bind_door)), so a source's
    /// connections to one never spend its share of the other. A
    /// [`rebind`](Self::rebind) keeps the cap and asks for the same address;
    /// at a [`BindAddr::Exactly`] address it fails while the predecessor holds
    /// the port, because the successor is built before the predecessor
    /// closes. A rebuild there must close first (owed
    /// release-readiness/t9/182).
    #[allow(clippy::too_many_arguments)]
    pub async fn bind_exempt(
        exemption: RegistrationExemption,
        secret: SecretKey,
        relay: RelayMode,
        view: Arc<dyn MembershipView>,
        bind_addr: BindAddr,
        lan_discovery: Option<&str>,
        source_cap: SourceCap,
    ) -> Result<ExemptTransport, MeshError> {
        let (relayed_per_id, quic_limits) = match exemption {
            RegistrationExemption::SingleMeshCoordinator => {
                (Some(COORDINATOR_RELAYED_PER_ID), QuicLimits::Mesh)
            }
            RegistrationExemption::HostedCoordinator => (
                Some(COORDINATOR_RELAYED_PER_ID),
                QuicLimits::HostedCoordinator,
            ),
            RegistrationExemption::SnapshotDoor => (None, QuicLimits::Mesh),
        };
        let recipe = BindRecipe {
            alpns: vec![exemption.alpn().to_vec()],
            admission: AdmissionHook::with_view(view),
            bind_addr,
            lan_source: lan_discovery.map(|name| LanSource::Mdns(name.to_string())),
            source_cap,
            handshake_shares: None,
            relayed_per_id,
            quic_limits,
        };
        let transport = Self::bind_recipe(secret, relay, recipe).await?;
        Ok(ExemptTransport {
            transport: Arc::new(transport),
        })
    }

    /// The bind behind [`bind`](Self::bind), which adds the [`Registrar`].
    #[allow(clippy::too_many_arguments)]
    async fn bind_at(
        secret: SecretKey,
        alpns: Vec<Vec<u8>>,
        relay: RelayMode,
        admission: AdmissionHook,
        bind_addr: BindAddr,
        lan_discovery: Option<&str>,
        source_cap: SourceCap,
        handshake_shares: Option<HandshakeShares>,
    ) -> Result<Self, MeshError> {
        let recipe = BindRecipe {
            alpns: alpns.clone(),
            admission: admission.clone(),
            bind_addr,
            lan_source: lan_discovery.map(|name| LanSource::Mdns(name.to_string())),
            source_cap,
            handshake_shares,
            relayed_per_id: handshake_shares.map(|_| SEAT_RELAYED_PER_ID),
            quic_limits: QuicLimits::Mesh,
        };
        Self::bind_recipe(secret, relay, recipe).await
    }

    /// The hosted relay's snapshot door
    /// ([`RegistrationExemption::SnapshotDoor`]), gated by `view`: bound at
    /// exactly `addr`, its one protocol, no relay and no discovery, with QUIC
    /// limits of its own, sized from `request_cap` (one
    /// bidirectional stream, no unidirectional stream, receive windows of
    /// `request_cap + 1` bytes or QUIC's largest value, no incoming
    /// datagrams, eight NAT-traversal addresses) and no port mapping. The
    /// door's peers are strangers; the
    /// limits bound the stream data one of them may send unread, not the
    /// endpoint's queue of waiting attempts (noq's defaults, not settable at
    /// iroh 1.7.0; see `door_transport_config`).
    pub async fn bind_door(
        secret: SecretKey,
        view: Arc<dyn MembershipView>,
        addr: SocketAddr,
        source_cap: SourceCap,
        request_cap: usize,
    ) -> Result<ExemptTransport, MeshError> {
        let recipe = BindRecipe {
            alpns: vec![RegistrationExemption::SnapshotDoor.alpn().to_vec()],
            admission: AdmissionHook::with_view(view),
            bind_addr: BindAddr::Exactly(addr),
            lan_source: None,
            source_cap,
            handshake_shares: None,
            relayed_per_id: None,
            quic_limits: QuicLimits::Door { request_cap },
        };
        let transport = Self::bind_recipe(secret, RelayMode::Disabled, recipe).await?;
        Ok(ExemptTransport {
            transport: Arc::new(transport),
        })
    }

    async fn bind_recipe(
        secret: SecretKey,
        relay: RelayMode,
        recipe: BindRecipe,
    ) -> Result<Self, MeshError> {
        let endpoint = Self::build_endpoint(
            secret,
            recipe.alpns.clone(),
            relay,
            recipe.admission.clone(),
            recipe.bind_addr,
            recipe.lan_source.as_ref(),
            recipe.quic_limits,
        )
        .await?;
        Ok(Self {
            endpoint: RwLock::new((endpoint, 0)),
            recipe,
            bind: BindMark::default(),
            inflight: tokio::sync::Mutex::default(),
            handshake_counts: Arc::default(),
            rebind_serial: tokio::sync::Mutex::new(()),
            handshakes_counted: Arc::default(),
            #[cfg(test)]
            handshake_deadline: INBOUND_HANDSHAKE_DEADLINE,
            #[cfg(test)]
            ended_handshake_hold: Mutex::new(ENDED_HANDSHAKE_HOLD),
            #[cfg(test)]
            handshakes_started: std::sync::atomic::AtomicUsize::new(0),
            #[cfg(test)]
            handshakes_expired: std::sync::atomic::AtomicUsize::new(0),
        })
    }

    /// How many inbound handshakes have ended other than by their deadline
    /// since this transport was bound: completed, refused by the admission
    /// hook, or failed. One by relay is left out when it completed under the
    /// id that the relay named, which the relay's own count has; so is each
    /// one the deadline ended. If the deadline falls between iroh's
    /// registering the remote and the hook's answer, what was registered
    /// stays and is in no count: one round trip inside the endpoint (read in
    /// iroh 1.7.0). A handshake is counted when `accept` drives it
    /// to its end, so the count moves only while something accepts. A rebind
    /// keeps the count.
    pub fn handshakes_counted(&self) -> u64 {
        self.handshakes_counted.load(Ordering::Relaxed)
    }

    /// What the shares of the handshake slots, then the per-source cap, say to
    /// one dial; with `Take`, its place in the counts.
    fn gate(
        &self,
        addr: &IncomingAddr,
        incoming: &Incoming,
    ) -> (Option<HandshakePlace>, SourceGate) {
        let held = self
            .handshake_counts
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .all();
        if held >= MAX_INFLIGHT_HANDSHAKES {
            return (None, SourceGate::Full);
        }
        let from = DialedFrom::of(addr, incoming.remote_addr_validated());
        let meshes = || match from {
            DialedFrom::Relayed(Some(id)) => self.recipe.admission.view.relayed_meshes(&id),
            _ => Vec::new(),
        };
        let place = HandshakePlace::take(
            &self.handshake_counts,
            from,
            self.recipe.handshake_shares,
            self.recipe.relayed_per_id,
            meshes,
        );
        match place {
            Ok(place) => (Some(place), self.recipe.source_cap.gate(incoming)),
            Err(turned_away) => (None, turned_away),
        }
    }

    /// What an ended handshake leaves: the candidate, if it was admitted, and
    /// in `held` its slot, if it keeps that ([`ENDED_HANDSHAKE_HOLD`]).
    fn settle(&self, ended: EndedHandshake, held: &mut VecDeque<HeldSlot>) -> Option<Candidate> {
        let EndedHandshake {
            outcome,
            relay_named,
            mut place,
            source,
        } = ended;
        let let_in = relay_named.map(|id| LetIn {
            machine: *id.as_bytes(),
            meshes: place
                .as_mut()
                .map(|place| std::mem::take(&mut place.let_in_by))
                .unwrap_or_default(),
        });
        let completed_as = match &outcome {
            Ok(Ok(conn)) => Some(conn.remote_id()),
            _ => None,
        };
        let is_member = |id: &MeshId| self.recipe.admission.view.is_member(id);
        if !slot_comes_back_at_once(relay_named, completed_as, is_member) {
            held.push_back(HeldSlot {
                until: Instant::now() + self.ended_handshake_hold(),
                _place: place,
                _source: source.clone(),
            });
        }
        match outcome {
            Ok(Ok(conn)) => return Some(self.candidate(conn, source, let_in)),
            // An intended H1 rejection and a systemic failure (ALPN
            // mismatch, clock skew rejecting every member) look the
            // same to a silent loop — keep the error visible.
            Ok(Err(e)) => tracing::debug!(
                error = %e,
                "mesh inbound handshake failed (admission reject or transport error)"
            ),
            Err(e) => {
                #[cfg(test)]
                self.handshakes_expired.fetch_add(1, Ordering::Relaxed);
                tracing::debug!(
                    error = %e,
                    "mesh inbound handshake failed (its deadline elapsed)"
                )
            }
        }
        None
    }

    #[cfg(test)]
    fn handshake_deadline(&self) -> Duration {
        self.handshake_deadline
    }

    #[cfg(not(test))]
    fn handshake_deadline(&self) -> Duration {
        INBOUND_HANDSHAKE_DEADLINE
    }

    #[cfg(test)]
    fn ended_handshake_hold(&self) -> Duration {
        *self.ended_handshake_hold.lock().unwrap()
    }

    #[cfg(not(test))]
    fn ended_handshake_hold(&self) -> Duration {
        ENDED_HANDSHAKE_HOLD
    }

    /// The one endpoint constructor — `bind` and `rebind` MUST produce
    /// identically configured endpoints (same preset, same hook, same
    /// discovery posture) or a rebind would be a silent posture change.
    async fn build_endpoint(
        secret: SecretKey,
        alpns: Vec<Vec<u8>>,
        relay: RelayMode,
        admission: AdmissionHook,
        bind_addr: BindAddr,
        lan_source: Option<&LanSource>,
        quic_limits: QuicLimits,
    ) -> Result<Endpoint, MeshError> {
        // The hook is bound to this key's id: the keyless rule's local half.
        // A rebind passes the same key, so the successor answers identically.
        let id = secret.public();
        let local = *id.as_bytes();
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
            .hooks(admission.for_endpoint(local))
            .transport_config(quic_limits.config());
        if let QuicLimits::Door { .. } = quic_limits {
            builder = builder.portmapper_config(iroh::endpoint::PortmapperConfig::Disabled);
        }
        if let Some(source) = lan_source {
            let lookup = source
                .start(id)
                .map_err(|e| MeshError::Bind(format!("LAN discovery: {e}")))?;
            builder = builder.address_lookup(DirectAddrsOnly(lookup));
        }
        match bind_addr {
            BindAddr::Default => {}
            // Replaces only the IPv4 default: iroh's IPv6 `[::]` bind is left
            // as it is (today's behaviour, unchanged here).
            BindAddr::LoopbackOnly => {
                builder = builder
                    .bind_addr((Ipv4Addr::LOCALHOST, 0))
                    .map_err(|e| MeshError::Bind(format!("bind_addr: {e}")))?;
            }
            // Exactly this socket: both of iroh's default sockets (`0.0.0.0`
            // and `[::]`) are dropped first.
            BindAddr::Exactly(addr) => {
                builder = builder
                    .clear_ip_transports()
                    .bind_addr(addr)
                    .map_err(|e| MeshError::Bind(format!("bind_addr: {e}")))?;
            }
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
            self.recipe.bind_addr,
            self.recipe.lan_source.as_ref(),
            self.recipe.quic_limits,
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

    /// The underlying iroh endpoint, for the `spikes/` binaries that drive raw
    /// iroh beside the seam. It accepts and dials with no [`Candidate`], so it
    /// would bypass registration: the `raw-endpoint` feature holds it, and no
    /// workspace crate enables that.
    /// A clone of the CURRENT endpoint (an Arc-backed handle): a
    /// [`rebind`](Self::rebind) replaces the inner endpoint, so a held return
    /// value can go stale — re-call rather than retain.
    /// Its connections keep the limits that a mesh endpoint binds with, one stream
    /// and 64 KiB: only the seam raises them.
    #[cfg(feature = "raw-endpoint")]
    pub fn endpoint(&self) -> Endpoint {
        self.current()
    }

    /// Close the current endpoint and wait for its close to reach its peers.
    /// The library bounds no part of that wait.
    pub async fn close(&self) {
        self.current().close().await;
    }

    /// Whether the current endpoint has closed.
    pub fn is_closed(&self) -> bool {
        self.current().is_closed()
    }

    /// The direct addresses the current endpoint advertises to its peers.
    pub fn advertised_addrs(&self) -> Vec<SocketAddr> {
        self.current().addr().ip_addrs().copied().collect()
    }

    /// What the current endpoint holds about `peer`: its addresses, by usage.
    pub async fn remote_info(&self, peer: MeshId) -> Option<iroh::endpoint::RemoteInfo> {
        let id = iroh::PublicKey::from_bytes(&peer).ok()?;
        self.current().remote_info(id).await
    }

    /// Dial `peer` with its home-relay URL as the addressing hint
    /// (byzantion/1.3, a recorded M1.3 deviation): iroh requires SOME
    /// addressing information on a dial — under the `Minimal` preset there is
    /// no discovery, so a peer beyond direct `hints` is reachable only when
    /// the `EndpointAddr` carries its relay. Inherent rather than on
    /// [`MeshTransport`] deliberately: a relay URL is an iroh-shaped concept
    /// and the trait stays transport-neutral (the m11 spike reached this via
    /// the raw `endpoint()` escape hatch, which cannot re-enter the seam).
    /// This adds addressing, never authority — admission still gates
    /// symmetrically at `after_handshake`.
    pub async fn dial_with_relay(
        &self,
        peer: MeshId,
        relay_url: &str,
        hints: &[SocketAddr],
        alpn: &[u8],
    ) -> Result<Candidate, MeshError> {
        let conn = self.connect(peer, Some(relay_url), hints, alpn).await?;
        Ok(self.dialed(conn))
    }

    /// Dial `peer` for coordination: the one dial whose connection is usable
    /// at once (coordinator-roles part 1, J1). An outgoing coordinator client
    /// is never registered (it runs its own membership check before every
    /// request), and a keyless member may be dialed for this protocol, so the
    /// route has [`COORD_ALPN`] built in and takes no protocol:
    ///
    /// ```compile_fail,E0061
    /// # async fn send(seat: proxenos_ipc::IrohTransport) {
    /// let _ = seat.dial_coordination([0; 32], None, &[], b"alpn").await;
    /// # }
    /// ```
    pub async fn dial_coordination(
        &self,
        peer: MeshId,
        relay_url: Option<&str>,
        hints: &[SocketAddr],
    ) -> Result<Box<dyn MeshConn>, MeshError> {
        let conn = self.connect(peer, relay_url, hints, COORD_ALPN).await?;
        Ok(Box::new(IrohConn { conn }))
    }

    /// Dial `peer` with no registration: for a test that plays the peer and
    /// sends by hand.
    #[cfg(any(test, feature = "test-seams"))]
    pub async fn dial_for_test(
        &self,
        peer: MeshId,
        hints: &[SocketAddr],
        alpn: &[u8],
    ) -> Result<Arc<dyn MeshConn>, MeshError> {
        Ok(self.dial(peer, hints, alpn).await?.into_conn_for_test())
    }

    /// The one connect behind every dial.
    async fn connect(
        &self,
        peer: MeshId,
        relay_url: Option<&str>,
        hints: &[SocketAddr],
        alpn: &[u8],
    ) -> Result<Connection, MeshError> {
        let id = iroh::PublicKey::from_bytes(&peer)
            .map_err(|e| MeshError::Dial(format!("bad peer id: {e}")))?;
        let mut addr = EndpointAddr::new(id);
        if let Some(relay_url) = relay_url {
            let url: RelayUrl = relay_url
                .parse()
                .map_err(|e| MeshError::Dial(format!("bad relay url {relay_url:?}: {e}")))?;
            addr = addr.with_relay_url(url);
        }
        for hint in hints {
            addr = addr.with_ip_addr(*hint);
        }
        let conn = self
            .current()
            .connect(addr, alpn)
            .await
            .map_err(|e| dial_error(&e))?;
        self.recipe.quic_limits.raise_for(&conn);
        Ok(conn)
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
    ) -> Result<Candidate, MeshError> {
        let conn = self.connect(peer, None, hints, alpn).await?;
        Ok(self.dialed(conn))
    }

    async fn accept(&self) -> Result<Candidate, MeshError> {
        // A peer rejected by the AdmissionHook errors during establishment and
        // never yields a Connection — its failure is logged and skipped (H1:
        // the rejected peer cannot reach the application layer). Handshakes
        // are driven CONCURRENTLY (bounded by MAX_INFLIGHT_HANDSHAKES): a
        // stalled or slow peer cannot head-of-line-block admissions, because
        // the next incoming is polled while earlier ones are still shaking,
        // and each handshake that has not completed by its deadline fails.
        // Dropping the abandoned future closes the connection. `settle` says
        // when an ended handshake's slot comes back.
        let mut inflight = self.inflight.lock().await;
        let Inflight {
            handshakes: inflight,
            held,
            full_line_at,
            over_share,
            no_room,
        } = &mut *inflight;
        let (mut endpoint, mut generation) = self.current_with_generation();
        loop {
            let now = Instant::now();
            while held.front().is_some_and(|slot| slot.until <= now) {
                held.pop_front();
            }
            let next_back = held.front().map(|slot| slot.until);
            tokio::select! {
                () = tokio::time::sleep_until(next_back.unwrap_or(now).into()), if next_back.is_some() => {}
                maybe = endpoint.accept() => {
                    match maybe {
                        Some(incoming) => {
                            // The order is safe: the check leaves a non-member's
                            // relayed dial before the share of its id is asked, and
                            // the cap and a seat's shares by address turn away only
                            // direct dials (pinned by agora's
                            // `a_relayed_coordinator_connection_is_not_counted_and_a_direct_one_is`
                            // and by `a_seats_shares_by_source` here).
                            let addr = incoming.remote_addr();
                            match early_admission(&addr, &self.recipe.admission) {
                                Early::Ignore => {
                                    // The URL is this seat's own relay; no peer
                                    // id or peer-chosen byte is logged.
                                    if let IncomingAddr::Relay { url, .. } = &addr {
                                        tracing::debug!(
                                            relay = %url,
                                            "mesh inbound relay dial from a non-member left unanswered"
                                        );
                                    }
                                    // `ignore`, not `refuse`: a refusal is a reply,
                                    // which would tell the dialer the seat is up.
                                    incoming.ignore();
                                }
                                Early::NoRoom => {
                                    incoming.ignore();
                                    if let Some(count) = no_room.one_more() {
                                        // A count only: no peer id.
                                        warn_on_slots!(
                                            self.recipe.handshake_shares.is_some(),
                                            count,
                                            "dials left unanswered: their endpoint, their mesh or this relay has too many closed sessions that still count"
                                        );
                                    }
                                }
                                Early::Handshake => match self.gate(&addr, &incoming) {
                                    (place, SourceGate::Take(source)) => {
                                        #[cfg(test)]
                                        self.handshakes_started.fetch_add(1, Ordering::Relaxed);
                                        let relay_named = match &addr {
                                            IncomingAddr::Relay { endpoint_id, .. } => {
                                                Some(*endpoint_id)
                                            }
                                            _ => None,
                                        };
                                        let seat = self.recipe.handshake_shares.is_some();
                                        let deadline = if seat && relay_named.is_some() {
                                            SEAT_RELAYED_HANDSHAKE_DEADLINE
                                        } else {
                                            self.handshake_deadline()
                                        };
                                        let handshake = tokio::time::timeout(
                                            deadline,
                                            incoming.into_future(),
                                        );
                                        let counted = self.handshakes_counted.clone();
                                        inflight.push(Box::pin(async move {
                                            let outcome = handshake.await;
                                            // `Err` here is the deadline's expiry.
                                            if let Ok(ended) = &outcome {
                                                let completed_as =
                                                    ended.as_ref().ok().map(|conn| conn.remote_id());
                                                if counts_apart(relay_named, completed_as) {
                                                    counted.fetch_add(1, Ordering::Relaxed);
                                                }
                                            }
                                            EndedHandshake {
                                                outcome,
                                                relay_named,
                                                place,
                                                source,
                                            }
                                        }));
                                        let now = Instant::now();
                                        let (unproven, proven, relayed) = {
                                            let counts = self
                                                .handshake_counts
                                                .lock()
                                                .unwrap_or_else(PoisonError::into_inner);
                                            (
                                                counts.unproven,
                                                counts.proven.values().sum::<usize>(),
                                                counts.relayed.values().sum::<usize>(),
                                            )
                                        };
                                        let every_slot =
                                            inflight.len() + held.len() == MAX_INFLIGHT_HANDSHAKES;
                                        let direct_part = self.recipe.relayed_per_id.is_some()
                                            && unproven + proven == MAX_DIRECT_HANDSHAKES;
                                        if (every_slot || direct_part)
                                            && full_slots_line_due(*full_line_at, now)
                                        {
                                            *full_line_at = Some(now);
                                            // Counts only: no address and no peer id.
                                            if every_slot {
                                                warn_on_slots!(
                                                    seat,
                                                    unproven,
                                                    proven,
                                                    relayed,
                                                    "every inbound mesh handshake slot is held; new connections are left unanswered until one frees"
                                                );
                                            } else {
                                                warn_on_slots!(
                                                    seat,
                                                    unproven,
                                                    proven,
                                                    relayed,
                                                    "every inbound mesh handshake slot for direct connections is held; new direct connections are left unanswered until one frees"
                                                );
                                            }
                                        }
                                    }
                                    (_, SourceGate::Retry) => {
                                        self.recipe.source_cap.inner.retried.fetch_add(1, Ordering::Relaxed);
                                        tracing::debug!("mesh inbound dial asked to prove its address");
                                        if let Err(e) = incoming.retry() {
                                            tracing::debug!(error = %e, "mesh inbound retry failed");
                                        }
                                    }
                                    (_, SourceGate::Refuse) => {
                                        self.recipe.source_cap.inner.refused.fetch_add(1, Ordering::Relaxed);
                                        tracing::debug!("mesh inbound dial refused: its source is at its limit");
                                        incoming.refuse();
                                    }
                                    (_, SourceGate::Full) => {
                                        tracing::debug!("mesh inbound dial left unanswered: every handshake slot is held");
                                        incoming.ignore();
                                    }
                                    (_, SourceGate::DirectFull) => {
                                        tracing::debug!("mesh inbound dial left unanswered: every handshake slot for direct dials is held");
                                        incoming.ignore();
                                    }
                                    (_, SourceGate::LeaveUnanswered) => {
                                        incoming.ignore();
                                        if let Some(count) = over_share.one_more() {
                                            // A count only: no peer id.
                                            warn_on_slots!(
                                                self.recipe.handshake_shares.is_some(),
                                                count,
                                                "relayed dials left unanswered: their endpoint or their mesh already holds its share of the handshake slots"
                                            );
                                        }
                                    }
                                },
                            }
                        }
                        None => {
                            // Endpoint closed: drain what's already
                            // handshaking, then either follow a rebind's
                            // successor endpoint (byzantion/10.5a — the swap
                            // is invisible to accept-loop callers, whose
                            // "accept() only errs when the endpoint closed"
                            // invariant must keep meaning THE TRANSPORT) or
                            // report closure.
                            while let Some(ended) = inflight.next().await {
                                if let Some(candidate) = self.settle(ended, held) {
                                    return Ok(candidate);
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
                Some(ended) = inflight.next() => {
                    if let Some(candidate) = self.settle(ended, held) {
                        return Ok(candidate);
                    }
                }
            }
        }
    }
}

/// An iroh connection behind the [`MeshConn`] seam.
pub struct IrohConn {
    conn: Connection,
}

impl IrohTransport {
    fn candidate(
        &self,
        conn: Connection,
        slot: Option<Arc<SourceSlot>>,
        let_in: Option<LetIn>,
    ) -> Candidate {
        self.recipe.quic_limits.raise_for(&conn);
        Candidate {
            arrival: Some(Arrival {
                remains: ConnRemains(conn.weak_handle()),
                let_in,
            }),
            conn: Arc::new(IrohConn::admitted(conn, slot)),
            side: ConnSide::Incoming,
            bind: self.bind.clone(),
        }
    }

    fn dialed(&self, conn: Connection) -> Candidate {
        Candidate {
            conn: Arc::new(IrohConn { conn }),
            side: ConnSide::Outgoing,
            bind: self.bind.clone(),
            arrival: None,
        }
    }
}

impl IrohConn {
    /// An accepted connection. It lets go of its source's share when the
    /// CONNECTION closes, watched through a weak handle, so neither a
    /// held application handle nor the watch keeps it alive.
    fn admitted(conn: Connection, slot: Option<Arc<SourceSlot>>) -> Self {
        if let Some(slot) = slot {
            let closed = conn.weak_handle().closed();
            tokio::spawn(async move {
                let _ = closed.await;
                drop(slot);
            });
        }
        Self { conn }
    }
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
    use iroh::endpoint::{RecvStream, SendStream};
    use proxenos_mesh_cert::{AuthorizedSet, MeshRoot, VerifierPolicy};
    use proxenos_proto::ipc::PingResponse;
    use std::sync::atomic::AtomicUsize;
    use std::time::Duration;

    const ALPN: &[u8] = b"proxenos-mesh-test/0";
    /// The real clock: the single-mesh hook judges a member at the wall
    /// clock (`future/0120`), so a set these tests gate on must be built, and
    /// its certs dated, at that same clock.
    fn now() -> u64 {
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_secs()
    }

    fn random_secret() -> SecretKey {
        let mut seed = [0u8; 32];
        rand_core::RngCore::fill_bytes(&mut rand_core::OsRng, &mut seed);
        SecretKey::from_bytes(&seed)
    }

    /// A view that admits exactly one id.
    #[derive(Debug)]
    struct AdmitsOnly(MeshId);

    impl MembershipView for AdmitsOnly {
        fn is_member(&self, id: &MeshId) -> bool {
            self.admits(id)
        }

        fn admits(&self, id: &MeshId) -> bool {
            *id == self.0
        }

        fn relayed_meshes(&self, _: &MeshId) -> Vec<[u8; 32]> {
            Vec::new()
        }

        fn has_room(&self, _: Option<&MeshId>) -> bool {
            true
        }

        fn keyless_answer(&self, _: &MeshId, _: &[u8], _: ConnSide, _: &MeshId) -> KeylessAnswer {
            KeylessAnswer::Exempt
        }
    }

    /// future/0120: the single-mesh view judges membership at the wall clock.
    /// The set is built a day before a cert lapsed (so the install admitted
    /// it and `contains` still does); the hook refuses it now, on the ONE
    /// decision both `after_handshake` sides and `early_admission` ask.
    #[test]
    fn the_single_mesh_view_refuses_a_member_whose_cert_lapsed_after_the_install() {
        let (lapsed, live) = (
            *random_secret().public().as_bytes(),
            *random_secret().public().as_bytes(),
        );
        let mut lapsed_cert = member_payload(lapsed, "00000000-0000-4000-8000-0000000000da");
        lapsed_cert.not_after_unix = now() - 86_400;
        let root = MeshRoot::generate();
        let certs = vec![
            root.mint(lapsed_cert).unwrap(),
            root.mint(member_payload(live, "00000000-0000-4000-8000-0000000000db"))
                .unwrap(),
        ];
        let set = AuthorizedSet::from_snapshot(
            &root.sign_snapshot(1, &certs, &[]).unwrap(),
            &root.root_public_sec1(),
            now() - 2 * 86_400,
            VerifierPolicy::AllowDevSoftware,
        )
        .unwrap();
        assert!(set.contains(&lapsed), "the rig: the install admitted it");
        let view = RwLock::new(set);
        assert!(!view.admits(&lapsed), "a lapsed member is refused");
        assert!(view.admits(&live), "an in-window member is admitted");
        assert!(view.is_member(&live) && !view.is_member(&lapsed));
        let hook = AdmissionHook::new(Arc::new(view));
        assert!(hook.refuses_non_member(&lapsed));
        assert!(!hook.refuses_non_member(&live));
    }

    /// The pre-handshake decision (owed release-readiness/t8/11), row by row:
    /// only a relay-attributed id the hook refuses is left unanswered, a
    /// poisoned set refuses there as it does at the hook, and a direct dial
    /// always goes to the handshake, even when the hook would refuse everyone.
    /// It pins the decision only. The one `ignore()` call in the accept loop is
    /// observed by the agora `coord` suite's relay non-member test, not here;
    /// so is the handshake slot it never takes. A custom-transport row is not
    /// built: `iroh_base::CustomAddr` is not re-exported by iroh, and that
    /// variant falls to the same `_` arm as the `Ip` rows.
    #[test]
    fn early_admission_leaves_only_a_relay_attributed_non_member_unanswered() {
        let member = random_secret().public();
        let stranger = random_secret().public();
        let admits_member = AdmissionHook::with_view(Arc::new(AdmitsOnly(*member.as_bytes())));
        let admits_nobody = AdmissionHook::new(Arc::new(RwLock::new(AuthorizedSet::default())));
        let poisoned = Arc::new(RwLock::new(AuthorizedSet::default()));
        let writer = poisoned.clone();
        let _ = std::thread::spawn(move || {
            let _held = writer.write().unwrap();
            panic!("poisons the set on purpose");
        })
        .join();
        assert!(poisoned.is_poisoned(), "the rig must poison the set");
        let poisoned = AdmissionHook::new(poisoned);

        let full = Room::new(*member.as_bytes(), false);
        let full = AdmissionHook::with_view(full);

        let url: RelayUrl = "https://relay.example.test".parse().unwrap();
        let relay = |endpoint_id| IncomingAddr::Relay {
            url: url.clone(),
            endpoint_id,
        };
        let ip = IncomingAddr::Ip("127.0.0.1:4433".parse().unwrap());

        let rows = [
            (
                "relay, member, no room",
                relay(member),
                &full,
                Early::NoRoom,
            ),
            (
                "relay, non-member, no room",
                relay(stranger),
                &full,
                Early::Ignore,
            ),
            ("ip, no room", ip.clone(), &full, Early::NoRoom),
            (
                "relay, member",
                relay(member),
                &admits_member,
                Early::Handshake,
            ),
            (
                "relay, non-member",
                relay(stranger),
                &admits_member,
                Early::Ignore,
            ),
            (
                "relay, poisoned set",
                relay(member),
                &poisoned,
                Early::Ignore,
            ),
            (
                "ip, hook admits nobody",
                ip.clone(),
                &admits_nobody,
                Early::Handshake,
            ),
            ("ip, poisoned set", ip, &poisoned, Early::Handshake),
        ];
        for (row, addr, hook, want) in rows {
            assert_eq!(early_admission(&addr, hook), want, "{row}");
        }
    }

    /// A view that admits one endpoint, and has room when the test says so.
    #[derive(Debug)]
    struct Room {
        admits: AdmitsOnly,
        has_room: std::sync::atomic::AtomicBool,
        asked: Mutex<Vec<Option<MeshId>>>,
    }

    impl Room {
        fn new(member: MeshId, has_room: bool) -> Arc<Self> {
            Arc::new(Self {
                admits: AdmitsOnly(member),
                has_room: has_room.into(),
                asked: Mutex::default(),
            })
        }
    }

    impl MembershipView for Room {
        fn admits(&self, id: &MeshId) -> bool {
            self.admits.admits(id)
        }

        fn is_member(&self, id: &MeshId) -> bool {
            self.admits.is_member(id)
        }

        fn relayed_meshes(&self, id: &MeshId) -> Vec<[u8; 32]> {
            self.admits.relayed_meshes(id)
        }

        fn has_room(&self, relay_named: Option<&MeshId>) -> bool {
            self.asked.lock().unwrap().push(relay_named.copied());
            self.has_room.load(Ordering::Relaxed)
        }

        fn keyless_answer(&self, _: &MeshId, _: &[u8], _: ConnSide, _: &MeshId) -> KeylessAnswer {
            KeylessAnswer::Exempt
        }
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

    /// Only the transport's own close with alert 120 is a refused protocol. The
    /// number alone is not: an application close may carry it too.
    #[test]
    fn only_the_transports_alert_120_reads_as_a_refused_protocol() {
        use iroh::endpoint::{ApplicationClose, TransportError, TransportErrorCode, VarInt};
        let alert = |n: u8| {
            let error = TransportError::new(TransportErrorCode::crypto(n), "words".into());
            ConnectionError::ConnectionClosed(error.into())
        };
        let application = |n: u32| {
            ConnectionError::ApplicationClosed(ApplicationClose {
                error_code: VarInt::from_u32(n),
                reason: Default::default(),
            })
        };
        let rows = [
            ("alert 120", alert(120), true),
            ("alert 42, a bad certificate", alert(42), false),
            ("an application close, 0x178", application(0x178), false),
            ("an application close, 120", application(120), false),
            ("the admission refusal", application(1), false),
            ("a timeout", ConnectionError::TimedOut, false),
            ("a reset", ConnectionError::Reset, false),
        ];
        for (row, lost, refused) in rows {
            let connecting = ConnectingError::from(lost.clone());
            for error in [ConnectError::from(connecting), ConnectError::from(lost)] {
                let ours = dial_error(&error);
                assert_eq!(
                    matches!(ours, MeshError::ProtocolRefused),
                    refused,
                    "{row}: {ours}"
                );
                let words = if refused {
                    "mesh dial: the peer does not offer this protocol".to_string()
                } else {
                    format!("mesh dial: {error}")
                };
                assert_eq!(ours.to_string(), words, "{row}");
            }
        }
    }

    /// A seat that does not offer the protocol says so, to a member and to a
    /// stranger alike, on both ways to dial; a protocol it offers connects the
    /// member. The relay named here does not exist: the hint alone is used.
    #[tokio::test]
    async fn a_protocol_the_peer_does_not_offer_is_an_answer_of_its_own() {
        const OTHER: &[u8] = b"proxenos-mesh-test/other";
        let d = Duration::from_secs(10);
        let member = random_secret();
        let (seat, _registrar) = IrohTransport::bind_local(
            random_secret(),
            vec![ALPN.to_vec()],
            AdmissionHook::with_view(Arc::new(AdmitsOnly(*member.public().as_bytes()))),
        )
        .await
        .unwrap();
        let (seat_id, hints) = (seat.local_id(), seat.bound_sockets());
        let accepting = tokio::spawn(async move {
            let mut held = Vec::new();
            while let Ok(candidate) = seat.accept().await {
                held.push(candidate);
            }
        });
        for (who, secret) in [("member", member), ("stranger", random_secret())] {
            // The dialer's own gate lets it dial the seat.
            let (dialer, _registrar) = IrohTransport::bind_local(
                secret,
                vec![ALPN.to_vec()],
                AdmissionHook::with_view(Arc::new(AdmitsOnly(seat_id))),
            )
            .await
            .unwrap();
            let plain = tokio::time::timeout(d, dialer.dial(seat_id, &hints, OTHER))
                .await
                .expect("an answer");
            let relayed = tokio::time::timeout(
                d,
                dialer.dial_with_relay(seat_id, "https://relay.invalid", &hints, OTHER),
            )
            .await
            .expect("an answer");
            for (way, answer) in [("dial", plain), ("dial_with_relay", relayed)] {
                assert!(
                    matches!(answer, Err(MeshError::ProtocolRefused)),
                    "{who}, {way}: {:?}",
                    answer.err()
                );
            }
            if who == "member" {
                let offered = tokio::time::timeout(d, dialer.dial(seat_id, &hints, ALPN))
                    .await
                    .expect("an answer");
                assert!(offered.is_ok(), "{:?}", offered.err());
            }
        }
        accepting.abort();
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
            sandbox_unavailable_reason: None,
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
        let conn = tokio::time::timeout(d, t.dial_for_test(peer, hints, ALPN))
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
            sandbox_unavailable_reason: None,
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
            not_after_unix: now() + 30 * 86_400,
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
            now(),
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
        .unwrap()
        .0;
        let b =
            IrohTransport::bind_local(sk_b, vec![ALPN.to_vec()], AdmissionHook::new(authorized))
                .await
                .unwrap()
                .0;
        let c = raw_stranger_endpoint(sk_c).await;

        let a_id = a.local_id();
        let a_hints = a.bound_sockets();
        assert!(!a_hints.is_empty());

        // Server: accept ONE admitted connection, echo one frame through the
        // real proxd Connection, report who it was. After echoing, drain until
        // the client closes — dropping the QUIC send-half un-drained would
        // RESET the stream and could discard the not-yet-acked echo.
        let server = tokio::spawn(async move {
            let conn = a.accept().await.unwrap().conn;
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

    /// The key exchange group rustls agreed for one end of a connection, read
    /// from its handshake record. Every way of not reading one fails the test
    /// by name: none of them is "no group".
    fn negotiated_group(conn: &iroh::endpoint::Connection, end: &str) -> noq::rustls::NamedGroup {
        let data = conn
            .handshake_data()
            .unwrap_or_else(|| panic!("{end}: an established connection has no handshake data"));
        let data = data
            .downcast::<noq::crypto::rustls::HandshakeData>()
            .unwrap_or_else(|_| {
                panic!("{end}: handshake data is not noq's rustls HandshakeData (a second noq in the lock?)")
            });
        data.negotiated_key_exchange_group
            .unwrap_or_else(|| panic!("{end}: a completed handshake names no key exchange group"))
    }

    /// Two members bound by proxd's one endpoint constructor agree on the
    /// post-quantum hybrid X25519MLKEM768 (iroh 1.7's default provider),
    /// read on BOTH ends of a real loopback handshake. An endpoint built on a
    /// provider without the hybrid agrees on X25519 and fails this.
    #[tokio::test]
    async fn mesh_handshake_negotiates_post_quantum_hybrid() {
        let (sk_a, sk_b) = (random_secret(), random_secret());
        let (id_a, id_b) = (*sk_a.public().as_bytes(), *sk_b.public().as_bytes());
        let root = MeshRoot::generate();
        let certs = vec![
            root.mint(member_payload(id_a, "00000000-0000-4000-8000-0000000000ea"))
                .unwrap(),
            root.mint(member_payload(id_b, "00000000-0000-4000-8000-0000000000eb"))
                .unwrap(),
        ];
        let snapshot = root.sign_snapshot(1, &certs, &[]).expect("sign snapshot");
        let set = AuthorizedSet::from_snapshot(
            &snapshot,
            &root.root_public_sec1(),
            now(),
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
        .unwrap()
        .0;
        let b =
            IrohTransport::bind_local(sk_b, vec![ALPN.to_vec()], AdmissionHook::new(authorized))
                .await
                .unwrap()
                .0;

        let mut addr = EndpointAddr::new(iroh::PublicKey::from_bytes(&a.local_id()).unwrap());
        for hint in a.bound_sockets() {
            addr = addr.with_ip_addr(hint);
        }
        let (a_end, b_end) = (a.current(), b.current());
        let d = Duration::from_secs(10);
        let (dialed, accepted) = tokio::join!(
            tokio::time::timeout(d, b_end.connect(addr, ALPN)),
            tokio::time::timeout(d, async { a_end.accept().await.unwrap().await }),
        );
        let dialed = dialed.expect("dial timed out").expect("dial");
        let accepted = accepted.expect("accept timed out").expect("accept");

        let hybrid = noq::rustls::NamedGroup::X25519MLKEM768;
        assert_eq!(negotiated_group(&dialed, "dialer"), hybrid, "dialer");
        assert_eq!(negotiated_group(&accepted, "acceptor"), hybrid, "acceptor");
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
            now(),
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
        .unwrap()
        .0;
        let b =
            IrohTransport::bind_local(sk_b, vec![ALPN.to_vec()], AdmissionHook::new(authorized))
                .await
                .unwrap()
                .0;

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
            let conn = a.accept().await.unwrap().conn;
            conn.close(2, b"revoked");
            // The local close is attributed as Local, not Peer.
            let cause = tokio::time::timeout(d, conn.closed()).await.unwrap();
            let _ = done_rx.await;
            cause
        });

        let conn = tokio::time::timeout(d, b.dial_for_test(a_id, &a_hints, ALPN))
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
            now(),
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
        .unwrap()
        .0;
        let b =
            IrohTransport::bind_local(sk_b, vec![ALPN.to_vec()], AdmissionHook::new(authorized))
                .await
                .unwrap()
                .0;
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
            let conn = a.accept().await.unwrap().conn;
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

        let conn = tokio::time::timeout(d, b.dial_for_test(a_id, &a_hints, ALPN))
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
                .unwrap()
                .0;
        let b = IrohTransport::bind_local(sk_b, vec![ALPN.to_vec()], AdmissionHook::new(empty))
            .await
            .unwrap()
            .0;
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
        .unwrap()
        .0;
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
        .unwrap()
        .0;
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
        .unwrap()
        .0;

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

    /// H1 at the seam: a candidate says who it is and has to be promoted by
    /// the registrar its own bind returned. Another bind's registrar gets
    /// nothing from it. The promoted connection carries streams. A rebind
    /// replaces the endpoint and keeps the registrar good.
    #[tokio::test]
    async fn only_its_own_binds_registrar_promotes_a_candidate() {
        use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
        let (sk_a, sk_b) = (random_secret(), random_secret());
        let (id_a, id_b) = (id_of(&sk_a), id_of(&sk_b));
        let set = rule_set(&[(id_a, true), (id_b, true)]);
        let bind = |sk| {
            IrohTransport::bind_local(sk, vec![ALPN.to_vec()], AdmissionHook::new(set.clone()))
        };
        let (a, registrar) = bind(sk_a).await.unwrap();
        let (b, foreign) = bind(sk_b).await.unwrap();
        let d = Duration::from_secs(10);
        for rebound in [false, true] {
            if rebound {
                a.rebind(RelayMode::Disabled).await.unwrap();
            }
            let hints = a.bound_sockets();
            let (dialed, candidate) = tokio::time::timeout(d, async {
                tokio::join!(b.dial_for_test(id_a, &hints, ALPN), a.accept())
            })
            .await
            .expect("the pair connects");
            let (dialed, candidate) = (dialed.unwrap(), candidate.unwrap());
            assert_eq!(candidate.peer_id(), id_b);
            assert_eq!(candidate.alpn(), ALPN);
            assert_eq!(candidate.side(), ConnSide::Incoming);

            assert!(
                foreign.promote(&candidate).is_none(),
                "rebound {rebound}: another bind's registrar promoted it"
            );
            let conn = registrar
                .promote(&candidate)
                .unwrap_or_else(|| panic!("rebound {rebound}: its own registrar refused it"));
            let mut sent = dialed.open_stream().await.unwrap();
            sent.write_all(b"x").await.unwrap();
            sent.flush().await.unwrap();
            let mut got = [0u8; 1];
            tokio::time::timeout(d, async {
                conn.accept_stream()
                    .await
                    .unwrap()
                    .read_exact(&mut got)
                    .await
                    .unwrap();
            })
            .await
            .expect("the byte arrives");
            assert_eq!(&got, b"x");
        }
    }

    /// A candidate nobody promotes does not stay open at its peer: refused, it
    /// closes with the reason it was given; dropped with no decision, it
    /// closes too, well inside the 30-second idle timeout.
    #[tokio::test]
    async fn an_unpromoted_candidate_closes_at_its_peer() {
        let (sk_a, sk_b) = (random_secret(), random_secret());
        let (id_a, id_b) = (id_of(&sk_a), id_of(&sk_b));
        let set = rule_set(&[(id_a, true), (id_b, true)]);
        let bind = |sk| {
            IrohTransport::bind_local(sk, vec![ALPN.to_vec()], AdmissionHook::new(set.clone()))
        };
        let (a, _registrar) = bind(sk_a).await.unwrap();
        let (b, _) = bind(sk_b).await.unwrap();
        let hints = a.bound_sockets();
        let d = Duration::from_secs(10);
        for refused in [true, false] {
            let (dialed, candidate) = tokio::time::timeout(d, async {
                tokio::join!(b.dial_for_test(id_a, &hints, ALPN), a.accept())
            })
            .await
            .expect("the pair connects");
            let (dialed, candidate) = (dialed.unwrap(), candidate.unwrap());
            let want = if refused {
                candidate.close(7, b"no");
                (7, b"no".to_vec())
            } else {
                (0, vec![])
            };
            drop(candidate);
            let cause = tokio::time::timeout(d, dialed.closed())
                .await
                .unwrap_or_else(|_| panic!("refused {refused}: still open at its peer"));
            let (code, reason) = want;
            assert_eq!(
                cause,
                CloseCause::Peer { code, reason },
                "refused {refused}"
            );
        }
    }

    /// An exempt endpoint offers its exemption's one protocol and no other, and
    /// what it accepts is usable with no registrar. Any other protocol, a
    /// seat's stoa among those dialed here, is refused at the handshake.
    #[tokio::test]
    async fn an_exempt_endpoint_offers_only_its_own_protocol() {
        use RegistrationExemption as E;
        let d = Duration::from_secs(10);
        for (exemption, own) in [
            (E::SingleMeshCoordinator, b"proxenos/coord/1".as_slice()),
            (E::HostedCoordinator, b"proxenos/coord/1"),
            (E::SnapshotDoor, b"proxenos/submit/1"),
        ] {
            let exempt = IrohTransport::bind_exempt(
                exemption,
                random_secret(),
                RelayMode::Disabled,
                Arc::new(CountingView::default()),
                BindAddr::LoopbackOnly,
                None,
                SourceCap::off(),
            )
            .await
            .unwrap();
            let id = iroh::PublicKey::from_bytes(&exempt.transport().local_id()).unwrap();
            let mut addr = EndpointAddr::new(id);
            for hint in exempt.transport().bound_sockets() {
                addr = addr.with_ip_addr(hint);
            }
            let accepting = exempt.clone();
            let accepted = tokio::spawn(async move { accepting.accept().await.unwrap() });
            let client = raw_stranger_endpoint(random_secret()).await;
            for other in [COORD_ALPN, SUBMIT_ALPN, b"proxenos/stoa/1", ALPN] {
                if other != own {
                    let dial = tokio::time::timeout(d, client.connect(addr.clone(), other)).await;
                    assert!(
                        matches!(dial, Ok(Err(_))),
                        "{exemption:?} took {}",
                        String::from_utf8_lossy(other)
                    );
                }
            }
            let dialed = tokio::time::timeout(d, client.connect(addr, own))
                .await
                .unwrap()
                .unwrap_or_else(|e| panic!("{exemption:?} refused its own protocol: {e}"));
            let conn = tokio::time::timeout(d, accepted).await.unwrap().unwrap();
            assert_eq!(conn.alpn(), own, "{exemption:?}");
            let (mut send, _recv) = dialed.open_bi().await.unwrap();
            send.write_all(b"x").await.unwrap();
            tokio::time::timeout(d, conn.accept_stream())
                .await
                .unwrap()
                .unwrap_or_else(|e| panic!("{exemption:?}: no stream: {e}"));
        }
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
            now(),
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
            .unwrap()
            .0,
        );
        let b =
            IrohTransport::bind_local(sk_b, vec![ALPN.to_vec()], AdmissionHook::new(authorized))
                .await
                .unwrap()
                .0;

        // One long-lived accept task echoing every admitted connection — the
        // supervisor's accept-loop shape. It must survive the rebind: exactly
        // two echoes, no `Closed` in between.
        let (served_tx, mut served_rx) = tokio::sync::mpsc::unbounded_channel();
        let server = a.clone();
        let accept_task = tokio::spawn(async move {
            while let Ok(Candidate { conn, .. }) = server.accept().await {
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
        // The production handshake deadline is the constant by construction; no rebind changes it.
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
                if let Ok(Candidate { conn, .. }) = b.accept().await {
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

    /// A LAN source with fixed answers. It also keeps what it is told to
    /// announce.
    #[derive(Debug, Default)]
    pub(super) struct FixedLookup {
        answers: Vec<Result<LookupItem, LookupError>>,
        announced: Mutex<Vec<EndpointData>>,
    }

    impl AddressLookup for FixedLookup {
        fn publish(&self, data: &EndpointData) {
            self.announced.lock().unwrap().push(data.clone());
        }

        fn resolve(
            &self,
            _id: EndpointId,
        ) -> Option<BoxStream<'static, Result<LookupItem, LookupError>>> {
            Some(futures_util::stream::iter(self.answers.clone()).boxed())
        }
    }

    /// One answer about `id`, as the mDNS lookup gives it.
    fn lan_answer(id: MeshId, addrs: Vec<TransportAddr>) -> LookupItem {
        let id = iroh::PublicKey::from_bytes(&id).unwrap();
        let info = EndpointInfo::from_parts(id, EndpointData::new(addrs));
        LookupItem::new(info, "mdns", None)
    }

    /// A seat's bind with a relay in its map and `answer` as all that its LAN
    /// discovery says.
    async fn bind_with_lan_answer(
        secret: SecretKey,
        relay: RelayMode,
        admission: AdmissionHook,
        answer: LookupItem,
    ) -> IrohTransport {
        let source = FixedLookup {
            answers: vec![Ok(answer)],
            ..FixedLookup::default()
        };
        let recipe = BindRecipe {
            alpns: vec![ALPN.to_vec()],
            admission,
            bind_addr: BindAddr::LoopbackOnly,
            lan_source: Some(LanSource::Fixed(Arc::new(source))),
            source_cap: SourceCap::off(),
            handshake_shares: Some(SEAT_HANDSHAKE_SHARES),
            relayed_per_id: None,
            quic_limits: QuicLimits::Mesh,
        };
        IrohTransport::bind_recipe(secret, relay, recipe)
            .await
            .unwrap()
    }

    /// A stand-in for a relay that counts the connections it gets, with its URL.
    async fn counted_relay() -> (RelayUrl, Arc<AtomicUsize>) {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        let count = Arc::new(AtomicUsize::new(0));
        let counted = count.clone();
        tokio::spawn(async move {
            while listener.accept().await.is_ok() {
                counted.fetch_add(1, Ordering::SeqCst);
            }
        });
        (url.parse().unwrap(), count)
    }

    /// The addresses `t` holds for `peer`, whatever told it: (direct, relay).
    async fn held_addrs(t: &IrohTransport, peer: MeshId) -> (Vec<SocketAddr>, Vec<RelayUrl>) {
        let (mut direct, mut relays) = (vec![], vec![]);
        let info = t.remote_info(peer).await.expect("the peer was dialled");
        for held in info.addrs() {
            match held.addr() {
                TransportAddr::Ip(addr) => direct.push(*addr),
                TransportAddr::Relay(url) => relays.push(url.clone()),
                other => panic!("an address of another kind: {other:?}"),
            }
        }
        (direct, relays)
    }

    /// A LAN answer that names a direct address and a relay: a dial by id alone
    /// connects on the direct address, and the endpoint never holds the relay.
    /// The same after a rebind.
    #[tokio::test]
    async fn a_lan_answer_gives_a_dial_its_direct_address_and_no_relay() {
        let (sk_a, sk_b) = (random_secret(), random_secret());
        let (id_a, id_b) = (id_of(&sk_a), id_of(&sk_b));
        let set = rule_set(&[(id_a, true), (id_b, true)]);
        let b =
            IrohTransport::bind_local(sk_b, vec![ALPN.to_vec()], AdmissionHook::new(set.clone()))
                .await
                .unwrap()
                .0;
        let direct = b.bound_sockets()[0];
        let accept_task = tokio::spawn(async move {
            while let Ok(Candidate { conn, .. }) = b.accept().await {
                let stream = conn.accept_stream().await.unwrap();
                let mut framed = IpcConnection::from_iroh_stream(stream, conn.peer_id());
                let msg: PingResponse = framed.recv().await.unwrap().unwrap();
                framed.send(&msg).await.unwrap();
                let _ = framed.recv::<PingResponse>().await; // client close
            }
        });

        let (named, contacts) = counted_relay().await;
        let own =
            || RelayMode::Custom(iroh::RelayMap::try_from_iter(["https://127.0.0.1:1"]).unwrap());
        let answer = lan_answer(
            id_b,
            vec![TransportAddr::Ip(direct), TransportAddr::Relay(named)],
        );
        let a = bind_with_lan_answer(sk_a, own(), AdmissionHook::new(set), answer).await;
        for rebound in [false, true] {
            if rebound {
                a.rebind(own()).await.unwrap();
            }
            try_roundtrip(&a, id_b, &[])
                .await
                .unwrap_or_else(|e| panic!("rebound {rebound}: the dial by id failed: {e}"));
            let (held, relays) = held_addrs(&a, id_b).await;
            assert!(
                held.contains(&direct),
                "rebound {rebound}: the direct address is gone: {held:?}"
            );
            assert!(
                relays.is_empty(),
                "rebound {rebound}: the endpoint holds a relay the LAN named: {relays:?}"
            );
        }
        assert_eq!(
            contacts.load(Ordering::SeqCst),
            0,
            "the relay was contacted"
        );
        accept_task.abort();
    }

    /// A LAN answer that names only a relay leaves nothing to dial: the dial
    /// ends as one with no address, and the relay gets no connection.
    #[tokio::test]
    async fn a_lan_answer_with_only_a_relay_ends_the_dial() {
        let (sk_a, id_b) = (random_secret(), id_of(&random_secret()));
        let set = rule_set(&[(id_of(&sk_a), true), (id_b, true)]);
        let (named, contacts) = counted_relay().await;
        let own = iroh::RelayMap::try_from_iter(["https://127.0.0.1:1"]).unwrap();
        let answer = lan_answer(id_b, vec![TransportAddr::Relay(named)]);
        let a = bind_with_lan_answer(
            sk_a,
            RelayMode::Custom(own),
            AdmissionHook::new(set),
            answer,
        )
        .await;

        let dialed =
            tokio::time::timeout(Duration::from_secs(10), a.dial_for_test(id_b, &[], ALPN)).await;
        let contacts = contacts.load(Ordering::SeqCst);
        assert_eq!(contacts, 0, "the relay was contacted");
        let error = dialed
            .expect("the dial ends when the lookup does")
            .err()
            .expect("there is no address to reach the peer on")
            .to_string();
        assert!(
            error.contains("No addressing information available"),
            "the dial failed for another reason: {error}"
        );
    }

    /// What the wrapper changes and what it keeps: the relay URLs go; the
    /// direct addresses of both families, the id, the user data, the source's
    /// name, the time stamp, an error and the end of the answers stay. An
    /// announcement loses its relay URL and keeps its direct addresses and its
    /// user data.
    #[tokio::test]
    async fn the_lan_wrapper_drops_relay_urls_and_keeps_the_rest() {
        let id = random_secret().public();
        let relay = |n: u8| TransportAddr::Relay(format!("https://127.0.0.1:{n}").parse().unwrap());
        let v4 = TransportAddr::Ip("192.0.2.7:4433".parse().unwrap());
        let v6 = TransportAddr::Ip("[2001:db8::7]:4433".parse().unwrap());
        let item = |addrs: Vec<TransportAddr>| {
            let data = EndpointData::new(addrs).with_user_data("note".parse().unwrap());
            LookupItem::new(EndpointInfo::from_parts(id, data), "a source", Some(1_234))
        };
        let source = Arc::new(FixedLookup {
            answers: vec![
                Ok(item(vec![relay(1), v4.clone(), relay(2), v6.clone()])),
                Err(LookupError::from_err(
                    "a source",
                    std::io::Error::other("no answer"),
                )),
                Ok(item(vec![relay(1)])),
            ],
            ..FixedLookup::default()
        });
        let wrapped = DirectAddrsOnly(Box::new(source.clone()));

        let answers = wrapped.resolve(id).unwrap().collect::<Vec<_>>();
        let answers = tokio::time::timeout(Duration::from_secs(10), answers)
            .await
            .expect("the answers end when the source's do");
        let [Ok(both), Err(error), Ok(relay_only)] = answers.as_slice() else {
            panic!("the answers changed in number or order: {answers:?}");
        };
        assert_eq!(both, &item(vec![v4.clone(), v6.clone()]));
        assert_eq!(error.to_string(), "Service 'a source' failed");
        assert_eq!(relay_only, &item(vec![]));

        wrapped.publish(&item(vec![relay(1), v4.clone(), v6.clone()]));
        let announced = source.announced.lock().unwrap();
        assert_eq!(*announced, [(*item(vec![v4, v6])).clone()]);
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
            now(),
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
        .unwrap()
        .0;
        let b = IrohTransport::bind(
            sk_b,
            vec![ALPN.to_vec()],
            RelayMode::Disabled,
            AdmissionHook::new(authorized.clone()),
            false,
            Some(TEST_SERVICE),
        )
        .await
        .unwrap()
        .0;
        let c = IrohTransport::bind(
            sk_c,
            vec![ALPN.to_vec()],
            RelayMode::Disabled,
            AdmissionHook::new(authorized),
            false,
            Some(TEST_SERVICE),
        )
        .await
        .unwrap()
        .0;

        // The server side accepts (admission-gated) and holds.
        tokio::spawn(async move {
            while let Ok(Candidate { conn, .. }) = a.accept().await {
                tokio::spawn(async move {
                    let _ = conn.closed().await;
                });
            }
        });

        // Member: NO hints, NO relay — the address came from mDNS alone.
        let conn = tokio::time::timeout(Duration::from_secs(30), b.dial_for_test(id_a, &[], ALPN))
            .await
            .expect("mDNS resolve+dial timed out")
            .expect("member dial via mDNS");
        assert_eq!(conn.peer_id(), id_a);
        conn.close(0, b"done");

        // Stranger (valid endpoint, same service name, NOT in the set):
        // discovery finds the address; admission refuses the connection.
        match tokio::time::timeout(Duration::from_secs(30), c.dial_for_test(id_a, &[], ALPN)).await
        {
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
        b"proxenos/stoa/1",
        b"proxenos/inference/1",
        b"proxenos/ssh/1",
        b"proxenos/ssh-agent/1",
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
            now(),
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
            while let Ok(Candidate { conn, .. }) = seat.accept().await {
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
        fn is_member(&self, _: &MeshId) -> bool {
            true
        }

        fn admits(&self, _: &MeshId) -> bool {
            true
        }

        fn relayed_meshes(&self, _: &MeshId) -> Vec<[u8; 32]> {
            Vec::new()
        }

        fn has_room(&self, _: Option<&MeshId>) -> bool {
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
        .unwrap()
        .0;
        let sk_t = random_secret();
        let id_t = id_of(&sk_t);
        let target = raw_endpoint(sk_t).await;
        let t_hints: Vec<SocketAddr> = target.bound_sockets().into_iter().collect();
        let observed = tokio::spawn(async move {
            let incoming = target.accept().await.expect("the dial reaches the target");
            let conn = incoming.await.expect("the target completes its handshake");
            tokio::time::timeout(Duration::from_secs(10), conn.closed()).await
        });

        let _ = tokio::time::timeout(
            d,
            seat.dial_for_test(id_t, &t_hints, b"proxenos/presence/1"),
        )
        .await;
        let observed = tokio::time::timeout(2 * d, observed)
            .await
            .expect("the dial never reached the target");
        match observed.unwrap() {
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
        let a2a: &[u8] = b"proxenos/stoa/1";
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
        // slot; (e) any other dial with a keyless end is refused.
        let unknown: &[u8] = b"proxenos/unregistered/9";
        let ends = [s, l, p, k, a];
        let keyless = [l, k];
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
                        if side == Outgoing
                            && alpn != COORD_ALPN
                            && (keyless.contains(peer) || keyless.contains(local))
                        {
                            assert_ne!(got, Allowed, "(e) {cell}");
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
                .unwrap()
                .0,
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
                .unwrap()
                .0;
        let conn = tokio::time::timeout(
            Duration::from_secs(10),
            member.dial_for_test(id_s, &hints, COORD_ALPN),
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
            .unwrap()
            .0;
        let (t_hints, attempts) = counting_target(sk_t).await;
        let relay = "https://127.0.0.1:1";
        let d = Duration::from_secs(10);

        for alpn in SEAT_ALPNS.iter().filter(|a| **a != COORD_ALPN) {
            let label = String::from_utf8_lossy(alpn).into_owned();
            let dial = tokio::time::timeout(d, seat.dial_for_test(id_t, &t_hints, alpn)).await;
            assert!(matches!(dial, Ok(Err(_))), "{label}: dial");
            let dial =
                tokio::time::timeout(d, seat.dial_with_relay(id_t, relay, &t_hints, alpn)).await;
            assert!(matches!(dial, Ok(Err(_))), "{label}: dial_with_relay");
        }

        let conn = tokio::time::timeout(d, seat.dial_for_test(id_t, &t_hints, COORD_ALPN))
            .await
            .unwrap()
            .expect("coordination dial");
        one_byte_roundtrip(&*conn).await.unwrap();
        let conn = tokio::time::timeout(d, seat.dial_with_relay(id_t, relay, &t_hints, COORD_ALPN))
            .await
            .unwrap()
            .expect("coordination dial_with_relay")
            .into_conn_for_test();
        one_byte_roundtrip(&*conn).await.unwrap();
        // The coordinator client's own route, by address and by relay.
        for relay in [None, Some(relay)] {
            let conn = tokio::time::timeout(d, seat.dial_coordination(id_t, relay, &t_hints))
                .await
                .unwrap()
                .expect("dial_coordination");
            assert_eq!(conn.alpn(), COORD_ALPN);
            one_byte_roundtrip(&*conn).await.unwrap();
        }
        assert_eq!(
            attempts.load(Ordering::SeqCst),
            4,
            "only the four coordination dials reached the target"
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
                .unwrap()
                .0,
        );
        let keyless_seat =
            IrohTransport::bind_local(sk_l, seat_alpns(), AdmissionHook::new(set.clone()))
                .await
                .unwrap()
                .0;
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
                .unwrap()
                .0;
        let conn = tokio::time::timeout(d, member.dial_for_test(id_s, &hints, COORD_ALPN))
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
        let dial = tokio::time::timeout(d, seat.dial_for_test(id_t, &t_hints, presence)).await;
        assert!(matches!(dial, Ok(Err(_))), "dial to a keyless target");
        let dial =
            tokio::time::timeout(d, seat.dial_with_relay(id_t, relay, &t_hints, presence)).await;
        assert!(
            matches!(dial, Ok(Err(_))),
            "dial_with_relay to a keyless target"
        );
        let conn = tokio::time::timeout(d, seat.dial_for_test(id_t, &t_hints, COORD_ALPN))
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
        let dial =
            tokio::time::timeout(d, keyless_seat.dial_for_test(id_u, &u_hints, presence)).await;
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
        let conn = tokio::time::timeout(d, keyless_seat.dial_for_test(id_u, &u_hints, COORD_ALPN))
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

    // ---- the per-source cap (join-ceremony R2b) ------------------------------

    /// Refuses its first `refuse_first` asks and admits anyone after, and
    /// counts how often the post-handshake hook asked: a connection the cap
    /// refuses never reaches it.
    #[derive(Debug, Default)]
    struct CountingView {
        asked: std::sync::atomic::AtomicUsize,
        refuse_first: std::sync::atomic::AtomicUsize,
        /// Whom it lets in are strangers to it, as to the snapshot door.
        knows_nobody: AtomicBool,
    }

    impl MembershipView for CountingView {
        fn is_member(&self, _: &MeshId) -> bool {
            !self.knows_nobody.load(Ordering::Relaxed)
        }

        fn admits(&self, _id: &MeshId) -> bool {
            let n = self.asked.fetch_add(1, Ordering::Relaxed);
            n >= self.refuse_first.load(Ordering::Relaxed)
        }

        fn relayed_meshes(&self, _: &MeshId) -> Vec<[u8; 32]> {
            Vec::new()
        }

        fn has_room(&self, _: Option<&MeshId>) -> bool {
            true
        }

        fn keyless_answer(&self, _: &MeshId, _: &[u8], _: ConnSide, _: &MeshId) -> KeylessAnswer {
            KeylessAnswer::Exempt
        }
    }

    /// A dial that finds no room starts no handshake, and the same dial gets in by
    /// itself once there is some. The view hears no id for it, since it came by no
    /// relay.
    #[tokio::test]
    async fn a_dial_that_finds_no_room_gets_in_once_there_is_some() {
        let secret = random_secret();
        let view = Room::new(*secret.public().as_bytes(), false);
        let server = IrohTransport::bind_exempt(
            RegistrationExemption::HostedCoordinator,
            random_secret(),
            RelayMode::Disabled,
            view.clone(),
            BindAddr::LoopbackOnly,
            None,
            SourceCap::off(),
        )
        .await
        .unwrap();
        let accepting = server.clone();
        let accepted = tokio::spawn(async move { accepting.accept_with_arrival().await });
        let at = server.transport().bound_sockets()[0];
        let addr =
            EndpointAddr::new(iroh::PublicKey::from_bytes(&server.transport().local_id()).unwrap())
                .with_ip_addr(at);
        let client = raw_stranger_endpoint(secret).await;
        let dial = tokio::spawn(async move { (client.connect(addr, COORD_ALPN).await, client) });
        until("the dial asked for room twice", || {
            view.asked.lock().unwrap().len() >= 2
        })
        .await;
        let started = &server.transport().handshakes_started;
        assert_eq!(started.load(Ordering::Relaxed), 0);
        assert!(!dial.is_finished(), "left unanswered, not refused");
        view.has_room.store(true, Ordering::Relaxed);
        let (conn, _client) = tokio::time::timeout(Duration::from_secs(15), dial)
            .await
            .expect("the dial sends again")
            .unwrap();
        let conn = conn.expect("and gets in");
        assert_eq!(started.load(Ordering::Relaxed), 1);
        let asked = view.asked.lock().unwrap().clone();
        assert!(asked.iter().all(Option::is_none), "{asked:?}");

        // What says how long the library has the accepted one.
        let (held, arrival) = accepted.await.unwrap().unwrap();
        let Arrival { remains, let_in } = arrival.expect("of an accepted connection");
        assert_eq!(let_in, None, "it came by no relay");
        assert!(remains.still_there());
        conn.close(0u32.into(), b"");
        held.closed().await;
        drop(held);
        assert!(remains.still_there(), "a closed one can still be there");
        until("the library lets it go", || !remains.still_there()).await;
    }

    /// The snapshot door's endpoint holds what one stranger can make it
    /// buffer near its request cap: a request of 16 bytes leaves a 17-byte
    /// stream window, so a client's 1 KiB write blocks while the door has
    /// not read, and a second bidirectional stream cannot open. Measured as
    /// "still blocked after a second": a pass waits the full second, so load
    /// cannot fake it; with iroh's default limits both complete at once.
    #[tokio::test]
    async fn the_door_endpoint_bounds_a_strangers_buffering_near_its_request_cap() {
        let view = Arc::new(CountingView::default());
        let door = Arc::new(
            IrohTransport::bind_door(
                random_secret(),
                view,
                SocketAddr::from((Ipv4Addr::LOCALHOST, 0)),
                SourceCap::off(),
                16,
            )
            .await
            .unwrap(),
        );
        let accepting = door.clone();
        let held = tokio::spawn(async move { accepting.accept().await });
        let client = raw_stranger_endpoint(random_secret()).await;
        let addr =
            EndpointAddr::new(iroh::PublicKey::from_bytes(&door.transport().local_id()).unwrap())
                .with_ip_addr(door.transport().bound_sockets()[0]);
        let dial = client.connect(addr, SUBMIT_ALPN);
        let conn = tokio::time::timeout(Duration::from_secs(10), dial)
            .await
            .expect("dial finished")
            .expect("the door admits a handshake");
        let (mut send, _recv) = conn.open_bi().await.expect("the first stream");
        let wrote =
            tokio::time::timeout(Duration::from_secs(1), send.write_all(&[0u8; 1024])).await;
        assert!(
            wrote.is_err(),
            "1 KiB went into a door whose request cap is 16 bytes"
        );
        let second = tokio::time::timeout(Duration::from_secs(1), conn.open_bi()).await;
        assert!(second.is_err(), "a second bidirectional stream opened");
        drop(held);
        client.close().await;
    }

    /// The door maps no port (security review C-U9-1): its endpoint is
    /// built with iroh's port mapper off. Read from this file's source, since
    /// no test can see a UPnP search on loopback.
    #[test]
    fn the_door_endpoint_maps_no_port() {
        let code = include_str!("transport.rs");
        let start = code
            .find(concat!(
                "if let QuicLimits::Door { .. } = quic_",
                "limits {"
            ))
            .expect("the door's branch in build_endpoint");
        let branch = &code[start..];
        let branch = &branch[..branch.find("\n        }\n").expect("the branch closes")];
        assert!(
            branch.contains(concat!(
                ".portmapper_config(iroh::endpoint::PortmapperConfig::",
                "Disabled)"
            )),
            "the door's endpoint maps ports:{branch}"
        );
    }

    /// What is logged while a guard of [`capture`](Self::capture) lives.
    #[derive(Clone, Default)]
    struct Lines(Arc<Mutex<Vec<u8>>>);

    impl std::io::Write for Lines {
        fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
            self.0.lock().unwrap().extend_from_slice(bytes);
            Ok(bytes.len())
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }

    impl Lines {
        fn capture(&self, most: tracing::Level) -> tracing::subscriber::DefaultGuard {
            let writer = self.clone();
            tracing::subscriber::set_default(
                tracing_subscriber::fmt()
                    .with_max_level(most)
                    .with_ansi(false)
                    .with_writer(move || writer.clone())
                    .finish(),
            )
        }

        fn with(&self, what: &str) -> Vec<String> {
            let all = String::from_utf8(self.0.lock().unwrap().clone()).unwrap();
            let lines = all.lines().filter(|line| line.contains(what));
            lines.map(str::to_string).collect()
        }
    }

    /// A loopback server under `cap` that accepts and HOLDS every admitted
    /// connection until `release` is notified per connection.
    struct CapRig {
        server: Arc<IrohTransport>,
        view: Arc<CountingView>,
        held: Arc<tokio::sync::Mutex<Vec<Arc<dyn MeshConn>>>>,
        task: tokio::task::JoinHandle<()>,
    }

    impl CapRig {
        async fn start(cap: SourceCap) -> Self {
            Self::start_sharing(cap, None).await
        }

        /// [`start`](Self::start), its handshake slots shared out by `shares`.
        async fn start_sharing(cap: SourceCap, shares: Option<HandshakeShares>) -> Self {
            let view = Arc::new(CountingView::default());
            let server = Arc::new(
                IrohTransport::bind_at(
                    random_secret(),
                    vec![ALPN.to_vec()],
                    RelayMode::Disabled,
                    AdmissionHook::with_view(view.clone()),
                    BindAddr::Exactly(SocketAddr::from((Ipv4Addr::LOCALHOST, 0))),
                    None,
                    cap,
                    shares,
                )
                .await
                .unwrap(),
            );
            Self::around(server, view)
        }

        /// A seat's endpoint, bound as a seat binds it (`bind`, its IPv4
        /// socket on loopback; iroh's `[::]` bind is left as it is), with no
        /// cap handle given to the caller.
        async fn start_seat() -> Self {
            let view = Arc::new(CountingView::default());
            let server = Arc::new(
                IrohTransport::bind(
                    random_secret(),
                    vec![ALPN.to_vec()],
                    RelayMode::Disabled,
                    AdmissionHook::with_view(view.clone()),
                    true,
                    None,
                )
                .await
                .unwrap()
                .0,
            );
            Self::around(server, view)
        }

        fn around(server: Arc<IrohTransport>, view: Arc<CountingView>) -> Self {
            let mut rig = Self {
                server,
                view,
                held: Arc::default(),
                task: tokio::spawn(async {}),
            };
            rig.accepts();
            rig
        }

        /// Starts the accept loop, whose connections go to `held`.
        fn accepts(&mut self) {
            let (s, h) = (self.server.clone(), self.held.clone());
            self.task = tokio::spawn(async move {
                while let Ok(Candidate { conn, .. }) = s.accept().await {
                    h.lock().await.push(conn);
                }
            });
        }

        /// From now on an ended handshake keeps its slot for a minute: longer than
        /// what a test looks at meanwhile can take, on a slow machine too.
        fn keeps_slots_for_a_minute(&self) {
            *self.server.ended_handshake_hold.lock().unwrap() = Duration::from_secs(60);
        }

        /// Gives back at once what ended handshakes keep.
        async fn gives_the_kept_slots_back(&mut self) {
            self.task.abort();
            let _ = (&mut self.task).await;
            self.server.inflight.lock().await.held.clear();
            self.accepts();
        }

        /// A fresh-key raw client's dial; `Ok` holds the client's connection.
        async fn dial(&self) -> Result<(Endpoint, Connection), String> {
            self.dial_alpn(ALPN).await
        }

        /// [`dial`](Self::dial) asking for `alpn`.
        async fn dial_alpn(&self, alpn: &[u8]) -> Result<(Endpoint, Connection), String> {
            let client = raw_stranger_endpoint(random_secret()).await;
            let addr =
                EndpointAddr::new(iroh::PublicKey::from_bytes(&self.server.local_id()).unwrap())
                    .with_ip_addr(self.server.bound_sockets()[0]);
            match tokio::time::timeout(Duration::from_secs(10), client.connect(addr, alpn)).await {
                Ok(Ok(conn)) => Ok((client, conn)),
                Ok(Err(e)) => Err(e.to_string()),
                Err(_) => Err("dial timed out".into()),
            }
        }

        async fn held(&self) -> usize {
            self.held.lock().await.len()
        }

        fn asked(&self) -> usize {
            self.view.asked.load(Ordering::Relaxed)
        }

        /// Wait until the server has accepted `n` connections.
        async fn until_held(&self, n: usize) {
            for _ in 0..200 {
                if self.held().await >= n {
                    return;
                }
                tokio::time::sleep(Duration::from_millis(25)).await;
            }
            panic!("server never held {n} connections");
        }
    }

    impl Drop for CapRig {
        fn drop(&mut self) {
            self.task.abort();
        }
    }

    /// Ten seconds: a slot can come back only [`ENDED_HANDSHAKE_HOLD`] after a
    /// shortened deadline of three.
    async fn until(what: &str, mut f: impl FnMut() -> bool) {
        for _ in 0..400 {
            if f() {
                return;
            }
            tokio::time::sleep(Duration::from_millis(25)).await;
        }
        panic!("never: {what}");
    }

    #[tokio::test]
    async fn a_source_over_its_share_is_refused_before_any_handshake() {
        let cap = SourceCap::new(1);
        let rig = CapRig::start(cap.clone()).await;
        let first = rig
            .dial()
            .await
            .expect("the first connection from 127.0.0.1");
        rig.until_held(1).await;
        assert_eq!(rig.asked(), 1);
        let second = rig.dial().await;
        assert!(
            second.is_err(),
            "a second live connection from one address was admitted"
        );
        // 1 or 2: iroh 1.7's post-quantum ClientHello spans two Initial datagrams, and once
        // the first is refused noq starts a new attempt from the second.
        assert!(
            (1..=2).contains(&cap.refused()),
            "the second attempt is the cap's refusal: {}",
            cap.refused()
        );
        assert_eq!(
            rig.asked(),
            1,
            "the refused attempt reached the post-handshake hook: it was handshaked"
        );
        assert_eq!(rig.held().await, 1);
        drop(first);
    }

    #[tokio::test]
    async fn an_unvalidated_source_is_asked_to_retry_then_admitted() {
        let cap = SourceCap::new(4);
        let rig = CapRig::start(cap.clone()).await;
        let _first = rig
            .dial()
            .await
            .expect("admitted after its address is proved");
        rig.until_held(1).await;
        assert!(
            cap.retried() >= 1,
            "a first direct attempt was not asked to retry"
        );
        assert_eq!(cap.refused(), 0);
        assert_eq!(cap.live_sources(), 1);
    }

    #[tokio::test]
    async fn a_closed_connection_frees_its_share() {
        let cap = SourceCap::new(1);
        let rig = CapRig::start(cap.clone()).await;
        let (client, conn) = rig.dial().await.expect("first");
        rig.until_held(1).await;
        assert_eq!(cap.live_sources(), 1);
        conn.close(0u32.into(), b"done");
        client.close().await;
        until("the source's share released", || cap.live_sources() == 0).await;
        let _again = rig.dial().await.expect("the address may connect again");
        rig.until_held(2).await;
        assert_eq!(cap.refused(), 0);
    }

    #[tokio::test]
    async fn the_server_dropping_a_connection_frees_its_share() {
        let cap = SourceCap::new(1);
        let rig = CapRig::start(cap.clone()).await;
        let _first = rig.dial().await.expect("first");
        rig.until_held(1).await;
        // The application drops its only handle: the connection closes, and
        // the cap's watch (a weak handle) neither kept it open nor missed it.
        rig.held.lock().await.clear();
        until("the share released on the server's drop", || {
            cap.live_sources() == 0
        })
        .await;
    }

    #[tokio::test]
    async fn with_the_cap_off_the_accept_path_is_unchanged() {
        let cap = SourceCap::off();
        let rig = CapRig::start(cap.clone()).await;
        let mut kept = Vec::new();
        for _ in 0..4 {
            kept.push(rig.dial().await.expect("uncapped"));
        }
        rig.until_held(4).await;
        assert_eq!(
            (cap.retried(), cap.refused(), cap.live_sources()),
            (0, 0, 0)
        );
        assert_eq!(rig.asked(), 4);
    }

    /// A seat's endpoint binds with the cap off (#867's security review): one
    /// address holds more live connections than any share the relay box
    /// defaults to. `bind` hands its caller no cap handle; this module reads
    /// the seat's own cap from its recipe: its share is 0 (off), and after
    /// five connections from 127.0.0.1 it has retried and refused none.
    #[tokio::test]
    async fn a_seats_endpoint_admits_more_connections_from_one_address_than_a_box_share() {
        let rig = CapRig::start_seat().await;
        let cap = rig.server.recipe.source_cap.clone();
        assert_eq!(cap.share(), 0, "a seat's cap is off");
        let mut kept = Vec::new();
        for n in 1..=5 {
            kept.push(
                rig.dial()
                    .await
                    .unwrap_or_else(|e| panic!("connection {n} from one address: {e}")),
            );
        }
        rig.until_held(5).await;
        assert_eq!(rig.asked(), 5);
        assert_eq!((cap.retried(), cap.refused()), (0, 0));
    }

    #[tokio::test]
    async fn a_changed_share_takes_effect_on_the_next_connection() {
        let cap = SourceCap::new(1);
        let rig = CapRig::start(cap.clone()).await;
        let _first = rig.dial().await.expect("first");
        rig.until_held(1).await;
        assert!(rig.dial().await.is_err(), "share 1 refuses the second");
        cap.set_share(2);
        let _second = rig
            .dial()
            .await
            .expect("share 2 admits the second, with no rebind");
        rig.until_held(2).await;
        cap.set_share(0);
        let _third = rig.dial().await.expect("share 0 is off");
        rig.until_held(3).await;
    }

    /// A handshake that fails (an ALPN the server does not serve) frees its
    /// source's share, so the address may connect again.
    #[tokio::test]
    async fn a_failed_handshake_frees_its_share() {
        let cap = SourceCap::new(1);
        let rig = CapRig::start(cap.clone()).await;
        assert!(
            rig.dial_alpn(b"proxenos/not-served/1").await.is_err(),
            "a handshake for an ALPN the server does not serve completed"
        );
        until("the failed handshake's share released", || {
            cap.live_sources() == 0
        })
        .await;
        let _again = rig
            .dial()
            .await
            .expect("the address may connect after a failed handshake");
        rig.until_held(1).await;
        assert_eq!(cap.refused(), 0);
    }

    /// A handshake the admission hook refuses frees its source's share, so
    /// the address may connect again.
    #[tokio::test]
    async fn a_hook_refusal_frees_its_share() {
        let cap = SourceCap::new(1);
        let rig = CapRig::start(cap.clone()).await;
        rig.view.refuse_first.store(1, Ordering::Relaxed);
        // The client's side of the handshake can finish before the server's
        // hook runs; the refusal then closes it.
        if let Ok((_client, conn)) = rig.dial().await {
            tokio::time::timeout(Duration::from_secs(10), conn.closed())
                .await
                .expect("the hook's refusal closes the connection");
        }
        assert_eq!(rig.asked(), 1, "the attempt reached the hook");
        assert_eq!(
            rig.held().await,
            0,
            "the hook's refusal reached the application"
        );
        until("the refused handshake's share released", || {
            cap.live_sources() == 0
        })
        .await;
        let _again = rig
            .dial()
            .await
            .expect("the address may connect after the hook refused it");
        rig.until_held(1).await;
        assert_eq!(rig.asked(), 2, "both attempts reached the hook");
        assert_eq!(cap.refused(), 0);
    }

    /// The handshake deadline frees the share of the source whose handshake
    /// it ends. One dialer from 127.0.0.1 proves its address: its forwarder
    /// relays every datagram the dialer sends and only the server's first
    /// (the cap's Retry), so the server takes the source's one share and its
    /// handshake reply never reaches the dialer. Only the deadline ends that
    /// handshake. The share is then free well under the QUIC idle timeout,
    /// and a fresh dial from the same address is admitted. Every read the test
    /// makes of the share, until it reads a handshake as ended by the deadline,
    /// must read the share as held, and the test-only counters show exactly
    /// one handshake started and one ended by the deadline. So the test cannot
    /// pass with no share taken (the Retry not relayed), the share freed
    /// before the deadline (bar a release after the last of those reads), or
    /// the handshake ending by a failure. It cuts the forwarder once that
    /// handshake starts, so a re-sent Initial cannot open a second one.
    #[tokio::test]
    async fn a_handshake_the_deadline_ends_frees_its_share() {
        let cap = SourceCap::new(1);
        let view = Arc::new(CountingView::default());
        let mut server = IrohTransport::bind_at(
            random_secret(),
            vec![ALPN.to_vec()],
            RelayMode::Disabled,
            AdmissionHook::with_view(view.clone()),
            BindAddr::Exactly(SocketAddr::from((Ipv4Addr::LOCALHOST, 0))),
            None,
            cap.clone(),
            None,
        )
        .await
        .unwrap();
        // 3 s: room to sample the held share through the stall (#867's third
        // and fourth outside reviews).
        server.handshake_deadline = Duration::from_secs(3);
        let server = Arc::new(server);
        let server_addr = server.bound_sockets()[0];
        let server_key = iroh::PublicKey::from_bytes(&server.local_id()).unwrap();
        let held = Arc::new(tokio::sync::Mutex::new(Vec::new()));
        let accept_loop = {
            let (s, h) = (server.clone(), held.clone());
            tokio::spawn(async move {
                while let Ok(Candidate { conn, .. }) = s.accept().await {
                    h.lock().await.push(conn);
                }
            })
        };

        let forwarder = tokio::net::UdpSocket::bind((Ipv4Addr::LOCALHOST, 0))
            .await
            .unwrap();
        let forwarder_addr = forwarder.local_addr().unwrap();
        let relay = tokio::spawn(async move {
            let mut buf = vec![0u8; 65_535];
            let mut dialer = None;
            let mut server_sent = 0usize;
            while let Ok((n, from)) = forwarder.recv_from(&mut buf).await {
                if from == server_addr {
                    server_sent += 1;
                    if server_sent == 1
                        && let Some(dialer) = dialer
                    {
                        let _ = forwarder.send_to(&buf[..n], dialer).await;
                    }
                } else {
                    dialer = Some(from);
                    let _ = forwarder.send_to(&buf[..n], server_addr).await;
                }
            }
        });
        let stalled = raw_stranger_endpoint(random_secret()).await;
        let target = EndpointAddr::new(server_key).with_ip_addr(forwarder_addr);
        let stalled_dial = tokio::spawn(async move {
            let _ = stalled.connect(target, ALPN).await;
            std::future::pending::<()>().await;
        });

        until("the stalled handshake started", || {
            server.handshakes_started.load(Ordering::Relaxed) >= 1
        })
        .await;
        let stall_seen = std::time::Instant::now();
        assert_eq!(
            cap.live_sources(),
            1,
            "the stalled handshake holds its source's share"
        );
        // The dialer keeps re-sending, and a re-sent Initial with its proved
        // token could open a second handshake: cut the path now. The one
        // started still stalls until the deadline ends it.
        relay.abort();
        let _ = relay.await;
        // Sampled once per pass until the deadline ends the handshake: while the
        // expiry count reads 0, the share must read 1. The share is released
        // `ENDED_HANDSHAKE_HOLD` after the count, and this runtime runs one task
        // at a time, so a correct transport cannot fail here. A release inside
        // the last sampling interval (25 ms or more: the sleep sets no upper
        // bound) before the deadline is not seen.
        let mut samples = 0;
        while server.handshakes_expired.load(Ordering::Relaxed) == 0 {
            assert_eq!(
                cap.live_sources(),
                1,
                "the share was freed before the deadline ended the handshake"
            );
            samples += 1;
            assert!(
                samples < 400,
                "never: the stalled handshake ended by the deadline"
            );
            tokio::time::sleep(Duration::from_millis(25)).await;
        }
        assert!(
            stall_seen.elapsed() >= Duration::from_secs(2),
            "the deadline ended the stalled handshake {:?} after it was seen to start, under 2 s of its 3 s",
            stall_seen.elapsed()
        );
        assert_eq!(
            server.handshakes_started.load(Ordering::Relaxed),
            1,
            "exactly one handshake started: the stalled dialer's, after its Retry"
        );
        assert!(cap.retried() >= 1, "the stalled dialer was asked to retry");
        stalled_dial.abort();
        let _ = stalled_dial.await;
        until("the expired handshake's share released", || {
            cap.live_sources() == 0
        })
        .await;
        assert_eq!(
            held.lock().await.len(),
            0,
            "the stalled handshake was accepted"
        );

        let client = raw_stranger_endpoint(random_secret()).await;
        let addr = EndpointAddr::new(server_key).with_ip_addr(server_addr);
        let _conn = tokio::time::timeout(Duration::from_secs(10), client.connect(addr, ALPN))
            .await
            .expect("the fresh dial timed out")
            .expect("the address may connect again after the deadline freed its share");
        until("the fresh connection accepted", || {
            held.try_lock().is_ok_and(|h| h.len() == 1)
        })
        .await;
        assert_eq!(cap.refused(), 0);
        assert_eq!(server.handshakes_expired.load(Ordering::Relaxed), 1);

        accept_loop.abort();
    }

    /// A rebind closes the old endpoint's live connections, and their
    /// shares are freed with them: the successor admits the same address.
    #[tokio::test]
    async fn a_rebind_frees_the_shares_of_the_connections_it_closes() {
        let cap = SourceCap::new(1);
        let rig = CapRig::start(cap.clone()).await;
        let _first = rig.dial().await.expect("first");
        rig.until_held(1).await;
        assert_eq!(cap.live_sources(), 1);
        rig.server
            .rebind(RelayMode::Disabled)
            .await
            .expect("an OS-chosen port rebinds");
        until("the closed connection's share released", || {
            cap.live_sources() == 0
        })
        .await;
        let _again = rig.dial().await.expect("the successor admits the address");
        rig.until_held(2).await;
        assert_eq!(cap.refused(), 0);
    }

    /// At share 2, closing one of a source's two connections frees one
    /// place, not the source's whole count: a third connection is admitted
    /// and a fourth is still refused.
    #[tokio::test]
    async fn closing_one_of_a_sources_two_connections_keeps_the_other_counted() {
        let cap = SourceCap::new(2);
        let rig = CapRig::start(cap.clone()).await;
        let (client, conn) = rig.dial().await.expect("first");
        let _second = rig.dial().await.expect("second, within share 2");
        rig.until_held(2).await;
        conn.close(0u32.into(), b"done");
        client.close().await;
        // Bounded by the handshake deadline, not a count: the close frees its place on
        // another task, and if that lands between a dial's two Initial datagrams the
        // second holds the place as a half hello until the deadline ends it.
        let mut third = None;
        let stop =
            tokio::time::Instant::now() + INBOUND_HANDSHAKE_DEADLINE + Duration::from_secs(10);
        while tokio::time::Instant::now() < stop {
            if let Ok(c) = rig.dial().await {
                third = Some(c);
                break;
            }
            tokio::time::sleep(Duration::from_millis(25)).await;
        }
        let _third = third.expect("the closed connection's place admits a third");
        rig.until_held(3).await;
        let before = cap.refused();
        assert!(
            rig.dial().await.is_err(),
            "a fourth was admitted: the close freed the source's whole count"
        );
        // 1 or 2: iroh 1.7's post-quantum ClientHello spans two Initial datagrams, and once
        // the first is refused noq starts a new attempt from the second.
        assert!(
            (1..=2).contains(&(cap.refused() - before)),
            "the fourth dial's failure is the cap's refusal: {}",
            cap.refused() - before
        );
    }

    #[tokio::test]
    async fn a_fixed_address_binds_there_and_a_rebind_cannot_move_it() {
        let port = std::net::UdpSocket::bind((Ipv4Addr::LOCALHOST, 0))
            .unwrap()
            .local_addr()
            .unwrap()
            .port();
        let fixed = SocketAddr::from((Ipv4Addr::LOCALHOST, port));
        let t = IrohTransport::bind_at(
            random_secret(),
            vec![ALPN.to_vec()],
            RelayMode::Disabled,
            AdmissionHook::with_view(Arc::new(CountingView::default())),
            BindAddr::Exactly(fixed),
            None,
            SourceCap::new(1),
            None,
        )
        .await
        .unwrap();
        assert_eq!(t.bound_sockets(), vec![fixed], "bound exactly where asked");
        // `rebind` builds the successor before closing the predecessor, so at
        // a fixed address it fails while the old endpoint holds it, and the
        // old endpoint keeps serving there: the address never moves.
        assert!(t.rebind(RelayMode::Disabled).await.is_err());
        assert_eq!(t.bound_sockets(), vec![fixed]);
    }

    #[test]
    fn a_source_is_an_ipv4_address_or_an_ipv6_slash_64() {
        let v4: IpAddr = "203.0.113.7".parse().unwrap();
        assert_eq!(source_of(v4), v4);
        let mapped: IpAddr = "::ffff:203.0.113.7".parse().unwrap();
        assert_eq!(
            source_of(mapped),
            v4,
            "an IPv4-mapped address counts as its IPv4"
        );
        let a: IpAddr = "2001:db8:1:2:aaaa::1".parse().unwrap();
        let b: IpAddr = "2001:db8:1:2:ffff:ffff:ffff:ffff".parse().unwrap();
        let other: IpAddr = "2001:db8:1:3::1".parse().unwrap();
        assert_eq!(source_of(a), "2001:db8:1:2::".parse::<IpAddr>().unwrap());
        assert_eq!(source_of(a), source_of(b), "one /64 shares one allowance");
        assert_ne!(source_of(a), source_of(other));
    }

    /// Starts `count` dialers of `server`, each through a forwarder that
    /// passes its first datagram and drops the rest, so its handshake can
    /// start and never completes. If the dialer `proves` its address, the
    /// forwarder also passes the server's first answer (its Retry) and all the
    /// dialer sends. The channel yields one `()` per dialer, once its first
    /// datagram (or, if it proves, its first after that answer) is passed; the
    /// dialers run until the set is dropped.
    async fn stalled_dialers(
        count: usize,
        proves: bool,
        server: MeshId,
        server_v4: SocketAddr,
    ) -> (
        tokio::task::JoinSet<()>,
        tokio::sync::mpsc::UnboundedReceiver<()>,
    ) {
        let server = iroh::PublicKey::from_bytes(&server).unwrap();
        let mut rig = tokio::task::JoinSet::new();
        let (passed_tx, passed_rx) = tokio::sync::mpsc::unbounded_channel::<()>();
        for _ in 0..count {
            let forwarder = tokio::net::UdpSocket::bind((Ipv4Addr::LOCALHOST, 0))
                .await
                .unwrap();
            let forwarder_addr = forwarder.local_addr().unwrap();
            let passed = passed_tx.clone();
            rig.spawn(async move {
                let mut buf = vec![0u8; 65_535];
                let (n, dialer) = forwarder.recv_from(&mut buf).await.unwrap();
                forwarder.send_to(&buf[..n], server_v4).await.unwrap();
                let (mut answered, mut told) = (false, !proves);
                if told {
                    let _ = passed.send(());
                }
                while let Ok((n, from)) = forwarder.recv_from(&mut buf).await {
                    if !proves {
                        continue;
                    }
                    if from != server_v4 {
                        let _ = forwarder.send_to(&buf[..n], server_v4).await;
                        if answered && !told {
                            told = true;
                            let _ = passed.send(());
                        }
                    } else if !answered {
                        answered = true;
                        let _ = forwarder.send_to(&buf[..n], dialer).await;
                    }
                }
            });
            let stalled = raw_stranger_endpoint(random_secret()).await;
            let target = EndpointAddr::new(server).with_ip_addr(forwarder_addr);
            rig.spawn(async move {
                let _ = stalled.connect(target, ALPN).await;
                std::future::pending::<()>().await;
            });
        }
        (rig, passed_rx)
    }

    /// Owed release-readiness/t13/108: an inbound handshake that never
    /// completes is ended by the deadline and then gives its slot back
    /// ([`ENDED_HANDSHAKE_HOLD`] later), so after as many such
    /// handshakes have started as there are slots, an honest member's dial is
    /// still accepted. Each stalled dialer reaches the server through a
    /// forwarder that passes the first datagram and drops the rest. The
    /// deadline is shortened through the test-only field; the one time bound
    /// asserted is the honest dial's patience, well under the QUIC idle
    /// timeout, so without the deadline the honest dial is what fails, not a
    /// slot freeing itself. The endpoint shares out no slots by source, as a
    /// relay's does not: a seat's shares keep one address from holding them all. The abandoned connection's release on expiry is
    /// read from the library's source at the pinned version and is NOT pinned
    /// by this test, so a library bump must re-read it.
    #[tokio::test]
    async fn a_handshake_that_never_completes_frees_its_slot_by_the_deadline() {
        const PATIENCE: Duration = Duration::from_secs(10);
        let (sk_a, sk_b) = (random_secret(), random_secret());
        let (id_a, id_b) = (*sk_a.public().as_bytes(), *sk_b.public().as_bytes());
        let mut a = IrohTransport::bind_at(
            sk_a,
            vec![ALPN.to_vec()],
            RelayMode::Disabled,
            AdmissionHook::with_view(Arc::new(AdmitsOnly(id_b))),
            BindAddr::LoopbackOnly,
            None,
            SourceCap::off(),
            None,
        )
        .await
        .unwrap();
        a.handshake_deadline = Duration::from_millis(500);
        let b = IrohTransport::bind_local(
            sk_b,
            vec![ALPN.to_vec()],
            AdmissionHook::with_view(Arc::new(AdmitsOnly(id_a))),
        )
        .await
        .unwrap()
        .0;
        let a_hints = a.bound_sockets();
        let a_v4 = *a_hints
            .iter()
            .find(|addr| addr.is_ipv4())
            .expect("a loopback v4 socket");
        let (mut rig, mut passed_rx) =
            stalled_dialers(MAX_INFLIGHT_HANDSHAKES, false, id_a, a_v4).await;

        let server = tokio::spawn(async move {
            let peer = a.accept().await.map(|conn| conn.peer_id());
            let started = a.handshakes_started.load(Ordering::Relaxed);
            let expired = a.handshakes_expired.load(Ordering::Relaxed);
            (peer, started, expired)
        });
        for _ in 0..MAX_INFLIGHT_HANDSHAKES {
            tokio::time::timeout(PATIENCE, passed_rx.recv())
                .await
                .expect("rig: every forwarder passes a first datagram")
                .expect("rig: a forwarder ended early");
        }

        let conn = tokio::time::timeout(PATIENCE, b.dial_for_test(id_a, &a_hints, ALPN))
            .await
            .expect("an honest dial is accepted after a stalled handshake started for each slot")
            .expect("the honest dial is admitted");
        assert_eq!(conn.peer_id(), id_a);
        let (accepted, started, expired) = tokio::time::timeout(PATIENCE, server)
            .await
            .expect("accept returns the honest connection")
            .unwrap();
        assert_eq!(accepted.unwrap(), id_b);
        // More handshakes started than there are slots, and the deadline ended
        // at least one of them before the honest connection was accepted. These
        // do not show the table was full at any one moment.
        assert!(
            started > MAX_INFLIGHT_HANDSHAKES,
            "more handshakes started than there are slots: {started} started"
        );
        assert!(expired >= 1, "a stalled handshake ended by the deadline");
        rig.abort_all();
    }

    /// Owed release-readiness/t13/109: an endpoint whose handshake slots are
    /// all held says so at WARN, with counts and no address, and does not say
    /// it again when they fill again within the minute. Stalled dials fill the
    /// slots, a shortened deadline ends them, and once every slot is given back
    /// as many dials fill them a second time. The endpoint is a seat's, its
    /// shares as wide as the slots and with no part set aside for relayed dials,
    /// so that one address can hold them all; a relay box's line is pinned in
    /// agora's `relay_shares`.
    /// The proven and relayed counts are not exercised here.
    #[tokio::test]
    async fn an_endpoint_whose_handshake_slots_are_all_held_says_so() {
        let lines = Lines::default();
        let _guard = lines.capture(tracing::Level::WARN);

        let secret = random_secret();
        let id = *secret.public().as_bytes();
        let mut server = IrohTransport::bind_at(
            secret,
            vec![ALPN.to_vec()],
            RelayMode::Disabled,
            AdmissionHook::with_view(Arc::new(CountingView::default())),
            BindAddr::LoopbackOnly,
            None,
            SourceCap::off(),
            Some(HandshakeShares {
                unproven: MAX_INFLIGHT_HANDSHAKES,
                per_source: MAX_INFLIGHT_HANDSHAKES,
            }),
        )
        .await
        .unwrap();
        let v4 = *server
            .bound_sockets()
            .iter()
            .find(|addr| addr.is_ipv4())
            .expect("a loopback v4 socket");
        server.handshake_deadline = Duration::from_secs(2);
        server.recipe.relayed_per_id = None;
        let server = Arc::new(server);
        // So that each filling's are held together, however slowly they come.
        *server.ended_handshake_hold.lock().unwrap() = Duration::from_secs(60);
        let accepts = || {
            let server = server.clone();
            tokio::spawn(async move { while server.accept().await.is_ok() {} })
        };
        let mut accept_loop = accepts();
        let said = || lines.with("every inbound mesh handshake slot is held");
        for filling in 1..=2 {
            if filling == 2 {
                until("the first filling's handshakes have ended", || {
                    let by_deadline = server.handshakes_expired.load(Ordering::Relaxed);
                    server.handshakes_counted() as usize + by_deadline == MAX_INFLIGHT_HANDSHAKES
                })
                .await;
                accept_loop.abort();
                let _ = accept_loop.await;
                server.inflight.lock().await.held.clear();
                accept_loop = accepts();
            }
            let dials = filling * MAX_INFLIGHT_HANDSHAKES;
            let (_rig, mut passed) = stalled_dialers(MAX_INFLIGHT_HANDSHAKES, false, id, v4).await;
            for _ in 0..MAX_INFLIGHT_HANDSHAKES {
                tokio::time::timeout(Duration::from_secs(10), passed.recv())
                    .await
                    .expect("rig: every forwarder passes a first datagram")
                    .expect("rig: a forwarder ended early");
            }
            // As `until`, but a failure says how many had started (owed release-readiness/t13/214).
            let mut count = 0;
            for _ in 0..200 {
                count = server.handshakes_started.load(Ordering::Relaxed);
                if count >= dials {
                    break;
                }
                tokio::time::sleep(Duration::from_millis(25)).await;
            }
            assert!(
                count >= dials,
                "never: the slots filled {filling} times: {count} of {dials} handshakes started"
            );
            until("every slot is held and the log says so", || {
                server.handshake_counts.lock().unwrap().all() == MAX_INFLIGHT_HANDSHAKES
                    && !said().is_empty()
            })
            .await;
        }
        let said = said();
        assert_eq!(said.len(), 1, "one line for two fillings: {said:?}");
        assert!(said[0].contains(" WARN mesh: "), "{said:?}");
        assert!(
            said[0].contains("unproven=64 proven=0 relayed=0"),
            "{said:?}"
        );
        assert!(!said[0].contains("127.0.0.1"), "{said:?}");
        accept_loop.abort();
    }

    /// The handshakes that hold a slot, in flight or ended: unproven, proven,
    /// relayed.
    fn in_flight(counts: &Mutex<HandshakeCounts>) -> (usize, usize, usize) {
        let held = counts.lock().unwrap();
        (
            held.unproven,
            held.proven.values().sum(),
            held.relayed.values().sum(),
        )
    }

    #[test]
    fn a_handshake_is_counted_by_where_it_came_from_until_it_is_dropped() {
        let counts = Arc::default();
        let source = DialedFrom::Proven("203.0.113.7".parse().unwrap());
        let take = |from| {
            HandshakePlace::take(&counts, from, None, None, || vec![[9; 32]])
                .ok()
                .unwrap()
        };
        let relayed = DialedFrom::Relayed(Some([7; 32]));
        let unproven = [take(DialedFrom::Unproven), take(DialedFrom::Unproven)];
        let proven = [take(source), take(source)];
        let relayed = [take(relayed), take(relayed)];
        assert_eq!(in_flight(&counts), (2, 2, 2));
        let [first, second] = unproven;
        drop(first);
        assert_eq!(in_flight(&counts), (1, 2, 2));
        drop(second);
        let [first, second] = proven;
        drop(first);
        assert_eq!(in_flight(&counts), (0, 1, 2));
        drop(second);
        let [first, second] = relayed;
        drop(first);
        assert_eq!(in_flight(&counts), (0, 0, 1));
        drop(second);
        assert_eq!(in_flight(&counts), (0, 0, 0));
        let held = counts.lock().unwrap();
        assert!(
            held.proven.is_empty() && held.relayed.is_empty() && held.meshes.is_empty(),
            "a source with no handshake in flight is forgotten"
        );
    }

    /// Owed release-readiness/t13/109: what counts as one source, and what a
    /// seat's shares turn away, each at its limit and one past it.
    #[test]
    fn a_seats_shares_by_source() {
        let ip = |ip: &str, validated| {
            let addr = SocketAddr::new(ip.parse().unwrap(), 4433);
            DialedFrom::of(&IncomingAddr::Ip(addr), validated)
        };
        for (one, other, same) in [
            ("203.0.113.7", "203.0.113.7", true),
            ("203.0.113.7", "203.0.113.8", false),
            ("::ffff:203.0.113.7", "203.0.113.7", true),
            ("2001:db8:1:2::1", "2001:db8:1:ffff:ffff::1", true),
            ("2001:db8:1::1", "2001:db8:2::1", false),
        ] {
            assert_eq!(ip(one, true) == ip(other, true), same, "{one} and {other}");
        }
        assert_eq!(ip("203.0.113.7", false), DialedFrom::Unproven);
        let dialer = random_secret().public();
        let relayed = IncomingAddr::Relay {
            url: "https://relay.example.test".parse().unwrap(),
            endpoint_id: dialer,
        };
        let from_dialer = DialedFrom::Relayed(Some(*dialer.as_bytes()));
        for validated in [false, true] {
            assert_eq!(DialedFrom::of(&relayed, validated), from_dialer);
        }

        let counts = Arc::default();
        let take = |from| {
            HandshakePlace::take(
                &counts,
                from,
                Some(SEAT_HANDSHAKE_SHARES),
                Some(SEAT_RELAYED_PER_ID),
                Vec::new,
            )
        };
        let mut held = Vec::new();
        for n in 1..=32 {
            let place = take(DialedFrom::Unproven);
            held.push(place.unwrap_or_else(|_| panic!("unproven dial {n}")));
        }
        assert!(matches!(take(DialedFrom::Unproven), Err(SourceGate::Retry)));
        for n in 1..=8 {
            let place = take(ip(&format!("2001:db8:1:{n}::1"), true));
            held.push(place.unwrap_or_else(|_| panic!("dial {n} of one source")));
        }
        let ninth = take(ip("2001:db8:1:9::1", true));
        assert!(matches!(ninth, Err(SourceGate::Refuse)));
        assert!(
            take(ip("2001:db8:2::1", true)).is_ok(),
            "another source gets in"
        );
        for n in 1..=32 {
            let place = take(from_dialer);
            held.push(place.unwrap_or_else(|_| panic!("relayed dial {n}")));
        }
        assert!(matches!(
            take(from_dialer),
            Err(SourceGate::LeaveUnanswered)
        ));
        for n in 1..=32 {
            let place = take(DialedFrom::Relayed(Some([7; 32])));
            held.push(place.unwrap_or_else(|_| panic!("dial {n} of another id")));
        }
        assert_eq!(in_flight(&counts), (32, 8, MAX_INFLIGHT_HANDSHAKES));
    }

    /// Direct dials together, proven or not, hold 48 of the 64 slots, and the next
    /// is left unanswered whatever its own share says; relayed ones still get the
    /// other 16. A place given back lets a direct dial in again, one that a relayed
    /// dial gives back does not. An endpoint with no share for relayed ids, the
    /// snapshot door's, has no such part.
    #[test]
    fn direct_dials_hold_no_more_than_their_part_of_the_slots() {
        let source = |n: u8| DialedFrom::Proven(IpAddr::V4(Ipv4Addr::new(203, 0, 113, n)));
        for shares in [Some(SEAT_HANDSHAKE_SHARES), None] {
            let counts = Arc::default();
            let take = |from| {
                HandshakePlace::take(&counts, from, shares, Some(SEAT_RELAYED_PER_ID), Vec::new)
            };
            let mut held = Vec::new();
            for n in 1..=48u8 {
                let from = match n {
                    1..=32 => DialedFrom::Unproven,
                    _ => source(n.div_ceil(8)),
                };
                held.push(take(from).unwrap_or_else(|_| panic!("direct dial {n}")));
            }
            // The first is over the share of the unproven, the second over its
            // source's, the third over none.
            for from in [DialedFrom::Unproven, source(5), source(99)] {
                assert!(
                    matches!(take(from), Err(SourceGate::DirectFull)),
                    "{from:?}, {shares:?}"
                );
            }
            let mut relayed = Vec::new();
            for n in 1..=16 {
                let place = take(DialedFrom::Relayed(Some([7; 32])));
                relayed.push(place.unwrap_or_else(|_| panic!("relayed dial {n}")));
            }
            assert_eq!(in_flight(&counts), (32, 16, 16));
            relayed.pop();
            assert!(matches!(take(source(99)), Err(SourceGate::DirectFull)));
            held.pop();
            assert!(take(source(99)).is_ok(), "a place given back, {shares:?}");
        }

        let counts = Arc::default();
        let door = || HandshakePlace::take(&counts, DialedFrom::Unproven, None, None, Vec::new);
        let held: Vec<_> = (0..MAX_INFLIGHT_HANDSHAKES).map(|_| door()).collect();
        assert!(held.iter().all(Result::is_ok), "the snapshot door's");
    }

    /// One endpoint id holds as many relayed handshakes as its share, and its next
    /// dial is left unanswered; another id's is taken, and so is this one's once a
    /// place is given back. An address that names no id has no share.
    #[test]
    fn one_endpoint_id_holds_no_more_relayed_handshakes_than_its_share() {
        let counts = Arc::default();
        let take = |from| HandshakePlace::take(&counts, from, None, Some(4), Vec::new);
        let (one, other) = ([1; 32], [2; 32]);
        let mut held = Vec::new();
        for n in 1..=4 {
            let place = take(DialedFrom::Relayed(Some(one)));
            held.push(place.unwrap_or_else(|_| panic!("relayed dial {n}")));
        }
        let over = take(DialedFrom::Relayed(Some(one)));
        assert!(matches!(over, Err(SourceGate::LeaveUnanswered)));
        assert!(take(DialedFrom::Relayed(Some(other))).is_ok());
        for n in 1..=5 {
            let place = take(DialedFrom::Relayed(None));
            held.push(place.unwrap_or_else(|_| panic!("dial {n} with no id")));
        }
        held.remove(0);
        assert!(take(DialedFrom::Relayed(Some(one))).is_ok());
    }

    /// One mesh holds as many relayed handshakes as its share, whichever endpoints
    /// dial, and the next is left unanswered; another mesh's is taken. A dial that two
    /// meshes let in is counted in the one that holds fewer, so it is turned away
    /// only once both are full.
    #[test]
    fn one_mesh_holds_no_more_relayed_handshakes_than_its_share() {
        let counts = Arc::default();
        let mut ids = 0u8..;
        let mut take = |meshes: &[[u8; 32]]| {
            let id = [ids.next().unwrap(); 32];
            HandshakePlace::take(
                &counts,
                DialedFrom::Relayed(Some(id)),
                None,
                Some(4),
                || meshes.to_vec(),
            )
        };
        let (one, other) = ([1; 32], [2; 32]);
        let mut held = Vec::new();
        for n in 1..=16 {
            let place = take(&[one]);
            held.push(place.unwrap_or_else(|_| panic!("dial {n} of one mesh")));
        }
        assert!(matches!(take(&[one]), Err(SourceGate::LeaveUnanswered)));
        for n in 1..=16 {
            let place = take(&[one, other]);
            held.push(place.unwrap_or_else(|_| panic!("dial {n} that both let in")));
        }
        assert_eq!(
            counts.lock().unwrap().meshes,
            HashMap::from([(one, 16), (other, 16)])
        );
        assert!(matches!(
            take(&[one, other]),
            Err(SourceGate::LeaveUnanswered)
        ));
        held.remove(0);
        assert!(take(&[one]).is_ok(), "a place given back");
    }

    /// Once 48 of the 64 slots are held, by relayed and direct dials together, a mesh
    /// that holds one gets no more, and one that holds none still gets its first.
    /// Where the view names no mesh, as on a seat and on a relay of one mesh, the
    /// rule is not asked.
    #[test]
    fn the_last_slots_go_to_meshes_that_hold_none() {
        let counts = Arc::default();
        let mut ids = 0u8..;
        let mut take = |from: Option<DialedFrom>, meshes: &[[u8; 32]]| {
            let id = [ids.next().unwrap(); 32];
            let from = from.unwrap_or(DialedFrom::Relayed(Some(id)));
            HandshakePlace::take(&counts, from, None, Some(4), || meshes.to_vec())
        };
        let mut held = Vec::new();
        for n in 1..=47 {
            // Two meshes at their share, one a dial short of it, and a direct one.
            let place = match n {
                1..=16 => take(None, &[[1; 32]]),
                17..=32 => take(None, &[[2; 32]]),
                33..=46 => take(None, &[[3; 32]]),
                _ => take(Some(DialedFrom::Unproven), &[]),
            };
            held.push(place.unwrap_or_else(|_| panic!("dial {n}")));
        }
        held.push(take(None, &[[3; 32]]).unwrap_or_else(|_| panic!("the 48th")));
        assert!(
            matches!(take(None, &[[3; 32]]), Err(SourceGate::LeaveUnanswered)),
            "a mesh that holds 15 is under its share, and gets no 49th"
        );
        for mesh in 4..=19 {
            let place = take(None, &[[mesh; 32]]);
            held.push(place.unwrap_or_else(|_| panic!("the first dial of mesh {mesh}")));
        }
        assert_eq!(counts.lock().unwrap().all(), MAX_INFLIGHT_HANDSHAKES);

        assert!(take(None, &[]).is_ok(), "a view that names no mesh");
        assert!(
            take(Some(DialedFrom::Unproven), &[]).is_ok(),
            "a direct dial"
        );
    }

    /// Owed release-readiness/t13/109: on a seat's endpoint the 32nd dial that
    /// proves nothing is taken as it always was, and from the 33rd on such a
    /// dial takes no slot. An honest dialer still connects: it answers the Retry.
    #[tokio::test]
    async fn the_33rd_unproven_dial_is_asked_to_prove_its_address_and_the_32nd_is_not() {
        let rig = CapRig::start_seat().await;
        let (server, cap) = (&rig.server, &rig.server.recipe.source_cap);
        let started = || server.handshakes_started.load(Ordering::Relaxed);
        let v4 = rig.server.bound_sockets()[0];
        let (_first, _passed) = stalled_dialers(32, false, server.local_id(), v4).await;
        until("32 dials decided", || {
            started() + cap.retried() as usize >= 32
        })
        .await;
        assert_eq!((started(), cap.retried()), (32, 0));
        let (_more, _passed) = stalled_dialers(32, false, server.local_id(), v4).await;
        until("64 dials decided", || {
            started() + cap.retried() as usize >= 64
        })
        .await;
        assert_eq!((started(), cap.retried()), (32, 32));

        let _honest = rig.dial().await.expect("an honest dial proves its address");
        assert_eq!(started(), 33);
        assert_eq!(cap.refused(), 0);
    }

    /// Owed release-readiness/t13/109: a stranger with one address, and forged
    /// ones beside it, cannot hold every slot of a seat. 32 dialers that prove
    /// nothing hold the unproven share, 40 more from 127.0.0.1 prove their
    /// address and stall, and a dialer from another source still connects, well
    /// within the handshake deadline.
    #[tokio::test]
    async fn one_proven_source_cannot_hold_the_last_slot() {
        let rig = CapRig::start_seat().await;
        let (server, cap) = (&rig.server, &rig.server.recipe.source_cap);
        let started = || server.handshakes_started.load(Ordering::Relaxed);
        let bound = server.bound_sockets();
        let v4 = *bound.iter().find(|a| a.is_ipv4()).expect("a v4 socket");
        let v6 = bound.iter().find(|a| a.is_ipv6()).expect("a v6 socket");
        let (_forged, _passed) = stalled_dialers(32, false, server.local_id(), v4).await;
        until("the unproven share is held", || started() == 32).await;
        let (_proven, mut proved) = stalled_dialers(40, true, server.local_id(), v4).await;
        for _ in 0..40 {
            tokio::time::timeout(Duration::from_secs(10), proved.recv())
                .await
                .expect("rig: every dialer proves its address")
                .expect("rig: a forwarder ended early");
        }
        until("the proven dials decided", || {
            started() + cap.refused() as usize >= MAX_INFLIGHT_HANDSHAKES
        })
        .await;

        let member = raw_stranger_endpoint(random_secret()).await;
        let addr = EndpointAddr::new(iroh::PublicKey::from_bytes(&server.local_id()).unwrap())
            .with_ip_addr((std::net::Ipv6Addr::LOCALHOST, v6.port()).into());
        let _conn = tokio::time::timeout(Duration::from_secs(10), member.connect(addr, ALPN))
            .await
            .expect("a dial from another source finds a slot")
            .expect("a dial from another source is admitted");
        assert_eq!(started(), 32 + 8 + 1);
        assert_eq!(server.handshakes_expired.load(Ordering::Relaxed), 0);
    }

    /// Every direct dial proves its address, and a source holds one handshake.
    const ONE_PER_SOURCE: Option<HandshakeShares> = Some(HandshakeShares {
        unproven: 0,
        per_source: 1,
    });

    /// A handshake that completes, or that the admission hook refuses, gives its
    /// source's place back: the address's next dial is taken. The first
    /// connection stays open throughout, so the count is of handshakes, not of
    /// connections.
    #[tokio::test]
    async fn a_finished_and_a_refused_handshake_each_give_the_place_back() {
        let rig = CapRig::start_sharing(SourceCap::off(), ONE_PER_SOURCE).await;
        let freed = || in_flight(&rig.server.handshake_counts) == (0, 0, 0);
        let _first = rig.dial().await.expect("the first dial");
        rig.until_held(1).await;
        until("the finished handshake's place given back", freed).await;
        let _second = rig.dial().await.expect("after a finished handshake");
        rig.until_held(2).await;

        let asked = rig.asked();
        rig.view.refuse_first.store(asked + 1, Ordering::Relaxed);
        // The client's side can finish before the server's hook refuses it.
        if let Ok((_client, conn)) = rig.dial().await {
            tokio::time::timeout(Duration::from_secs(10), conn.closed())
                .await
                .expect("the hook's refusal closes the connection");
        }
        assert_eq!(rig.asked(), asked + 1, "the attempt reached the hook");
        until("the refused handshake's place given back", freed).await;
        let _third = rig.dial().await.expect("after a refused handshake");
        rig.until_held(3).await;
        assert_eq!(rig.server.recipe.source_cap.refused(), 0);
    }

    /// A direct handshake that ends by itself is counted as resolved, however
    /// it ends: completed, refused by the admission hook, or failed for a
    /// protocol the endpoint does not serve.
    #[tokio::test]
    async fn a_direct_handshake_that_ends_by_itself_is_counted_as_resolved() {
        let rig = CapRig::start_sharing(SourceCap::off(), ONE_PER_SOURCE).await;
        let resolved = || rig.server.handshakes_counted();
        assert_eq!(resolved(), 0);
        let _first = rig.dial().await.expect("the first dial");
        rig.until_held(1).await;
        until("the completed handshake counted", || resolved() == 1).await;

        let asked = rig.asked();
        rig.view.refuse_first.store(asked + 1, Ordering::Relaxed);
        // The client's side can finish before the server's hook refuses it.
        if let Ok((_client, conn)) = rig.dial().await {
            tokio::time::timeout(Duration::from_secs(10), conn.closed())
                .await
                .expect("the hook's refusal closes the connection");
        }
        assert_eq!(rig.asked(), asked + 1, "the attempt reached the hook");
        until("the refused handshake counted", || resolved() == 2).await;
        slots_come_back(&rig.server).await;

        assert!(rig.dial_alpn(b"proxenos/not-served/1").await.is_err());
        until("the failed handshake counted", || resolved() == 3).await;
        assert_eq!(rig.server.handshakes_expired.load(Ordering::Relaxed), 0);
    }

    /// Which handshakes count beside the relay's own count of connections.
    #[test]
    fn a_relayed_handshake_counts_unless_it_completed_under_the_relays_id() {
        let [a, b] = [1u8, 2].map(|seed| iroh::SecretKey::from_bytes(&[seed; 32]).public());
        for (relay_named, completed_as, counts) in [
            // Direct: however it ended.
            (None, Some(a), true),
            (None, None, true),
            // By relay: under the relay's id, under another, refused or failed.
            (Some(a), Some(a), false),
            (Some(a), Some(b), true),
            (Some(a), None, true),
        ] {
            assert_eq!(
                counts_apart(relay_named, completed_as),
                counts,
                "{relay_named:?} {completed_as:?}"
            );
        }
    }

    /// Whose ended handshake gives its slot back at once.
    #[test]
    fn a_slot_comes_back_at_once_for_a_member_or_the_id_the_relay_named() {
        let [member, a, b] =
            [1u8, 2, 3].map(|seed| iroh::SecretKey::from_bytes(&[seed; 32]).public());
        for (relay_named, completed_as, at_once) in [
            // Direct: a member's, a stranger's, refused or failed.
            (None, Some(member), true),
            (None, Some(a), false),
            (None, None, false),
            // By relay: under the relay's id, a member's or another, refused or failed.
            (Some(a), Some(a), true),
            (Some(a), Some(member), true),
            (Some(a), Some(b), false),
            (Some(a), None, false),
            (Some(member), None, false),
        ] {
            assert_eq!(
                slot_comes_back_at_once(relay_named, completed_as, |id| id == member.as_bytes()),
                at_once,
                "{relay_named:?} {completed_as:?}"
            );
        }
    }

    /// Waits until no handshake holds a slot of `server`'s.
    async fn slots_come_back(server: &IrohTransport) {
        tokio::time::timeout(Duration::from_secs(20), async {
            while in_flight(&server.handshake_counts) != (0, 0, 0) {
                tokio::time::sleep(Duration::from_millis(25)).await;
            }
        })
        .await
        .expect("every slot comes back");
    }

    /// Waits until one handshake of `rig`'s has ended, on its own or by its
    /// deadline, and then until its slot has come back.
    async fn one_ends_and_its_slot_comes_back(rig: &CapRig) {
        one_handshake_ends(rig).await;
        slots_come_back(&rig.server).await;
    }

    async fn one_handshake_ends(rig: &CapRig) {
        let ended = || {
            let by_deadline = rig.server.handshakes_expired.load(Ordering::Relaxed);
            rig.server.handshakes_counted() + by_deadline as u64
        };
        tokio::time::timeout(Duration::from_secs(20), async {
            while ended() == 0 {
                tokio::time::sleep(Duration::from_millis(25)).await;
            }
        })
        .await
        .expect("the handshake ends");
        assert_eq!(ended(), 1);
    }

    /// A handshake that the server fails, that the dialer fails or that the
    /// admission hook refuses keeps its slot for three seconds after its end.
    /// Each bound is read from before the dial, so a slow machine cannot fail it.
    #[tokio::test]
    async fn an_ended_handshake_keeps_its_slot_for_three_seconds() {
        let fresh = || CapRig::start_sharing(SourceCap::off(), ONE_PER_SOURCE);

        let rig = fresh().await;
        let began = Instant::now();
        assert!(rig.dial_alpn(b"proxenos/not-served/1").await.is_err());
        one_ends_and_its_slot_comes_back(&rig).await;
        assert!(
            began.elapsed() >= ENDED_HANDSHAKE_HOLD,
            "the server failed it"
        );

        let rig = fresh().await;
        let began = Instant::now();
        let elsewhere =
            EndpointAddr::new(random_secret().public()).with_ip_addr(rig.server.bound_sockets()[0]);
        let dialer = raw_stranger_endpoint(random_secret()).await;
        let dial = tokio::time::timeout(Duration::from_secs(10), dialer.connect(elsewhere, ALPN));
        assert!(dial.await.expect("the dial ends").is_err(), "another key");
        one_ends_and_its_slot_comes_back(&rig).await;
        assert!(
            began.elapsed() >= ENDED_HANDSHAKE_HOLD,
            "the dialer failed it"
        );

        let rig = fresh().await;
        rig.view.refuse_first.store(1, Ordering::Relaxed);
        let began = Instant::now();
        // The client's side can finish before the server's hook refuses it.
        let _refused = rig.dial().await;
        one_ends_and_its_slot_comes_back(&rig).await;
        assert_eq!(
            (rig.asked(), rig.held().await),
            (1, 0),
            "the hook refused it"
        );
        assert!(
            began.elapsed() >= ENDED_HANDSHAKE_HOLD,
            "the hook refused it"
        );
    }

    /// The three seconds run from the handshake's end, not from its start: one
    /// that its deadline ends after four seconds keeps its slot for seven.
    #[tokio::test]
    async fn a_handshake_that_ends_late_keeps_its_slot_from_its_end() {
        let deadline = Duration::from_secs(4);
        let rig = one_per_source_until(deadline).await;
        let began = Instant::now();
        drop(stall_one(&rig).await);
        one_ends_and_its_slot_comes_back(&rig).await;
        assert_eq!(rig.server.handshakes_expired.load(Ordering::Relaxed), 1);
        let kept = began.elapsed();
        assert!(kept >= deadline + ENDED_HANDSHAKE_HOLD, "{kept:?}");
    }

    /// A finished handshake under a member's id has given its slot back by the time
    /// its connection is handed on. Where the view knows no members, as the
    /// snapshot door's, it keeps the slot and its source's share, also when the
    /// connection has closed; the connection itself does not wait.
    #[tokio::test]
    async fn a_finished_handshake_keeps_its_slot_only_for_a_stranger() {
        let rig = CapRig::start_sharing(SourceCap::off(), ONE_PER_SOURCE).await;
        let _open = rig.dial().await.expect("a member's dial");
        rig.until_held(1).await;
        assert_eq!(in_flight(&rig.server.handshake_counts), (0, 0, 0));

        let cap = SourceCap::new(1);
        let mut rig = CapRig::start(cap.clone()).await;
        rig.view.knows_nobody.store(true, Ordering::Relaxed);
        rig.keeps_slots_for_a_minute();
        let (client, conn) = rig.dial().await.expect("a stranger's dial");
        rig.until_held(1).await;
        conn.close(0u32.into(), b"done");
        client.close().await;
        // The connection's own part of the share goes within these two seconds.
        for _ in 0..80 {
            assert_eq!(in_flight(&rig.server.handshake_counts), (0, 1, 0));
            assert_eq!(cap.live_sources(), 1, "the share is kept with the slot");
            tokio::time::sleep(Duration::from_millis(25)).await;
        }
        rig.gives_the_kept_slots_back().await;
        until("the source's share released", || cap.live_sources() == 0).await;
        let _again = rig.dial().await.expect("the address may connect again");
    }

    /// While every slot is held a dial is left unanswered: it does not wait in the
    /// endpoint's queue, and it is not refused. Dialers whose forwarders pass one
    /// datagram and an honest one come while 64 ended handshakes keep the slots;
    /// once those are back only the honest one is taken, since it sends again.
    #[tokio::test]
    async fn a_dial_that_finds_every_slot_held_is_left_unanswered() {
        let mut server = IrohTransport::bind_at(
            random_secret(),
            vec![ALPN.to_vec()],
            RelayMode::Disabled,
            AdmissionHook::with_view(Arc::new(CountingView::default())),
            BindAddr::Exactly(SocketAddr::from((Ipv4Addr::LOCALHOST, 0))),
            None,
            SourceCap::off(),
            None,
        )
        .await
        .unwrap();
        server.handshake_deadline = Duration::from_secs(2);
        let lines = Lines::default();
        let _guard = lines.capture(tracing::Level::DEBUG);
        let mut rig = CapRig::around(Arc::new(server), Arc::default());
        rig.keeps_slots_for_a_minute();
        let (id, v4) = (rig.server.local_id(), rig.server.bound_sockets()[0]);
        let ended = || rig.server.handshakes_expired.load(Ordering::Relaxed);
        // Each time more than are needed: the way to the server may lose a dial's one
        // datagram.
        let (_first, _passed) = stalled_dialers(8, false, id, v4).await;
        until("four slots are kept by ended handshakes", || ended() >= 4).await;
        let (_rest, _passed) = stalled_dialers(MAX_INFLIGHT_HANDSHAKES, false, id, v4).await;
        until("every slot is kept by an ended handshake", || {
            ended() == MAX_INFLIGHT_HANDSHAKES
        })
        .await;
        // Never 64 in flight at once: the line counts the kept slots too.
        let full = lines.with("every inbound mesh handshake slot is held");
        assert_eq!(full.len(), 1, "{full:?}");

        let unanswered = || {
            let line = "left unanswered: every handshake slot is held";
            lines.with(line).len()
        };
        let before = unanswered();
        let (_over, _passed) = stalled_dialers(16, false, id, v4).await;
        until("eight more are left unanswered", || {
            unanswered() >= before + 8
        })
        .await;
        // The rest of them are here by then, so the next one is the honest one.
        tokio::time::sleep(Duration::from_secs(1)).await;
        let before = unanswered();
        let honest = tokio::spawn(async move {
            let client = raw_stranger_endpoint(random_secret()).await;
            let addr = EndpointAddr::new(iroh::PublicKey::from_bytes(&id).unwrap());
            let dial = client.connect(addr.with_ip_addr(v4), ALPN);
            let conn = tokio::time::timeout(Duration::from_secs(40), dial).await;
            (client, conn)
        });
        until("so is the honest one", || unanswered() > before).await;
        rig.gives_the_kept_slots_back().await;
        let (_client, conn) = honest.await.unwrap();
        let _honest = conn
            .expect("the dial ends")
            .expect("it gets in once a slot is back");
        rig.until_held(1).await;
        assert_eq!(
            rig.server.handshakes_started.load(Ordering::Relaxed),
            MAX_INFLIGHT_HANDSHAKES + 1
        );
        assert_eq!(
            rig.server.recipe.source_cap.refused(),
            0,
            "no answer at all"
        );
    }

    /// The same on a seat once direct dials hold their 48 slots, ended ones
    /// included: the next ones are left unanswered, neither asked for a proof nor
    /// refused, and the log says once that it is their part that is held. An honest
    /// dial sends again and gets in when a slot is back.
    #[tokio::test]
    async fn a_direct_dial_past_the_direct_part_is_left_unanswered_and_the_log_says_so() {
        let mut server = IrohTransport::bind_at(
            random_secret(),
            vec![ALPN.to_vec()],
            RelayMode::Disabled,
            AdmissionHook::with_view(Arc::new(CountingView::default())),
            BindAddr::Exactly(SocketAddr::from((Ipv4Addr::LOCALHOST, 0))),
            None,
            SourceCap::off(),
            Some(HandshakeShares {
                unproven: MAX_DIRECT_HANDSHAKES,
                ..SEAT_HANDSHAKE_SHARES
            }),
        )
        .await
        .unwrap();
        server.handshake_deadline = Duration::from_secs(2);
        let lines = Lines::default();
        let _guard = lines.capture(tracing::Level::DEBUG);
        let mut rig = CapRig::around(Arc::new(server), Arc::default());
        rig.keeps_slots_for_a_minute();
        let (id, v4) = (rig.server.local_id(), rig.server.bound_sockets()[0]);
        // More than are needed: the way to the seat may lose a dial's one datagram.
        let (_stalled, _passed) = stalled_dialers(MAX_DIRECT_HANDSHAKES + 8, false, id, v4).await;
        until("the direct part is kept by ended handshakes", || {
            rig.server.handshakes_expired.load(Ordering::Relaxed) == MAX_DIRECT_HANDSHAKES
        })
        .await;

        let unanswered = || {
            let line = "left unanswered: every handshake slot for direct dials is held";
            lines.with(line).len()
        };
        let before = unanswered();
        let (_over, _passed) = stalled_dialers(16, false, id, v4).await;
        until("eight more are left unanswered", || {
            unanswered() >= before + 8
        })
        .await;
        // The rest of them are here by then, so the next one is the honest one.
        tokio::time::sleep(Duration::from_secs(1)).await;
        let before = unanswered();
        let honest = tokio::spawn(async move {
            let client = raw_stranger_endpoint(random_secret()).await;
            let addr = EndpointAddr::new(iroh::PublicKey::from_bytes(&id).unwrap());
            let dial = client.connect(addr.with_ip_addr(v4), ALPN);
            let conn = tokio::time::timeout(Duration::from_secs(40), dial).await;
            (client, conn)
        });
        until("so is the honest one", || unanswered() > before).await;
        let cap = &rig.server.recipe.source_cap;
        assert_eq!((cap.retried(), cap.refused()), (0, 0), "no answer at all");
        let part = lines.with("every inbound mesh handshake slot for direct connections is held");
        assert_eq!(part.len(), 1, "{part:?}");
        assert!(part[0].contains(" WARN mesh: "), "{part:?}");
        assert!(
            part[0].contains("unproven=48 proven=0 relayed=0"),
            "{part:?}"
        );
        assert!(!part[0].contains("127.0.0.1"), "{part:?}");
        let every = lines.with("every inbound mesh handshake slot is held");
        assert_eq!(every, Vec::<String>::new(), "16 are free");

        rig.gives_the_kept_slots_back().await;
        let (_client, conn) = honest.await.unwrap();
        let _honest = conn
            .expect("the dial ends")
            .expect("it gets in once a slot is back");
        assert_eq!(
            rig.server.handshakes_started.load(Ordering::Relaxed),
            MAX_DIRECT_HANDSHAKES + 1
        );
    }

    /// Ended handshakes count for their source: after as many failed dials as its
    /// share of eight the address's next one is refused, and a dial from another
    /// source is taken.
    #[tokio::test]
    async fn failed_dials_of_one_source_use_up_its_share_and_no_others() {
        let server = IrohTransport::bind_at(
            random_secret(),
            vec![ALPN.to_vec()],
            RelayMode::Disabled,
            AdmissionHook::with_view(Arc::new(CountingView::default())),
            BindAddr::LoopbackOnly,
            None,
            SourceCap::off(),
            Some(HandshakeShares {
                unproven: 0,
                ..SEAT_HANDSHAKE_SHARES
            }),
        )
        .await
        .unwrap();
        let bound = server.bound_sockets();
        let v4 = *bound.iter().find(|a| a.is_ipv4()).expect("a v4 socket");
        let v6 = bound.iter().find(|a| a.is_ipv6()).expect("a v6 socket");
        let v6 = SocketAddr::from((std::net::Ipv6Addr::LOCALHOST, v6.port()));
        let rig = CapRig::around(Arc::new(server), Arc::default());
        rig.keeps_slots_for_a_minute();
        let id = iroh::PublicKey::from_bytes(&rig.server.local_id()).unwrap();
        let dial = |to: SocketAddr, alpn: &'static [u8]| async move {
            let dialer = raw_stranger_endpoint(random_secret()).await;
            let addr = EndpointAddr::new(id).with_ip_addr(to);
            let dial = tokio::time::timeout(Duration::from_secs(10), dialer.connect(addr, alpn));
            dial.await
                .expect("the dial ends")
                .map(|conn| (dialer, conn))
        };
        let failed = (0..8).map(|_| dial(v4, b"proxenos/not-served/1"));
        for failed in futures_util::future::join_all(failed).await {
            assert!(failed.is_err(), "a protocol that is not served");
        }
        assert_eq!(in_flight(&rig.server.handshake_counts), (0, 8, 0));
        assert!(dial(v4, ALPN).await.is_err(), "the ninth of one source");
        assert!(rig.server.recipe.source_cap.refused() >= 1);
        let _other = dial(v6, ALPN).await.expect("another source's dial");
    }

    /// After a rebind the successor takes dials at once, also while an ended
    /// handshake of the endpoint before it still keeps its slot.
    #[tokio::test]
    async fn a_rebind_does_not_wait_for_the_slots_that_ended_handshakes_keep() {
        let two = Some(HandshakeShares {
            unproven: 0,
            per_source: 2,
        });
        let rig = CapRig::start_sharing(SourceCap::off(), two).await;
        rig.keeps_slots_for_a_minute();
        assert!(rig.dial_alpn(b"proxenos/not-served/1").await.is_err());
        one_handshake_ends(&rig).await;
        // The rebind itself returns only when the old endpoint has closed.
        let (server, before) = (rig.server.clone(), rig.server.bound_sockets());
        let rebind = tokio::spawn(async move { server.rebind(RelayMode::Disabled).await });
        until("the successor is bound", || {
            rig.server.bound_sockets() != before
        })
        .await;
        let _next = rig.dial().await.expect("the successor's first dial");
        rig.until_held(1).await;
        assert_eq!(
            in_flight(&rig.server.handshake_counts),
            (0, 1, 0),
            "the ended handshake still keeps its slot"
        );
        let rebound = rebind.await.expect("the rebind's task");
        rebound.expect("an OS-chosen port rebinds");
    }

    /// A dropped transport gives back at once what ended handshakes keep.
    #[tokio::test]
    async fn a_dropped_transport_keeps_no_ended_handshakes_slot() {
        let mut rig = CapRig::start_sharing(SourceCap::off(), ONE_PER_SOURCE).await;
        let counts = rig.server.handshake_counts.clone();
        rig.keeps_slots_for_a_minute();
        assert!(rig.dial_alpn(b"proxenos/not-served/1").await.is_err());
        one_handshake_ends(&rig).await;
        rig.task.abort();
        let _ = (&mut rig.task).await;
        assert_eq!(in_flight(&counts), (0, 1, 0));
        drop(rig);
        assert_eq!(in_flight(&counts), (0, 0, 0));
    }

    /// A handshake the deadline ends is not counted as resolved; the next one
    /// from the same source, which completes, is.
    #[tokio::test]
    async fn a_handshake_the_deadline_ends_is_not_counted_as_resolved() {
        let rig = one_per_source_until(Duration::from_secs(3)).await;
        drop(stall_one(&rig).await);
        until("the deadline ended the stalled handshake", || {
            rig.server.handshakes_expired.load(Ordering::Relaxed) == 1
        })
        .await;
        assert_eq!(rig.server.handshakes_counted(), 0);
        slots_come_back(&rig.server).await;
        let _next = rig.dial().await.expect("after the deadline");
        until("the completed handshake counted", || {
            rig.server.handshakes_counted() == 1
        })
        .await;
    }

    /// A handshake that fails by itself, for a protocol the endpoint does not
    /// serve, gives its source's place back.
    #[tokio::test]
    async fn a_handshake_that_fails_by_itself_gives_its_place_back() {
        let rig = CapRig::start_sharing(SourceCap::off(), ONE_PER_SOURCE).await;
        assert!(rig.dial_alpn(b"proxenos/not-served/1").await.is_err());
        assert_eq!(rig.server.handshakes_started.load(Ordering::Relaxed), 1);
        until("the failed handshake's place given back", || {
            in_flight(&rig.server.handshake_counts) == (0, 0, 0)
        })
        .await;
        assert_eq!(rig.asked(), 0, "the attempt never reached the hook");
        let _next = rig.dial().await.expect("after a failed handshake");
        rig.until_held(1).await;
        assert_eq!(rig.server.recipe.source_cap.refused(), 0);
    }

    /// A stalled handshake holds its source's one place, so the address's next
    /// dial is refused; the deadline ends it, and the place comes back after that.
    #[tokio::test]
    async fn a_handshake_the_deadline_ends_gives_its_place_back() {
        let rig = one_per_source_until(Duration::from_secs(3)).await;
        let stalled = stall_one(&rig).await;
        assert!(
            rig.dial().await.is_err(),
            "a second handshake of a source at its limit was taken"
        );
        assert!(rig.server.recipe.source_cap.refused() >= 1);
        // Its dialer would re-send, and could take the place again.
        drop(stalled);
        until("the place came back after the deadline", || {
            in_flight(&rig.server.handshake_counts) == (0, 0, 0)
        })
        .await;
        assert_eq!(rig.server.handshakes_expired.load(Ordering::Relaxed), 1);
        let _next = rig.dial().await.expect("after the deadline");
    }

    /// A caller that drops the `accept` future loses no place: the transport
    /// keeps the handshake, and the next `accept` ends it by its deadline.
    #[tokio::test]
    async fn a_dropped_accept_future_loses_no_place() {
        let mut rig = one_per_source_until(Duration::from_secs(3)).await;
        drop(stall_one(&rig).await);
        rig.task.abort();
        let _ = (&mut rig.task).await;
        assert_eq!(in_flight(&rig.server.handshake_counts), (0, 1, 0));
        let accepting = rig.server.clone();
        rig.task = tokio::spawn(async move { while accepting.accept().await.is_ok() {} });
        until("the next accept gave the place back", || {
            in_flight(&rig.server.handshake_counts) == (0, 0, 0)
        })
        .await;
        assert_eq!(rig.server.handshakes_expired.load(Ordering::Relaxed), 1);
    }

    /// A rebind ends the old endpoint's handshakes, long before their deadline,
    /// and gives their places back.
    #[tokio::test]
    async fn a_rebind_gives_every_place_back() {
        let rig = CapRig::start_sharing(SourceCap::off(), ONE_PER_SOURCE).await;
        drop(stall_one(&rig).await);
        rig.server
            .rebind(RelayMode::Disabled)
            .await
            .expect("an OS-chosen port rebinds");
        until("the rebind gave the place back", || {
            in_flight(&rig.server.handshake_counts) == (0, 0, 0)
        })
        .await;
        let _next = rig.dial().await.expect("the successor takes the address");
        rig.until_held(1).await;
        assert_eq!(rig.server.handshakes_expired.load(Ordering::Relaxed), 0);
    }

    /// Dropping the transport ends its handshakes, long before their deadline,
    /// and gives their places back.
    #[tokio::test]
    async fn a_dropped_transport_gives_every_place_back() {
        let rig = CapRig::start_sharing(SourceCap::off(), ONE_PER_SOURCE).await;
        let counts = rig.server.handshake_counts.clone();
        drop(stall_one(&rig).await);
        drop(rig);
        until("the dropped transport gave the place back", || {
            in_flight(&counts) == (0, 0, 0)
        })
        .await;
    }

    /// An accepting endpoint with one place for each source, whose handshakes
    /// end after `deadline`.
    async fn one_per_source_until(deadline: Duration) -> CapRig {
        let mut server = IrohTransport::bind_at(
            random_secret(),
            vec![ALPN.to_vec()],
            RelayMode::Disabled,
            AdmissionHook::with_view(Arc::new(CountingView::default())),
            BindAddr::Exactly(SocketAddr::from((Ipv4Addr::LOCALHOST, 0))),
            None,
            SourceCap::off(),
            ONE_PER_SOURCE,
        )
        .await
        .unwrap();
        server.handshake_deadline = deadline;
        CapRig::around(Arc::new(server), Arc::default())
    }

    /// Starts one dialer that proves its address and stalls, and waits until
    /// its handshake holds a place.
    async fn stall_one(rig: &CapRig) -> tokio::task::JoinSet<()> {
        let v4 = rig.server.bound_sockets()[0];
        let (stalled, _passed) = stalled_dialers(1, true, rig.server.local_id(), v4).await;
        until("the stalled handshake holds its place", || {
            in_flight(&rig.server.handshake_counts) == (0, 1, 0)
        })
        .await;
        stalled
    }

    /// Which endpoint shares out its handshake slots, and how: a seat's by the
    /// address of a direct dial, a relay's coordinators' by the endpoint id of a
    /// relayed one. A relay's two endpoints keep the per-source cap they are given
    /// and share out nothing by address.
    #[tokio::test]
    async fn only_a_seats_endpoint_shares_out_its_handshake_slots() {
        let seat = CapRig::start_seat().await;
        assert_eq!(
            seat.server.recipe.handshake_shares,
            Some(HandshakeShares {
                unproven: 32,
                per_source: 8
            })
        );
        assert_eq!(seat.server.recipe.relayed_per_id, Some(32));
        let view = || Arc::new(CountingView::default());
        let coordinator = |exemption| {
            IrohTransport::bind_exempt(
                exemption,
                random_secret(),
                RelayMode::Disabled,
                view(),
                BindAddr::LoopbackOnly,
                None,
                SourceCap::off(),
            )
        };
        let hosted = coordinator(RegistrationExemption::HostedCoordinator);
        let single = coordinator(RegistrationExemption::SingleMeshCoordinator);
        let any_port = SocketAddr::from((Ipv4Addr::LOCALHOST, 0));
        let door =
            IrohTransport::bind_door(random_secret(), view(), any_port, SourceCap::off(), 16);
        for (relays, relayed_per_id, quic_limits) in [
            (
                hosted.await.unwrap(),
                Some(4),
                QuicLimits::HostedCoordinator,
            ),
            (single.await.unwrap(), Some(4), QuicLimits::Mesh),
            (
                door.await.unwrap(),
                None,
                QuicLimits::Door { request_cap: 16 },
            ),
        ] {
            let recipe = &relays.transport().recipe;
            assert_eq!(recipe.handshake_shares, None);
            assert_eq!(recipe.relayed_per_id, relayed_per_id);
            assert_eq!(recipe.quic_limits, quic_limits);
        }
        assert_eq!(seat.server.recipe.quic_limits, QuicLimits::Mesh);
    }

    #[test]
    fn the_full_slots_line_is_due_at_once_and_then_once_a_minute() {
        let last = Instant::now();
        for (what, last, after, due) in [
            ("never written", None, 0, true),
            ("just written", Some(last), 0, false),
            ("a second short", Some(last), 59, false),
            ("a minute on", Some(last), 60, true),
        ] {
            let now = last.unwrap_or_else(Instant::now) + Duration::from_secs(after);
            assert_eq!(full_slots_line_due(last, now), due, "{what}");
        }
    }

    /// A seat bound by our own constructor, and a member on a raw iroh
    /// connection to it: the raw side can open what this crate never does.
    struct UnreadRig {
        at_seat: Candidate,
        member: Connection,
        _seat: IrohTransport,
        _peer: Endpoint,
    }

    impl UnreadRig {
        async fn start(rebound: bool) -> Self {
            let (sk_seat, sk_peer) = (random_secret(), random_secret());
            let set = rule_set(&[(id_of(&sk_seat), true), (id_of(&sk_peer), true)]);
            let seat =
                IrohTransport::bind_local(sk_seat, vec![ALPN.to_vec()], AdmissionHook::new(set))
                    .await
                    .unwrap()
                    .0;
            if rebound {
                seat.rebind(RelayMode::Disabled).await.unwrap();
            }
            let peer = raw_stranger_endpoint(sk_peer).await;
            let addr = EndpointAddr::new(iroh::PublicKey::from_bytes(&seat.local_id()).unwrap())
                .with_ip_addr(seat.bound_sockets()[0]);
            let (at_seat, member) = tokio::time::timeout(Duration::from_secs(60), async {
                tokio::join!(seat.accept(), peer.connect(addr, ALPN))
            })
            .await
            .expect("no connection in time");
            Self {
                at_seat: at_seat.unwrap(),
                member: member.unwrap(),
                _seat: seat,
                _peer: peer,
            }
        }
    }

    /// `expected` streams both ways, each of them waited for as long as 60 s: the
    /// seat's word that there may be more can still be on its way. Fewer, if one of
    /// them does not open.
    async fn open(member: &Connection, expected: usize) -> (Vec<SendStream>, Vec<RecvStream>) {
        let d = Duration::from_secs(60);
        let (mut streams, mut answers) = (vec![], vec![]);
        while streams.len() < expected
            && let Ok(Ok((send, recv))) = tokio::time::timeout(d, member.open_bi()).await
        {
            streams.push(send);
            answers.push(recv);
        }
        (streams, answers)
    }

    /// Whether one more stream both ways opens within half a second, and whether a
    /// one-way stream does.
    async fn one_more(member: &Connection) -> (bool, bool) {
        let d = Duration::from_millis(500);
        let both_ways = tokio::time::timeout(d, member.open_bi()).await;
        let one_way = tokio::time::timeout(d, member.open_uni()).await;
        (both_ways.is_ok(), one_way.is_ok())
    }

    /// Write on every stream until `expected` bytes are out, for at most 60 s,
    /// and then until nothing more has gone out for 3 s. In that order, because
    /// a busy machine can stand still for seconds on the way to `expected`.
    /// Gives the bytes that the other side let go, and the writers, which hold
    /// the streams open.
    async fn fill(streams: Vec<SendStream>, expected: usize) -> (usize, tokio::task::JoinSet<()>) {
        let taken = Arc::new(AtomicUsize::new(0));
        let mut writers = tokio::task::JoinSet::new();
        for mut stream in streams {
            let taken = taken.clone();
            writers.spawn(async move {
                while let Ok(n) = stream.write(&[7u8; 64 * 1024]).await {
                    taken.fetch_add(n, Ordering::Relaxed);
                }
            });
        }
        let reached = async {
            while taken.load(Ordering::Relaxed) < expected {
                tokio::time::sleep(Duration::from_millis(50)).await;
            }
        };
        // Past the deadline the caller's assert shows how far it came.
        let _ = tokio::time::timeout(Duration::from_secs(60), reached).await;
        loop {
            let before = taken.load(Ordering::Relaxed);
            tokio::time::sleep(Duration::from_secs(3)).await;
            if taken.load(Ordering::Relaxed) == before {
                return (before, writers);
            }
        }
    }

    /// A seat that reads nothing takes 32 MiB on one connection and no more,
    /// over 100 streams both ways; a one-way stream does not open. A rebind
    /// keeps the limits.
    #[tokio::test]
    async fn unread_data_on_one_connection_stops_at_the_limit_also_after_a_rebind() {
        const LIMIT: usize = 32 * 1024 * 1024;
        for rebound in [false, true] {
            let rig = UnreadRig::start(rebound).await;
            let (streams, _answers) = open(&rig.member, 100).await;
            let opened = (streams.len(), one_more(&rig.member).await);
            assert_eq!(opened, (100, (false, false)), "rebound: {rebound}");
            let (taken, _writers) = fill(streams, LIMIT).await;
            assert_eq!(taken, LIMIT, "rebound: {rebound}");
        }
    }

    /// Until the hook has let it in, a peer has one stream and 64 KiB; then the
    /// whole limits. The seat's accept is dropped as soon as the handshake runs: the
    /// library ends the handshake without it, and the hook is asked only when
    /// somebody accepts again.
    #[tokio::test]
    async fn a_peer_has_one_stream_and_64_kib_until_it_is_let_in() {
        use futures_util::FutureExt as _;
        const FIRST: usize = 64 * 1024;
        const LIMIT: usize = 32 * 1024 * 1024;
        let (sk_seat, sk_peer) = (random_secret(), random_secret());
        let set = rule_set(&[(id_of(&sk_seat), true), (id_of(&sk_peer), true)]);
        let (mut seat, _registrar) =
            IrohTransport::bind_local(sk_seat, vec![ALPN.to_vec()], AdmissionHook::new(set))
                .await
                .unwrap();
        // Longer than all that this waits for before it accepts again.
        seat.handshake_deadline = Duration::from_secs(600);
        let peer = raw_stranger_endpoint(sk_peer).await;
        let addr = EndpointAddr::new(iroh::PublicKey::from_bytes(&seat.local_id()).unwrap())
            .with_ip_addr(seat.bound_sockets()[0]);
        let dial = tokio::spawn({
            let peer = peer.clone();
            async move { peer.connect(addr, ALPN).await }
        });
        let mut accepting = Box::pin(seat.accept());
        until("the handshake runs", || {
            assert!(
                (&mut accepting).now_or_never().is_none(),
                "let in too early"
            );
            seat.handshakes_started.load(Ordering::Relaxed) > 0
        })
        .await;
        drop(accepting);

        let member = tokio::time::timeout(Duration::from_secs(60), dial)
            .await
            .expect("the library ends the handshake by itself")
            .unwrap()
            .unwrap();
        let (streams, _first_answers) = open(&member, 1).await;
        let opened = (streams.len(), one_more(&member).await);
        assert_eq!(opened, (1, (false, false)), "before the hook");
        let (taken, writers) = fill(streams, FIRST).await;
        assert_eq!(taken, FIRST, "before the hook");
        // Ended, so that what it sends later is in no sum below.
        drop(writers);

        let _at_seat = tokio::time::timeout(Duration::from_secs(60), seat.accept())
            .await
            .expect("the hook lets a member in")
            .unwrap();
        let (streams, _answers) = open(&member, 99).await;
        let opened = (streams.len(), one_more(&member).await);
        assert_eq!(opened, (99, (false, false)), "beside the first");
        let (taken, _writers) = fill(streams, LIMIT - FIRST).await;
        assert_eq!(taken, LIMIT - FIRST, "beside what the first one holds");
    }

    /// The peer that a seat dialed has the whole limits too, whichever way it was
    /// dialed.
    #[tokio::test]
    async fn the_peer_that_a_seat_dialed_gets_the_whole_limits() {
        const LIMIT: usize = 32 * 1024 * 1024;
        for coordination in [false, true] {
            let (sk_seat, sk_peer) = (random_secret(), random_secret());
            let set = rule_set(&[(id_of(&sk_seat), true), (id_of(&sk_peer), true)]);
            let (seat, _registrar) =
                IrohTransport::bind_local(sk_seat, vec![], AdmissionHook::new(set))
                    .await
                    .unwrap();
            let peer = raw_stranger_endpoint(sk_peer).await;
            peer.set_alpns(vec![ALPN.to_vec(), COORD_ALPN.to_vec()]);
            let (id, hints) = (*peer.id().as_bytes(), peer.bound_sockets());
            let dial = async {
                if coordination {
                    seat.dial_coordination(id, None, &hints)
                        .await
                        .map(Arc::from)
                } else {
                    seat.dial_for_test(id, &hints, ALPN).await
                }
            };
            let (dialed, member) = tokio::time::timeout(Duration::from_secs(60), async {
                tokio::join!(dial, async { peer.accept().await.unwrap().await.unwrap() })
            })
            .await
            .expect("no connection in time");
            let _dialed: Arc<dyn MeshConn> = dialed.unwrap();
            let (streams, _answers) = open(&member, 100).await;
            let opened = (streams.len(), one_more(&member).await);
            assert_eq!(
                opened,
                (100, (false, false)),
                "coordination: {coordination}"
            );
            let (taken, _writers) = fill(streams, LIMIT).await;
            assert_eq!(taken, LIMIT, "coordination: {coordination}");
        }
    }

    /// 23 full streams that nobody reads leave the next one running: a 24th
    /// carries 8 MiB, more than the room that is left (about 4.8 MB), so the
    /// seat has to announce new room while the 23 stay unread. One more full
    /// stream and it would not (`MESH_CONNECTION_WINDOW`).
    #[tokio::test]
    async fn streams_that_nobody_reads_do_not_hold_up_the_next_one() {
        use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
        let rig = UnreadRig::start(false).await;
        let (streams, _answers) = open(&rig.member, 23).await;
        let full = 23 * 1_250_000;
        let (taken, _writers) = fill(streams, full).await;
        assert_eq!(taken, full, "23 full streams");
        let ask = vec![5u8; 8 * 1024 * 1024];
        let exchange = async {
            let (mut send, mut recv) = rig.member.open_bi().await.unwrap();
            let mut unread = vec![];
            for _ in 0..23 {
                unread.push(rig.at_seat.conn.accept_stream().await.unwrap());
            }
            let mut asked = vec![0u8; ask.len()];
            // Side by side: the ask is larger than what may stay unread.
            let ((), mut last) =
                tokio::join!(async { send.write_all(&ask).await.unwrap() }, async {
                    let mut last = rig.at_seat.conn.accept_stream().await.unwrap();
                    last.read_exact(&mut asked).await.unwrap();
                    last
                });
            let mut answer = vec![0u8; 64 * 1024];
            last.write_all(&asked[..answer.len()]).await.unwrap();
            recv.read_exact(&mut answer).await.unwrap();
            (asked, answer)
        };
        let (asked, answer) = tokio::time::timeout(Duration::from_secs(60), exchange)
            .await
            .expect("the 24th stream stands still");
        assert!(
            asked == ask && answer == ask[..answer.len()],
            "the bytes changed"
        );
    }

    /// The other side of that number: with 24 full streams that nobody reads the
    /// next one stands still, because less is left than the step in which noq
    /// announces new room. Once one of the 24 is read, it goes on.
    #[tokio::test]
    async fn a_24th_full_stream_holds_up_the_others_until_one_is_read() {
        use tokio::io::AsyncReadExt as _;
        let rig = UnreadRig::start(false).await;
        let (streams, _answers) = open(&rig.member, 24).await;
        let full = 24 * 1_250_000;
        let (taken, _writers) = fill(streams, full).await;
        assert_eq!(taken, full, "24 full streams");
        let (mut send, _recv) = rig.member.open_bi().await.unwrap();
        let ask = vec![5u8; 8 * 1024 * 1024];
        let sent = ask.clone();
        let _writer = tokio::spawn(async move {
            send.write_all(&sent).await.unwrap();
            send
        });
        let mut unread = vec![];
        for _ in 0..24 {
            unread.push(rig.at_seat.conn.accept_stream().await.unwrap());
        }
        let read = async {
            let mut asked = vec![0u8; ask.len()];
            let mut last = rig.at_seat.conn.accept_stream().await.unwrap();
            last.read_exact(&mut asked).await.unwrap();
            asked
        };
        tokio::pin!(read);
        let still = tokio::time::timeout(Duration::from_secs(5), &mut read).await;
        assert!(
            still.is_err(),
            "the 25th stream went on beside 24 full ones"
        );
        // Its writer goes on for as long as somebody reads.
        let mut one = unread.pop().unwrap();
        let _reader = tokio::spawn(async move {
            let mut piece = vec![0u8; 64 * 1024];
            while one.read(&mut piece).await.is_ok_and(|n| n > 0) {}
        });
        let asked = tokio::time::timeout(Duration::from_secs(60), &mut read)
            .await
            .expect("the 25th stream stands still although one of the 24 is read");
        assert!(asked == ask, "the bytes changed");
    }

    /// What is read makes room again: 64 MiB, twice the connection's limit, go
    /// over one stream, read in pieces of 4 MiB, the largest frame of the
    /// coordination protocol and more than one stream may hold.
    #[tokio::test]
    async fn a_transfer_larger_than_the_limits_goes_through_while_it_is_read() {
        use tokio::io::AsyncReadExt as _;
        const PIECE: usize = 4 * 1024 * 1024;
        let rig = UnreadRig::start(false).await;
        let (mut send, _recv) = rig.member.open_bi().await.unwrap();
        let writer = tokio::spawn(async move {
            for n in 0..16u8 {
                send.write_all(&vec![n; PIECE]).await.unwrap();
            }
            send
        });
        let read = async {
            let mut stream = rig.at_seat.conn.accept_stream().await.unwrap();
            for n in 0..16u8 {
                let mut piece = vec![0u8; PIECE];
                stream.read_exact(&mut piece).await.unwrap();
                assert!(piece.iter().all(|b| *b == n), "piece {n}");
            }
        };
        tokio::time::timeout(Duration::from_secs(60), read)
            .await
            .expect("the transfer stands still");
        drop(writer.await.unwrap());
    }

    /// The limits, and iroh's own values beside them: a builder that started
    /// from noq's would lose the keep-alive and the path idle time. Read
    /// through the config's `Debug`, as it has no getters.
    #[test]
    fn the_mesh_config_sets_its_limits_and_keeps_iroh_s_other_values() {
        let shown = format!("{:?}", mesh_transport_config());
        for expected in [
            "max_concurrent_bidi_streams: 100,",
            "max_concurrent_uni_streams: 0,",
            " stream_receive_window: 1250000,",
            " receive_window: 33554432,",
            "datagram_receive_buffer_size: None,",
            "max_idle_timeout: Some(30000),",
            " keep_alive_interval: Some(5s),",
            "default_path_keep_alive_interval: Some(5s),",
            "default_path_max_idle_timeout: Some(15s),",
            "max_remote_nat_traversal_addresses: Some(32),",
        ] {
            assert!(shown.contains(expected), "no `{expected}` in {shown}");
        }
    }

    /// A mesh endpoint binds with the limits of a peer that is let in, but for two of
    /// them: the streams and the connection's window.
    #[test]
    fn a_mesh_endpoint_binds_with_one_stream_and_64_kib() {
        let whole = config_fields(mesh_transport_config());
        let first = config_fields(QuicLimits::Mesh.config());
        assert_eq!(whole.len(), first.len());
        let changed: Vec<_> = (whole.iter().zip(&first))
            .filter(|(whole, first)| whole != first)
            .map(|(_, first)| first.trim())
            .collect();
        assert_eq!(
            changed,
            ["max_concurrent_bidi_streams: 1", "receive_window: 65536"]
        );
    }

    /// Field for field, so that a new difference shows.
    fn config_fields(config: iroh::endpoint::QuicTransportConfig) -> Vec<String> {
        let shown = format!("{config:?}");
        let inside = shown.split_once('{').unwrap().1;
        inside.split(", ").map(str::to_string).collect()
    }

    /// The hosted coordinator's own limits, with everything else as the mesh's.
    #[test]
    fn the_hosted_coordinator_s_config_differs_from_the_mesh_s_in_four_limits() {
        let mesh = config_fields(mesh_transport_config());
        let hosted = config_fields(hosted_coordinator_transport_config());
        assert_eq!(mesh.len(), hosted.len());
        let changed: Vec<_> = (mesh.iter().zip(&hosted))
            .filter(|(mesh, hosted)| mesh != hosted)
            .map(|(_, hosted)| hosted.trim())
            .collect();
        assert_eq!(
            changed,
            [
                "max_concurrent_bidi_streams: 4",
                "stream_receive_window: 65536",
                "receive_window: 65536",
                "send_window: 65536",
            ]
        );
    }

    /// The door's window is `request_cap + 1`, which overflows at the
    /// largest cap a library caller can pass; the window then falls back to
    /// QUIC's largest. The test profile checks overflow, so the unchecked
    /// sum panics here. The config has no getters, so only the call is pinned.
    #[test]
    fn the_door_config_takes_the_largest_request_cap_without_overflow() {
        let _ = door_transport_config(usize::MAX);
    }

    /// The door takes the fewest NAT-traversal addresses the library allows
    /// (#867's security review), not its default of 32. Read back through
    /// the config's `Debug`, which prints the field.
    #[test]
    fn the_door_config_takes_eight_nat_traversal_addresses() {
        let shown = format!("{:?}", door_transport_config(1024));
        assert!(
            shown.contains("max_remote_nat_traversal_addresses: Some(8),"),
            "{shown}"
        );
    }
}
