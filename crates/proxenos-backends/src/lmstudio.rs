// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! The LM Studio backend adapter (v1.0/phase-9).
//!
//! LM Studio is a cross-platform local inference engine that serves BOTH the
//! OpenAI (`/v1/chat/completions`) and the native Anthropic (`/v1/messages`) wire
//! flavors — so, like oMLX, it is a dual-flavor `SovereigntyClass::Local`
//! backend Claude Code reaches with no translation. Unlike oMLX it runs on Linux.
//!
//! This adapter probes LM Studio's **native REST API** at
//! `GET {origin}/api/v1/models` (richer than the OpenAI `/v1/models` list: it
//! carries residency, native quantization, context, capabilities). The discovery
//! path lives at the server *root* (`/api/v1/...`) while inference rides `/v1/...`
//! on the same origin, so the adapter derives the origin via `crate::origin`
//! rather than joining onto the stored `/v1` base — `inference_url` is unchanged.
//!
//! Unlike oMLX there is no separate `/health` liveness endpoint, so the single
//! `/api/v1/models` GET serves as both liveness and discovery: a connection
//! failure is a clean `reachable: false`; a backend that *answered* with a
//! non-success status, an unparseable body or an empty model list is an `Err`
//! (the destructive-empty rule — reconcile would otherwise remove every pool
//! over such an answer). LM Studio exposes no benchmark surface, so
//! `trigger_bench` inherits the default [`AdapterError::Unsupported`] (a generic
//! calibrator is a follow-up).
//!
//! The response structs are **allow-unknown** (no `deny_unknown_fields`): LM
//! Studio adds fields over time. The 2026-06-20 capture
//! (`tests/integration/fixtures/lmstudio-2026-06-20/`) grounded the field shapes — see that
//! dir's README for the `/api/v0`→`/api/v1` shape change vs the design notes.

use crate::{AdapterError, BackendAdapter, DiscoveredPool, ProbeResult};
use async_trait::async_trait;
use proxenos_credentials::Secret;
use proxenos_pools::{Acceleration, BackendKind, CostVector, Modality, ModelFacts, Residency};
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// The per-probe HTTP timeout — mirrors the oMLX adapter: generous enough for a
/// cold model-list snapshot, short enough that a hung backend never stalls the
/// reconcile interval.
const PROBE_TIMEOUT: Duration = Duration::from_secs(10);

/// The native model list: liveness and discovery in one call.
const MODELS_ENDPOINT: &str = "/api/v1/models";

/// Whole-request budget for the on-demand `POST /api/v1/models/load`. A cold
/// large model loads in tens of seconds — far longer than the 10s probe budget —
/// so the load POST gets its own generous timeout; reusing the probe client
/// timed the load out and forwarded to a still-unloaded target (v1.0/0.10.7).
const LOAD_TIMEOUT: Duration = Duration::from_secs(120);

/// How long a confirmed-loaded model is trusted before `ensure_loaded` re-checks
/// it live. Long enough to coalesce a request burst (dispatch widened the load
/// gate to `Evictable`, so without a memo every request would GET the model
/// list), short enough that a genuine eviction is re-detected promptly — and well
/// under the reconcile interval that refreshes the advisory snapshot (v1.0/0.10.7).
const LOAD_MEMO_TTL: Duration = Duration::from_secs(10);

/// The load-slot map key: `(server origin, model_variant_id)`. The origin is
/// part of it because one adapter instance is shared by every LM Studio backend
/// (see [`LmStudioAdapter::load_slots`]).
type LoadSlotKey = (String, String);

/// One model's load slot on one server: the async mutex that serializes
/// `ensure_loaded`, guarding the last confirmed-loaded instant.
type LoadSlot = Arc<tokio::sync::Mutex<Option<Instant>>>;

