// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! The OpenAI-compatible backend adapter (v1.0/phase-5).
//!
//! Handles any provider that exposes the OpenAI `GET {endpoint}/models` shape —
//! the design-notes catch-all for the hosted long tail (Cerebras, Groq,
//! Together, OpenRouter, …), distinguished from its peers by `endpoint_url`.
//! Its first registered instance is **OpenRouter** (`https://openrouter.ai/api/v1`,
//! sovereignty `HostedAggregator`). Authenticated with `Authorization: Bearer`.
//!
//! ## Base shape + opportunistic enrichment
//!
//! The required shape is `data[] { id }`. On top of that the adapter reads the
//! **optional** enrichment fields OpenRouter returns and vanilla providers omit
//! (all `Option`, serde allow-unknown):
//!
//! | response field | → phase-1 field |
//! |---|---|
//! | `context_length` | `model_facts.context_window` |
//! | `pricing.prompt` / `pricing.completion` (USD-per-token strings) | `cost_vector.{input,output}_usd_per_mtok` (× 1e6) |
//! | `architecture.modality` | `model_facts.modality` (image → +Vision; unknown → Text) |
//!
//! A vanilla provider (enrichment absent) yields `None` context, zero cost, and
//! Text modality — correct, not a failure. Free-tier OpenRouter models arrive
//! with genuine zero cost vectors (the first probe-derived cost-aware routing
//! input). `free_tier_quota_tok` stays `None` (OpenRouter free tiers are
//! request-rate-limited, not token-quota'd).
//!
//! ## One request, no pages
//!
//! The adapter follows no pages, so `has_more: true` is a fault. Anthropic's own
//! API can be registered in this form too: at that address alone
//! ([`proxenos_pools::is_anthropic_api`]) the request also carries
//! `anthropic-version` and the largest page size.
//!
//! An EMPTY `data[]` is a fault, not "zero pools" — the destructive-empty rule
//! (`reconcile_one_backend` removes every pool the probe did not name).

use crate::anthropic::{ANTHROPIC_VERSION, PAGE_LIMIT};
use crate::{AdapterError, BackendAdapter, DiscoveredPool, ProbeResult};
use async_trait::async_trait;
use proxenos_credentials::Secret;
use proxenos_pools::{Acceleration, BackendKind, CostVector, Modality, ModelFacts, Residency};
use std::time::Duration;

/// Per-probe HTTP timeout (mirrors the other adapters).
const PROBE_TIMEOUT: Duration = Duration::from_secs(10);

/// The logical endpoint label used in error/audit context (never the secret).
const MODELS_ENDPOINT: &str = "/models";

/// Adapter for an OpenAI-compatible hosted backend.
pub struct OpenAiCompatibleAdapter {
    http: crate::HostedClients,
}

impl OpenAiCompatibleAdapter {
    /// Construct an adapter with timeout-bounded, redirect-refusing HTTP
    /// clients (`crate::HostedClients`). Fails only if the
    /// HTTP/TLS backend cannot be initialized (surfaced at daemon startup).
    pub fn new() -> Result<Self, AdapterError> {
        let http = crate::HostedClients::new(PROBE_TIMEOUT)?;
        Ok(Self { http })
    }

    /// The catalog request. Anthropic lists 20 models unless asked for more;
    /// every other provider gets the bare request, since some may refuse a
    /// parameter that they do not know.
    fn models_request(&self, endpoint_url: &str, key: &str) -> reqwest::RequestBuilder {
        let models_url = format!("{}{MODELS_ENDPOINT}", endpoint_url.trim_end_matches('/'));
        let req = self
            .http
            .for_url(endpoint_url)
            .get(&models_url)
            .header("Authorization", format!("Bearer {key}"));
        if proxenos_pools::is_anthropic_api(endpoint_url) {
            req.header("anthropic-version", ANTHROPIC_VERSION)
                .query(&[("limit", PAGE_LIMIT)])
        } else {
            req
        }
    }
}

#[async_trait]
impl BackendAdapter for OpenAiCompatibleAdapter {
    fn kind(&self) -> BackendKind {
        BackendKind::OpenAiCompatible
    }

