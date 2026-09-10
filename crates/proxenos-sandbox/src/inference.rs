// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC
//
//! The per-sandbox inference channel (v1.0/phase-7).
//!
//! Shared, platform-neutral pieces of the channel a sandbox whose spec
//! carries [`Mount::InferenceSocket`](crate::spec::Mount::InferenceSocket)
//! gets:
//!
//! - **Constants** both backends and the recipe-side `proxenos://broker`
//!   translation agree on. One number — [`INFERENCE_PORT`] — names the
//!   channel everywhere: it is the third per-VM vsock port on AVF
//!   (alongside control 52000 + egress 52001) *and* the in-guest
//!   loopback TCP port the agent's byte pump listens on (the namespaces
//!   are disjoint; one documented constant beats two).
//! - **[`InferenceConnectionSink`]** — the seam the daemon injects into
//!   the sandbox backends (the `EgressProxy`-injection precedent, same
//!   arrow: sandbox ← daemon → endpoint). Backends accept channel
//!   connections (Linux: the per-sandbox `inference.sock` UDS; AVF: the
//!   per-VM vsock listener) and push them through the per-sandbox
//!   [`InferenceChannelHandle`]; the daemon's implementation serves the
//!   inference HTTP API over them with structural `sandbox:<id>`
//!   attribution. The sink never sees the egress proxy and the egress
//!   proxy never sees inference traffic — the channel is dedicated
//!   plumbing; CONNECT-only stands.
//!
//! There is **no handshake on the channel** — like the egress port, the
//! guest never asserts an identity on it: the daemon attributes by the
//! per-sandbox listener (the UDS file / the per-VM vsock listener), so
//! there is no claim to bind (the v1.0/3.5 invariant's reasoning,
//! verbatim).

use tokio::io::{AsyncRead, AsyncWrite};

use proxenos_types::SandboxId;

/// The inference channel's one well-known number: the AVF per-VM vsock
/// port the daemon listens on, and the in-guest loopback TCP port the
/// agent's pump binds ([`INFERENCE_GUEST_ADDR`]). Next in the data-plane
/// sequence after control (52000) and egress (52001).
pub const INFERENCE_PORT: u32 = 52002;

/// How many accepted connections the daemon's per-sandbox inference channel
/// queues ahead of its server ([`InferenceChannelHandle::push`] is a
/// `try_send`: the next one is refused, the guest reads EOF). The daemon's
/// sink builds the channel at this depth, and the AVF transport's accept
/// backlog on the inference port is the same number
/// (`NativeMacOsVmBackend::listener_backlog`): the transport holds at most
/// what the channel can take.
pub const INFERENCE_QUEUE_DEPTH: usize = 16;

/// In-guest loopback address the agent entrypoint's inference pump
/// listens on. The `proxenos://broker` base-url sentinel translates to
/// `http://{INFERENCE_GUEST_ADDR}` (+ the flavor's `/v1` suffix
/// convention) at recipe launch. Mirrored as a literal in
/// `proxenos-agent-entrypoint` (which deliberately does not depend on
/// this crate).
pub const INFERENCE_GUEST_ADDR: &str = "127.0.0.1:52002";

/// File name of the per-sandbox inference UDS on native-Linux. Bound
/// inside the per-sandbox control directory, so the `DaemonSocket`
/// directory bind carries it into the guest at
/// `/run/proxenos/inference.sock` (the `egress.sock` precedent).
pub const INFERENCE_SOCKET_FILENAME: &str = "inference.sock";

/// Env var the backends inject (literal) when the channel is wired; its
/// value is [`INFERENCE_GUEST_ADDR`]. Both gates the entrypoint's pump
/// startup and tells it where to bind — the `PROXENOS_EGRESS_PROXY`
/// precedent exactly.
pub const INFERENCE_LISTEN_ENV: &str = "PROXENOS_INFERENCE_LISTEN";

/// Object-safe alias for a channel connection's byte stream — a UDS
/// stream on Linux, a vsock stream on AVF. The sink only ever sees the
/// duplex bytes.
pub trait InferenceDuplex: AsyncRead + AsyncWrite + Send + Unpin {}
impl<T: AsyncRead + AsyncWrite + Send + Unpin> InferenceDuplex for T {}

/// A boxed channel connection as pushed into the sink.
pub type BoxedInferenceStream = Box<dyn InferenceDuplex>;

/// Per-sandbox sender half of the channel. The backend's accept loop
/// owns it and pushes each accepted connection; when the loop ends
/// (listener error on VM death, or task abort at destroy) the handle
/// drops and the daemon-side server for this sandbox shuts down.
#[derive(Clone)]
pub struct InferenceChannelHandle {
    sender: tokio::sync::mpsc::Sender<BoxedInferenceStream>,
}

impl InferenceChannelHandle {
    /// Wrap the sender half produced by the daemon's sink implementation.
    pub fn new(sender: tokio::sync::mpsc::Sender<BoxedInferenceStream>) -> Self {
        Self { sender }
    }

    /// Push one accepted connection. Returns `false` when the daemon-side
    /// server is gone (daemon shutdown) — the caller just drops the
    /// stream; the guest sees a closed connection.
    pub fn push(&self, stream: BoxedInferenceStream) -> bool {
        self.sender.try_send(stream).is_ok()
    }
}

impl std::fmt::Debug for InferenceChannelHandle {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("InferenceChannelHandle")
            .finish_non_exhaustive()
    }
}

/// The daemon-injected seam: opens one inference-serving channel per
/// sandbox. The daemon's implementation spawns an HTTP server task over
/// the returned handle's receiver half with `sandbox:<id>` attribution
/// bound structurally; the backends never see HTTP.
pub trait InferenceConnectionSink: Send + Sync {
    /// Open the channel for `sandbox_id`. Called once per sandbox at
    /// create-time iff the spec carries `Mount::InferenceSocket`. The
    /// serving side lives until every clone of the returned handle drops.
    fn open(&self, sandbox_id: SandboxId) -> InferenceChannelHandle;
}