/// Adapter for an LM Studio backend.
pub struct LmStudioAdapter {
    /// Probe + model-list client (short [`PROBE_TIMEOUT`]).
    http: reqwest::Client,
    /// `/api/v1/models/load` client (long [`LOAD_TIMEOUT`]) — a cold load can take
    /// far longer than a probe (v1.0/0.10.7).
    load_http: reqwest::Client,
    /// Per-(origin, model) load coordination (v1.0/0.10.7). Each slot's `tokio`
    /// mutex serializes `ensure_loaded` for that model ON THAT SERVER, so a
    /// burst of concurrent first-requests coalesces onto ONE load (LM Studio's
    /// `/load` is NOT idempotent — a blind second POST spawns a duplicate
    /// `…:2` instance); the guarded `Option<Instant>` memoizes the last
    /// confirmed-loaded time so repeated dispatches skip the live re-check
    /// within [`LOAD_MEMO_TTL`].
    ///
    /// The ORIGIN is part of the key (repo-correctness hardening, R32). ONE
    /// `LmStudioAdapter` is constructed at daemon startup and shared by every
    /// LM Studio backend — the reconcile task, `calibrate_pool` and the
    /// endpoint's `ensure_loaded` all hold the same `Arc`. Keyed by model
    /// alone, a confirmed load on server A suppressed BOTH the live re-check
    /// and the load POST for the same model key on server B for
    /// [`LOAD_MEMO_TTL`], and the client then got B's model-not-loaded error
    /// with no failover (a response had begun). Worse, the per-model mutex was
    /// cross-server too: a slow cold load on A blocked B's `ensure_loaded` for
    /// up to [`LOAD_TIMEOUT`].
    load_slots: Mutex<HashMap<LoadSlotKey, LoadSlot>>,
}

impl LmStudioAdapter {
    /// Construct an adapter with a timeout-bounded, redirect-refusing HTTP
    /// client (`crate::probe_client`). Fails only if the
    /// HTTP/TLS backend cannot be initialized (a catastrophic environment fault,
    /// surfaced at daemon startup rather than panicking).
    pub fn new() -> Result<Self, AdapterError> {
        let http = crate::probe_client(PROBE_TIMEOUT)?;
        let load_http = crate::probe_client(LOAD_TIMEOUT)?;
        Ok(Self {
            http,
            load_http,
            load_slots: Mutex::new(HashMap::new()),
        })
    }

    /// `GET {origin}/api/v1/models` — liveness AND discovery in one call.
    ///
    /// - A connection/transport failure (the backend is down) → `Ok(None)`: a
    ///   clean reachable-false, so the reconcile marks it Unreachable and leaves
    ///   its pools untouched (down-backend no-churn).
    /// - It answered, but with a non-success status or an unparseable body → an
    ///   `Err`: a fault, never an empty pool set. A reachable probe returning no
    ///   pools would make the reconcile remove EVERY pool on the backend over a
    ///   transient blip; the `Err` routes through `record_backend_probe(_, false,
    ///   …)`, which preserves them (the phase-2 destructive-empty rule).
    ///
    /// An empty list is returned as it is: refusing it is the probe's rule, and
    /// `ensure_loaded` reads the list only to find one model.
    async fn fetch_models(&self, origin: &str) -> Result<Option<ModelsResponse>, AdapterError> {
        let url = format!("{origin}{MODELS_ENDPOINT}");
        let resp = match self.http.get(&url).send().await {
            Ok(resp) => resp,
            // Connection refused / DNS / timeout: the backend is simply down.
            Err(_) => return Ok(None),
        };
        let malformed = |detail: String| AdapterError::MalformedResponse {
            endpoint: MODELS_ENDPOINT.to_string(),
            detail,
        };
        let resp = resp
            .error_for_status()
            .map_err(|e| malformed(format!("non-success status: {e}")))?;
        let body = resp
            .json::<ModelsResponse>()
            .await
            .map_err(|e| malformed(format!("invalid JSON: {e}")))?;
        Ok(Some(body))
    }
}

#[async_trait]
impl BackendAdapter for LmStudioAdapter {
    fn kind(&self) -> BackendKind {
        BackendKind::LmStudio
    }

