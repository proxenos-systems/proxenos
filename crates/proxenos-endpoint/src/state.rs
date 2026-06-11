// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Dustin Douglas

//! The shared state every endpoint handler reads.

use std::sync::Arc;

use proxenos_pools::PoolRegistry;
use proxenos_routing::RouteAliasRegistry;

/// The shared state every endpoint handler reads (an `axum` `State`).
///
/// In v1.0/7.1 it holds exactly what `/v1/models` needs — the pool registry
/// (routable model ids) and the route-alias registry (the recommended alias
/// names). Later milestones extend it in place: 7.2 adds the router state,
/// credential resolver, audit log, backend adapters, and default routing preset
/// for live dispatch. Cheap to [`Clone`] (it is all `Arc` handles), as `axum`
/// `State` requires.
#[derive(Clone)]
pub struct EndpointState {
    /// Routable pools — the source of `/v1/models`' routable `model_variant_id`s.
    pub pool_registry: Arc<dyn PoolRegistry>,
    /// Route aliases — the recommended `/v1/models` names, listed first.
    pub alias_registry: Arc<dyn RouteAliasRegistry>,
}

impl EndpointState {
    /// Construct the 7.1 state from the two registry handles the daemon already
    /// holds (built from the kernel's fields).
    pub fn new(
        pool_registry: Arc<dyn PoolRegistry>,
        alias_registry: Arc<dyn RouteAliasRegistry>,
    ) -> Self {
        Self {
            pool_registry,
            alias_registry,
        }
    }
}
