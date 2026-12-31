// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! The Anthropic backend adapter (v1.0/phase-5).
//!
//! Probes Anthropic's native API by listing its model catalog —
//! `GET {endpoint}/v1/models`, authenticated with `x-api-key` +
//! `anthropic-version` — and maps each model onto an always-`Resident` hosted
//! pool. The endpoint is the API base WITHOUT a version suffix
//! (`https://api.anthropic.com`); the adapter appends `/v1/models`.
//!
//! ## Pagination
//!
//! `/v1/models` is cursor-paginated (`has_more` + `last_id`; follow forward via
//! `after_id`). The adapter requests the max page size (`limit=1000`) so the
//! catalog — tens of models — returns in one round-trip, and still follows
//! `after_id` if the provider ever splits the response across pages.
//!
//! **Every non-terminal way out of the follow is an `Err`**, because a probe
//! that reports a PARTIAL catalog is destructive: `reconcile_one_backend`
//! removes every pool the probe did not name, and its only no-churn branch is
//! the `!reachable` one. So `has_more` with no usable cursor, a cursor that
//! does not advance, and a follow past `MAX_PAGES` are all faults — as is a
//! reachable provider that lists nothing at all (the destructive-empty rule the
//! local adapters already implement).
//!
//! ## Facts (grounding-forced revision, v1.0/phase-5)
//!
//! The phase-5 design notes assumed the response carries no context window; the
//! live API in fact returns per-model `max_input_tokens` and a `capabilities`
//! tree. Per the approved deviation the adapter populates `context_window` from
//! `max_input_tokens` (`0` → `None`) and Vision modality from
//! `capabilities.image_input.supported`. Cost vectors are zeros — the model
//! list reports no pricing (no static price tables; they rot).
//!
//! The response structs are **allow-unknown** (no `deny_unknown_fields`): the
//! catalog gains fields and capability flags over time, and a new one must never
//! fail the probe (the phase-2 rule).

use crate::{AdapterError, BackendAdapter, DiscoveredPool, ProbeResult};
use async_trait::async_trait;
use proxenos_credentials::Secret;
use proxenos_pools::{Acceleration, BackendKind, CostVector, Modality, ModelFacts, Residency};
use std::time::Duration;

/// Per-probe HTTP timeout (mirrors the oMLX adapter): generous for a cold list,
/// short enough that a hung provider never stalls the reconcile interval.
const PROBE_TIMEOUT: Duration = Duration::from_secs(10);

/// The pinned `anthropic-version` header value (the documented stable version).
pub(crate) const ANTHROPIC_VERSION: &str = "2023-06-01";

/// The max page size the API accepts. Requested so the full catalog returns in
/// one round-trip; the `after_id` loop still handles a real continuation.
pub(crate) const PAGE_LIMIT: &str = "1000";

/// The logical endpoint label used in error/audit context (never the secret).
const MODELS_ENDPOINT: &str = "/v1/models";

/// Hard cap on the pagination follow. At `limit=1000` the real catalog — tens
/// of models — returns in one round-trip, so this is never reached by a
/// well-behaved provider; it exists so a provider that keeps advertising
/// `has_more` cannot spin the daemon's single reconcile task indefinitely. The
/// per-request `PROBE_TIMEOUT` bounds each hop, not the loop.
const MAX_PAGES: usize = 32;

/// Adapter for an Anthropic native-API backend.
pub struct AnthropicAdapter {
    http: crate::HostedClients,
}

impl AnthropicAdapter {
    /// Construct an adapter with timeout-bounded, redirect-refusing HTTP
    /// clients (`crate::HostedClients`). Fails only if the
    /// HTTP/TLS backend cannot be initialized (surfaced at daemon startup).
    pub fn new() -> Result<Self, AdapterError> {
        let http = crate::HostedClients::new(PROBE_TIMEOUT)?;
        Ok(Self { http })
    }