    async fn probe(
        &self,
        endpoint_url: &str,
        // LM Studio is keyless by default (v1); when the operator enables
        // "Require Authentication" the backend credential flows through the
        // endpoint's bind-time resolver, not the probe. The slot is unused here.
        _credential: Option<&Secret>,
    ) -> Result<ProbeResult, AdapterError> {
        let origin = crate::origin(endpoint_url)?;
        match self.fetch_models(&origin).await? {
            None => Ok(ProbeResult {
                reachable: false,
                backend_version: None,
                observed_memory_ceiling_bytes: None,
                pools: Vec::new(),
            }),
            // The destructive-empty rule, on the RAW list: `models` is
            // `#[serde(default)]`, so any 200 JSON body (`{}`, an error
            // envelope) parses to no models, and a reachable probe with no
            // pools makes the reconcile remove every pool. A list that names
            // only non-generative models is a complete answer and passes.
            Some(body) if body.models.is_empty() => Err(AdapterError::MalformedResponse {
                endpoint: MODELS_ENDPOINT.to_string(),
                detail: "reachable but listed no models; refusing to report an empty pool set"
                    .to_string(),
            }),
            Some(body) => Ok(ProbeResult {
                reachable: true,
                // LM Studio's model list carries no server-version field; version
                // is descriptive, so `None` (the registry keeps last-known).
                backend_version: None,
                // LM Studio reports no admission ceiling (unlike oMLX's
                // final_ceiling).
                observed_memory_ceiling_bytes: None,
                pools: body.models.iter().filter_map(map_model).collect(),
            }),
        }
    }
    // No `trigger_bench` override: LM Studio exposes no benchmark surface, so it
    // inherits the default `AdapterError::Unsupported` (a generic synthetic
    // calibrator over `/v1/chat/completions` tok/s is a recorded follow-up).

    /// Load `model_variant_id` on demand via LM Studio's native load API
    /// (v1.0/0.10.5 Item 3). The inference path calls this for a `PagedOut`
    /// target before forwarding, so a paged-out model serves instead of erroring.
    /// The probe path NEVER calls it (the never-fault-in rule holds).
    async fn ensure_loaded(
        &self,
        endpoint_url: &str,
        _credential: Option<&Secret>,
        model_variant_id: &str,
    ) -> Result<(), AdapterError> {
        let origin = crate::origin(endpoint_url)?;

        // Per-(origin, model) coordination (v1.0/0.10.7): take (or create) this
        // server's slot for this model and hold its async lock across the whole
        // check-then-load, so concurrent callers for the SAME model on the SAME
        // server coalesce onto one load — LM Studio's `/load` is NOT idempotent
        // (a second POST against an already-loading/loaded model spawns a
        // duplicate `…:2` instance, wasting memory). Different models — and the
        // same model on a different server — get different slots and never
        // block each other. The brief std lock only touches the map and is
        // dropped before the await.
        let slot = {
            let mut slots = self.load_slots.lock().unwrap_or_else(|e| e.into_inner());
            slots
                .entry((origin.clone(), model_variant_id.to_string()))
                .or_insert_with(|| Arc::new(tokio::sync::Mutex::new(None)))
                .clone()
        };
        let mut memo = slot.lock().await;

        // Memo fast-path: skip the live re-check if this model was confirmed
        // loaded within LOAD_MEMO_TTL. Dispatch widened the load gate to
        // `Evictable` (a loaded LM Studio model reports Evictable, never Resident),
        // so without this memo every request would GET the model list; with it,
        // only the first request per window pays the round-trip.
        if let Some(loaded_at) = *memo
            && loaded_at.elapsed() < LOAD_MEMO_TTL
        {
            return Ok(());
        }

        // Check-then-load, keyed on the same `loaded_instances` signal the probe
        // reads. A down backend (`None`) is left to the inference path's own
        // before-first-byte failover — `ensure_loaded` only acts when it can see
        // the model is reachable-but-unloaded.
        match self.fetch_models(&origin).await? {
            None => return Ok(()),
            Some(body) => {
                if body
                    .models
                    .iter()
                    .any(|m| m.key == model_variant_id && !m.loaded_instances.is_empty())
                {
                    *memo = Some(Instant::now());
                    return Ok(());
                }
            }
        }
        const ENDPOINT: &str = "/api/v1/models/load";
        let url = format!("{origin}{ENDPOINT}");
        // The long-timeout client: a cold load blocks the POST for tens of seconds.
        let resp = self
            .load_http
            .post(&url)
            .json(&LoadRequest {
                model: model_variant_id,
            })
            .send()
            .await
            .map_err(|e| AdapterError::MalformedResponse {
                endpoint: ENDPOINT.to_string(),
                detail: format!("load request failed: {e}"),
            })?;
        resp.error_for_status()
            .map_err(|e| AdapterError::MalformedResponse {
                endpoint: ENDPOINT.to_string(),
                detail: format!("load returned non-success: {e}"),
            })?;
        *memo = Some(Instant::now());
        Ok(())
    }
}

