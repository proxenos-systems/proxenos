// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! The `llama.cpp` server backend adapter.
//!
//! `llama.cpp`'s bundled server is a cross-platform local engine that serves
//! BOTH the OpenAI (`/v1/chat/completions`) and the native Anthropic
//! (`/v1/messages`) wire flavors — so, like LM Studio and oMLX, it is a
//! dual-flavor `SovereigntyClass::Local` backend Claude Code reaches with no
//! translation. That dual-flavor claim is grounded in live probes, not the
//! upstream README: `/v1/messages` returns the genuine Anthropic shape
//! non-streaming, the complete streaming SSE event set, and `tool_use` content
//! blocks with `stop_reason: "tool_use"`.
//!
//! Its practical draw is breadth of acceleration: the Vulkan build runs on GPUs
//! the other local engines do not reach — Intel Arc/Battlemage among them, where
//! it needs only `/dev/dri/renderD128` and ships its own userspace driver stack.
//!
//! # The response shape
//!
//! `GET {origin}/v1/models` is unusual: it returns **two views of the same
//! models in one body**. An Ollama-style `models[]` array (mostly empty strings
//! in practice, but it carries `capabilities`) *and* an OpenAI-style `data[]`
//! array whose `meta` block carries the facts worth having:
//!
//! ```json
//! {"models":[{"model":"/models/qwen.gguf","capabilities":["completion"]}],
//!  "object":"list",
//!  "data":[{"id":"/models/qwen.gguf","owned_by":"llamacpp",
//!           "meta":{"n_ctx":4096,"n_ctx_train":32768,"n_params":630167424,
//!                   "size":485452288,"ftype":"Q4_K - Medium"}}]}
//! ```
//!
//! So `data[]` supplies the facts and `models[]` supplies the generative
//! allow-list, correlated by id. Note this is neither the plain OpenAI shape nor
//! the plain Ollama one, which is exactly why the vLLM adapter (which expects
//! `data[].root`/`parent`) cannot be reused here.
//!
//! # Two deliberate narrowings
//!
//! **Ids are basenames, never paths.** `id` is the server-side model *path*
//! (`/models/qwen0.5b.gguf`). Storing it would repeat the leak the vLLM adapter
//! forbids (its `root` is never stored for exactly this reason — LoRA roots are
//! host paths). The `model_variant_id` is therefore the basename minus `.gguf`.
//! This is safe because the server ignores the request's `model` field when
//! serving a single model — the overwhelmingly common deployment, and the only
//! one v1 claims. A multi-model router deployment, where `model` selects among
//! several, is out of scope; the revisit trigger is someone running one.
//!
//! **Context is the SERVED window, not the trained one.** `meta` offers both
//! `n_ctx` (what this server instance will actually accept, set by `-c`) and
//! `n_ctx_train` (what the model was trained for). Reporting `n_ctx_train` would
//! promise capacity the running server rejects, so `n_ctx` is used — Amendment
//! 07's "never claim a stronger fact than the source supports".
//!
//! Residency is degenerate: one process serves one model, held in memory for the
//! process's lifetime, so every listed model is `Resident` (the vLLM `Pinned`
//! precedent). There is no load/evict surface, so `ensure_loaded` is not
//! implemented and `trigger_bench` inherits the default
//! [`AdapterError::Unsupported`].
//!
//! The response structs are **allow-unknown** (no `deny_unknown_fields`):
//! llama.cpp adds fields across releases.

use crate::{AdapterError, BackendAdapter, DiscoveredPool, ProbeResult};
use async_trait::async_trait;
use proxenos_credentials::Secret;
use proxenos_pools::{Acceleration, BackendKind, CostVector, Modality, ModelFacts, Residency};
use std::collections::HashMap;
use std::time::Duration;

/// The per-probe HTTP timeout — mirrors the oMLX/LM Studio adapters: generous
/// enough for a cold model-list snapshot, short enough that a hung backend never
/// stalls the reconcile interval.
const PROBE_TIMEOUT: Duration = Duration::from_secs(10);

/// Adapter for a `llama.cpp` server backend.
pub struct LlamaCppAdapter {
    http: reqwest::Client,
}

impl LlamaCppAdapter {
    /// Construct an adapter with a timeout-bounded, redirect-refusing HTTP
    /// client (`crate::probe_client`). Fails only if the
    /// HTTP/TLS backend cannot be initialized (a catastrophic environment fault,
    /// surfaced at daemon startup rather than panicking).
    pub fn new() -> Result<Self, AdapterError> {
        let http = crate::probe_client(PROBE_TIMEOUT)?;
        Ok(Self { http })
    }

