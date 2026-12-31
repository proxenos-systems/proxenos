// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! Harness-recipe dispatch — IPC tags 80–84 + tag-60 (v1.0/phase-4), and the
//! in-place update, tag 104 (release-readiness T13).

use super::*;
use crate::harness_folder::HarnessFolderError;

// =============================================================================
// v1.0/phase-4: harness-recipe management + launch handlers
// =============================================================================
//
// Six RPCs over the SqliteRecipeRegistry + recipe_launch, all RecipeManage-
// gated (reads included: the registry is global infrastructure with no
// owner-scoped read fallback, the pool-registry precedent). Reads, management,
// and launch gate through three distinguishable wrappers so a future
// RecipeLaunch-vs-RecipeManage split (delegated principals that may launch but
// not manage) is a one-function edit, not a scatter of call-site changes.

/// Authorize a recipe-registry READ (list/get/tag-60). Today requires
/// `RecipeManage`; splitting reads onto a future `RecipeObserve` grant is a
/// one-line change here. `Ok(true)` when authorized; `Ok(false)` after an
/// error frame was already sent.
pub(crate) async fn gate_recipe_read(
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
        &CapabilityGrant::RecipeManage,
        op,
    )
    .await?
    .is_some())
}

/// Authorize a recipe-registry MANAGE (register/remove). Requires
/// `RecipeManage`. Kept distinct from [`gate_recipe_read`] /
/// [`gate_recipe_launch`] for the future grant split.
pub(crate) async fn gate_recipe_manage(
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
        &CapabilityGrant::RecipeManage,
        op,
    )
    .await?
    .is_some())
}

/// The registry-absent arm (kernel-level tests construct `recipe_registry =
/// None`; the daemon always has one). Mirrors `pool_unavailable`.
pub(crate) async fn recipe_unavailable(
    conn: &mut Connection,
    request_id: u64,
) -> Result<(), KernelError> {
    send_error(
        conn,
        request_id,
        error_codes::UNAVAILABLE,
        "recipe registry not available",
    )
    .await?;
    Ok(())
}

pub(crate) fn parse_recipe_id(s: &str) -> Option<RecipeId> {
    Uuid::parse_str(s).ok().map(RecipeId)
}

/// Map a [`RecipeError`] to a wire error code. Every current variant is
/// mapped explicitly; the trailing arm exists only because `RecipeError` is a
/// foreign `#[non_exhaustive]` enum (it cannot be matched exhaustively from
/// this crate) and fails safe with a `warn!`, never silently — the
/// `map_pool_error_to_wire` precedent.
pub(crate) async fn map_recipe_error_to_wire(
    conn: &mut Connection,
    request_id: u64,
    err: RecipeError,
) -> Result<(), KernelError> {
    let (code, message) = recipe_error_wire_code(&err);
    send_error(conn, request_id, code, &message).await?;
    Ok(())
}

/// Pure half of [`map_recipe_error_to_wire`] (v1.0/8.2): the (code, message) table,
/// shared with the async-job door so the two doors cannot drift.
pub(crate) fn recipe_error_wire_code(err: &RecipeError) -> (&'static str, String) {
    match err {
        RecipeError::InvalidDescriptor(m)
        | RecipeError::InvalidEncoding(m)
        | RecipeError::InvalidLaunchParams(m)
        | RecipeError::Unsupported(m)
        | RecipeError::Conflict(m)
        | RecipeError::Stale(m) => (error_codes::BAD_REQUEST, (*m).to_string()),
        RecipeError::InvalidGuestPath(m) => (error_codes::BAD_REQUEST, m.clone()),
        RecipeError::NotFound(m) => (error_codes::NOT_FOUND, format!("{m} not found")),
        // A bad embedded NetworkPolicy / CredentialOperation in the
        // descriptor is a malformed request, not a server fault.
        RecipeError::Policy(_) => (error_codes::BAD_REQUEST, err.to_string()),
        RecipeError::Decode(_) | RecipeError::Storage(_) => {
            tracing::warn!(error = %err, "internal recipe registry error");
            (error_codes::INTERNAL, "internal error".to_string())
        }
        RecipeError::Audit(_) => {
            // Audit appends AFTER the row commits, so an Audit error means the
            // change persisted — say so, so an operator doesn't blind-retry.
            tracing::warn!(error = %err, "recipe registry audit write failed after commit");
            (
                error_codes::INTERNAL,
                "the change persisted but its audit write failed; do not blindly retry".to_string(),
            )
        }
        other => {
            tracing::warn!(error = %other, "unhandled recipe registry error variant");
            (error_codes::INTERNAL, "internal error".to_string())
        }
    }
}

