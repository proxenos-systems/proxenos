// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! The Proxenos inference endpoint (v1.0/phase-7).
//!
//! Milestone 7.1 ships the **server skeleton**: an `axum` router exposing both
//! API flavors (`/v1/messages` Anthropic, `/v1/chat/completions` OpenAI),
//! `/v1/models`, `/v1/embeddings` (typed not-supported), and a health route,
//! served over an opt-in **loopback-only** host listener. The two flavor surfaces
//! are stubs here — live dispatch (route → model rewrite → forward), streaming,
//! the per-sandbox inference channel, and the flagship live validation land in
//! milestones 7.2–7.4. `/v1/models` already has real behavior.
//!
//! Attribution is **structural** (decision 5): the ingress source establishes
//! who a request is from, never its contents. The host listener tags requests
//! [`Attribution::HostLoopback`]; the per-sandbox channel (7.4) will tag
//! [`Attribution::Sandbox`] over the same [`serve_connections`] seam.

#![deny(missing_docs)]

mod admission;
mod attribution;
mod body;
mod channel;
mod dispatch;
mod down_warned;
mod egress_grant;
mod error;
mod handlers;
mod host_key;
mod http1;
mod mesh_dialer;
mod models;
mod serve;
mod state;

use std::net::SocketAddr;
use std::sync::Arc;

use axum::Router;
use axum::extract::{DefaultBodyLimit, Request};
use axum::http::{HeaderMap, StatusCode, header};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use tokio::net::TcpListener;
use tokio_util::sync::CancellationToken;

use admission::Admission;
pub use attribution::Attribution;
pub use body::{MemberGates, ParseGate};
pub use channel::{ChannelAddr, ChannelListener};
pub use down_warned::DownWarned;
// The hosted-egress authorization seam (gortyn/1.1): implemented daemon-side
// over the seat's grant plane; `None` on every seat whose `[grants]` posture
// does not evaluate.
pub use egress_grant::{EgressAuthorizer, EgressOp, EgressVerdict};
pub use error::EndpointError;
pub use host_key::HostAccess;
pub use mesh_dialer::{
    MeshDialError, MeshInferenceDialer, MeshInferenceRequest, MeshInferenceResponse,
};
pub use models::models_list_body;
// The serve-core (byzantion/4.3): the axum-free "serve ONE named local pool"
// surface the daemon's mesh serving handler drives; the axum handlers wrap
// the same engine internally.
pub use serve::{
    ByteStreamError, GuardedByteStream, ServeBody, ServeError, ServeReply, ServeTarget,
    refuse_if_saturated, resolve_serve_target, serve_target,
};
pub use state::{DispatchClients, EndpointState, dispatch_clients};
// The wire flavor lives in the routing crate (the filter owner); re-exported here
// so the endpoint's public error surface (`EndpointError`) is self-contained.
pub use proxenos_routing::ApiFlavor;

/// Build the endpoint router over the shared [`EndpointState`].
///
/// Connection-source agnostic: the host listener and (in 7.4) the per-sandbox
/// channel both serve this same router, differing in the [`Attribution`] the
/// serve path injects and in the limits that only the channel has
/// (`admission.rs`).
pub fn router(state: EndpointState) -> Router {
    Router::new()
        .route("/v1/messages", post(dispatch::messages))
        .route("/v1/chat/completions", post(dispatch::chat_completions))
        .route("/v1/models", get(models::list_models))
        .route("/v1/embeddings", post(handlers::embeddings))
        .route("/healthz", get(handlers::health))
        // The body cap. Without this layer axum's 2 MiB `DefaultBodyLimit`
        // governed BOTH ingresses that reach this router — the loopback host
        // listener and every per-sandbox `ChannelListener` — while the mesh
        // serving plane beside them accepted 64 MiB. The same vision request
        // therefore served over the fleet and 413'd on the sandbox channel,
        // ~32x smaller, with a plain-text body emitted by the extractor before
        // any handler ran (so: no routing, no `route.decided`, no flavor-shaped
        // JSON error). One constant now governs all three
        // (`proxenos_types::MAX_REQUEST_BODY_BYTES`), and `dispatch`'s handlers
        // take the extractor rejection by value to shape the 413 per flavor.
        .layer(DefaultBodyLimit::max(
            proxenos_types::MAX_REQUEST_BODY_BYTES,
        ))
        .with_state(state)
}

