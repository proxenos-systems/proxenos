// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Dustin Douglas

//! The oMLX backend adapter (v1.0/phase-2).
//!
//! oMLX is a demand-paged, continuously-batching MLX inference server for Apple
//! Silicon with an OpenAI-compatible API. This adapter probes three endpoints —
//! `/health` (liveness), `/openapi.json` (version), and `/v1/models/status`
//! (per-model load state) — and maps the result onto the pool registry per the
//! locked mapping in `docs/prds/v1.0/phase-2-design-notes.md`.
//!
//! The response structs are **allow-unknown** (no `deny_unknown_fields`): a
//! patch bump that adds a field or a new `model_type` value must not fail the
//! probe. The mapping keys only on structural fields a patch release does not
//! rename; the 0.4.2 fixture capture (`tests/fixtures/omlx-0.4.2/`) re-verified
//! them.

use crate::{AdapterError, BackendAdapter, DiscoveredPool, ProbeResult};
use async_trait::async_trait;
use proxenos_credentials::Secret;
use proxenos_pools::{
    Acceleration, BackendKind, CostVector, Modality, ModelFacts, Residency, ThroughputSample,
};
use std::time::Duration;

/// The per-probe HTTP timeout. Generous enough for a cold `/v1/models/status`
/// (oMLX's admin snapshot is lock-free under load), short enough that a hung
/// backend never stalls the reconcile interval.
const PROBE_TIMEOUT: Duration = Duration::from_secs(10);

/// The on-demand bench (v1.0/6.4) request shape — one prompt length, no batch
/// sizes, so the run produces exactly one single-request result row. The
/// generation length matches the oMLX admin UI's fixed default. These are not
/// operator-tunable in v1: a calibration is an idle (concurrency-1) decode-speed
/// measurement, not a sweep.
const BENCH_PROMPT_TOKENS: u32 = 1024;
const BENCH_GENERATION_TOKENS: u32 = 128;

/// How long to wait between `/results` polls while a bench runs. Each poll is a
/// cheap read of the backend's current bench state; the run itself proceeds in
/// an oMLX background task.
const BENCH_POLL_INTERVAL: Duration = Duration::from_secs(2);

/// The overall deadline for a single calibration. A cold model load plus a
/// warmup + a 1024/128 run is seconds on a warm host but can be much longer on
/// first load of a large model; this bounds a wedged backend without truncating
/// a legitimately slow load. (Calibration is operator-explicit and rare, unlike
/// the interval-bounded probe.)
const BENCH_DEADLINE: Duration = Duration::from_secs(600);

/// Adapter for an oMLX backend.
pub struct MlxAdapter {
    http: reqwest::Client,
}

impl MlxAdapter {
    /// Construct an adapter with a timeout-bounded HTTP client. Fails only if the
    /// HTTP/TLS backend cannot be initialized (a catastrophic environment fault,
    /// surfaced at daemon startup rather than panicking).
    pub fn new() -> Result<Self, AdapterError> {
        let http = reqwest::Client::builder()
            .timeout(PROBE_TIMEOUT)
            .build()
            .map_err(|e| AdapterError::ClientInit(e.to_string()))?;
        Ok(Self { http })
    }

