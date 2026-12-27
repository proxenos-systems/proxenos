// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! Sandbox-management dispatch — IPC tags 40–45, PTY attach 91, network
//! events 61 (foundation/phase-4 + v1.0/8.1).

use super::*;

// =============================================================================
// Phase 4 / 4.8: sandbox-management RPCs
// =============================================================================
//
// These expose the kernel's `sandbox_registry` (composed in 4.7) to a
// HOST client. A sandboxed process cannot reach them: per ADR 0007 its
// only daemon byte-path is a control-channel-only listener that never
// admits an OpenSession. Capability gating mirrors the credential
// handlers (caller supplies an explicit `*_capability_id`); ownership
// is enforced separately so another user's sandbox reads as
// `not_found`.

pub(crate) fn parse_sandbox_id(s: &str) -> Option<SandboxId> {
    Uuid::parse_str(s).ok().map(SandboxId)
}

pub(crate) fn signal_from_str(s: &str) -> Option<Signal> {
    match s {
        "term" => Some(Signal::Term),
        "kill" => Some(Signal::Kill),
        "int" => Some(Signal::Int),
        "hup" => Some(Signal::Hup),
        "usr1" => Some(Signal::Usr1),
        "usr2" => Some(Signal::Usr2),
        _ => None,
    }
}

/// Load a sandbox and enforce ownership. Returns `Ok(None)` (after
/// sending `not_found`) for ids that don't exist OR belong to another
/// user — the two are indistinguishable on the wire (opacity), so a
/// caller can never probe for another user's sandboxes.
pub(crate) async fn load_owned_sandbox(
    registry: &Arc<dyn SandboxRegistry>,
    conn: &mut Connection,
    request_id: u64,
    user_id: UserId,
    sandbox_id: SandboxId,
) -> Result<Option<Sandbox>, KernelError> {
    match registry.get(sandbox_id).await {
        Ok(Some(s)) if s.owner_user == user_id => Ok(Some(s)),
        Ok(_) => {
            send_error(
                conn,
                request_id,
                error_codes::NOT_FOUND,
                "sandbox not found",
            )
            .await?;
            Ok(None)
        }
        Err(e) => {
            map_sandbox_error_to_wire(conn, request_id, e).await?;
            Ok(None)
        }
    }
}

pub(crate) fn sandbox_to_summary(s: &Sandbox) -> proto::SandboxSummary {
    proto::SandboxSummary {
        id: s.id.0.to_string(),
        kind: sandbox_codec::kind_str(s.kind).to_string(),
        name: s.name.clone(),
        owner_user: s.owner_user.0.to_string(),
        owning_task: s.owning_task.map(|t| t.0.to_string()).unwrap_or_default(),
        created_by_session: s.created_by_session.0.to_string(),
        authorizing_capability: s.authorizing_capability.0.to_string(),
        created_at: s.created_at.format(&Rfc3339).unwrap_or_default(),
        terminated_at: s
            .terminated_at
            .and_then(|t| t.format(&Rfc3339).ok())
            .unwrap_or_default(),
        termination_reason: s
            .termination_reason
            .as_ref()
            .map(sandbox_codec::termination_reason_str)
            .unwrap_or_default(),
        memory_bytes: s.limits.memory_bytes,
        cpu_millicores: s.limits.cpu_millicores,
        recipe_content_hash: s.recipe_content_hash.clone(),
    }
}

/// Handles `SandboxCreate`: decodes the spec and delegates to the shared
/// `create_sandbox_in_process` core, where the `SandboxLifecycle` +
/// `NetworkPolicy` capability gates live connection-free (v1.0/4.3;
/// `recipe_launch` is the second caller).
pub(crate) async fn handle_sandbox_create(
    ctx: &mut DispatchCtx<'_>,
    req: proto::SandboxCreateRequest,
) -> Result<(), KernelError> {
    let kernel: &Kernel = ctx.kernel;
    let conn = &mut *ctx.conn;
    let request_id = ctx.request_id;
    let user_id = ctx.user.id;
    let session_id = ctx.session_id;
    let mut spec = match sandbox_codec::decode_spec(&req.spec_payload) {
        Ok(s) => s,
        Err(_) => {
            send_error(
                conn,
                request_id,
                error_codes::BAD_REQUEST,
                "spec_payload could not be decoded",
            )
            .await?;
            return Ok(());
        }
    };
    // A raw caller cannot assert recipe provenance. recipe_launch computes
    // the hash over the stored descriptor, and sets the id, before entering
    // the shared core.
    spec.recipe_content_hash.clear();
    spec.recipe_id.clear();
    let owning_task = match parse_optional_task(&req.owning_task) {
        Ok(t) => t,
        Err(()) => {
            send_error(
                conn,
                request_id,
                error_codes::BAD_REQUEST,
                "owning_task must be a task UUID or empty",
            )
            .await?;
            return Ok(());
        }
    };
    // The capability checks, the network-policy gate, and the create
    // call live connection-free in `sandbox_create` since v1.0/4.3
    // (recipe_launch is the second caller); the mapping below sends the
    // exact frames the pre-extraction handler sent.
    if let Some(refusal) = refused_before_the_look(
        kernel,
        user_id,
        session_id,
        &spec,
        &req.lifecycle_capability_id,
    )
    .await?
    {
        return map_create_refusal_to_wire(conn, request_id, refusal).await;
    }
    let looked_at = look_at_shares(kernel, spec).await;
    match create_sandbox_in_process(
        kernel,
        user_id,
        session_id,
        looked_at,
        owning_task,
        &req.lifecycle_capability_id,
        &req.network_policy_capability_id,
        CreateOrigin::Raw,
    )
    .await?
    {
        Ok(sandbox) => {
            conn.send(&proto::ServerFrame {
                request_id,
                body: Some(proto::server_frame::Body::SandboxCreate(
                    proto::SandboxCreateResponse {
                        sandbox_id: sandbox.id.0.to_string(),
                        kind: sandbox_codec::kind_str(sandbox.kind).to_string(),
                        effective_cpu_millicores: sandbox.limits.cpu_millicores,
                    },
                )),
            })
            .await?;
        }
        Err(refusal) => map_create_refusal_to_wire(conn, request_id, refusal).await?,
    }
    Ok(())
}

/// Map a [`CreateRefusal`] from the shared create core onto its wire frame.
/// Both callers of [`create_sandbox_in_process`] use it: the wire
/// `handle_sandbox_create` (since v1.0/4.3) and `handle_launch_recipe` (the
/// second caller, v1.0/4.5) — one copy of the refusal→frame mapping, no
/// drift. The frames are byte-identical to the pre-extraction handler's.
pub(crate) async fn map_create_refusal_to_wire(
    conn: &mut Connection,
    request_id: u64,
    refusal: CreateRefusal,
) -> Result<(), KernelError> {
    let (code, message) = create_refusal_wire_code(&refusal);
    send_error(conn, request_id, code, &message).await?;
    Ok(())
}

/// Pure half of [`map_create_refusal_to_wire`] (v1.0/8.2).
pub(crate) fn create_refusal_wire_code(refusal: &CreateRefusal) -> (&'static str, String) {
    match refusal {
        CreateRefusal::BadRequest(msg) => (error_codes::BAD_REQUEST, msg.to_string()),
        CreateRefusal::CapabilityNotFound => {
            (error_codes::NOT_FOUND, "capability not found".to_string())
        }
        CreateRefusal::Capability(e) => capability_error_wire_code(e),
        CreateRefusal::Unavailable => (
            error_codes::UNAVAILABLE,
            "sandbox backend not available on this host".to_string(),
        ),
        CreateRefusal::SharedPath(e) => (error_codes::BAD_REQUEST, e.to_string()),
        CreateRefusal::Sandbox(e) => sandbox_error_wire_code(e),
    }
}

