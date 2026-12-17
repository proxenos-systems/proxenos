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
//! stream opens, and so no request byte leaves, before a positive answer. The
//! ssh and ssh-agent legs wait the same way, on events that also choose
//! between cached connections (`crate::ssh::open_registered_stream`).

use std::sync::Arc;

use proxenos_ipc::{MeshConn, MeshStream};
use tokio::sync::{mpsc, oneshot};

use crate::supervisor::Event;
use crate::{CLOSE_SHUTDOWN, MeshCallError};

/// One request's dialed connection, closed with its leg's reason when this
/// handle drops. A drop guard because the request can end on paths no
/// explicit close call would see: the caller abandoning an inference request
/// mid-dial or before the header (its future is dropped), the reader task
/// ending by any of its arms, or an aborted leg. The close itself must be
/// explicit: dropping a handle closes nothing while the registry entry and
/// its watcher hold theirs, and iroh's transport keepalive holds a reachable
/// peer's idle connection open past the QUIC idle timeout.
pub(crate) struct RequestConn {
    conn: Arc<dyn MeshConn>,
    /// The close reason the serving seat's `conn_closed` line names.
    done: &'static [u8],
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

impl Drop for RequestConn {
    fn drop(&mut self) {
        self.conn.close(CLOSE_SHUTDOWN, self.done);
    }
}

/// Register a freshly dialed request connection and wait for the answer.
///
/// The guard exists before the first await, so every way out closes the
/// connection: a refusal (the registration has already closed it as revoked,
/// and the first close is the one the peer sees), an answer that never comes,
/// the supervisor stopping, and an abort of the leg.
pub(crate) async fn register(
    conn: Box<dyn MeshConn>,
    done: &'static [u8],
    loop_tx: &mpsc::Sender<Event>,
) -> Result<RequestConn, MeshCallError> {
    let request = RequestConn {
        conn: Arc::from(conn),
        done,
    };
    let (registered, registration) = oneshot::channel();
    let queued = loop_tx
        .send(Event::RequestOutbound {
            conn: request.conn.clone(),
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
        Some(true) => Ok(request),
        Some(false) => Err(MeshCallError::Unreachable(
            "the installed authorized set stopped admitting the peer during the dial".into(),
        )),
        None => {
            request.conn.close(CLOSE_SHUTDOWN, b"shutdown");
            Err(MeshCallError::SupervisorStopped)
        }
    }
}
