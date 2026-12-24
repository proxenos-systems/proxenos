// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! The accept loop of the sandbox channels: HTTP/1 only, so that one connection
//! carries one request at a time.
//!
//! `axum::serve` takes whatever version hyper-util was built with. Another crate
//! in the tree turns on its HTTP/2, and then one connection carries 200 requests
//! at once.

use std::pin::pin;

use axum::Router;
use futures_util::future::BoxFuture;
use hyper_util::rt::{TokioExecutor, TokioIo};
use hyper_util::server::conn::auto::Builder;
use hyper_util::service::TowerToHyperService;
use tokio_util::sync::CancellationToken;
use tokio_util::task::TaskTracker;

/// Serve `app` over what `listener` accepts until `shutdown` fires, then let the
/// running requests end, as `axum::serve` does with a graceful shutdown.
///
/// Boxed, as `axum::serve`'s future is: the daemon spawns it over a listener of
/// boxed streams, and the compiler cannot see there that the bare one is `Send`.
pub(crate) fn serve<L: axum::serve::Listener>(
    listener: L,
    app: Router,
    shutdown: CancellationToken,
) -> BoxFuture<'static, ()> {
    Box::pin(run(listener, app, shutdown))
}

async fn run<L: axum::serve::Listener>(mut listener: L, app: Router, shutdown: CancellationToken) {
    let builder = Builder::new(TokioExecutor::new()).http1_only();
    let service = TowerToHyperService::new(app);
    let connections = TaskTracker::new();
    loop {
        let io = tokio::select! {
            () = shutdown.cancelled() => break,
            (io, _) = listener.accept() => io,
        };
        // Not `serve_connection_with_upgrades`, which ignores `http1_only`.
        let connection = builder
            .serve_connection(TokioIo::new(io), service.clone())
            .into_owned();
        let shutdown = shutdown.clone();
        connections.spawn(async move {
            let mut connection = pin!(connection);
            let ended = tokio::select! {
                ended = connection.as_mut() => ended,
                () = shutdown.cancelled() => {
                    connection.as_mut().graceful_shutdown();
                    connection.await
                }
            };
            if let Err(error) = ended {
                tracing::trace!(%error, "a sandbox channel's connection ended with an error");
            }
        });
    }
    // Whoever still sends to it learns now that nobody accepts.
    drop(listener);
    connections.close();
    connections.wait().await;
}
