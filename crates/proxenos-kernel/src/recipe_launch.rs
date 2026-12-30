// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! `recipe_launch` — resolve a stored recipe into a running sandbox
//! (v1.0/phase-4 milestone 4.3).
//!
//! The server-side one-call launch: fetch the recipe, resolve it with the
//! launch params ([`proxenos_recipes::resolve_launch`], the pure half),
//! **pre-issue** the capabilities the create path validates, call the
//! shared create core, run the recipe's `setup_command` and then the install
//! command for its agent instructions through the foundation exec path, and emit
//! `recipe.launched`.
//!
//! ## The pre-issuance authority model (v1, locked in the phase-4 PRD)
//!
//! The as-built create path *checks* supplied capability ids — it does not
//! mint them — so `recipe_launch` issues them first:
//!
//! - `SandboxLifecycle` via direct scoped [`issue`] (byzantion/8.3), its
//!   grant attenuated to EXACTLY the recipe's declared isolation tier
//!   (`tier_of(recipe.kind_requested)`) — not the maximal owner template.
//!   A VM-floor recipe's holder is thus bound to the separate-kernel tier;
//!   create's `required ⊆ grant` check refuses an under-floor request. The
//!   grant's writable-binds axis (byzantion/9.11) is scoped the same way:
//!   claimed iff the RESOLVED spec carries a writable host bind, so a
//!   tmpfs-realized role mount claims nothing.
//! - `NetworkPolicy` via direct scoped [`issue`] — its grant is EXACTLY
//!   the recipe's declared policy (there is no `NetworkPolicy` template;
//!   this matches how phase-3 mints these). Create's `requested ⊆ grant`
//!   lattice check then holds by construction (spec policy = granted
//!   policy = recipe policy); the caller cannot widen it.
//! - `SandboxExec` scoped to the created sandbox's NAME (exec capabilities
//!   are name-pattern-scoped), used for the setup command and returned for
//!   the interactive entrypoint exec.
//!
//! Direct issuance by the launching principal is the ADR-0007 scoped-
//! minting pattern (the credential broker / the 4.8 per-sandbox
//! `SandboxExec` precedent); the v1 bound is that `recipe_launch` issues
//! exactly the recipe's declared grants, no more. The dispatch layer
//! (4.5) gates the whole call on `RecipeManage`. The v2 refinement for
//! non-owner launchers (`attenuate`-from-held-parent) is recorded in the
//! PRD, not built.
//!
//! A launch that returns an error before it holds a sandbox first REVOKES
//! the pre-issues it made: a pre-issue that fails, a caller gone before the
//! create, or a failed create. The failed create came first (the
//! gortyn/5.3 security review's U2, the operator's ruling of
//! 2026-09-28; `docs/prds/gortyn/phase-5-code-security-review.md`). They were once left to cascade at session close as
//! harmless, but a backend can fail AFTER registering the sandbox's egress
//! entry (its `sandbox.created` append, say) and return the error with the
//! sandbox still running — holding a live `NetworkPolicy`, and a recipe's
//! `SshDial`, for a sandbox the caller was told does not exist. Revoking at
//! the one site every backend returns through cuts that authority on every
//! backend; the orphaned sandbox itself is `future/0155`'s. Before the
//! create no sandbox exists to hold them, but the launch's session can stay
//! open for a long time and they would stay live with it
//! (`owed/release-readiness/t13/25`). A failed setup
//! command leaves the CREATED SANDBOX behind: the error
//! carries its id, the caller holds the lifecycle capability to destroy
//! it, and the evidence is worth more than the tidiness. `recipe.launched`
//! is emitted only on a fully-provisioned launch. A failed
//! install command for the agent instructions (`future/0214`) is no failed launch:
//! the row says how it ended.
//!
//! [`issue`]: proxenos_capabilities::CapabilityEngine::issue

use crate::Kernel;
use crate::grant_plane::EnforcePosture;
use crate::harness_folder::{self, CreatedLevels, HarnessFolderError, Reservation};
use crate::sandbox_create::{
    CreateOrigin, CreateRefusal, create_sandbox_in_process, look_at, look_at_shares,
    resolve_shared_path, tier_of,
};
use proxenos_audit::build_event;
use proxenos_capabilities::{CapabilityBinding, CapabilityError, CapabilityGrant, CheckContext};
use proxenos_credentials::CredentialError;
use proxenos_ipc::SharedPathError;
use proxenos_proto::audit as audit_proto;
use proxenos_recipes::{
    AGENT_INSTRUCTIONS_ENV, AgentInstructions, HarnessRecipe, LaunchParams, MountRealization,
    MountRole, RecipeError, ResolvedLaunch, launch_realization, resolve_launch,
};
use proxenos_sandbox::{
    EnvEntry, EnvValue, ExecCommand, ExecStop, ExecutionReport, Mount, Sandbox, SandboxError,
    SandboxRegistry, TerminationReason, codec as sandbox_codec,
};
use proxenos_types::{CapabilityId, RecipeId, SandboxId, SessionId, UserId};
use std::path::{Path, PathBuf};
use std::time::Duration;
use thiserror::Error;

/// Wall-clock cap for the recipe's one-shot `setup_command` exec. Sized
/// for an `npm install -g` cold start (the v1 Claude Code recipe's setup;
/// the pre-baked-layer refinement in `docs/future/0015` §1 removes it).
/// The sandbox's own `limits.wall_time` still bounds its total lifetime.
const SETUP_COMMAND_WALL_TIME: Duration = Duration::from_secs(600);

/// How much trailing stderr a failed setup command carries back in
/// [`RecipeLaunchError::SetupCommandFailed`].
const SETUP_STDERR_TAIL_BYTES: usize = 1024;

/// What a finished setup command's report keeps of its output, stdout and
/// stderr together. Not a guess about setups: `job_list` sends every job the
/// session keeps ([`SESSION_JOB_CAP`](crate::jobs::SESSION_JOB_CAP), 256) with
/// its result in ONE frame, so 256 of these are 12 MiB of the 16.
const SETUP_REPORT_OUTPUT_LIMIT: usize = 48 * 1024;

/// Wall-clock cap for the command that installs the recipe's agent instructions.
/// The shipped ones write a file or two.
const AGENT_INSTRUCTIONS_WALL_TIME: Duration = Duration::from_secs(60);

/// What the install command's report keeps of its output, stdout and stderr
/// together: 256 jobs with this and [`SETUP_REPORT_OUTPUT_LIMIT`] still fit one frame.
const AGENT_INSTRUCTIONS_REPORT_OUTPUT_LIMIT: usize = 1024;

/// How long a launch's first exec waits for the in-sandbox entrypoint's control
/// handshake (`exec_in` reports `NotFound` until it lands — a VM boot on
/// AVF takes ~5-7s). Bounded so a sandbox destroyed mid-boot cannot wedge
/// the launch.
const SETUP_READY_WAIT: Duration = Duration::from_secs(30);

/// Poll interval while waiting out [`SETUP_READY_WAIT`].
const SETUP_READY_POLL: Duration = Duration::from_millis(200);

/// TTL for a recipe-issued credential handle (v1.0/phase-5). The supervisor
/// resolves it ONCE at spawn (post-handshake) and zeroizes, so this only needs
/// to outlive sandbox boot → control handshake; 1h is generous so a slow VM
/// boot never expires it. The handle is session-bound and reachable only
/// through the per-sandbox control channel, so the window is not an exposure.
const CREDENTIAL_HANDLE_TTL: Duration = Duration::from_secs(3600);

