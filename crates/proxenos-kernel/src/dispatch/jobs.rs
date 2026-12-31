// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! Async-job dispatch — IPC tags 92–95 (v1.0/8.2): the submit doors plus
//! the connection-free operation bodies behind both the sync and job doors.

use super::*;

// =============================================================================
// v1.0/phase-8 milestone 8.2: async jobs (future/0018 resolved)
// =============================================================================
//
// `recipe_launch` and `calibrate_pool` are the two recorded long RPCs. Each is
// ONE connection-free implementation — the `*_operation` fns, capability gate
// included — behind TWO doors: the original sync tag (84 / 86; the handler
// sends the result on the connection) and the tag-92/93 submit form (a
// spawned task stores the result in the session-scoped JobRegistry). The pure
// `*_wire_code` halves of the error mappers keep the doors' codes identical
// by construction. Jobs add no authority (the same gates run, at execution)
// and no audit kinds (the wrapped operations already audit).

/// Map a capability-supply refusal to the wire pair
/// [`check_supplied_capability`] would have sent.
pub(crate) fn supplied_cap_refusal_to_failure(refusal: SuppliedCapRefusal) -> JobFailure {
    match refusal {
        SuppliedCapRefusal::NotAUuid => (
            error_codes::BAD_REQUEST,
            "capability_id is not a UUID".to_string(),
        )
            .into(),
        SuppliedCapRefusal::NotFound => {
            (error_codes::NOT_FOUND, "capability not found".to_string()).into()
        }
        SuppliedCapRefusal::Check(e) => capability_error_wire_code(&e).into(),
    }
}

/// The whole launch-recipe operation, connection-free, capability gate
/// included (v1.0/8.2) — the single implementation behind BOTH doors
/// (tag 84 sync, tag 92 submit). Outer `Err` is a datastore-level
/// [`KernelError`] (the sync door propagates it exactly as before; the
/// job door folds it to `internal`); inner `Err` is the wire (code,
/// message) the sync door answers.
pub(crate) async fn launch_recipe_operation(
    kernel: &Kernel,
    user_id: UserId,
    session_id: SessionId,
    req: proto::LaunchRecipeRequest,
    stop: ExecStop,
) -> Result<Result<proto::LaunchRecipeResponse, JobFailure>, KernelError> {
    match check_supplied_capability_value(
        kernel,
        user_id,
        session_id,
        &req.capability_id,
        &CapabilityGrant::RecipeManage,
        "launch_recipe",
    )
    .await?
    {
        Ok(_pass) => {}
        Err(refusal) => return Ok(Err(supplied_cap_refusal_to_failure(refusal))),
    }
    let Some(recipe_id) = parse_recipe_id(&req.recipe_id) else {
        return Ok(Err((
            error_codes::BAD_REQUEST,
            "recipe_id is not a UUID".to_string(),
        )
            .into()));
    };
    let mut host_paths = Vec::with_capacity(req.mounts.len());
    for m in req.mounts {
        let role = match recipe_codec::proto_to_mount_role(m.role) {
            Ok(r) => r,
            Err(e) => return Ok(Err(recipe_error_wire_code(&e).into())),
        };
        host_paths.push((role, PathBuf::from(m.host_path)));
    }
    let params = LaunchParams {
        host_paths,
        harness_image: None,
    };
    // recipe_launch does its own registry-absent / backend-absent fail-fast
    // (before any capability is minted), so there is no registry guard here.
    match recipe_launch_until(kernel, user_id, session_id, recipe_id, params, stop).await {
        Ok(outcome) => {
            let setup_report_payload = outcome
                .setup_report
                .as_ref()
                .map(sandbox_codec::encode_execution_report)
                .unwrap_or_default();
            Ok(Ok(proto::LaunchRecipeResponse {
                sandbox_id: outcome.sandbox.id.0.to_string(),
                kind: sandbox_codec::kind_str(outcome.sandbox.kind).to_string(),
                effective_cpu_millicores: outcome.sandbox.limits.cpu_millicores,
                lifecycle_capability_id: outcome.lifecycle_capability_id.0.to_string(),
                network_policy_capability_id: outcome.network_policy_capability_id.0.to_string(),
                exec_capability_id: outcome.exec_capability_id.0.to_string(),
                entrypoint: outcome.entrypoint,
                setup_report_payload,
                agent_instructions_report: outcome.agent_instructions.map(|n| {
                    proto::AgentInstructionsReportProto {
                        result: n.result.as_str().to_string(),
                        exit_code: n.exit_code,
                        detail: n.detail,
                        stdout: n.stdout,
                        stderr: n.stderr,
                    }
                }),
            }))
        }
        Err(e) => Ok(Err(recipe_launch_error_wire_code(&e).into())),
    }
}

