// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! The vLLM backend adapter (the byzantion-arc vLLM patch item).
//!
//! vLLM is a CUDA-class GPU serving engine — the third *local* engine (after
//! oMLX and LM Studio) and the first server-class one. Since v0.11.1 the
//! default `vllm serve` server ships a native Anthropic `/v1/messages`
//! endpoint beside the OpenAI surface, so, like oMLX and LM Studio, it is a
//! dual-flavor `SovereigntyClass::Local` backend Claude Code reaches with no
//! translation.
//!
//! This adapter probes the oMLX three-call shape via `crate::origin`:
//! `GET /health` (liveness — 200 with a zero-byte body when live, 503 on a
//! dead engine), `GET /version` (best-effort `{"version": …}`), and the
//! OpenAI `GET /v1/models` (mandatory once live). Two vLLM specifics:
//!
//! - **The probe attaches `Authorization: Bearer` when a credential is
//!   configured** — vLLM's `--api-key` guards `/v1`-prefixed routes, so
//!   `/v1/models` 401s keyless while `/health`/`/version` stay open. A 401
//!   maps to [`AdapterError::Unauthorized`], driving the reconcile's
//!   invalidate → re-resolve → retry-once path (the first local adapter to
//!   exercise it).
//! - **Residency is the degenerate honest case** (`PagingPolicy::Pinned`):
//!   one model per process, held for the process lifetime — every listed
//!   model maps `Resident`, never `Evictable`/`PagedOut` (that would claim
//!   dynamics the engine doesn't have — the Amendment-07 rule cutting the
//!   opposite way from LM Studio). A **parseable-but-empty** model list is
//!   structurally impossible under `Pinned` and maps to an `Err` (pools
//!   preserved), alongside the usual destructive-empty rule for unreadable
//!   bodies.
//!
//! `--served-model-name A B` lists every alias as its own entry sharing
//! `root`, so the mapper dedupes by `root` keeping the FIRST alias (vLLM's
//! own response convention); `root` itself is **never stored** — it can leak
//! the serving host's filesystem paths (a LoRA entry's `root` IS the adapter
//! path). LoRA adapter entries (`parent != null`) are genuinely dispatchable
//! targets and become their own pools. The listing carries no type/task
//! field, so the generative assertion is **registration-scoped** for vLLM
//! (recorded in the PRD's normative invariants — not a silent weakening of
//! the phase-2 allow-list).
//!
//! vLLM exposes no benchmark surface (`trigger_bench` inherits the typed
//! [`AdapterError::Unsupported`]) and nothing to load on demand
//! (`ensure_loaded` keeps the default no-op — the weights are always up).
//!
//! The response structs are **allow-unknown** (no `deny_unknown_fields`).
//! The 2026-07-16 capture (`tests/integration/fixtures/vllm-2026-07-16/`)
//! grounded the field shapes against a live vLLM 0.25.1 — see that dir's
//! README for the three boots (plain, aliases+auth, LoRA).

use crate::{AdapterError, BackendAdapter, DiscoveredPool, ProbeResult};
use async_trait::async_trait;
use proxenos_credentials::Secret;
use proxenos_pools::{Acceleration, BackendKind, CostVector, Modality, ModelFacts, Residency};
use std::collections::HashSet;
use std::time::Duration;

/// The per-probe HTTP timeout — mirrors the oMLX adapter: generous enough for
/// a cold model-list snapshot, short enough that a hung backend never stalls
/// the reconcile interval.
const PROBE_TIMEOUT: Duration = Duration::from_secs(10);

/// Adapter for a vLLM backend.
pub struct VllmAdapter {
    http: reqwest::Client,
}

impl VllmAdapter {
    /// Construct an adapter with a timeout-bounded HTTP client. Fails only if
    /// the HTTP/TLS backend cannot be initialized (a catastrophic environment
    /// fault, surfaced at daemon startup rather than panicking).
    pub fn new() -> Result<Self, AdapterError> {
        let http = reqwest::Client::builder()
            .timeout(PROBE_TIMEOUT)
            .build()
            .map_err(|e| AdapterError::ClientInit(e.to_string()))?;
        Ok(Self { http })
    }