/// A fully-provisioned launch: the sandbox, the three issued
/// capabilities, and what the caller runs next.
#[derive(Debug)]
pub struct LaunchOutcome {
    /// The created sandbox record.
    pub sandbox: Sandbox,
    /// The pre-issued `SandboxLifecycle` capability (destroy/signal).
    pub lifecycle_capability_id: CapabilityId,
    /// The pre-issued `NetworkPolicy` capability — its grant is exactly
    /// the recipe's policy; the egress proxy re-checks it per connection.
    pub network_policy_capability_id: CapabilityId,
    /// The per-sandbox `SandboxExec` capability (name-scoped) used for
    /// the setup command and the install command for the agent instructions, and
    /// returned for the interactive entrypoint.
    pub exec_capability_id: CapabilityId,
    /// The recipe's harness invocation, for the caller's follow-up exec.
    pub entrypoint: Vec<String>,
    /// The setup command's report; `None` when the recipe has no setup
    /// step.
    pub setup_report: Option<ExecutionReport>,
    /// How the install command for the agent instructions ended; `None` when the
    /// recipe has none or has them switched off.
    pub agent_instructions: Option<AgentInstructionsOutcome>,
}

/// Why a launch failed. The 4.5 dispatch layer maps these onto the
/// canonical wire codes.
#[derive(Debug, Error)]
#[non_exhaustive]
pub enum RecipeLaunchError {
    /// The kernel has no recipe registry (kernel-level tests only; the
    /// daemon always constructs one).
    #[error("recipe registry not available")]
    RecipeRegistryUnavailable,

    /// No sandbox backend on this host. Checked BEFORE any capability is
    /// issued, so a doomed launch never leaves orphan capabilities.
    #[error("sandbox backend not available on this host")]
    SandboxBackendUnavailable,

    /// No recipe with the requested id.
    #[error("recipe not found")]
    RecipeNotFound,

    /// The recipe exists but the operator disabled it.
    #[error("recipe is disabled")]
    RecipeDisabled,