/// Bind the opt-in host listener on `addr` and serve [`router`] until `shutdown`
/// fires, tagging every request [`Attribution::HostLoopback`].
///
/// **Loopback-only**: a non-loopback `addr` is refused before the bind (the
/// endpoint never listens off-box in v1 — no TLS, no remote exposure; the daemon
/// also validates this at startup so a bad `PROXENOS_HTTP_LISTEN` fails fast).
///
/// **Caller auth (v1.0/8r, Finding A; `future/0179`):** it is the one ingress a
/// browser origin or a DNS-rebinding request can physically reach, so it is
/// gated by an Origin/Host allow-list (`host_loopback_guard`, added in
/// [`serve_connections`]) and an accept-time loopback filter (`LoopbackOnly`).
/// Behind the allow-list it asks for one key (`host_key.rs`), as
/// [`EndpointState::with_host_access`] says. The key keeps other OS accounts
/// out and names no caller: a secret readable on a loopback socket proves only
/// "the local operator", never a specific seat — per-principal authentication
/// lives at the (v2) mesh ingress, never here (see `docs/future/0021`).
pub async fn serve_host_listener(
    addr: SocketAddr,
    state: EndpointState,
    shutdown: CancellationToken,
) -> std::io::Result<()> {
    ensure_loopback(addr)?;
    let listener = TcpListener::bind(addr).await?;
    tracing::info!(
        local = %listener.local_addr()?,
        "inference endpoint host listener bound (loopback-only)"
    );
    // Wrap in the accept-time loopback filter (defense-in-depth, independent of
    // the bind-time `ensure_loopback` check) and serve through the shared seam;
    // `serve_connections` adds the Origin/Host browser guard for `HostLoopback`.
    serve_connections(
        LoopbackOnly(listener),
        Attribution::HostLoopback,
        state,
        shutdown,
    )
    .await
}

/// Serve [`router`] over an accepted-connection source, tagging every request
/// with `attribution`, until `shutdown` fires (graceful — in-flight requests
/// drain).
///
/// The connection-source-agnostic seam: 7.1 wired the host listener
/// ([`serve_host_listener`], `HostLoopback` over a [`TcpListener`]); 7.4 widened
/// the listener type to any [`axum::serve::Listener`] and serves each
/// per-sandbox channel through a [`ChannelListener`] with
/// [`Attribution::Sandbox`] — same router, same dispatch, structurally
/// different identity. A sandbox's channel also speaks HTTP/1 only (`http1.rs`)
/// and has limits (`admission.rs`); the host listener has neither.
pub async fn serve_connections<L>(
    listener: L,
    attribution: Attribution,
    state: EndpointState,
    shutdown: CancellationToken,
) -> std::io::Result<()>
where
    L: axum::serve::Listener,
    L::Addr: std::fmt::Debug,
{
    // One gate for all that this listener serves: one sandbox, or the host.
    serve_through(listener, attribution, state, shutdown, ParseGate::default()).await
}

/// [`serve_connections`], with every request's body read through `gate`.
async fn serve_through<L>(
    listener: L,
    attribution: Attribution,
    state: EndpointState,
    shutdown: CancellationToken,
    gate: ParseGate,
) -> std::io::Result<()>
where
    L: axum::serve::Listener,
    L::Addr: std::fmt::Debug,
{
    // Inject the attribution into every request's extensions (decision 5); 7.2
    // dispatch reads it for the `route.decided` requestor-context field.
    let is_host_loopback = matches!(attribution, Attribution::HostLoopback);
    let host_access = state.host_access.clone();
    let app = router(state);
    if !is_host_loopback {
        let room = Admission::new(attribution.context_str(), shutdown.clone());
        let app = with_room(app, attribution, gate, room.clone());
        http1::serve(listener, app, room, shutdown).await;
        return Ok(());
    }
    let app = app
        .layer(axum::Extension(attribution))
        .layer(axum::Extension(gate));
    // The host TCP listener is the one ingress a browser origin or a
    // DNS-rebinding request can physically reach (v1.0/8r, Finding A). Gate it
    // with an Origin/Host allow-list applied ONLY to that path; the per-sandbox
    // channel (`Attribution::Sandbox`) is never browser-reachable and is left
    // untouched — its requests carry no browser `Origin`.
    // Then the key: inside the allow-list, so a browser gets the 403 first.
    let app = app
        .layer(axum::middleware::from_fn(move |request, next| {
            host_key::guard(host_access.clone(), request, next)
        }))
        .layer(axum::middleware::from_fn(host_loopback_guard));
    axum::serve(listener, app)
        .with_graceful_shutdown(async move { shutdown.cancelled().await })
        .await
}