    /// `GET {origin}/health` → reachable. A connection failure (the backend is
    /// down) is a clean `false`, not an error — and so is an answered non-2xx
    /// (a dead engine answers 503). Liveness is the status code, never a body
    /// parse: the live body is zero bytes by design.
    async fn check_health(&self, origin: &str) -> bool {
        let url = format!("{origin}/health");
        match self.http.get(&url).send().await {
            Ok(resp) => resp.status().is_success(),
            Err(_) => false,
        }
    }

    /// `GET {origin}/version` → `.version`. Best-effort: a missing or
    /// unparseable document yields `None` (the registry then keeps the
    /// last-known version), never an `Err` — version is descriptive, not a
    /// reachability signal (the oMLX `openapi.json` idiom). The endpoint stays
    /// open under `--api-key`, so no credential is attached.
    async fn fetch_version(&self, origin: &str) -> Option<String> {
        let url = format!("{origin}/version");
        let doc: VersionDoc = self.http.get(&url).send().await.ok()?.json().await.ok()?;
        doc.version
            .map(|v| v.trim().to_string())
            .filter(|v| !v.is_empty())
    }

    /// `GET {origin}/v1/models` → the model list. Once liveness has passed
    /// this is **mandatory**: any failure (transport, non-success status, or
    /// an unparseable body) is an `Err`, never an empty result — a reachable
    /// probe returning no pools would make the reconcile remove EVERY pool on
    /// the backend over a transient blip (the phase-2 destructive-empty rule;
    /// the `Err` routes through `record_backend_probe(_, false, …)`, which
    /// preserves them).
    ///
    /// vLLM's `--api-key` guards this route (401 keyless), so the configured
    /// credential is attached as `Authorization: Bearer`; a 401 maps to
    /// [`AdapterError::Unauthorized`] for the reconcile's single
    /// invalidate + re-resolve + retry.
    async fn fetch_models(
        &self,
        origin: &str,
        credential: Option<&Secret>,
    ) -> Result<ModelsResponse, AdapterError> {
        const ENDPOINT: &str = "/v1/models";
        let url = format!("{origin}{ENDPOINT}");
        let malformed = |detail: String| AdapterError::MalformedResponse {
            endpoint: ENDPOINT.to_string(),
            detail,
        };
        let mut req = self.http.get(&url);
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
            .map_err(|e| malformed(format!("request failed: {e}")))?;
        if resp.status() == reqwest::StatusCode::UNAUTHORIZED {
            return Err(AdapterError::Unauthorized {
                endpoint: ENDPOINT.to_string(),
            });
        }
        let resp = resp
            .error_for_status()
            .map_err(|e| malformed(format!("non-success status: {e}")))?;
        resp.json::<ModelsResponse>()
            .await
            .map_err(|e| malformed(format!("invalid JSON: {e}")))
    }
}

#[async_trait]
impl BackendAdapter for VllmAdapter {
    fn kind(&self) -> BackendKind {
        BackendKind::Vllm
    }

    async fn probe(
        &self,
        endpoint_url: &str,
        credential: Option<&Secret>,
    ) -> Result<ProbeResult, AdapterError> {
        let origin = crate::origin(endpoint_url)?;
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
        // Version is best-effort: a garbled /version never fails the probe.
        let backend_version = self.fetch_version(&origin).await;
        let body = self.fetch_models(&origin, credential).await?;
        Ok(ProbeResult {
            reachable: true,
            backend_version,
            // vLLM reports no admission ceiling over HTTP; its own scheduler
            // is the authority (routing performs no memory admission).
            observed_memory_ceiling_bytes: None,
            pools: map_models(&body)?,
        })
    }
    // No `trigger_bench` override: vLLM exposes no benchmark surface, so it
    // inherits the default typed `AdapterError::Unsupported` (the generic
    // synthetic calibrator is `future/0027`; vLLM's per-request `metrics`
    // field strengthens its case — nothing new to file).
    //
    // No `ensure_loaded` override: under `Pinned` there is nothing to load —
    // the process holds its weights for its lifetime, so the default no-op
    // ("already ready") is the honest answer.
}

// =============================================================================
// Response models (allow-unknown — only the structural fields are named).
// Grounded against the live 2026-07-16 capture (vLLM 0.25.1).
// =============================================================================