    /// The recipe declares a fleet seat (`<uuid>.mesh`) and this seat's
    /// grant enforcement is not `on` (gortyn/5.1 P5-13, PRD decision 2:
    /// "born gated"). Checked BEFORE any capability is minted. A seat
    /// with no grant plane (kernel tests only) reads as `off`.
    #[error(
        "a recipe declaring a fleet seat (.mesh) launches only on a seat whose grant \
         enforcement is `on`; this seat is `{posture}` — arm it first \
         (docs/prds/gortyn/phase-1-grant-arming-runbook.md)"
    )]
    FleetSeatNeedsArmedSeat {
        /// The seat's posture (`off` or `audit`), as `EnforcePosture::as_str`.
        posture: &'static str,
    },

    /// The managed harness folder could not be used: a name the folder
    /// guard refuses, a case collision, a placement overlapping the daemon's
    /// own directories, a link where a folder belongs, or a folder another
    /// sandbox of this daemon still uses (release-readiness `future/0141`
    /// B-lite). Checked BEFORE any capability is minted.
    #[error(transparent)]
    HarnessFolder(#[from] HarnessFolderError),

    /// A supplied host path is a link, goes through one, or could not be looked
    /// at. Checked BEFORE any capability is minted.
    #[error(transparent)]
    SharedPath(#[from] SharedPathError),

    /// The registry read or the launch resolution failed (invalid
    /// descriptor, bad launch params, the v1 `credential_handles`
    /// rejection).
    #[error(transparent)]
    Recipe(#[from] RecipeError),

    /// A capability engine operation failed (pre-issue, the exec check,
    /// or a storage-level failure inside the create core's checks). Unless
    /// the sandbox already exists (the exec capability's mint and check),
    /// revoking the pre-issues was attempted first, as for [`Self::Create`].
    #[error("capability operation failed: {0}")]
    Capability(#[from] CapabilityError),

    /// A credential handle the recipe declares could not be issued — the
    /// credential is missing, revoked, or not owned by the launching user.
    /// Enroll it first (`credential enroll`), then re-launch. Revoking the
    /// pre-issues made before it was attempted first, as for [`Self::Create`].
    #[error(
        "recipe credential handle could not be issued \
         (enroll the credential first via `credential enroll`): {0}"
    )]
    Credential(#[from] CredentialError),

    /// The shared create core refused or failed the create. Revoking the
    /// pre-issued capabilities was attempted before this returned (the
    /// gortyn/5.3 security review's U2; best effort, session close the
    /// backstop).
    #[error("sandbox create refused: {0}")]
    Create(CreateRefusal),

    /// The setup command ran and failed. The sandbox EXISTS and keeps
    /// running — the caller holds the lifecycle capability to inspect or
    /// destroy it — and so keeps the recipe's managed harness folder when it
    /// took one: a relaunch is then refused until it is destroyed, which the
    /// message says. The app puts `<recipe> did not start:` before it.
    /// No `recipe.launched` is emitted.
    #[error(
        "the setup step {}. If it was downloading, check your internet connection. \
         Sandbox {sandbox_id} is still running: destroy it before you launch this recipe \
         again.{}",
        setup_end(*exit_code, termination.as_deref()),
        last_error_output(stderr_tail)
    )]
    SetupCommandFailed {
        /// The created (and still-running) sandbox.
        sandbox_id: SandboxId,
        /// The command's exit code, if it exited.
        exit_code: Option<i32>,
        /// The termination-reason discriminant, if the supervisor killed it.
        termination: Option<String>,
        /// Up to `SETUP_STDERR_TAIL_BYTES` (1 KiB) of trailing stderr.
        stderr_tail: String,
    },

    /// The exec transport itself failed (not the command's own exit).
    #[error("sandbox error while a launch's own command ran: {0}")]
    Sandbox(#[from] SandboxError),

    /// The launch's caller went away (its client disconnected, or the daemon
    /// began shutting down) before the launch minted its pre-issues or before
    /// it began the create (`owed/release-readiness/t13/22`). Either stop
    /// removes the image directory this launch made, while it is empty (owed
    /// t4/18), and leaves a managed harness folder, as a failed create does.
    /// A stop before the pre-issues minted nothing; a
    /// stop before the create revoked the pre-issues first, and any credential
    /// handle rows stay, disarmed because each use re-validates its revoked
    /// capability. A create already under way is never interrupted; it runs to
    /// its end.
    #[error("recipe launch stopped: its caller is gone")]
    Stopped,

    /// The `recipe.launched` audit append failed AFTER full provisioning
    /// — the sandbox is up; do not blindly retry the launch.
    #[error("recipe.launched audit append failed (the launch itself succeeded): {0}")]
    Audit(#[from] proxenos_audit::AuditError),
}

/// Launch `recipe_id` with `params` on behalf of the calling principal.
///
/// The caller (the 4.5 dispatch handler) must already have gated the
/// request on `RecipeManage`; this function is the post-gate body.
pub async fn recipe_launch(
    kernel: &Kernel,
    user_id: UserId,
    session_id: SessionId,
    recipe_id: RecipeId,
    params: LaunchParams,
) -> Result<LaunchOutcome, RecipeLaunchError> {
    recipe_launch_until(
        kernel,
        user_id,
        session_id,
        recipe_id,
        params,
        ExecStop::new(),
    )
    .await
}

/// [`recipe_launch`] for a caller that may go away mid-launch (the sync
/// door, `owed/release-readiness/t13/03`): a fired `stop` ends the
/// setup command ([`SandboxRegistry::exec_in_until`]; one
/// `sandbox.exec_failed` names the cause) or the wait for the sandbox to
/// become ready (no row: no command started, so there is no
/// `sandbox.exec_started` to close). The stop is checked at two more points,
/// just before the first pre-issue and just before the create; a stop fired
/// by then ends the launch there with [`RecipeLaunchError::Stopped`]
/// (`owed/release-readiness/t13/22`; the pre-issues revoked first in the
/// second case). It never interrupts the create, which runs to its end
/// either way.
pub async fn recipe_launch_until(
    kernel: &Kernel,
    user_id: UserId,
    session_id: SessionId,
    recipe_id: RecipeId,
    params: LaunchParams,
    stop: ExecStop,
) -> Result<LaunchOutcome, RecipeLaunchError> {
    // Fail fast on missing infrastructure BEFORE issuing anything: a
    // doomed launch must not leave orphan capabilities.
    let Some(recipes) = kernel.recipe_registry.as_ref() else {
        return Err(RecipeLaunchError::RecipeRegistryUnavailable);
    };
    let Some(sandboxes) = kernel.sandbox_registry.as_deref() else {
        return Err(RecipeLaunchError::SandboxBackendUnavailable);
    };

    let recipe = recipes
        .get_recipe(&recipe_id)
        .await?
        .ok_or(RecipeLaunchError::RecipeNotFound)?;
    if !recipe.enabled {
        return Err(RecipeLaunchError::RecipeDisabled);
    }

    // byzantion/9.5: role-mount realization is platform × tier × role ×
    // whether a path was supplied for that role (see `launch_realization`).
    let linux = cfg!(target_os = "linux");
    let windows = cfg!(target_os = "windows");
    let kind = recipe.kind_requested;
    // A stored recipe whose kind does not exist is refused here first, before
    // any mint or folder reservation (the backend-availability precedent above),
    // so a launch that cannot succeed issues and revokes nothing.
    proxenos_recipes::refuse_unknown_kind(kind)?;
    // release-readiness future/0141 B-lite: an omitted harness path on a
    // tier where that role binds realizes as the managed harness folder,
    // reserved for this launch on this daemon. Before any mint (the
    // backend-availability precedent above).
    let mut params = params;
    // The harness role's realization never depends on whether a path was
    // supplied (`launch_realization`'s Harness arm), so `false` is exact.
    // The lifecycle axis is `true`: this launch mints its own lifecycle
    // below, claiming `allow_writable_binds` exactly when the resolved spec
    // carries a writable Bind, and an image claims nothing (the operator's
    // Q6 ruling, 2026-10-19). The `false` rows wait for a non-owner launcher.
    let harness_realization =
        launch_realization(linux, windows, kind, MountRole::Harness, false, true);
    let harness_binds = harness_realization == MountRealization::HostBind;
    let harness_is_image = harness_realization == MountRealization::GuestImage;
    // release-readiness T13 (R-12): the collection refusal, its own step —
    // on every tier, for every supplied role, whatever the recipe mounts,
    // and before any mint. Skipped only when the collection has no location
    // (kernel-level rigs; an unset HOME/LOCALAPPDATA).
    //
    // The refusal is lexical, so it runs on the paths as given and again on
    // what they resolve to. A link on one is refused in between, before the
    // mint and the folder reservation. The create door gets the paths as given,
    // the managed folder's by its place, and looks once more: its N12 warn tests
    // both spellings.
    let collection = kernel
        .harness_collection
        .get()
        .and_then(|c| c.as_ref().ok());
    let bound = kernel.harness_collection_bound.get().or(collection);
    let own_in = |collection: &PathBuf| {
        proxenos_recipes::harness_folder::payload_path(collection, &recipe.id)
    };
    let spellings: Vec<PathBuf> = collection
        .into_iter()
        .chain(bound)
        .chain(kernel.harness_collection_canonical.get())
        .cloned()
        .collect();
    if let Some(collection) = collection {
        harness_folder::check_supplied_paths(&spellings, &own_in(collection), &params.host_paths)?;
    }
    let mut resolved_paths = Vec::with_capacity(params.host_paths.len());
    // The recipe's own folder, where it is and if it is the one supplied. It is
    // the daemon's, so what stands above the collection is the operator's to link.
    let mut own = None;
    for (role, path) in &params.host_paths {
        let resolved = match collection {
            Some(collection)
                if *role == MountRole::Harness
                    && harness_folder::inside(path, &own_in(collection)) =>
            {
                let place = own_place(kernel, collection, own_in(collection)).await?;
                own.insert(place).clone()
            }
            _ => resolve_shared_path(kernel, path.clone()).await?,
        };
        resolved_paths.push((*role, resolved));
    }
    // Named by a link of the system's, the own folder is where it is bound.
    let own = own.or_else(|| bound.map(own_in));
    if let Some(own) = &own {
        harness_folder::check_supplied_paths(&spellings, own, &resolved_paths)?;
    }
    let resolved_path = |role: MountRole| {
        let found = resolved_paths.iter().find(|(r, _)| *r == role);
        found.map(|(_, path)| path.as_path())
    };
    let supplied_own = own.filter(|own| {
        resolved_path(MountRole::Harness).is_some_and(|path| harness_folder::inside(path, own))
    });
    let managed = managed_harness(
        kernel,
        sandboxes,
        &recipe,
        harness_binds,
        supplied_own,
        &mut params,
    )
    .await?;
    let image = managed_image(
        kernel,
        sandboxes,
        &recipe,
        harness_is_image,
        windows,
        &mut params,
    )
    .await?;
    let supplied = |role: MountRole| params.host_paths.iter().any(|(r, _)| *r == role);
    let mut resolved = resolve_launch(&recipe, &params, |role| {
        launch_realization(linux, windows, kind, role, supplied(role), true)
    })?;

    // gortyn/5.1 P5-13 (PRD decision 2, "born gated"): a recipe declaring a
    // fleet seat launches only where this seat's grant posture is `on`. At
    // `off` the local agent door signs unevaluated and at `audit` it signs
    // through an advisory denial, so the per-destination signing record
    // would bind nothing. Before ANY mint (the backend-availability
    // precedent above). Posture is startup-only, so the read holds for the
    // daemon's life. No grant plane — kernel tests only — counts as `off`
    // (the 2026-09-27 design review's F6). Registering the recipe stays
    // allowed at any posture: launch is the gate.
    if !resolved.fleet_seats.is_empty() {
        let posture = kernel
            .grants
            .as_ref()
            .map_or(EnforcePosture::Off, |plane| plane.posture());
        if posture != EnforcePosture::On {
            return Err(RecipeLaunchError::FleetSeatNeedsArmedSeat {
                posture: posture.as_str(),
            });
        }
    }

    // At most one is Some: a tier's harness role binds or is an image.
    let (harness_reservation, image_dir) = match (managed, image) {
        (Some((reservation, payload)), _) => (
            Some(prepare_managed_harness(&recipe, payload, reservation).await?),
            None,
        ),
        (None, Some((reservation, image))) => {
            let (reservation, created) =
                prepare_harness_image_dir(&recipe, image.clone(), reservation).await?;
            (Some(reservation), Some((image, created)))
        }
        (None, None) => (None, None),
    };

    // byzantion/9.1: launch-intent mount records for recipe.launched.
    // The codec helper maps the resolved shapes (under HostBind the role
    // mounts are Binds ⇒ "bind"; under GuestTmpfs they are tmpfs ⇒
    // "tmpfs" — i.e. the realization string follows the chosen
    // MountRealization); `role` is then joined from the recipe's declared
    // mount_spec by guest path. This is launch INTENT: the vehicle the
    // backend actually used (AVF's "virtiofs", Firecracker's "9p") rides
    // sandbox.created, which is the backend's own record.
    let mut launch_mounts = sandbox_codec::mount_records(&resolved.spec.mounts, "bind");
    for rec in &mut launch_mounts {
        if let Some(rm) = recipe
            .mount_spec
            .iter()
            .find(|rm| rm.guest_path.to_string_lossy() == rec.guest_path)
        {
            // The spec has the path as given; a record has the resolved one.
            if let Some(path) = resolved_path(rm.role) {
                rec.host_path = path.to_string_lossy().into_owned();
            }
            rec.role = match rm.role {
                MountRole::Workspace => "workspace",
                MountRole::Harness => "harness",
                // `MountRole` is #[non_exhaustive]; a new role must add
                // its (append-only) string here alongside.
                _ => "unknown",
            }
            .to_string();
        }
    }

    // ---- pre-issuance and create ----------------------------------------
    // Every failure from here until a sandbox exists leaves through the one
    // clean-up below, so no exit forgets a pre-issue or the image directory
    // (owed t13/25 and t4/18).
    let mut preissued = Vec::new();
    let attempt = match preissue(
        kernel,
        user_id,
        session_id,
        &recipe,
        &mut resolved,
        &stop,
        &mut preissued,
    )
    .await
    {
        Ok(ids) => {
            let looked_at = look_at_shares(kernel, resolved.spec).await;
            // Nor does a caller gone during the pre-issues or the look start a
            // create no one will hold (t13/22).
            if stop.is_stopped() {
                Err((RecipeLaunchError::Stopped, REVOKE_REASON_CALLER_GONE))
            } else {
                // The shared gate validates the lifecycle and network-policy grants.
                match create_sandbox_in_process(
                    kernel,
                    user_id,
                    session_id,
                    looked_at,
                    resolved.owning_task,
                    &ids.lifecycle.0.to_string(),
                    &ids.network_policy.0.to_string(),
                    CreateOrigin::Recipe {
                        ssh_dial: ids.ssh_dial,
                    },
                )
                .await
                {
                    Ok(Ok(sandbox)) => Ok((sandbox, ids)),
                    Ok(Err(refusal)) => Err((
                        RecipeLaunchError::Create(refusal),
                        REVOKE_REASON_CREATE_FAILED,
                    )),
                    Err(e) => Err((e.into(), REVOKE_REASON_CREATE_FAILED)),
                }
            }
        }
        Err(e @ RecipeLaunchError::Stopped) => Err((e, REVOKE_REASON_CALLER_GONE)),
        Err(e) => Err((e, REVOKE_REASON_PREISSUE_FAILED)),
    };
    let (sandbox, ids) = match attempt {
        Ok(created) => created,
        // Every error drops the reservation, freeing the folder. A backend
        // that fails AFTER starting the sandbox (an audit append, say) leaves
        // it unheld here: B-lite cannot name a holder it was never told of
        // (`future/0250` carries the durable lease that would).
        Err((error, reason)) => {
            revoke_after_failed_create(kernel, &preissued, session_id, reason).await;
            remove_image_dir_after_failed_create(image_dir, harness_reservation).await;
            // The stop marks itself as what ended the launch, as the ready
            // wait's does, so the sync door's shutdown arm answers it.
            if matches!(error, RecipeLaunchError::Stopped) {
                stop.mark_ended();
            }
            return Err(error);
        }
    };

    // From here every exit leaves the sandbox running, so it holds the
    // folder until its row is terminated.
    if let Some(reservation) = harness_reservation {
        reservation.commit(sandbox.id);
    }

    // ---- the per-sandbox exec capability ---------------------------------
    // Exec capabilities are scoped to sandbox NAMES (glob patterns), so
    // the grant names the just-created sandbox exactly.
    let exec = kernel
        .capabilities
        .issue(
            CapabilityGrant::SandboxExec {
                sandbox_patterns: vec![sandbox.name.clone()],
            },
            CapabilityBinding::Session(session_id),
            user_id,
            session_id,
            None,
            format!("recipe_launch.{}.exec", recipe.name),
        )
        .await?;

    // ---- setup command (env inherits the sandbox's spec env) -------------
    let mut setup_report = None;
    if let Some(argv) = &recipe.setup_command {
        let command = ExecCommand {
            argv: argv.clone(),
            // Empty: the exec child inherits the entrypoint's
            // process env, which carries the spec env (the
            // injected endpoint vars) — verified against the
            // agent-entrypoint's ExecRequest handling.
            env: Vec::new(),
            cwd: None,
            stdin: None,
            capture_stdout: true,
            capture_stderr: true,
            wall_time: SETUP_COMMAND_WALL_TIME,
        };
        let mut report = exec_when_ready(
            kernel,
            session_id,
            exec.id,
            &sandbox,
            "recipe_launch_setup",
            command,
            SETUP_READY_WAIT,
            &stop,
        )
        .await?;
        if report.exit_code != Some(0) {
            return Err(RecipeLaunchError::SetupCommandFailed {
                sandbox_id: sandbox.id,
                exit_code: report.exit_code,
                termination: report
                    .termination
                    .as_ref()
                    .map(sandbox_codec::termination_reason_str),
                stderr_tail: stderr_tail(&report),
            });
        }
        report.keep_output_within(SETUP_REPORT_OUTPUT_LIMIT);
        setup_report = Some(report);
    }

    // ---- the agent instructions (future/0214) ------------------------------
    let agent_instructions = match recipe.agent_instructions.as_ref().filter(|i| !i.off) {
        Some(instructions) => {
            // After a setup the sandbox is no longer booting.
            let ready_wait = if setup_report.is_some() {
                Duration::ZERO
            } else {
                SETUP_READY_WAIT
            };
            let ended = place_agent_instructions(
                kernel,
                session_id,
                exec.id,
                &sandbox,
                instructions,
                ready_wait,
                &stop,
            )
            .await?;
            if ended.result != AgentInstructionsResult::Ran {
                // Never its output: the command may have printed a secret.
                tracing::warn!(
                    recipe_id = %recipe_id.0,
                    recipe = %recipe.name,
                    sandbox_id = %sandbox.id,
                    result = ended.result.as_str(),
                    exit_code = ?ended.exit_code,
                    detail = %ended.detail,
                    "the agent instructions were not installed; the launch continues"
                );
            }
            Some(ended)
        }
        None => None,
    };

    // ---- recipe.launched --------------------------------------------------
    let payload = audit_proto::RecipeLaunchedPayload {
        recipe_content_hash: proxenos_recipes::content_hash(&recipe)?,
        kind_requested: sandbox_codec::kind_request_str(recipe.kind_requested).to_string(),
        recipe_id: recipe_id.0.to_string(),
        name: recipe.name.clone(),
        sandbox_id: sandbox.id.0.to_string(),
        lifecycle_capability_id: ids.lifecycle.0.to_string(),
        network_policy_capability_id: ids.network_policy.0.to_string(),
        exec_capability_id: exec.id.0.to_string(),
        mounts: launch_mounts,
        agent_instructions_result: agent_instructions
            .as_ref()
            .map(|n| n.result.as_str().to_string())
            .unwrap_or_default(),
        agent_instructions_exit_code: agent_instructions.as_ref().and_then(|n| n.exit_code),
    };
    kernel
        .audit
        .append(build_event(payload, None, Some(session_id), None, None))
        .await?;

    Ok(LaunchOutcome {
        sandbox,
        lifecycle_capability_id: ids.lifecycle,
        network_policy_capability_id: ids.network_policy,
        exec_capability_id: exec.id,
        entrypoint: recipe.entrypoint.clone(),
        setup_report,
        agent_instructions,
    })
}

/// Run one of the launch's own commands in the sandbox just created, waiting
/// until the sandbox can take one.
///
/// A live backend's exec resolves through the in-sandbox control channel, which
/// reports `NotFound` until the entrypoint completes its handshake (a VM boot).
/// Right after a successful create the id is known-good, so `NotFound` here
/// means "not ready yet" — poll for at most `ready_wait`, and return it when
/// that has passed.
/// (Found by the 4.7 live AVF e2e; the fake-registry kernel tests are ready
/// instantly, which is why 4.3 never saw it.)
#[allow(clippy::too_many_arguments)]
async fn exec_when_ready(
    kernel: &Kernel,
    session_id: SessionId,
    exec_capability: CapabilityId,
    sandbox: &Sandbox,
    operation_summary: &str,
    command: ExecCommand,
    ready_wait: Duration,
    stop: &ExecStop,
) -> Result<ExecutionReport, RecipeLaunchError> {
    let pass = kernel
        .capabilities
        .check(
            exec_capability,
            &CapabilityGrant::SandboxExec {
                sandbox_patterns: vec![sandbox.name.clone()],
            },
            CheckContext {
                calling_task: None,
                calling_session: Some(session_id),
                calling_sandbox: None,
                operation_summary: operation_summary.to_string(),
            },
        )
        .await?;
    let Some(registry) = kernel.sandbox_registry.as_ref() else {
        // Unreachable (the launch checked it; the registry handle is fixed at
        // construction) — kept as a refusal rather than a panic.
        return Err(RecipeLaunchError::SandboxBackendUnavailable);
    };
    let deadline = tokio::time::Instant::now() + ready_wait;
    loop {
        match registry
            .exec_in_until(pass.clone(), sandbox.id, command.clone(), stop.clone())
            .await
        {
            // The stop ends the wait at once, not a poll later, and
            // never tries the exec again: no command starts, no row.
            Err(SandboxError::NotFound) if stop.is_stopped() => {
                stop.mark_ended();
                return Err(SandboxError::NotFound.into());
            }
            Err(SandboxError::NotFound) if tokio::time::Instant::now() < deadline => {
                tokio::select! {
                    biased;
                    _ = stop.stopped() => {
                        stop.mark_ended();
                        return Err(SandboxError::NotFound.into());
                    }
                    _ = tokio::time::sleep(SETUP_READY_POLL) => {}
                }
            }
            other => return Ok(other?),
        }
    }
}

/// How a launch's install command for the agent instructions ended. The strings
/// are `recipe.launched`'s `agent_instructions_result` and **append-only**.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AgentInstructionsResult {
    /// The command ended with exit code 0. That says nothing about whether the
    /// agent reads the place it wrote to.
    Ran,
    /// It ended otherwise, or never ran.
    Failed,
    /// It was not done at `AGENT_INSTRUCTIONS_WALL_TIME`: it was stopped, or its sandbox
    /// never took it.
    WallClock,
}

impl AgentInstructionsResult {
    /// The append-only word.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Ran => "ran",
            Self::Failed => "failed",
            Self::WallClock => "wall_clock",
        }
    }
}

