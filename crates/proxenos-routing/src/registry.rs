// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! The [`RouteAliasRegistry`] trait — the durable surface for the
//! operator-editable route-alias table (v1.0/phase-6 milestone 6.1).
//!
//! Like the pool registry, this is **global system infrastructure**, not
//! per-user state: there is no owner-scoping, and 6.3's kernel dispatch gates
//! every RPC on `PoolManage` (routing is pool-registry-adjacent — it needs no
//! new grant). The trait is capability-unaware here: the mutating methods take
//! an `actor: SessionId` solely for audit attribution (the `set_class_override`
//! precedent). The impl lives in [`crate::registry_impl`].

use crate::error::RoutingError;
use crate::types::RouteAlias;
use async_trait::async_trait;
use proxenos_types::SessionId;

/// The route-alias registry: create / update / remove / read the named routing
/// targets, plus seed the defaults.
#[async_trait]
pub trait RouteAliasRegistry: Send + Sync {
    /// Create or update an alias (the operator-upsert path). Validates the
    /// alias, writes it, then emits `route.alias_set` attributed to `actor`.
    async fn set_alias(&self, alias: RouteAlias, actor: SessionId) -> Result<(), RoutingError>;

    /// Remove an alias by name. Emits `route.alias_removed` (attributed to
    /// `actor`) iff a row existed; returns whether it existed (removing an
    /// absent alias is not an error — idempotent).
    async fn remove_alias(&self, name: &str, actor: SessionId) -> Result<bool, RoutingError>;

    /// Fetch one alias by name. `None` if no row exists.
    async fn get_alias(&self, name: &str) -> Result<Option<RouteAlias>, RoutingError>;

    /// All aliases, name-ordered (deterministic).
    async fn list_aliases(&self) -> Result<Vec<RouteAlias>, RoutingError>;

    /// Seed the default `proxenos/{small,mid,large,frontier}` class aliases,
    /// idempotently (insert-if-absent — re-seeding never clobbers an operator's
    /// edit). Returns the number actually inserted. **Not audited**: seeding is
    /// a system-startup action, not an operator mutation (the recipe-seed
    /// precedent). The daemon-side sentinel gate lands in 6.3.
    async fn seed_default_aliases(&self) -> Result<u32, RoutingError>;
}