    /// Fetch one page of the catalog. A `401` is mapped to
    /// [`AdapterError::Unauthorized`] (the reconcile's re-resolution signal);
    /// any other transport / non-success / parse failure is a
    /// [`AdapterError::MalformedResponse`].
    async fn fetch_page(
        &self,
        models_url: &str,
        key: &str,
        after_id: Option<&str>,
    ) -> Result<ModelsPage, AdapterError> {
        let malformed = |detail: String| AdapterError::MalformedResponse {
            endpoint: MODELS_ENDPOINT.to_string(),
            detail,
        };
        let mut params: Vec<(&str, &str)> = vec![("limit", PAGE_LIMIT)];
        if let Some(cursor) = after_id {
            params.push(("after_id", cursor));
        }
        let resp = self
            .http
            .for_url(models_url)
            .get(models_url)
            .header("x-api-key", key)
            .header("anthropic-version", ANTHROPIC_VERSION)
            .query(&params)
            .send()
            .await
            .map_err(|e| malformed(format!("request failed: {e}")))?;
        // A rejected key is the resolver's re-resolution signal — distinct from a
        // parse/transport fault — so the reconcile can invalidate + retry once.
        if resp.status().as_u16() == 401 {
            return Err(AdapterError::Unauthorized {
                endpoint: MODELS_ENDPOINT.to_string(),
            });
        }
        let resp = resp
            .error_for_status()
            .map_err(|e| malformed(format!("non-success status: {e}")))?;
        resp.json::<ModelsPage>()
            .await
            .map_err(|e| malformed(format!("invalid JSON: {e}")))
    }
}

#[async_trait]
impl BackendAdapter for AnthropicAdapter {
    fn kind(&self) -> BackendKind {
        BackendKind::Anthropic
    }

    async fn probe(
        &self,
        endpoint_url: &str,
        credential: Option<&Secret>,
    ) -> Result<ProbeResult, AdapterError> {
        // Hosted backends are credentialed by construction. A missing credential
        // is a misconfiguration, not a fault to parse: surface it as a probe
        // failure (the reconcile marks the backend Unreachable).
        let Some(secret) = credential else {
            return Err(AdapterError::MalformedResponse {
                endpoint: MODELS_ENDPOINT.to_string(),
                detail: "Anthropic backend requires a credential; none was resolved".to_string(),
            });
        };
        let key = secret
            .as_str()
            .map_err(|_| AdapterError::MalformedResponse {
                endpoint: MODELS_ENDPOINT.to_string(),
                detail: "credential is not valid UTF-8".to_string(),
            })?;
        let models_url = format!("{}{MODELS_ENDPOINT}", endpoint_url.trim_end_matches('/'));

        let malformed = |detail: String| AdapterError::MalformedResponse {
            endpoint: MODELS_ENDPOINT.to_string(),
            detail,
        };

        // Follow pagination forward until `has_more` is false. Every OTHER way
        // out of this loop is an Err, because a probe that reports a PARTIAL
        // catalog is destructive: `reconcile_one_backend` removes every pool the
        // probe did not name, and its only no-churn branch is the
        // `!result.reachable` one.
        let mut models: Vec<AnthropicModel> = Vec::new();
        let mut after_id: Option<String> = None;
        let mut pages = 0usize;
        loop {
            let page = self
                .fetch_page(&models_url, key, after_id.as_deref())
                .await?;
            pages += 1;
            let has_more = page.has_more;
            let last_id = page.last_id.clone();
            models.extend(page.data);
            if !has_more {
                break;
            }
            // `has_more` with no usable cursor is an INCOMPLETE read, not a
            // terminal page. Reporting the truncated set here would delete every
            // model the unread pages hold.
            let cursor = last_id.filter(|c| !c.is_empty()).ok_or_else(|| {
                malformed(
                    "`has_more` is true but no `last_id` cursor was returned; \
                     the catalog read is incomplete"
                        .to_string(),
                )
            })?;
            // No progress: a fixed cursor spins the daemon's SINGLE reconcile
            // task forever — the 10 s reqwest timeout is per-request, not
            // per-loop, so nothing else would ever stop it.
            if after_id.as_deref() == Some(cursor.as_str()) {
                return Err(malformed(format!(
                    "pagination cursor did not advance after {pages} pages"
                )));
            }
            if pages >= MAX_PAGES {
                return Err(malformed(format!(
                    "catalog pagination exceeded {MAX_PAGES} pages; refusing an \
                     unbounded follow"
                )));
            }
            after_id = Some(cursor);
        }

        // The destructive-empty rule, which vllm.rs and llamacpp.rs already
        // implement and this adapter did not: a reachable provider that lists
        // nothing is a FAULT, never "zero pools". It is also the backstop that
        // makes a redirected or otherwise-hijacked 200 harmless — every
        // `ModelsPage` field is `#[serde(default)]` and unknown fields are
        // allowed, so ANY 200 JSON body parses to `data: [], has_more: false`.
        if models.is_empty() {
            return Err(malformed(
                "reachable but listed no models; refusing to report an empty pool set".to_string(),
            ));
        }

        Ok(ProbeResult {
            // A 200 on the first page is reachability; the API reports no
            // software version or memory ceiling for a hosted provider.
            reachable: true,
            backend_version: None,
            observed_memory_ceiling_bytes: None,
            pools: models.iter().map(map_model).collect(),
        })
    }
}

