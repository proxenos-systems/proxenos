// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! The per-sandbox channel ingress (milestone 7.4).
//!
//! [`ChannelListener`] adapts a stream of already-accepted connections —
//! pushed by a sandbox backend's accept loop (Linux: the per-sandbox
//! `inference.sock` UDS; macOS: the per-VM vsock listener) — into the
//! [`axum::serve::Listener`] seam, so the per-sandbox channel is served by
//! the same [`serve_connections`](crate::serve_connections) and the same
//! router as the host listener. It differs in the
//! [`Attribution`](crate::Attribution) injected and in its accept loop, which
//! speaks HTTP/1 only (`http1.rs`). The widening 7.1's seam comment promised.

use tokio::io::{AsyncRead, AsyncWrite};
use tokio::sync::mpsc;
use tokio_util::sync::CancellationToken;

/// Pseudo peer address for channel connections. The channel is
/// per-sandbox, so the *listener* carries the identity (structural
/// attribution, decision 5) — there is no per-connection address to
/// report.
#[derive(Clone, Copy, Debug)]
pub struct ChannelAddr;

/// An [`axum::serve::Listener`] over an `mpsc` of accepted connections.
///
/// The sender half lives in the sandbox backend's accept loop. When every
/// sender has dropped (sandbox destroyed, accept loop ended) the listener
/// cancels `shutdown` — the same token the caller hands to
/// [`serve_connections`](crate::serve_connections) — and pends forever,
/// so the serving task drains in-flight requests and exits. There is no
/// other termination path: an exhausted channel can never yield another
/// connection.
pub struct ChannelListener<I> {
    rx: mpsc::Receiver<I>,
    shutdown: CancellationToken,
}

impl<I> ChannelListener<I> {
    /// Wrap the receiver half. `shutdown` must be the same token passed to
    /// `serve_connections`; it is cancelled when the sender side is gone.
    pub fn new(rx: mpsc::Receiver<I>, shutdown: CancellationToken) -> Self {
        Self { rx, shutdown }
    }
}

impl<I> std::fmt::Debug for ChannelListener<I> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ChannelListener").finish_non_exhaustive()
    }
}

impl<I> axum::serve::Listener for ChannelListener<I>
where
    I: AsyncRead + AsyncWrite + Unpin + Send + 'static,
{
    type Io = I;
    type Addr = ChannelAddr;

    async fn accept(&mut self) -> (Self::Io, Self::Addr) {
        match self.rx.recv().await {
            Some(io) => (io, ChannelAddr),
            None => {
                // Sender side gone: no further connections can ever
                // arrive. Fire the graceful shutdown and park — axum's
                // serve loop selects on the shutdown future and exits.
                self.shutdown.cancel();
                std::future::pending().await
            }
        }
    }

    fn local_addr(&self) -> std::io::Result<Self::Addr> {
        Ok(ChannelAddr)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    type InMemoryStream = tokio::io::DuplexStream;

    #[tokio::test]
    async fn exhausted_channel_cancels_shutdown_and_pends() {
        let (tx, rx) = mpsc::channel::<InMemoryStream>(4);
        let token = CancellationToken::new();
        let mut listener = ChannelListener::new(rx, token.clone());
        drop(tx);

        let accept = axum::serve::Listener::accept(&mut listener);
        tokio::pin!(accept);
        // The accept future must not complete; the token must fire.
        tokio::select! {
            _ = &mut accept => panic!("accept completed on an exhausted channel"),
            _ = token.cancelled() => {}
        }
    }

    #[tokio::test]
    async fn pushed_stream_is_accepted() {
        let (tx, rx) = mpsc::channel::<InMemoryStream>(4);
        let token = CancellationToken::new();
        let mut listener = ChannelListener::new(rx, token.clone());

        let (a, _b) = tokio::io::duplex(64);
        tx.send(a).await.unwrap();
        let (_io, _addr) = axum::serve::Listener::accept(&mut listener).await;
        assert!(!token.is_cancelled());
    }
}
