// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! Pool-registry + calibrate-pool dispatch — IPC tags 70–79 + 86
//! (v1.0/phase-1, v1.0/6.4).

use super::*;

// =============================================================================
// v1.0/phase-1: pool-registry management handlers
// =============================================================================
//
// Ten RPCs over the `SqlitePoolRegistry`, all `PoolManage`-gated (reads
// included: the registry is global infrastructure with no owner-scoped read
// fallback, design-note decision 4). Each handler: gate -> registry-absent
// guard -> decode -> registry call -> encode / map_pool_error_to_wire. Reads
// and writes gate through two distinguishable wrappers so a future
// `PoolObserve` grant is a one-function edit, not a scatter of call-site edits.

/// Authorize a pool-registry READ. Today this requires `PoolManage`; splitting
/// reads onto a future `PoolObserve` grant is a one-line change here (swap the
/// required grant). `Ok(true)` when authorized; `Ok(false)` after an error
/// frame was already sent.
pub(crate) async fn gate_pool_read(
    kernel: &Kernel,
    conn: &mut Connection,
    request_id: u64,
    user_id: UserId,
    session_id: SessionId,
    capability_id: &str,
    op: &str,
) -> Result<bool, KernelError> {
    Ok(check_supplied_capability(
        kernel,
        conn,
        request_id,
        user_id,
        session_id,
        capability_id,
        &CapabilityGrant::PoolManage,
        op,
    )
    .await?
    .is_some())
}

/// Authorize a pool-registry MANAGE (write). Requires `PoolManage`. Same
/// machinery as [`gate_pool_read`]; kept a distinct function so the future
/// `PoolObserve` read/write split is a one-function edit.
pub(crate) async fn gate_pool_manage(
    kernel: &Kernel,
    conn: &mut Connection,
    request_id: u64,
    user_id: UserId,
    session_id: SessionId,
    capability_id: &str,
    op: &str,
) -> Result<bool, KernelError> {
    Ok(check_supplied_capability(
        kernel,
        conn,
        request_id,
        user_id,
        session_id,
        capability_id,
        &CapabilityGrant::PoolManage,
        op,
    )
    .await?
    .is_some())
}

/// The registry-absent arm (kernel-level tests construct `pool_registry =
/// None`; the daemon always has one). Mirrors the `sandbox_registry` guard.
pub(crate) async fn pool_unavailable(
    conn: &mut Connection,
    request_id: u64,
) -> Result<(), KernelError> {
    send_error(
        conn,
        request_id,
        error_codes::UNAVAILABLE,
        "pool registry not available",
    )
    .await?;
    Ok(())
}

/// Send a pool-registry success response frame.
pub(crate) async fn send_pool_frame(
    conn: &mut Connection,
    request_id: u64,
    body: proto::server_frame::Body,
) -> Result<(), KernelError> {
    conn.send(&proto::ServerFrame {
        request_id,
        body: Some(body),
    })
    .await?;
    Ok(())
}

pub(crate) fn parse_backend_instance_id(s: &str) -> Option<BackendInstanceId> {
    Uuid::parse_str(s).ok().map(BackendInstanceId)
}

pub(crate) fn parse_pool_id(s: &str) -> Option<PoolId> {
    Uuid::parse_str(s).ok().map(PoolId)
}

/// Map a [`PoolError`] to a wire error code. Every currently-known variant is
/// mapped explicitly; the trailing arm exists only because `PoolError` is
/// `#[non_exhaustive]` (a foreign enum cannot be matched exhaustively from this
/// crate) and it fails safe with a `warn!`, never silently.
pub(crate) async fn map_pool_error_to_wire(
    conn: &mut Connection,
    request_id: u64,
    err: PoolError,
) -> Result<(), KernelError> {
    let (code, message) = pool_error_wire_code(&err);
    send_error(conn, request_id, code, &message).await?;
    Ok(())
}

