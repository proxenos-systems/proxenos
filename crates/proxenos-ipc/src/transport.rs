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
use std::sync::{Arc, PoisonError, RwLock};

use async_trait::async_trait;
use futures_util::StreamExt;
use futures_util::stream::FuturesUnordered;
use iroh::endpoint::{
    AfterHandshakeOutcome, ConnectingError, Connection, ConnectionError, EndpointHooks, RelayMode,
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

/// A mesh bidirectional stream. This bound is identical to the crate's
/// `AsyncReadWriteUnpin`, so any `MeshStream` boxes straight into
/// [`Connection::from_iroh_stream`](crate::Connection::from_iroh_stream) —
/// the H5 seam.
pub trait MeshStream: AsyncRead + AsyncWrite + Unpin + Send {}
impl<T: AsyncRead + AsyncWrite + Unpin + Send> MeshStream for T {}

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

/// The membership predicate the [`AdmissionHook`] gates on: one method, one
/// question — may this TLS-verified `EndpointId` complete a handshake?
///
/// The single-mesh view is the blanket impl over the one phone-rooted
/// [`AuthorizedSet`] below — byte-identical to the gate the hook held before
/// this seam existed. The hosted relay (`proxenos-agora`, byzantion/10.2)
/// supplies a multi-slot view that widens admission to "member of any
/// registered slot ∪ any endpoint while a slot warms" (ADR 0028 decision 7 —
/// deliberately coarse at the transport layer; the per-slot authority
/// resolution and verify-on-ingest carry the security at the stream level).
/// Fail closed: a poisoned lock denies.
pub trait MembershipView: Send + Sync + std::fmt::Debug {
    /// Whether `id` may be admitted at `after_handshake`.
    fn admits(&self, id: &MeshId) -> bool;
}

/// The single-mesh view: admit iff `id` is in the one phone-rooted set. This is
/// byte-identical to the gate [`AdmissionHook`] held before the view seam, so
/// every seat / supervisor / BYO-relay caller of [`AdmissionHook::new`] is
/// unchanged — an `Arc<RwLock<AuthorizedSet>>` coerces straight through it.
impl MembershipView for RwLock<AuthorizedSet> {
    fn admits(&self, id: &MeshId) -> bool {
        self.read().map(|s| s.contains(id)).unwrap_or(false)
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
#[derive(Clone, Debug)] // Debug is an `EndpointHooks` supertrait bound
pub struct AdmissionHook {
    view: Arc<dyn MembershipView>,
}

impl AdmissionHook {
    /// Gate admissions against the single phone-rooted `authorized` set (shared
    /// with whatever component rebuilds it from signed state — provision/revoke
    /// distribution is distinct from enforcement, and they meet here). The
    /// `Arc<RwLock<AuthorizedSet>>` coerces to the [`MembershipView`] seam via
    /// the blanket single-mesh impl, so this constructor and its behavior are
    /// unchanged since byzantion/1.2.
    pub fn new(authorized: Arc<RwLock<AuthorizedSet>>) -> Self {
        Self { view: authorized }
    }

    /// Gate admissions against an arbitrary [`MembershipView`] — the hosted
    /// multi-slot relay's widened gate (byzantion/10.2). The single-mesh path
    /// uses [`new`](Self::new); nothing else changes.
    pub fn with_view(view: Arc<dyn MembershipView>) -> Self {
        Self { view }
    }
}

impl EndpointHooks for AdmissionHook {
    fn after_handshake<'a>(
        &'a self,
        conn: &'a Connection,
    ) -> impl Future<Output = AfterHandshakeOutcome> + Send + 'a {
        // Everything here is synchronous: the remote EndpointId is known
        // post-handshake and the decision is a set lookup. No lock is held
        // across an await point. A poisoned lock fails closed (deny).
        let id = *conn.remote_id().as_bytes();
        let authorized = self.view.admits(&id);
        async move {
            if authorized {
                AfterHandshakeOutcome::Accept
            } else {
                AfterHandshakeOutcome::Reject {
                    error_code: 1u32.into(),
                    reason: b"unauthorized: endpoint not in mesh membership".to_vec(),
                }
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
        let mut builder = Endpoint::builder(iroh::endpoint::presets::Minimal)
            .secret_key(secret)
            .alpns(alpns)
            .relay_mode(relay)
            .hooks(admission);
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

    async fn open_stream(&self) -> Result<Box<dyn MeshStream>, MeshError> {
        let (send, recv) = self
            .conn
            .open_bi()
            .await
            .map_err(|e| MeshError::Stream(format!("open_bi: {e}")))?;
        Ok(Box::new(tokio::io::join(recv, send)))
    }

    async fn accept_stream(&self) -> Result<Box<dyn MeshStream>, MeshError> {
        let (send, recv) = self
            .conn
            .accept_bi()
            .await
            .map_err(|e| MeshError::Stream(format!("accept_bi: {e}")))?;
        Ok(Box::new(tokio::io::join(recv, send)))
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
    use std::time::Duration;

    const ALPN: &[u8] = b"proxenos-mesh-test/0";
    const NOW: u64 = 1;
    const NEVER_EXPIRES: u64 = u64::MAX;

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
            not_after_unix: NEVER_EXPIRES,
            format_version: 0, // stamped by mint
            capability_pubkey: vec![],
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
}