/// Handles `SandboxDestroy`: gated on a supplied `SandboxLifecycle` capability
/// after the owner-opacity load (another user's sandbox reads as `not_found`).
pub(crate) async fn handle_sandbox_destroy(
    ctx: &mut DispatchCtx<'_>,
    req: proto::SandboxDestroyRequest,
) -> Result<(), KernelError> {
    let kernel: &Kernel = ctx.kernel;
    let conn = &mut *ctx.conn;
    let request_id = ctx.request_id;
    let user_id = ctx.user.id;
    let session_id = ctx.session_id;
    let Some(registry) = kernel.sandbox_registry.as_ref() else {
        send_error(
            conn,
            request_id,
            error_codes::UNAVAILABLE,
            "sandbox backend not available on this host",
        )
        .await?;
        return Ok(());
    };
    let Some(sandbox_id) = parse_sandbox_id(&req.sandbox_id) else {
        send_error(
            conn,
            request_id,
            error_codes::BAD_REQUEST,
            "sandbox_id is not a UUID",
        )
        .await?;
        return Ok(());
    };
    if load_owned_sandbox(registry, conn, request_id, user_id, sandbox_id)
        .await?
        .is_none()
    {
        return Ok(());
    }
    let Some(pass) = check_supplied_capability(
        kernel,
        conn,
        request_id,
        user_id,
        session_id,
        &req.lifecycle_capability_id,
        // Destroy is tier-AGNOSTIC — it acts on an already-created
        // sandbox regardless of its tier — so the required grant names no
        // tier (the empty set ⊆ any held lifecycle grant, byzantion/8.3).
        &CapabilityGrant::sandbox_lifecycle_any(),
        "sandbox_destroy",
    )
    .await?
    else {
        return Ok(());
    };
    match registry.destroy(pass, sandbox_id, req.reason).await {
        Ok(()) => {
            conn.send(&proto::ServerFrame {
                request_id,
                body: Some(proto::server_frame::Body::SandboxDestroy(
                    proto::SandboxDestroyResponse {},
                )),
            })
            .await?;
        }
        Err(e) => map_sandbox_error_to_wire(conn, request_id, e).await?,
    }
    Ok(())
}

/// Handles `SandboxSignal`: sends one of the six named signals, gated on a
/// supplied `SandboxLifecycle` capability after the owner-opacity load.
pub(crate) async fn handle_sandbox_signal(
    ctx: &mut DispatchCtx<'_>,
    req: proto::SandboxSignalRequest,
) -> Result<(), KernelError> {
    let kernel: &Kernel = ctx.kernel;
    let conn = &mut *ctx.conn;
    let request_id = ctx.request_id;
    let user_id = ctx.user.id;
    let session_id = ctx.session_id;
    let Some(registry) = kernel.sandbox_registry.as_ref() else {
        send_error(
            conn,
            request_id,
            error_codes::UNAVAILABLE,
            "sandbox backend not available on this host",
        )
        .await?;
        return Ok(());
    };
    let Some(sandbox_id) = parse_sandbox_id(&req.sandbox_id) else {
        send_error(
            conn,
            request_id,
            error_codes::BAD_REQUEST,
            "sandbox_id is not a UUID",
        )
        .await?;
        return Ok(());
    };
    if load_owned_sandbox(registry, conn, request_id, user_id, sandbox_id)
        .await?
        .is_none()
    {
        return Ok(());
    }
    let Some(signal) = signal_from_str(&req.signal) else {
        send_error(
            conn,
            request_id,
            error_codes::BAD_REQUEST,
            "signal must be one of: term | kill | int | hup | usr1 | usr2",
        )
        .await?;
        return Ok(());
    };
    let Some(pass) = check_supplied_capability(
        kernel,
        conn,
        request_id,
        user_id,
        session_id,
        &req.lifecycle_capability_id,
        // Signal is tier-agnostic (see sandbox_destroy) — no tier named.
        &CapabilityGrant::sandbox_lifecycle_any(),
        "sandbox_signal",
    )
    .await?
    else {
        return Ok(());
    };
    match registry.signal(pass, sandbox_id, signal).await {
        Ok(()) => {
            conn.send(&proto::ServerFrame {
                request_id,
                body: Some(proto::server_frame::Body::SandboxSignal(
                    proto::SandboxSignalResponse {},
                )),
            })
            .await?;
        }
        Err(e) => map_sandbox_error_to_wire(conn, request_id, e).await?,
    }
    Ok(())
}

/// Handles `SandboxList`: no capability gate — the read is owner-scoped at the
/// store layer, so a caller only ever sees their own sandboxes (the
/// `ListCapabilities` / `ListCredentials` precedent).
pub(crate) async fn handle_sandbox_list(
    ctx: &mut DispatchCtx<'_>,
    req: proto::SandboxListRequest,
) -> Result<(), KernelError> {
    let kernel: &Kernel = ctx.kernel;
    let conn = &mut *ctx.conn;
    let request_id = ctx.request_id;
    let user_id = ctx.user.id;
    let Some(registry) = kernel.sandbox_registry.as_ref() else {
        send_error(
            conn,
            request_id,
            error_codes::UNAVAILABLE,
            "sandbox backend not available on this host",
        )
        .await?;
        return Ok(());
    };
    // No capability gate: listing is owner-scoped at the store layer,
    // so a caller only ever sees their own sandboxes (consistent with
    // ListCapabilities / ListCredentials).
    match registry.list(user_id, req.include_terminated).await {
        Ok(sandboxes) => {
            conn.send(&proto::ServerFrame {
                request_id,
                body: Some(proto::server_frame::Body::SandboxList(
                    proto::SandboxListResponse {
                        sandboxes: sandboxes.iter().map(sandbox_to_summary).collect(),
                    },
                )),
            })
            .await?;
        }
        Err(e) => map_sandbox_error_to_wire(conn, request_id, e).await?,
    }
    Ok(())
}

/// Handles `SandboxGet`: an owner-opacity single-row read (no capability gate;
/// non-owned ids answer `not_found`).
pub(crate) async fn handle_sandbox_get(
    ctx: &mut DispatchCtx<'_>,
    req: proto::SandboxGetRequest,
) -> Result<(), KernelError> {
    let kernel: &Kernel = ctx.kernel;
    let conn = &mut *ctx.conn;
    let request_id = ctx.request_id;
    let user_id = ctx.user.id;
    let Some(registry) = kernel.sandbox_registry.as_ref() else {
        send_error(
            conn,
            request_id,
            error_codes::UNAVAILABLE,
            "sandbox backend not available on this host",
        )
        .await?;
        return Ok(());
    };
    let Some(sandbox_id) = parse_sandbox_id(&req.sandbox_id) else {
        send_error(
            conn,
            request_id,
            error_codes::BAD_REQUEST,
            "sandbox_id is not a UUID",
        )
        .await?;
        return Ok(());
    };
    let Some(sandbox) = load_owned_sandbox(registry, conn, request_id, user_id, sandbox_id).await?
    else {
        return Ok(());
    };
    conn.send(&proto::ServerFrame {
        request_id,
        body: Some(proto::server_frame::Body::SandboxGet(
            proto::SandboxGetResponse {
                sandbox: Some(sandbox_to_summary(&sandbox)),
            },
        )),
    })
    .await?;
    Ok(())
}