/// Pure half of [`map_pool_error_to_wire`] (v1.0/8.2): the (code, message) table,
/// shared with the async-job door so the two doors cannot drift.
pub(crate) fn pool_error_wire_code(err: &PoolError) -> (&'static str, String) {
    match err {
        PoolError::InvalidDescriptor(m) | PoolError::InvalidEncoding(m) => {
            (error_codes::BAD_REQUEST, (*m).to_string())
        }
        PoolError::Conflict(m) => (error_codes::BAD_REQUEST, (*m).to_string()),
        PoolError::NotFound(m) => (error_codes::NOT_FOUND, format!("{m} not found")),
        PoolError::Decode(_) | PoolError::Storage(_) => {
            tracing::warn!(error = %err, "internal pool registry error");
            (error_codes::INTERNAL, "internal error".to_string())
        }
        PoolError::Audit(_) => {
            // The audit append happens AFTER the row commits, so an Audit error
            // means the change persisted — say so, so an operator doesn't
            // blind-retry and double-write.
            tracing::warn!(error = %err, "pool registry audit write failed after commit");
            (
                error_codes::INTERNAL,
                "the change persisted but its audit write failed; do not blindly retry".to_string(),
            )
        }
        other => {
            tracing::warn!(error = %other, "unhandled pool registry error variant");
            (error_codes::INTERNAL, "internal error".to_string())
        }
    }
}

/// Map an [`AdapterError`] (from the v1.0/6.4 `calibrate_pool` bench trigger) to
/// a wire error code. Explicit per known variant with a warned catch-all for the
/// `#[non_exhaustive]` enum (the `map_pool_error_to_wire` precedent).
///
/// `Unsupported` is the operator's mistake (calibrating a hosted pool, whose
/// throughput is never measured) → `bad_request`. The backend-side failures
/// (`MalformedResponse` carrying the bench's own error string, `Unauthorized`
/// for a keyed backend that rejected the resolved credential) are `unavailable`
/// — the backend could not produce a measurement, akin to a down probe. The
/// detail of `MalformedResponse` is surfaced verbatim: it is the bench's
/// operator-facing error (e.g. "Model type … not supported"), never a secret.
/// The `AdapterError` (code, message) table (v1.0/8.2 — formerly the
/// conn-coupled `map_adapter_error_to_wire`; `calibrate_pool` is its
/// only consumer and now reaches it through the shared operation).
pub(crate) fn adapter_error_wire_code(err: &AdapterError) -> (&'static str, String) {
    match err {
        AdapterError::Unsupported { kind } => (
            error_codes::BAD_REQUEST,
            format!("throughput calibration is not supported for {kind:?} backends"),
        ),
        AdapterError::MalformedResponse { detail, .. } => (
            error_codes::UNAVAILABLE,
            format!("calibration failed: {detail}"),
        ),
        AdapterError::Unauthorized { .. } => (
            error_codes::UNAVAILABLE,
            "the backend rejected the credential during calibration".to_string(),
        ),
        AdapterError::InvalidEndpoint { .. } => {
            // The backend's stored endpoint is unusable — operator/server
            // misconfiguration, not a client error.
            tracing::warn!(error = %err, "calibrate: backend endpoint unusable");
            (error_codes::INTERNAL, "internal error".to_string())
        }
        AdapterError::ClientInit(_) => {
            tracing::warn!(error = %err, "calibrate: adapter HTTP client init failed");
            (error_codes::INTERNAL, "internal error".to_string())
        }
        other => {
            tracing::warn!(error = %other, "unhandled adapter error variant");
            (error_codes::INTERNAL, "internal error".to_string())
        }
    }
}