    /// The oMLX server origin (`scheme://host[:port]`) derived from the
    /// registered `/v1` endpoint URL. oMLX serves `/health` and `/openapi.json`
    /// at the server root and `/v1/…` under it, so the adapter builds absolute
    /// paths from the origin rather than joining onto the `/v1` base (where a
    /// missing trailing slash would silently drop the `/v1` segment).
    fn origin(endpoint_url: &str) -> Result<String, AdapterError> {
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

    /// `GET {origin}/health` → reachable. A connection failure (the backend is
    /// down) is a clean `false`, not an error. Liveness is HTTP 2xx, not a
    /// body-string match — robust against a `/health` body that drifts across
    /// patch releases.
    async fn check_health(&self, origin: &str) -> bool {
        let url = format!("{origin}/health");
        match self.http.get(&url).send().await {
            Ok(resp) => resp.status().is_success(),
            Err(_) => false,
        }
    }

    /// `GET {origin}/openapi.json` → `.info.version`. Best-effort: a missing or
    /// unparseable document yields `None` (the registry then keeps the
    /// last-known version), never an `Err` — version is descriptive, not a
    /// reachability signal.
    async fn fetch_version(&self, origin: &str) -> Option<String> {
        let url = format!("{origin}/openapi.json");
        let doc: OpenApiDoc = self.http.get(&url).send().await.ok()?.json().await.ok()?;
        doc.info
            .version
            .map(|v| v.trim().to_string())
            .filter(|v| !v.is_empty())
    }

    /// `GET {origin}/v1/models/status` → the per-model snapshot. Once liveness
    /// has passed this is **mandatory**: any failure (transport, non-success
    /// status, or unparseable body) is an `Err`, never an empty result — see
    /// [`MlxAdapter::probe`] for why returning reachable-with-no-pools would be
    /// destructive.
    async fn fetch_models_status(&self, origin: &str) -> Result<ModelsStatus, AdapterError> {
        const ENDPOINT: &str = "/v1/models/status";
        let malformed = |detail: String| AdapterError::MalformedResponse {
            endpoint: ENDPOINT.to_string(),
            detail,
        };
        let resp = self
            .http
            .get(format!("{origin}{ENDPOINT}"))
            .send()
            .await
            .map_err(|e| malformed(format!("request failed: {e}")))?
            .error_for_status()
            .map_err(|e| malformed(format!("non-success status: {e}")))?;
        resp.json::<ModelsStatus>()
            .await
            .map_err(|e| malformed(format!("invalid JSON: {e}")))
    }

    /// `POST {origin}/admin/api/bench/start` → the `bench_id`. The body is the
    /// minimal idle-calibration shape (one prompt length, no batch sizes). A
    /// keyed oMLX (operator chose `--api-key`) is authenticated with
    /// `Authorization: Bearer`; our deployment is keyless so this is normally
    /// absent (the admin-surface keyed-auth header is the OpenAI-compatible
    /// convention oMLX exposes — unverified against `/admin` in v1, which our
    /// keyless live test does not exercise). A 401 maps to
    /// [`AdapterError::Unauthorized`]; a 409 (another bench already running) or
    /// any other non-success maps to [`AdapterError::MalformedResponse`].
    async fn bench_start(
        &self,
        origin: &str,
        credential: Option<&Secret>,
        model_variant_id: &str,
    ) -> Result<String, AdapterError> {
        const ENDPOINT: &str = "/admin/api/bench/start";
        let url = format!("{origin}{ENDPOINT}");
        let mut req = self.http.post(&url).json(&BenchStartRequest {
            model_id: model_variant_id,
            prompt_lengths: &[BENCH_PROMPT_TOKENS],
            generation_length: BENCH_GENERATION_TOKENS,
            batch_sizes: &[],
        });
        if let Some(secret) = credential {
            let key = secret
                .as_str()
                .map_err(|_| AdapterError::MalformedResponse {
                    endpoint: ENDPOINT.to_string(),
                    detail: "credential is not valid UTF-8".to_string(),
                })?;
            req = req.bearer_auth(key);
        }
        let resp = req
            .send()
            .await
            .map_err(|e| AdapterError::MalformedResponse {
                endpoint: ENDPOINT.to_string(),
                detail: format!("request failed: {e}"),
            })?;
        let status = resp.status();
        if status == reqwest::StatusCode::UNAUTHORIZED {
            return Err(AdapterError::Unauthorized {
                endpoint: ENDPOINT.to_string(),
            });
        }
        if !status.is_success() {
            return Err(AdapterError::MalformedResponse {
                endpoint: ENDPOINT.to_string(),
                detail: format!("non-success status starting benchmark: {status}"),
            });
        }
        let started: BenchStarted =
            resp.json()
                .await
                .map_err(|e| AdapterError::MalformedResponse {
                    endpoint: ENDPOINT.to_string(),
                    detail: format!("invalid start response JSON: {e}"),
                })?;
        if started.bench_id.trim().is_empty() {
            return Err(AdapterError::MalformedResponse {
                endpoint: ENDPOINT.to_string(),
                detail: "start response carried no bench_id".to_string(),
            });
        }
        Ok(started.bench_id)
    }

    /// `GET {origin}/admin/api/bench/{bench_id}/results` → the current bench
    /// state. Returns `Some(sample)` once the run reaches `status:"completed"`
    /// (mapping the single-request row's `gen_tps`), an `Err` once it reaches
    /// `status:"error"` (carrying the backend's error message), and `None` while
    /// it is still running (any non-terminal status) so the caller keeps
    /// polling.
    async fn bench_poll(
        &self,
        origin: &str,
        bench_id: &str,
    ) -> Result<Option<ThroughputSample>, AdapterError> {
        let endpoint = format!("/admin/api/bench/{bench_id}/results");
        let url = format!("{origin}{endpoint}");
        let malformed = |detail: String| AdapterError::MalformedResponse {
            endpoint: endpoint.clone(),
            detail,
        };
        let resp = self
            .http
            .get(&url)
            .send()
            .await
            .map_err(|e| malformed(format!("request failed: {e}")))?
            .error_for_status()
            .map_err(|e| malformed(format!("non-success status: {e}")))?;
        let results: BenchResults = resp
            .json()
            .await
            .map_err(|e| malformed(format!("invalid results JSON: {e}")))?;
        match results.status.as_str() {
            "completed" => {
                // The minimal body produces exactly one single-request row; map
                // its gen_tps (decode throughput — what the routing scorer
                // weighs) at concurrency 1.
                let single = results
                    .results
                    .iter()
                    .find(|r| r.test_type.as_deref() == Some("single"))
                    .ok_or_else(|| {
                        malformed("completed bench carried no single-request result".to_string())
                    })?;
                let gen_tps = single.gen_tps.ok_or_else(|| {
                    malformed("single-request result carried no gen_tps".to_string())
                })?;
                Ok(Some(ThroughputSample {
                    tok_per_s: gen_tps,
                    measured_at_concurrency: 1,
                }))
            }
            "error" => Err(malformed(format!(
                "backend benchmark failed: {}",
                results.error.as_deref().unwrap_or("(no detail reported)")
            ))),
            // "running"/"pending"/anything non-terminal: keep polling.
            _ => Ok(None),
        }
    }
}

#[async_trait]
impl BackendAdapter for MlxAdapter {
    fn kind(&self) -> BackendKind {
        BackendKind::Mlx
    }

