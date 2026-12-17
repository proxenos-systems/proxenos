// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! The forwarding door's mesh half (gortyn/4.3): [`AgentForwarder`] over the
//! supervisor's `proxenos/ssh-agent/1` dial leg. Everything that names a
//! `proxenos_mesh` type lives HERE, behind the `mesh` feature, so the door
//! itself builds — and its tests run — on the mesh-less lane.
//!
//! The adapter decides nothing. Membership, address resolution, the cached
//! connection and register-before-first-use are the supervisor's; the gap
//! timeout, the progress arm and the wire-violation resets are the client
//! stream's; every reason the door records is the door's own mapping.

use proxenos_mesh::{
    AgentClient, AgentClientError, AgentClientStream, AgentOpen, AttestedPrincipal, MeshCallError,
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
            Err(error) => Err(open_error(error)),
        }
    }
}

/// The dial leg's failure, as the door's three open outcomes.
fn open_error(error: MeshCallError) -> ForwardOpenError {
    match error {
        // The ONE arm that carries the key-holding seat's WORDS.
        MeshCallError::Refused(reason) => ForwardOpenError::Refused(reason),
        // The key-holding seat broke the wire on its decision frame; the
        // stream is already reset. Its row reason is still the path's
        // (`peer_unreachable`), its close `framing`.
        MeshCallError::Protocol(detail) => ForwardOpenError::Violation(detail),
        // Every other failure is this seat's own account of the PATH —
        // though its text may carry a peer's QUIC close reason (see
        // `ForwardOpenError::Unreachable`).
        other => ForwardOpenError::Unreachable(other.to_string()),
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

#[cfg(test)]
mod tests {
    use super::*;

    /// gortyn/4.6 review F-17: the handshake's `Protocol` (a violation on the
    /// decision frame) reaches the door as a violation, which closes
    /// `framing`; the key-holding seat's refusal keeps its words; every
    /// other failure is the path's.
    #[test]
    fn the_dial_legs_failures_map_to_the_doors_open_outcomes() {
        // Not a registered reason: a registered literal here would read, to
        // the relay-gate scrape over this door's sources, as authorship.
        assert!(matches!(
            open_error(MeshCallError::Refused("remote words".into())),
            ForwardOpenError::Refused(r) if r == "remote words"
        ));
        assert!(matches!(
            open_error(MeshCallError::Protocol("empty agent decision".into())),
            ForwardOpenError::Violation(_)
        ));
        for path in [
            MeshCallError::Unreachable("dial timed out".into()),
            MeshCallError::SupervisorStopped,
            MeshCallError::UnknownPeer("x".into()),
        ] {
            assert!(matches!(open_error(path), ForwardOpenError::Unreachable(_)));
        }
    }

    /// gortyn/4.6 review F-59, the adapter hop. When the door detects a
    /// violation it resets through `ForwardStream::reset`; if this adapter
    /// dropped that call the stream would merely be dropped, which FINishes
    /// it, and the key-holding seat would record `eof` for a violation.
    /// What the seat records for a real reset is pinned over real endpoints
    /// by the mesh crate's
    /// `a_dialer_reset_reaches_the_key_holding_seat_as_io_over_the_real_adapter`;
    /// this hop's `AgentClientStream` has no constructor outside that crate
    /// (it exists only as an accepted dial's result), so the delegation is
    /// pinned on the source instead.
    #[test]
    fn the_adapters_reset_delegates_to_the_client_stream() {
        // A Windows checkout is CRLF (gortyn/8.3 runs this module there).
        let source = include_str!("mesh_forward.rs").replace("\r\n", "\n");
        let adapter = source
            .split("impl ForwardStream for MeshForwardStream {")
            .nth(1)
            .expect("the adapter's ForwardStream impl");
        let adapter = &adapter[..adapter.find("\n}\n").expect("the impl's end")];
        let reset = adapter
            .split("fn reset(&mut self) {")
            .nth(1)
            .expect("the adapter implements reset");
        let body = &reset[..reset.find("\n    }").expect("reset's end")];
        assert_eq!(
            body.trim(),
            "self.0.reset();",
            "the adapter's reset must delegate to the client stream, and only that"
        );
    }
}