/// Map a [`RecipeLaunchError`] to a wire error code. Delegates to the shared
/// mappers for the embedded `RecipeError` / `CreateRefusal` / capability /
/// sandbox errors so the launch path reports identically to the direct RPCs.
/// The `RecipeLaunchError` (code, message) table (v1.0/8.2 — formerly
/// the conn-coupled `map_recipe_launch_error_to_wire`; the launch
/// operation behind both doors is its only consumer).
pub(crate) fn recipe_launch_error_wire_code(err: &RecipeLaunchError) -> (&'static str, String) {
    match err {
        RecipeLaunchError::RecipeRegistryUnavailable => (
            error_codes::UNAVAILABLE,
            "recipe registry not available".to_string(),
        ),
        RecipeLaunchError::SandboxBackendUnavailable => (
            error_codes::UNAVAILABLE,
            "sandbox backend not available on this host".to_string(),
        ),
        RecipeLaunchError::RecipeNotFound => {
            (error_codes::NOT_FOUND, "recipe not found".to_string())
        }
        // The recipe exists but the operator disabled it: a client-correctable
        // condition (enable it, or pick another), so bad_request — not the
        // not_found opacity the per-user sandbox/credential surfaces use
        // (recipes are global, un-scoped infrastructure).
        RecipeLaunchError::RecipeDisabled => {
            (error_codes::BAD_REQUEST, "recipe is disabled".to_string())
        }
        // Client-correctable at the seat (arm it, or launch elsewhere): the
        // message names the posture and the arming runbook (P5-13).
        e @ RecipeLaunchError::FleetSeatNeedsArmedSeat { .. } => {
            (error_codes::BAD_REQUEST, e.to_string())
        }
        RecipeLaunchError::HarnessFolder(e) => harness_folder_error_wire_code(e),
        RecipeLaunchError::SharedPath(e) => (error_codes::BAD_REQUEST, e.to_string()),
        RecipeLaunchError::Recipe(e) => recipe_error_wire_code(e),
        RecipeLaunchError::Capability(e) => capability_error_wire_code(e),
        // A recipe-declared credential handle could not be issued (missing /
        // revoked / not owned). Reuse the credential-error table (the
        // RecipeLaunchError Display already names the enroll step for logs).
        RecipeLaunchError::Credential(e) => credential_error_wire_code(e),
        RecipeLaunchError::Create(refusal) => create_refusal_wire_code(refusal),
        RecipeLaunchError::Sandbox(e) => sandbox_error_wire_code(e),
        // The caller is gone (t13/22): `unavailable`, the code a stopped
        // launch already answers through the sync door's shutdown arm.
        e @ RecipeLaunchError::Stopped => (error_codes::UNAVAILABLE, e.to_string()),
        e @ RecipeLaunchError::SetupCommandFailed {
            sandbox_id,
            exit_code,
            termination,
            stderr_tail: _,
        } => {
            // The sandbox WAS created and is still running; the failure is the
            // recipe's own setup step (e.g. an `npm install`). Report it with
            // the detail (sandbox id + exit + stderr tail) so the operator can
            // inspect/destroy it via the caller-held lifecycle capability. The
            // log gets no stderr: the command may have printed a secret.
            tracing::warn!(
                %sandbox_id,
                ?exit_code,
                ?termination,
                "recipe_launch setup command failed"
            );
            (error_codes::INTERNAL, e.to_string())
        }
        e @ RecipeLaunchError::Audit(_) => {
            // The launch fully succeeded; only the audit append failed.
            tracing::warn!(error = %e, "recipe_launch succeeded but its audit append failed");
            (
                error_codes::INTERNAL,
                "the launch succeeded but its audit write failed; do not blindly retry".to_string(),
            )
        }
    }
}

