// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! Routing-engine dispatch — IPC tags 85 + 87–90 (v1.0/phase-6).

use super::*;

// =============================================================================
// v1.0/phase-6: routing-engine handlers
// =============================================================================
//
// Five RPCs over the SqliteRouteAliasRegistry + the pure `decide()` engine, all
// PoolManage-gated through the EXISTING pool wrappers (gate_pool_read for the
// dry-run + reads, gate_pool_manage for alias writes) — routing is pool-
// registry-adjacent global infrastructure and needs no new grant. `route_dry_run`
// assembles a RegistrySnapshot from the pool registry + the alias registry, runs
// the engine over the (empty, read-only in 6.3) RouterState, emits route.decided,
// and returns the structured outcome. The alias CRUD delegates to the registry,
// which emits route.alias_set / route.alias_removed itself (the set_class_override
// precedent — the handler passes the acting session for attribution).

/// The routing-registries-absent arm (kernel-level tests construct both as
/// `None`; the daemon always has them). `route_dry_run` needs BOTH the pool
/// registry (for the snapshot) and the alias registry (for resolution); the
/// alias RPCs need only the latter.
pub(crate) async fn routing_unavailable(
    conn: &mut Connection,
    request_id: u64,
) -> Result<(), KernelError> {
    send_error(
        conn,
        request_id,
        error_codes::UNAVAILABLE,
        "routing registry not available",
    )
    .await?;
    Ok(())
}

/// Map a [`RoutingError`] to a wire error code — explicit per known variant,
/// with a warned catch-all for the `#[non_exhaustive]` enum (the
/// `map_pool_error_to_wire` precedent). An `Audit` error means the alias row
/// already committed (audit is appended post-commit), so the message says so.
pub(crate) async fn map_route_error_to_wire(
    conn: &mut Connection,
    request_id: u64,
    err: RoutingError,
) -> Result<(), KernelError> {
    let (code, message) = match &err {
        RoutingError::InvalidAlias(m) | RoutingError::InvalidEncoding(m) => {
            (error_codes::BAD_REQUEST, (*m).to_string())
        }
        RoutingError::Storage(_) => {
            tracing::warn!(error = %err, "internal route-alias registry error");
            (error_codes::INTERNAL, "internal error".to_string())
        }
        RoutingError::Audit(_) => {
            tracing::warn!(error = %err, "route-alias audit write failed after commit");
            (
                error_codes::INTERNAL,
                "the change persisted but its audit write failed; do not blindly retry".to_string(),
            )
        }
        other => {
            tracing::warn!(error = %other, "unhandled route-alias registry error variant");
            (error_codes::INTERNAL, "internal error".to_string())
        }
    };
    send_error(conn, request_id, code, &message).await?;
    Ok(())
}