/// `app` as one sandbox's channel serves it: each request needs a place in `room`.
fn with_room(
    app: Router,
    attribution: Attribution,
    gate: ParseGate,
    room: Arc<Admission>,
) -> Router {
    // Inside the two extensions, because it puts the request's share into the gate.
    app.layer(axum::middleware::from_fn(move |request, next: Next| {
        let room = room.clone();
        async move { room.run(request, |request| next.run(request)).await }
    }))
    .layer(axum::Extension(attribution))
    .layer(axum::Extension(gate))
}

/// Reject a non-loopback bind address. Pure — unit-tested.
fn ensure_loopback(addr: SocketAddr) -> std::io::Result<()> {
    if addr.ip().is_loopback() {
        Ok(())
    } else {
        Err(std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            format!(
                "PROXENOS_HTTP_LISTEN must be a loopback address (got {addr}); \
                 the inference endpoint never listens off-box in v1"
            ),
        ))
    }
}

/// Reject a request the loopback inference listener must not serve: any browser
/// `Origin` (legitimate SDK/CLI harness clients never send one), or a `Host`
/// that is not a loopback name (the lever a DNS-rebinding browser pulls).
/// Applied ONLY to the [`Attribution::HostLoopback`] path (see
/// [`serve_connections`]); the per-sandbox channel is never browser-reachable.
async fn host_loopback_guard(req: Request, next: Next) -> Response {
    if let Err(msg) = check_host_loopback(req.headers()) {
        return (StatusCode::FORBIDDEN, msg).into_response();
    }
    next.run(req).await
}

/// The pure header check behind [`host_loopback_guard`] (unit-tested directly).
/// `Err` carries the refusal reason; `Ok` lets the request through.
fn check_host_loopback(headers: &HeaderMap) -> Result<(), &'static str> {
    // Browsers attach `Origin` to fetch/XHR; CLI/SDK inference clients do not.
    // A present `Origin` therefore means a browser is driving the loopback
    // endpoint — refused outright (there is no CORS surface in v1).
    if headers.contains_key(header::ORIGIN) {
        return Err("the loopback inference endpoint refuses requests carrying an Origin header");
    }
    // DNS rebinding rides the `Host`: the victim browser resolves an
    // attacker-controlled name to 127.0.0.1 and sends `Host: attacker.example`.
    // Requiring a loopback `Host` defeats it; a missing `Host` is refused too
    // (every legitimate loopback client sends one).
    match headers.get(header::HOST) {
        None => Err("the loopback inference endpoint requires a loopback Host header"),
        Some(value) => match value.to_str() {
            Ok(v) if host_header_is_loopback(v) => Ok(()),
            _ => Err("the loopback inference endpoint refuses a non-loopback Host header"),
        },
    }
}

/// Whether a `Host` header value names a loopback host, ignoring any `:port`.
/// Accepts `localhost` (case-insensitive), any `127.0.0.0/8` IPv4, and a
/// bracketed `[::1]` IPv6 literal. The port is not a security boundary here —
/// the loopback-ness of the host is.
fn host_header_is_loopback(value: &str) -> bool {
    let value = value.trim();
    // Bracketed IPv6 literal: `[::1]` or `[::1]:port`.
    if let Some(rest) = value.strip_prefix('[') {
        return match rest.split_once(']') {
            Some((inner, _port)) => inner
                .parse::<std::net::Ipv6Addr>()
                .map(|a| a.is_loopback())
                .unwrap_or(false),
            None => false,
        };
    }
    // `host` or `host:port` — a DNS name or IPv4 has no embedded colon, so the
    // host is everything before the first colon.
    let host = value.split(':').next().unwrap_or(value);
    if host.eq_ignore_ascii_case("localhost") {
        return true;
    }
    host.parse::<std::net::IpAddr>()
        .map(|a| a.is_loopback())
        .unwrap_or(false)
}

/// An [`axum::serve::Listener`] wrapper that drops any accepted connection whose
/// peer is not loopback — accept-time defense-in-depth, independent of the
/// bind-time [`ensure_loopback`] guard. A socket bound to a loopback address
/// cannot physically receive a non-loopback peer, so this only ever fires if a
/// future change lets a non-loopback bind through; it costs one address check
/// per connection.
struct LoopbackOnly(TcpListener);