/// The managed harness folder's refusals (release-readiness `future/0141`
/// B-lite). Each names what to change and, where it helps, the explicit
/// harness path that bypasses the managed folder. What the caller can fix (a
/// name, a case sibling, a path, a holder to destroy) is `bad_request`, like a
/// disabled recipe; what only the daemon's own configuration or state can fix
/// — an unconfigured collection, a collection overlapping the state or
/// runtime directory, an unreadable holder — is `unavailable`; a filesystem
/// failure is `internal`.
fn harness_folder_error_wire_code(err: &HarnessFolderError) -> (&'static str, String) {
    let code = match err {
        HarnessFolderError::CollectionUnavailable(_)
        | HarnessFolderError::Placement { .. }
        | HarnessFolderError::HolderUnconfirmed { .. } => error_codes::UNAVAILABLE,
        HarnessFolderError::Io { .. } => error_codes::INTERNAL,
        // The image arm's re-cast keeps the inner refusal's class.
        HarnessFolderError::ForImage { inner } => {
            return (harness_folder_error_wire_code(inner).0, err.to_string());
        }
        _ => error_codes::BAD_REQUEST,
    };
    (code, err.to_string())
}

/// Tag-60 (v1.0/phase-3, resolved at v1.0/4.5): return the `NetworkPolicy` a
/// recipe would launch with — a strict subset of `GetRecipe`, so gated
/// identically on `RecipeManage`. A recipe's policy is the single source for
/// both this preview and the policy `recipe_launch` issues a capability from.
pub(crate) async fn handle_get_network_policy_for_recipe(
    ctx: &mut DispatchCtx<'_>,
    req: proto::GetNetworkPolicyForRecipeRequest,
) -> Result<(), KernelError> {
    let kernel: &Kernel = ctx.kernel;
    let conn = &mut *ctx.conn;
    let request_id = ctx.request_id;
    let user_id = ctx.user.id;
    let session_id = ctx.session_id;
    if !gate_recipe_read(
        kernel,
        conn,
        request_id,
        user_id,
        session_id,
        &req.capability_id,
        "get_network_policy_for_recipe",
    )
    .await?
    {
        return Ok(());
    }
    let Some(registry) = kernel.recipe_registry.as_ref() else {
        return recipe_unavailable(conn, request_id).await;
    };
    let Some(id) = parse_recipe_id(&req.recipe_id) else {
        send_error(
            conn,
            request_id,
            error_codes::BAD_REQUEST,
            "recipe_id is not a UUID",
        )
        .await?;
        return Ok(());
    };
    match registry.get_recipe(&id).await {
        Ok(Some(recipe)) => {
            conn.send(&proto::ServerFrame {
                request_id,
                body: Some(proto::server_frame::Body::GetNetworkPolicyForRecipe(
                    proto::GetNetworkPolicyForRecipeResponse {
                        policy: Some(proxenos_capabilities::network_policy_to_proto(
                            &recipe.network_policy,
                        )),
                    },
                )),
            })
            .await?;
        }
        Ok(None) => {
            send_error(conn, request_id, error_codes::NOT_FOUND, "recipe not found").await?
        }
        Err(e) => map_recipe_error_to_wire(conn, request_id, e).await?,
    }
    Ok(())
}