/// The ADR 0012 dev hatch: set `PROXENOS_ALLOW_NONLOCAL_BACKENDS` (any value)
/// to admit non-loopback local backends at registration — bring-up flows only,
/// never a shipped posture (the `PROXENOS_SKIP_BACKEND_DOCTOR` precedent).
/// Read once per process; per-call cost is a cached bool.
fn allow_nonlocal_backends() -> bool {
    static ALLOW: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ALLOW.get_or_init(|| std::env::var("PROXENOS_ALLOW_NONLOCAL_BACKENDS").is_ok())
}

/// Handles `RegisterBackend`: a `PoolManage`-gated write registering a backend
/// instance; the daemon stamps its own node identity — the client never
/// asserts one.
pub(crate) async fn handle_register_backend(
    ctx: &mut DispatchCtx<'_>,
    req: proto::RegisterBackendRequest,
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
        "register_backend",
    )
    .await?
    {
        return Ok(());
    }
    let Some(registry) = kernel.pool_registry.as_ref() else {
        return pool_unavailable(conn, request_id).await;
    };
    let Some(config_proto) = req.config else {
        send_error(
            conn,
            request_id,
            error_codes::BAD_REQUEST,
            "config is required",
        )
        .await?;
        return Ok(());
    };
    // The client never asserts node identity; the daemon stamps its own.
    let config = match pool_codec::proto_to_backend_config(config_proto, kernel.node.clone()) {
        Ok(c) => c,
        Err(e) => return map_pool_error_to_wire(conn, request_id, e).await,
    };
    // ADR 0012 (registration-enforcement addendum): local backends are
    // loopback-only — the mesh is the only supported off-box inference path.
    if config.violates_loopback_rule() {
        if !allow_nonlocal_backends() {
            return map_pool_error_to_wire(
                conn,
                request_id,
                PoolError::InvalidDescriptor(
                    "a local backend's endpoint_url must be loopback (ADR 0012); \
                     serve off-box models over the mesh, or set \
                     PROXENOS_ALLOW_NONLOCAL_BACKENDS for a dev bring-up",
                ),
            )
            .await;
        }
        tracing::warn!(
            endpoint_url = %config.endpoint_url,
            "admitting a non-loopback local backend via the \
             PROXENOS_ALLOW_NONLOCAL_BACKENDS dev hatch (ADR 0012)"
        );
    }
    match registry.register_backend(config, session_id).await {
        Ok(id) => {
            send_pool_frame(
                conn,
                request_id,
                proto::server_frame::Body::RegisterBackend(proto::RegisterBackendResponse {
                    backend_id: id.0.to_string(),
                }),
            )
            .await?;
        }
        Err(e) => map_pool_error_to_wire(conn, request_id, e).await?,
    }
    Ok(())
}

/// Handles `RemoveBackend`: a `PoolManage`-gated write removing a backend
/// instance from the registry.
pub(crate) async fn handle_remove_backend(
    ctx: &mut DispatchCtx<'_>,
    req: proto::RemoveBackendRequest,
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
        "remove_backend",
    )
    .await?
    {
        return Ok(());
    }
    let Some(registry) = kernel.pool_registry.as_ref() else {
        return pool_unavailable(conn, request_id).await;
    };
    let Some(id) = parse_backend_instance_id(&req.backend_id) else {
        send_error(
            conn,
            request_id,
            error_codes::BAD_REQUEST,
            "backend_id is not a UUID",
        )
        .await?;
        return Ok(());
    };
    match registry.remove_backend(&id, session_id).await {
        Ok(()) => {
            send_pool_frame(
                conn,
                request_id,
                proto::server_frame::Body::RemoveBackend(proto::RemoveBackendResponse {}),
            )
            .await?;
        }
        Err(e) => map_pool_error_to_wire(conn, request_id, e).await?,
    }
    Ok(())
}