impl axum::serve::Listener for LoopbackOnly {
    type Io = tokio::net::TcpStream;
    type Addr = SocketAddr;

    async fn accept(&mut self) -> (Self::Io, Self::Addr) {
        loop {
            let (io, addr) = axum::serve::Listener::accept(&mut self.0).await;
            if addr.ip().is_loopback() {
                return (io, addr);
            }
            tracing::warn!(
                peer = %addr,
                "inference host listener: dropped a non-loopback connection"
            );
            drop(io);
        }
    }

    fn local_addr(&self) -> std::io::Result<Self::Addr> {
        axum::serve::Listener::local_addr(&self.0)
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;
    use axum::http::HeaderValue;

    /// An endpoint over an empty store.
    async fn empty_state(dir: &std::path::Path) -> EndpointState {
        let store = proxenos_store::Store::open(dir).await.unwrap();
        let db = || store.pool().clone();
        let audit = proxenos_audit::SqliteAuditLog::open(db()).await.unwrap();
        let audit: Arc<dyn proxenos_audit::AuditLog> = Arc::new(audit);
        let broker = proxenos_credentials::BrokerImpl::new(
            db(),
            Box::new(proxenos_credentials::backend::MemoryBackend::new()),
            Arc::new(proxenos_capabilities::CapabilityEngineImpl::new(
                db(),
                audit.clone(),
            )),
            audit.clone(),
        );
        EndpointState::new(
            Arc::new(proxenos_pools::SqlitePoolRegistry::new(db(), audit.clone())),
            Arc::new(proxenos_routing::SqliteRouteAliasRegistry::new(
                db(),
                audit.clone(),
            )),
            Arc::new(proxenos_routing::RouterState::new()),
            Arc::new(proxenos_credentials::CredentialResolver::new(Arc::new(
                broker,
            ))),
            audit,
            proxenos_routing::PolicyPreset::PreferLocal,
            dispatch_clients().unwrap(),
            Arc::from(Vec::new()),
            None,
        )
        .with_host_access(HostAccess::without_key())
    }

    /// While one body is read, a listener reads no other. What has no body is
    /// answered meanwhile, so the wait below is not the server's own.
    #[tokio::test]
    async fn a_listener_reads_all_its_bodies_through_one_gate() {
        let dir = tempfile::tempdir().unwrap();
        let state = empty_state(dir.path()).await;
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        let (gate, shutdown) = (ParseGate::default(), CancellationToken::new());
        let server = tokio::spawn(serve_through(
            listener,
            Attribution::HostLoopback,
            state,
            shutdown.clone(),
            gate.clone(),
        ));
        let client = dispatch_clients().unwrap().direct;

        let held = gate.hold().await;
        let chat = client.post(format!("{url}/v1/chat/completions")).body("{}");
        let mut asked = tokio::spawn(chat.send());
        let health = client.get(format!("{url}/healthz")).send().await.unwrap();
        assert_eq!(health.status(), 200);
        let early = tokio::time::timeout(Duration::from_millis(500), &mut asked).await;
        assert!(
            early.is_err(),
            "answered while the gate was held: {early:?}"
        );

        drop(held);
        // Read, and refused: it names no model.
        assert_eq!(asked.await.unwrap().unwrap().status(), 400);
        shutdown.cancel();
        server.await.unwrap().unwrap();
    }

    /// A listener with open requests: each has its place, and waits for its body.
    struct Busy {
        open: Vec<tokio::io::DuplexStream>,
        connect: tokio::sync::mpsc::Sender<tokio::io::DuplexStream>,
        server: tokio::task::JoinHandle<std::io::Result<()>>,
    }

    impl Busy {
        async fn with(count: usize, attribution: Attribution, state: EndpointState) -> Self {
            let (connect, accepted) = tokio::sync::mpsc::channel(8);
            let shutdown = CancellationToken::new();
            let listener = ChannelListener::new(accepted, shutdown.clone());
            let server = tokio::spawn(serve_connections(listener, attribution, state, shutdown));
            let mut busy = Self {
                open: Vec::new(),
                connect,
                server,
            };
            let head = "POST /v1/messages HTTP/1.1\r\nHost: localhost\r\n\
                        Content-Length: 2\r\nExpect: 100-continue\r\n\r\n";
            for _ in 0..count {
                // The server asks for the body once the request has its place.
                assert!(busy.answers(head, "HTTP/1.1 100", LONG).await);
            }
            busy
        }

        /// Whether one more request is answered with `status` within `limit`.
        async fn answers(&mut self, request: &str, status: &str, limit: Duration) -> bool {
            use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
            let (mut ours, theirs) = tokio::io::duplex(1024);
            ours.write_all(request.as_bytes()).await.unwrap();
            self.connect.send(theirs).await.unwrap();
            let mut answer = [0; 12];
            let read = tokio::time::timeout(limit, ours.read_exact(&mut answer)).await;
            self.open.push(ours);
            read.is_ok_and(|read| read.is_ok()) && answer == status.as_bytes()
        }

        async fn end(self) {
            drop((self.open, self.connect));
            self.server.await.unwrap().unwrap();
        }
    }

    /// For what must be answered: no slow machine fails this.
    const LONG: Duration = Duration::from_secs(20);

    /// 256 open requests fill one sandbox's channel, and no other's. The host
    /// listener has no such limit.
    #[tokio::test]
    async fn only_the_sandbox_that_is_full_waits() {
        let dir = tempfile::tempdir().unwrap();
        let state = empty_state(dir.path()).await;
        let sandbox =
            |id| Attribution::Sandbox(proxenos_types::SandboxId(uuid::Uuid::from_u128(id)));
        let mut full = Busy::with(256, sandbox(1), state.clone()).await;
        let mut other = Busy::with(255, sandbox(2), state.clone()).await;
        let mut host = Busy::with(300, Attribution::HostLoopback, state).await;

        let health = "GET /healthz HTTP/1.1\r\nHost: localhost\r\n\r\n";
        let ok = "HTTP/1.1 200";
        assert!(!full.answers(health, ok, Duration::from_secs(1)).await);
        assert!(other.answers(health, ok, LONG).await);
        assert!(host.answers(health, ok, LONG).await);
        for listener in [full, other, host] {
            listener.end().await;
        }
    }

    fn headers(pairs: &[(header::HeaderName, &str)]) -> HeaderMap {
        let mut h = HeaderMap::new();
        for (k, v) in pairs {
            h.insert(k.clone(), HeaderValue::from_str(v).unwrap());
        }
        h
    }

    #[test]
    fn loopback_hosts_are_recognized() {
        for s in [
            "127.0.0.1",
            "127.0.0.1:8645",
            "127.0.0.5:1",
            "localhost",
            "localhost:8645",
            "LOCALHOST",
            "[::1]",
            "[::1]:8645",
        ] {
            assert!(host_header_is_loopback(s), "{s} should be loopback");
        }
    }

    #[test]
    fn non_loopback_hosts_are_rejected() {
        for s in [
            "attacker.example",
            "attacker.example:8645",
            "10.0.0.1", // private-address: fixture
            "192.0.2.10:8645",
            "0.0.0.0",
            "[2001:db8::1]",
            "",
        ] {
            assert!(!host_header_is_loopback(s), "{s} should NOT be loopback");
        }
    }

    #[test]
    fn guard_passes_loopback_host_without_origin() {
        assert!(check_host_loopback(&headers(&[(header::HOST, "127.0.0.1:8645")])).is_ok());
    }

    #[test]
    fn guard_refuses_any_origin() {
        let h = headers(&[
            (header::HOST, "127.0.0.1:8645"),
            (header::ORIGIN, "https://evil.example"),
        ]);
        assert!(check_host_loopback(&h).is_err());
    }

    #[test]
    fn guard_refuses_non_loopback_host() {
        assert!(check_host_loopback(&headers(&[(header::HOST, "attacker.example")])).is_err());
    }

    #[test]
    fn guard_refuses_missing_host() {
        assert!(check_host_loopback(&HeaderMap::new()).is_err());
    }

    #[test]
    fn loopback_addresses_are_accepted() {
        for s in ["127.0.0.1:8645", "[::1]:8645", "127.0.0.5:1"] {
            let addr: SocketAddr = s.parse().unwrap();
            assert!(ensure_loopback(addr).is_ok(), "{s} should be allowed");
        }
    }

    #[test]
    fn non_loopback_addresses_are_refused() {
        for s in ["0.0.0.0:8645", "192.0.2.10:8645", "[::]:8645"] {
            let addr: SocketAddr = s.parse().unwrap();
            assert!(ensure_loopback(addr).is_err(), "{s} should be refused");
        }
    }
}