    async fn probe(
        &self,
        endpoint_url: &str,
        // oMLX is keyless on loopback (v1); the credential slot is unused.
        _credential: Option<&Secret>,
    ) -> Result<ProbeResult, AdapterError> {
        let origin = Self::origin(endpoint_url)?;
        // /health is the liveness gate. A down backend is a clean
        // Ok(reachable: false) — NOT an Err — so the reconcile marks it
        // Unreachable and (down-backend no-churn) leaves its pools untouched.
        if !self.check_health(&origin).await {
            return Ok(ProbeResult {
                reachable: false,
                backend_version: None,
                observed_memory_ceiling_bytes: None,
                pools: Vec::new(),
            });
        }
        // Version is best-effort: a garbled /openapi.json never fails the probe.
        let backend_version = self.fetch_version(&origin).await;
        // Once liveness passes, /v1/models/status is required. An unreadable
        // status is a fault (Err), never an empty pool set: a reachable probe
        // with no pools would make the reconcile remove EVERY pool on the
        // backend over a transient blip. The Err routes through
        // record_backend_probe(_, false, …), which preserves the pools.
        let status = self.fetch_models_status(&origin).await?;
        Ok(ProbeResult {
            reachable: true,
            backend_version,
            observed_memory_ceiling_bytes: status.final_ceiling.filter(|&c| c > 0),
            pools: status.models.iter().filter_map(map_model).collect(),
        })
    }