/// Handles `RouteDryRun` (tag 85): a `PoolManage`-gated what-if — assembles a
/// fresh `RegistrySnapshot`, runs `decide()`, and emits `route.decided`
/// (warn-and-continue on audit failure: a read-only what-if must still
/// answer).
pub(crate) async fn handle_route_dry_run(
    ctx: &mut DispatchCtx<'_>,
    req: proto::RouteDryRunRequest,
) -> Result<(), KernelError> {
    let kernel: &Kernel = ctx.kernel;
    let conn = &mut *ctx.conn;
    let request_id = ctx.request_id;
    let user_id = ctx.user.id;
    let session_id = ctx.session_id;
    if !gate_pool_read(
        kernel,
        conn,
        request_id,
        user_id,
        session_id,
        &req.capability_id,
        "route_dry_run",
    )
    .await?
    {
        return Ok(());
    }
    let (Some(pool_registry), Some(alias_registry)) = (
        kernel.pool_registry.as_ref(),
        kernel.route_alias_registry.as_ref(),
    ) else {
        return routing_unavailable(conn, request_id).await;
    };

    // Build the engine request from the wrapper's scalar fields. The requestor
    // is the calling session (server-derived; never on the wire — Principle 14).
    // An out-of-range modality is the one decode error a client can trigger.
    let required_modality = match routing_codec::proto_to_required_modality(req.required_modality) {
        Ok(m) => m,
        Err(e) => return map_route_error_to_wire(conn, request_id, e).await,
    };
    if req.target.len() > TARGET_MAX_BYTES {
        let err = RoutingError::InvalidEncoding(TARGET_TOO_LONG);
        return map_route_error_to_wire(conn, request_id, err).await;
    }
    let route_request = RouteRequest {
        target: req.target.clone(),
        allow_hosted: req.allow_hosted,
        // "" / 0 = unstated (the Option-sentinel house pattern).
        min_context: (req.min_context != 0).then_some(req.min_context),
        required_modality,
        // The dry-run tool does not constrain by API flavor (v1.0/7.2 — the
        // live endpoint sets it; an operator what-if routes across both shapes).
        api_flavor: None,
        policy_override: routing_codec::proto_to_policy_preset_opt(req.policy_override),
        requestor: proxenos_types::Requestor::Session(session_id),
        prefill_decode_ratio: None,
        latency_budget_ms: None,
        // The dry-run tool states no body size (byzantion/4.1) — the
        // network-distance factor scores mesh peers without shape scaling.
        request_bytes: None,
    };

    // Assemble the owned snapshot: routable pools, their backends (point-lookup
    // map), the per-model class overrides, and the aliases. Tens of pools — a
    // fresh snapshot per decide is the deliberate simplicity choice.
    let pools = match pool_registry
        .list_routable_pools(PoolFilter::default())
        .await
    {
        Ok(p) => p,
        Err(e) => return map_pool_error_to_wire(conn, request_id, e).await,
    };
    let backends: HashMap<BackendInstanceId, BackendInstance> =
        match pool_registry.list_backends().await {
            Ok(bs) => bs.into_iter().map(|b| (b.id, b)).collect(),
            Err(e) => return map_pool_error_to_wire(conn, request_id, e).await,
        };
    let aliases: BTreeMap<String, RouteAlias> = match alias_registry.list_aliases().await {
        Ok(list) => list.into_iter().map(|a| (a.name.clone(), a)).collect(),
        Err(e) => return map_route_error_to_wire(conn, request_id, e).await,
    };
    let mut snapshot = RegistrySnapshot::new(pools, backends, BTreeMap::new(), aliases);
    // byzantion/4.2: merge the fleet view when the operator opted in
    // (`use_fleet_inference`). An empty view merges to a no-op, so the
    // opt-out dry-run is byte-identical to the pre-fleet one.
    if let Some(handle) = kernel.fleet_view.get()
        && handle.route_merge
    {
        let refusals = snapshot.merge_fleet(&handle.view.read(time::OffsetDateTime::now_utc()));
        handle.view.record_merge_refusals(refusals);
    }
    // One get_class_override per UNIQUE model_variant_id among the routable
    // pools — LOCAL AND REMOTE, so the lookup runs AFTER the fleet merge
    // (repo-correctness hardening, R12; the same edit as the endpoint's
    // `build_snapshot`). The override follows the model, not the pool, and a
    // remote-only model that never got one is unclassified — which
    // `evaluate_pool`'s `AliasTarget::Class(floor)` arm rejects unconditionally.
    let unique_models: BTreeSet<String> = snapshot
        .pools
        .iter()
        .map(|p| p.model_variant_id.clone())
        .collect();
    for model in &unique_models {
        match pool_registry.get_class_override(model).await {
            Ok(Some(c)) => {
                snapshot.class_overrides.insert(model.clone(), c);
            }
            Ok(None) => {}
            Err(e) => return map_pool_error_to_wire(conn, request_id, e).await,
        }
    }

    // Decide over the (read-only, empty in 6.3) RouterState.
    let scorer = DefaultScorer;
    let outcome = decide(
        &route_request,
        &snapshot,
        &kernel.router_state,
        &scorer,
        kernel.default_route_preset,
    );

    // route.decided fires on EVERY decide() — dry-run included (an operator
    // probing routes IS operator action). Warn-and-continue on audit failure:
    // this is a read-only what-if, so it must still answer; the fail-closed-on-
    // audit posture is for credential plaintext, not decisions (the
    // require_session_grant denial-audit precedent).
    // Dry-run is session-based: no structural endpoint context (the calling
    // session rides the AuditEvent envelope below).
    let payload = routing_codec::route_decided_payload(&outcome, &req.target, scorer.id(), "");
    if let Err(e) = kernel
        .audit
        .append(proxenos_audit::build_event(
            payload,
            None,
            Some(session_id),
            None,
            None,
        ))
        .await
    {
        tracing::warn!(
            error = %e,
            "failed to audit route.decided (dry-run; returning the decision anyway)"
        );
    }

    // Encode the outcome 1:1 into the response oneof.
    use proxenos_routing::RouteOutcome;
    let outcome_proto = match &outcome {
        RouteOutcome::Decided(d) => proto::route_dry_run_response::Outcome::Decided(
            routing_codec::route_decision_to_proto(d),
        ),
        RouteOutcome::NoEligible(n) => proto::route_dry_run_response::Outcome::NoEligible(
            routing_codec::no_eligible_to_proto(n),
        ),
        RouteOutcome::Unresolved => proto::route_dry_run_response::Outcome::Unresolved(
            routing_codec::unresolved_to_proto(&req.target),
        ),
    };
    send_pool_frame(
        conn,
        request_id,
        proto::server_frame::Body::RouteDryRun(proto::RouteDryRunResponse {
            outcome: Some(outcome_proto),
        }),
    )
    .await?;
    Ok(())
}