/// Handles `ListBackends`: a `PoolManage`-gated read returning every
/// registered backend instance.
pub(crate) async fn handle_list_backends(
    ctx: &mut DispatchCtx<'_>,
    req: proto::ListBackendsRequest,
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
        "list_backends",
    )
    .await?
    {
        return Ok(());
    }
    let Some(registry) = kernel.pool_registry.as_ref() else {
        return pool_unavailable(conn, request_id).await;
    };
    match registry.list_backends().await {
        Ok(backends) => {
            send_pool_frame(
                conn,
                request_id,
                proto::server_frame::Body::ListBackends(proto::ListBackendsResponse {
                    backends: backends
                        .iter()
                        .map(pool_codec::backend_instance_to_proto)
                        .collect(),
                }),
            )
            .await?;
        }
        Err(e) => map_pool_error_to_wire(conn, request_id, e).await?,
    }
    Ok(())
}

/// Handles `GetBackend`: a `PoolManage`-gated read of a single backend
/// instance by id.
pub(crate) async fn handle_get_backend(
    ctx: &mut DispatchCtx<'_>,
    req: proto::GetBackendRequest,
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
        "get_backend",
    )
    .await?
    {
        return Ok(());
    }
    let Some(registry) = kernel.pool_registry.as_ref() else {
        return pool_unavailable(conn, request_id).await;
    };
    let Some(id) = parse_backend_instance_id(&req.backend_id) else {
        send_error(
            conn,
            request_id,
            error_codes::BAD_REQUEST,
            "backend_id is not a UUID",
        )
        .await?;
        return Ok(());
    };
    match registry.get_backend(&id).await {
        Ok(Some(b)) => {
            send_pool_frame(
                conn,
                request_id,
                proto::server_frame::Body::GetBackend(proto::GetBackendResponse {
                    backend: Some(pool_codec::backend_instance_to_proto(&b)),
                }),
            )
            .await?;
        }
        Ok(None) => {
            send_error(
                conn,
                request_id,
                error_codes::NOT_FOUND,
                "backend not found",
            )
            .await?;
        }
        Err(e) => map_pool_error_to_wire(conn, request_id, e).await?,
    }
    Ok(())
}

/// Handles `ListPools`: a `PoolManage`-gated read returning every pool,
/// optionally including disabled ones.
pub(crate) async fn handle_list_pools(
    ctx: &mut DispatchCtx<'_>,
    req: proto::ListPoolsRequest,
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
        "list_pools",
    )
    .await?
    {
        return Ok(());
    }
    let Some(registry) = kernel.pool_registry.as_ref() else {
        return pool_unavailable(conn, request_id).await;
    };
    match registry.list_pools(req.include_disabled).await {
        Ok(pools) => {
            send_pool_frame(
                conn,
                request_id,
                proto::server_frame::Body::ListPools(proto::ListPoolsResponse {
                    pools: pools.iter().map(pool_codec::pool_to_proto).collect(),
                }),
            )
            .await?;
        }
        Err(e) => map_pool_error_to_wire(conn, request_id, e).await?,
    }
    Ok(())
}

/// Handles `GetPool`: a `PoolManage`-gated read of a single pool by id.
pub(crate) async fn handle_get_pool(
    ctx: &mut DispatchCtx<'_>,
    req: proto::GetPoolRequest,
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
        "get_pool",
    )
    .await?
    {
        return Ok(());
    }
    let Some(registry) = kernel.pool_registry.as_ref() else {
        return pool_unavailable(conn, request_id).await;
    };
    let Some(id) = parse_pool_id(&req.pool_id) else {
        send_error(
            conn,
            request_id,
            error_codes::BAD_REQUEST,
            "pool_id is not a UUID",
        )
        .await?;
        return Ok(());
    };
    match registry.get_pool(&id).await {
        Ok(Some(p)) => {
            send_pool_frame(
                conn,
                request_id,
                proto::server_frame::Body::GetPool(proto::GetPoolResponse {
                    pool: Some(pool_codec::pool_to_proto(&p)),
                }),
            )
            .await?;
        }
        Ok(None) => {
            send_error(conn, request_id, error_codes::NOT_FOUND, "pool not found").await?;
        }
        Err(e) => map_pool_error_to_wire(conn, request_id, e).await?,
    }
    Ok(())
}