/// The `POST /api/v1/models/load` request body — `{"model": "<key>"}` (the
/// only required field; learned live against the native API 2026-06-21).
#[derive(serde::Serialize)]
struct LoadRequest<'a> {
    model: &'a str,
}

// =============================================================================
// Response models (allow-unknown — only the structural fields are named).
// Grounded against the live /api/v1/models capture (2026-06-20).
// =============================================================================

#[derive(serde::Deserialize)]
struct ModelsResponse {
    #[serde(default)]
    models: Vec<LmStudioModel>,
}

#[derive(serde::Deserialize)]
struct LmStudioModel {
    /// `llm` / `embedding` (the live API has no `vlm` — vision is a capability).
    /// The generative filter keys on this.
    #[serde(rename = "type")]
    model_type: Option<String>,
    /// The model identity, e.g. `qwen/qwen3.6-35b-a3b`. The **bare key** is the
    /// `model_variant_id` and is exactly what the inference request's `model`
    /// field is rewritten to (verified live against `/v1/messages`).
    key: String,
    /// The currently-selected variant, e.g. `…@4bit`. Absent on embeddings.
    #[serde(default)]
    selected_variant: Option<String>,
    /// Native quantization — an OBJECT whose `.name` is the precision token
    /// (`4bit`, `Q4_K_M`, …). Taken directly, NOT parsed from the id (the oMLX
    /// difference). Absent on some entries.
    #[serde(default)]
    quantization: Option<Quantization>,
    /// The model's maximum context window. `Some(0)`/absent → `None`.
    #[serde(default)]
    max_context_length: Option<u32>,
    /// On-disk weight size in bytes.
    #[serde(default)]
    size_bytes: Option<u64>,
    /// One entry per loaded instance. **Non-empty ⇒ the model is loaded**
    /// (the residency signal — there is no flat `state` field). Absent → empty.
    #[serde(default)]
    loaded_instances: Vec<LoadedInstance>,
    /// Capability flags; absent on embeddings.
    #[serde(default)]
    capabilities: Option<Capabilities>,
}

#[derive(serde::Deserialize)]
struct Quantization {
    #[serde(default)]
    name: Option<String>,
}

/// A loaded instance. Presence-only in v1: a non-empty `loaded_instances` means
/// the model is in memory. The per-instance `config.context_length` (which can be
/// *smaller* than `max_context_length` — the loaded-context refinement) is a
/// future tightening, deliberately unread here.
#[derive(serde::Deserialize)]
struct LoadedInstance {}

#[derive(serde::Deserialize)]
struct Capabilities {
    #[serde(default)]
    vision: bool,
}

// =============================================================================
// Pure mappers (LM Studio fields → phase-1 pool types)
// =============================================================================

/// LM Studio residency, derived from `loaded_instances` presence. The REST API
/// exposes loaded-vs-not but NO pin/lock guarantee — a loaded model can be
/// JIT-evicted under memory pressure or idle-TTL — so `Resident` is RESERVED
/// (never reported) and a loaded model is the weaker `Evictable` (Amendment 07:
/// never claim a stronger fact than the source supports). A not-loaded model is a
/// `PagedOut` load-cost target; dispatch JIT-loads it (latency) or, if JIT is
/// off, fails clean before first byte and the chain fails over.
fn derive_residency(loaded: bool) -> Residency {
    if loaded {
        Residency::Evictable
    } else {
        Residency::PagedOut
    }
}