    /// `GET {origin}/v1/models` — liveness AND discovery in one call (there is no
    /// separate health route worth a second round-trip).
    ///
    /// - A connection/transport failure (the backend is down) → `Ok(None)`: a
    ///   clean reachable-false, so the reconcile marks it Unreachable and leaves
    ///   its pools untouched (down-backend no-churn).
    /// - It answered, but with a non-success status or an unparseable body → an
    ///   `Err`: a fault, never an empty pool set. A reachable probe returning no
    ///   pools would make the reconcile remove EVERY pool on the backend over a
    ///   transient blip (the phase-2 destructive-empty rule).
    ///
    /// `llama.cpp`'s optional `--api-key` guards this route, so a configured
    /// credential is attached as `Authorization: Bearer`; keyless is the default
    /// and the common local posture.
    async fn fetch_models(
        &self,
        origin: &str,
        credential: Option<&Secret>,
    ) -> Result<Option<ModelsResponse>, AdapterError> {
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
                .map_err(|_| malformed("credential is not valid UTF-8".to_string()))?;
            req = req.bearer_auth(key);
        }
        let resp = match req.send().await {
            Ok(resp) => resp,
            // Connection refused / DNS / timeout: the backend is simply down.
            Err(_) => return Ok(None),
        };
        if resp.status() == reqwest::StatusCode::UNAUTHORIZED {
            // Drives the reconcile's invalidate → re-resolve → retry-once path.
            return Err(AdapterError::Unauthorized {
                endpoint: ENDPOINT.to_string(),
            });
        }
        let resp = resp
            .error_for_status()
            .map_err(|e| malformed(format!("non-success status: {e}")))?;
        let body = resp
            .json::<ModelsResponse>()
            .await
            .map_err(|e| malformed(format!("invalid JSON: {e}")))?;
        // A reachable server that lists nothing is a fault, not "zero pools" —
        // the destructive-empty rule. A llama.cpp server always serves at least
        // the model it was started with, so an empty `data[]` means we are
        // talking to something that is not (or is no longer) a llama.cpp server.
        if body.data.is_empty() {
            return Err(malformed(
                "reachable but listed no models; refusing to report an empty pool set".to_string(),
            ));
        }
        Ok(Some(body))
    }
}

#[async_trait]
impl BackendAdapter for LlamaCppAdapter {
    fn kind(&self) -> BackendKind {
        BackendKind::LlamaCpp
    }

    async fn probe(
        &self,
        endpoint_url: &str,
        credential: Option<&Secret>,
    ) -> Result<ProbeResult, AdapterError> {
        let origin = crate::origin(endpoint_url)?;
        match self.fetch_models(&origin, credential).await? {
            None => Ok(ProbeResult {
                reachable: false,
                backend_version: None,
                observed_memory_ceiling_bytes: None,
                pools: Vec::new(),
            }),
            Some(body) => {
                let caps = body.capability_index();
                Ok(ProbeResult {
                    reachable: true,
                    // The model list carries no server-version field; version is
                    // descriptive, so `None` (the registry keeps last-known).
                    backend_version: None,
                    // llama.cpp reports no admission ceiling.
                    observed_memory_ceiling_bytes: None,
                    pools: body
                        .data
                        .iter()
                        .filter_map(|m| map_model(m, &caps))
                        .collect(),
                })
            }
        }
    }
    // No `trigger_bench` override: llama.cpp exposes no benchmark surface, so it
    // inherits the default `AdapterError::Unsupported`.
    //
    // No `ensure_loaded` override either: a server process holds exactly one
    // model resident for its lifetime, so there is nothing to fault in.
}

// =============================================================================
// Wire types (allow-unknown; llama.cpp adds fields across releases)
// =============================================================================

#[derive(serde::Deserialize)]
struct ModelsResponse {
    /// The OpenAI-style view — the one carrying `meta` facts.
    #[serde(default)]
    data: Vec<LlamaCppModel>,
    /// The Ollama-style view — carries `capabilities`, which `data[]` lacks.
    #[serde(default)]
    models: Vec<OllamaStyleEntry>,
}

impl ModelsResponse {
    /// Index `models[].capabilities` by the id `data[]` uses, so the generative
    /// allow-list can be applied to the rich entries.
    fn capability_index(&self) -> HashMap<&str, &[String]> {
        self.models
            .iter()
            .filter_map(|e| {
                e.model
                    .as_deref()
                    .or(e.name.as_deref())
                    .map(|id| (id, e.capabilities.as_slice()))
            })
            .collect()
    }
}