/// Handles `RegisterRecipe`: a `RecipeManage`-gated write. The decode here is
/// structural only; the registry's encode-on-insert runs the full domain
/// validation.
pub(crate) async fn handle_register_recipe(
    ctx: &mut DispatchCtx<'_>,
    req: proto::RegisterRecipeRequest,
) -> Result<(), KernelError> {
    let kernel: &Kernel = ctx.kernel;
    let conn = &mut *ctx.conn;
    let request_id = ctx.request_id;
    let user_id = ctx.user.id;
    let session_id = ctx.session_id;
    if !gate_recipe_manage(
        kernel,
        conn,
        request_id,
        user_id,
        session_id,
        &req.capability_id,
        "register_recipe",
    )
    .await?
    {
        return Ok(());
    }
    let Some(registry) = kernel.recipe_registry.as_ref() else {
        return recipe_unavailable(conn, request_id).await;
    };
    let Some(recipe_proto) = req.recipe else {
        send_error(
            conn,
            request_id,
            error_codes::BAD_REQUEST,
            "recipe is required",
        )
        .await?;
        return Ok(());
    };
    // Structural decode here; the registry's encode-on-insert runs the full
    // domain validation (an invalid descriptor surfaces as bad_request).
    let recipe = match recipe_codec::proto_to_recipe(recipe_proto) {
        Ok(r) => r,
        Err(e) => return map_recipe_error_to_wire(conn, request_id, e).await,
    };
    match registry.register_recipe(recipe, session_id).await {
        Ok(id) => {
            conn.send(&proto::ServerFrame {
                request_id,
                body: Some(proto::server_frame::Body::RegisterRecipe(
                    proto::RegisterRecipeResponse {
                        recipe_id: id.0.to_string(),
                    },
                )),
            })
            .await?;
        }
        Err(e) => map_recipe_error_to_wire(conn, request_id, e).await?,
    }
    Ok(())
}

/// Handles `RemoveRecipe`: a `RecipeManage`-gated write removing a recipe by
/// id.
pub(crate) async fn handle_remove_recipe(
    ctx: &mut DispatchCtx<'_>,
    req: proto::RemoveRecipeRequest,
) -> Result<(), KernelError> {
    let kernel: &Kernel = ctx.kernel;
    let conn = &mut *ctx.conn;
    let request_id = ctx.request_id;
    let user_id = ctx.user.id;
    let session_id = ctx.session_id;
    if !gate_recipe_manage(
        kernel,
        conn,
        request_id,
        user_id,
        session_id,
        &req.capability_id,
        "remove_recipe",
    )
    .await?
    {
        return Ok(());
    }
    let Some(registry) = kernel.recipe_registry.as_ref() else {
        return recipe_unavailable(conn, request_id).await;
    };
    let Some(id) = parse_recipe_id(&req.recipe_id) else {
        send_error(
            conn,
            request_id,
            error_codes::BAD_REQUEST,
            "recipe_id is not a UUID",
        )
        .await?;
        return Ok(());
    };
    match registry.remove_recipe(&id, session_id).await {
        Ok(()) => {
            // release-readiness T13 (R-8): name the folder the remove leaves
            // behind, by THIS daemon's collection. A stat, possibly on a
            // network mount: off the async worker (the launch's rule).
            let kept_harness_folder = match kernel.harness_collection.get() {
                Some(Ok(collection)) => {
                    let collection = collection.clone();
                    tokio::task::spawn_blocking(move || {
                        crate::harness_folder::kept_payload(&collection, &id)
                    })
                    .await
                    .ok()
                    .flatten()
                    .map(|p| p.display().to_string())
                    .unwrap_or_default()
                }
                _ => String::new(),
            };
            conn.send(&proto::ServerFrame {
                request_id,
                body: Some(proto::server_frame::Body::RemoveRecipe(
                    proto::RemoveRecipeResponse {
                        kept_harness_folder,
                    },
                )),
            })
            .await?;
        }
        Err(e) => map_recipe_error_to_wire(conn, request_id, e).await?,
    }
    Ok(())
}

