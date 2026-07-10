// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! [`CredentialResolver`] — the daemon-internal resolve-and-cache layer
//! over [`Broker::resolve_for_daemon`] (v1.0/phase-5 milestone 5.2).
//!
//! The backend probe needs a credential's plaintext every pass (30 s
//! default); reading the OS keychain — and emitting a
//! `credential.resolved` audit event — at that cadence would be a
//! drumbeat with no forensic value. The resolver caches the *backend
//! read* (the actual store egress) and re-validates the cheap part on
//! every call:
//!
//! - **Metadata is re-checked on every [`CredentialResolver::resolve`],
//!   cache hits included** (the `use_handle` re-validate-every-call
//!   philosophy): a revoked or deleted credential fails on the *next
//!   resolve* — a cached entry never outlives the credential's
//!   validity.
//! - **`credential.resolved` is emitted per resolution** — per actual
//!   store egress (a cache miss), not per probe pass and not per cache
//!   hit (a hit reads daemon memory; plaintext did not leave the
//!   store).
//! - **Rotation is id-stable** (`Broker::rotate` swaps the backend
//!   bytes under the same reference, metadata untouched), so
//!   [`CredentialResolver::invalidate`] + re-resolve returns the new
//!   bytes. The probe's API-401 handler drives eviction (v1.0/5.3); a
//!   rotated-but-still-cached secret self-heals within one probe pass.
//!
//! # Plaintext rules (normative, v1.0/phase-5)
//!
//! Secrets live only in the cache's [`Secret`] values (`Zeroizing`:
//! wiped on drop, including resolver drop at daemon shutdown) and
//! short-lived call-site clones (each zeroizing on its own drop).
//! Never in logs, error values, audit payloads, or panic messages —
//! the audit payload carries ids and discriminants only.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard};

use proxenos_types::CredentialId;

use crate::broker::Broker;
use crate::error::CredentialError;
use crate::secret::Secret;

/// The daemon-internal consumer on whose behalf a resolution runs.
/// Carried into the `credential.resolved` audit payload as an
/// append-only discriminant (`CREDENTIAL_RESOLVE_CONSUMERS` in
/// `proxenos-audit`) plus a consumer-specific context string.
#[derive(Debug, Clone)]
#[non_exhaustive]
pub enum ResolveConsumer {
    /// The pool-registry backend probe (v1.0/phase-5).
    BackendProbe {
        /// The probed `BackendInstanceId`, carried as the audit
        /// `context`.
        backend_id: String,
    },
    /// The operator-triggered pool calibration / bench (v1.0/6.4). Distinct
    /// from [`ResolveConsumer::BackendProbe`] so the `credential.resolved`
    /// audit honestly attributes the egress to the manage-gated `calibrate_pool`
    /// RPC rather than the periodic probe. Resolves only the backend's own
    /// bind-time `BackendConfig.credential` (no caller-supplied id), so the
    /// bind-time authority model holds (see `invariants.md`, the
    /// `resolve_for_daemon` rule).
    PoolCalibrate {
        /// The `BackendInstanceId` whose credential is resolved to reach its
        /// admin bench surface, carried as the audit `context`.
        backend_id: String,
    },
    /// The v1.0/7.2 inference endpoint forwarding a request to a selected
    /// backend. Distinct from the probe/calibrate consumers so the
    /// `credential.resolved` audit attributes the egress to live dispatch.
    /// Resolves only the selected backend's own bind-time
    /// `BackendConfig.credential` (no caller-supplied id; the client's key dies
    /// at ingress), so the bind-time authority model holds.
    EndpointDispatch {
        /// The selected `BackendInstanceId` whose credential is attached to the
        /// forwarded request, carried as the audit `context`.
        backend_id: String,
    },
    /// The byzantion/4.3 mesh serving path forwarding a peer's inference
    /// request to a local backend. Distinct from
    /// [`ResolveConsumer::EndpointDispatch`] so a mesh-origin backend
    /// resolve is forensically distinguishable from a host-listener one
    /// (phase-4 ledger entry 5). Same bind-time authority model: only the
    /// selected backend's own `BackendConfig.credential` resolves — no
    /// peer credential ever crosses the mesh.
    MeshDispatch {
        /// The selected `BackendInstanceId` whose credential is attached to
        /// the forwarded request, carried as the audit `context`.
        backend_id: String,
    },
}