#[derive(serde::Deserialize)]
struct LlamaCppModel {
    /// The server-side model path, e.g. `/models/qwen0.5b.gguf`. Used to
    /// correlate with `models[]` and to derive the basename id — never stored.
    id: String,
    #[serde(default)]
    meta: Option<ModelMeta>,
}

#[derive(serde::Deserialize)]
struct ModelMeta {
    /// Context this server instance will actually accept (set by `-c`).
    #[serde(default)]
    n_ctx: Option<u32>,
    /// Total parameter count.
    #[serde(default)]
    n_params: Option<u64>,
    /// On-disk weight size in bytes.
    #[serde(default)]
    size: Option<u64>,
    /// Quantization label, e.g. `Q4_K - Medium`.
    #[serde(default)]
    ftype: Option<String>,
}

#[derive(serde::Deserialize)]
struct OllamaStyleEntry {
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    model: Option<String>,
    /// e.g. `["completion"]`, `["completion","vision"]`, `["embedding"]`.
    #[serde(default)]
    capabilities: Vec<String>,
}

// =============================================================================
// Pure mappers (llama.cpp fields → phase-1 pool types)
// =============================================================================

/// Derive the stored `model_variant_id` from the server-side path: the file
/// basename with a `.gguf` suffix removed. Never the full path — see the
/// module docs.
///
/// BOTH separators. llama.cpp reports the path the SERVER was started with, and
/// on a Windows seat that is `C:\Users\<name>\models\M.gguf` — splitting on
/// `/` alone left the whole string, so the operator's username became the
/// stored `model_variant_id`. Nothing downstream sanitizes it (`Pool::validate`
/// only rejects empty/whitespace) and `pool_cross_node_proto` copies it
/// verbatim into the projection every routable pool serves to a peer, so it
/// would leave the box.
fn derive_variant_id(id: &str) -> String {
    let base = id.rsplit(['/', '\\']).next().unwrap_or(id);
    base.strip_suffix(".gguf").unwrap_or(base).to_string()
}