/// What a launch reports about its install command for the agent instructions.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AgentInstructionsOutcome {
    /// How it ended.
    pub result: AgentInstructionsResult,
    /// The command's exit code, where it has one.
    pub exit_code: Option<i32>,
    /// proxd's own words where an exit code says nothing, else empty.
    pub detail: String,
    /// The end of what the command printed, at most
    /// `AGENT_INSTRUCTIONS_REPORT_OUTPUT_LIMIT` of both together.
    pub stdout: Vec<u8>,
    /// As `stdout`.
    pub stderr: Vec<u8>,
}

/// Run the install command for the agent instructions with their text
/// (`future/0214`). They are a help and not a part of the sandbox: whatever
/// becomes of the command, the launch goes on. The errors are the ones that end
/// a launch by themselves: the sandbox has ended, its channel is lost, the exec
/// capability no longer holds, or the launch's caller is gone. `ready_wait` is
/// zero after a setup: the sandbox has been ready then, so `NotFound` says that
/// its channel is gone.
async fn place_agent_instructions(
    kernel: &Kernel,
    session_id: SessionId,
    exec_capability: CapabilityId,
    sandbox: &Sandbox,
    instructions: &AgentInstructions,
    ready_wait: Duration,
    stop: &ExecStop,
) -> Result<AgentInstructionsOutcome, RecipeLaunchError> {
    let command = ExecCommand {
        argv: vec![
            "/bin/sh".into(),
            "-e".into(),
            "-c".into(),
            instructions.command.clone(),
        ],
        // A variable of this exec, on top of the inherited ones. It crosses the
        // control channel, so its spaces and line breaks arrive as they are.
        env: vec![EnvEntry {
            name: AGENT_INSTRUCTIONS_ENV.into(),
            value: EnvValue::Literal(instructions.text_or_default().into()),
        }],
        cwd: None,
        stdin: None,
        capture_stdout: true,
        capture_stderr: true,
        wall_time: AGENT_INSTRUCTIONS_WALL_TIME,
    };
    let ran = exec_when_ready(
        kernel,
        session_id,
        exec_capability,
        sandbox,
        "recipe_launch_agent_instructions",
        command,
        ready_wait,
        stop,
    )
    .await;
    let not_run = |detail: String| AgentInstructionsOutcome {
        result: AgentInstructionsResult::Failed,
        exit_code: None,
        detail,
        stdout: Vec::new(),
        stderr: Vec::new(),
    };
    let mut report = match ran {
        Ok(report) => report,
        // Without a setup nothing else waits for the sandbox, so a slow boot
        // must not fail the launch. Only a sandbox that has ended does.
        Err(e @ RecipeLaunchError::Sandbox(SandboxError::NotFound)) if !ready_wait.is_zero() => {
            return if goes_on(kernel, sandbox.id, stop).await {
                Ok(not_run(format!(
                    "the sandbox was not ready within {} seconds, so the command did not run",
                    ready_wait.as_secs()
                )))
            } else {
                Err(e)
            };
        }
        Err(RecipeLaunchError::Sandbox(e @ SandboxError::ExecOutputLost)) => {
            if !goes_on(kernel, sandbox.id, stop).await {
                return Err(SandboxError::NotFound.into());
            }
            return Ok(not_run(e.to_string()));
        }
        // A fault of proxd's own store, before the command was sent. It says
        // nothing about the sandbox or the capability, so it ends no launch.
        Err(
            e @ (RecipeLaunchError::Sandbox(SandboxError::Storage(_))
            | RecipeLaunchError::Capability(
                CapabilityError::Storage(_) | CapabilityError::AuditWrite(_),
            )),
        ) => {
            if !goes_on(kernel, sandbox.id, stop).await {
                return Err(SandboxError::NotFound.into());
            }
            tracing::warn!(sandbox_id = %sandbox.id, error = %e, "a store fault stopped the install command for the agent instructions");
            return Ok(not_run(
                "proxd's own store failed, so the command did not run".into(),
            ));
        }
        Err(e) => return Err(e),
    };
    // The sandbox can end while a command is stopped at its time limit, or ended
    // by a signal, and the report is the same. This finds an end whose row is
    // closed by now. Mostly it is not yet: the row closes last, so such a sandbox
    // can still be reported as launched (`future/0341`).
    if report.termination.is_some() && !goes_on(kernel, sandbox.id, stop).await {
        return Err(SandboxError::NotFound.into());
    }
    report.keep_output_within(AGENT_INSTRUCTIONS_REPORT_OUTPUT_LIMIT);
    let (result, detail) = match (&report.termination, report.exit_code) {
        (Some(TerminationReason::WallClockExceeded), _) => (
            AgentInstructionsResult::WallClock,
            format!(
                "the command was not done after {} seconds",
                AGENT_INSTRUCTIONS_WALL_TIME.as_secs()
            ),
        ),
        (Some(TerminationReason::Killed { signal }), _) => (
            AgentInstructionsResult::Failed,
            format!("the command was ended by signal {signal}"),
        ),
        (None, Some(0)) => (AgentInstructionsResult::Ran, String::new()),
        (None, Some(_)) => (AgentInstructionsResult::Failed, String::new()),
        (other, _) => (
            AgentInstructionsResult::Failed,
            other
                .as_ref()
                .map(sandbox_codec::termination_reason_str)
                .unwrap_or_default(),
        ),
    };
    Ok(AgentInstructionsOutcome {
        result,
        exit_code: report.exit_code,
        detail,
        stdout: report.stdout.unwrap_or_default(),
        stderr: report.stderr.unwrap_or_default(),
    })
}

