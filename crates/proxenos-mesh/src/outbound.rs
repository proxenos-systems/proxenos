// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! One outbound request's connection (coordinator-roles part 1): the stoa
//! call and the inference request each dial a connection, use it for one
//! request and close it.
//!
//! [`register`] is the ordering boundary both legs cross before first use.
//! It funnels the dialed connection into the supervisor loop and waits for
//! the registration's ANSWER: a completed channel send only queues the event
//! and says nothing about whether the peer is still in the installed set. No
//! stream opens, and so no request byte leaves, before a positive answer: a
//! dial gives a [`Candidate`], which has no stream, and the answer brings the
//! usable connection. The ssh and ssh-agent legs wait the same way, on events
//! that also choose between cached connections
//! (`crate::ssh::open_registered_stream`).

use std::sync::Arc;

use proxenos_ipc::{Candidate, MeshConn, MeshStream};
use tokio::sync::{mpsc, oneshot};

use crate::supervisor::Event;
use crate::{CLOSE_SHUTDOWN, MeshCallError};

/// The close of one request's dialed connection, with its leg's reason, when
/// this handle drops. A drop guard because the request can end on paths no
/// explicit close call would see: the caller abandoning an inference request
/// mid-dial or before the header (its future is dropped), the reader task
/// ending by any of its arms, or an aborted leg. The close itself must be
/// explicit: dropping a handle closes nothing while the registry entry and
/// its watcher hold theirs, and iroh's transport keepalive holds a reachable
/// peer's idle connection open past the QUIC idle timeout.
struct CloseOnDrop {
    candidate: Arc<Candidate>,
    /// The close reason the serving seat's `conn_closed` line names.
    done: &'static [u8],
}

/// One request's registered connection. It closes when this handle drops.
pub(crate) struct RequestConn {
    conn: Arc<dyn MeshConn>,
    _close: CloseOnDrop,
}

impl RequestConn {
    /// Open the request's stream on the registered connection.
    pub(crate) async fn open_stream(&self) -> Result<Box<dyn MeshStream>, MeshCallError> {
        self.conn
            .open_stream()
            .await
            .map_err(|e| MeshCallError::Unreachable(e.to_string()))
    }
}

impl Drop for CloseOnDrop {
    fn drop(&mut self) {
        self.candidate.close(CLOSE_SHUTDOWN, self.done);
    }
}

/// Register a freshly dialed request connection and wait for the answer.
///
/// The guard exists before the first await, so every way out closes the
/// connection: a refusal (the registration has already closed it as revoked,
/// and the first close is the one the peer sees), an answer that never comes,
/// the supervisor stopping, and an abort of the leg.
pub(crate) async fn register(
    candidate: Candidate,
    done: &'static [u8],
    loop_tx: &mpsc::Sender<Event>,
) -> Result<RequestConn, MeshCallError> {
    let close = CloseOnDrop {
        candidate: Arc::new(candidate),
        done,
    };
    let (registered, registration) = oneshot::channel();
    let queued = loop_tx
        .send(Event::RequestOutbound {
            conn: close.candidate.clone(),
            registered,
        })
        .await;
    let answer = match queued {
        Err(_) => None,
        Ok(()) => tokio::select! {
            answer = registration => answer.ok(),
            // `run()` closes the receiver before it drains the leaf tasks.
            // Observe that directly, so an event still queued cannot hold the
            // drain until its timeout.
            _ = loop_tx.closed() => None,
        },
    };
    match answer {
        Some(Some(conn)) => Ok(RequestConn {
            conn,
            _close: close,
        }),
        Some(None) => Err(MeshCallError::Unreachable(
            "the installed authorized set stopped admitting this connection during the dial".into(),
        )),
        None => {
            close.candidate.close(CLOSE_SHUTDOWN, b"shutdown");
            Err(MeshCallError::SupervisorStopped)
        }
    }
}

/// A test's own connection as a dial leg holds it before registration.
#[cfg(test)]
pub(crate) fn dialed(conn: Arc<dyn MeshConn>) -> Arc<Candidate> {
    let registrar = proxenos_ipc::Registrar::detached();
    Arc::new(registrar.candidate_over(conn, proxenos_ipc::ConnSide::Outgoing))
}