    async fn probe(
        &self,
        endpoint_url: &str,
        credential: Option<&Secret>,
    ) -> Result<ProbeResult, AdapterError> {
        let malformed = |detail: String| AdapterError::MalformedResponse {
            endpoint: MODELS_ENDPOINT.to_string(),
            detail,
        };
        let Some(secret) = credential else {
            return Err(malformed(
                "OpenAI-compatible backend requires a credential; none was resolved".to_string(),
            ));
        };
        let key = secret
            .as_str()
            .map_err(|_| malformed("credential is not valid UTF-8".to_string()))?;

        let resp = self
            .models_request(endpoint_url, key)
            .send()
            .await
            .map_err(|e| malformed(format!("request failed: {e}")))?;
        if resp.status().as_u16() == 401 {
            return Err(AdapterError::Unauthorized {
                endpoint: MODELS_ENDPOINT.to_string(),
            });
        }
        let resp = resp
            .error_for_status()
            .map_err(|e| malformed(format!("non-success status: {e}")))?;
        let list: ModelsList = resp
            .json()
            .await
            .map_err(|e| malformed(format!("invalid JSON: {e}")))?;
        // The destructive-empty rule (vllm.rs / llamacpp.rs implement the same
        // one): a reachable provider that lists nothing is a FAULT, never "zero
        // pools" — `reconcile_one_backend`'s reachable path removes every pool
        // the probe did not name, unconditionally. `data` is
        // `#[serde(default)]` on an allow-unknown struct, so ANY 200 JSON body
        // — an error envelope, `{}`, another host's page after a redirect —
        // otherwise parses to an empty catalog and deletes the operator's
        // OpenRouter pools.
        if list.data.is_empty() {
            return Err(malformed(
                "reachable but listed no models; refusing to report an empty pool set".to_string(),
            ));
        }
        // A cut list is the same fault: the reconcile would remove every pool
        // that stands on the pages this adapter does not read.
        if list.has_more == Some(true) {
            return Err(malformed(
                "`has_more` is true and this adapter reads one page; refusing to report a \
                 partial catalog"
                    .to_string(),
            ));
        }

        Ok(ProbeResult {
            reachable: true,
            backend_version: None,
            observed_memory_ceiling_bytes: None,
            pools: list.data.iter().map(map_model).collect(),
        })
    }
}

// =============================================================================
// Response models (base shape + optional enrichment; allow-unknown)
// =============================================================================

#[derive(serde::Deserialize)]
struct ModelsList {
    #[serde(default)]
    data: Vec<OaiModel>,
    /// Absent at most providers. An `Option`, so that `null` reads as "no more"
    /// and does not fail the parse.
    #[serde(default)]
    has_more: Option<bool>,
}

#[derive(serde::Deserialize)]
struct OaiModel {
    id: String,
    #[serde(default)]
    context_length: Option<u32>,
    #[serde(default)]
    pricing: Option<Pricing>,
    #[serde(default)]
    architecture: Option<Architecture>,
}

#[derive(serde::Deserialize)]
struct Pricing {
    /// USD per *input* token, as a string (e.g. `"0.000003"`); `"0"` for free.
    #[serde(default)]
    prompt: Option<String>,
    /// USD per *output* token, as a string.
    #[serde(default)]
    completion: Option<String>,
}

#[derive(serde::Deserialize)]
struct Architecture {
    #[serde(default)]
    modality: Option<String>,
}

// =============================================================================
// Pure mappers
// =============================================================================

/// Parse a USD-per-token price string to USD-per-million-tokens. A missing,
/// unparseable, or negative value is `0.0` (not an error — pricing is
/// opportunistic enrichment; a provider that omits or garbles it is treated as
/// unpriced, never a probe failure).
fn price_per_mtok(s: Option<&str>) -> f64 {
    s.and_then(|v| v.trim().parse::<f64>().ok())
        // OpenRouter returns "-1" as a "variable / not-fixed price" sentinel on
        // its router/meta models (openrouter/auto, fusion, pareto-code,
        // bodybuilder), where the real cost depends on the model the router
        // picks per request. It is NOT a price — and a negative cost would both
        // make the pool score as the cheapest possible AND, via a negative
        // `min_cost`, zero out every priced peer's cost factor in the scorer
        // (proxenos-routing). Treat any negative as unpriced, the same 0.0 a
        // missing/garbled value already yields.
        .filter(|&per_tok| per_tok >= 0.0)
        .map(|per_tok| per_tok * 1_000_000.0)
        .unwrap_or(0.0)
}

/// Map the provider's `architecture.modality` string onto phase-1 modalities.
/// Known image-bearing values map to Text + Vision; everything else (text-only,
/// unknown, or absent) maps to Text (the design-notes conservative default).
fn map_modality(modality: Option<&str>) -> Vec<Modality> {
    match modality {
        Some(s) if s.to_ascii_lowercase().contains("image") => {
            vec![Modality::Text, Modality::Vision]
        }
        _ => vec![Modality::Text],
    }
}