    /// Trigger oMLX's own prefix-cache-aware throughput benchmark for one model
    /// and return the measured decode throughput. This is the operator-explicit
    /// carve-out from the never-fault-in-to-measure rule (the periodic probe
    /// never calls it): it loads the model and runs real inference.
    ///
    /// The flow is trigger → poll (the path oMLX's own admin UI uses, minus the
    /// SSE): `POST /admin/api/bench/start` returns a `bench_id`, then
    /// `GET /admin/api/bench/{bench_id}/results` is polled until the run reaches
    /// a terminal status. Reading `/results` (plain JSON) rather than the SSE
    /// stream avoids waiting on oMLX's post-run community upload and needs no
    /// stream parser.
    async fn trigger_bench(
        &self,
        endpoint_url: &str,
        credential: Option<&Secret>,
        model_variant_id: &str,
    ) -> Result<ThroughputSample, AdapterError> {
        let origin = Self::origin(endpoint_url)?;
        let bench_id = self
            .bench_start(&origin, credential, model_variant_id)
            .await?;
        let deadline = tokio::time::Instant::now() + BENCH_DEADLINE;
        loop {
            if let Some(sample) = self.bench_poll(&origin, &bench_id).await? {
                return Ok(sample);
            }
            if tokio::time::Instant::now() >= deadline {
                return Err(AdapterError::MalformedResponse {
                    endpoint: format!("/admin/api/bench/{bench_id}/results"),
                    detail: format!(
                        "benchmark did not complete within {}s",
                        BENCH_DEADLINE.as_secs()
                    ),
                });
            }
            tokio::time::sleep(BENCH_POLL_INTERVAL).await;
        }
    }
}

// =============================================================================
// Response models (allow-unknown — only the structural fields are named)
// =============================================================================

/// The `POST /admin/api/bench/start` request body (v1.0/6.4). One prompt length
/// + no batch sizes ⇒ a single single-request result row.
#[derive(serde::Serialize)]
struct BenchStartRequest<'a> {
    model_id: &'a str,
    prompt_lengths: &'a [u32],
    generation_length: u32,
    batch_sizes: &'a [u32],
}

/// The `POST /admin/api/bench/start` response — only the `bench_id` is read.
#[derive(serde::Deserialize)]
struct BenchStarted {
    bench_id: String,
}

/// The `GET /admin/api/bench/{bench_id}/results` response (allow-unknown). The
/// adapter reads `status` (`"completed"` / `"error"` are terminal), the
/// `error` message on failure, and the `results` rows on completion; the
/// `upload_state` (oMLX's community-leaderboard upload) is deliberately unread.
#[derive(serde::Deserialize)]
struct BenchResults {
    status: String,
    #[serde(default)]
    error: Option<String>,
    #[serde(default)]
    results: Vec<BenchResultRow>,
}

/// One benchmark result row (allow-unknown). The adapter keys on `test_type`
/// (`"single"`) and reads `gen_tps` (text-generation / decode tok/s);
/// `processing_tps` (prefill / PP) and the latency fields are captured by oMLX
/// but unused in v1 (prefill/decode-ratio scoring is reserved-unscored).
#[derive(serde::Deserialize)]
struct BenchResultRow {
    test_type: Option<String>,
    gen_tps: Option<f32>,
}

#[derive(serde::Deserialize)]
struct OpenApiDoc {
    info: OpenApiInfo,
}

#[derive(serde::Deserialize)]
struct OpenApiInfo {
    version: Option<String>,
}

#[derive(serde::Deserialize)]
struct ModelsStatus {
    /// The admission ceiling in bytes (`final_ceiling`). `None`/`0` → keep
    /// last-known.
    final_ceiling: Option<u64>,
    #[serde(default)]
    models: Vec<ModelStatus>,
}

#[derive(serde::Deserialize)]
struct ModelStatus {
    id: String,
    #[serde(default)]
    loaded: bool,
    #[serde(default)]
    pinned: bool,
    /// `llm` / `vlm` / `embedding` / `audio_tts` / `markitdown` — the generative
    /// filter and the modality mapping both key on this.
    model_type: Option<String>,
    /// The model family (`qwen3_next`, `gpt_oss`, …).
    config_model_type: Option<String>,
    max_context_window: Option<u32>,
    /// On-device weight size: measured once loaded.
    #[serde(default)]
    actual_size: Option<u64>,
    /// oMLX's pre-load size estimate (admission-control input).
    #[serde(default)]
    estimated_size: Option<u64>,
}