/// Whether a launch goes on after an install command that did not end by itself.
/// Not if the launch's caller is gone or proxd stops, which such an end does not
/// say, and not if the sandbox has ended.
async fn goes_on(kernel: &Kernel, id: SandboxId, stop: &ExecStop) -> bool {
    let runs = still_runs(kernel, id).await;
    // Last, because the caller can leave while the row is read.
    if stop.is_stopped() {
        stop.mark_ended();
        return false;
    }
    runs
}

/// Whether the sandbox's row is there and open. A row that cannot be read does
/// not say that the sandbox has ended, so it counts as open.
async fn still_runs(kernel: &Kernel, id: SandboxId) -> bool {
    let Some(registry) = kernel.sandbox_registry.as_ref() else {
        // Unreachable, as in `exec_when_ready`.
        return false;
    };
    match registry.get(id).await {
        Ok(row) => row.is_some_and(|s| s.terminated_at.is_none()),
        Err(error) => {
            tracing::warn!(sandbox_id = %id, %error, "the sandbox's row could not be read after its install command");
            true
        }
    }
}

/// What [`preissue`] minted that the create names.
struct PreIssued {
    lifecycle: CapabilityId,
    network_policy: CapabilityId,
    ssh_dial: Option<CapabilityId>,
}

/// Mint the launch's pre-issues (the module doc has the authority model) and
/// put their ids into `resolved`'s spec. Each id goes into `preissued` as soon
/// as it is minted, so on an error the caller still has every one to revoke.
/// The exception is a mint whose own `capability.issued` append failed: the
/// engine returns no id for it, and session close revokes it.
async fn preissue(
    kernel: &Kernel,
    user_id: UserId,
    session_id: SessionId,
    recipe: &HarnessRecipe,
    resolved: &mut ResolvedLaunch,
    stop: &ExecStop,
    preissued: &mut Vec<CapabilityId>,
) -> Result<PreIssued, RecipeLaunchError> {
    // byzantion/8.3: the lifecycle grant is DIRECT-SCOPED to the recipe's
    // declared tier — exactly as NetworkPolicy is direct-scoped below,
    // not issued from the owner template. A VM-floor recipe's holder is
    // thus bound to the separate-kernel tier: an under-floor create is
    // refused by the keystone, and a supplied lifecycle cap wider than
    // the recipe declares cannot widen the launch. The create core
    // re-checks the grant against the requested tier.
    // byzantion/9.11: same scoping on the writable-binds axis — the
    // grant claims it only when the RESOLVED spec (the recipe's declared
    // mounts realized for this platform × tier) actually carries a
    // writable host bind; a tmpfs-realized role mount claims nothing.
    let has_writable_bind = resolved.spec.mounts.iter().any(|m| {
        matches!(
            m,
            Mount::Bind {
                readonly: false,
                ..
            }
        )
    });
    // A caller already gone gets nothing minted (t13/22).
    if stop.is_stopped() {
        return Err(RecipeLaunchError::Stopped);
    }
    let lifecycle = kernel
        .capabilities
        .issue(
            CapabilityGrant::SandboxLifecycle {
                allowed_tiers: vec![tier_of(recipe.kind_requested)],
                allow_writable_binds: has_writable_bind,
            },
            CapabilityBinding::Session(session_id),
            user_id,
            session_id,
            None,
            format!("recipe_launch.{}.sandbox_lifecycle", recipe.name),
        )
        .await?
        .id;
    preissued.push(lifecycle);
    let network_policy = kernel
        .capabilities
        .issue(
            CapabilityGrant::NetworkPolicy(recipe.network_policy.clone()),
            CapabilityBinding::Session(session_id),
            user_id,
            session_id,
            None,
            format!("recipe_launch.{}.network_policy", recipe.name),
        )
        .await?
        .id;
    preissued.push(network_policy);

    // gortyn/5.1 P5-1b (decision 3): a recipe declaring fleet seats gets ONE
    // `SshDial` scoped to exactly those seats — canonical and deduplicated
    // by the shape rule, because construction does neither — session-bound
    // beside the `NetworkPolicy`. The v1 bound again: exactly the recipe's
    // declared grants, never a factory. The id reaches the sandbox's egress
    // entry in-process (`CreateOrigin::Recipe`), never a spec or wire field;
    // `capability.issued` records the mint and `recipe.launched` is unchanged.
    let ssh_dial = if resolved.fleet_seats.is_empty() {
        None
    } else {
        Some(
            kernel
                .capabilities
                .issue(
                    CapabilityGrant::SshDial {
                        target_device_uuids: resolved.fleet_seats.clone(),
                    },
                    CapabilityBinding::Session(session_id),
                    user_id,
                    session_id,
                    None,
                    format!("recipe_launch.{}.ssh_dial", recipe.name),
                )
                .await?
                .id,
        )
    };
    preissued.extend(ssh_dial);

    if recipe.agent_brokering {
        // gortyn/phase-6 (P6-18): EXACTLY the recipe's approval rung (field 27;
        // `deny` when it says nothing) — the v1 bound again, never a factory,
        // and never a rung the recipe did not declare. The door reads the held
        // rung per request from its one presence check (O2).
        let agent = kernel
            .capabilities
            .issue(
                CapabilityGrant::AgentBrokering {
                    approval: recipe.agent_approval,
                },
                CapabilityBinding::Session(session_id),
                user_id,
                session_id,
                None,
                format!("recipe_launch.{}.agent_brokering", recipe.name),
            )
            .await?;
        preissued.push(agent.id);
        // gortyn/4.3 (P4-34): a recipe that names a forwarding target gets a
        // SECOND pre-issue, scoped to exactly that one seat. EXACTLY tag 28
        // and tag 29{[target]} — the module doc's v1 bound, and the reason
        // this is a single-target grant rather than a factory: the authority
        // a sandbox holds must name its own target and leave a
        // `capability.issued` row saying so.
        let forward = match &recipe.agent_forward_target {
            None => None,
            Some(target) => Some(
                kernel
                    .capabilities
                    .issue(
                        CapabilityGrant::AgentForward {
                            target_device_uuids: vec![target.clone()],
                        },
                        CapabilityBinding::Session(session_id),
                        user_id,
                        session_id,
                        None,
                        format!("recipe_launch.{}.agent_forward", recipe.name),
                    )
                    .await?,
            ),
        };
        preissued.extend(forward.as_ref().map(|f| f.id));
        for mount in &mut resolved.spec.mounts {
            if let Mount::AgentSocket {
                capability_id,
                forward_capability_id,
                ..
            } = mount
            {
                *capability_id = Some(agent.id);
                *forward_capability_id = forward.as_ref().map(|f| f.id);
            }
        }
    }

    // ---- credential handles (v1.0/phase-5) ------------------------------
    // For each declared handle: mint a minimal CredentialUse cap (the
    // credential + operation it names), check it for the pass issue_handle
    // requires, issue a SESSION-bound handle (the supervisor's per-sandbox
    // use tolerates the task-scoped call), and append the EnvValue::Credential
    // entry to the spec. The supervisor resolves it post-handshake and
    // zeroizes (foundation 4.9) — no new injection code. Mirrors the
    // NetworkPolicy pre-issuance authority model: direct scoped minting by the
    // launching owner, exactly the recipe's declared grant, no wider. Failures
    // (credential missing / revoked) abort before create — no orphan sandbox.
    for cref in &recipe.credential_handles {
        let use_grant = CapabilityGrant::CredentialUse {
            credential_ids: vec![cref.credential_id],
            operations: vec![cref.operation.clone()],
        };
        let use_cap = kernel
            .capabilities
            .issue(
                use_grant.clone(),
                CapabilityBinding::Session(session_id),
                user_id,
                session_id,
                None,
                format!("recipe_launch.{}.credential_use", recipe.name),
            )
            .await?;
        // Its handle re-validates this capability on every use, so revoking
        // it disarms the handle too.
        preissued.push(use_cap.id);
        let use_pass = kernel
            .capabilities
            .check(
                use_cap.id,
                &use_grant,
                CheckContext {
                    calling_task: None,
                    calling_session: Some(session_id),
                    calling_sandbox: None,
                    operation_summary: format!("recipe_launch.{}.issue_handle", recipe.name),
                },
            )
            .await?;
        let handle = kernel
            .broker
            .issue_handle(
                use_pass,
                cref.credential_id,
                None,             // granted_to_task
                Some(session_id), // granted_to_session
                vec![cref.operation.clone()],
                CREDENTIAL_HANDLE_TTL,
                None, // use_count_limit (the supervisor injects once; None avoids a spurious trip)
                session_id,
            )
            .await?;
        resolved.spec.env.push(EnvEntry {
            name: cref.env_name.clone(),
            value: EnvValue::Credential {
                handle_id: handle.id,
                operation: cref.operation.clone(),
            },
        });
    }

    Ok(PreIssued {
        lifecycle,
        network_policy,
        ssh_dial,
    })
}

