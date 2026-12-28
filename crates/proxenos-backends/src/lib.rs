// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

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
pub mod llamacpp;
pub mod lmstudio;
pub mod mlx;
pub mod openai_compatible;
pub mod reconcile;
pub mod vllm;

pub use anthropic::AnthropicAdapter;
pub use llamacpp::LlamaCppAdapter;
pub use lmstudio::LmStudioAdapter;
pub use mlx::MlxAdapter;
pub use openai_compatible::OpenAiCompatibleAdapter;
pub use reconcile::{ReconcileReport, reconcile_pools};
pub use vllm::VllmAdapter;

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

    /// Trigger an on-demand throughput benchmark for one model and return the
    /// measured sample (v1.0/phase-6, milestone 6.4 — throughput's first and
    /// only writer).
    ///
    /// Unlike [`BackendAdapter::probe`] — which NEVER benchmarks, the normative
    /// never-fault-in-to-measure rule — this is the deliberate, operator-explicit
    /// carve-out: it loads the model into memory and runs real inference, which
    /// on a demand-paged backend evicts whatever is resident. It is reached only
    /// through the manage-gated `calibrate_pool` RPC; the periodic probe never
    /// calls it.
    ///
    /// The default impl returns [`AdapterError::Unsupported`]: hosted providers
    /// expose no benchmark surface (their throughput is whatever they report, if
    /// anything — never something this system measures), and a backend kind that
    /// cannot self-benchmark fails fast and typed rather than guessing. Only
    /// [`MlxAdapter`] overrides it (against oMLX's own prefix-cache-aware bench).
    ///
    /// `credential` mirrors [`BackendAdapter::probe`]: the daemon-internal
    /// resolver reads the backend's bound credential (when it has one — a keyed
    /// oMLX is a valid configuration) and the adapter borrows it for the call.
    /// The default impl returns before touching it, so a hosted attempt never
    /// uses the secret.
    async fn trigger_bench(
        &self,
        _endpoint_url: &str,
        _credential: Option<&Secret>,
        _model_variant_id: &str,
    ) -> Result<ThroughputSample, AdapterError> {
        Err(AdapterError::Unsupported { kind: self.kind() })
    }

    /// Ensure `model_variant_id` is loaded and ready to serve, for backends with
    /// an on-demand load API (v1.0/0.10.5). Called by the inference path
    /// (`proxenos-endpoint` dispatch) BEFORE forwarding to a target whose
    /// advisory residency is [`proxenos_pools::Residency::PagedOut`] — the
    /// demand-driven load, NOT the probe. The never-fault-in-to-measure rule for
    /// [`BackendAdapter::probe`] is UNCHANGED: this is a separate, demand-path
    /// action, never reached from a probe.
    ///
    /// The default is a **no-op**: a backend with no load API is "already ready"
    /// from the caller's view, so routing proceeds exactly as today (oMLX,
    /// Anthropic, OpenAI-compatible). Only backends that can load on demand
    /// (LM Studio) override it.
    ///
    /// `endpoint_url`/`credential` mirror [`BackendAdapter::probe`].
    /// Implementations MUST be **idempotent** — a no-op when the model is already
    /// loaded — because a blind load can spawn a duplicate instance on some
    /// engines (LM Studio's `/load` is not idempotent). Errors are advisory: the
    /// caller logs and dispatches anyway (a still-unloaded target then fails on
    /// its own, through the normal before-first-byte path).
    async fn ensure_loaded(
        &self,
        _endpoint_url: &str,
        _credential: Option<&Secret>,
        _model_variant_id: &str,
    ) -> Result<(), AdapterError> {
        Ok(())
    }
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
    /// The adapter does not support the requested operation for this backend
    /// kind (v1.0/6.4). Returned by the default [`BackendAdapter::trigger_bench`]
    /// for hosted kinds — hosted throughput is never measured.
    #[error("operation not supported for backend kind {kind:?}")]
    Unsupported {
        /// The backend kind that does not support the operation.
        kind: BackendKind,
    },
}

/// Build an adapter's HTTP client: `timeout`-bounded and **never following a
/// redirect**.
///
/// `reqwest`'s default is `Policy::limited(10)`, which is wrong for every
/// adapter in this crate and dangerous for two of them:
///
/// - **Credential replay.** Anthropic authenticates with the custom header
///   `x-api-key`, which is NOT in `reqwest`'s cross-host strip set
///   (`Authorization` / `Cookie` / `Cookie2` / `Proxy-Authorization` /
///   `WWW-Authenticate`), so a `302` to a foreign host replays the operator's
///   API key verbatim. The LM Studio load path POSTs a body, which a
///   `307`/`308` replays whole.
/// - **Registered-endpoint drift.** A probe result is applied to the registry
///   under the backend the operator registered. Following a hop means the
///   catalog the reconcile writes (or deletes against) came from a host the
///   operator never registered — which walks around ADR 0012's loopback rule
///   for local backends and composes with the destructive-empty rule: a
///   redirect target answering any 200 JSON parses to zero models.
///
/// A backend that answers a redirect is therefore a probe *failure*, which by
/// the down-backend-no-churn rule records `Unreachable` and leaves the pools
/// intact — visible, never destructive.
///
/// A proxy that proxd's environment names is used only with `Proxy::Environment`.
fn probe_client(
    timeout: std::time::Duration,
    proxy: Proxy,
) -> Result<reqwest::Client, AdapterError> {
    let builder = reqwest::Client::builder()
        .timeout(timeout)
        .redirect(reqwest::redirect::Policy::none());
    match proxy {
        Proxy::Never => builder.no_proxy(),
        Proxy::Environment => builder,
    }
    .build()
    .map_err(|e| AdapterError::ClientInit(e.to_string()))
}