/// Map one OpenAI-compatible catalog entry onto a [`DiscoveredPool`].
fn map_model(m: &OaiModel) -> DiscoveredPool {
    let modality = map_modality(m.architecture.as_ref().and_then(|a| a.modality.as_deref()));
    let (input_usd_per_mtok, output_usd_per_mtok) = m
        .pricing
        .as_ref()
        .map(|p| {
            (
                price_per_mtok(p.prompt.as_deref()),
                price_per_mtok(p.completion.as_deref()),
            )
        })
        .unwrap_or((0.0, 0.0));
    DiscoveredPool {
        model_variant_id: m.id.clone(),
        serving_variant: None,
        model_facts: ModelFacts {
            total_params: None,
            active_params: None,
            // `Some(0)`/absent → None (the phase-1 codec rejects Some(0)).
            context_window: m.context_length.filter(|&c| c > 0),
            modality,
            quantization: None,
            mtp_capable: false,
            family: None,
            size_bytes: None,
        },
        acceleration: Acceleration {
            mtp_active: false,
            draft_model: None,
        },
        // Hosted: always resident; no residency churn.
        residency: Residency::Resident,
        effective_throughput: None,
        cost_vector: CostVector {
            input_usd_per_mtok,
            output_usd_per_mtok,
            // OpenRouter free tiers are request-rate-limited, not token-quota'd.
            free_tier_quota_tok: None,
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kind_is_openai_compatible() {
        let adapter = OpenAiCompatibleAdapter::new().expect("client init");
        assert_eq!(adapter.kind(), BackendKind::OpenAiCompatible);
    }

    #[test]
    fn usable_as_boxed_trait_object() {
        let adapter: Box<dyn BackendAdapter> =
            Box::new(OpenAiCompatibleAdapter::new().expect("client init"));
        assert_eq!(adapter.kind(), BackendKind::OpenAiCompatible);
    }

    fn built(endpoint_url: &str) -> reqwest::Request {
        OpenAiCompatibleAdapter::new()
            .expect("client init")
            .models_request(endpoint_url, "test-key")
            .build()
            .expect("a well-formed request")
    }

    #[test]
    fn anthropics_address_gets_the_version_and_the_largest_page() {
        let req = built("https://api.anthropic.com/v1/");
        assert_eq!(
            req.url().as_str(),
            "https://api.anthropic.com/v1/models?limit=1000"
        );
        assert_eq!(req.headers()["anthropic-version"], "2023-06-01");
        assert_eq!(req.headers()["authorization"], "Bearer test-key");
        assert_eq!(req.headers().len(), 2);
    }

    #[test]
    fn every_other_provider_gets_the_bare_request() {
        for (endpoint, url) in [
            (
                "https://openrouter.ai/api/v1",
                "https://openrouter.ai/api/v1/models",
            ),
            (
                "https://api.anthropic.com.evil.example/v1",
                "https://api.anthropic.com.evil.example/v1/models",
            ),
            (
                "http://127.0.0.1:8000/v1",
                "http://127.0.0.1:8000/v1/models",
            ),
        ] {
            let req = built(endpoint);
            assert_eq!(req.url().as_str(), url);
            assert_eq!(req.headers()["authorization"], "Bearer test-key");
            assert_eq!(req.headers().len(), 1, "{endpoint}: {:?}", req.headers());
        }
    }

    fn parse(json: &str) -> ModelsList {
        serde_json::from_str(json).expect("parse models list")
    }

    #[test]
    fn openrouter_enrichment_maps_pricing_context_and_modality() {
        // Shaped like the OpenRouter /models entries: per-token price strings,
        // context_length, and an image-bearing modality.
        let list = parse(
            r#"{"data":[
                {"id":"anthropic/claude-opus-4","name":"Opus",
                 "context_length":1000000,
                 "pricing":{"prompt":"0.000003","completion":"0.000015"},
                 "architecture":{"modality":"text+image->text"}}
            ]}"#,
        );
        let p = &map_model(&list.data[0]);
        assert_eq!(p.model_variant_id, "anthropic/claude-opus-4");
        assert_eq!(p.model_facts.context_window, Some(1_000_000));
        // 0.000003 USD/tok × 1e6 = 3.0 USD/Mtok.
        assert!((p.cost_vector.input_usd_per_mtok - 3.0).abs() < 1e-9);
        assert!((p.cost_vector.output_usd_per_mtok - 15.0).abs() < 1e-9);
        assert_eq!(
            p.model_facts.modality,
            vec![Modality::Text, Modality::Vision]
        );
        assert_eq!(p.residency, Residency::Resident);
        p.model_facts.validate().expect("round-trips");
    }

    #[test]
    fn vanilla_provider_without_enrichment_is_none_zero_text() {
        // A bare OpenAI-shape entry: only `id`.
        let list = parse(r#"{"data":[{"id":"some-model"}]}"#);
        let p = &map_model(&list.data[0]);
        assert_eq!(p.model_facts.context_window, None);
        assert_eq!(p.cost_vector.input_usd_per_mtok, 0.0);
        assert_eq!(p.cost_vector.output_usd_per_mtok, 0.0);
        assert_eq!(p.model_facts.modality, vec![Modality::Text]);
        p.model_facts.validate().expect("round-trips");
    }

    #[test]
    fn free_tier_model_has_genuine_zero_cost() {
        let list = parse(
            r#"{"data":[{"id":"free/model:free",
                "context_length":8192,
                "pricing":{"prompt":"0","completion":"0"},
                "architecture":{"modality":"text->text"}}]}"#,
        );
        let p = &map_model(&list.data[0]);
        assert_eq!(p.cost_vector.input_usd_per_mtok, 0.0);
        assert_eq!(p.cost_vector.output_usd_per_mtok, 0.0);
        assert_eq!(p.cost_vector.free_tier_quota_tok, None);
        assert_eq!(p.model_facts.modality, vec![Modality::Text]);
    }

    #[test]
    fn negative_price_sentinel_is_treated_as_unpriced() {
        // OpenRouter returns "-1" on its router/meta models (openrouter/auto,
        // fusion, pareto-code, bodybuilder) to mean "variable price" — the
        // cost depends on the underlying model the router selects. It must map
        // to 0.0 (unpriced), NEVER a negative cost: a negative blended cost
        // corrupts the scorer's cost factor (it scores as cheapest-possible
        // and drags `min_cost` negative, zeroing every priced peer).
        let list = parse(
            r#"{"data":[{"id":"openrouter/auto",
                "pricing":{"prompt":"-1","completion":"-1"}}]}"#,
        );
        let p = &map_model(&list.data[0]);
        assert_eq!(p.cost_vector.input_usd_per_mtok, 0.0);
        assert_eq!(p.cost_vector.output_usd_per_mtok, 0.0);
        // And specifically not negative (the bug this guards).
        assert!(p.cost_vector.input_usd_per_mtok >= 0.0);
        assert!(p.cost_vector.output_usd_per_mtok >= 0.0);
    }

    #[test]
    fn unknown_modality_and_garbled_price_fall_back() {
        // Unknown modality → Text; an unparseable price → 0.0 (not an error).
        let list = parse(
            r#"{"data":[{"id":"m",
                "pricing":{"prompt":"n/a","completion":null},
                "architecture":{"modality":"audio->audio"},
                "future_field":123}]}"#,
        );
        let p = &map_model(&list.data[0]);
        assert_eq!(p.model_facts.modality, vec![Modality::Text]);
        assert_eq!(p.cost_vector.input_usd_per_mtok, 0.0);
        assert_eq!(p.cost_vector.output_usd_per_mtok, 0.0);
    }

    #[test]
    fn live_fixture_maps_the_full_openrouter_catalog() {
        // The real ~300-model catalog (the scale + enrichment fixture). Every
        // model must map, round-trip the phase-1 codec, and the catalog must
        // contain priced, free, and vision models so each enrichment branch is
        // exercised against live data.
        let list: ModelsList = serde_json::from_str(include_str!(
            "../tests/integration/fixtures/openrouter-2026-06-10/models.json"
        ))
        .expect("parse live OpenRouter catalog");
        let pools: Vec<_> = list.data.iter().map(map_model).collect();
        assert!(
            pools.len() > 100,
            "the live catalog is the scale fixture (got {})",
            pools.len()
        );
        for p in &pools {
            p.model_facts.validate().unwrap_or_else(|e| {
                panic!(
                    "model_facts for {} must round-trip: {e}",
                    p.model_variant_id
                )
            });
            assert_eq!(p.residency, Residency::Resident);
            assert_eq!(p.cost_vector.free_tier_quota_tok, None);
        }
        assert!(
            pools.iter().any(|p| p.cost_vector.input_usd_per_mtok > 0.0),
            "a priced model → real cost vector"
        );
        assert!(
            pools
                .iter()
                .any(|p| p.cost_vector.input_usd_per_mtok == 0.0),
            "a free model → genuine zero cost"
        );
        assert!(
            pools
                .iter()
                .any(|p| p.model_facts.modality.contains(&Modality::Vision)),
            "an image-modality model → Vision"
        );
    }

    #[test]
    fn price_per_mtok_scales_and_defaults() {
        assert!((price_per_mtok(Some("0.0000006")) - 0.6).abs() < 1e-9);
        assert_eq!(price_per_mtok(Some("0")), 0.0);
        assert_eq!(price_per_mtok(Some("")), 0.0);
        assert_eq!(price_per_mtok(Some("free")), 0.0);
        assert_eq!(price_per_mtok(None), 0.0);
    }
}