/// `GET /version` → `{"version":"0.25.1"}`.
#[derive(serde::Deserialize)]
struct VersionDoc {
    version: Option<String>,
}

#[derive(serde::Deserialize)]
struct ModelsResponse {
    #[serde(default)]
    data: Vec<VllmModel>,
}

/// One `/v1/models` `ModelCard` (allow-unknown). `created` is generated at
/// query time (not a load timestamp) and `owned_by`/`object`/`permission[]`
/// are OpenAI-legacy stubs — all deliberately unread.
#[derive(serde::Deserialize)]
struct VllmModel {
    /// The dispatchable identity — a served-model alias or a LoRA name;
    /// exactly what both inference flavors accept as `model`.
    id: String,
    /// The underlying artifact: the HF id for a base entry, the adapter's
    /// **host filesystem path** for a LoRA entry. Read ONLY to dedupe
    /// `--served-model-name` aliases — never stored (the
    /// `endpoint_url`-stays-node-local posture).
    #[serde(default)]
    root: Option<String>,
    /// The LoRA discriminator: `null` → a base entry; non-null (the base
    /// model's id) → a LoRA adapter entry, kept as its own pool.
    #[serde(default)]
    parent: Option<String>,
    /// The engine's effective context ceiling (a vLLM extension field).
    /// Present-but-`null` on LoRA entries → `None`, honest.
    #[serde(default)]
    max_model_len: Option<u32>,
}

// =============================================================================
// Pure mappers (vLLM fields → phase-1 pool types)
// =============================================================================

/// Normalize a `/v1/models` response: the empty-list anomaly check, the
/// alias dedupe by `root`, then the per-entry mapping.
///
/// **Empty-but-parseable → `Err`.** Under `Pinned` (one model per process,
/// always present) an empty `data[]` is structurally impossible on a healthy
/// server — treated as a fault (pools preserved via the
/// adapter-`Err`-is-down-no-churn rule), never as "remove every pool."
///
/// **Alias dedupe:** `--served-model-name A B` lists every alias as its own
/// entry sharing `root` — N entries ≠ N loaded models. The FIRST alias is
/// kept (vLLM's own response convention: the `model` echo names the first
/// alias); skipped aliases are logged at debug, never pooled. LoRA entries
/// need no carve-out: an adapter's `root` is its own distinct path
/// (live-verified 2026-07-16).
fn map_models(body: &ModelsResponse) -> Result<Vec<DiscoveredPool>, AdapterError> {
    if body.data.is_empty() {
        return Err(AdapterError::MalformedResponse {
            endpoint: "/v1/models".to_string(),
            detail: "empty model list (structurally impossible under Pinned; treated as a fault)"
                .to_string(),
        });
    }
    let mut seen_roots: HashSet<&str> = HashSet::new();
    let mut pools = Vec::new();
    for m in &body.data {
        if let Some(root) = m.root.as_deref() {
            if !seen_roots.insert(root) {
                tracing::debug!(
                    alias = %m.id,
                    "vLLM probe: skipping served-model alias (same root already pooled)"
                );
                continue;
            }
        }
        if let Some(base) = m.parent.as_deref() {
            tracing::debug!(
                adapter = %m.id,
                base = %base,
                "vLLM probe: LoRA adapter entry pooled as its own dispatchable target"
            );
        }
        pools.push(map_model(m));
    }
    Ok(pools)
}