/// Handles `SetRouteAlias`: a `PoolManage`-gated write; the registry validates
/// and emits `route.alias_set` attributed to the acting session.
pub(crate) async fn handle_set_route_alias(
    ctx: &mut DispatchCtx<'_>,
    req: proto::SetRouteAliasRequest,
) -> Result<(), KernelError> {
    let kernel: &Kernel = ctx.kernel;
    let conn = &mut *ctx.conn;
    let request_id = ctx.request_id;
    let user_id = ctx.user.id;
    let session_id = ctx.session_id;
    if !gate_pool_manage(
        kernel,
        conn,
        request_id,
        user_id,
        session_id,
        &req.capability_id,
        "set_route_alias",
    )
    .await?
    {
        return Ok(());
    }
    let Some(registry) = kernel.route_alias_registry.as_ref() else {
        return routing_unavailable(conn, request_id).await;
    };
    let Some(alias_proto) = req.alias else {
        send_error(
            conn,
            request_id,
            error_codes::BAD_REQUEST,
            "alias is required",
        )
        .await?;
        return Ok(());
    };
    let alias = match routing_codec::proto_to_route_alias(&alias_proto) {
        Ok(a) => a,
        Err(e) => return map_route_error_to_wire(conn, request_id, e).await,
    };
    // set_alias validates (non-empty name / model) and emits route.alias_set
    // attributed to the acting session.
    match registry.set_alias(alias, session_id).await {
        Ok(()) => {
            send_pool_frame(
                conn,
                request_id,
                proto::server_frame::Body::SetRouteAlias(proto::SetRouteAliasResponse {}),
            )
            .await?;
        }
        Err(e) => map_route_error_to_wire(conn, request_id, e).await?,
    }
    Ok(())
}