/// Where `own`, the recipe's folder or image in `collection`, lies today
/// ([`harness_folder::look_at_own`]).
async fn own_place(
    kernel: &Kernel,
    collection: &Path,
    own: PathBuf,
) -> Result<PathBuf, SharedPathError> {
    let at_start = kernel.harness_collection_bound.get();
    let at_start = at_start.map_or(collection, PathBuf::as_path).to_owned();
    let collection = collection.to_owned();
    look_at(kernel, own, move |own| {
        harness_folder::look_at_own(&collection, &at_start, own)
    })
    .await
}

/// The collection that holds `own`, a recipe's folder or image:
/// `<collection>/<recipe id>/<name>`.
fn collection_of(own: &Path) -> &Path {
    own.ancestors().nth(2).unwrap_or(own)
}

/// The managed harness folder for this launch, if it takes one: supplies
/// the path when the harness role binds and none was given, and applies the
/// same coordination to a supplied path that IS this recipe's folder. A path
/// outside the collection is today's explicit override, untouched. (Any
/// other path inside or containing the collection was already refused by
/// the launch's collection step.) `supplied_own` is the recipe's own folder, as
/// that step found it, if it is the one supplied.
///
/// With no collection configured (kernel-level rigs), an omitted path falls
/// through to `resolve_launch`'s missing-path refusal.
async fn managed_harness(
    kernel: &Kernel,
    sandboxes: &dyn SandboxRegistry,
    recipe: &HarnessRecipe,
    harness_binds: bool,
    supplied_own: Option<PathBuf>,
    params: &mut LaunchParams,
) -> Result<Option<(Reservation, PathBuf)>, RecipeLaunchError> {
    if !harness_binds || !declares_harness(recipe) {
        return Ok(None);
    }
    let supplied = |(role, _): &(MountRole, PathBuf)| *role == MountRole::Harness;
    let supplied = params.host_paths.iter().any(supplied);
    let collection = match kernel.harness_collection.get() {
        Some(Ok(collection)) if supplied_own.is_some() || !supplied => collection,
        Some(Err(unavailable)) if !supplied => {
            return Err(HarnessFolderError::CollectionUnavailable(*unavailable).into());
        }
        _ => return Ok(None),
    };
    // The placement check is lexical, so it runs on the configured spelling and
    // on the place itself: the state directory may be spelled like either.
    let plan = |collection: &Path| {
        harness_folder::plan_payload(
            collection,
            &recipe.id,
            kernel.state_dir.get().map(PathBuf::as_path),
            kernel
                .runtime_dir
                .get()
                .map(Vec::as_slice)
                .unwrap_or_default(),
        )
    };
    let name = plan(collection)?;
    // Prepared and bound where it is: the create door follows no link of the
    // operator's. Looked at before a folder is made behind one.
    let payload = match supplied_own {
        Some(place) => place,
        None => own_place(kernel, collection, name.clone()).await?,
    };
    plan(collection_of(&payload))?;
    // Reserve BEFORE touching the folder: a folder in use is not adopted. By its
    // name, which stays when the operator moves the place.
    let reservation = kernel.harness_folders.reserve(&name, sandboxes).await?;
    // Bind the spelling `prepare` checks, never the caller's.
    params
        .host_paths
        .retain(|(role, _)| *role != MountRole::Harness);
    params
        .host_paths
        .push((MountRole::Harness, payload.clone()));
    Ok(Some((reservation, payload)))
}

