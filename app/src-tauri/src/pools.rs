// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! Pool/backend status commands (v1.0/8.4) — thin wrappers over the
//! pool-registry RPCs (tags 72/74/77/78/79), projected to the pane
//! DTOs.
//!
//! Wire protos are mapped through the canonical `proxenos-pools` codec
//! (decode round-trip into the domain types) so the discriminant
//! strings and the Option/sentinel normalization have exactly one
//! implementation; the effective class comes from
//! `proxenos_routing::derive_class` (override ▸ facts ▸ unclassified),
//! never re-derived here. The oMLX deep-link affordances (tenet 1:
//! never manage the engine — link out) live here too: detection is a
//! filesystem fact, opening is `open -a`.

use crate::daemon::DaemonState;
use crate::types::{AppError, BackendView, CostView, PoolView, ThroughputView};
use prost::Message;
use proxenos_pools::types::{backend_kind_str, capability_class_str, paging_policy_str};
use proxenos_pools::types::{reachability_str, residency_str};
use proxenos_pools::{CapabilityClass, Pool};
use proxenos_proto::ipc as proto;
use std::collections::HashMap;
use std::path::PathBuf;

fn backend_view(p: &proxenos_proto::pools::BackendInstanceProto) -> Result<BackendView, AppError> {
    // Round-trip through the canonical codec: the daemon encoded this
    // proto from the domain type, so decoding back is lossless and
    // gives us the crate's own discriminant strings + sentinel
    // normalization (empty string -> None) for free.
    let b = proxenos_pools::codec::decode_backend_instance(&p.encode_to_vec())
        .map_err(|e| AppError::local("io", format!("decode backend descriptor: {e}")))?;
    Ok(BackendView {
        id: b.id.to_string(),
        kind: backend_kind_str(b.kind).to_string(),
        paging_policy: paging_policy_str(b.paging_policy).to_string(),
        endpoint_url: b.endpoint_url,
        reachability: reachability_str(b.reachability).to_string(),
        backend_version: b.backend_version,
        last_probed_at: b.last_probed_at,
        model_filter: b.model_filter,
        memory_ceiling_bytes: b.memory_ceiling_bytes,
    })
}

fn pool_view(domain: Pool, class: Option<CapabilityClass>, class_overridden: bool) -> PoolView {
    let cost = (domain.cost_vector.input_usd_per_mtok != 0.0
        || domain.cost_vector.output_usd_per_mtok != 0.0)
        .then_some(CostView {
            input_usd_per_mtok: domain.cost_vector.input_usd_per_mtok,
            output_usd_per_mtok: domain.cost_vector.output_usd_per_mtok,
        });
    PoolView {
        id: domain.id.to_string(),
        backend_instance: domain.backend_instance.to_string(),
        model_variant_id: domain.model_variant_id,
        serving_variant: domain.serving_variant,
        class: class.map(|c| capability_class_str(c).to_string()),
        class_overridden,
        residency: residency_str(domain.residency).to_string(),
        effective_throughput: domain.effective_throughput.map(|t| ThroughputView {
            tok_per_s: t.tok_per_s,
            measured_at_concurrency: t.measured_at_concurrency,
        }),
        enabled: domain.enabled,
        last_probed_at: domain.last_probed_at,
        context_window: domain.model_facts.context_window,
        cost,
        size_bytes: domain.model_facts.size_bytes,
    }
}

/// List registered backends with their advisory liveness facts.
#[tauri::command]
pub async fn backends_list(
    state: tauri::State<'_, DaemonState>,
) -> Result<Vec<BackendView>, AppError> {
    let mut slot = state.session.lock().await;
    let session = slot
        .as_mut()
        .ok_or_else(|| AppError::local("disconnected", "not connected to a daemon"))?;
    let capability_id = session.session_cap("pool_manage").await?;
    let resp = session
        .round_trip(proto::client_frame::Body::ListBackends(
            proto::ListBackendsRequest { capability_id },
        ))
        .await?;
    let proto::server_frame::Body::ListBackends(resp) = resp else {
        return Err(AppError::local("io", "unexpected response to ListBackends"));
    };
    resp.backends.iter().map(backend_view).collect()
}