// =============================================================================
// Response models (allow-unknown — only the fields the mapping reads are named)
// =============================================================================

#[derive(serde::Deserialize)]
struct ModelsPage {
    #[serde(default)]
    data: Vec<AnthropicModel>,
    #[serde(default)]
    has_more: bool,
    #[serde(default)]
    last_id: Option<String>,
}

#[derive(serde::Deserialize)]
struct AnthropicModel {
    id: String,
    /// The model's context window. Present on the live API (the grounding-forced
    /// revision); `0`/absent → `None`.
    #[serde(default)]
    max_input_tokens: Option<u32>,
    #[serde(default)]
    capabilities: Option<Capabilities>,
}

#[derive(serde::Deserialize)]
struct Capabilities {
    #[serde(default)]
    image_input: Option<CapabilityFlag>,
}

#[derive(serde::Deserialize)]
struct CapabilityFlag {
    #[serde(default)]
    supported: bool,
}

// =============================================================================
// Pure mapper (Anthropic model → phase-1 pool)
// =============================================================================

/// Map one Anthropic catalog entry onto a [`DiscoveredPool`]. Every listed model
/// is generative (no allow-list filter needed, unlike oMLX). Modality is
/// `[Text]`, plus `Vision` when the catalog reports image input.
fn map_model(m: &AnthropicModel) -> DiscoveredPool {
    let mut modality = vec![Modality::Text];
    let vision = m
        .capabilities
        .as_ref()
        .and_then(|c| c.image_input.as_ref())
        .map(|f| f.supported)
        .unwrap_or(false);
    if vision {
        modality.push(Modality::Vision);
    }
    DiscoveredPool {
        model_variant_id: m.id.clone(),
        serving_variant: None,
        model_facts: ModelFacts {
            total_params: None,
            active_params: None,
            // grounding-forced revision: from `max_input_tokens`. `Some(0)`/absent
            // → None (the phase-1 codec rejects Some(0)).
            context_window: m.max_input_tokens.filter(|&t| t > 0),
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
        // Hosted: the provider keeps everything resident; no residency churn.
        residency: Residency::Resident,
        // The probe never measures hosted throughput.
        effective_throughput: None,
        // The model list reports no pricing — zeros (no static price tables).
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

    #[test]
    fn kind_is_anthropic() {
        let adapter = AnthropicAdapter::new().expect("client init");
        assert_eq!(adapter.kind(), BackendKind::Anthropic);
    }

    #[test]
    fn usable_as_boxed_trait_object() {
        let adapter: Box<dyn BackendAdapter> =
            Box::new(AnthropicAdapter::new().expect("client init"));
        assert_eq!(adapter.kind(), BackendKind::Anthropic);
    }

    fn parse(json: &str) -> ModelsPage {
        serde_json::from_str(json).expect("parse models page")
    }

    #[test]
    fn maps_context_window_and_vision_from_the_live_shape() {
        // Shaped exactly like the verified GET /v1/models response (the
        // capabilities tree + max_input_tokens the grounding revealed).
        let page = parse(
            r#"{
              "data": [
                {"id":"claude-opus-4-8","type":"model","display_name":"Opus 4.8",
                 "created_at":"2026-02-04T00:00:00Z","max_input_tokens":1000000,
                 "max_tokens":128000,
                 "capabilities":{"image_input":{"supported":true},
                                 "thinking":{"supported":true}}},
                {"id":"claude-text-only","type":"model","max_input_tokens":200000,
                 "capabilities":{"image_input":{"supported":false}}},
                {"id":"claude-no-ceiling","max_input_tokens":0}
              ],
              "first_id":"first","has_more":false,"last_id":"last"
            }"#,
        );
        let pools: Vec<_> = page.data.iter().map(map_model).collect();
        assert_eq!(pools.len(), 3);

        // Vision-capable: context window + Text+Vision.
        assert_eq!(pools[0].model_variant_id, "claude-opus-4-8");
        assert_eq!(pools[0].model_facts.context_window, Some(1_000_000));
        assert_eq!(
            pools[0].model_facts.modality,
            vec![Modality::Text, Modality::Vision]
        );
        // image_input.supported=false → Text only.
        assert_eq!(pools[1].model_facts.context_window, Some(200_000));
        assert_eq!(pools[1].model_facts.modality, vec![Modality::Text]);
        // max_input_tokens 0 → None; no capabilities object → Text only.
        assert_eq!(pools[2].model_facts.context_window, None);
        assert_eq!(pools[2].model_facts.modality, vec![Modality::Text]);

        // Hosted invariants + codec round-trip on every pool.
        for p in &pools {
            assert_eq!(p.residency, Residency::Resident);
            assert_eq!(p.serving_variant, None);
            assert_eq!(p.effective_throughput, None);
            assert_eq!(p.cost_vector.input_usd_per_mtok, 0.0);
            assert_eq!(p.cost_vector.output_usd_per_mtok, 0.0);
            assert_eq!(p.cost_vector.free_tier_quota_tok, None);
            p.model_facts.validate().expect("model_facts round-trips");
            p.acceleration.validate().expect("acceleration round-trips");
        }
    }

    #[test]
    fn allow_unknown_fields_and_a_bare_model_still_parse() {
        // A future top-level field + a model with only an id must not fail.
        let page = parse(
            r#"{"data":[{"id":"m","brand_new_field":42}],
                "has_more":false,"some_envelope_addition":true}"#,
        );
        assert_eq!(page.data.len(), 1);
        let p = map_model(&page.data[0]);
        assert_eq!(p.model_variant_id, "m");
        assert_eq!(p.model_facts.context_window, None);
        assert_eq!(p.model_facts.modality, vec![Modality::Text]);
    }

    #[test]
    fn live_fixture_maps_real_catalog_facts() {
        // Real captures (limit=1, so each page is one model + a continuation):
        // page 1 advertises more, page 2 is the next model. The grounding-forced
        // revision is asserted against live data.
        let page1: ModelsPage = serde_json::from_str(include_str!(
            "../tests/integration/fixtures/anthropic-2026-06-10/models-page1.json"
        ))
        .expect("parse live page1");
        let page2: ModelsPage = serde_json::from_str(include_str!(
            "../tests/integration/fixtures/anthropic-2026-06-10/models-page2.json"
        ))
        .expect("parse live page2");

        // The first real page carries a continuation cursor (the stitch
        // precondition — without it the pagination test would be fiction).
        assert!(page1.has_more);
        assert!(page1.last_id.is_some());
        assert!(!page1.data.is_empty() && !page2.data.is_empty());

        // Map both pages exactly as the probe loop concatenates them.
        let pools: Vec<_> = page1
            .data
            .iter()
            .chain(page2.data.iter())
            .map(map_model)
            .collect();
        // Both real models are 1M-context, vision-capable, hosted-resident.
        for p in &pools {
            assert_eq!(p.model_facts.context_window, Some(1_000_000));
            assert_eq!(
                p.model_facts.modality,
                vec![Modality::Text, Modality::Vision]
            );
            assert_eq!(p.residency, Residency::Resident);
            assert_eq!(p.cost_vector.input_usd_per_mtok, 0.0);
            assert_eq!(p.cost_vector.output_usd_per_mtok, 0.0);
            p.model_facts.validate().expect("model_facts round-trips");
        }
        assert!(
            pools
                .iter()
                .any(|p| p.model_variant_id == "claude-opus-4-8"),
            "the continuation page contributed claude-opus-4-8"
        );
    }

    #[test]
    fn pagination_cursor_fields_drive_the_follow() {
        // The first page advertises more; the loop follows `last_id`.
        let page =
            parse(r#"{"data":[{"id":"m"}],"first_id":"f","has_more":true,"last_id":"cursor-1"}"#);
        assert!(page.has_more);
        assert_eq!(page.last_id.as_deref(), Some("cursor-1"));
        // A terminal page advertises no more.
        let last = parse(r#"{"data":[{"id":"n"}],"has_more":false,"last_id":"cursor-2"}"#);
        assert!(!last.has_more);
    }
}
