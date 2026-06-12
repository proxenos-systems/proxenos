// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Dustin Douglas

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

mod attribution;
mod channel;
mod dispatch;
mod error;
mod handlers;
mod models;
mod state;

use std::net::SocketAddr;

use axum::Router;
use axum::routing::{get, post};
use tokio::net::TcpListener;
use tokio_util::sync::CancellationToken;

pub use attribution::Attribution;
pub use channel::{ChannelAddr, ChannelListener};
pub use error::EndpointError;
pub use models::models_list_body;
pub use state::EndpointState;
// The wire flavor lives in the routing crate (the filter owner); re-exported here
// so the endpoint's public error surface (`EndpointError`) is self-contained.
pub use proxenos_routing::ApiFlavor;

/// Build the endpoint router over the shared [`EndpointState`].
///
/// Connection-source agnostic: the host listener and (in 7.4) the per-sandbox
/// channel both serve this same router, differing only in the [`Attribution`]
/// the serve path injects.
pub fn router(state: EndpointState) -> Router {
    Router::new()
        .route("/v1/messages", post(dispatch::messages))
        .route("/v1/chat/completions", post(dispatch::chat_completions))
        .route("/v1/models", get(models::list_models))
        .route("/v1/embeddings", post(handlers::embeddings))
        .route("/healthz", get(handlers::health))
        .with_state(state)
}

/// Bind the opt-in host listener on `addr` and serve [`router`] until `shutdown`
/// fires, tagging every request [`Attribution::HostLoopback`].
///
/// **Loopback-only**: a non-loopback `addr` is refused before the bind (the
/// endpoint never listens off-box in v1 — no TLS, no remote exposure; the daemon
/// also validates this at startup so a bad `PROXENOS_HTTP_LISTEN` fails fast).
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
    serve_connections(listener, Attribution::HostLoopback, state, shutdown).await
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
/// different identity.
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
    // Inject the attribution into every request's extensions (decision 5); 7.2
    // dispatch reads it for the `route.decided` requestor-context field.
    let app = router(state).layer(axum::Extension(attribution));
    axum::serve(listener, app)
        .with_graceful_shutdown(async move { shutdown.cancelled().await })
        .await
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn loopback_addresses_are_accepted() {
        for s in ["127.0.0.1:8645", "[::1]:8645", "127.0.0.5:1"] {
            let addr: SocketAddr = s.parse().unwrap();
            assert!(ensure_loopback(addr).is_ok(), "{s} should be allowed");
        }
    }

    #[test]
    fn non_loopback_addresses_are_refused() {
        for s in ["0.0.0.0:8645", "192.168.1.10:8645", "[::]:8645"] {
            let addr: SocketAddr = s.parse().unwrap();
            assert!(ensure_loopback(addr).is_err(), "{s} should be refused");
        }
    }
}