enum Proxy {
    Never,
    /// As `HTTPS_PROXY`, `HTTP_PROXY`, `ALL_PROXY` and `NO_PROXY` say.
    Environment,
}

/// The client of a local engine's adapter. It never uses a proxy: the server is on
/// this computer.
pub(crate) fn local_client(timeout: std::time::Duration) -> Result<reqwest::Client, AdapterError> {
    probe_client(timeout, Proxy::Never)
}

/// The clients of a hosted provider's adapter, which can also be registered with an
/// address on this computer.
pub(crate) struct HostedClients {
    direct: reqwest::Client,
    hosted: reqwest::Client,
}

impl HostedClients {
    pub(crate) fn new(timeout: std::time::Duration) -> Result<Self, AdapterError> {
        Ok(Self {
            direct: probe_client(timeout, Proxy::Never)?,
            hosted: probe_client(timeout, Proxy::Environment)?,
        })
    }

    /// The client for `endpoint_url`: no proxy for an address on this computer.
    pub(crate) fn for_url(&self, endpoint_url: &str) -> &reqwest::Client {
        if proxenos_pools::is_loopback_url(endpoint_url) {
            &self.direct
        } else {
            &self.hosted
        }
    }
}

/// The backend server origin (`scheme://host[:port]`) derived from a registered
/// `/v1` endpoint URL. A residency-aware local adapter (oMLX, LM Studio) serves
/// its discovery / liveness paths at the server *root* (`/health`,
/// `/openapi.json`, `/api/v1/models`) while inference rides `/v1/…` under it, so
/// the adapter builds absolute paths from the origin rather than joining onto the
/// `/v1` base (where a missing trailing slash would silently drop the `/v1`
/// segment). Shared by [`mlx`], [`lmstudio`], and [`vllm`] — the second user was
/// the rule's trigger for the helper, not a violation.
pub(crate) fn origin(endpoint_url: &str) -> Result<String, AdapterError> {
    let parsed = url::Url::parse(endpoint_url).map_err(|e| AdapterError::InvalidEndpoint {
        url: endpoint_url.to_string(),
        detail: e.to_string(),
    })?;
    let origin = parsed.origin();
    if !origin.is_tuple() {
        return Err(AdapterError::InvalidEndpoint {
            url: endpoint_url.to_string(),
            detail: "endpoint has no usable scheme/host origin".to_string(),
        });
    }
    Ok(origin.ascii_serialization())
}

/// Quantization parsed from a model id — for backends with no quantization
/// field, where the precision is embedded in the HF-style id/path. Recognized
/// precision tokens only; unrecognized → `None` (never guessed). Named formats
/// precede generic bit-widths so a multi-token id (`…-OptiQ-4bit`,
/// `…-MXFP4-Q8`) resolves to the real weight precision (`4bit`, `mxfp4`). The
/// oMLX 0.4.2 capture added `bf16`/`mxfp4`; the vLLM work added
/// `awq`/`gptq`/`fp8` (the HF-conventional CUDA-class suffixes the
/// design-notes decision-2 table names — e.g. `…-AWQ`, `…-GPTQ`, `…-FP8`).
/// Shared by [`mlx`] and [`vllm`] — hoisted at the second user, the
/// [`origin`] precedent.
const QUANT_TOKENS: &[&str] = &[
    "mxfp4", "awq", "gptq", "fp16", "bf16", "fp8", "8bit", "4bit",
];

pub(crate) fn parse_quantization(id: &str) -> Option<String> {
    let lower = id.to_ascii_lowercase();
    QUANT_TOKENS
        .iter()
        .find(|token| lower.contains(*token))
        .map(|token| (*token).to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn origin_drops_the_v1_path() {
        let o = origin("http://127.0.0.1:8000/v1").expect("origin");
        assert_eq!(o, "http://127.0.0.1:8000");
    }

    #[test]
    fn origin_rejects_non_http_scheme() {
        assert!(matches!(
            origin("file:///etc/passwd"),
            Err(AdapterError::InvalidEndpoint { .. })
        ));
    }

    #[test]
    fn quantization_recognizes_real_tokens_and_rejects_unknown() {
        for (id, want) in [
            ("Qwen3.6-35B-A3B-OptiQ-4bit", Some("4bit")),
            ("Qwen3-Coder-Next-8bit", Some("8bit")),
            ("gemma-4-E2B-it-assistant-bf16", Some("bf16")),
            ("bge-m3-mlx-fp16", Some("fp16")),
            // mxfp4 wins over the trailing -Q8.
            ("gpt-oss-120b-MXFP4-Q8", Some("mxfp4")),
            // The HF-conventional CUDA-class suffixes (the vLLM capture).
            ("Qwen/Qwen2.5-7B-Instruct-AWQ", Some("awq")),
            ("TheBloke/Llama-2-7B-GPTQ", Some("gptq")),
            ("neuralmagic/Meta-Llama-3-8B-Instruct-FP8", Some("fp8")),
            ("some-model-without-a-quant-tag", None),
        ] {
            assert_eq!(
                parse_quantization(id).as_deref(),
                want,
                "quant parse for {id}"
            );
        }
    }
}
