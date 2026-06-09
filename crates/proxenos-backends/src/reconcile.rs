// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Dustin Douglas

//! The pool-registry reconcile (v1.0/phase-2 milestone 2.4).
//!
//! [`reconcile_pools`] is one pass of the keep-the-registry-current loop: probe
//! every registered backend through its [`BackendAdapter`] and apply the result
//! to the [`PoolRegistry`]. It is a plain function over a registry handle + a
//! slice of adapters — the daemon owns the interval / spawn / shutdown wiring
//! (the `tokio::interval`'s immediate first tick doubles as the startup probe),
//! so this is unit-testable against a tempdir registry + a scripted adapter.
//!
//! ## Failure isolation
//!
//! Each backend is reconciled independently; one backend's failure never aborts
//! the pass:
//! - **probe `Err`** (a fault the adapter could not parse — not a clean down):
//!   log it, then mark the backend Unreachable via
//!   `record_backend_probe(_, false, None, None)` and leave its pools intact.
//!   Routing the `Err` through the same write path guarantees a fresh
//!   `last_probed_at` even on failure, and `None` args keep the last-known
//!   version/ceiling.
//! - **`reachable: false`** (a clean down): record the (Unreachable) probe and
//!   leave the pools — *down-backend no-churn*. A transient outage must not wipe
//!   a backend's pools; only the routability gate (reachable AND enabled) stops
//!   them being served.
//! - **`reachable: true`**: upsert each discovered pool, then remove any pool
//!   the backend no longer serves (`remove_pool`, reason `probe_unserved`).
//!
//! A registry/DB error for a single backend is logged and counted, and the pass
//! continues; only an initial `list_backends` / `list_pools` failure (no
//! per-backend work is possible without them) propagates as `Err`.

use crate::{BackendAdapter, DiscoveredPool};
use proxenos_pools::{
    BackendInstance, BackendInstanceId, CostVector, Pool, PoolError, PoolRegistry, ProbedPool,
};
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

/// Counts from one [`reconcile_pools`] pass, for the daemon's log line.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct ReconcileReport {
    /// Backends seen this pass.
    pub backends_probed: usize,
    /// …of which answered reachable.
    pub backends_reachable: usize,
    /// …of which were unreachable (a clean down or a probe `Err`).
    pub backends_unreachable: usize,
    /// …skipped for lack of an adapter for their kind.
    pub backends_skipped: usize,
    /// Backends whose pass hit a registry/DB error (logged, isolated).
    pub backend_errors: usize,
    /// Pools upserted (insert or refresh) across all reachable backends.
    pub pools_upserted: usize,
    /// Pools removed because their backend no longer serves the model.
    pub pools_removed: usize,
}

/// Reconcile every registered backend once. See the module docs for the failure
/// model. Returns the per-pass [`ReconcileReport`]; only an initial registry
/// read failure (the backend / pool lists) propagates as `Err`.
pub async fn reconcile_pools(
    registry: &Arc<dyn PoolRegistry>,
    adapters: &[Box<dyn BackendAdapter>],
) -> Result<ReconcileReport, PoolError> {
    let backends = registry.list_backends().await?;
    // One grouped snapshot of every pool (incl. disabled — a vanished model is
    // removed regardless of the operator enable flag), keyed by backend, so the
    // vanished-model diff stays two queries, not N+1.
    let mut pools_by_backend: HashMap<BackendInstanceId, Vec<Pool>> = HashMap::new();
    for pool in registry.list_pools(true).await? {
        pools_by_backend
            .entry(pool.backend_instance)
            .or_default()
            .push(pool);
    }

    let mut report = ReconcileReport::default();
    for backend in &backends {
        report.backends_probed += 1;
        let existing = pools_by_backend
            .get(&backend.id)
            .map(Vec::as_slice)
            .unwrap_or(&[]);
        if let Err(e) =
            reconcile_one_backend(registry, adapters, backend, existing, &mut report).await
        {
            tracing::warn!(
                backend_id = %backend.id.0,
                error = %e,
                "pool reconcile: backend pass failed (isolated; continuing)"
            );
            report.backend_errors += 1;
        }
    }
    Ok(report)
}

