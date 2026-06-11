// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Dustin Douglas

//! Backend adapters — the components that probe an inference backend's
//! endpoints and report what they observed for application onto the
//! v1.0/phase-1 pool registry (v1.0/phase-2; design basis [Amendment 02]'s
//! adapter pattern + [Amendment 07]'s paging/residency model).
//!
//! The [`BackendAdapter`] trait is the abstraction; [`MlxAdapter`] is the first
//! implementation, against oMLX. An adapter is **registry-unaware**: it produces
//! a [`ProbeResult`], and the daemon's reconcile routine (milestone 2.4) applies
//! that to the registry. The adapter is the ONLY component that talks to a
//! backend's endpoint — the registry never makes network calls.
//!
//! The empirical oMLX field mapping is locked in
//! `docs/prds/v1.0/phase-2-design-notes.md`.
//!
//! [Amendment 02]: ../../../docs/architecture/amendments/02-inference-backends.md
//! [Amendment 07]: ../../../docs/architecture/amendments/07-paging-policy-and-residency.md

#![deny(missing_docs)]

pub mod anthropic;
pub mod mlx;
pub mod openai_compatible;
pub mod reconcile;

pub use anthropic::AnthropicAdapter;
pub use mlx::MlxAdapter;
pub use openai_compatible::OpenAiCompatibleAdapter;
pub use reconcile::{ReconcileReport, reconcile_pools};

use async_trait::async_trait;
use proxenos_credentials::Secret;
use proxenos_pools::{
    Acceleration, BackendKind, CostVector, ModelFacts, Residency, ThroughputSample,
};

/// What a probe observed about a backend and the models it serves. The reconcile
/// routine applies this to the registry; the adapter itself is registry-unaware
/// beyond producing this value.
///
/// A backend that is simply **down** is reported as `reachable: false` with empty
/// `pools` — NOT an [`AdapterError`]. An `Err` is reserved for a genuine fault:
/// a response the adapter cannot parse, or a misconfigured endpoint.
#[derive(Debug, Clone, PartialEq)]
pub struct ProbeResult {
    /// Whether the backend answered its liveness probe.
    pub reachable: bool,
    /// The backend's reported software version. `None` = not determined.
    pub backend_version: Option<String>,
    /// The memory ceiling the backend reports it enforces, in bytes. `None` =
    /// not reported (the registry then keeps the last-known value).
    pub observed_memory_ceiling_bytes: Option<u64>,
    /// One entry per generative model the backend currently serves
    /// (embeddings / rerankers / TTS are filtered out by the adapter). Empty
    /// when `reachable` is `false`.
    pub pools: Vec<DiscoveredPool>,
}

/// A generative model discovered on a backend, mapped onto the phase-1
/// [`proxenos_pools::ProbedPool`] shape (the reconcile routine supplies the
/// backend id and the local-free cost vector).
///
/// `effective_throughput` is `None` unless the adapter read a *prior* benchmark
/// result — the probe NEVER measures, which would fault a model into memory and
/// evict the operator's working set.
#[derive(Debug, Clone, PartialEq)]
pub struct DiscoveredPool {
    /// The backend-reported model identity.
    pub model_variant_id: String,
    /// Serving-variant discriminant; `None` for oMLX (no exposed variants).
    pub serving_variant: Option<String>,
    /// Intrinsic model facts mapped from the backend's metadata.
    pub model_facts: ModelFacts,
    /// Acceleration realized on this pool (a conservative default for oMLX,
    /// which exposes no per-model speculative/draft state).
    pub acceleration: Acceleration,
    /// Advisory residency derived from the backend's load state.
    pub residency: Residency,
    /// Effective throughput, only if read from a prior benchmark; else `None`.
    pub effective_throughput: Option<ThroughputSample>,
    /// The cost vector for this pool. Local backends (oMLX) report zeros; hosted
    /// adapters supply probe-derived pricing where the provider offers it
    /// (OpenRouter) and zeros where it does not (Anthropic). The reconcile lifts
    /// it onto the [`proxenos_pools::ProbedPool`] verbatim (v1.0/phase-5).
    pub cost_vector: CostVector,
}

/// An adapter that probes one kind of backend.
///
/// Implementations are stateless beyond their HTTP client and are dispatched by
/// [`BackendAdapter::kind`] against a registered backend's
/// [`proxenos_pools::BackendKind`].
#[async_trait]
pub trait BackendAdapter: Send + Sync {
    /// The backend kind this adapter handles.
    fn kind(&self) -> BackendKind;

    /// Probe a backend's endpoint and report what was observed.
    ///
    /// A backend that is simply down yields `Ok(ProbeResult { reachable: false,
    /// .. })`, not an `Err`. An `Err` signals a fault the caller should log and
    /// treat as unreachable: a response the adapter cannot parse, a
    /// misconfigured endpoint, or — for hosted backends — a rejected credential
    /// ([`AdapterError::Unauthorized`], which the reconcile uses to drive a
    /// single credential re-resolution + retry).
    ///
    /// `credential` carries the plaintext the daemon-internal
    /// [`crate::reconcile`] resolver read for the backend (v1.0/phase-5 hosted
    /// providers). It is `None` for keyless backends (v1 oMLX on loopback); the
    /// adapter owns the auth-header shape (`x-api-key` vs `Authorization: Bearer`)
    /// and borrows the secret only for the duration of the call.
    async fn probe(
        &self,
        endpoint_url: &str,
        credential: Option<&Secret>,
    ) -> Result<ProbeResult, AdapterError>;
}

/// A fault during a probe that is NOT "the backend is down" (which is a normal
/// `Ok(reachable: false)`): a response the adapter cannot parse, or a
/// misconfigured endpoint.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum AdapterError {
    /// The HTTP client could not be initialized (e.g. the TLS backend failed to
    /// load). Surfaced from adapter construction, not a probe.
    #[error("failed to initialize HTTP client: {0}")]
    ClientInit(String),
    /// The configured endpoint URL could not be parsed into a server origin.
    #[error("invalid backend endpoint URL {url:?}: {detail}")]
    InvalidEndpoint {
        /// The offending URL.
        url: String,
        /// Why it could not be used.
        detail: String,
    },
    /// The backend answered, but its response could not be parsed as the shape
    /// the adapter expects.
    #[error("malformed response from {endpoint}: {detail}")]
    MalformedResponse {
        /// The endpoint path that returned the unparseable body.
        endpoint: String,
        /// The parse-error detail.
        detail: String,
    },
    /// The backend rejected the credential (HTTP 401, v1.0/phase-5 hosted
    /// providers). The reconcile drives a single resolver invalidate +
    /// re-resolve + retry off this variant before recording the backend
    /// Unreachable. Carries only the endpoint — NEVER the secret (plaintext
    /// rule).
    #[error("authentication rejected (HTTP 401) by {endpoint}")]
    Unauthorized {
        /// The endpoint that returned the 401.
        endpoint: String,
    },
}