/// v1.0/3.8: page the `network_connections` table for the caller's
/// recent egress events, newest-first. Owner-scoped at the store layer
/// (no capability gate — a caller only ever sees their own sandboxes'
/// events, consistent with [`handle_sandbox_list`]). An empty
/// `sandbox_id` spans all the caller's sandboxes; a non-empty one must
/// be a UUID. `limit` is clamped to [`MAX_QUERY_LIMIT`].
pub(crate) async fn handle_list_recent_network_events(
    ctx: &mut DispatchCtx<'_>,
    req: proto::ListRecentNetworkEventsRequest,
) -> Result<(), KernelError> {
    let kernel: &Kernel = ctx.kernel;
    let conn = &mut *ctx.conn;
    let request_id = ctx.request_id;
    let user_id = ctx.user.id;
    let Some(registry) = kernel.sandbox_registry.as_ref() else {
        send_error(
            conn,
            request_id,
            error_codes::UNAVAILABLE,
            "sandbox backend not available on this host",
        )
        .await?;
        return Ok(());
    };
    // Empty filter = all the caller's sandboxes; a non-empty non-UUID is
    // a client error.
    let sandbox_filter = if req.sandbox_id.is_empty() {
        None
    } else {
        match parse_sandbox_id(&req.sandbox_id) {
            Some(id) => Some(id),
            None => {
                send_error(
                    conn,
                    request_id,
                    error_codes::BAD_REQUEST,
                    "sandbox_id is not a UUID",
                )
                .await?;
                return Ok(());
            }
        }
    };
    let after = if req.after_event_id.is_empty() {
        None
    } else {
        Some(req.after_event_id.as_str())
    };
    let limit = if req.limit == 0 {
        MAX_QUERY_LIMIT
    } else {
        req.limit.min(MAX_QUERY_LIMIT)
    };

    match registry
        .list_recent_network_events(user_id, sandbox_filter, after, limit)
        .await
    {
        Ok(rows) => {
            conn.send(&proto::ServerFrame {
                request_id,
                body: Some(proto::server_frame::Body::ListRecentNetworkEvents(
                    proto::ListRecentNetworkEventsResponse {
                        events: rows.iter().map(network_row_to_proto).collect(),
                    },
                )),
            })
            .await?;
        }
        Err(e) => map_sandbox_error_to_wire(conn, request_id, e).await?,
    }
    Ok(())
}

/// Map a stored `network_connections` row to its wire shape. NULL
/// `recipe_id` / `reason` / `ended_at` become the empty string, per the
/// proto's documented "empty when …" convention.
pub(crate) fn network_row_to_proto(r: &NetworkConnectionRow) -> proto::NetworkEvent {
    proto::NetworkEvent {
        event_id: r.event_id.clone(),
        sandbox_id: r.sandbox_id.0.to_string(),
        recipe_id: r.recipe_id.clone().unwrap_or_default(),
        destination_host: r.destination_host.clone(),
        destination_port: u32::from(r.destination_port),
        protocol: r.protocol.clone(),
        decision: r.decision.clone(),
        reason: r.reason.clone().unwrap_or_default(),
        bytes_uploaded: r.bytes_uploaded,
        bytes_downloaded: r.bytes_downloaded,
        started_at: r.started_at.clone(),
        ended_at: r.ended_at.clone().unwrap_or_default(),
    }
}

/// Handles `SandboxExec`: gated on a supplied `SandboxExec` capability whose
/// name patterns cover the resolved sandbox name (lattice subsumption), after
/// the owner-opacity load.
///
/// The exec is awaited inline, so the connection is watched meanwhile
/// ([`await_watching_client`], `owed/release-readiness/t13/03`): returns
/// `Some` when the client went away (or the daemon is shutting down)
/// before the exec ended; the exec was stopped and nothing was written.
pub(crate) async fn handle_sandbox_exec(
    ctx: &mut DispatchCtx<'_>,
    req: proto::SandboxExecRequest,
) -> Result<Option<ExecStopCause>, KernelError> {
    let kernel: &Kernel = ctx.kernel;
    let conn = &mut *ctx.conn;
    let request_id = ctx.request_id;
    let user_id = ctx.user.id;
    let session_id = ctx.session_id;
    let Some(registry) = kernel.sandbox_registry.as_ref() else {
        send_error(
            conn,
            request_id,
            error_codes::UNAVAILABLE,
            "sandbox backend not available on this host",
        )
        .await?;
        return Ok(None);
    };
    let Some(sandbox_id) = parse_sandbox_id(&req.sandbox_id) else {
        send_error(
            conn,
            request_id,
            error_codes::BAD_REQUEST,
            "sandbox_id is not a UUID",
        )
        .await?;
        return Ok(None);
    };
    let Some(sandbox) = load_owned_sandbox(registry, conn, request_id, user_id, sandbox_id).await?
    else {
        return Ok(None);
    };
    // The exec capability is scoped to sandbox *names* (glob patterns);
    // build the required grant from the resolved name so a held
    // `SandboxExec{["*"]}` or `{[name]}` subsumes it via the lattice.
    let required = CapabilityGrant::SandboxExec {
        sandbox_patterns: vec![sandbox.name.clone()],
    };
    let Some(pass) = check_supplied_capability(
        kernel,
        conn,
        request_id,
        user_id,
        session_id,
        &req.exec_capability_id,
        &required,
        "sandbox_exec",
    )
    .await?
    else {
        return Ok(None);
    };
    let command = match sandbox_codec::decode_exec_command(&req.command_payload) {
        Ok(c) => c,
        Err(_) => {
            send_error(
                conn,
                request_id,
                error_codes::BAD_REQUEST,
                "command_payload could not be decoded",
            )
            .await?;
            return Ok(None);
        }
    };
    let stop = ExecStop::new();
    let (result, gone) = await_watching_client(
        conn,
        ctx.shutdown,
        &stop,
        registry.exec_in_until(pass, sandbox_id, command, stop.clone()),
    )
    .await;
    answer_after_watch(gone, &stop, async {
        match result {
            Ok(report) => {
                conn.send(&proto::ServerFrame {
                    request_id,
                    body: Some(proto::server_frame::Body::SandboxExec(
                        proto::SandboxExecResponse {
                            report_payload: sandbox_codec::encode_execution_report(&report),
                        },
                    )),
                })
                .await?;
            }
            Err(e) => map_sandbox_error_to_wire(conn, request_id, e).await?,
        }
        Ok(())
    })
    .await
}

/// `SandboxAttach` (tag 91, v1.0/8.1): start an interactive PTY exec
/// and mode-switch this connection into its duplex relay.
///
/// The gate chain is [`handle_sandbox_exec`]'s verbatim — registry
/// guard, sandbox-id parse, owner-opacity load, a `SandboxExec`
/// capability whose name patterns cover the target — so attach grants
/// exactly the authority exec already grants; the mode-switched
/// connection downstream adds none (the client can express only
/// terminal bytes + resizes, and never names an exec). On success the
/// OK response is sent and the connection becomes the PTY relay until
/// the session ends; returns `Ok(true)` once the door has begun to send
/// that OK (the caller must then exit the dispatch loop). Every refusal answers an
/// Error frame BEFORE any switch and returns `Ok(false)` with the
/// connection still in RPC mode.
pub(crate) async fn handle_sandbox_attach(
    ctx: &mut DispatchCtx<'_>,
    req: proto::SandboxAttachRequest,
) -> Result<bool, KernelError> {
    let kernel: &Kernel = ctx.kernel;
    let conn = &mut *ctx.conn;
    let request_id = ctx.request_id;
    let user_id = ctx.user.id;
    let session_id = ctx.session_id;
    let shutdown = ctx.shutdown;
    let Some(registry) = kernel.sandbox_registry.as_ref() else {
        send_error(
            conn,
            request_id,
            error_codes::UNAVAILABLE,
            "sandbox backend not available on this host",
        )
        .await?;
        return Ok(false);
    };
    let Some(sandbox_id) = parse_sandbox_id(&req.sandbox_id) else {
        send_error(
            conn,
            request_id,
            error_codes::BAD_REQUEST,
            "sandbox_id is not a UUID",
        )
        .await?;
        return Ok(false);
    };
    if req.argv.is_empty() {
        send_error(
            conn,
            request_id,
            error_codes::BAD_REQUEST,
            "argv must not be empty",
        )
        .await?;
        return Ok(false);
    }
    let Some(sandbox) = load_owned_sandbox(registry, conn, request_id, user_id, sandbox_id).await?
    else {
        return Ok(false);
    };
    let required = CapabilityGrant::SandboxExec {
        sandbox_patterns: vec![sandbox.name.clone()],
    };
    // Subscribed BEFORE the check (owed/release-readiness/t13/219, the ssh
    // door's order): see `HeldCapability`.
    let mut revocations = kernel.capabilities.revocations();
    let Some(pass) = check_supplied_capability(
        kernel,
        conn,
        request_id,
        user_id,
        session_id,
        &req.exec_capability_id,
        &required,
        "sandbox_attach",
    )
    .await?
    else {
        return Ok(false);
    };
    let held = HeldCapability::new(
        kernel,
        &pass,
        required,
        session_id,
        "sandbox_attach re-check",
    );

    // Literal env only (KEY=VALUE, split on the first '='); entries
    // without '=' are dropped. Credentials never ride this surface.
    let env: Vec<(String, String)> = req
        .env
        .iter()
        .filter_map(|s| {
            s.split_once('=')
                .map(|(k, v)| (k.to_string(), v.to_string()))
        })
        .collect();
    let command = proxenos_sandbox::AttachCommand {
        argv: req.argv,
        env,
        cwd: if req.working_dir.is_empty() {
            None
        } else {
            Some(PathBuf::from(req.working_dir))
        },
        rows: req.rows,
        cols: req.cols,
        term: req.term,
    };
    let session = match registry.attach_in(pass, sandbox_id, command).await {
        Ok(s) => s,
        Err(e) => {
            map_sandbox_error_to_wire(conn, request_id, e).await?;
            return Ok(false);
        }
    };

    // A revocation or expiry that landed during the start is judged before
    // the switch, so the client never types a byte under it and the refusal
    // keeps the connection in RPC mode. The program has started: its hang-up
    // goes first, so a client that is gone and cannot be answered leaves no
    // terminal behind.
    if let Err(e) = held.check_if_due(&mut revocations).await {
        hang_up_detached(session);
        map_capability_error_to_wire(conn, request_id, e).await?;
        return Ok(false);
    }

    let refused = async {
        let refusal = held.refusal(revocations).await;
        let reason = refusal.map_or_else(
            || "the capability engine is gone".to_owned(),
            |e| e.to_string(),
        );
        tracing::warn!(
            sandbox = %sandbox_id.0,
            capability = %held.capability().0,
            reason,
            "a live attach lost its SandboxExec capability; hanging the terminal up"
        );
    };
    switch_to_attach_relay(conn, request_id, session, shutdown, refused).await?;
    Ok(true)
}