/// Reconcile a single backend. Adapter (network / parse) faults are handled here
/// and do NOT return `Err`; only registry/DB errors propagate (caught + counted
/// by the caller).
async fn reconcile_one_backend(
    registry: &Arc<dyn PoolRegistry>,
    adapters: &[Box<dyn BackendAdapter>],
    backend: &BackendInstance,
    existing: &[Pool],
    report: &mut ReconcileReport,
) -> Result<(), PoolError> {
    let Some(adapter) = adapters.iter().find(|a| a.kind() == backend.kind) else {
        // No adapter for this kind (e.g. a vLLM backend in a v1 build that only
        // ships the oMLX adapter). Leave the backend untouched — we cannot probe
        // it, so we must not assert anything about it.
        tracing::debug!(
            backend_id = %backend.id.0,
            kind = ?backend.kind,
            "pool reconcile: no adapter for backend kind; skipping"
        );
        report.backends_skipped += 1;
        return Ok(());
    };

    let result = match adapter.probe(&backend.endpoint_url).await {
        Ok(result) => result,
        Err(e) => {
            // A fault the adapter could not parse (NOT a clean down). Mark
            // Unreachable through the same write path so `last_probed_at` is
            // freshly stamped (None args keep the last-known version/ceiling),
            // and leave the pools intact.
            tracing::warn!(
                backend_id = %backend.id.0,
                endpoint = %backend.endpoint_url,
                error = %e,
                "pool reconcile: probe failed; marking unreachable"
            );
            registry
                .record_backend_probe(&backend.id, false, None, None)
                .await?;
            report.backends_unreachable += 1;
            return Ok(());
        }
    };

    // Record the probe (the impl audits a reachability transition; version +
    // ceiling are written when observed; the timestamp is always refreshed).
    registry
        .record_backend_probe(
            &backend.id,
            result.reachable,
            result.backend_version,
            result.observed_memory_ceiling_bytes,
        )
        .await?;

    if !result.reachable {
        // Down-backend no-churn: leave the pools; the routability gate stops
        // them being served.
        report.backends_unreachable += 1;
        return Ok(());
    }
    report.backends_reachable += 1;

    // Upsert every discovered pool, tracking the served `(model, serving)` keys
    // so we can remove the ones that vanished from the backend.
    let mut served: HashSet<(&str, Option<&str>)> = HashSet::new();
    for discovered in &result.pools {
        served.insert((
            discovered.model_variant_id.as_str(),
            discovered.serving_variant.as_deref(),
        ));
        registry
            .upsert_pool_from_probe(to_probed(backend, discovered))
            .await?;
        report.pools_upserted += 1;
    }
    for pool in existing {
        let key = (
            pool.model_variant_id.as_str(),
            pool.serving_variant.as_deref(),
        );
        if !served.contains(&key) {
            registry.remove_pool(&pool.id).await?;
            report.pools_removed += 1;
        }
    }
    Ok(())
}

/// Lift a [`DiscoveredPool`] to a [`ProbedPool`] — the reconcile supplies the
/// backend id and the cost vector the adapter omits. v1 backends are all local
/// (oMLX), so the cost is free; v1.0/phase-5 hosted pricing will source the cost
/// vector from the adapter / backend config.
fn to_probed(backend: &BackendInstance, discovered: &DiscoveredPool) -> ProbedPool {
    ProbedPool {
        backend_instance: backend.id,
        model_variant_id: discovered.model_variant_id.clone(),
        serving_variant: discovered.serving_variant.clone(),
        model_facts: discovered.model_facts.clone(),
        acceleration: discovered.acceleration.clone(),
        cost_vector: CostVector {
            input_usd_per_mtok: 0.0,
            output_usd_per_mtok: 0.0,
            free_tier_quota_tok: None,
        },
        residency: discovered.residency,
        effective_throughput: discovered.effective_throughput,
    }
}