/// Map one vLLM model entry onto a [`DiscoveredPool`]. Unconditional: the
/// listing carries no type/task field, so the generative assertion is
/// registration-scoped for vLLM (the operator registers a generation-serving
/// instance; a mis-registered embedding server fails dispatch cleanly before
/// first byte → failover). LoRA adapter entries map like base entries —
/// their absent (`null`) `max_model_len` honestly yields no context claim.
fn map_model(m: &VllmModel) -> DiscoveredPool {
    DiscoveredPool {
        model_variant_id: m.id.clone(),
        // vLLM exposes no per-model serving variant.
        serving_variant: None,
        model_facts: ModelFacts {
            // No param counts in the listing; name-parsing would be a guess.
            total_params: None,
            active_params: None,
            // `null` (LoRA entries) / `Some(0)` → None (the phase-1 codec
            // rejects Some(0)).
            context_window: m.max_model_len.filter(|&w| w > 0),
            // No modality/capability facts in the listing — Text only (a
            // recorded limitation: a vision-capable model on vLLM is not
            // routable for Vision requests until upstream exposes the fact).
            modality: vec![Modality::Text],
            // No quantization field on the production surface (dev-mode
            // /server_info only) — the shared HF-style id-token parse.
            quantization: crate::parse_quantization(&m.id),
            mtp_capable: false,
            // No family token exposed; left None rather than guessed.
            family: None,
            // No weight-size fact in the listing.
            size_bytes: None,
        },
        // No per-model speculative/draft state exposed — conservative default.
        acceleration: Acceleration {
            mtp_active: false,
            draft_model: None,
        },
        // The degenerate honest mapping under `Pinned`: the process holds its
        // weights for its lifetime — every listed model is Resident, never
        // Evictable/PagedOut. NotServed/removal is the registry's business.
        residency: Residency::Resident,
        // The probe NEVER benchmarks; no prior bench source exists for vLLM.
        effective_throughput: None,
        // vLLM is a local backend — inference is free; the cost vector is
        // zeros.
        cost_vector: CostVector {
            input_usd_per_mtok: 0.0,
            output_usd_per_mtok: 0.0,
            free_tier_quota_tok: None,
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const PLAIN: &str =
        include_str!("../tests/integration/fixtures/vllm-2026-07-16/models.plain.json");
    const ALIASES: &str =
        include_str!("../tests/integration/fixtures/vllm-2026-07-16/models.aliases.json");
    const LORA: &str =
        include_str!("../tests/integration/fixtures/vllm-2026-07-16/models.lora.json");

    #[test]
    fn kind_is_vllm() {
        let adapter = VllmAdapter::new().expect("client init");
        assert_eq!(adapter.kind(), BackendKind::Vllm);
    }

    #[test]
    fn usable_as_boxed_trait_object() {
        // reconcile dispatches over `&[Box<dyn BackendAdapter>]`.
        let adapter: Box<dyn BackendAdapter> = Box::new(VllmAdapter::new().expect("client init"));
        assert_eq!(adapter.kind(), BackendKind::Vllm);
    }

    #[tokio::test]
    async fn trigger_bench_is_unsupported() {
        // vLLM inherits the default — no benchmark surface (future/0027 is
        // the generic calibrator).
        let adapter = VllmAdapter::new().expect("client init");
        let err = adapter
            .trigger_bench("http://127.0.0.1:8000/v1", None, "any/model")
            .await
            .expect_err("vLLM does not support bench");
        assert!(matches!(
            err,
            AdapterError::Unsupported {
                kind: BackendKind::Vllm
            }
        ));
    }

    #[test]
    fn plain_fixture_maps_the_single_base_model() {
        let body: ModelsResponse = serde_json::from_str(PLAIN).expect("parse plain fixture");
        let pools = map_models(&body).expect("map");
        assert_eq!(pools.len(), 1);
        let p = &pools[0];
        assert_eq!(p.model_variant_id, "Qwen/Qwen3-0.6B");
        assert_eq!(p.model_facts.context_window, Some(40_960));
        // "Qwen/Qwen3-0.6B" carries no recognized precision token.
        assert_eq!(p.model_facts.quantization, None);
        assert_eq!(p.model_facts.modality, vec![Modality::Text]);
        assert_eq!(p.residency, Residency::Resident);
    }

    #[test]
    fn alias_fixture_dedupes_by_root_keeping_the_first() {
        // Two --served-model-name entries share root "Qwen/Qwen3-0.6B" —
        // N alias entries ≠ N loaded models. The first alias is the pool
        // (vLLM's own echo convention); the second is skipped, never pooled.
        let body: ModelsResponse = serde_json::from_str(ALIASES).expect("parse aliases fixture");
        let pools = map_models(&body).expect("map");
        assert_eq!(pools.len(), 1, "two aliases of one model → one pool");
        assert_eq!(pools[0].model_variant_id, "vllm-probe-a");
        // root is read for the dedupe but NEVER stored as a pool fact.
        assert_ne!(pools[0].model_variant_id, "Qwen/Qwen3-0.6B");
    }

    #[test]
    fn lora_fixture_maps_the_adapter_as_its_own_pool() {
        // The live-verified LoRA arm (2026-07-16): parent != null is the
        // discriminator; the adapter entry is a genuinely dispatchable target
        // with no context claim (max_model_len is present-but-null).
        let body: ModelsResponse = serde_json::from_str(LORA).expect("parse lora fixture");
        assert_eq!(body.data.len(), 2);
        let lora_entry = &body.data[1];
        assert_eq!(lora_entry.parent.as_deref(), Some("Qwen/Qwen3-0.6B"));
        assert_eq!(
            lora_entry.root.as_deref(),
            Some("/lora/qwen3-0.6b-test-lora"),
            "a LoRA root is the host filesystem path — why root is never stored"
        );

        let pools = map_models(&body).expect("map");
        assert_eq!(pools.len(), 2, "base + adapter each pool");
        let base = &pools[0];
        let lora = &pools[1];
        assert_eq!(base.model_variant_id, "Qwen/Qwen3-0.6B");
        assert_eq!(base.model_facts.context_window, Some(40_960));
        assert_eq!(lora.model_variant_id, "qwen3-test-lora");
        assert_eq!(
            lora.model_facts.context_window, None,
            "null max_model_len on the LoRA entry → no context claim"
        );
        assert_eq!(lora.residency, Residency::Resident);
    }

    #[test]
    fn empty_but_parseable_list_is_an_err() {
        // Under Pinned an empty data[] is structurally impossible on a healthy
        // server — a fault (pools preserved), never "remove every pool."
        let body: ModelsResponse =
            serde_json::from_str(r#"{"object":"list","data":[]}"#).expect("parse");
        let err = map_models(&body).expect_err("empty list must be a fault");
        assert!(matches!(err, AdapterError::MalformedResponse { .. }));
    }

    #[test]
    fn quantization_parsed_from_hf_style_ids() {
        // The hoisted shared parse over vLLM's HF-style ids.
        let m = |id: &str| VllmModel {
            id: id.to_string(),
            root: Some(id.to_string()),
            parent: None,
            max_model_len: Some(32_768),
        };
        assert_eq!(
            map_model(&m("Qwen/Qwen2.5-7B-Instruct-AWQ"))
                .model_facts
                .quantization
                .as_deref(),
            Some("awq")
        );
        assert_eq!(
            map_model(&m("TheBloke/Llama-2-7B-GPTQ"))
                .model_facts
                .quantization
                .as_deref(),
            Some("gptq")
        );
        assert_eq!(
            map_model(&m("Qwen/Qwen3-0.6B")).model_facts.quantization,
            None
        );
    }

    #[test]
    fn fixture_pools_satisfy_the_honesty_invariants() {
        // Across every committed capture: Resident always (never
        // Evictable/PagedOut — the Pinned degenerate case), nothing invented,
        // every pool round-trips the phase-1 codec invariants.
        for (name, fixture) in [("plain", PLAIN), ("aliases", ALIASES), ("lora", LORA)] {
            let body: ModelsResponse = serde_json::from_str(fixture).expect("parse fixture");
            let pools = map_models(&body).expect("map");
            assert!(!pools.is_empty(), "{name}: fixtures always pool");
            for p in &pools {
                assert_eq!(p.residency, Residency::Resident, "{name}: always Resident");
                assert_eq!(p.serving_variant, None);
                assert_eq!(p.model_facts.total_params, None);
                assert_eq!(p.model_facts.family, None);
                assert_eq!(p.model_facts.size_bytes, None);
                assert_eq!(p.effective_throughput, None);
                assert_eq!(p.cost_vector.input_usd_per_mtok, 0.0);
                p.model_facts.validate().expect("model_facts round-trips");
                p.acceleration.validate().expect("acceleration round-trips");
            }
        }
    }

    #[test]
    fn context_window_filters_zero() {
        let m = VllmModel {
            id: "m".to_string(),
            root: Some("m".to_string()),
            parent: None,
            max_model_len: Some(0),
        };
        assert_eq!(
            map_model(&m).model_facts.context_window,
            None,
            "Some(0) → None (the codec rejects Some(0))"
        );
    }
}