/// Map one `data[]` entry onto a [`DiscoveredPool`], or `None` if it is not
/// generative.
///
/// The generative filter is an **allow-list** over the correlated
/// `models[].capabilities`: admit only when `completion` is present, so an
/// `embedding`-only server — and any future non-generative capability — is
/// skipped without a code change (the phase-2 rule). When no capability entry
/// correlates at all the entry is admitted: `data[]` is the authoritative list,
/// `models[]` is a secondary view that older/newer builds may omit, and treating
/// its absence as "not generative" would blank every pool on a shape change.
fn map_model(m: &LlamaCppModel, caps: &HashMap<&str, &[String]>) -> Option<DiscoveredPool> {
    let capabilities = caps.get(m.id.as_str());
    if let Some(caps) = capabilities
        && !caps.iter().any(|c| c == "completion")
    {
        return None;
    }
    let mut modality = vec![Modality::Text];
    if capabilities
        .map(|c| c.iter().any(|c| c == "vision"))
        .unwrap_or(false)
    {
        modality.push(Modality::Vision);
    }
    let meta = m.meta.as_ref();
    Some(DiscoveredPool {
        model_variant_id: derive_variant_id(&m.id),
        // llama.cpp exposes no variant discriminant beyond the file itself.
        serving_variant: None,
        model_facts: ModelFacts {
            // Some(0)/absent → None (the phase-1 codec rejects Some(0)).
            total_params: meta.and_then(|x| x.n_params).filter(|&p| p > 0),
            // Not reported, even for MoE files.
            active_params: None,
            // The SERVED window, not `n_ctx_train` — see the module docs.
            context_window: meta.and_then(|x| x.n_ctx).filter(|&w| w > 0),
            modality,
            // The native `ftype` label (`Q4_K - Medium`), taken verbatim rather
            // than parsed out of the filename (which would be a guess).
            quantization: meta
                .and_then(|x| x.ftype.as_deref())
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_string),
            mtp_capable: false,
            // No normalized family token is exposed (`details.family` is empty
            // in practice); left None rather than guessed from the filename.
            family: None,
            size_bytes: meta.and_then(|x| x.size).filter(|&b| b > 0),
        },
        // No per-model speculative/draft state is exposed — conservative default.
        acceleration: Acceleration {
            mtp_active: false,
            draft_model: None,
        },
        // One process, one model, resident for the process lifetime: there is no
        // paging surface to observe, so this is the honest degenerate value (the
        // vLLM `Pinned` precedent) rather than a guessed `Evictable`.
        residency: Residency::Resident,
        // The probe NEVER benchmarks; throughput stays None.
        effective_throughput: None,
        // A local backend — inference is free; cost vector is zeros.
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

    /// A verbatim capture from a real `llama.cpp` server (Vulkan build, Intel Arc
    /// Pro B50), 2026-07-26. Every mapper expectation below is grounded in this
    /// body rather than in the upstream docs — the dual `models[]` + `data[]`
    /// shape is surprising enough that a hand-written fixture would likely encode
    /// the shape we *expected* instead of the one served.
    const CAPTURE: &str = r#"{
      "models":[{"name":"/models/qwen0.5b.gguf","model":"/models/qwen0.5b.gguf",
        "modified_at":"","size":"","digest":"","type":"model","description":"",
        "tags":[""],"capabilities":["completion"],"parameters":"",
        "details":{"parent_model":"","format":"gguf","family":"","families":[""],
        "parameter_size":"","quantization_level":""}}],
      "object":"list",
      "data":[{"id":"/models/qwen0.5b.gguf","aliases":["/models/qwen0.5b.gguf"],
        "tags":[],"object":"model","created":1785058315,"owned_by":"llamacpp",
        "meta":{"vocab_type":2,"n_vocab":151936,"n_ctx":4096,"n_ctx_train":32768,
        "n_embd":896,"n_params":630167424,"size":485452288,"ftype":"Q4_K - Medium"}}]}"#;

    fn parse(s: &str) -> ModelsResponse {
        serde_json::from_str(s).expect("fixture parses")
    }

    fn map_all(body: &ModelsResponse) -> Vec<DiscoveredPool> {
        let caps = body.capability_index();
        body.data
            .iter()
            .filter_map(|m| map_model(m, &caps))
            .collect()
    }

    #[test]
    fn kind_is_llama_cpp() {
        let adapter = LlamaCppAdapter::new().expect("client init");
        assert_eq!(adapter.kind(), BackendKind::LlamaCpp);
    }

    #[test]
    fn usable_as_boxed_trait_object() {
        // reconcile dispatches over `&[Box<dyn BackendAdapter>]`.
        let adapter: Box<dyn BackendAdapter> =
            Box::new(LlamaCppAdapter::new().expect("client init"));
        assert_eq!(adapter.kind(), BackendKind::LlamaCpp);
    }

    #[tokio::test]
    async fn trigger_bench_is_unsupported() {
        let adapter = LlamaCppAdapter::new().expect("client init");
        let err = adapter
            .trigger_bench("http://127.0.0.1:8080/v1", None, "any/model")
            .await
            .expect_err("llama.cpp exposes no benchmark surface");
        assert!(matches!(
            err,
            AdapterError::Unsupported {
                kind: BackendKind::LlamaCpp
            }
        ));
    }

    #[test]
    fn variant_id_is_the_basename_never_the_server_path() {
        // The leak rule: the stored id must not carry the server's filesystem
        // layout (the vLLM `root` lesson).
        assert_eq!(derive_variant_id("/models/qwen0.5b.gguf"), "qwen0.5b");
        assert_eq!(
            derive_variant_id("/a/b/c/Qwen3-14B-Q4_K_M.gguf"),
            "Qwen3-14B-Q4_K_M"
        );
        // Already bare, or no suffix: passed through unchanged.
        assert_eq!(derive_variant_id("qwen0.5b"), "qwen0.5b");
        assert_eq!(derive_variant_id("/models/model.bin"), "model.bin");
        // WINDOWS (repo-correctness hardening, R31). A llama.cpp server on the
        // Windows seat reports a backslash path; splitting on '/' alone stored
        // the whole thing — operator username included — and published it to
        // every mesh peer through `pool_cross_node_proto`.
        assert_eq!(
            derive_variant_id("C:\\Users\\dustin\\models\\Qwen3-14B-Q4_K_M.gguf"),
            "Qwen3-14B-Q4_K_M"
        );
        // Mixed separators (an MSYS/WSL-ish path, or a UNC share).
        assert_eq!(
            derive_variant_id("\\\\server\\share/models\\qwen0.5b.gguf"),
            "qwen0.5b"
        );
        assert_eq!(derive_variant_id("D:\\m.gguf"), "m");
    }

    #[test]
    fn capture_maps_to_one_pool_with_real_facts() {
        let pools = map_all(&parse(CAPTURE));
        assert_eq!(pools.len(), 1);
        let p = &pools[0];
        assert_eq!(p.model_variant_id, "qwen0.5b", "path must not be stored");
        assert_eq!(p.model_facts.total_params, Some(630_167_424));
        assert_eq!(p.model_facts.size_bytes, Some(485_452_288));
        assert_eq!(p.model_facts.quantization.as_deref(), Some("Q4_K - Medium"));
        assert_eq!(p.model_facts.modality, vec![Modality::Text]);
        // One process, one model, resident for its lifetime.
        assert_eq!(p.residency, Residency::Resident);
        // Local backend: free, and the probe never benchmarks.
        assert!(p.effective_throughput.is_none());
        assert_eq!(p.cost_vector.input_usd_per_mtok, 0.0);
        assert_eq!(p.cost_vector.output_usd_per_mtok, 0.0);
    }

    #[test]
    fn context_window_is_the_served_ctx_not_the_trained_one() {
        // The capture has n_ctx=4096 (what `-c` set) and n_ctx_train=32768.
        // Reporting the trained window would promise capacity the running
        // server rejects (Amendment 07).
        let pools = map_all(&parse(CAPTURE));
        assert_eq!(pools[0].model_facts.context_window, Some(4096));
    }

    #[test]
    fn generative_filter_skips_non_completion_capabilities() {
        let body = parse(&CAPTURE.replace(
            r#""capabilities":["completion"]"#,
            r#""capabilities":["embedding"]"#,
        ));
        assert!(
            map_all(&body).is_empty(),
            "an embedding-only model must not become a generative pool"
        );
    }

    #[test]
    fn vision_capability_adds_the_modality() {
        let body = parse(&CAPTURE.replace(
            r#""capabilities":["completion"]"#,
            r#""capabilities":["completion","vision"]"#,
        ));
        let pools = map_all(&body);
        assert_eq!(
            pools[0].model_facts.modality,
            vec![Modality::Text, Modality::Vision]
        );
    }

    #[test]
    fn entry_without_a_correlating_capability_row_is_admitted() {
        // `data[]` is authoritative; `models[]` is a secondary view a build may
        // omit or reshape. Treating its absence as "not generative" would blank
        // every pool on a shape change, so absence admits.
        let body = parse(&CAPTURE.replace(
            r#""model":"/models/qwen0.5b.gguf""#,
            r#""model":"/other.gguf""#,
        ));
        assert_eq!(map_all(&body).len(), 1);
    }

    #[test]
    fn zero_and_blank_meta_fields_become_none() {
        // The phase-1 codec rejects Some(0); blank strings must not be stored.
        let body = parse(
            &CAPTURE
                .replace(r#""n_ctx":4096"#, r#""n_ctx":0"#)
                .replace(r#""n_params":630167424"#, r#""n_params":0"#)
                .replace(r#""size":485452288"#, r#""size":0"#)
                .replace(r#""ftype":"Q4_K - Medium""#, r#""ftype":"  ""#),
        );
        let f = &map_all(&body)[0].model_facts;
        assert_eq!(f.context_window, None);
        assert_eq!(f.total_params, None);
        assert_eq!(f.size_bytes, None);
        assert_eq!(f.quantization, None);
    }

    #[test]
    fn missing_meta_block_still_yields_a_pool() {
        // Facts are all optional; a model with no `meta` is still routable.
        let body = parse(&CAPTURE.replace(
            r#""meta":{"vocab_type":2,"n_vocab":151936,"n_ctx":4096,"n_ctx_train":32768,
        "n_embd":896,"n_params":630167424,"size":485452288,"ftype":"Q4_K - Medium"}"#,
            r#""x":0"#,
        ));
        let pools = map_all(&body);
        assert_eq!(pools.len(), 1);
        assert_eq!(pools[0].model_facts.context_window, None);
        assert_eq!(pools[0].residency, Residency::Resident);
    }

    #[test]
    fn unknown_fields_are_tolerated() {
        // Allow-unknown: llama.cpp adds fields across releases, and a new one
        // must not turn a healthy probe into a MalformedResponse.
        let body = parse(&CAPTURE.replace(
            r#""object":"list""#,
            r#""object":"list","brand_new":{"a":1}"#,
        ));
        assert_eq!(map_all(&body).len(), 1);
    }
}