/// Map one LM Studio model entry onto a [`DiscoveredPool`], or `None` if it is not
/// generative. The filter is an **allow-list** (`{llm, vlm}`), so `embedding` —
/// and any future non-generative `type` — is skipped without a code change (the
/// phase-2 rule). The live API uses `llm` even for vision-capable models, so
/// `vlm` is forward-compat only; vision is read from `capabilities.vision`, NOT
/// the type.
fn map_model(m: &LmStudioModel) -> Option<DiscoveredPool> {
    match m.model_type.as_deref() {
        Some("llm") | Some("vlm") => {}
        _ => return None,
    }
    let mut modality = vec![Modality::Text];
    if m.capabilities.as_ref().map(|c| c.vision).unwrap_or(false) {
        modality.push(Modality::Vision);
    }
    Some(DiscoveredPool {
        model_variant_id: m.key.clone(),
        // The selected variant (`…@4bit`); blank/absent → None.
        serving_variant: m
            .selected_variant
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string),
        model_facts: ModelFacts {
            // LM Studio's `params_string` ("35B") is display text — never parsed
            // into a count (that would be a guess).
            total_params: None,
            active_params: None,
            // `Some(0)`/`null` → None (the phase-1 codec rejects Some(0)).
            context_window: m.max_context_length.filter(|&w| w > 0),
            modality,
            // The native object's `.name`; blank/absent → None. Not id-parsed.
            quantization: m
                .quantization
                .as_ref()
                .and_then(|q| q.name.as_deref())
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_string),
            mtp_capable: false,
            // LM Studio exposes the architecture, but no normalized family token
            // matching oMLX's `config_model_type`; left None rather than guessed.
            family: None,
            // 0/null → None (the codec rejects Some(0)). Feeds the memory view.
            size_bytes: m.size_bytes.filter(|&b| b > 0),
        },
        // LM Studio exposes no per-model speculative/draft state — conservative
        // default.
        acceleration: Acceleration {
            mtp_active: false,
            draft_model: None,
        },
        residency: derive_residency(!m.loaded_instances.is_empty()),
        // The probe NEVER benchmarks; throughput stays None (no LM Studio bench).
        effective_throughput: None,
        // LM Studio is a local backend — inference is free; cost vector is zeros.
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
    fn kind_is_lm_studio() {
        let adapter = LmStudioAdapter::new().expect("client init");
        assert_eq!(adapter.kind(), BackendKind::LmStudio);
    }

    #[test]
    fn usable_as_boxed_trait_object() {
        // reconcile dispatches over `&[Box<dyn BackendAdapter>]`.
        let adapter: Box<dyn BackendAdapter> =
            Box::new(LmStudioAdapter::new().expect("client init"));
        assert_eq!(adapter.kind(), BackendKind::LmStudio);
    }

    #[tokio::test]
    async fn trigger_bench_is_unsupported() {
        // LM Studio inherits the default — no benchmark surface.
        let adapter = LmStudioAdapter::new().expect("client init");
        let err = adapter
            .trigger_bench("http://127.0.0.1:1234/v1", None, "any/model")
            .await
            .expect_err("LM Studio does not support bench");
        assert!(matches!(
            err,
            AdapterError::Unsupported {
                kind: BackendKind::LmStudio
            }
        ));
    }

    #[test]
    fn residency_covers_every_branch() {
        // Non-empty loaded_instances → Evictable; empty → PagedOut.
        assert_eq!(derive_residency(true), Residency::Evictable);
        assert_eq!(derive_residency(false), Residency::PagedOut);
        // Resident is reserved — never produced by the mapper (the warm fixture
        // test below asserts this across a real capture).
    }

    /// Build a minimal model entry for the mapper tests.
    fn model(key: &str, model_type: &str, loaded: bool) -> LmStudioModel {
        LmStudioModel {
            model_type: Some(model_type.to_string()),
            key: key.to_string(),
            selected_variant: Some(format!("{key}@4bit")),
            quantization: Some(Quantization {
                name: Some("4bit".to_string()),
            }),
            max_context_length: Some(262_144),
            size_bytes: Some(20_000_000_000),
            loaded_instances: if loaded {
                vec![LoadedInstance {}]
            } else {
                Vec::new()
            },
            capabilities: Some(Capabilities { vision: false }),
        }
    }

    #[test]
    fn generative_filter_admits_only_llm_and_vlm() {
        assert!(map_model(&model("m", "llm", false)).is_some());
        assert!(map_model(&model("m", "vlm", false)).is_some());
        // embeddings and any future non-generative type are skipped.
        for t in ["embedding", "reranker", "audio", "something-new"] {
            assert!(
                map_model(&model("m", t, true)).is_none(),
                "{t} must not yield a pool"
            );
        }
        let mut no_type = model("m", "llm", false);
        no_type.model_type = None;
        assert!(map_model(&no_type).is_none());
    }

    #[test]
    fn quantization_taken_from_the_object_name() {
        let p = map_model(&model("m", "llm", false)).expect("pool");
        assert_eq!(p.model_facts.quantization.as_deref(), Some("4bit"));
        // Absent quantization → None.
        let mut no_quant = model("m", "llm", false);
        no_quant.quantization = None;
        assert_eq!(map_model(&no_quant).unwrap().model_facts.quantization, None);
        // Blank name → None.
        let mut blank = model("m", "llm", false);
        blank.quantization = Some(Quantization {
            name: Some("  ".to_string()),
        });
        assert_eq!(map_model(&blank).unwrap().model_facts.quantization, None);
    }

    #[test]
    fn vision_from_capabilities_flag_not_type() {
        // A vision-capable llm carries Text + Vision (the live API shape).
        let mut visual = model("m", "llm", false);
        visual.capabilities = Some(Capabilities { vision: true });
        assert_eq!(
            map_model(&visual).unwrap().model_facts.modality,
            vec![Modality::Text, Modality::Vision]
        );
        // No capabilities object → Text only.
        let mut plain = model("m", "llm", false);
        plain.capabilities = None;
        assert_eq!(
            map_model(&plain).unwrap().model_facts.modality,
            vec![Modality::Text]
        );
    }

    #[test]
    fn model_variant_id_is_the_bare_key_and_serving_variant_is_selected() {
        let p = map_model(&model("qwen/qwen3.6-35b-a3b", "llm", true)).expect("pool");
        assert_eq!(p.model_variant_id, "qwen/qwen3.6-35b-a3b");
        assert_eq!(
            p.serving_variant.as_deref(),
            Some("qwen/qwen3.6-35b-a3b@4bit")
        );
        assert_eq!(p.residency, Residency::Evictable);
        // A blank/absent selected_variant collapses to None.
        let mut no_variant = model("m", "llm", false);
        no_variant.selected_variant = None;
        assert_eq!(map_model(&no_variant).unwrap().serving_variant, None);
    }

    #[test]
    fn context_and_size_filter_zero() {
        let mut m = model("m", "llm", false);
        m.max_context_length = Some(0);
        assert_eq!(map_model(&m).unwrap().model_facts.context_window, None);
        m.max_context_length = None;
        assert_eq!(map_model(&m).unwrap().model_facts.context_window, None);
        m.size_bytes = Some(0);
        assert_eq!(map_model(&m).unwrap().model_facts.size_bytes, None);
    }

    #[test]
    fn warm_fixture_maps_real_data() {
        // The committed live capture: one loaded llm + two not-loaded llms + one
        // embedding. So the generative set is 3 (all llm), spanning Evictable
        // (loaded) and PagedOut (not-loaded), with the embedding skipped.
        let body =
            include_str!("../tests/integration/fixtures/lmstudio-2026-06-20/models.warm.json");
        let resp: ModelsResponse = serde_json::from_str(body).expect("parse warm fixture");
        let pools: Vec<_> = resp.models.iter().filter_map(map_model).collect();
        assert_eq!(pools.len(), 3, "3 generative llm pools; embedding skipped");

        // The loaded model is the single Evictable pool, with object-quant +
        // native context + vision-from-capabilities + bare-key id.
        let evictable: Vec<_> = pools
            .iter()
            .filter(|p| p.residency == Residency::Evictable)
            .collect();
        assert_eq!(evictable.len(), 1);
        let qwen = evictable[0];
        assert_eq!(qwen.model_variant_id, "qwen/qwen3.6-35b-a3b");
        assert_eq!(
            qwen.serving_variant.as_deref(),
            Some("qwen/qwen3.6-35b-a3b@4bit")
        );
        assert_eq!(qwen.model_facts.quantization.as_deref(), Some("4bit"));
        assert_eq!(qwen.model_facts.context_window, Some(262_144));
        assert_eq!(qwen.model_facts.size_bytes, Some(20_429_364_306));
        assert_eq!(
            qwen.model_facts.modality,
            vec![Modality::Text, Modality::Vision]
        );

        // The two not-loaded llms are PagedOut.
        assert_eq!(
            pools
                .iter()
                .filter(|p| p.residency == Residency::PagedOut)
                .count(),
            2
        );

        // Resident is never produced (no pin signal); params/throughput never
        // invented; every produced pool satisfies the phase-1 codec invariants.
        for p in &pools {
            assert_ne!(p.residency, Residency::Resident);
            assert_eq!(p.model_facts.total_params, None);
            assert_eq!(p.effective_throughput, None);
            assert_eq!(p.cost_vector.input_usd_per_mtok, 0.0);
            p.model_facts.validate().expect("model_facts round-trips");
            p.acceleration.validate().expect("acceleration round-trips");
        }
    }
}