// =============================================================================
// Pure mappers (oMLX fields → phase-1 pool types)
// =============================================================================

/// oMLX residency, derived from the per-model load flags. `is_loading` is not
/// distinguished: a not-yet-loaded model — whether mid-load or fully cold — is a
/// `PagedOut` load-cost target, with no transitional enum state (design notes).
fn derive_residency(loaded: bool, pinned: bool) -> Residency {
    match (loaded, pinned) {
        (true, true) => Residency::Resident,
        (true, false) => Residency::Evictable,
        (false, _) => Residency::PagedOut,
    }
}

/// Quantization parsed from the model id — oMLX has no quant field; it is
/// embedded in the id/path. Recognized precision tokens only; unrecognized →
/// `None` (never guessed). Named formats precede generic bit-widths so a
/// multi-token id (`…-OptiQ-4bit`, `…-MXFP4-Q8`) resolves to the real weight
/// precision (`4bit`, `mxfp4`). The 0.4.2 capture added `bf16`/`mxfp4`.
const QUANT_TOKENS: &[&str] = &["mxfp4", "fp16", "bf16", "8bit", "4bit"];

fn parse_quantization(id: &str) -> Option<String> {
    let lower = id.to_ascii_lowercase();
    QUANT_TOKENS
        .iter()
        .find(|token| lower.contains(*token))
        .map(|token| (*token).to_string())
}