impl ResolveConsumer {
    /// The append-only `consumer` discriminant for the audit payload.
    pub fn consumer_str(&self) -> &'static str {
        match self {
            ResolveConsumer::BackendProbe { .. } => "backend_probe",
            ResolveConsumer::PoolCalibrate { .. } => "pool_calibrate",
            ResolveConsumer::EndpointDispatch { .. } => "endpoint_dispatch",
            ResolveConsumer::MeshDispatch { .. } => "mesh_dispatch",
        }
    }

    /// The consumer-specific audit `context` (the backend instance id for both
    /// the probe and the calibrate consumers). `None` encodes as the empty
    /// string.
    pub fn context(&self) -> Option<String> {
        match self {
            ResolveConsumer::BackendProbe { backend_id }
            | ResolveConsumer::PoolCalibrate { backend_id }
            | ResolveConsumer::EndpointDispatch { backend_id }
            | ResolveConsumer::MeshDispatch { backend_id } => Some(backend_id.clone()),
        }
    }
}

/// Resolve-and-cache layer over [`Broker::resolve_for_daemon`]. See the
/// module docs for the cache / audit / re-validation semantics.
pub struct CredentialResolver {
    broker: Arc<dyn Broker>,
    cache: Mutex<HashMap<CredentialId, Secret>>,
}

impl std::fmt::Debug for CredentialResolver {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        // Entry count only — never cache contents.
        let entries = self.cache.lock().map(|c| c.len()).unwrap_or(0);
        f.debug_struct("CredentialResolver")
            .field("cached_entries", &entries)
            .finish_non_exhaustive()
    }
}

impl CredentialResolver {
    /// Construct a resolver over the daemon's broker.
    pub fn new(broker: Arc<dyn Broker>) -> Self {
        Self {
            broker,
            cache: Mutex::new(HashMap::new()),
        }
    }

    /// Resolve `id` for `consumer`.
    ///
    /// Every call re-validates the credential's metadata through the
    /// broker (missing → [`CredentialError::NotFound`]; revoked →
    /// [`CredentialError::Revoked`]; both evict any cached entry). On a
    /// cache hit the cached [`Secret`] is cloned — no store egress, no
    /// audit. On a miss the broker reads the storage backend and emits
    /// `credential.resolved` before the secret is returned or cached.
    pub async fn resolve(
        &self,
        id: CredentialId,
        consumer: &ResolveConsumer,
    ) -> Result<Secret, CredentialError> {
        let meta = match self.broker.get_metadata(id).await? {
            Some(m) => m,
            None => {
                self.invalidate(id);
                return Err(CredentialError::NotFound);
            }
        };
        if meta.revoked_at.is_some() {
            self.invalidate(id);
            return Err(CredentialError::Revoked);
        }

        if let Some(hit) = self.lock_cache().get(&id).cloned() {
            return Ok(hit);
        }

        // Miss: the broker reads the backend and audits the egress.
        // Two concurrent misses race to two broker reads — two audit
        // entries (honest: plaintext left the store twice) and a
        // last-write-wins insert of identical bytes; benign.
        let secret = self.broker.resolve_for_daemon(id, consumer).await?;
        self.lock_cache().insert(id, secret.clone());
        Ok(secret)
    }

    /// Evict `id` from the cache, so the next [`Self::resolve`]
    /// re-reads the store — picking up a rotation. The probe's API-401
    /// handler calls this (v1.0/5.3). The evicted [`Secret`] zeroizes
    /// on drop.
    pub fn invalidate(&self, id: CredentialId) {
        self.lock_cache().remove(&id);
    }

    fn lock_cache(&self) -> MutexGuard<'_, HashMap<CredentialId, Secret>> {
        // A poisoned mutex means a panic mid-insert/remove on a plain
        // HashMap; the map is still structurally sound, and continuing
        // beats wedging every future probe pass.
        self.cache.lock().unwrap_or_else(|p| p.into_inner())
    }
}
