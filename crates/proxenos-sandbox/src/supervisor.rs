// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! [`SandboxSupervisor`] — the seam through which the kernel hands
//! sandbox-originating IPC connections off to the backend that knows
//! how to interpret them.
//!
//! Phase 4.4 introduces a control-channel: the
//! `proxenos-agent-entrypoint --daemon` process running as PID 1 of
//! every native sandbox connects back to the daemon over the
//! bind-mounted `/run/proxenos/daemon.sock`. The first frame on
//! such a connection is a `SandboxControlHello` (rather than the
//! `OpenSessionRequest` every regular client begins with). When the
//! kernel's dispatch layer sees that variant on the first frame, it
//! decodes it into a [`SandboxControlHello`] and calls
//! [`SandboxSupervisor::accept_control_handshake`] to hand both
//! connection and message off to the backend.
//!
//! The trait stays minimal — one method, no associated types,
//! `Send + Sync`. It mirrors the existing kernel-deps pattern
//! (`Arc<dyn IdentityStore>`, `Arc<dyn AuditLog>`, `Arc<dyn
//! CapabilityEngine>`, `Arc<dyn Broker>`); the macOS AVF backend
//! arriving in 4.5 is the second implementer that justifies a trait
//! over a concrete type.
//!
//! ### Why this isn't on `NativeSandboxBackend`
//!
//! `crate::backend::NativeSandboxBackend` is a near-empty marker
//! trait (`name()` plus the `teardown_snapshot` OBSERVATION added by
//! the repo-correctness-hardening effort); the file's doc comment
//! explicitly refuses speculative method additions, and states the
//! three-part bar that one addition cleared. The control-channel
//! handoff is unique to native (not WASM) backends, but the trait
//! scope is "things that need to be plugged into the Kernel struct,"
//! which is broader than "shape every native backend has." The two
//! are kept separate so 4.7's registry composition can compose them
//! independently — and `accept_control_handshake` is an OPERATION,
//! which is exactly what `NativeSandboxBackend` still refuses.

use crate::error::SandboxError;
use proxenos_ipc::Connection;
use proxenos_types::SandboxId;

/// Decoded form of the `SandboxControlHello` IPC message
/// (`proto/ipc.proto` adds the wire type at tag 50 in milestone
/// 4.4c). The trait takes the decoded form so the trait surface is
/// not coupled to prost; the kernel's control-channel handler is
/// responsible for wire decoding before dispatching here.
#[derive(Debug, Clone)]
pub struct SandboxControlHello {
    /// The sandbox the connecting entrypoint claims to belong to.
    pub sandbox_id: SandboxId,
    /// 256-bit per-sandbox nonce; the supervisor matches it against
    /// its pending-sandbox table to confirm authenticity.
    pub nonce: [u8; 32],
    /// Request id from the inbound `ClientFrame`; echoed in the
    /// `SandboxControlReady` (or error) response frame so the
    /// entrypoint side can correlate. Daemon-internal book-keeping.
    pub request_id: u64,
}

/// Hands sandbox-originating IPC connections off to the backend.
///
/// Implementations are responsible for verifying the handshake
/// (nonce match, peer-cred PID match against the attribution map),
/// installing the connection in their per-sandbox state, and from
/// that point on owning the connection for the sandbox's remaining
/// lifetime. On rejection, the implementation closes the connection
/// and returns an error; the kernel's dispatch caller does no
/// cleanup beyond logging.
#[async_trait::async_trait]
pub trait SandboxSupervisor: Send + Sync + std::fmt::Debug {
    /// Accept a control-channel handshake from a sandbox's
    /// `proxenos-agent-entrypoint --daemon` process.
    ///
    /// **Connection ownership transfers** to the supervisor on
    /// success. The supervisor spawns whatever read/write tasks it
    /// needs (typically a reader task that translates incoming
    /// `SandboxControlFrame`s into events the per-sandbox state
    /// machine consumes, and a writer the supervisor's `exec_in` /
    /// `signal` paths push frames onto).
    ///
    /// **On error** the supervisor must drop `conn` (which closes
    /// the underlying socket) before returning; the caller does no
    /// further cleanup. Errors from this method are logged and the
    /// dispatch task exits without surfacing anything to the
    /// connecting peer beyond the closed socket.
    async fn accept_control_handshake(
        &self,
        conn: Connection,
        hello: SandboxControlHello,
    ) -> Result<(), SandboxError>;
}
