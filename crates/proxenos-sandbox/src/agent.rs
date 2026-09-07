// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! Per-sandbox SSH-agent channel. The listener supplies attribution and
//! lifetime; the daemon supplies protocol handling and authorization.

use proxenos_types::{CapabilityId, SandboxId, SessionId};
use std::sync::Arc;
use tokio::io::{AsyncRead, AsyncWrite};
use tokio_util::sync::{CancellationToken, DropGuard};

/// Name inside the private sandbox control directory.
pub const AGENT_SOCKET_FILENAME: &str = "agent.sock";
/// The only agent socket path the Linux backend injects into its guest.
pub const AGENT_GUEST_SOCKET: &str = "/run/proxenos/agent.sock";

/// Byte stream accepted by a sandbox's agent listener.
pub trait AgentDuplex: AsyncRead + AsyncWrite + Send + Unpin {}
impl<T: AsyncRead + AsyncWrite + Send + Unpin> AgentDuplex for T {}
/// Transport-independent accepted stream.
pub type BoxedAgentStream = Box<dyn AgentDuplex>;

/// Attribution established by sandbox creation, never by agent-protocol bytes.
#[derive(Debug, Clone, Copy)]
pub struct AgentScope {
    /// The sandbox whose listener accepted this connection.
    pub sandbox: SandboxId,
    /// The session that launched the sandbox.
    pub session: SessionId,
    /// The checked engine-plane presence capability.
    pub capability: CapabilityId,
}

/// Listener-owned handle. Dropping its last clone cancels every accepted
/// connection too, including one blocked reading the upstream agent.
#[derive(Clone)]
pub struct AgentChannelHandle {
    sender: tokio::sync::mpsc::Sender<BoxedAgentStream>,
    _lifetime: Arc<DropGuard>,
}

impl AgentChannelHandle {
    /// Couple the listener's lifetime to the daemon's serving tasks.
    pub fn new(
        sender: tokio::sync::mpsc::Sender<BoxedAgentStream>,
        stop: CancellationToken,
    ) -> Self {
        Self {
            sender,
            _lifetime: Arc::new(stop.drop_guard()),
        }
    }

    /// Queue one connection without blocking the accept loop. A full or
    /// closed queue refuses it by dropping the stream.
    pub fn push(&self, stream: BoxedAgentStream) -> bool {
        self.sender.try_send(stream).is_ok()
    }
}

impl std::fmt::Debug for AgentChannelHandle {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AgentChannelHandle").finish_non_exhaustive()
    }
}

/// Daemon-injected local agent service. No private key crosses this seam.
pub trait AgentConnectionSink: Send + Sync {
    /// Whether an upstream socket has been configured. It may become
    /// unreachable later; that is a per-request refusal, never a fallback.
    fn available(&self) -> bool;

    /// Open the channel after the sandbox's database row has been stored.
    /// The create path checked this presence capability for the launching
    /// session; the daemon checks it again for every request.
    fn open(&self, scope: AgentScope) -> AgentChannelHandle;
}