/// Handles `ListRoutablePools`: a `PoolManage`-gated read of the routable set
/// (enabled AND reachable), with an optional model-variant/node filter.
pub(crate) async fn handle_list_routable_pools(
    ctx: &mut DispatchCtx<'_>,
    req: proto::ListRoutablePoolsRequest,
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
        "list_routable_pools",
    )
    .await?
    {
        return Ok(());
    }
    let Some(registry) = kernel.pool_registry.as_ref() else {
        return pool_unavailable(conn, request_id).await;
    };
    // Inline PoolFilter: "" = unset (the Option-sentinel house pattern).
    let node = if req.node.is_empty() {
        None
    } else {
        match NodeId::new(&req.node) {
            Ok(n) => Some(n),
            Err(_) => {
                send_error(
                    conn,
                    request_id,
                    error_codes::BAD_REQUEST,
                    "node is not a valid node name",
                )
                .await?;
                return Ok(());
            }
        }
    };
    let filter = PoolFilter {
        model_variant_id: (!req.model_variant_id.is_empty()).then_some(req.model_variant_id),
        node,
    };
    match registry.list_routable_pools(filter).await {
        Ok(pools) => {
            send_pool_frame(
                conn,
                request_id,
                proto::server_frame::Body::ListRoutablePools(proto::ListRoutablePoolsResponse {
                    pools: pools.iter().map(pool_codec::pool_to_proto).collect(),
                }),
            )
            .await?;
        }
        Err(e) => map_pool_error_to_wire(conn, request_id, e).await?,
    }
    Ok(())
}

/// Handles `SetPoolEnablement`: a `PoolManage`-gated write flipping a pool's
/// operator-owned `enabled` axis (audited by the registry as
/// `pool.enablement_changed`).
pub(crate) async fn handle_set_pool_enablement(
    ctx: &mut DispatchCtx<'_>,
    req: proto::SetPoolEnablementRequest,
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
        "set_pool_enablement",
    )
    .await?
    {
        return Ok(());
    }
    let Some(registry) = kernel.pool_registry.as_ref() else {
        return pool_unavailable(conn, request_id).await;
    };
    let Some(id) = parse_pool_id(&req.pool_id) else {
        send_error(
            conn,
            request_id,
            error_codes::BAD_REQUEST,
            "pool_id is not a UUID",
        )
        .await?;
        return Ok(());
    };
    match registry
        .set_pool_enablement(&id, req.enabled, session_id)
        .await
    {
        Ok(()) => {
            send_pool_frame(
                conn,
                request_id,
                proto::server_frame::Body::SetPoolEnablement(proto::SetPoolEnablementResponse {}),
            )
            .await?;
        }
        Err(e) => map_pool_error_to_wire(conn, request_id, e).await?,
    }
    Ok(())
}

