// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! `GET /v1/models` — the listable model surface.

use std::collections::HashSet;

use axum::Json;
use axum::extract::State;
use proxenos_pools::PoolFilter;
use proxenos_routing::ApiFlavor;
use serde_json::{Value, json};

use crate::error::EndpointError;
use crate::state::EndpointState;

/// Build the OpenAI `/v1/models` list body: **aliases first** (the recommended
/// names — `proxenos/{small,mid,large,frontier}` and any operator additions),
/// then the routable `model_variant_id`s with duplicates removed (many pools can
/// serve the same model variant). Pure — the I/O lives in `list_models`.
///
/// Order *within* each group is preserved as given: callers pass name-ordered
/// aliases and registry-ordered pools. The first occurrence of any id wins, so
/// an alias that happens to equal a model id keeps its alias-group position.
pub fn models_list_body(alias_names: &[String], model_variant_ids: &[String]) -> Value {
    let mut seen: HashSet<&str> = HashSet::new();
    let mut data: Vec<Value> = Vec::new();
    for id in alias_names.iter().chain(model_variant_ids.iter()) {
        if seen.insert(id.as_str()) {
            data.push(json!({ "id": id, "object": "model", "owned_by": "proxenos" }));
        }
    }
    json!({ "object": "list", "data": data })
}

/// `GET /v1/models` — the operator's smoke-test surface. Works with no sandbox
/// (and no pools) running: with an empty registry it returns just the aliases.
/// Errors are OpenAI-flavored (the list is the OpenAI list shape).
pub async fn list_models(State(state): State<EndpointState>) -> Result<Json<Value>, EndpointError> {
    let aliases = state.alias_registry.list_aliases().await.map_err(|e| {
        tracing::warn!(error = %e, "/v1/models: alias registry read failed");
        EndpointError::internal(ApiFlavor::OpenAiCompatible, "alias registry read failed")
    })?;
    let pools = state
        .pool_registry
        .list_routable_pools(PoolFilter::default())
        .await
        .map_err(|e| {
            tracing::warn!(error = %e, "/v1/models: pool registry read failed");
            EndpointError::internal(ApiFlavor::OpenAiCompatible, "pool registry read failed")
        })?;

    let alias_names: Vec<String> = aliases.into_iter().map(|a| a.name).collect();
    let mut model_ids: Vec<String> = pools.into_iter().map(|p| p.model_variant_id).collect();
    // byzantion/4.3: the fleet union (ADR 0018 — native `model_variant_id`
    // strings verbatim, deduplicated by exact string in `models_list_body`'s
    // first-occurrence pass). `Some` IFF `use_fleet_inference`; `None` keeps
    // the body byte-identical to the single-node one. An absent peer's
    // models still list — routing explains with the `PeerUnreachable`
    // near-miss; the listing doesn't pre-hide.
    if let Some(fleet) = &state.fleet_view {
        for slice in fleet.read(time::OffsetDateTime::now_utc()) {
            model_ids.extend(slice.pools.into_iter().map(|p| p.model_variant_id));
        }
    }
    Ok(Json(models_list_body(&alias_names, &model_ids)))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ids(body: &Value) -> Vec<String> {
        body["data"]
            .as_array()
            .unwrap()
            .iter()
            .map(|m| m["id"].as_str().unwrap().to_string())
            .collect()
    }

    #[test]
    fn aliases_come_before_models() {
        let body = models_list_body(
            &["proxenos/small".into(), "proxenos/large".into()],
            &["llama-3.1-8b".into(), "qwen2.5-7b".into()],
        );
        assert_eq!(body["object"], "list");
        assert_eq!(
            ids(&body),
            vec![
                "proxenos/small",
                "proxenos/large",
                "llama-3.1-8b",
                "qwen2.5-7b"
            ]
        );
    }

    #[test]
    fn duplicate_model_ids_are_deduped() {
        // Two pools serving the same variant collapse to one entry.
        let body = models_list_body(
            &["proxenos/small".into()],
            &["llama-3.1-8b".into(), "llama-3.1-8b".into()],
        );
        assert_eq!(ids(&body), vec!["proxenos/small", "llama-3.1-8b"]);
    }

    #[test]
    fn empty_registry_lists_aliases_only() {
        let body = models_list_body(&["proxenos/small".into()], &[]);
        assert_eq!(ids(&body), vec!["proxenos/small"]);
        let m = &body["data"][0];
        assert_eq!(m["object"], "model");
        assert_eq!(m["owned_by"], "proxenos");
    }
}
