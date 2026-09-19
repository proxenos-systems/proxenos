// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! The forwarding door's mesh half (gortyn/4.3): [`AgentForwarder`] over the
//! supervisor's `proxenos/agent/1` dial leg. Everything that names a
//! `proxenos_mesh` type lives HERE, behind the `mesh` feature, so the door
//! itself builds — and its tests run — on the mesh-less lane.
//!
//! The adapter decides nothing. Membership, address resolution, the cached
//! connection and register-before-first-use are the supervisor's; the gap
//! timeout, the progress arm and the wire-violation resets are the client
//! stream's; every reason the door records is the door's own mapping.

use proxenos_mesh::{
    A2aCallError, AgentClient, AgentClientError, AgentClientStream, AgentOpen, AttestedPrincipal,
};
use zeroize::Zeroizing;

use super::forward::{
    AgentForwarder, ForwardError, ForwardOpenError, ForwardSlot, ForwardStream, StreamGone,
};

// P4-45: one door's concurrent streams stay BELOW the key-holding seat's
// per-peer stream bound, so one sandbox cannot exhaust its seat's allowance
// there. The door's cap is structural — it drives at most this many
// connections, one stream each — and this is what ties the two numbers
// together: raising the door's bound past the peer's fails the build.
const _: () = assert!(
    proxenos_sandbox::agent::AGENT_DRIVEN_LIMIT < proxenos_mesh::AGENT_PEER_STREAM_LIMIT as usize
);

pub(crate) struct MeshAgentForwarder {
    client: AgentClient,
}

impl MeshAgentForwarder {
    pub(crate) fn new(client: AgentClient) -> Self {
        Self { client }
    }
}

#[async_trait::async_trait]
impl AgentForwarder for MeshAgentForwarder {
    async fn open(
        &self,
        target_device_uuid: &str,
        correlation_id: &str,
        slot: Option<ForwardSlot>,
    ) -> Result<Box<dyn ForwardStream>, ForwardOpenError> {
        let open = AgentOpen {
            correlation_id: correlation_id.to_owned(),
            principal: slot.map(|slot| AttestedPrincipal {
                sandbox_id: slot.sandbox_id,
                recipe_content_hash: slot.recipe_content_hash,
            }),
        };
        match self.client.open(target_device_uuid.to_owned(), open).await {
            Ok(dialed) => {
                tracing::debug!(
                    target: "mesh",
                    peer_device_uuid = %target_device_uuid,
                    path = proxenos_mesh::path_kind_str(dialed.path_open),
                    reused = dialed.reused,
                    "agent forwarding stream accepted"
                );
                Ok(Box::new(MeshForwardStream(dialed.stream)))
            }
            // The ONE arm that carries the key-holding seat's words. Every
            // other failure is this seat's own account of the PATH.
            Err(A2aCallError::Refused(reason)) => Err(ForwardOpenError::Refused(reason)),
            Err(other) => Err(ForwardOpenError::Unreachable(other.to_string())),
        }
    }
}

struct MeshForwardStream(AgentClientStream);

#[async_trait::async_trait]
impl ForwardStream for MeshForwardStream {
    async fn request(
        &mut self,
        mut message: Zeroizing<Vec<u8>>,
    ) -> Result<Zeroizing<Vec<u8>>, ForwardError> {
        // The client stream re-guards the buffer at call time.
        self.0
            .request(std::mem::take(&mut *message))
            .await
            .map_err(|error| match error {
                AgentClientError::Refused(reason) => ForwardError::Refused(reason),
                gone => ForwardError::Gone(stream_gone(gone)),
            })
    }

    async fn idle(&mut self) -> StreamGone {
        stream_gone(self.0.idle().await)
    }

    fn reset(&mut self) {
        self.0.reset();
    }
}

fn stream_gone(error: AgentClientError) -> StreamGone {
    match error {
        AgentClientError::Violation(detail) => StreamGone::Violation(detail),
        AgentClientError::Lost(detail) => StreamGone::Lost(detail),
        // `idle` never yields a refusal, and `request` maps its own above. A
        // refusal with nothing pending is a wire violation the client stream
        // already resets as one, so reaching here is a local bug — and the
        // fail-closed reading of it is a lost stream.
        AgentClientError::Refused(_) => StreamGone::Lost("refusal with no request".into()),
    }
}