/// `calibrate_pool` (v1.0/6.4 — the bench trigger; tag 86). Resolves the pool →
/// its backend → the adapter for that backend's kind, drives `trigger_bench`,
/// and writes the result through `record_pool_throughput` (which stamps
/// `last_probed_at`). `gate_pool_manage`: it perturbs the backend (faults the
/// model in, may evict resident models) — a manage op, not a read. Not audited
/// (advisory throughput write — the pool-registry invariant).
///
/// The credential note (see the `Kernel::credential_resolver` doc): when the
/// backend has a bind-time credential, the handler resolves it through the
/// daemon-internal resolver and passes it to the adapter. This is the one
/// dispatch-reachable use of `resolve_for_daemon`, and a deliberate narrowing of
/// its invariant — the caller names a `pool_id`, never a credential id, so the
/// only resolvable secret is the operator's own bind-time `BackendConfig`
/// credential, and the plaintext flows only to the adapter, never back to the
/// caller. Our oMLX is keyless, so this is normally `None`; hosted backends have
/// a credential, so a hosted calibrate resolves it before the adapter returns
/// the typed `Unsupported` — a true (if doomed) `credential.resolved` egress.
pub(crate) async fn handle_calibrate_pool(
    ctx: &mut DispatchCtx<'_>,
    req: proto::CalibratePoolRequest,
) -> Result<(), KernelError> {
    let kernel: &Kernel = ctx.kernel;
    let conn = &mut *ctx.conn;
    let request_id = ctx.request_id;
    let user_id = ctx.user.id;
    let session_id = ctx.session_id;
    match calibrate_pool_operation(kernel, user_id, session_id, req).await? {
        Ok(resp) => {
            conn.send(&proto::ServerFrame {
                request_id,
                body: Some(proto::server_frame::Body::CalibratePool(resp)),
            })
            .await?;
        }
        Err(f) => send_error(conn, request_id, f.code, &f.message).await?,
    }
    Ok(())
}

/// The whole calibrate-pool operation, connection-free, capability
/// gate included (v1.0/8.2) — the single implementation behind BOTH
/// doors (tag 86 sync, tag 93 submit). Outer `Err` is a
/// datastore-level [`KernelError`] (the sync door propagates it
/// exactly as before; the job door folds it to `internal`); inner
/// `Err` is the wire (code, message) the sync door answers.
///
/// The body is the v1.0/6.4 handler verbatim: resolve pool → backend
/// → the kind-matched adapter → the bind-time credential narrowing →
/// `trigger_bench` (the long, faults-a-model-in step) →
/// `record_pool_throughput` (throughput's only writer, stamps
/// `last_probed_at`).
pub(crate) async fn calibrate_pool_operation(
    kernel: &Kernel,
    user_id: UserId,
    session_id: SessionId,
    req: proto::CalibratePoolRequest,
) -> Result<Result<proto::CalibratePoolResponse, JobFailure>, KernelError> {
    match check_supplied_capability_value(
        kernel,
        user_id,
        session_id,
        &req.capability_id,
        &CapabilityGrant::PoolManage,
        "calibrate_pool",
    )
    .await?
    {
        Ok(_pass) => {}
        Err(refusal) => return Ok(Err(supplied_cap_refusal_to_failure(refusal))),
    }
    let Some(registry) = kernel.pool_registry.as_ref() else {
        return Ok(Err((
            error_codes::UNAVAILABLE,
            "pool registry not available".to_string(),
        )
            .into()));
    };
    let Some(id) = parse_pool_id(&req.pool_id) else {
        return Ok(Err((
            error_codes::BAD_REQUEST,
            "pool_id is not a UUID".to_string(),
        )
            .into()));
    };

    // Resolve the pool, then its backend.
    let pool = match registry.get_pool(&id).await {
        Ok(Some(p)) => p,
        Ok(None) => {
            return Ok(Err(
                (error_codes::NOT_FOUND, "pool not found".to_string()).into()
            ));
        }
        Err(e) => return Ok(Err(pool_error_wire_code(&e).into())),
    };
    let backend = match registry.get_backend(&pool.backend_instance).await {
        Ok(Some(b)) => b,
        Ok(None) => {
            // A pool referencing a vanished backend is a registry inconsistency,
            // not a client error.
            tracing::warn!(
                pool_id = %id.0,
                backend_id = %pool.backend_instance.0,
                "calibrate: pool references a backend that no longer exists"
            );
            return Ok(Err(
                (error_codes::INTERNAL, "internal error".to_string()).into()
            ));
        }
        Err(e) => return Ok(Err(pool_error_wire_code(&e).into())),
    };

    // Find the adapter for the backend's kind. Hosted kinds have one too (it
    // returns typed Unsupported); a missing adapter means an unknown kind or the
    // empty set kernel-level tests construct.
    let Some(adapter) = kernel
        .backend_adapters
        .iter()
        .find(|a| a.kind() == backend.kind)
    else {
        return Ok(Err((
            error_codes::UNAVAILABLE,
            "no backend adapter for this pool's backend kind".to_string(),
        )
            .into()));
    };

    // Resolve the backend's bind-time credential iff it has one (keyless oMLX →
    // None). The resolved Secret is held only for the trigger_bench borrow and
    // zeroizes on drop. See the narrowing note on Kernel::credential_resolver.
    let credential = match &backend.credential {
        Some(cid) => {
            let consumer = ResolveConsumer::PoolCalibrate {
                backend_id: backend.id.0.to_string(),
            };
            match kernel.credential_resolver.resolve(*cid, &consumer).await {
                Ok(secret) => Some(secret),
                Err(e) => return Ok(Err(credential_error_wire_code(&e).into())),
            }
        }
        None => None,
    };

    // The bench itself (trigger → poll to completion). This is the long, faults-
    // a-model-in operation the CLI warns about.
    let sample = match adapter
        .trigger_bench(
            &backend.endpoint_url,
            credential.as_ref(),
            &pool.model_variant_id,
        )
        .await
    {
        Ok(s) => s,
        Err(e) => return Ok(Err(adapter_error_wire_code(&e).into())),
    };

    // Write-through: record_pool_throughput stamps last_probed_at (the phase-2
    // rule). This is throughput's only writer.
    if let Err(e) = registry.record_pool_throughput(&id, sample).await {
        return Ok(Err(pool_error_wire_code(&e).into()));
    }

    Ok(Ok(proto::CalibratePoolResponse {
        sample: Some(pool_codec::throughput_sample_to_proto(&sample)),
    }))
}