/// Handles `RemoveRouteAlias`: a `PoolManage`-gated idempotent write —
/// `existed` reports whether a row was there (`route.alias_removed` fires only
/// if so).
pub(crate) async fn handle_remove_route_alias(
    ctx: &mut DispatchCtx<'_>,
    req: proto::RemoveRouteAliasRequest,
) -> Result<(), KernelError> {
    let kernel: &Kernel = ctx.kernel;
    let conn = &mut *ctx.conn;
    let request_id = ctx.request_id;
    let user_id = ctx.user.id;
    let session_id = ctx.session_id;
    if !gate_pool_manage(
        kernel,
        conn,
        request_id,
        user_id,
        session_id,
        &req.capability_id,
        "remove_route_alias",
    )
    .await?
    {
        return Ok(());
    }
    let Some(registry) = kernel.route_alias_registry.as_ref() else {
        return routing_unavailable(conn, request_id).await;
    };
    // Idempotent: removing an absent alias is not an error; `existed` reports
    // whether a row was there (and route.alias_removed fires only if so).
    match registry.remove_alias(&req.name, session_id).await {
        Ok(existed) => {
            send_pool_frame(
                conn,
                request_id,
                proto::server_frame::Body::RemoveRouteAlias(proto::RemoveRouteAliasResponse {
                    existed,
                }),
            )
            .await?;
        }
        Err(e) => map_route_error_to_wire(conn, request_id, e).await?,
    }
    Ok(())
}

/// Handles `ListRouteAliases`: a `PoolManage`-gated read returning every route
/// alias.
pub(crate) async fn handle_list_route_aliases(
    ctx: &mut DispatchCtx<'_>,
    req: proto::ListRouteAliasesRequest,
) -> Result<(), KernelError> {
    let kernel: &Kernel = ctx.kernel;
    let conn = &mut *ctx.conn;
    let request_id = ctx.request_id;
    let user_id = ctx.user.id;
    let session_id = ctx.session_id;
    if !gate_pool_read(
        kernel,
        conn,
        request_id,
        user_id,
        session_id,
        &req.capability_id,
        "list_route_aliases",
    )
    .await?
    {
        return Ok(());
    }
    let Some(registry) = kernel.route_alias_registry.as_ref() else {
        return routing_unavailable(conn, request_id).await;
    };
    match registry.list_aliases().await {
        Ok(list) => {
            send_pool_frame(
                conn,
                request_id,
                proto::server_frame::Body::ListRouteAliases(proto::ListRouteAliasesResponse {
                    aliases: list
                        .iter()
                        .map(routing_codec::route_alias_to_proto)
                        .collect(),
                }),
            )
            .await?;
        }
        Err(e) => map_route_error_to_wire(conn, request_id, e).await?,
    }
    Ok(())
}

/// Handles `GetRouteAlias`: a `PoolManage`-gated read of a single alias by
/// name (`present = false` means unset, the explicit-bool house pattern).
pub(crate) async fn handle_get_route_alias(
    ctx: &mut DispatchCtx<'_>,
    req: proto::GetRouteAliasRequest,
) -> Result<(), KernelError> {
    let kernel: &Kernel = ctx.kernel;
    let conn = &mut *ctx.conn;
    let request_id = ctx.request_id;
    let user_id = ctx.user.id;
    let session_id = ctx.session_id;
    if !gate_pool_read(
        kernel,
        conn,
        request_id,
        user_id,
        session_id,
        &req.capability_id,
        "get_route_alias",
    )
    .await?
    {
        return Ok(());
    }
    let Some(registry) = kernel.route_alias_registry.as_ref() else {
        return routing_unavailable(conn, request_id).await;
    };
    match registry.get_alias(&req.name).await {
        Ok(opt) => {
            // present = false => alias unset (the explicit-bool house pattern).
            let (present, alias) = match opt {
                Some(a) => (true, Some(routing_codec::route_alias_to_proto(&a))),
                None => (false, None),
            };
            send_pool_frame(
                conn,
                request_id,
                proto::server_frame::Body::GetRouteAlias(proto::GetRouteAliasResponse {
                    present,
                    alias,
                }),
            )
            .await?;
        }
        Err(e) => map_route_error_to_wire(conn, request_id, e).await?,
    }
    Ok(())
}