/// List all pools (disabled included — the pane shows the third axis,
/// it doesn't hide it), with the effective class joined in from the
/// override table.
#[tauri::command]
pub async fn pools_list(state: tauri::State<'_, DaemonState>) -> Result<Vec<PoolView>, AppError> {
    let mut slot = state.session.lock().await;
    let session = slot
        .as_mut()
        .ok_or_else(|| AppError::local("disconnected", "not connected to a daemon"))?;
    let capability_id = session.session_cap("pool_manage").await?;
    let resp = session
        .round_trip(proto::client_frame::Body::ListPools(
            proto::ListPoolsRequest {
                capability_id: capability_id.clone(),
                include_disabled: true,
            },
        ))
        .await?;
    let proto::server_frame::Body::ListPools(resp) = resp else {
        return Err(AppError::local("io", "unexpected response to ListPools"));
    };

    let pools: Vec<Pool> = resp
        .pools
        .iter()
        .map(|p| {
            proxenos_pools::codec::decode_pool(&p.encode_to_vec())
                .map_err(|e| AppError::local("io", format!("decode pool descriptor: {e}")))
        })
        .collect::<Result<_, _>>()?;

    // One override lookup per distinct model (the override table is
    // keyed by model_variant_id, not pool).
    let mut overrides: HashMap<String, Option<CapabilityClass>> = HashMap::new();
    for model in pools.iter().map(|p| p.model_variant_id.clone()) {
        if overrides.contains_key(&model) {
            continue;
        }
        let resp = session
            .round_trip(proto::client_frame::Body::GetClassOverride(
                proto::GetClassOverrideRequest {
                    capability_id: capability_id.clone(),
                    model_variant_id: model.clone(),
                },
            ))
            .await?;
        let proto::server_frame::Body::GetClassOverride(resp) = resp else {
            return Err(AppError::local(
                "io",
                "unexpected response to GetClassOverride",
            ));
        };
        let class = if resp.present {
            Some(
                proxenos_pools::codec::proto_to_capability_class(resp.class)
                    .map_err(|e| AppError::local("io", format!("decode class override: {e}")))?,
            )
        } else {
            None
        };
        overrides.insert(model, class);
    }

    Ok(pools
        .into_iter()
        .map(|domain| {
            let ov = overrides.get(&domain.model_variant_id).copied().flatten();
            let class = proxenos_routing::derive_class(ov, &domain.model_facts);
            pool_view(domain, class, ov.is_some())
        })
        .collect())
}

/// Enable or disable a pool (tag 77 — the operator axis).
#[tauri::command]
pub async fn pool_set_enablement(
    state: tauri::State<'_, DaemonState>,
    pool_id: String,
    enabled: bool,
) -> Result<(), AppError> {
    let mut slot = state.session.lock().await;
    let session = slot
        .as_mut()
        .ok_or_else(|| AppError::local("disconnected", "not connected to a daemon"))?;
    let capability_id = session.session_cap("pool_manage").await?;
    let resp = session
        .round_trip(proto::client_frame::Body::SetPoolEnablement(
            proto::SetPoolEnablementRequest {
                capability_id,
                pool_id,
                enabled,
            },
        ))
        .await?;
    let proto::server_frame::Body::SetPoolEnablement(_) = resp else {
        return Err(AppError::local(
            "io",
            "unexpected response to SetPoolEnablement",
        ));
    };
    Ok(())
}

/// Set or clear a model's class override (tags 79). `class` is one of
/// the four class discriminants, or `None` to clear (back to
/// facts-derived / unclassified).
#[tauri::command]
pub async fn class_override_set(
    state: tauri::State<'_, DaemonState>,
    model_variant_id: String,
    class: Option<String>,
) -> Result<(), AppError> {
    let (clear, class) = match class.as_deref() {
        None => (true, 0),
        Some(s) => {
            let c = match s {
                "small" => proxenos_proto::pools::CapabilityClassProto::CapabilityClassSmall,
                "mid" => proxenos_proto::pools::CapabilityClassProto::CapabilityClassMid,
                "large" => proxenos_proto::pools::CapabilityClassProto::CapabilityClassLarge,
                "frontier" => proxenos_proto::pools::CapabilityClassProto::CapabilityClassFrontier,
                other => {
                    return Err(AppError::local(
                        "io",
                        format!("unknown capability class {other:?}"),
                    ));
                }
            };
            (false, c as i32)
        }
    };
    let mut slot = state.session.lock().await;
    let session = slot
        .as_mut()
        .ok_or_else(|| AppError::local("disconnected", "not connected to a daemon"))?;
    let capability_id = session.session_cap("pool_manage").await?;
    let resp = session
        .round_trip(proto::client_frame::Body::SetClassOverride(
            proto::SetClassOverrideRequest {
                capability_id,
                model_variant_id,
                clear,
                class,
            },
        ))
        .await?;
    let proto::server_frame::Body::SetClassOverride(_) = resp else {
        return Err(AppError::local(
            "io",
            "unexpected response to SetClassOverride",
        ));
    };
    Ok(())
}