/// The mode switch, then the relay: after the OK frame, the connection carries
/// AttachClientFrame / AttachServerFrame until close. The program has started
/// already, so every way out without a relay hangs it up. The OK waits for as
/// long as a client that does not read leaves no room for it: a refusal or a
/// shutdown ends that wait too, and the connection then closes, because a part
/// of the OK may be out.
async fn switch_to_attach_relay(
    conn: &mut Connection,
    request_id: u64,
    session: proxenos_sandbox::AttachSession,
    shutdown: &CancellationToken,
    refused: impl std::future::Future<Output = ()>,
) -> Result<(), KernelError> {
    tokio::pin!(refused);
    let ok = proto::ServerFrame {
        request_id,
        body: Some(proto::server_frame::Body::SandboxAttach(
            proto::SandboxAttachResponse {},
        )),
    };
    let sent = tokio::select! {
        biased;
        sent = conn.send(&ok) => Some(sent),
        _ = shutdown.cancelled() => None,
        () = &mut refused => None,
    };
    match sent {
        Some(Ok(())) => {
            run_attach_relay(conn, session, shutdown, refused).await;
            Ok(())
        }
        // The client left during the start.
        Some(Err(e)) => {
            hang_up_detached(session);
            Err(e.into())
        }
        None => {
            hang_up_detached(session);
            Ok(())
        }
    }
}

/// Release `session`, then queue its hang-up on a task of its own, for a door
/// that must not wait: the hang-up can wait for room in the sandbox's outgoing
/// FIFO (owed/release-readiness/t13/155). The task ends once the hang-up is
/// queued or the control channel is gone.
fn hang_up_detached(session: proxenos_sandbox::AttachSession) {
    let input = session.input();
    drop(session);
    tokio::spawn(async move { input.close().await });
}

/// The post-switch duplex relay: session events → `AttachServerFrame`s
/// (output, then the final exit), client frames → the attach session
/// (stdin bytes, resizes). Ends when the child exits (exit frame sent,
/// connection closes after return), the client disconnects (PTY hangup
/// via `close()` — in-guest SIGHUP; no reattach in v1.0), the sandbox
/// dies (event stream ends, once the downstream loop is not waiting to
/// send to a client that does not read: owed/release-readiness/t13/155),
/// the daemon shuts down, or `refused` resolves: the attach's capability was
/// refused on a check after a revocation or at its expiry
/// (owed/release-readiness/t13/219). A refusal ends both directions and
/// returns at once, so the connection closes even while the hang-up waits
/// for room in the FIFO ([`hang_up_detached`]).
///
/// Each direction is its own loop over the connection's split halves, in
/// this one task, with shutdown first and the first loop to end ending
/// the other — the ssh door's `run_ssh_relay` shape (`dispatch/ssh.rs`).
/// Input that meets a dead control channel does not end the relay: the
/// upstream loop stops reading and waits, and the downstream loop ends it
/// once it has sent the output and the exit already queued (or the stream
/// ends). Ending there would drop the downstream loop mid-send.
/// Every hang-up (the client gone, a failed send to it, shutdown) is queued
/// only once both loops have ended and the session is released (t13/155:
/// queued with the session held, a hang-up that met a full outgoing FIFO
/// waited on a guest whose output nobody read).
/// One loop doing both stalled (t13/151): with a large input already sent,
/// a program that writes its output before it reads its input fills the
/// attach's event channel while the relay waits to queue more input on
/// the sandbox's full outgoing FIFO; the owner's reader then waits on that
/// full channel, the guest's output backs up, and the program never
/// reaches the input that would free the FIFO.
pub(crate) async fn run_attach_relay(
    conn: &mut Connection,
    mut session: proxenos_sandbox::AttachSession,
    shutdown: &CancellationToken,
    refused: impl std::future::Future<Output = ()>,
) {
    let input = session.input();
    // `None` = refused.
    let hang_up = {
        let (mut client_tx, mut client_rx) = conn.split();
        let downstream = async {
            loop {
                match session.next_event().await {
                    Some(proxenos_sandbox::AttachEvent::Output(chunk)) => {
                        let frame = proto::AttachServerFrame {
                            body: Some(proto::attach_server_frame::Body::OutputChunk(chunk)),
                        };
                        if client_tx.send(&frame).await.is_err() {
                            return true;
                        }
                    }
                    Some(proxenos_sandbox::AttachEvent::Exit { exit_code, signal }) => {
                        let frame = proto::AttachServerFrame {
                            body: Some(proto::attach_server_frame::Body::Exit(proto::AttachExit {
                                exit_code,
                                signal,
                            })),
                        };
                        let _ = client_tx.send(&frame).await;
                        return false;
                    }
                    // The control channel died (sandbox teardown): nothing
                    // more can arrive; the connection closing on return is
                    // the client's signal.
                    None => return false,
                }
            }
        };
        let upstream = async {
            loop {
                match client_rx.recv::<proto::AttachClientFrame>().await {
                    Ok(Some(frame)) => {
                        let forwarded = match frame.body {
                            Some(proto::attach_client_frame::Body::StdinChunk(chunk)) => {
                                input.send_stdin(chunk).await
                            }
                            Some(proto::attach_client_frame::Body::Resize(r)) => {
                                input.resize(r.rows, r.cols).await
                            }
                            None => Ok(()),
                        };
                        // A dead control channel: stop reading the client and
                        // leave the end to downstream, which still owes it the
                        // queued output and the exit (or sees the stream end).
                        if forwarded.is_err() {
                            std::future::pending::<()>().await;
                        }
                    }
                    // Client gone (clean EOF or error): hang the PTY up.
                    Ok(None) | Err(_) => return true,
                }
            }
        };
        tokio::pin!(downstream, upstream, refused);
        tokio::select! {
            biased;
            _ = shutdown.cancelled() => Some(true),
            () = &mut refused => None,
            hang_up = &mut downstream => Some(hang_up),
            hang_up = &mut upstream => Some(hang_up),
        }
    };
    let Some(hang_up) = hang_up else {
        hang_up_detached(session);
        return;
    };
    // The session, and with it the attach's event receiver, goes before the
    // hang-up is queued (t13/155): the hang-up can wait on a full outgoing
    // FIFO, and a receiver nobody reads would hold the owner's reader on a
    // full event channel, so the guest's output, and the FIFO with it,
    // would never drain. Dropped, the reader's sends to it fail at once.
    drop(session);
    if hang_up {
        input.close().await;
    }
}