/// Handles `GetClassOverride`: a `PoolManage`-gated read of a model's
/// capability-class override (`present = false` means no override, per the
/// proto's explicit-bool encoding).
pub(crate) async fn handle_get_class_override(
    ctx: &mut DispatchCtx<'_>,
    req: proto::GetClassOverrideRequest,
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
        "get_class_override",
    )
    .await?
    {
        return Ok(());
    }
    let Some(registry) = kernel.pool_registry.as_ref() else {
        return pool_unavailable(conn, request_id).await;
    };
    match registry.get_class_override(&req.model_variant_id).await {
        Ok(opt) => {
            // present = false => class = UNSPECIFIED (0), per the proto's
            // explicit-bool encoding.
            let (present, class) = match opt {
                Some(c) => (true, pool_codec::capability_class_to_proto(c) as i32),
                None => (false, 0),
            };
            send_pool_frame(
                conn,
                request_id,
                proto::server_frame::Body::GetClassOverride(proto::GetClassOverrideResponse {
                    present,
                    class,
                }),
            )
            .await?;
        }
        Err(e) => map_pool_error_to_wire(conn, request_id, e).await?,
    }
    Ok(())
}

/// Handles `SetClassOverride`: a `PoolManage`-gated write setting or clearing
/// a model's capability-class override (the explicit-bool clear/set encoding).
pub(crate) async fn handle_set_class_override(
    ctx: &mut DispatchCtx<'_>,
    req: proto::SetClassOverrideRequest,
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
        "set_class_override",
    )
    .await?
    {
        return Ok(());
    }
    let Some(registry) = kernel.pool_registry.as_ref() else {
        return pool_unavailable(conn, request_id).await;
    };
    // Explicit-bool clear/set encoding: clear=true requires class=UNSPECIFIED
    // (0); clear=false requires a valid class. The decoder enforces both.
    let class: Option<CapabilityClass> = if req.clear {
        if req.class != 0 {
            send_error(
                conn,
                request_id,
                error_codes::BAD_REQUEST,
                "clear=true requires class=UNSPECIFIED",
            )
            .await?;
            return Ok(());
        }
        None
    } else {
        match pool_codec::proto_to_capability_class(req.class) {
            Ok(c) => Some(c),
            Err(_) => {
                send_error(
                    conn,
                    request_id,
                    error_codes::BAD_REQUEST,
                    "clear=false requires a valid capability class",
                )
                .await?;
                return Ok(());
            }
        }
    };
    match registry
        .set_class_override(&req.model_variant_id, class, session_id)
        .await
    {
        Ok(()) => {
            send_pool_frame(
                conn,
                request_id,
                proto::server_frame::Body::SetClassOverride(proto::SetClassOverrideResponse {}),
            )
            .await?;
        }
        Err(e) => map_pool_error_to_wire(conn, request_id, e).await?,
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use proxenos_pools::BackendKind;

    #[test]
    fn pool_error_wire_codes_are_the_pinned_table() {
        use PoolError as E;
        let cases: Vec<(E, &str, &str)> = vec![
            (
                E::InvalidDescriptor("empty model id"),
                error_codes::BAD_REQUEST,
                "empty model id",
            ),
            (
                E::InvalidEncoding("unknown enum tag"),
                error_codes::BAD_REQUEST,
                "unknown enum tag",
            ),
            (
                E::Conflict("duplicate pool"),
                error_codes::BAD_REQUEST,
                "duplicate pool",
            ),
            (
                E::NotFound("pool"),
                error_codes::NOT_FOUND,
                "pool not found",
            ),
            (
                E::NotFound("backend"),
                error_codes::NOT_FOUND,
                "backend not found",
            ),
        ];
        for (err, want_code, want_msg) in &cases {
            let (code, msg) = pool_error_wire_code(err);
            assert_eq!(&code, want_code, "{err:?}");
            assert_eq!(&msg, want_msg, "{err:?}");
        }
    }

    #[test]
    fn adapter_error_wire_codes_are_the_pinned_table() {
        use AdapterError as E;
        // Unsupported is the operator's mistake -> bad_request; the
        // backend-side failures are unavailable; endpoint/client trouble
        // is internal (operator/server misconfiguration).
        let (code, msg) = adapter_error_wire_code(&E::Unsupported {
            kind: BackendKind::Anthropic,
        });
        assert_eq!(code, error_codes::BAD_REQUEST);
        assert_eq!(
            msg,
            "throughput calibration is not supported for Anthropic backends"
        );
        let (code, msg) = adapter_error_wire_code(&E::MalformedResponse {
            endpoint: "/bench".into(),
            detail: "Model type not supported".into(),
        });
        assert_eq!(code, error_codes::UNAVAILABLE);
        assert_eq!(msg, "calibration failed: Model type not supported");
        let (code, msg) = adapter_error_wire_code(&E::Unauthorized {
            endpoint: "http://127.0.0.1:1/x".into(),
        });
        assert_eq!(code, error_codes::UNAVAILABLE);
        assert_eq!(
            msg,
            "the backend rejected the credential during calibration"
        );
        let (code, msg) = adapter_error_wire_code(&E::InvalidEndpoint {
            url: "not-a-url".into(),
            detail: "no origin".into(),
        });
        assert_eq!(
            (code, msg.as_str()),
            (error_codes::INTERNAL, "internal error")
        );
        let (code, msg) = adapter_error_wire_code(&E::ClientInit("tls".into()));
        assert_eq!(
            (code, msg.as_str()),
            (error_codes::INTERNAL, "internal error")
        );
    }

    #[test]
    fn id_parsers_accept_uuids_and_refuse_garbage() {
        let id = Uuid::new_v4();
        assert_eq!(
            parse_backend_instance_id(&id.to_string()),
            Some(BackendInstanceId(id))
        );
        assert_eq!(parse_backend_instance_id("nope"), None);
        assert_eq!(parse_pool_id(&id.to_string()), Some(PoolId(id)));
        assert_eq!(parse_pool_id(""), None);
    }
}
