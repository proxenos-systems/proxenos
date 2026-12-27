// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! The accept loop of the sandbox channels: HTTP/1 only, so that one connection
//! carries one request at a time.
//!
//! `axum::serve` takes whatever version hyper-util was built with. Another crate
//! in the tree turns on its HTTP/2, and then one connection carries 200 requests
//! at once.

use std::pin::pin;
use std::sync::Arc;
use std::time::Duration;

use axum::Router;
use futures_util::future::BoxFuture;
use hyper_util::rt::{TokioExecutor, TokioIo, TokioTimer};
use hyper_util::server::conn::auto::Builder;
use hyper_util::service::TowerToHyperService;
use tokio_util::sync::CancellationToken;
use tokio_util::task::TaskTracker;

use crate::admission::Admission;

/// How long a connection may take to send the head of its next request, from its
/// start or from its last answer. Longer than the 90 s for which reqwest and Go keep
/// an idle connection to use it again.
const NEXT_REQUEST: Duration = Duration::from_secs(120);

/// Serve `app` over what `listener` accepts until `shutdown` fires, then let the
/// running requests end, as `axum::serve` does with a graceful shutdown.
///
/// Boxed, as `axum::serve`'s future is: the daemon spawns it over a listener of
/// boxed streams, and the compiler cannot see there that the bare one is `Send`.
pub(crate) fn serve<L: axum::serve::Listener>(
    listener: L,
    app: Router,
    room: Arc<Admission>,
    shutdown: CancellationToken,
) -> BoxFuture<'static, ()> {
    Box::pin(run(listener, app, room, shutdown))
}

async fn run<L: axum::serve::Listener>(
    mut listener: L,
    app: Router,
    room: Arc<Admission>,
    shutdown: CancellationToken,
) {
    let mut builder = Builder::new(TokioExecutor::new()).http1_only();
    builder
        .http1()
        .timer(TokioTimer::new())
        .header_read_timeout(NEXT_REQUEST);
    let service = TowerToHyperService::new(app);
    let connections = TaskTracker::new();
    loop {
        let io = tokio::select! {
            () = shutdown.cancelled() => break,
            (io, _) = listener.accept() => io,
        };
        // One too many is closed without an answer.
        let Some(place) = room.connection() else {
            continue;
        };
        // Not `serve_connection_with_upgrades`, which ignores `http1_only`.
        let connection = builder
            .serve_connection(TokioIo::new(io), service.clone())
            .into_owned();
        let shutdown = shutdown.clone();
        connections.spawn(async move {
            let _place = place;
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
