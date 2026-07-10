// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! The outbound mesh-inference seam (byzantion/4.3).
//!
//! [`MeshInferenceDialer`] is the endpoint-side contract for the remote
//! divert in `forward_chain`: a route candidate with a structural remote
//! origin is handed to the dialer instead of a local backend. The trait is
//! deliberately mesh-free — no iroh, no envelope types — so the endpoint
//! crate stays hermetic; the ONE implementation lives daemon-side over the
//! mesh supervisor (the `Kernel.peer_audit` OnceLock precedent) and owns:
//! the `MeshInference` envelope mint, the `proxenos/inference/1` dial +
//! `ConnKind::Inference` registration, the frame protocol, and the
//! dial+first-frame (~30 s) / pre-header per-frame gap (~60 s,
//! `InfProgress` resets) timeouts.
//!
//! `EndpointState.mesh_dialer` is `None` unless the daemon runs mesh with
//! `use_fleet_inference` — the same condition that lets remote candidates
//! into the snapshot, so the divert arm is structurally dead everywhere
//! else.

use axum::body::Bytes;
use axum::http::HeaderMap;
use futures_util::stream::BoxStream;
use proxenos_pools::PoolId;
use proxenos_routing::ApiFlavor;

use crate::serve::ByteStreamError;

/// One remote inference attempt over the mesh data plane.
#[async_trait::async_trait]
pub trait MeshInferenceDialer: Send + Sync {
    /// Dial the owning peer and serve one request over
    /// `proxenos/inference/1`.
    ///
    /// Returns at the FIRST response byte (`InfRespHeader`). Every failure
    /// before that — an `InfRefused`, a dial/mint failure, a pre-header gap
    /// timeout — is `Err` (before-first-byte: the caller's chain walks on).
    /// After `Ok`, bytes are verbatim: mid-stream death surfaces as a stream
    /// `Err` item (truncation on the wire), never a retry.
    async fn dial_inference(
        &self,
        request: MeshInferenceRequest,
    ) -> Result<MeshInferenceResponse, MeshDialError>;
}

/// The requester's half of one mesh inference stream.
pub struct MeshInferenceRequest {
    /// The owning peer's device UUID (canonical mesh identity — from
    /// `RouteCandidate.origin`; the display-only node name never routes).
    pub peer_device_uuid: String,
    /// The target pool on the SERVING seat (`InfHeader.pool_id`).
    pub pool_id: PoolId,
    /// The target pool's model id — the MINT input: the impl wraps a
    /// `MeshInference` grant whose pattern admits exactly this model. NOT a
    /// body rewrite input (the body crosses VERBATIM; the ONE rewrite is the
    /// serving seat's).
    pub model_variant_id: String,
    /// The request's API flavor (`InfHeader.flavor`).
    pub flavor: ApiFlavor,
    /// The client's `stream` flag (`InfHeader.stream` — advisory to the
    /// serving seat; the requester's own edge shaping keys off its copy).
    pub stream: bool,
    /// The requester's post-strip headers (`InfHeader.headers`).
    pub headers: HeaderMap,
    /// The client body, VERBATIM.
    pub body: Bytes,
}

/// The serving seat's response, streaming from `InfRespHeader` on.
pub struct MeshInferenceResponse {
    /// The upstream HTTP status, verbatim (`InfRespHeader.status`).
    pub status: u16,
    /// The upstream response headers, verbatim (`InfRespHeader.headers`).
    pub headers: HeaderMap,
    /// Response bytes after the header, verbatim; an `Err` item is
    /// truncation (mid-stream death is never retried).
    pub body: BoxStream<'static, Result<Bytes, ByteStreamError>>,
}

/// Why a dial failed — all arms are before-first-byte by construction (the
/// trait contract), so `forward_chain` treats every variant as
/// failover-eligible; the split exists for log honesty.
#[derive(Debug)]
#[non_exhaustive]
pub enum MeshDialError {
    /// The serving seat sent `InfRefused { reason }` (the append-only
    /// refusal string, carried verbatim).
    Refused(String),
    /// Dial/transport failure, unknown peer, a pre-header gap timeout, or
    /// the supervisor not (yet) running.
    Unavailable(String),
    /// A structural fault (mint refusal, protocol violation).
    Internal(String),
}

impl std::fmt::Display for MeshDialError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            MeshDialError::Refused(reason) => write!(f, "peer refused: {reason}"),
            MeshDialError::Unavailable(detail) => write!(f, "peer unavailable: {detail}"),
            MeshDialError::Internal(detail) => write!(f, "mesh dial fault: {detail}"),
        }
    }
}

impl std::error::Error for MeshDialError {}