/// The recipe's harness image for this launch, if its tier takes one
/// (release-readiness harness image): derives the path from the recipe id,
/// sets it on the params, and reserves it on this daemon so a second launch
/// of the same recipe is refused before any mint, naming the holder. The
/// image's directory is prepared later ([`prepare_harness_image_dir`]); the
/// file itself is the backend's.
///
/// With no collection configured (kernel-level rigs), the params carry no
/// image and `resolve_launch` refuses the launch.
async fn managed_image(
    kernel: &Kernel,
    sandboxes: &dyn SandboxRegistry,
    recipe: &HarnessRecipe,
    harness_is_image: bool,
    windows: bool,
    params: &mut LaunchParams,
) -> Result<Option<(Reservation, PathBuf)>, RecipeLaunchError> {
    if !harness_is_image || !declares_harness(recipe) {
        return Ok(None);
    }
    let collection = match kernel.harness_collection.get() {
        Some(Ok(collection)) => collection,
        Some(Err(unavailable)) => {
            return Err(
                harness_folder::for_image(HarnessFolderError::CollectionUnavailable(*unavailable))
                    .into(),
            );
        }
        None => return Ok(None),
    };
    let plan = |collection: &Path| {
        harness_folder::plan_image(
            collection,
            &recipe.id,
            windows,
            kernel.state_dir.get().map(PathBuf::as_path),
            kernel
                .runtime_dir
                .get()
                .map(Vec::as_slice)
                .unwrap_or_default(),
        )
        .map_err(harness_folder::for_image)
    };
    let name = plan(collection)?;
    // The folder's way (`managed_harness`). Windows keeps the configured spelling:
    // the resolved one is a verbatim path there.
    let image = if windows {
        name.clone()
    } else {
        let place = own_place(kernel, collection, name.clone()).await?;
        plan(collection_of(&place))?;
        place
    };
    let reservation = kernel
        .harness_folders
        .reserve(&name, sandboxes)
        .await
        .map_err(harness_folder::for_image)?;
    params.harness_image = Some(image.clone());
    Ok(Some((reservation, image)))
}

/// Create or adopt the reserved image's directory — after every refusal made
/// before create and before the first mint, with the reservation travelling
/// into the blocking task exactly as [`prepare_managed_harness`]'s does.
/// Returns the levels it created, so a launch that then returns an error before
/// it holds a sandbox (a VM tier this host lacks, say) removes the recipe
/// directory it made ([`remove_image_dir_after_failed_create`]).
async fn prepare_harness_image_dir(
    recipe: &HarnessRecipe,
    image: PathBuf,
    reservation: Reservation,
) -> Result<(Reservation, CreatedLevels), RecipeLaunchError> {
    let at = image.clone();
    let (created, network, image, reservation) =
        blocking("creating or adopting the image's folder", at, move || {
            let created =
                harness_folder::prepare_image_dir(&image).map_err(harness_folder::for_image)?;
            // The image FILE is the backend's and need not exist yet, so ask
            // about its directory (just created or adopted above).
            let network = image.parent().and_then(harness_folder::network_filesystem);
            Ok((created, network, image, reservation))
        })
        .await?;
    if let Some(fs) = network {
        tracing::warn!(
            path = %image.display(),
            filesystem = %fs,
            "the harness image is on a network filesystem: its lock may not exclude another \
             machine sharing this home"
        );
    }
    tracing::info!(
        recipe = %recipe.name,
        path = %image.display(),
        created = ?created,
        "harness image folder"
    );
    Ok((reservation, created))
}