/// Map a [`SandboxError`] onto one of the eight append-only wire
/// codes. `CapabilityDenied` delegates to the capability mapper for a
/// precise code; everything internal collapses to `internal`.
pub(crate) async fn map_sandbox_error_to_wire(
    conn: &mut Connection,
    request_id: u64,
    err: SandboxError,
) -> Result<(), KernelError> {
    let (code, message) = sandbox_error_wire_code(&err);
    send_error(conn, request_id, code, &message).await?;
    Ok(())
}

/// Pure half of [`map_sandbox_error_to_wire`] (v1.0/8.2).
/// `CapabilityDenied` delegates to the capability table for a precise
/// code; everything internal collapses to `internal`.
pub(crate) fn sandbox_error_wire_code(err: &SandboxError) -> (&'static str, String) {
    match err {
        SandboxError::CapabilityDenied(ce) => capability_error_wire_code(ce),
        SandboxError::NotFound => (error_codes::NOT_FOUND, "sandbox not found".to_string()),
        SandboxError::AlreadyTerminated => (
            error_codes::NOT_FOUND,
            "sandbox already terminated".to_string(),
        ),
        SandboxError::FeatureUnsupported(m) => (
            error_codes::BAD_REQUEST,
            format!("feature not supported: {m}"),
        ),
        // The isolation-tier refusal is `unavailable`, not
        // `bad_request`: the request is well-formed, the HOST lacks
        // the tier (byzantion/8.1, ADR 0023 — the message names the
        // missing prerequisite and the remedy).
        SandboxError::TierUnavailable(m) => (
            error_codes::UNAVAILABLE,
            format!("isolation tier unavailable: {m}"),
        ),
        SandboxError::ResourceUnavailable(m) => (
            error_codes::UNAVAILABLE,
            format!("sandbox resource unavailable: {m}"),
        ),
        SandboxError::InvalidLimits(m) => (
            error_codes::BAD_REQUEST,
            format!("invalid resource limits: {m}"),
        ),
        SandboxError::InvalidSpec(m) => (
            error_codes::BAD_REQUEST,
            format!("invalid sandbox spec: {m}"),
        ),
        SandboxError::KindMismatch { .. } => (
            error_codes::BAD_REQUEST,
            "operation does not apply to this sandbox kind".to_string(),
        ),
        // Backend / CredentialInjection / Storage + future
        // #[non_exhaustive] variants are internal failures.
        other => {
            tracing::warn!(error = %other, "internal sandbox error");
            (error_codes::INTERNAL, "internal error".to_string())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use proxenos_sandbox::SandboxKind;

    #[test]
    fn sandbox_error_wire_codes_are_the_pinned_table() {
        use SandboxError as E;
        let cases: Vec<(E, &str, &str)> = vec![
            (
                E::CapabilityDenied(CapabilityError::Revoked),
                error_codes::REVOKED,
                "capability revoked",
            ),
            (E::NotFound, error_codes::NOT_FOUND, "sandbox not found"),
            (
                E::AlreadyTerminated,
                error_codes::NOT_FOUND,
                "sandbox already terminated",
            ),
            (
                E::FeatureUnsupported("reattach".into()),
                error_codes::BAD_REQUEST,
                "feature not supported: reattach",
            ),
            // The tier refusal is unavailable, NOT bad_request: the request
            // is well-formed; the HOST lacks the tier (byzantion/8.1).
            (
                E::TierUnavailable("no KVM".into()),
                error_codes::UNAVAILABLE,
                "isolation tier unavailable: no KVM",
            ),
            (
                E::ResourceUnavailable("9p share descriptor budget exhausted".into()),
                error_codes::UNAVAILABLE,
                "sandbox resource unavailable: 9p share descriptor budget exhausted",
            ),
            (
                E::InvalidLimits("pids_max is zero".into()),
                error_codes::BAD_REQUEST,
                "invalid resource limits: pids_max is zero",
            ),
            (
                E::InvalidSpec("env entry \"X\" cannot ride a kernel command line".into()),
                error_codes::BAD_REQUEST,
                "invalid sandbox spec: env entry \"X\" cannot ride a kernel command line",
            ),
            (
                E::KindMismatch {
                    operation: "exec_in",
                    expected: SandboxKind::NativeLinux,
                    actual: SandboxKind::WasmInstance,
                },
                error_codes::BAD_REQUEST,
                "operation does not apply to this sandbox kind",
            ),
        ];
        for (err, want_code, want_msg) in &cases {
            let (code, msg) = sandbox_error_wire_code(err);
            assert_eq!(&code, want_code, "{err:?}");
            assert_eq!(&msg, want_msg, "{err:?}");
        }
        // The log label (Display) and the wire label agree for InvalidSpec, so
        // one grep finds a spec refusal in either (#660 review).
        let spec = E::InvalidSpec("x".into());
        assert_eq!(spec.to_string(), sandbox_error_wire_code(&spec).1);
    }

    #[test]
    fn create_refusal_wire_codes_are_the_pinned_table() {
        use crate::sandbox_create::CreateRefusal as R;
        let cases: Vec<(R, &str, &str)> = vec![
            (
                R::BadRequest("mitm_enabled is not supported"),
                error_codes::BAD_REQUEST,
                "mitm_enabled is not supported",
            ),
            (
                R::CapabilityNotFound,
                error_codes::NOT_FOUND,
                "capability not found",
            ),
            (
                R::Capability(CapabilityError::GrantExceeded),
                error_codes::PERMISSION_DENIED,
                "requested grant exceeds capability",
            ),
            (
                R::Unavailable,
                error_codes::UNAVAILABLE,
                "sandbox backend not available on this host",
            ),
            (
                R::SharedPath(proxenos_ipc::SharedPathError::Unreadable {
                    path: "/h/u".into(),
                    part: "/h".into(),
                    source: std::io::ErrorKind::PermissionDenied.into(),
                }),
                error_codes::BAD_REQUEST,
                "cannot share \"/h/u\" with the sandbox: \"/h\" cannot be checked: permission \
                 denied",
            ),
            (
                R::Sandbox(SandboxError::NotFound),
                error_codes::NOT_FOUND,
                "sandbox not found",
            ),
        ];
        for (refusal, want_code, want_msg) in &cases {
            let (code, msg) = create_refusal_wire_code(refusal);
            assert_eq!(&code, want_code, "{refusal:?}");
            assert_eq!(&msg, want_msg, "{refusal:?}");
        }
    }

    #[test]
    fn signal_strings_are_the_six_discriminants() {
        assert_eq!(signal_from_str("term"), Some(Signal::Term));
        assert_eq!(signal_from_str("kill"), Some(Signal::Kill));
        assert_eq!(signal_from_str("int"), Some(Signal::Int));
        assert_eq!(signal_from_str("hup"), Some(Signal::Hup));
        assert_eq!(signal_from_str("usr1"), Some(Signal::Usr1));
        assert_eq!(signal_from_str("usr2"), Some(Signal::Usr2));
        assert_eq!(signal_from_str("sigterm"), None);
    }

    #[test]
    fn parse_sandbox_id_accepts_uuids_and_refuses_garbage() {
        let id = Uuid::new_v4();
        assert_eq!(parse_sandbox_id(&id.to_string()), Some(SandboxId(id)));
        assert_eq!(parse_sandbox_id("nope"), None);
    }

    /// t13/151 (P2): the attach relay reads the sandbox's output while
    /// the client's input waits for room on the outgoing FIFO. The full
    /// daemon path — `run_attach_relay` over a real `LiveControlChannel`,
    /// the client's sends and reads on separate halves, a guest whose
    /// program writes all its output before it reads any input — must
    /// deliver all output and the exit. A relay that does both directions
    /// in one loop waits in `send_stdin` on the FIFO the unread input has
    /// filled, the owner task then waits on the attach's full event
    /// channel, and the program never gets to its input. (A guest that
    /// echoes each input chunk at once does not stall a one-loop relay once
    /// the owner task is split: one guest read frees the FIFO slot the
    /// relay waits on before the event channel can fill.)
    #[cfg(unix)]
    #[tokio::test]
    async fn attach_relay_reads_output_while_input_waits() {
        use proxenos_audit::AuditLog;
        use proxenos_proto::sandbox_control::sandbox_control_frame::Body as ScfBody;
        use proxenos_proto::sandbox_control::{ExitFrame, PtyOutput, SandboxControlFrame};
        use proxenos_sandbox::backend::control_channel::LiveControlChannel;
        use std::time::Duration;

        const INPUT_BYTES: usize = 4 * 1024 * 1024;
        const OUTPUT_BYTES: usize = 4 * 1024 * 1024;
        const CHUNK_BYTES: usize = 4 * 1024;
        const EXEC_ID: i64 = 21;

        // The audit rows have no seeded identity behind them; the attach's
        // audit appends log their refusal and the relay is unaffected.
        let tmp = tempfile::TempDir::new().unwrap();
        let store = proxenos_store::Store::open(tmp.path()).await.unwrap();
        let audit: Arc<dyn AuditLog> = Arc::new(
            proxenos_audit::SqliteAuditLog::open(store.pool().clone())
                .await
                .unwrap(),
        );
        let sandbox_id = SandboxId(Uuid::new_v4());

        let (daemon_side, guest_side) = tokio::net::UnixStream::pair().unwrap();
        let channel = LiveControlChannel::spawn(
            sandbox_id,
            Connection::from_uds_server(daemon_side).unwrap(),
            None,
            None,
        );
        let mut guest = Connection::from_uds_server(guest_side).unwrap();
        let session = channel
            .start_attach(
                sandbox_id,
                EXEC_ID,
                &proxenos_sandbox::AttachCommand {
                    argv: vec!["/bin/cat".into()],
                    env: vec![],
                    cwd: None,
                    rows: 24,
                    cols: 80,
                    term: String::new(),
                },
                audit,
                "cap".into(),
            )
            .await
            .expect("start_attach");

        // The program writes all its output BEFORE it reads any input (a
        // banner, a file), while the client has already sent more input
        // than the FIFO and the sockets hold.
        let guest_task = tokio::spawn(async move {
            let _ = guest.recv::<SandboxControlFrame>().await; // ExecRequest
            for _ in 0..OUTPUT_BYTES / CHUNK_BYTES {
                let out = SandboxControlFrame {
                    body: Some(ScfBody::PtyOutput(PtyOutput {
                        exec_id: EXEC_ID,
                        chunk: vec![b'o'; CHUNK_BYTES],
                    })),
                };
                if guest.send(&out).await.is_err() {
                    return;
                }
            }
            let mut seen = 0;
            while seen < INPUT_BYTES {
                let Ok(Some(frame)) = guest.recv::<SandboxControlFrame>().await else {
                    return;
                };
                if let Some(ScfBody::PtyInput(input)) = frame.body {
                    seen += input.chunk.len();
                }
            }
            let exit = SandboxControlFrame {
                body: Some(ScfBody::ExitFrame(ExitFrame {
                    exec_id: EXEC_ID,
                    exit_code: 0,
                    signal: 0,
                })),
            };
            let _ = guest.send(&exit).await;
            let _ = guest.recv::<SandboxControlFrame>().await;
        });

        let (relay_side, client_side) = tokio::net::UnixStream::pair().unwrap();
        let shutdown = CancellationToken::new();
        let relay_task = tokio::spawn({
            let shutdown = shutdown.clone();
            async move {
                let mut conn = Connection::from_uds_server(relay_side).unwrap();
                run_attach_relay(&mut conn, session, &shutdown, std::future::pending()).await;
            }
        });

        let mut client = Connection::from_uds_server(client_side).unwrap();
        let outcome = tokio::time::timeout(Duration::from_secs(20), async {
            let (mut tx, mut rx) = client.split();
            let send_all = async {
                for _ in 0..INPUT_BYTES / CHUNK_BYTES {
                    let frame = proto::AttachClientFrame {
                        body: Some(proto::attach_client_frame::Body::StdinChunk(vec![
                            b'z';
                            CHUNK_BYTES
                        ])),
                    };
                    if tx.send(&frame).await.is_err() {
                        return;
                    }
                }
            };
            let read_all = async {
                let mut output = 0usize;
                loop {
                    match rx.recv::<proto::AttachServerFrame>().await {
                        Ok(Some(frame)) => match frame.body {
                            Some(proto::attach_server_frame::Body::OutputChunk(chunk)) => {
                                output += chunk.len();
                            }
                            Some(proto::attach_server_frame::Body::Exit(exit)) => {
                                return (output, Some((exit.exit_code, exit.signal)));
                            }
                            _ => {}
                        },
                        _ => return (output, None),
                    }
                }
            };
            tokio::join!(send_all, read_all).1
        })
        .await;
        shutdown.cancel();
        relay_task.abort();
        guest_task.abort();
        let (output, exit) = outcome.expect(
            "the attach stalled: the relay stopped reading output while it waited to queue input",
        );
        assert_eq!(output, OUTPUT_BYTES, "every output byte reaches the client");
        assert_eq!(exit, Some((0, 0)), "the exit follows the output");
    }

    #[cfg(unix)]
    const RIG_EXEC_ID: i64 = 31;
    #[cfg(unix)]
    const HANG_UP_DEADLINE: std::time::Duration = std::time::Duration::from_secs(5);

    /// One attach relay over a real `LiveControlChannel`, for the relay's
    /// ends (#929's review). `guest` is the sandbox end, raw so a test can
    /// write a frame that does not decode; `client` is the attach client.
    #[cfg(unix)]
    struct Rig {
        _tmp: tempfile::TempDir,
        _store: proxenos_store::Store,
        channel: proxenos_sandbox::backend::control_channel::LiveControlChannel,
        guest: tokio::net::UnixStream,
        client: Connection,
        shutdown: CancellationToken,
        /// Resolves the relay's `refused`.
        refuse: CancellationToken,
        relay: tokio::task::JoinHandle<()>,
    }

    #[cfg(unix)]
    fn cat_command() -> proxenos_sandbox::AttachCommand {
        proxenos_sandbox::AttachCommand {
            argv: vec!["/bin/cat".into()],
            env: vec![],
            cwd: None,
            rows: 24,
            cols: 80,
            term: String::new(),
        }
    }

    #[cfg(unix)]
    impl Rig {
        /// The relay alone, past its OK.
        async fn start() -> Rig {
            let (relay_side, client_side) = tokio::net::UnixStream::pair().unwrap();
            Rig::start_over(relay_side, client_side, false).await
        }

        /// The OK and the relay, toward a client that reads nothing
        /// ([`full_client_socket`]).
        async fn start_with_a_full_client() -> Rig {
            let (relay_side, client_side) = full_client_socket();
            Rig::start_over(relay_side, client_side, true).await
        }

        async fn start_over(
            relay_side: tokio::net::UnixStream,
            client_side: tokio::net::UnixStream,
            with_ok: bool,
        ) -> Rig {
            use proxenos_sandbox::backend::control_channel::LiveControlChannel;

            let tmp = tempfile::TempDir::new().unwrap();
            let store = proxenos_store::Store::open(tmp.path()).await.unwrap();
            let audit: Arc<dyn proxenos_audit::AuditLog> = Arc::new(
                proxenos_audit::SqliteAuditLog::open(store.pool().clone())
                    .await
                    .unwrap(),
            );
            let sandbox_id = SandboxId(Uuid::new_v4());
            let (daemon_side, guest) = tokio::net::UnixStream::pair().unwrap();
            let channel = LiveControlChannel::spawn(
                sandbox_id,
                Connection::from_uds_server(daemon_side).unwrap(),
                None,
                None,
            );
            let session = channel
                .start_attach(
                    sandbox_id,
                    RIG_EXEC_ID,
                    &cat_command(),
                    audit.clone(),
                    "cap".into(),
                )
                .await
                .expect("start_attach");
            let shutdown = CancellationToken::new();
            let refuse = CancellationToken::new();
            let relay = tokio::spawn({
                let shutdown = shutdown.clone();
                let refused = refuse.clone().cancelled_owned();
                async move {
                    let mut conn = Connection::from_uds_server(relay_side).unwrap();
                    if with_ok {
                        let _ =
                            switch_to_attach_relay(&mut conn, 1, session, &shutdown, refused).await;
                    } else {
                        run_attach_relay(&mut conn, session, &shutdown, refused).await;
                    }
                }
            });
            Rig {
                _tmp: tmp,
                _store: store,
                channel,
                guest,
                client: Connection::from_uds_server(client_side).unwrap(),
                shutdown,
                refuse,
                relay,
            }
        }
    }

    #[cfg(unix)]
    fn pty_output(len: usize) -> proxenos_proto::sandbox_control::SandboxControlFrame {
        use proxenos_proto::sandbox_control::sandbox_control_frame::Body as ScfBody;
        use proxenos_proto::sandbox_control::{PtyOutput, SandboxControlFrame};
        SandboxControlFrame {
            body: Some(ScfBody::PtyOutput(PtyOutput {
                exec_id: RIG_EXEC_ID,
                chunk: vec![b'o'; len],
            })),
        }
    }

    /// Whether the guest is told to hang the rig's PTY up: its frames are
    /// read until a `PtyClose` or the end of the connection.
    #[cfg(unix)]
    async fn guest_sees_hang_up(guest: &mut Connection) -> bool {
        use proxenos_proto::sandbox_control::SandboxControlFrame;
        use proxenos_proto::sandbox_control::sandbox_control_frame::Body as ScfBody;
        while let Ok(Some(frame)) = guest.recv::<SandboxControlFrame>().await {
            if let Some(ScfBody::PtyClose(close)) = frame.body {
                return close.exec_id == RIG_EXEC_ID;
            }
        }
        false
    }

    /// #929 review (F5): a client that goes (EOF) hangs the PTY up: the
    /// relay's `PtyClose` reaches the guest.
    #[cfg(unix)]
    #[tokio::test]
    async fn attach_relay_hangs_up_when_the_client_goes() {
        let rig = Rig::start().await;
        let mut guest = Connection::from_uds_server(rig.guest).unwrap();
        drop(rig.client);
        let hung_up = tokio::time::timeout(HANG_UP_DEADLINE, guest_sees_hang_up(&mut guest)).await;
        assert!(
            matches!(hung_up, Ok(true)),
            "a client that goes must hang the PTY up, got {hung_up:?}"
        );
    }

    /// #929 review (F5): a failed send to the client hangs the PTY up. The
    /// client reads nothing while the guest's output queues, so the relay is
    /// mid-send to it when it goes; the select polls the downstream loop
    /// before the upstream one, so the failed send, not the client's EOF,
    /// ends the relay.
    #[cfg(unix)]
    #[tokio::test]
    async fn attach_relay_hangs_up_when_an_output_send_fails() {
        use proxenos_proto::sandbox_control::SandboxControlFrame;
        use std::time::Duration;

        // More than the client socket holds, less than the attach's event
        // channel (64): the guest's sends never wait.
        const CHUNK_BYTES: usize = 16 * 1024;
        const CHUNKS: usize = 32;

        let rig = Rig::start().await;
        let mut guest = Connection::from_uds_server(rig.guest).unwrap();
        let _ = guest.recv::<SandboxControlFrame>().await; // ExecRequest
        for _ in 0..CHUNKS {
            guest.send(&pty_output(CHUNK_BYTES)).await.unwrap();
        }
        // Time for the relay to take the output and park sending it.
        tokio::time::sleep(Duration::from_millis(200)).await;
        drop(rig.client);
        let hung_up = tokio::time::timeout(HANG_UP_DEADLINE, guest_sees_hang_up(&mut guest)).await;
        assert!(
            matches!(hung_up, Ok(true)),
            "a failed send to the client must hang the PTY up, got {hung_up:?}"
        );
    }

    /// #929 review (F5): daemon shutdown hangs the PTY up while the client
    /// is still connected.
    #[cfg(unix)]
    #[tokio::test]
    async fn attach_relay_hangs_up_on_shutdown() {
        let rig = Rig::start().await;
        let mut guest = Connection::from_uds_server(rig.guest).unwrap();
        rig.shutdown.cancel();
        let hung_up = tokio::time::timeout(HANG_UP_DEADLINE, guest_sees_hang_up(&mut guest)).await;
        assert!(
            matches!(hung_up, Ok(true)),
            "shutdown must hang the PTY up, got {hung_up:?}"
        );
        drop(rig.client);
    }

    /// #929 review (F5): the relay ends when the control channel dies (the
    /// event stream ends without an exit), while the client is still
    /// connected and silent.
    #[cfg(unix)]
    #[tokio::test]
    async fn attach_relay_ends_when_the_control_channel_dies() {
        let rig = Rig::start().await;
        drop(rig.guest);
        let ended = tokio::time::timeout(HANG_UP_DEADLINE, rig.relay).await;
        assert!(
            matches!(ended, Ok(Ok(()))),
            "the relay must end when the control channel dies, got {ended:?}"
        );
        drop(rig.client);
    }

    /// #929 review (F2): input that meets a dead control channel does not
    /// cost the client the output and the exit already queued. The guest
    /// sends its output and its exit, then a frame that does not decode, so
    /// the owner ends with them queued on the attach while the relay is still
    /// sending them to a client that has not read yet. The client then types:
    /// its forward fails, and it must still receive every output byte and
    /// the exit.
    #[cfg(unix)]
    #[tokio::test]
    async fn attach_relay_delivers_queued_output_after_input_meets_a_dead_channel() {
        use prost::Message as _;
        use proxenos_proto::sandbox_control::sandbox_control_frame::Body as ScfBody;
        use proxenos_proto::sandbox_control::{ExitFrame, SandboxControlFrame};
        use std::time::Duration;
        use tokio::io::AsyncWriteExt;

        // More than the client socket holds, less than the attach's event
        // channel (64), so the owner reads it all before the bad frame.
        const CHUNK_BYTES: usize = 16 * 1024;
        const CHUNKS: usize = 32;

        let mut rig = Rig::start().await;
        let mut wire = Vec::new();
        let mut push = |frame: &SandboxControlFrame| {
            let body = frame.encode_to_vec();
            wire.extend_from_slice(&(body.len() as u32).to_be_bytes());
            wire.extend_from_slice(&body);
        };
        for _ in 0..CHUNKS {
            push(&pty_output(CHUNK_BYTES));
        }
        push(&SandboxControlFrame {
            body: Some(ScfBody::ExitFrame(ExitFrame {
                exec_id: RIG_EXEC_ID,
                exit_code: 0,
                signal: 0,
            })),
        });
        // A length prefix and a body that is not a `SandboxControlFrame`;
        // the guest end stays open, so the owner ends on its reader alone.
        wire.extend_from_slice(&[0, 0, 0, 2, 0x0A, 0x05]);
        rig.guest.write_all(&wire).await.unwrap();

        // The owner has ended once its FIFO's receiver is dropped: a
        // forward then fails, which is all this pin needs.
        let dead = tokio::time::timeout(HANG_UP_DEADLINE, async {
            while !rig.channel.outgoing.is_closed() {
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
        })
        .await;
        assert!(
            dead.is_ok(),
            "the owner never ended: the test means nothing"
        );

        let (mut tx, mut rx) = rig.client.split();
        tx.send(&proto::AttachClientFrame {
            body: Some(proto::attach_client_frame::Body::StdinChunk(b"z".to_vec())),
        })
        .await
        .unwrap();
        // Time for the relay to read the input and find the channel dead.
        tokio::time::sleep(Duration::from_millis(100)).await;

        let outcome = tokio::time::timeout(Duration::from_secs(10), async {
            let mut output = 0usize;
            loop {
                match rx.recv::<proto::AttachServerFrame>().await {
                    Ok(Some(frame)) => match frame.body {
                        Some(proto::attach_server_frame::Body::OutputChunk(chunk)) => {
                            output += chunk.len();
                        }
                        Some(proto::attach_server_frame::Body::Exit(exit)) => {
                            return (output, Some((exit.exit_code, exit.signal)));
                        }
                        _ => {}
                    },
                    _ => return (output, None),
                }
            }
        })
        .await
        .expect("the relay neither finished nor ended");
        assert_eq!(
            outcome,
            (CHUNK_BYTES * CHUNKS, Some((0, 0))),
            "the queued output and the exit must reach the client"
        );
    }

    /// t13/155 part 1: brings the rig to a full outgoing FIFO with the guest
    /// blocked sending output. The guest writes more output than the owner
    /// can take while the attach's events go unread, and reads nothing until
    /// those writes complete; the client types and never reads, so its input
    /// fills the FIFO behind a guest socket nobody reads. It waits until the
    /// FIFO has no room while the guest is still in its send loop (a flag it
    /// sets once its sends are done: after them it reads the FIFO, so a full
    /// FIFO then says nothing of a blocked guest), and fails if that never
    /// happens. Returns the guest's task, which then reports whether it
    /// sees the hang-up, the client's typing task, which holds the client
    /// until it is aborted, the control channel, kept alive, and the flag,
    /// for the pin to check again just before its trigger.
    #[cfg(unix)]
    async fn fill_fifo_with_the_guest_blocked(
        rig: Rig,
    ) -> (
        tokio::task::JoinHandle<bool>,
        tokio::task::JoinHandle<()>,
        CancellationToken,
        tokio::task::JoinHandle<()>,
        proxenos_sandbox::backend::control_channel::LiveControlChannel,
        std::sync::Arc<std::sync::atomic::AtomicBool>,
    ) {
        use std::time::Duration;

        // 4 MiB: far more than the attach's event channel (64), the client
        // socket and the daemon's end of the guest socket hold together.
        const CHUNK_BYTES: usize = 16 * 1024;
        const GUEST_CHUNKS: usize = 256;

        let sent = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let guest_sent = sent.clone();
        let guest = tokio::spawn(async move {
            let mut guest = Connection::from_uds_server(rig.guest).unwrap();
            for _ in 0..GUEST_CHUNKS {
                if guest.send(&pty_output(CHUNK_BYTES)).await.is_err() {
                    return false;
                }
            }
            guest_sent.store(true, std::sync::atomic::Ordering::Relaxed);
            guest_sees_hang_up(&mut guest).await
        });
        let mut client = rig.client;
        let typing = tokio::spawn(async move {
            let chunk = proto::AttachClientFrame {
                body: Some(proto::attach_client_frame::Body::StdinChunk(vec![
                    b'z';
                    CHUNK_BYTES
                ])),
            };
            while client.send(&chunk).await.is_ok() {}
        });
        let channel = rig.channel;
        let filled = tokio::time::timeout(HANG_UP_DEADLINE, async {
            while channel.outgoing.capacity() != 0
                || sent.load(std::sync::atomic::Ordering::Relaxed)
                || guest.is_finished()
            {
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
        })
        .await;
        assert!(
            filled.is_ok(),
            "the FIFO never filled: the test means nothing"
        );
        (guest, typing, rig.shutdown, rig.relay, channel, sent)
    }

    /// t13/155 part 1: a client that goes while the outgoing FIFO is full and
    /// the guest is blocked sending output still hangs the PTY up. The relay
    /// releases the attach session before it queues the `PtyClose`, so the
    /// owner's reader drains the guest's output and the guest reads the FIFO
    /// free.
    #[cfg(unix)]
    #[tokio::test]
    async fn attach_relay_hangs_up_a_full_fifo_when_the_client_goes() {
        let rig = Rig::start().await;
        let (guest, typing, _shutdown, relay, _channel, sent) =
            fill_fifo_with_the_guest_blocked(rig).await;
        assert!(
            !sent.load(std::sync::atomic::Ordering::Relaxed),
            "the guest finished sending before the client went: the test means nothing"
        );
        typing.abort();
        let _ = typing.await;
        let hung_up = tokio::time::timeout(HANG_UP_DEADLINE, guest).await;
        relay.abort();
        assert!(
            matches!(hung_up, Ok(Ok(true))),
            "a client that goes with the FIFO full must still hang the PTY up, got {hung_up:?}"
        );
    }

    /// t13/155 part 1: the same under daemon shutdown, the client still
    /// connected.
    #[cfg(unix)]
    #[tokio::test]
    async fn attach_relay_hangs_up_a_full_fifo_on_shutdown() {
        let rig = Rig::start().await;
        let (guest, typing, shutdown, relay, _channel, sent) =
            fill_fifo_with_the_guest_blocked(rig).await;
        assert!(
            !sent.load(std::sync::atomic::Ordering::Relaxed),
            "the guest finished sending before shutdown: the test means nothing"
        );
        shutdown.cancel();
        let hung_up = tokio::time::timeout(HANG_UP_DEADLINE, guest).await;
        typing.abort();
        relay.abort();
        assert!(
            matches!(hung_up, Ok(Ok(true))),
            "shutdown with the FIFO full must still hang the PTY up, got {hung_up:?}"
        );
    }

    /// t13/219: the same when the attach's capability is refused, the client
    /// still connected and not reading. The relay ends at once, without the
    /// hang-up having found room.
    #[cfg(unix)]
    #[tokio::test]
    async fn attach_relay_hangs_up_a_full_fifo_on_a_refusal() {
        let rig = Rig::start().await;
        let refuse = rig.refuse.clone();
        let (guest, typing, _shutdown, relay, _channel, sent) =
            fill_fifo_with_the_guest_blocked(rig).await;
        assert!(
            !sent.load(std::sync::atomic::Ordering::Relaxed),
            "the guest finished sending before the refusal: the test means nothing"
        );
        refuse.cancel();
        let ended = tokio::time::timeout(HANG_UP_DEADLINE, relay).await;
        assert!(
            matches!(ended, Ok(Ok(()))),
            "a refusal must end the relay, got {ended:?}"
        );
        let hung_up = tokio::time::timeout(HANG_UP_DEADLINE, guest).await;
        typing.abort();
        assert!(
            matches!(hung_up, Ok(Ok(true))),
            "a refusal with the FIFO full must still hang the PTY up, got {hung_up:?}"
        );
    }

    /// t13/219: the attach's OK waits for a client that does not read. `end`
    /// must end that wait, and the program that was started is hung up.
    #[cfg(unix)]
    async fn ends_while_the_ok_waits(end: fn(&Rig)) {
        let rig = Rig::start_with_a_full_client().await;
        // Time for the door to park on the OK.
        tokio::time::sleep(std::time::Duration::from_millis(100)).await;
        assert!(
            !rig.relay.is_finished(),
            "the door did not wait on the OK: the test means nothing"
        );
        end(&rig);
        let mut guest = Connection::from_uds_server(rig.guest).unwrap();
        let hung_up = tokio::time::timeout(HANG_UP_DEADLINE, guest_sees_hang_up(&mut guest)).await;
        assert!(
            matches!(hung_up, Ok(true)),
            "the PTY must be hung up while the OK waits, got {hung_up:?}"
        );
        let ended = tokio::time::timeout(HANG_UP_DEADLINE, rig.relay).await;
        assert!(
            matches!(ended, Ok(Ok(()))),
            "the door must end while the OK waits, got {ended:?}"
        );
        drop(rig.client);
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn a_refusal_ends_an_attach_whose_ok_waits_for_the_client() {
        ends_while_the_ok_waits(|rig| rig.refuse.cancel()).await;
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn shutdown_ends_an_attach_whose_ok_waits_for_the_client() {
        ends_while_the_ok_waits(|rig| rig.shutdown.cancel()).await;
    }
}