/// The standard install locations the deep-link checks. System then
/// per-user, the macOS convention.
fn omlx_app_paths() -> Vec<PathBuf> {
    let mut paths = vec![PathBuf::from("/Applications/oMLX.app")];
    if let Some(home) = std::env::var_os("HOME") {
        paths.push(PathBuf::from(home).join("Applications/oMLX.app"));
    }
    paths
}

/// Whether oMLX.app is installed (tenet 1: engine-shaped intent gets a
/// deep-link out, and the affordance only appears when there is
/// somewhere to link to).
#[tauri::command]
pub fn omlx_detect() -> bool {
    omlx_app_paths().iter().any(|p| p.exists())
}

/// Open oMLX.app — the "Manage in oMLX" deep-link.
#[tauri::command]
pub fn omlx_open() -> Result<(), AppError> {
    std::process::Command::new("open")
        .args(["-a", "oMLX"])
        .spawn()
        .map_err(|e| AppError::local("io", format!("open oMLX.app: {e}")))?;
    Ok(())
}

/// The host's physical memory in bytes (`sysctl hw.memsize`), or
/// `None` if it can't be read. Valid as every local backend's machine
/// total because v1.0 is single-node by construction (a backend's
/// `endpoint_url` never crosses a node boundary) — the memory view's
/// "reserved" segment is host total minus the backend's admission
/// ceiling.
#[tauri::command]
pub fn host_memory_total() -> Option<u64> {
    let out = std::process::Command::new("sysctl")
        .args(["-n", "hw.memsize"])
        .output()
        .ok()?;
    String::from_utf8(out.stdout)
        .ok()?
        .trim()
        .parse::<u64>()
        .ok()
        .filter(|&b| b > 0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use proxenos_pools::types::{Acceleration, CostVector, ModelFacts, Residency};
    use proxenos_pools::{BackendInstanceId, PoolId};

    fn pool(cost_vector: CostVector) -> Pool {
        Pool {
            id: "00000000-0000-4000-8000-000000000001"
                .parse::<PoolId>()
                .expect("pool id"),
            backend_instance: "00000000-0000-4000-8000-000000000002"
                .parse::<BackendInstanceId>()
                .expect("backend id"),
            node: "local".parse().expect("node id"),
            model_variant_id: "m".into(),
            serving_variant: None,
            model_facts: ModelFacts {
                total_params: None,
                active_params: None,
                context_window: Some(8192),
                modality: vec![],
                quantization: None,
                mtp_capable: false,
                family: None,
                size_bytes: None,
            },
            acceleration: Acceleration {
                mtp_active: false,
                draft_model: None,
            },
            cost_vector,
            residency: Residency::PagedOut,
            effective_throughput: None,
            enabled: true,
            last_probed_at: None,
        }
    }

    #[test]
    fn zero_cost_maps_to_none_not_zero_dollars() {
        let v = pool_view(
            pool(CostVector {
                input_usd_per_mtok: 0.0,
                output_usd_per_mtok: 0.0,
                free_tier_quota_tok: None,
            }),
            None,
            false,
        );
        assert!(v.cost.is_none(), "≈free local pool must not show a price");
    }

    #[test]
    fn nonzero_cost_is_carried() {
        let v = pool_view(
            pool(CostVector {
                input_usd_per_mtok: 0.25,
                output_usd_per_mtok: 1.25,
                free_tier_quota_tok: None,
            }),
            Some(CapabilityClass::Mid),
            true,
        );
        let cost = v.cost.expect("priced pool carries its cost");
        assert_eq!(cost.input_usd_per_mtok, 0.25);
        assert_eq!(cost.output_usd_per_mtok, 1.25);
        assert_eq!(v.class.as_deref(), Some("mid"));
        assert!(v.class_overridden);
    }
}