/// When a launch returns an error before it holds a sandbox (a failed create, a
/// failed pre-issue, a caller gone), remove the recipe directory it made for
/// the harness image, while it is empty
/// ([`harness_folder::remove_created_recipe_dir`] has the rule and its
/// bound). The reservation travels into the blocking task, so the image stays
/// held until the removal returns, even if the launch future is dropped. The
/// result is logged and never changes the launch's own error.
async fn remove_image_dir_after_failed_create(
    image_dir: Option<(PathBuf, CreatedLevels)>,
    reservation: Option<Reservation>,
) {
    let Some((image, created)) = image_dir else {
        return;
    };
    let at = image.clone();
    let outcome = blocking("removing the image's folder", at.clone(), move || {
        let removed = harness_folder::remove_created_recipe_dir(&image, created);
        drop(reservation);
        Ok(removed)
    })
    .await;
    let error = match outcome {
        Ok(Ok(removed)) => {
            tracing::info!(
                path = %at.display(),
                removed,
                "the failed launch's harness image folder"
            );
            return;
        }
        // Expected when the backend made the image file before it failed:
        // the folder rightly stays.
        Ok(Err(e)) if e.kind() == std::io::ErrorKind::DirectoryNotEmpty => {
            tracing::info!(
                path = %at.display(),
                removed = false,
                "the failed launch's harness image folder is not empty; it stays"
            );
            return;
        }
        Ok(Err(e)) => e.to_string(),
        Err(e) => e.to_string(),
    };
    tracing::warn!(
        path = %at.display(),
        %error,
        "the failed launch's harness image folder could not be removed; it stays"
    );
}

fn declares_harness(recipe: &HarnessRecipe) -> bool {
    recipe
        .mount_spec
        .iter()
        .any(|m| m.role == MountRole::Harness)
}

/// Create or adopt the reserved folder — after every refusal made before
/// create, so a launch refused there leaves nothing on disk, and before the
/// first capability is minted. A refusal AT create (the tier unavailable,
/// the backend failing) leaves the folder; the reservation is released.
///
/// The reservation travels INTO the blocking task: if the launch future is
/// dropped mid-prepare, the folder stays held until the detached work is
/// done, and only then frees (an uncommitted reservation dropped there).
async fn prepare_managed_harness(
    recipe: &HarnessRecipe,
    payload: PathBuf,
    reservation: Reservation,
) -> Result<Reservation, RecipeLaunchError> {
    let at = payload.clone();
    let (created, network, payload, reservation) =
        blocking("creating or adopting the folder", at, move || {
            let created = harness_folder::prepare(&payload)?;
            let network = harness_folder::network_filesystem(&payload);
            Ok((created, network, payload, reservation))
        })
        .await?;
    if let Some(fs) = network {
        tracing::warn!(
            path = %payload.display(),
            filesystem = %fs,
            "the managed harness folder is on a network filesystem: the one-sandbox-per-folder \
             rule holds only for this daemon, and another machine sharing this home can use \
             the same folder at the same time"
        );
    }
    tracing::info!(
        recipe = %recipe.name,
        path = %payload.display(),
        created,
        "managed harness folder"
    );
    Ok(reservation)
}

/// Run the harness folder's filesystem work (`step`, on `path`) on the
/// blocking pool. A join failure (the task panicked) is an I/O-class failure
/// of this launch that names the step, the path and the panic.
async fn blocking<T: Send + 'static>(
    step: &'static str,
    path: PathBuf,
    work: impl FnOnce() -> Result<T, HarnessFolderError> + Send + 'static,
) -> Result<T, HarnessFolderError> {
    tokio::task::spawn_blocking(work)
        .await
        .unwrap_or_else(|join| {
            Err(HarnessFolderError::Io {
                path,
                source: std::io::Error::other(format!("{step} did not finish: {join}")),
            })
        })
}

/// The `capability.revoked` reason for a failed create's pre-issues.
const REVOKE_REASON_CREATE_FAILED: &str = "recipe_launch: the sandbox create failed";

/// The `capability.revoked` reason for the earlier pre-issues of a launch that
/// failed on a later one (`owed/release-readiness/t13/25`).
const REVOKE_REASON_PREISSUE_FAILED: &str = "recipe_launch: a pre-issue failed";

/// The `capability.revoked` reason for a stopped launch's pre-issues
/// (`owed/release-readiness/t13/22`): its caller went away before the create.
const REVOKE_REASON_CALLER_GONE: &str = "recipe_launch: its caller is gone";

/// Revoke a launch's pre-issues when it ends before holding a sandbox: a
/// failed create (the gortyn/5.3 security review's U2; the module docs), a
/// pre-issue that failed after others were made (t13/25), or a stop before
/// the create (t13/22). `reason` says which. Best effort: a
/// revocation that fails is logged and the rest still run, and the launch's
/// own error is what the caller gets. Each `capability.revoked` row names the
/// capability's owner (this launch's user) and `session_id`. The engine
/// commits a revocation before its rows, so a revoke always takes effect and a
/// failed call may have revoked the capability without its row (`future/0156`,
/// an audit-store fault); one it did not revoke is still session-bound, and
/// session close revokes it.
async fn revoke_after_failed_create(
    kernel: &Kernel,
    preissued: &[CapabilityId],
    session_id: SessionId,
    reason: &'static str,
) {
    for &id in preissued {
        if let Err(e) = kernel
            .capabilities
            .revoke(id, reason.into(), session_id)
            .await
        {
            tracing::warn!(
                capability_id = %id.0,
                error = %e,
                reason,
                "recipe_launch: revoking a pre-issued capability returned an error; it may \
                 be revoked without its capability.revoked row, or still live until its \
                 session closes"
            );
        }
    }
}

/// How a setup command that did not succeed ended, for
/// [`RecipeLaunchError::SetupCommandFailed`].
fn setup_end(exit_code: Option<i32>, termination: Option<&str>) -> String {
    let limit = sandbox_codec::termination_reason_str(&TerminationReason::WallClockExceeded);
    match (exit_code, termination) {
        (Some(code), _) => format!("failed (exit code {code})"),
        (None, Some(reason)) if reason == limit => format!(
            "was stopped (it took longer than {} minutes)",
            SETUP_COMMAND_WALL_TIME.as_secs() / 60
        ),
        (None, Some(reason)) => format!("was stopped ({reason})"),
        (None, None) => "failed".to_owned(),
    }
}

/// The last sentence of [`RecipeLaunchError::SetupCommandFailed`], with the
/// space before it, or nothing when the command wrote no error output.
fn last_error_output(stderr_tail: &str) -> String {
    if stderr_tail.trim().is_empty() {
        String::new()
    } else {
        format!(" Last error output: {stderr_tail}")
    }
}

/// Up to the last [`SETUP_STDERR_TAIL_BYTES`] of captured stderr, lossily
/// decoded.
fn stderr_tail(report: &ExecutionReport) -> String {
    let bytes = report.stderr.as_deref().unwrap_or_default();
    let start = bytes.len().saturating_sub(SETUP_STDERR_TAIL_BYTES);
    String::from_utf8_lossy(&bytes[start..]).into_owned()
}