/// Handles `UpdateRecipe` (tag 104, release-readiness T13): a
/// `RecipeManage`-gated write updating the recipe `recipe.id` names IN PLACE,
/// a compare-and-swap on `expected_content_hash`. The decode here is
/// structural; the registry runs the full validation and the writer rules,
/// and appends `recipe.updated`.
pub(crate) async fn handle_update_recipe(
    ctx: &mut DispatchCtx<'_>,
    req: proto::UpdateRecipeRequest,
) -> Result<(), KernelError> {
    let kernel: &Kernel = ctx.kernel;
    let conn = &mut *ctx.conn;
    let request_id = ctx.request_id;
    let user_id = ctx.user.id;
    let session_id = ctx.session_id;
    if !gate_recipe_manage(
        kernel,
        conn,
        request_id,
        user_id,
        session_id,
        &req.capability_id,
        "update_recipe",
    )
    .await?
    {
        return Ok(());
    }
    let Some(registry) = kernel.recipe_registry.as_ref() else {
        return recipe_unavailable(conn, request_id).await;
    };
    let Some(recipe_proto) = req.recipe else {
        send_error(
            conn,
            request_id,
            error_codes::BAD_REQUEST,
            "recipe is required",
        )
        .await?;
        return Ok(());
    };
    if req.expected_content_hash.is_empty() {
        send_error(
            conn,
            request_id,
            error_codes::BAD_REQUEST,
            "expected_content_hash is required: the content hash of the recipe as loaded",
        )
        .await?;
        return Ok(());
    }
    // The id names the target and must parse (an empty one does not); the
    // registry finds the row by it, so it cannot differ from the row's.
    let recipe = match recipe_codec::proto_to_recipe(recipe_proto) {
        Ok(r) => r,
        Err(e) => return map_recipe_error_to_wire(conn, request_id, e).await,
    };
    match registry
        .update_recipe(recipe, &req.expected_content_hash, session_id)
        .await
    {
        Ok(recipe_content_hash) => {
            conn.send(&proto::ServerFrame {
                request_id,
                body: Some(proto::server_frame::Body::UpdateRecipe(
                    proto::UpdateRecipeResponse {
                        recipe_content_hash,
                    },
                )),
            })
            .await?;
        }
        Err(e) => map_recipe_error_to_wire(conn, request_id, e).await?,
    }
    Ok(())
}

/// Handles `ListRecipes`: a `RecipeManage`-gated read (reads gate like writes
/// — the registry is global, un-scoped infrastructure), optionally including
/// disabled recipes.
pub(crate) async fn handle_list_recipes(
    ctx: &mut DispatchCtx<'_>,
    req: proto::ListRecipesRequest,
) -> Result<(), KernelError> {
    let kernel: &Kernel = ctx.kernel;
    let conn = &mut *ctx.conn;
    let request_id = ctx.request_id;
    let user_id = ctx.user.id;
    let session_id = ctx.session_id;
    if !gate_recipe_read(
        kernel,
        conn,
        request_id,
        user_id,
        session_id,
        &req.capability_id,
        "list_recipes",
    )
    .await?
    {
        return Ok(());
    }
    let Some(registry) = kernel.recipe_registry.as_ref() else {
        return recipe_unavailable(conn, request_id).await;
    };
    match registry.list_recipes(req.include_disabled).await {
        Ok(recipes) => {
            let recipes = recipes.iter().map(recipe_codec::recipe_to_proto).collect();
            conn.send(&proto::ServerFrame {
                request_id,
                body: Some(proto::server_frame::Body::ListRecipes(
                    proto::ListRecipesResponse {
                        recipes,
                        agent_instructions_defaults: Some(agent_instructions_defaults()),
                    },
                )),
            })
            .await?;
        }
        Err(e) => map_recipe_error_to_wire(conn, request_id, e).await?,
    }
    Ok(())
}

/// What this proxd ships as agent instructions by default (`future/0214`).
fn agent_instructions_defaults() -> proto::AgentInstructionsDefaultsProto {
    proto::AgentInstructionsDefaultsProto {
        text: proxenos_recipes::DEFAULT_AGENT_INSTRUCTIONS_TEXT.to_string(),
        presets: proxenos_recipes::AGENT_INSTRUCTIONS_PRESETS
            .iter()
            .map(|p| proto::AgentInstructionsPresetProto {
                agent: p.agent.to_string(),
                command: p.command.to_string(),
            })
            .collect(),
    }
}

