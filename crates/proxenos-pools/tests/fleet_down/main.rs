// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! The fleet view's down set (future/0194): a table of its transitions and a
//! property twin over random pull sequences. One binary for both (the macOS
//! test-binary count), each in its conventionally named module.

mod fleet_down_proptest;
mod fleet_down_table;

use std::str::FromStr;

use proxenos_pools::{
    Acceleration, BackendInstanceId, BackendKind, CostVector, CrossNodeBackendView, ModelFacts,
    NodeId, PagingPolicy, Pool, PoolId, Reachability, Residency, SovereigntyClass,
    TrustClassIsolation,
};
use time::OffsetDateTime;

pub const POLL: std::time::Duration = std::time::Duration::from_secs(30);

pub fn bid(n: u8) -> BackendInstanceId {
    BackendInstanceId::from_str(&format!("00000000-0000-4000-8000-0000000000{n:02x}")).unwrap()
}

/// Each backend lives on its own node, so a [`proxenos_pools::DownEntry`]'s
/// `node` names the backend it came from.
pub fn node(backend: u8) -> NodeId {
    NodeId::from_str(&format!("node-{backend}")).unwrap()
}

pub fn view(backend: u8, reachability: Reachability) -> CrossNodeBackendView {
    CrossNodeBackendView {
        id: bid(backend),
        node: node(backend),
        kind: BackendKind::Vllm,
        paging_policy: PagingPolicy::Pinned,
        sovereignty_default: SovereigntyClass::Local,
        trust_class_isolation: TrustClassIsolation::Shared,
        reachability,
        concurrency_budget: 0,
    }
}

pub fn pool(backend: u8, model: &str) -> Pool {
    // The pool id is derived from (backend, model) so a re-listed pool keeps
    // its id, as a probe's upsert does.
    let m = model
        .bytes()
        .fold(0u8, |a, b| a.wrapping_mul(31).wrapping_add(b));
    Pool {
        id: PoolId::from_str(&format!(
            "00000000-0000-4000-8000-00000001{backend:02x}{m:02x}"
        ))
        .unwrap(),
        backend_instance: bid(backend),
        node: node(backend),
        model_variant_id: model.to_string(),
        serving_variant: None,
        model_facts: ModelFacts {
            total_params: None,
            active_params: None,
            context_window: Some(32_768),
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
        cost_vector: CostVector {
            input_usd_per_mtok: 0.0,
            output_usd_per_mtok: 0.0,
            free_tier_quota_tok: None,
        },
        residency: Residency::Resident,
        effective_throughput: None,
        enabled: true,
        last_probed_at: None,
    }
}

pub fn t(unix: i64) -> OffsetDateTime {
    OffsetDateTime::from_unix_timestamp(unix).unwrap()
}
