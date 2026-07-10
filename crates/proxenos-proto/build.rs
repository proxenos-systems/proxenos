// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

fn main() {
    // Base protos: define their own types, no cross-package imports
    // outside this set. `sandbox_control.proto` (added in 4.4c-1)
    // joins this batch — its messages reference no other protos and
    // ship in their own `proxenos.sandbox_control.v1` package.
    let base_protos = &[
        "../../proto/audit_events.proto",
        "../../proto/capabilities.proto",
        "../../proto/sandbox_control.proto",
        // pools.proto (v1.0/phase-1): descriptor types in their own
        // `proxenos.pools.v1` package; references no other protos.
        "../../proto/pools.proto",
        // routing.proto (v1.0/phase-6): routing DESCRIPTOR types in their own
        // `proxenos.routing.v1` package; imports nothing (the dry-run request's
        // lone pools reference lives on its ipc.proto wrapper). The RPC
        // wrappers are in ipc.proto (the pools/recipes split).
        "../../proto/routing.proto",
        // hcs_helper.proto (v1.0/phase-12 M12.5b): the privileged HCS-lifecycle
        // helper <-> per-user daemon protocol, its own `proxenos.hcs_helper.v1`
        // package; imports nothing. A separate message family over a raw
        // `Connection` (the sandbox_control pattern) — adds NO ipc.proto oneof tag.
        "../../proto/hcs_helper.proto",
    ];
    prost_build::compile_protos(base_protos, &["../../proto"]).expect("compile base protos");

    // sandbox.proto and ipc.proto both import
    // `proxenos.capabilities.v1.*`. Without `extern_path`, prost
    // emits `super::super::capabilities::v1::...` paths that don't
    // resolve under our `pub mod sandbox { include!(...); }` (and
    // analogous `pub mod ipc { ... }`) wrapping in src/lib.rs.
    // `extern_path` tells prost "those messages already live at
    // `crate::capabilities`; don't generate them again, just
    // reference them." Result: clean
    // `crate::capabilities::CredentialOperationProto` /
    // `crate::capabilities::NetworkPolicyProto` citations in the
    // generated files. ipc.proto picked up the capabilities import
    // in v1.0/3.1 (NetworkPolicyProto carried by the new
    // GetNetworkPolicyForRecipeResponse RPC).
    // ipc.proto also imports `proxenos.pools.v1.*` (v1.0/1.5: the
    // pool-registry management RPCs carry BackendConfigProto /
    // BackendInstanceProto / PoolProto / CapabilityClassProto). Those types
    // are generated in the base batch above and live at `crate::pools`, so
    // the same `extern_path` treatment as capabilities applies.
    // ipc.proto also imports `proxenos.recipes.v1.*` (v1.0/4.5: the recipe
    // management RPCs carry HarnessRecipeProto / MountRoleProto). recipes.proto
    // is generated in the THIRD pass below and lives at `crate::recipes`, so
    // it gets the same `extern_path` treatment here — without it, prost would
    // try to (re)generate the recipes module in this pass and collide with the
    // third pass. (recipes.proto transitively imports sandbox.proto, which IS
    // a first-class generated file in this pass, so no sandbox extern_path is
    // needed for ipc.)
    // ipc.proto also imports `proxenos.routing.v1.*` (v1.0/6.3: the routing
    // RPC wrappers — RouteDryRunRequest / Set|Remove|List|GetRouteAlias{Request,
    // Response} — carry RouteAliasProto / RouteDecisionProto / etc.).
    // routing.proto is generated in the base batch above and lives at
    // `crate::routing`, so the same `extern_path` treatment as pools applies.
    let dependent_protos = &["../../proto/sandbox.proto", "../../proto/ipc.proto"];
    let mut dep_cfg = prost_build::Config::new();
    dep_cfg.extern_path(".proxenos.capabilities.v1", "crate::capabilities");
    dep_cfg.extern_path(".proxenos.pools.v1", "crate::pools");
    dep_cfg.extern_path(".proxenos.recipes.v1", "crate::recipes");
    dep_cfg.extern_path(".proxenos.routing.v1", "crate::routing");
    dep_cfg
        .compile_protos(dependent_protos, &["../../proto"])
        .expect("compile dependent protos");

    // recipes.proto (v1.0/phase-4) imports BOTH capabilities.proto AND
    // sandbox.proto (it reuses NetworkPolicyProto plus the sandbox
    // ResourceLimitsProto / SandboxKindRequestProto wire shapes so the
    // stored forms can never drift). sandbox.proto is itself generated in
    // the pass above, so recipes gets a third pass that `extern_path`s
    // both — the same treatment as capabilities/pools.
    let recipe_protos = &["../../proto/recipes.proto"];
    let mut recipe_cfg = prost_build::Config::new();
    recipe_cfg.extern_path(".proxenos.capabilities.v1", "crate::capabilities");
    recipe_cfg.extern_path(".proxenos.sandbox.v1", "crate::sandbox");
    recipe_cfg
        .compile_protos(recipe_protos, &["../../proto"])
        .expect("compile recipe protos");

    for p in base_protos
        .iter()
        .chain(dependent_protos.iter())
        .chain(recipe_protos.iter())
    {
        println!("cargo:rerun-if-changed={p}");
    }
}