/// Handles `GetRecipe`: a `RecipeManage`-gated read of a single recipe by id.
pub(crate) async fn handle_get_recipe(
    ctx: &mut DispatchCtx<'_>,
    req: proto::GetRecipeRequest,
) -> Result<(), KernelError> {
    let kernel: &Kernel = ctx.kernel;
    let conn = &mut *ctx.conn;
    let request_id = ctx.request_id;
    let user_id = ctx.user.id;
    let session_id = ctx.session_id;
    if !gate_recipe_read(
        kernel,
        conn,
        request_id,
        user_id,
        session_id,
        &req.capability_id,
        "get_recipe",
    )
    .await?
    {
        return Ok(());
    }
    let Some(registry) = kernel.recipe_registry.as_ref() else {
        return recipe_unavailable(conn, request_id).await;
    };
    let Some(id) = parse_recipe_id(&req.recipe_id) else {
        send_error(
            conn,
            request_id,
            error_codes::BAD_REQUEST,
            "recipe_id is not a UUID",
        )
        .await?;
        return Ok(());
    };
    match registry.get_recipe(&id).await {
        Ok(Some(recipe)) => {
            conn.send(&proto::ServerFrame {
                request_id,
                body: Some(proto::server_frame::Body::GetRecipe(
                    proto::GetRecipeResponse {
                        recipe: Some(recipe_codec::recipe_to_proto(&recipe)),
                    },
                )),
            })
            .await?;
        }
        Ok(None) => {
            send_error(conn, request_id, error_codes::NOT_FOUND, "recipe not found").await?
        }
        Err(e) => map_recipe_error_to_wire(conn, request_id, e).await?,
    }
    Ok(())
}

