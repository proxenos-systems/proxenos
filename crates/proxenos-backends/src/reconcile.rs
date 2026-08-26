// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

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
//! - **credential failure** (v1.0/phase-5): a backend's [`crate::Secret`] cannot
//!   be resolved (missing / revoked / store fault), or the provider keeps
//!   returning `401` after a re-resolution. Treated exactly like a probe `Err` —
//!   Unreachable + fresh stamp + a distinguishing log — never an abort and never
//!   a new reachability state.
//! - **`reachable: false`** (a clean down): record the (Unreachable) probe and
//!   leave the pools — *down-backend no-churn*. A transient outage must not wipe
//!   a backend's pools; only the routability gate (reachable AND enabled) stops
//!   them being served.
//! - **`reachable: true`**: apply the backend's `model_filter` (prefix match,
//!   v1.0/phase-5; the adapter stays filter-unaware), upsert each surviving
//!   pool, then remove any pool the backend no longer serves (`remove_pool`,
//!   reason `probe_unserved`). A filtered-out model is indistinguishable from a
//!   vanished one, so narrowing the filter removes existing pools on the next
//!   pass (documented behavior).
//!
//! ## Credentials (v1.0/phase-5)
//!
//! A hosted backend carries a `credential` id. The reconcile resolves it through
//! the daemon-internal [`CredentialResolver`] BEFORE probing and hands the
//! adapter the plaintext borrow; on an [`AdapterError::Unauthorized`] (HTTP 401)
//! it invalidates the cache, re-resolves once, and retries the probe — a rotated
//! key self-heals within one pass. The secret lives only in the resolver's
//! `Zeroizing` cache and the short borrow into `probe`; it never reaches a log,
//! error, or audit payload.
//!
//! A registry/DB error for a single backend is logged and counted, and the pass
//! continues; only an initial `list_backends` / `list_pools` failure (no
//! per-backend work is possible without them) propagates as `Err`.

use crate::{AdapterError, BackendAdapter, DiscoveredPool};
use proxenos_credentials::{CredentialResolver, ResolveConsumer};
use proxenos_pools::{
    BackendInstance, BackendInstanceId, Pool, PoolError, PoolRegistry, ProbedPool,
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
    resolver: &CredentialResolver,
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
            reconcile_one_backend(registry, adapters, resolver, backend, existing, &mut report)
                .await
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
    resolver: &CredentialResolver,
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
            // `backend_kind_str`, never `{:?}`: the same value goes lowercase
            // onto the pool proto and the endpoint's `provider` field.
            kind = %proxenos_pools::types::backend_kind_str(backend.kind),
            "pool reconcile: no adapter for backend kind; skipping"
        );
        report.backends_skipped += 1;
        return Ok(());
    };

    // Resolve the backend's credential (if any) before probing. A resolution
    // failure (missing / revoked / store fault) IS a probe failure: Unreachable
    // + fresh stamp + a distinguishing log, never an abort. `None` = keyless.
    let secret = match &backend.credential {
        None => None,
        Some(id) => match resolver.resolve(*id, &probe_consumer(backend)).await {
            Ok(secret) => Some(secret),
            Err(e) => {
                tracing::warn!(
                    backend_id = %backend.id.0,
                    error = %e,
                    "pool reconcile: credential resolution failed; marking unreachable (credential)"
                );
                registry
                    .record_backend_probe(&backend.id, false, None, None)
                    .await?;
                report.backends_unreachable += 1;
                return Ok(());
            }
        },
    };

    let mut result = match adapter.probe(&backend.endpoint_url, secret.as_ref()).await {
        Ok(result) => result,
        // A rejected credential (HTTP 401): invalidate the cache, re-resolve
        // once, and retry the probe. A rotated key self-heals within one pass;
        // a still-failing key is a credential failure (handled below).
        Err(AdapterError::Unauthorized { .. }) if backend.credential.is_some() => {
            let id = backend
                .credential
                .expect("credential present in the Unauthorized arm");
            resolver.invalidate(id);
            let fresh = match resolver.resolve(id, &probe_consumer(backend)).await {
                Ok(fresh) => fresh,
                Err(e) => {
                    tracing::warn!(
                        backend_id = %backend.id.0,
                        error = %e,
                        "pool reconcile: credential re-resolution failed after 401; \
                         marking unreachable (credential)"
                    );
                    registry
                        .record_backend_probe(&backend.id, false, None, None)
                        .await?;
                    report.backends_unreachable += 1;
                    return Ok(());
                }
            };
            match adapter.probe(&backend.endpoint_url, Some(&fresh)).await {
                Ok(result) => result,
                Err(e) => {
                    tracing::warn!(
                        backend_id = %backend.id.0,
                        endpoint = %backend.endpoint_url,
                        error = %e,
                        "pool reconcile: backend still rejecting credential after re-resolve; \
                         marking unreachable (credential)"
                    );
                    registry
                        .record_backend_probe(&backend.id, false, None, None)
                        .await?;
                    report.backends_unreachable += 1;
                    return Ok(());
                }
            }
        }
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
            result.backend_version.take(),
            result.observed_memory_ceiling_bytes.take(),
        )
        .await?;

    if !result.reachable {
        // Down-backend no-churn: leave the pools; the routability gate stops
        // them being served.
        report.backends_unreachable += 1;
        return Ok(());
    }
    report.backends_reachable += 1;

    // Apply the backend's model_filter (v1.0/phase-5, prefix match against
    // model_variant_id) before upsert — the adapter stays filter-unaware. A
    // filtered-out model is then indistinguishable from a vanished one, so the
    // removal loop below drops any existing pool the filter newly excludes.
    if !backend.model_filter.is_empty() {
        result.pools.retain(|p| {
            backend
                .model_filter
                .iter()
                .any(|prefix| p.model_variant_id.starts_with(prefix.as_str()))
        });
    }

    // Upsert every surviving pool, tracking the served `(model, serving)` keys
    // so we can remove the ones that vanished from (or were filtered out of) the
    // backend.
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

/// The audit consumer for a backend-probe credential resolution — carries the
/// backend instance id as the `credential.resolved` context.
fn probe_consumer(backend: &BackendInstance) -> ResolveConsumer {
    ResolveConsumer::BackendProbe {
        backend_id: backend.id.0.to_string(),
    }
}

/// Lift a [`DiscoveredPool`] to a [`ProbedPool`] — the reconcile supplies the
/// backend id. The cost vector comes straight from the adapter: zeros for local
/// (oMLX) and Anthropic, probe-derived pricing for OpenRouter (v1.0/phase-5).
fn to_probed(backend: &BackendInstance, discovered: &DiscoveredPool) -> ProbedPool {
    ProbedPool {
        backend_instance: backend.id,
        model_variant_id: discovered.model_variant_id.clone(),
        serving_variant: discovered.serving_variant.clone(),
        model_facts: discovered.model_facts.clone(),
        acceleration: discovered.acceleration.clone(),
        cost_vector: discovered.cost_vector,
        residency: discovered.residency,
        effective_throughput: discovered.effective_throughput,
    }
}
