// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Dustin Douglas

//! The owned registry snapshot the engine decides over (v1.0/phase-6 milestone
//! 6.2).
//!
//! [`crate::decide`] takes no `&dyn` registry and makes no I/O — the kernel
//! (6.3) reads the pool registry and the alias registry once, packs the result
//! into a [`RegistrySnapshot`], and hands it in. Owning the snapshot (rather
//! than borrowing a live query handle) is the deliberate simplicity choice the
//! PRD leaned toward: there are tens of pools, a decision is cheap, and a frozen
//! view makes the engine a pure, fully unit-testable function.

use std::collections::{BTreeMap, HashMap};

use proxenos_pools::{BackendInstance, CapabilityClass, Pool};
use proxenos_types::BackendInstanceId;

use crate::types::RouteAlias;

/// A frozen view of everything [`crate::decide`] reads: the routable pools, the
/// backends they sit on (for sovereignty / paging / concurrency), the
/// per-model class overrides, and the route aliases.
///
/// Built by the kernel from `list_routable_pools` + `list_backends` +
/// `get_class_override` + the alias registry; built synthetically by the 6.2
/// scenario tests. The pools are assumed already routable (enabled on a
/// reachable backend) — the engine does not re-apply that filter.
///
/// Backends are keyed by id in a [`HashMap`] (the id newtypes are `Hash` but
/// not `Ord`); the engine only ever does point lookups on it, so its iteration
/// order never affects a decision — final ordering is an explicit sort in the
/// engine.
#[derive(Debug, Clone)]
pub struct RegistrySnapshot {
    /// The routable pools (the `list_routable_pools` result).
    pub pools: Vec<Pool>,
    /// The backends those pools sit on, keyed by [`BackendInstanceId`].
    pub backends: HashMap<BackendInstanceId, BackendInstance>,
    /// Operator class overrides, keyed by `model_variant_id`. Absent ⇒ the
    /// model's class derives from facts (or is unclassified).
    pub class_overrides: BTreeMap<String, CapabilityClass>,
    /// The route aliases, name-keyed (what [`crate::resolve`] consumes).
    pub aliases: BTreeMap<String, RouteAlias>,
}

impl RegistrySnapshot {
    /// Construct a snapshot from its parts.
    pub fn new(
        pools: Vec<Pool>,
        backends: HashMap<BackendInstanceId, BackendInstance>,
        class_overrides: BTreeMap<String, CapabilityClass>,
        aliases: BTreeMap<String, RouteAlias>,
    ) -> Self {
        Self {
            pools,
            backends,
            class_overrides,
            aliases,
        }
    }

    /// The backend a pool sits on, if present in the snapshot. A pool whose
    /// backend is absent cannot be reasoned about (sovereignty / headroom are
    /// unknown) and the engine drops it from consideration.
    pub fn backend_for(&self, pool: &Pool) -> Option<&BackendInstance> {
        self.backends.get(&pool.backend_instance)
    }
}