/// Handles `LaunchRecipe` (tag 84, the sync door): runs the shared
/// `launch_recipe_operation` (`RecipeManage` gate + capability pre-issuance
/// included, at execution) and answers on the connection; tag 92 is the
/// submit door over the same operation.
///
/// The setup command is awaited inline, so the connection is watched
/// meanwhile ([`await_watching_client`], `owed/release-readiness/t13/03`):
/// returns `Some` when the client went away (or the daemon is shutting
/// down) before the launch ended, having written nothing.
pub(crate) async fn handle_launch_recipe(
    ctx: &mut DispatchCtx<'_>,
    req: proto::LaunchRecipeRequest,
) -> Result<Option<ExecStopCause>, KernelError> {
    let kernel: &Kernel = ctx.kernel;
    let conn = &mut *ctx.conn;
    let request_id = ctx.request_id;
    let user_id = ctx.user.id;
    let session_id = ctx.session_id;
    let stop = ExecStop::new();
    let (outcome, gone) = await_watching_client(
        conn,
        ctx.shutdown,
        &stop,
        launch_recipe_operation(kernel, user_id, session_id, req, stop.clone()),
    )
    .await;
    let outcome = match outcome {
        Ok(outcome) => outcome,
        // Nobody to answer; a kernel fault is still worth a line.
        Err(e) if gone.is_some() => {
            tracing::warn!(error = %e, "launch_recipe: kernel error after its watch fired");
            return Ok(gone);
        }
        Err(e) => return Err(e),
    };
    answer_after_watch(gone, &stop, async {
        match outcome {
            Ok(resp) => {
                conn.send(&proto::ServerFrame {
                    request_id,
                    body: Some(proto::server_frame::Body::LaunchRecipe(resp)),
                })
                .await?;
            }
            Err(f) => send_error(conn, request_id, f.code, &f.message).await?,
        }
        Ok(())
    })
    .await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recipe_error_wire_codes_are_the_pinned_table() {
        use RecipeError as E;
        let cases: Vec<(E, &str, &str)> = vec![
            (
                E::InvalidDescriptor("empty entrypoint"),
                error_codes::BAD_REQUEST,
                "empty entrypoint",
            ),
            (
                E::InvalidEncoding("unknown role tag"),
                error_codes::BAD_REQUEST,
                "unknown role tag",
            ),
            (
                E::InvalidLaunchParams("duplicate role"),
                error_codes::BAD_REQUEST,
                "duplicate role",
            ),
            (
                E::Unsupported("credential_handles"),
                error_codes::BAD_REQUEST,
                "credential_handles",
            ),
            (
                E::Conflict("recipe name taken"),
                error_codes::BAD_REQUEST,
                "recipe name taken",
            ),
            // release-readiness T13: a lost compare-and-swap is the caller's
            // to retry, never a server fault.
            (
                E::Stale("the recipe changed since it was loaded"),
                error_codes::BAD_REQUEST,
                "the recipe changed since it was loaded",
            ),
            // The remove door's own text (`STALE_REMOVE`), through the same
            // mapping both doors call.
            (
                E::Stale("the recipe changed while it was being removed; send the remove again"),
                error_codes::BAD_REQUEST,
                "the recipe changed while it was being removed; send the remove again",
            ),
            (
                E::NotFound("recipe"),
                error_codes::NOT_FOUND,
                "recipe not found",
            ),
            (
                E::InvalidGuestPath("guest mount path \"/x:/\" contains ':'".into()),
                error_codes::BAD_REQUEST,
                "guest mount path \"/x:/\" contains ':'",
            ),
        ];
        for (err, want_code, want_msg) in &cases {
            let (code, msg) = recipe_error_wire_code(err);
            assert_eq!(&code, want_code, "{err:?}");
            assert_eq!(&msg, want_msg, "{err:?}");
        }
    }

    /// What a setup command wrote to stderr goes to the caller, who asked for
    /// the launch, and not into the daemon's log.
    #[test]
    fn a_failed_setup_command_leaves_its_stderr_out_of_the_log() {
        #[derive(Clone, Default)]
        struct Log(std::sync::Arc<std::sync::Mutex<Vec<u8>>>);
        impl std::io::Write for Log {
            fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
                self.0.lock().unwrap().extend_from_slice(bytes);
                Ok(bytes.len())
            }
            fn flush(&mut self) -> std::io::Result<()> {
                Ok(())
            }
        }
        let log = Log::default();
        let writer = log.clone();
        let subscriber = tracing_subscriber::fmt()
            .with_ansi(false)
            .with_writer(move || writer.clone())
            .finish();
        let sandbox_id = proxenos_types::SandboxId(Uuid::from_u128(7));
        let (_, told) = tracing::subscriber::with_default(subscriber, || {
            recipe_launch_error_wire_code(&RecipeLaunchError::SetupCommandFailed {
                sandbox_id,
                exit_code: Some(42),
                termination: Some("timed_out".into()),
                stderr_tail: "SECRET".into(),
            })
        });
        assert!(told.contains("SECRET"), "{told}");
        let log = String::from_utf8(log.0.lock().unwrap().clone()).unwrap();
        assert!(!log.contains("SECRET"), "{log}");
        for named in [
            &sandbox_id.to_string(),
            "42",
            "timed_out",
            "setup command failed",
        ] {
            assert!(log.contains(named), "{named}: {log}");
        }
    }

    #[test]
    fn recipe_launch_error_wire_codes_are_the_pinned_table() {
        use RecipeLaunchError as E;
        let cases: Vec<(E, &str, &str)> = vec![
            (
                E::RecipeRegistryUnavailable,
                error_codes::UNAVAILABLE,
                "recipe registry not available",
            ),
            (
                E::SandboxBackendUnavailable,
                error_codes::UNAVAILABLE,
                "sandbox backend not available on this host",
            ),
            (
                E::RecipeNotFound,
                error_codes::NOT_FOUND,
                "recipe not found",
            ),
            // Disabled is bad_request, NOT the per-user not_found opacity:
            // recipes are global, un-scoped infrastructure.
            (
                E::RecipeDisabled,
                error_codes::BAD_REQUEST,
                "recipe is disabled",
            ),
            (
                E::Recipe(RecipeError::NotFound("recipe")),
                error_codes::NOT_FOUND,
                "recipe not found",
            ),
            (
                E::SharedPath(proxenos_ipc::SharedPathError::Unreadable {
                    path: "/h/u".into(),
                    part: "/h".into(),
                    source: std::io::ErrorKind::PermissionDenied.into(),
                }),
                error_codes::BAD_REQUEST,
                "cannot share \"/h/u\" with the sandbox: \"/h\" cannot be checked: permission \
                 denied",
            ),
            (
                E::Capability(CapabilityError::NotFound),
                error_codes::NOT_FOUND,
                "capability not found",
            ),
            (
                E::Credential(CredentialError::NotFound),
                error_codes::NOT_FOUND,
                "credential not found",
            ),
            (
                E::Create(CreateRefusal::Unavailable),
                error_codes::UNAVAILABLE,
                "sandbox backend not available on this host",
            ),
            (
                E::Sandbox(SandboxError::NotFound),
                error_codes::NOT_FOUND,
                "sandbox not found",
            ), // owed/release-readiness/t13/22: the caller is gone.
            (
                E::Stopped,
                error_codes::UNAVAILABLE,
                "recipe launch stopped: its caller is gone",
            ),
        ];
        for (err, want_code, want_msg) in &cases {
            let (code, msg) = recipe_launch_error_wire_code(err);
            assert_eq!(&code, want_code, "{err}");
            assert_eq!(&msg, want_msg, "{err}");
        }
        // The setup-failure arm carries the whole Display (sandbox id, exit,
        // stderr tail) so an operator can act on the still-running sandbox.
        // Without error output there is no sentence about it.
        let npm = " Last error output: npm ERR!";
        for (exit_code, termination, stderr_tail, end, last) in [
            (Some(2), None, "npm ERR!", "failed (exit code 2)", npm),
            (
                None,
                Some("wall_clock_exceeded"),
                "npm ERR!",
                "was stopped (it took longer than 10 minutes)",
                npm,
            ),
            (
                None,
                Some("killed:9"),
                "npm ERR!",
                "was stopped (killed:9)",
                npm,
            ),
            (None, None, "npm ERR!", "failed", npm),
            (Some(2), None, "", "failed (exit code 2)", ""),
            (Some(2), None, " \n", "failed (exit code 2)", ""),
        ] {
            let (code, msg) = recipe_launch_error_wire_code(&E::SetupCommandFailed {
                sandbox_id: proxenos_types::SandboxId(Uuid::nil()),
                exit_code,
                termination: termination.map(str::to_owned),
                stderr_tail: stderr_tail.into(),
            });
            assert_eq!(code, error_codes::INTERNAL);
            assert_eq!(
                msg,
                format!(
                    "the setup step {end}. If it was downloading, check your internet \
                     connection. Sandbox 00000000-0000-0000-0000-000000000000 is still \
                     running: destroy it before you launch this recipe again.{last}"
                )
            );
        }

        // The managed harness folder's refusals (0141 B-lite): client-correctable
        // ones are bad_request; the host's own state is unavailable/internal.
        use crate::harness_folder::HarnessFolderError as H;
        use proxenos_recipes::harness_folder::CollectionUnavailable;
        let folder = std::path::PathBuf::from("/h/.proxenos/recipes/pi/harness");
        let holder = proxenos_types::SandboxId(Uuid::nil());
        let folder_cases: Vec<(H, &str, &str)> = vec![
            // release-readiness T13 (R-12): the collection refusal's two
            // new shapes are the caller's to fix.
            (
                H::ManagedCollectionPath {
                    role: "workspace",
                    collection: "/h/.proxenos/recipes".into(),
                },
                error_codes::BAD_REQUEST,
                "a workspace path inside the managed harness collection",
            ),
            (
                H::ContainsCollection {
                    role: "workspace",
                    path: "/h".into(),
                    collection: "/h/.proxenos/recipes".into(),
                },
                error_codes::BAD_REQUEST,
                "choose a folder that does not contain /h/.proxenos/recipes",
            ),
            (
                H::InUse {
                    path: folder.clone(),
                    holder,
                },
                error_codes::BAD_REQUEST,
                "destroy it first",
            ),
            (
                H::CollectionUnavailable(CollectionUnavailable::NoHome),
                error_codes::UNAVAILABLE,
                "HOME is not set",
            ),
            (
                H::HolderUnconfirmed {
                    path: folder.clone(),
                    holder,
                    reason: "store".into(),
                },
                error_codes::UNAVAILABLE,
                "may be in use",
            ),
            (
                H::NotPrivate {
                    path: folder.clone(),
                    mode: 0o755,
                    created_here: false,
                },
                error_codes::BAD_REQUEST,
                "chmod 700",
            ),
            (
                H::Placement {
                    collection: "/h/.proxenos/recipes".into(),
                    which: "state directory",
                    dir: "/h/.proxenos".into(),
                },
                error_codes::UNAVAILABLE,
                "overlaps the daemon's state directory",
            ),
            (
                H::Io {
                    path: folder,
                    source: std::io::Error::other("disk"),
                },
                error_codes::INTERNAL,
                "could not prepare",
            ),
        ];
        for (err, want_code, needle) in folder_cases {
            let (code, msg) = recipe_launch_error_wire_code(&E::HarnessFolder(err));
            assert_eq!(code, want_code, "{msg}");
            assert!(msg.contains(needle), "{msg}");
        }
    }
}