/// Map one oMLX model-status entry onto a [`DiscoveredPool`], or `None` if it is
/// not generative. The filter is an **allow-list** `{llm, vlm}` (not a deny-list
/// of known non-generative types), so a new oMLX `model_type` — like the
/// `markitdown` builtin that appeared at 0.4.2 — is skipped without a code
/// change. embeddings, rerankers, and TTS get no pool in v1.
fn map_model(m: &ModelStatus) -> Option<DiscoveredPool> {
    let modality = match m.model_type.as_deref() {
        Some("llm") => vec![Modality::Text],
        Some("vlm") => vec![Modality::Text, Modality::Vision],
        _ => return None,
    };
    let family = m
        .config_model_type
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string);
    Some(DiscoveredPool {
        model_variant_id: m.id.clone(),
        // oMLX exposes no per-model serving variant.
        serving_variant: None,
        model_facts: ModelFacts {
            // oMLX exposes no param counts; name-parsing would be a guess.
            total_params: None,
            active_params: None,
            // `Some(0)`/`null` → None (the phase-1 codec rejects Some(0)).
            context_window: m.max_context_window.filter(|&w| w > 0),
            modality,
            quantization: parse_quantization(&m.id),
            mtp_capable: false,
            family,
            // Measured size wins over the estimate; 0/null -> None (the
            // codec rejects Some(0)). Feeds the memory view (v1.0/8.4).
            size_bytes: m
                .actual_size
                .filter(|&b| b > 0)
                .or(m.estimated_size.filter(|&b| b > 0)),
        },
        // oMLX exposes no per-model speculative/draft state — conservative
        // default.
        acceleration: Acceleration {
            mtp_active: false,
            draft_model: None,
        },
        residency: derive_residency(m.loaded, m.pinned),
        // The probe NEVER benchmarks (a measurement would fault a model in and
        // evict the working set); throughput stays None until phase-6.
        effective_throughput: None,
        // oMLX is a local backend — inference is free; the cost vector is zeros
        // (hosted adapters in v1.0/phase-5 supply real pricing).
        cost_vector: CostVector {
            input_usd_per_mtok: 0.0,
            output_usd_per_mtok: 0.0,
            free_tier_quota_tok: None,
        },
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kind_is_mlx() {
        let adapter = MlxAdapter::new().expect("client init");
        assert_eq!(adapter.kind(), BackendKind::Mlx);
    }

    #[test]
    fn usable_as_boxed_trait_object() {
        // The reconcile routine (2.4) dispatches over `&[Box<dyn BackendAdapter>]`,
        // so the adapter must be object-safe.
        let adapter: Box<dyn BackendAdapter> = Box::new(MlxAdapter::new().expect("client init"));
        assert_eq!(adapter.kind(), BackendKind::Mlx);
    }

    #[test]
    fn origin_drops_the_v1_path() {
        let o = MlxAdapter::origin("http://127.0.0.1:8000/v1").expect("origin");
        assert_eq!(o, "http://127.0.0.1:8000");
    }

    #[test]
    fn origin_rejects_non_http_scheme() {
        assert!(matches!(
            MlxAdapter::origin("file:///etc/passwd"),
            Err(AdapterError::InvalidEndpoint { .. })
        ));
    }

    #[test]
    fn residency_covers_every_branch() {
        assert_eq!(derive_residency(true, true), Residency::Resident);
        assert_eq!(derive_residency(true, false), Residency::Evictable);
        assert_eq!(derive_residency(false, false), Residency::PagedOut);
        // A pinned-but-not-yet-loaded model is still PagedOut (load-cost).
        assert_eq!(derive_residency(false, true), Residency::PagedOut);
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
            ("some-model-without-a-quant-tag", None),
        ] {
            assert_eq!(
                parse_quantization(id).as_deref(),
                want,
                "quant parse for {id}"
            );
        }
    }

    /// Build a `ModelStatus` for the mapper tests.
    fn ms(id: &str, model_type: &str, loaded: bool, pinned: bool) -> ModelStatus {
        ModelStatus {
            id: id.to_string(),
            loaded,
            pinned,
            model_type: Some(model_type.to_string()),
            config_model_type: Some("test_family".to_string()),
            max_context_window: Some(4096),
            actual_size: None,
            estimated_size: Some(6_000_000_000),
        }
    }

    #[test]
    fn size_bytes_prefers_actual_over_estimated_and_filters_zero() {
        let mut m = ms("m-4bit", "llm", true, false);
        m.actual_size = Some(5_000_000_000);
        m.estimated_size = Some(6_000_000_000);
        let facts = map_model(&m).expect("llm maps").model_facts;
        assert_eq!(facts.size_bytes, Some(5_000_000_000), "measured wins");
        m.actual_size = Some(0);
        let facts = map_model(&m).expect("llm maps").model_facts;
        assert_eq!(
            facts.size_bytes,
            Some(6_000_000_000),
            "0 actual -> estimate"
        );
        m.estimated_size = None;
        let facts = map_model(&m).expect("llm maps").model_facts;
        assert_eq!(facts.size_bytes, None, "no sizes -> None, never 0");
    }

    #[test]
    fn generative_filter_admits_only_llm_and_vlm() {
        // llm → Text; vlm → Text + Vision.
        let llm = map_model(&ms("m-llm", "llm", false, false)).expect("llm pool");
        assert_eq!(llm.model_facts.modality, vec![Modality::Text]);
        let vlm = map_model(&ms("m-vlm", "vlm", false, false)).expect("vlm pool");
        assert_eq!(
            vlm.model_facts.modality,
            vec![Modality::Text, Modality::Vision]
        );
        // Everything else — including the 0.4.2 `markitdown` type and a None
        // type — is filtered out.
        for t in ["embedding", "audio_tts", "reranker", "markitdown"] {
            assert!(
                map_model(&ms("m", t, true, true)).is_none(),
                "{t} must not yield a pool"
            );
        }
        let mut no_type = ms("m", "llm", false, false);
        no_type.model_type = None;
        assert!(map_model(&no_type).is_none());
    }

    #[test]
    fn map_model_sets_the_conservative_defaults_and_optionals() {
        let p = map_model(&ms("Qwen3-Coder-Next-8bit", "llm", true, true)).expect("pool");
        assert_eq!(p.model_variant_id, "Qwen3-Coder-Next-8bit");
        assert_eq!(p.residency, Residency::Resident);
        assert_eq!(p.model_facts.family.as_deref(), Some("test_family"));
        assert_eq!(p.model_facts.quantization.as_deref(), Some("8bit"));
        assert_eq!(p.model_facts.context_window, Some(4096));
        // Never invented.
        assert_eq!(p.serving_variant, None);
        assert_eq!(p.model_facts.total_params, None);
        assert_eq!(p.model_facts.active_params, None);
        assert!(!p.model_facts.mtp_capable);
        assert_eq!(p.acceleration.draft_model, None);
        assert!(!p.acceleration.mtp_active);
        assert_eq!(p.effective_throughput, None);

        // A null / zero context window collapses to None (the codec rejects
        // Some(0)); a missing family collapses to None.
        let mut sparse = ms("m", "llm", false, false);
        sparse.max_context_window = None;
        assert_eq!(map_model(&sparse).unwrap().model_facts.context_window, None);
        sparse.max_context_window = Some(0);
        assert_eq!(map_model(&sparse).unwrap().model_facts.context_window, None);
        sparse.config_model_type = None;
        assert_eq!(map_model(&sparse).unwrap().model_facts.family, None);
    }

    #[test]
    fn warm_fixture_maps_real_0_4_2_data() {
        // The committed real capture (operator had one model pinned + one loaded
        // unpinned), so this body spans all three generative residency states:
        // Resident (the pinned model), Evictable (the loaded-unpinned model), and
        // PagedOut (the rest).
        let body = include_str!("../tests/fixtures/omlx-0.4.2/models-status.warm.json");
        let status: ModelsStatus = serde_json::from_str(body).expect("parse warm fixture");
        assert_eq!(status.final_ceiling, Some(115_448_725_504));

        let pools: Vec<_> = status.models.iter().filter_map(map_model).collect();
        // 8 llm + 3 vlm; embedding + audio_tts + markitdown are filtered out.
        assert_eq!(
            pools.len(),
            11,
            "only the 11 generative models become pools"
        );

        // The operator's pinned model is the single Resident pool.
        let resident: Vec<_> = pools
            .iter()
            .filter(|p| p.residency == Residency::Resident)
            .collect();
        assert_eq!(resident.len(), 1);
        let pinned = resident[0];
        assert_eq!(pinned.model_variant_id, "Qwen3.6-35B-A3B-OptiQ-4bit");
        assert_eq!(pinned.model_facts.family.as_deref(), Some("qwen3_5_moe"));
        assert_eq!(pinned.model_facts.quantization.as_deref(), Some("4bit"));
        assert_eq!(pinned.model_facts.context_window, Some(262_144));
        assert_eq!(pinned.model_facts.modality, vec![Modality::Text]);

        // The loaded-unpinned generative model is the single Evictable pool —
        // and mxfp4 is recognized ahead of the trailing -Q8 in its id. (The
        // other loaded-unpinned model, MarkItDown, is non-generative → no pool.)
        let evictable: Vec<_> = pools
            .iter()
            .filter(|p| p.residency == Residency::Evictable)
            .collect();
        assert_eq!(evictable.len(), 1);
        let oss = evictable[0];
        assert_eq!(oss.model_variant_id, "gpt-oss-120b-MXFP4-Q8");
        assert_eq!(oss.model_facts.quantization.as_deref(), Some("mxfp4"));
        assert_eq!(oss.model_facts.family.as_deref(), Some("gpt_oss"));

        // A cold llm → PagedOut, with quant + family parsed.
        let coder = pools
            .iter()
            .find(|p| p.model_variant_id == "Qwen3-Coder-Next-8bit")
            .expect("coder pool");
        assert_eq!(coder.residency, Residency::PagedOut);
        assert_eq!(coder.model_facts.quantization.as_deref(), Some("8bit"));
        assert_eq!(coder.model_facts.family.as_deref(), Some("qwen3_next"));

        // A vlm carries Text + Vision.
        let vlm = pools
            .iter()
            .find(|p| p.model_variant_id == "Qwen3.5-9B-MLX-4bit")
            .expect("vlm pool");
        assert_eq!(
            vlm.model_facts.modality,
            vec![Modality::Text, Modality::Vision]
        );

        // Params + throughput are never invented; every produced pool satisfies
        // the phase-1 codec invariants (e.g. no Some("") quant, no Some(0) ctx).
        for p in &pools {
            assert_eq!(p.model_facts.total_params, None);
            assert_eq!(p.effective_throughput, None);
            p.model_facts.validate().expect("model_facts round-trips");
            p.acceleration.validate().expect("acceleration round-trips");
        }
    }
}