/// `submit_launch_recipe` (tag 92): register a Running job, spawn the
/// launch operation, answer the job id immediately. The embedded
/// request must be present; UUID/registry validation happens INSIDE
/// the job (gate-at-execution — identical sequencing and audit trail
/// to the sync door).
pub(crate) async fn handle_submit_launch_recipe(
    ctx: &mut DispatchCtx<'_>,
    req: proto::SubmitLaunchRecipeRequest,
) -> Result<(), KernelError> {
    let kernel = ctx.kernel;
    let conn = &mut *ctx.conn;
    let request_id = ctx.request_id;
    let user_id = ctx.user.id;
    let session_id = ctx.session_id;
    let Some(inner) = req.request else {
        send_error(
            conn,
            request_id,
            error_codes::BAD_REQUEST,
            "missing embedded LaunchRecipeRequest",
        )
        .await?;
        return Ok(());
    };
    // Fired at session close (`JobRegistry::drop_session`), as the sync
    // door's stop fires when its client goes (owed/release-readiness/t13/11).
    let stop = ExecStop::new();
    let Ok(job_id) = kernel
        .jobs
        .submit(session_id, "recipe_launch", Some(stop.clone()))
    else {
        send_error(
            conn,
            request_id,
            error_codes::UNAVAILABLE,
            "job registry full for this session",
        )
        .await?;
        return Ok(());
    };
    let k = kernel.clone();
    tokio::spawn(async move {
        let outcome = match launch_recipe_operation(&k, user_id, session_id, inner, stop).await {
            Ok(Ok(resp)) => Ok(resp.encode_to_vec()),
            Ok(Err(failure)) => Err(failure),
            Err(e) => {
                tracing::warn!(error = %e, "recipe_launch job: internal kernel error");
                Err((error_codes::INTERNAL, "internal error".to_string()).into())
            }
        };
        k.jobs.complete(session_id, job_id, outcome);
    });
    conn.send(&proto::ServerFrame {
        request_id,
        body: Some(proto::server_frame::Body::SubmitLaunchRecipe(
            proto::SubmitLaunchRecipeResponse {
                job_id: job_id.0.to_string(),
            },
        )),
    })
    .await?;
    Ok(())
}

/// `submit_calibrate_pool` (tag 93): the calibrate sibling of
/// [`handle_submit_launch_recipe`].
pub(crate) async fn handle_submit_calibrate_pool(
    ctx: &mut DispatchCtx<'_>,
    req: proto::SubmitCalibratePoolRequest,
) -> Result<(), KernelError> {
    let kernel = ctx.kernel;
    let conn = &mut *ctx.conn;
    let request_id = ctx.request_id;
    let user_id = ctx.user.id;
    let session_id = ctx.session_id;
    let Some(inner) = req.request else {
        send_error(
            conn,
            request_id,
            error_codes::BAD_REQUEST,
            "missing embedded CalibratePoolRequest",
        )
        .await?;
        return Ok(());
    };
    let Ok(job_id) = kernel.jobs.submit(session_id, "pool_calibrate", None) else {
        send_error(
            conn,
            request_id,
            error_codes::UNAVAILABLE,
            "job registry full for this session",
        )
        .await?;
        return Ok(());
    };
    let k = kernel.clone();
    tokio::spawn(async move {
        let outcome = match calibrate_pool_operation(&k, user_id, session_id, inner).await {
            Ok(Ok(resp)) => Ok(resp.encode_to_vec()),
            Ok(Err(failure)) => Err(failure),
            Err(e) => {
                tracing::warn!(error = %e, "pool_calibrate job: internal kernel error");
                Err((error_codes::INTERNAL, "internal error".to_string()).into())
            }
        };
        k.jobs.complete(session_id, job_id, outcome);
    });
    conn.send(&proto::ServerFrame {
        request_id,
        body: Some(proto::server_frame::Body::SubmitCalibratePool(
            proto::SubmitCalibratePoolResponse {
                job_id: job_id.0.to_string(),
            },
        )),
    })
    .await?;
    Ok(())
}

/// `job_status` (tag 94). Session-scoped: an unknown id and another
/// session's job are both `not_found` (opacity).
pub(crate) async fn handle_job_status(
    ctx: &mut DispatchCtx<'_>,
    req: proto::JobStatusRequest,
) -> Result<(), KernelError> {
    let kernel: &Kernel = ctx.kernel;
    let conn = &mut *ctx.conn;
    let request_id = ctx.request_id;
    let session_id = ctx.session_id;
    let Ok(uuid) = Uuid::parse_str(&req.job_id) else {
        send_error(
            conn,
            request_id,
            error_codes::BAD_REQUEST,
            "job_id is not a UUID",
        )
        .await?;
        return Ok(());
    };
    match kernel.jobs.get(session_id, JobId(uuid)) {
        Some(snapshot) => {
            conn.send(&proto::ServerFrame {
                request_id,
                body: Some(proto::server_frame::Body::JobStatus(
                    proto::JobStatusResponse {
                        job: Some(job_snapshot_to_proto(&snapshot)),
                    },
                )),
            })
            .await?;
        }
        None => send_error(conn, request_id, error_codes::NOT_FOUND, "job not found").await?,
    }
    Ok(())
}

/// `job_list` (tag 95): the calling session's jobs, submission order.
pub(crate) async fn handle_job_list(ctx: &mut DispatchCtx<'_>) -> Result<(), KernelError> {
    let kernel: &Kernel = ctx.kernel;
    let conn = &mut *ctx.conn;
    let request_id = ctx.request_id;
    let session_id = ctx.session_id;
    let jobs = kernel
        .jobs
        .list(session_id)
        .iter()
        .map(job_snapshot_to_proto)
        .collect();
    conn.send(&proto::ServerFrame {
        request_id,
        body: Some(proto::server_frame::Body::JobList(proto::JobListResponse {
            jobs,
        })),
    })
    .await?;
    Ok(())
}

pub(crate) fn job_snapshot_to_proto(snapshot: &JobSnapshot) -> proto::JobProto {
    proto::JobProto {
        id: snapshot.id.0.to_string(),
        kind: snapshot.kind.to_string(),
        state: job_state_str(snapshot.state).to_string(),
        submitted_at: snapshot.submitted_at.format(&Rfc3339).unwrap_or_default(),
        finished_at: snapshot
            .finished_at
            .and_then(|t| t.format(&Rfc3339).ok())
            .unwrap_or_default(),
        result_payload: snapshot.result_payload.clone(),
        error_code: snapshot
            .failure
            .as_ref()
            .map(|f| f.code.to_string())
            .unwrap_or_default(),
        error_message: snapshot
            .failure
            .as_ref()
            .map(|f| f.message.clone())
            .unwrap_or_default(),
    }
}
