// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! Recipe commands (v1.0/8.5) — list/save/remove over the recipe RPCs
//! (tags 80–83, and 104 since release-readiness T13), async launch via the
//! 8.2 submit door
//! (tag 92, watched by the 8.4 job layer), and the sandbox status
//! surface (tags 41/43 + the `recipe.launched` audit join).
//!
//! The descriptor round-trips through the canonical domain
//! conversions: wire proto → `proxenos_recipes::codec::proto_to_recipe`
//! (which validates) → the pane DTO, and back via `recipe_to_proto` —
//! discriminant strings come from the crate-owned `*_str`/`*_from_str`
//! pairs (`proxenos-recipes` for role/flavor/lifetime,
//! `proxenos-credentials` for operations), never a second table.
//!
//! Edit/disable mechanics (release-readiness T13, `future/0268`): a save of
//! an existing recipe and the kill-switch toggle are ONE in-place
//! `UpdateRecipe` (tag 104). The id is kept for the recipe's life, so the
//! harness folder and the remembered workspace (both keyed by it) survive
//! an edit; the daemon appends `recipe.updated`, the diff. The update is a
//! compare-and-swap on the content hash of the descriptor the editor
//! LOADED ([`RecipeView::content_hash`]): a save from a stale load — another
//! session's edit or toggle since — is refused, never silently overwritten.
//! An update that fails wrote nothing, so there is nothing to restore.

use crate::audit::query_all_of_kind;
use crate::daemon::DaemonState;
use crate::types::{
    AgentInstructionsDefaultsView, AgentInstructionsPresetView, AgentInstructionsView,
    AllowedDestinationView, AppError, CredentialHandleRefView, EgressGroupPresenceView,
    EgressGroupToggleView, EgressGroupView, EndpointConfigView, EnvVarView, LaunchMountArg,
    LaunchPlanView, LaunchRoleView, MemoryOvercommit, RecipeLaunchEvent, RecipeLimitsView,
    RecipeListView, RecipeMountView, RecipeView, RecipeWriteCheck, RowMembershipView, SandboxView,
};
use prost::Message;
use proxenos_capabilities::{
    AgentApproval, AllowedDestination, DnsHostPattern, EgressGroup, GroupPresence, NetworkPolicy,
    Protocol, group_presence, wildcard_note,
};
use proxenos_credentials::store::{operation_from_str, operation_str};
use proxenos_proto::audit as audit_proto;
use proxenos_proto::ipc as proto;
use proxenos_recipes::codec::{mount_role_to_proto, proto_to_recipe, recipe_to_proto};
use proxenos_recipes::types::{
    AgentInstructions, EndpointConfig, HarnessRecipe, MountRole, RecipeEnvEntry, RecipeMount,
    api_flavor_from_str, api_flavor_str, lifetime_from_str, lifetime_str, mount_role_from_str,
    mount_role_str,
};
use proxenos_recipes::{MountRealization, launch_realization};
use proxenos_sandbox::{ResourceLimits, SandboxKindRequest};
use proxenos_types::{CredentialId, RecipeId};
use std::path::PathBuf;
use std::time::Duration;

fn bad(msg: impl Into<String>) -> AppError {
    AppError::local("bad_request", msg)
}

// ---- domain ↔ DTO ----------------------------------------------------------

/// Render the textual host-pattern form (`DnsHostPattern::parse`'s
/// documented inverse): exact hostnames verbatim, subdomain globs as
/// `*.<suffix>`.
fn pattern_text(p: &DnsHostPattern) -> String {
    match p {
        DnsHostPattern::Exact(h) => h.clone(),
        DnsHostPattern::SubdomainGlob(s) => format!("*.{s}"),
        // #[non_exhaustive]: a future pattern kind renders as a
        // placeholder rather than silently re-encoding wrong.
        _ => "<unknown pattern>".to_string(),
    }
}

/// Pane-local protocol labels (no canonical string set exists for the
/// wire enum; these are display/round-trip labels, not discriminants).
fn protocol_label(p: Protocol) -> Result<&'static str, AppError> {
    match p {
        Protocol::Https => Ok("https"),
        Protocol::Http => Ok("http"),
        Protocol::Ssh => Ok("ssh"),
        Protocol::Tcp => Ok("tcp"),
        // #[non_exhaustive]: refuse loudly rather than drop a protocol
        // from a policy on round-trip.
        _ => Err(bad("recipe declares a protocol this app doesn't know")),
    }
}

fn protocol_from_label(s: &str) -> Result<Protocol, AppError> {
    match s {
        "https" => Ok(Protocol::Https),
        "http" => Ok(Protocol::Http),
        "ssh" => Ok(Protocol::Ssh),
        "tcp" => Ok(Protocol::Tcp),
        other => Err(bad(format!("unknown protocol: {other}"))),
    }
}

fn recipe_view(r: &HarnessRecipe) -> Result<RecipeView, AppError> {
    let destinations = r
        .network_policy
        .allowed_destinations
        .iter()
        .map(|d| {
            Ok(AllowedDestinationView {
                pattern: pattern_text(&d.host_pattern),
                ports: d.ports.iter().map(|p| u32::from(*p)).collect(),
                protocols: d
                    .protocols
                    .iter()
                    .map(|p| protocol_label(*p).map(str::to_string))
                    .collect::<Result<_, _>>()?,
                // future/0158: carried through so a save keeps it.
                allow_private_addresses: d.allow_private_addresses.then_some(true),
            })
        })
        .collect::<Result<Vec<_>, AppError>>()?;
    Ok(RecipeView {
        id: r.id.0.to_string(),
        content_hash: proxenos_recipes::content_hash(r)
            .map_err(|e| AppError::local("io", format!("hash recipe: {e}")))?,
        name: r.name.clone(),
        recipe_version: r.recipe_version.clone(),
        setup_command: r.setup_command.clone(),
        entrypoint: r.entrypoint.clone(),
        kind_requested: match r.kind_requested {
            SandboxKindRequest::Wasm => "wasm".to_string(),
            // byzantion/8.3: the seeded defaults request the VM floor —
            // label it.
            SandboxKindRequest::NativeVm => "native_vm".to_string(),
            // #[non_exhaustive]: a future kind renders as a placeholder
            // rather than silently mislabeling a tier (the pattern_text
            // precedent). The register direction rejects it.
            _ => "<unknown kind>".to_string(),
        },
        limits: RecipeLimitsView {
            memory_bytes: r.limits.memory_bytes,
            cpu_millicores: r.limits.cpu_millicores,
            pids_max: r.limits.pids_max,
            wall_time_ms: r.limits.wall_time.as_millis() as u64,
        },
        mount_spec: r
            .mount_spec
            .iter()
            .map(|m| RecipeMountView {
                role: mount_role_str(m.role).to_string(),
                guest_path: m.guest_path.display().to_string(),
                read_write: m.read_write,
            })
            .collect(),
        allowed_destinations: destinations,
        allow_http: r.network_policy.allow_http,
        bandwidth_cap_bps: r.network_policy.bandwidth_cap_bps,
        agent_brokering: r.agent_brokering,
        agent_forward_target: r.agent_forward_target.clone(),
        agent_approval: r.agent_approval.as_str().to_owned(),
        agent_instructions: r
            .agent_instructions
            .as_ref()
            .map(|n| AgentInstructionsView {
                command: n.command.clone(),
                text: n.text.clone(),
                off: n.off,
            }),
        credential_handles: r
            .credential_handles
            .iter()
            .map(|c| CredentialHandleRefView {
                credential_id: c.credential_id.0.to_string(),
                operation: operation_str(&c.operation),
                env_name: c.env_name.clone(),
            })
            .collect(),
        endpoint_config: EndpointConfigView {
            base_url: r.endpoint_config.base_url.clone(),
            api_flavor: api_flavor_str(r.endpoint_config.api_flavor).to_string(),
            model_override: r.endpoint_config.model_override.clone(),
        },
        lifetime: lifetime_str(r.lifetime).to_string(),
        extra_env: r
            .extra_env
            .iter()
            .map(|e| EnvVarView {
                name: e.name.clone(),
                value: e.value.clone(),
            })
            .collect(),
        enabled: r.enabled,
        // The picker's reading (the stored rows with allow_http off), plus
        // what only `http` rows add under the stored allow_http.
        egress_presence: {
            let picker = NetworkPolicy {
                allow_http: false,
                ..r.network_policy.clone()
            };
            presence_views(
                &counts_of(Some(&picker)),
                Some(&picker),
                Some(&r.network_policy),
            )
        },
    })
}

/// One allow-list row DTO → a validated domain destination.
fn destination_from_view(d: &AllowedDestinationView) -> Result<AllowedDestination, AppError> {
    let pattern = DnsHostPattern::parse(&d.pattern)
        .map_err(|e| bad(format!("destination {:?}: {e}", d.pattern)))?;
    let ports = d
        .ports
        .iter()
        .map(|p| u16::try_from(*p).map_err(|_| bad(format!("port {p} out of range"))))
        .collect::<Result<Vec<_>, _>>()?;
    let protocols = d
        .protocols
        .iter()
        .map(|s| protocol_from_label(s))
        .collect::<Result<Vec<_>, _>>()?;
    AllowedDestination::new(pattern, ports, protocols)
        .map(|dest| dest.with_private_addresses(d.allow_private_addresses.unwrap_or(false)))
        .map_err(|e| bad(format!("destination {:?}: {e}", d.pattern)))
}

/// DTO → validated domain recipe. Every error here happens BEFORE any
/// daemon mutation (the save flow's pre-flight).
fn view_to_recipe(v: &RecipeView) -> Result<HarnessRecipe, AppError> {
    let id = if v.id.is_empty() {
        RecipeId(uuid::Uuid::nil())
    } else {
        RecipeId(
            v.id.parse()
                .map_err(|_| bad(format!("malformed recipe id: {}", v.id)))?,
        )
    };
    let destinations = v
        .allowed_destinations
        .iter()
        .map(destination_from_view)
        .collect::<Result<Vec<_>, AppError>>()?;
    let network_policy = NetworkPolicy::new(destinations, v.allow_http, false, v.bandwidth_cap_bps)
        .map_err(|e| bad(format!("network policy: {e}")))?;
    let recipe = HarnessRecipe {
        id,
        name: v.name.clone(),
        recipe_version: v.recipe_version.clone(),
        setup_command: v.setup_command.clone(),
        entrypoint: v.entrypoint.clone(),
        kind_requested: match v.kind_requested.as_str() {
            "wasm" => SandboxKindRequest::Wasm,
            // byzantion/8.3: the separate-kernel floor.
            "native_vm" => SandboxKindRequest::NativeVm,
            other => return Err(bad(format!("unknown sandbox kind: {other}"))),
        },
        limits: ResourceLimits {
            memory_bytes: v.limits.memory_bytes,
            cpu_millicores: v.limits.cpu_millicores,
            pids_max: v.limits.pids_max,
            wall_time: Duration::from_millis(v.limits.wall_time_ms),
            wasm_fuel: None,
            wasm_epoch_deadline_ms: None,
        },
        mount_spec: v
            .mount_spec
            .iter()
            .map(|m| {
                Ok(RecipeMount {
                    role: mount_role_from_str(&m.role)
                        .map_err(|e| bad(format!("mount role: {e}")))?,
                    guest_path: PathBuf::from(&m.guest_path),
                    read_write: m.read_write,
                })
            })
            .collect::<Result<Vec<_>, AppError>>()?,
        network_policy,
        agent_brokering: v.agent_brokering,
        // An emptied editor box is "this seat's own agent" — `None`, not
        // `Some("")`, which the domain would refuse as a malformed device
        // id. The pane clears the field itself, but the view is a public
        // DTO: any caller of the invoke command can send the empty form, so
        // the rule belongs at this boundary too. It is the proto codec's own
        // empty-is-absent rule, applied one layer up.
        agent_forward_target: v
            .agent_forward_target
            .as_deref()
            .map(str::trim)
            .filter(|target| !target.is_empty())
            .map(str::to_owned),
        // gortyn/phase-6: carried, never edited here — an unknown rung is a
        // malformed DTO, refused before any daemon mutation.
        agent_approval: AgentApproval::from_str_exact(&v.agent_approval)
            .ok_or_else(|| bad(format!("unknown agent approval rung: {}", v.agent_approval)))?,
        agent_instructions: v.agent_instructions.as_ref().map(|n| AgentInstructions {
            command: n.command.clone(),
            text: n.text.clone(),
            off: n.off,
        }),
        credential_handles: v
            .credential_handles
            .iter()
            .map(|c| {
                Ok(proxenos_recipes::types::CredentialHandleRef {
                    credential_id: CredentialId(c.credential_id.parse().map_err(|_| {
                        bad(format!("malformed credential id: {}", c.credential_id))
                    })?),
                    operation: operation_from_str(&c.operation)
                        .ok_or_else(|| bad(format!("unknown operation: {}", c.operation)))?,
                    env_name: c.env_name.clone(),
                })
            })
            .collect::<Result<Vec<_>, AppError>>()?,
        endpoint_config: EndpointConfig {
            base_url: v.endpoint_config.base_url.clone(),
            api_flavor: api_flavor_from_str(&v.endpoint_config.api_flavor)
                .map_err(|e| bad(format!("api flavor: {e}")))?,
            model_override: v.endpoint_config.model_override.clone(),
        },
        lifetime: lifetime_from_str(&v.lifetime).map_err(|e| bad(format!("lifetime: {e}")))?,
        extra_env: v
            .extra_env
            .iter()
            .map(|e| RecipeEnvEntry {
                name: e.name.clone(),
                value: e.value.clone(),
            })
            .collect(),
        enabled: v.enabled,
    };
    recipe
        .validate()
        .map_err(|e| bad(format!("invalid recipe: {e}")))?;
    Ok(recipe)
}

// ---- wire helpers -----------------------------------------------------------

async fn register_on(
    session: &mut crate::daemon::DaemonSession,
    cap: &str,
    recipe: &HarnessRecipe,
) -> Result<String, AppError> {
    let resp = session
        .round_trip(proto::client_frame::Body::RegisterRecipe(
            proto::RegisterRecipeRequest {
                capability_id: cap.to_string(),
                recipe: Some(recipe_to_proto(recipe)),
            },
        ))
        .await?;
    let proto::server_frame::Body::RegisterRecipe(r) = resp else {
        return Err(AppError::local(
            "io",
            "unexpected response to RegisterRecipe",
        ));
    };
    Ok(r.recipe_id)
}

async fn remove_on(
    session: &mut crate::daemon::DaemonSession,
    cap: &str,
    recipe_id: &str,
) -> Result<(), AppError> {
    let resp = session
        .round_trip(proto::client_frame::Body::RemoveRecipe(
            proto::RemoveRecipeRequest {
                capability_id: cap.to_string(),
                recipe_id: recipe_id.to_string(),
            },
        ))
        .await?;
    let proto::server_frame::Body::RemoveRecipe(_) = resp else {
        return Err(AppError::local("io", "unexpected response to RemoveRecipe"));
    };
    Ok(())
}

async fn get_on(
    session: &mut crate::daemon::DaemonSession,
    cap: &str,
    recipe_id: &str,
) -> Result<HarnessRecipe, AppError> {
    let resp = session
        .round_trip(proto::client_frame::Body::GetRecipe(
            proto::GetRecipeRequest {
                capability_id: cap.to_string(),
                recipe_id: recipe_id.to_string(),
            },
        ))
        .await?;
    let proto::server_frame::Body::GetRecipe(r) = resp else {
        return Err(AppError::local("io", "unexpected response to GetRecipe"));
    };
    let p = r
        .recipe
        .ok_or_else(|| AppError::local("io", "GetRecipe returned no descriptor"))?;
    proto_to_recipe(p).map_err(|e| AppError::local("io", format!("decode recipe: {e}")))
}

/// Update the recipe `recipe.id` names IN PLACE (tag 104), a
/// compare-and-swap on `expected` — the content hash of the descriptor the
/// caller loaded. Returns the new revision's hash.
async fn update_on(
    session: &mut crate::daemon::DaemonSession,
    cap: &str,
    recipe: &HarnessRecipe,
    expected: &str,
) -> Result<String, AppError> {
    let resp = session
        .round_trip(proto::client_frame::Body::UpdateRecipe(
            proto::UpdateRecipeRequest {
                capability_id: cap.to_string(),
                recipe: Some(recipe_to_proto(recipe)),
                expected_content_hash: expected.to_string(),
            },
        ))
        .await?;
    let proto::server_frame::Body::UpdateRecipe(r) = resp else {
        return Err(AppError::local("io", "unexpected response to UpdateRecipe"));
    };
    Ok(r.recipe_content_hash)
}

// ---- commands ---------------------------------------------------------------

fn recipe_list_view(r: proto::ListRecipesResponse) -> Result<RecipeListView, AppError> {
    let recipes = r
        .recipes
        .into_iter()
        .map(|p| {
            let domain = proto_to_recipe(p)
                .map_err(|e| AppError::local("io", format!("decode recipe: {e}")))?;
            recipe_view(&domain)
        })
        .collect::<Result<_, _>>()?;
    Ok(RecipeListView {
        recipes,
        agent_instructions_defaults: r.agent_instructions_defaults.map(|d| {
            AgentInstructionsDefaultsView {
                text: d.text,
                presets: d
                    .presets
                    .into_iter()
                    .map(|p| AgentInstructionsPresetView {
                        agent: p.agent,
                        command: p.command,
                    })
                    .collect(),
            }
        }),
    })
}

/// Every recipe, disabled included (the operator axis stays visible), and what
/// the daemon ships for the agent instructions.
#[tauri::command]
pub async fn recipes_list(
    state: tauri::State<'_, DaemonState>,
) -> Result<RecipeListView, AppError> {
    let mut slot = state.lock().await;
    let session = slot
        .as_mut()
        .ok_or_else(|| AppError::local("disconnected", "not connected to a daemon"))?;
    let cap = session.session_cap("recipe_manage").await?;
    let resp = session
        .round_trip(proto::client_frame::Body::ListRecipes(
            proto::ListRecipesRequest {
                capability_id: cap,
                include_disabled: true,
            },
        ))
        .await?;
    let proto::server_frame::Body::ListRecipes(r) = resp else {
        return Err(AppError::local("io", "unexpected response to ListRecipes"));
    };
    recipe_list_view(r)
}

// ---- the write guard (PRD ux.md 0142 option C, ruled 2026-10-13) ----------

/// Why the app refuses to write a recipe descriptor. A mismatch in EITHER
/// direction silently drops fields (prost drops unknown fields, so the app
/// cannot even detect them), and nothing on the wire versions the
/// descriptor, so exact equality is the only citeable rule.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum WriteRefusal {
    /// The daemon reported no version (`None`, or the proto3 empty string).
    Unknown,
    DaemonOlder,
    AppOlder,
    /// Different strings that do not order (a pre-release, a foreign build).
    Unordered,
}

/// `major.minor.patch` with no suffix, else `None` (unordered).
fn plain_version(v: &str) -> Option<(u64, u64, u64)> {
    let mut parts = v.split('.');
    let mut next = || parts.next()?.parse::<u64>().ok();
    let triple = (next()?, next()?, next()?);
    parts.next().is_none().then_some(triple)
}

/// Exact-version equality. `daemon` is `None` when no session reported one.
pub(crate) fn write_guard(app: &str, daemon: Option<&str>) -> Result<(), WriteRefusal> {
    let daemon = daemon.map(str::trim).filter(|d| !d.is_empty());
    let Some(daemon) = daemon else {
        return Err(WriteRefusal::Unknown);
    };
    if daemon == app {
        return Ok(());
    }
    match (plain_version(app), plain_version(daemon)) {
        (Some(a), Some(d)) if d < a => Err(WriteRefusal::DaemonOlder),
        (Some(a), Some(d)) if a < d => Err(WriteRefusal::AppOlder),
        _ => Err(WriteRefusal::Unordered),
    }
}

/// The plain line the editor shows beside both versions.
fn refusal_line(r: WriteRefusal) -> &'static str {
    match r {
        WriteRefusal::Unknown => {
            "Connect to a daemon reporting the same version before changing recipes."
        }
        WriteRefusal::DaemonOlder => "Update the daemon to match this app.",
        WriteRefusal::AppOlder => "Update the app to match this daemon.",
        WriteRefusal::Unordered => "Install a matching app and daemon bundle.",
    }
}

/// The line a write refused for a changed connection shows: the editor's
/// snapshot belongs to another session, and an equal version on the new one
/// does not bless it.
const STALE_SESSION_LINE: &str = "Connection changed. Reload this recipe before saving.";

/// The pre-mutation check both write doors run under the SAME session lock as
/// their writes: the caller's snapshot session, then the version pair.
fn guard_write(
    session: &crate::daemon::DaemonSession,
    app_version: &str,
    expected_session: &str,
) -> Result<(), AppError> {
    if session.session_id() != expected_session {
        return Err(bad(STALE_SESSION_LINE));
    }
    write_guard(app_version, Some(session.daemon_version())).map_err(|r| {
        let daemon = session.daemon_version();
        let daemon = if daemon.trim().is_empty() {
            "unknown"
        } else {
            daemon
        };
        bad(format!(
            "App {app_version} · daemon {daemon}. {}",
            refusal_line(r)
        ))
    })
}

/// Create or update on a guarded session (see [`recipe_save`]).
async fn save_on(
    session: &mut crate::daemon::DaemonSession,
    app_version: &str,
    expected_session: &str,
    recipe: &RecipeView,
) -> Result<String, AppError> {
    let domain = view_to_recipe(recipe)?;
    if !recipe.id.is_empty() && recipe.content_hash.is_empty() {
        return Err(bad(
            "this recipe was not loaded from the daemon; reload the list and edit it again",
        ));
    }
    guard_write(session, app_version, expected_session)?;
    let cap = session.session_cap("recipe_manage").await?;
    if recipe.id.is_empty() {
        register_on(session, &cap, &domain).await
    } else {
        update_on(session, &cap, &domain, &recipe.content_hash).await?;
        Ok(recipe.id.clone())
    }
}

/// The kill-switch toggle on a guarded session (see [`recipe_set_enabled`]):
/// an in-place update of the WHOLE descriptor as stored now, so it is a
/// descriptor write too, a compare-and-swap on the revision it just read.
async fn set_enabled_on(
    session: &mut crate::daemon::DaemonSession,
    app_version: &str,
    expected_session: &str,
    recipe_id: &str,
    enabled: bool,
) -> Result<(), AppError> {
    guard_write(session, app_version, expected_session)?;
    let cap = session.session_cap("recipe_manage").await?;
    let mut domain = get_on(session, &cap, recipe_id).await?;
    if domain.enabled == enabled {
        return Ok(());
    }
    let loaded = proxenos_recipes::content_hash(&domain)
        .map_err(|e| AppError::local("io", format!("hash recipe: {e}")))?;
    domain.enabled = enabled;
    update_on(session, &cap, &domain, &loaded).await.map(drop)
}

/// Whether a descriptor write would be allowed now on `session_id` — the
/// editor's version line. Both doors re-check; this only informs.
#[tauri::command]
pub async fn recipe_write_check(
    state: tauri::State<'_, DaemonState>,
    session_id: String,
) -> Result<RecipeWriteCheck, AppError> {
    let app_version = crate::settings::app_version();
    let slot = state.lock().await;
    let session = slot
        .as_ref()
        .ok_or_else(|| AppError::local("disconnected", "not connected to a daemon"))?;
    let daemon_version = Some(session.daemon_version().to_string()).filter(|v| !v.is_empty());
    let line = if session.session_id() != session_id {
        Some(STALE_SESSION_LINE.to_string())
    } else {
        write_guard(&app_version, daemon_version.as_deref())
            .err()
            .map(|r| refusal_line(r).to_string())
    };
    Ok(RecipeWriteCheck {
        app_version,
        daemon_version,
        allowed: line.is_none(),
        line,
    })
}

/// Create (`recipe.id` empty) or update in place (non-empty) a recipe;
/// returns its id (an update keeps it). The DTO is validated into a domain
/// value before any mutation, and the write is refused unless `session_id`
/// is still the connected session and the app and daemon versions are
/// equal; an update is refused too when the recipe changed since
/// `recipe.content_hash` was loaded.
#[tauri::command]
pub async fn recipe_save(
    state: tauri::State<'_, DaemonState>,
    recipe: RecipeView,
    session_id: String,
) -> Result<String, AppError> {
    let mut slot = state.lock().await;
    let session = slot
        .as_mut()
        .ok_or_else(|| AppError::local("disconnected", "not connected to a daemon"))?;
    save_on(
        session,
        &crate::settings::app_version(),
        &session_id,
        &recipe,
    )
    .await
}

/// Toggle a recipe's kill-switch in place (its id is kept). Guarded exactly
/// like [`recipe_save`].
#[tauri::command]
pub async fn recipe_set_enabled(
    state: tauri::State<'_, DaemonState>,
    recipe_id: String,
    enabled: bool,
    session_id: String,
) -> Result<(), AppError> {
    let mut slot = state.lock().await;
    let session = slot
        .as_mut()
        .ok_or_else(|| AppError::local("disconnected", "not connected to a daemon"))?;
    set_enabled_on(
        session,
        &crate::settings::app_version(),
        &session_id,
        &recipe_id,
        enabled,
    )
    .await
}

/// Remove a recipe permanently (a removed seed does not come back —
/// seeding is sentinel-gated).
#[tauri::command]
pub async fn recipe_remove(
    state: tauri::State<'_, DaemonState>,
    recipe_id: String,
) -> Result<(), AppError> {
    let mut slot = state.lock().await;
    let session = slot
        .as_mut()
        .ok_or_else(|| AppError::local("disconnected", "not connected to a daemon"))?;
    let cap = session.session_cap("recipe_manage").await?;
    remove_on(session, &cap, &recipe_id).await
}

// ---- the launch plan and the managed harness folder (0141, D6) -----------
//
// release-readiness T13 (`future/0268`, the operator's 2026-10-19 Q2 (b)):
// the app no longer supplies the harness folder. proxd's managed folder,
// `<collection>/<recipe id>/harness`, is the one owner — it creates,
// checks and reserves it — and the app only SHOWS that path, derived by the
// same pure function from the app's own account root.

/// The account root the harness collection hangs from: the OS home on Unix,
/// the OS local app data folder on Windows (never the roaming one).
fn account_root(app: &tauri::AppHandle) -> Option<PathBuf> {
    use tauri::Manager;
    #[cfg(windows)]
    {
        app.path().local_data_dir().ok()
    }
    #[cfg(not(windows))]
    {
        app.path().home_dir().ok()
    }
}

/// The recipe `recipe_id`'s managed harness folder under `root`, by the
/// daemon's own derivation (`proxenos_recipes::harness_folder`); `None` for
/// no root or an id that does not parse. A path only: nothing is read.
fn harness_folder(root: Option<PathBuf>, recipe_id: &str) -> Option<PathBuf> {
    use proxenos_recipes::harness_folder::{collection_dir, payload_path};
    let root = root?;
    let id = RecipeId(recipe_id.parse().ok()?);
    let collection = if cfg!(windows) {
        collection_dir(true, None, Some(&root))
    } else {
        collection_dir(false, Some(&root), None)
    }
    .ok()?;
    Some(payload_path(&collection, &id))
}

/// The declared roles, first mount per role, each with its realization on
/// this host — from `proxenos_recipes::launch_realization`, the ONE
/// definition the kernel's launch also uses (PR #632 F7), so the dialog can
/// never promise a different realization from the one the daemon applies.
/// Decided by the REQUESTED kind and the platform, never a backend name.
fn plan_roles(os: &str, recipe: &RecipeView) -> Vec<LaunchRoleView> {
    let (linux, windows) = (os == "linux", os == "windows");
    // `recipe_view` writes only these strings, plus a placeholder for a kind
    // this build does not know: realized as the shared function does it
    // (binds), and the daemon has the final word.
    let kind = match recipe.kind_requested.as_str() {
        "native_vm" => SandboxKindRequest::NativeVm,
        "wasm" => SandboxKindRequest::Wasm,
        _ => SandboxKindRequest::Unknown(1),
    };
    let mut seen = Vec::new();
    let mut out = Vec::new();
    for m in &recipe.mount_spec {
        if seen.contains(&m.role) {
            continue;
        }
        seen.push(m.role.clone());
        // A role this build cannot name (defensive: unreachable while
        // `recipe_view` writes roles only through the exhaustive
        // `mount_role_str`) is still PLANNED under its raw name (#642 F7),
        // realized like the shared function's catch-all arm ("any role added
        // later" = Workspace) and marked `known: false`: never pickable or
        // app-supplied, so the dialog refuses one that binds and names one
        // that is scratch.
        let parsed = mount_role_from_str(&m.role).ok();
        let known = parsed.is_some();
        let harness = parsed == Some(MountRole::Harness);
        // Asked as if no path were supplied: a role that still binds needs a
        // folder (the operator's, or the app's for the harness); one that
        // does not is guest scratch.
        // The app launches through `recipe_launch`, which mints its own
        // lifecycle, so the writable-binds axis is `true` here as there.
        let realization = launch_realization(
            linux,
            windows,
            kind,
            parsed.unwrap_or(MountRole::Workspace),
            false,
            true,
        );
        let binds = realization == MountRealization::HostBind;
        out.push(LaunchRoleView {
            role: m.role.clone(),
            guest_path: m.guest_path.clone(),
            read_write: m.read_write,
            known,
            pickable: known && !harness,
            required: binds && !harness,
            managed: binds && harness,
            temporary: realization == MountRealization::GuestTmpfs,
            image: realization == MountRealization::GuestImage,
        });
    }
    out
}

/// The recipe's harness folder if it already exists on disk as a real
/// directory, never a link or a file: the remove sheet's "kept" path. A
/// read; creates nothing.
fn kept_home(root: Option<PathBuf>, recipe_id: &str) -> Option<String> {
    let path = harness_folder(root, recipe_id)?;
    std::fs::symlink_metadata(&path)
        .ok()
        .filter(std::fs::Metadata::is_dir)
        .map(|_| path.display().to_string())
}

/// The launch dialog's plan (see [`LaunchPlanView`]). A read: it creates
/// nothing.
#[tauri::command]
pub async fn recipe_launch_plan(
    app: tauri::AppHandle,
    state: tauri::State<'_, DaemonState>,
    recipe_id: String,
) -> Result<LaunchPlanView, AppError> {
    let recipe = {
        let mut slot = state.lock().await;
        let session = slot
            .as_mut()
            .ok_or_else(|| AppError::local("disconnected", "not connected to a daemon"))?;
        let cap = session.session_cap("recipe_manage").await?;
        recipe_view(&get_on(session, &cap, &recipe_id).await?)?
    };
    let roles = plan_roles(std::env::consts::OS, &recipe);
    let harness_home = roles
        .iter()
        .any(|r| r.managed)
        .then(|| harness_folder(account_root(&app), &recipe.id))
        .flatten()
        .map(|h| h.display().to_string());
    // A remembered folder that is gone is reported, never launched into.
    // Keyed by the recipe id (release-readiness T13): it survives a rename.
    let remembered = match crate::prefs::dir_of(&app).map(|d| crate::prefs::load(&d)) {
        Ok(crate::prefs::Loaded::Ok(p)) => p.workspaces.get(&recipe.id).cloned(),
        _ => None,
    };
    let kept_home = kept_home(account_root(&app), &recipe.id);
    let remembered = remembered.map(Remembered::judge);
    Ok(LaunchPlanView {
        roles,
        harness_home,
        kept_home,
        remembered_missing: matches!(remembered, Some(Remembered::Missing)),
        remembered_link: matches!(remembered, Some(Remembered::Link)),
        remembered_workspace: match remembered {
            Some(Remembered::Folder(path)) => Some(path),
            _ => None,
        },
    })
}

/// What a remembered workspace path is today.
#[derive(Debug, PartialEq)]
enum Remembered {
    /// A folder that proxd may share, by the path as remembered.
    Folder(String),
    /// Gone, or no folder any more.
    Missing,
    /// A link, or a path through one: proxd refuses it, and the target is not
    /// offered, since something else may have made the link.
    Link,
}

impl Remembered {
    fn judge(path: String) -> Self {
        // `is_dir` follows links, so the path itself is judged first, by proxd's
        // own rule. A path that cannot be looked at is proxd's to refuse.
        let as_given = std::path::Path::new(&path);
        match proxenos_ipc::resolve_shared_path(as_given) {
            Err(proxenos_ipc::SharedPathError::Link { .. }) => Self::Link,
            _ if as_given.is_dir() => Self::Folder(path),
            _ => Self::Missing,
        }
    }
}

/// Submit an async recipe launch (tag 92) and watch it; returns the
/// job id. Completion arrives as a `job-changed` event whose result
/// carries the provisioned sandbox id.
///
/// `mounts` carries the operator's picks (the workspace). The harness folder
/// is never sent: where the harness role binds, proxd supplies its managed
/// folder (release-readiness T13, Q2 (b)), creating, checking and reserving
/// it; a frontend-supplied harness path is refused here.
#[tauri::command]
pub async fn recipe_launch_submit(
    app: tauri::AppHandle,
    state: tauri::State<'_, DaemonState>,
    recipe_id: String,
    mounts: Vec<LaunchMountArg>,
) -> Result<String, AppError> {
    if mounts.iter().any(|m| m.role == "harness") {
        return Err(bad(
            "proxd supplies the harness folder itself; launch from the CLI to name another one",
        ));
    }
    let wire_mounts = mounts
        .iter()
        .map(|m| {
            let role = mount_role_from_str(&m.role)
                .map_err(|e| bad(format!("mount role {:?}: {e}", m.role)))?;
            Ok(proto::RecipeLaunchMount {
                role: mount_role_to_proto(role) as i32,
                host_path: m.host_path.clone(),
            })
        })
        .collect::<Result<Vec<_>, AppError>>()?;
    let mut slot = state.lock().await;
    let session = slot
        .as_mut()
        .ok_or_else(|| AppError::local("disconnected", "not connected to a daemon"))?;
    let capability_id = session.session_cap("recipe_manage").await?;
    let resp = session
        .round_trip(proto::client_frame::Body::SubmitLaunchRecipe(
            proto::SubmitLaunchRecipeRequest {
                request: Some(proto::LaunchRecipeRequest {
                    capability_id,
                    recipe_id,
                    mounts: wire_mounts,
                }),
            },
        ))
        .await?;
    let proto::server_frame::Body::SubmitLaunchRecipe(r) = resp else {
        return Err(AppError::local(
            "io",
            "unexpected response to SubmitLaunchRecipe",
        ));
    };
    drop(slot);
    crate::jobs::spawn_watch(app, r.job_id.clone());
    Ok(r.job_id)
}

/// The app host's OS (`std::env::consts::OS`: `"linux"` / `"macos"` /
/// `"windows"`). The launch plan reads the shared `launch_realization`
/// (`proxenos-recipes/src/launch.rs`), which takes the platform as an
/// argument, and the memory dialog names the host. The app is a UDS-only
/// local client: its own OS is the daemon's.
#[tauri::command]
pub fn host_os() -> &'static str {
    std::env::consts::OS
}

/// The recipe editor's CPU choices, in millicores (see [`cpu_ladder`]),
/// bounded by the app host's CPU count. As with [`host_os`], the app's
/// host is the daemon's. The list is a convenience, not a guard: no
/// daemon path validates `cpu_millicores` against the host, and the
/// pane still shows a stored value that is off this list.
#[tauri::command]
pub fn recipe_cpu_ladder() -> Vec<u32> {
    cpu_ladder(std::thread::available_parallelism().ok())
}

/// The ladder's top when the host's CPU count cannot be read: the old
/// fixed list's top, so an unreadable count never shortens the list.
const FALLBACK_CPU_CORES: usize = 16;

/// One core, then every even core count up to `host_cpus` (operator
/// ruling, 2026-10-01). 1 stays for tiny sandboxes; odd counts above 1
/// are left out to keep the list short, so an odd host stops one below
/// its own count.
fn cpu_ladder(host_cpus: Option<std::num::NonZeroUsize>) -> Vec<u32> {
    let top = host_cpus.map_or(FALLBACK_CPU_CORES, std::num::NonZeroUsize::get);
    std::iter::once(1)
        .chain((2..=top).step_by(2))
        .map_while(|cores| u32::try_from(cores).ok()?.checked_mul(1000))
        .collect()
}

/// The recipe editor's memory choices, in bytes (see [`memory_ladder`]),
/// bounded by the app host's memory, less [`memory_reserve`], where the app
/// can read it. Like the CPU list, it is a convenience, not a guard, and the
/// pane still shows a stored value that is off it.
#[tauri::command]
pub fn recipe_memory_ladder() -> Vec<u64> {
    memory_ladder(host_memory_bytes())
}

/// The host's memory for the ladder's bound. macOS reuses the Pools pane's
/// `sysctl hw.memsize` read; elsewhere this tries `/proc/meminfo`, so Linux
/// gets its `MemTotal` and a host without the file gets `None`. Kept out of
/// `pools::host_memory_total` on purpose: that feeds the Pools memory
/// view's "reserved" segment (host total minus a backend's ceiling), which
/// assumes unified memory and would misread a Linux GPU backend's VRAM
/// ceiling. `cfg!`, not `#[cfg]`, so every platform compiles both arms.
fn host_memory_bytes() -> Option<u64> {
    if cfg!(target_os = "macos") {
        crate::pools::host_memory_total()
    } else {
        std::fs::read_to_string("/proc/meminfo")
            .ok()
            .as_deref()
            .and_then(meminfo_total_bytes)
    }
}

/// `MemTotal` from `/proc/meminfo` text, in bytes (the kernel's `kB` is
/// KiB).
fn meminfo_total_bytes(meminfo: &str) -> Option<u64> {
    meminfo
        .lines()
        .find_map(|line| line.strip_prefix("MemTotal:"))?
        .split_whitespace()
        .next()?
        .parse::<u64>()
        .ok()?
        .checked_mul(1024)
}

const GIB: u64 = 1 << 30;

/// The ladder's top when the host's memory cannot be read: the old fixed
/// list's top, so an unknown host never shortens the list. No reserve is
/// taken from it, since there is no host total to take one from.
const FALLBACK_MEMORY_BYTES: u64 = 64 * GIB;

/// The memory the list leaves for the host itself (operator ruling,
/// 2026-10-01): 4 GiB on hosts up to 32 GiB, 8 GiB up to 64 GiB, and
/// 12 GiB above that.
///
/// The reserve is counted ONCE against the host, not per sandbox. On this
/// 128 GiB Mac the budget is 116 GiB, so two 48 GB sandboxes fit (96 ≤ 116)
/// and three do not. The editor can only bound ONE sandbox's size, so it
/// offers sizes up to host − reserve. Summing the running sandboxes against
/// that budget is the daemon's job, and no daemon path does it yet
/// (`docs/future/0177`).
fn memory_reserve(host_bytes: u64) -> u64 {
    if host_bytes <= 32 * GIB {
        4 * GIB
    } else if host_bytes <= 64 * GIB {
        8 * GIB
    } else {
        12 * GIB
    }
}

/// 1 GB, then each power of two, followed from 8 GB up by its 1.5× step:
/// 1, 2, 4, 8, 12, 16, 24, 32, 48, 64, 96, 128, … GB (operator ruling,
/// 2026-10-01: multiples of 12 GB are likelier picks than odd core
/// counts). Every entry after 1 GB is at most `host_bytes` less
/// [`memory_reserve`]: 96 on a 128 GiB host, 48 on 64, 24 on 32, 12 on 16.
/// A budget that falls between steps is not itself added: Linux's
/// `MemTotal` is never round, so it would read as, say, "54.7 GB". 1 GB is
/// always offered, so the list is never empty.
fn memory_ladder(host_bytes: Option<u64>) -> Vec<u64> {
    let top = host_bytes.map_or(FALLBACK_MEMORY_BYTES, |host| {
        host.saturating_sub(memory_reserve(host))
    });
    // 2 GiB up to 2^62 bytes, the last power of two whose 1.5× step fits a u64.
    let steps = (1..=32)
        .map(|k| GIB << k)
        .flat_map(|p| std::iter::once(p).chain((p >= 8 * GIB).then_some(p + p / 2)));
    std::iter::once(GIB)
        .chain(steps.take_while(|&bytes| bytes <= top))
        .collect()
}

/// The launch dialog's pre-launch memory check (operator ruling,
/// 2026-10-01), standing in until the daemon admits launches against the
/// host itself (`docs/future/0177`). `None` means launch: the recipe fits,
/// or the host's memory cannot be read. See [`memory_budget_check`].
///
/// "Running" is this user's live sandboxes from [`sandboxes_list`]. That
/// read is owner-scoped daemon-side, so another user's sandboxes on a
/// multi-seat host are not counted. Neither is a launch still in flight,
/// whose row the daemon has not written yet. Only the app's launches are
/// checked; the CLI and strategos never ask.
#[tauri::command]
pub async fn recipe_launch_memory_check(
    state: tauri::State<'_, DaemonState>,
    memory_bytes: u64,
) -> Result<Option<MemoryOvercommit>, AppError> {
    let sandboxes = sandboxes_list(state, false).await?;
    Ok(memory_budget_check(
        host_memory_bytes(),
        &sandboxes,
        memory_bytes,
    ))
}

/// Would `new_bytes` on top of the live sandboxes' caps go over the
/// host's budget, its memory less [`memory_reserve`]? The reserve is
/// counted ONCE against the host, never per sandbox. The budget is
/// inclusive: a total exactly at it fits, the same as the editor's list
/// (which offers a step equal to the budget). A terminated sandbox holds
/// no memory, so only rows with no `terminated_at` count. An unknown host
/// total skips the check: no guess.
fn memory_budget_check(
    host_bytes: Option<u64>,
    sandboxes: &[SandboxView],
    new_bytes: u64,
) -> Option<MemoryOvercommit> {
    let host_bytes = host_bytes?;
    let reserve_bytes = memory_reserve(host_bytes);
    let budget_bytes = host_bytes.saturating_sub(reserve_bytes);
    let running: Vec<u64> = sandboxes
        .iter()
        .filter(|s| s.terminated_at.is_none())
        .map(|s| s.memory_bytes)
        .collect();
    let running_bytes = running.iter().fold(0u64, |sum, &b| sum.saturating_add(b));
    let total_bytes = running_bytes.saturating_add(new_bytes);
    (total_bytes > budget_bytes).then(|| MemoryOvercommit {
        host_bytes,
        reserve_bytes,
        budget_bytes,
        running_bytes,
        running_count: u32::try_from(running.len()).unwrap_or(u32::MAX),
        new_bytes,
        total_bytes,
    })
}

/// The calling user's sandboxes (owner-scoped server-side; no
/// capability — the `get`/`list` rule).
#[tauri::command]
pub async fn sandboxes_list(
    state: tauri::State<'_, DaemonState>,
    include_terminated: bool,
) -> Result<Vec<SandboxView>, AppError> {
    let mut slot = state.lock().await;
    let session = slot
        .as_mut()
        .ok_or_else(|| AppError::local("disconnected", "not connected to a daemon"))?;
    let resp = session
        .round_trip(proto::client_frame::Body::SandboxList(
            proto::SandboxListRequest { include_terminated },
        ))
        .await?;
    let proto::server_frame::Body::SandboxList(r) = resp else {
        return Err(AppError::local("io", "unexpected response to SandboxList"));
    };
    let opt = |s: &str| (!s.is_empty()).then(|| s.to_string());
    Ok(r.sandboxes
        .iter()
        .map(|s| SandboxView {
            id: s.id.clone(),
            kind: s.kind.clone(),
            name: s.name.clone(),
            owning_task: opt(&s.owning_task),
            created_at: s.created_at.clone(),
            terminated_at: opt(&s.terminated_at),
            termination_reason: opt(&s.termination_reason),
            memory_bytes: s.memory_bytes,
            cpu_millicores: s.cpu_millicores,
        })
        .collect())
}

/// Destroy a sandbox (graceful, then SIGKILL after grace / VM stop).
#[tauri::command]
pub async fn sandbox_destroy(
    state: tauri::State<'_, DaemonState>,
    sandbox_id: String,
    reason: String,
) -> Result<(), AppError> {
    let mut slot = state.lock().await;
    let session = slot
        .as_mut()
        .ok_or_else(|| AppError::local("disconnected", "not connected to a daemon"))?;
    let cap = session.session_cap("sandbox_lifecycle").await?;
    let resp = session
        .round_trip(proto::client_frame::Body::SandboxDestroy(
            proto::SandboxDestroyRequest {
                sandbox_id,
                reason,
                lifecycle_capability_id: cap,
            },
        ))
        .await?;
    let proto::server_frame::Body::SandboxDestroy(_) = resp else {
        return Err(AppError::local(
            "io",
            "unexpected response to SandboxDestroy",
        ));
    };
    Ok(())
}

/// `None` for an entry whose payload does not decode.
fn launch_event(e: &proto::AuditEntry) -> Option<RecipeLaunchEvent> {
    let p = audit_proto::RecipeLaunchedPayload::decode(e.payload.as_slice()).ok()?;
    Some(RecipeLaunchEvent {
        sequence: e.sequence,
        timestamp: e.timestamp.clone(),
        recipe_id: p.recipe_id,
        recipe_name: p.name,
        sandbox_id: p.sandbox_id,
        agent_instructions_result: (!p.agent_instructions_result.is_empty())
            .then_some(p.agent_instructions_result),
        agent_instructions_exit_code: p.agent_instructions_exit_code,
    })
}

/// The full `recipe.launched` stream, sequence-ascending — the
/// sandbox→recipe correlation (the payload links recipe id → name →
/// sandbox id; only fully-provisioned launches emit it).
#[tauri::command]
pub async fn recipe_launches_recent(
    state: tauri::State<'_, DaemonState>,
) -> Result<Vec<RecipeLaunchEvent>, AppError> {
    let mut slot = state.lock().await;
    let session = slot
        .as_mut()
        .ok_or_else(|| AppError::local("disconnected", "not connected to a daemon"))?;
    let entries = query_all_of_kind(session, "recipe.launched").await?;
    Ok(entries.iter().filter_map(launch_event).collect())
}

// ---- egress groups (release-readiness F3) ----------------------------------
//
// The editor's group picker. Groups are vocabulary: these commands read a
// draft allow-list in group terms and return an edited copy of it; the saved
// recipe still holds plain destinations, through the same validated save.

fn group_from_id(id: &str) -> Result<EgressGroup, AppError> {
    EgressGroup::ALL
        .into_iter()
        .find(|g| g.as_str() == id)
        .ok_or_else(|| bad(format!("unknown egress group: {id}")))
}

/// The rows of a draft allow-list that parse, as a policy under `allow_http`
/// — `None` when none do. Rows still being typed are skipped, never an
/// error: the picker reads the draft on every edit.
fn draft_policy(
    destinations: &[AllowedDestinationView],
    allow_http: bool,
) -> Option<NetworkPolicy> {
    let parsed: Vec<_> = destinations
        .iter()
        .filter_map(|d| destination_from_view(d).ok())
        .collect();
    NetworkPolicy::new(parsed, allow_http, false, None).ok()
}

/// The ONE reading every picker count and decision uses: the draft's rows
/// with `allow_http` off. A host only an `http` row reaches is missing, so a
/// group the picker calls full survives `allow_http` being turned off, and a
/// click turns such hosts into HTTPS rows. (Only the post-remove safety check
/// reads the draft's real `allow_http`: it asks what the proxy would still
/// admit.)
fn picker_policy(destinations: &[AllowedDestinationView]) -> Option<NetworkPolicy> {
    draft_policy(destinations, false)
}

/// Whether the egress proxy would let `host`:443 through `policy`, under any
/// declared protocol — it enforces host and port, never the protocol inside
/// the tunnel (ADR 0037).
fn reaches_443(policy: &NetworkPolicy, host: &str) -> bool {
    policy.admitting_protocol(host, 443).is_some()
}

/// Per-group counts under `policy` (all zero without one).
fn counts_of(policy: Option<&NetworkPolicy>) -> Vec<GroupPresence> {
    match policy {
        Some(p) => group_presence(p),
        None => EgressGroup::ALL
            .into_iter()
            .map(|group| GroupPresence {
                group,
                included: 0,
                total: group.hosts().len(),
            })
            .collect(),
    }
}

/// A group is full when its own hosts and those of every group it requires
/// are all counted — a group whose own hosts are all there but whose
/// requirement is missing is not, so a click adds the requirement.
fn is_full(counts: &[GroupPresence], group: EgressGroup) -> bool {
    group
        .with_requirements()
        .into_iter()
        .all(|g| counts.iter().any(|p| p.group == g && p.included == p.total))
}

/// The counts as the pane's DTO. `real` is the draft under its real
/// `allow_http`: a host it admits that the picker's reading does not is one
/// only an `http` row reaches, shown as `http_only`.
fn presence_views(
    counts: &[GroupPresence],
    picker: Option<&NetworkPolicy>,
    real: Option<&NetworkPolicy>,
) -> Vec<EgressGroupPresenceView> {
    counts
        .iter()
        .map(|p| {
            let http_only = p
                .group
                .hosts()
                .iter()
                .filter(|h| {
                    real.is_some_and(|r| reaches_443(r, h))
                        && !picker.is_some_and(|q| reaches_443(q, h))
                })
                .count();
            EgressGroupPresenceView {
                id: p.group.as_str().to_string(),
                included: p.included as u32,
                total: p.total as u32,
                full: is_full(counts, p.group),
                http_only: http_only as u32,
                reached: p.included + http_only > 0,
            }
        })
        .collect()
}

/// How much of each group a draft reaches: the picker's reading, plus what
/// only `http` rows add under the draft's real `allow_http`.
fn presence_of(
    destinations: &[AllowedDestinationView],
    allow_http: bool,
) -> Vec<EgressGroupPresenceView> {
    let picker = picker_policy(destinations);
    let real = draft_policy(destinations, allow_http);
    presence_views(&counts_of(picker.as_ref()), picker.as_ref(), real.as_ref())
}

fn https_443_row(host: &str) -> AllowedDestinationView {
    AllowedDestinationView {
        pattern: host.to_string(),
        ports: vec![443],
        protocols: vec!["https".into()],
        allow_private_addresses: None,
    }
}

/// `destinations` with every host `group` brings (its own and its required
/// groups') that `policy` (the picker's reading) does not count appended as
/// an HTTPS:443 row. Existing rows are untouched. Refused while a row that
/// does not parse names a host about to be appended: appending would
/// duplicate it, and the save would refuse the invalid row anyway.
fn with_group_added(
    destinations: &[AllowedDestinationView],
    policy: Option<&NetworkPolicy>,
    group: EgressGroup,
) -> Result<Vec<AllowedDestinationView>, AppError> {
    let missing: Vec<&str> = group
        .with_requirements()
        .into_iter()
        .flat_map(|g| g.hosts().iter().copied())
        .filter(|host| !policy.is_some_and(|p| reaches_443(p, host)))
        .collect();
    for d in destinations {
        // The host as the save would read it (normalized by the one parser),
        // when it is the row's ports or protocols that do not parse.
        if destination_from_view(d).is_err()
            && let Ok(DnsHostPattern::Exact(host)) = DnsHostPattern::parse(d.pattern.trim())
            && missing.contains(&host.as_str())
        {
            return Err(bad(format!(
                "the row for {host} is not valid; fix or remove it before adding {}",
                group.label()
            )));
        }
    }
    let mut out = destinations.to_vec();
    out.extend(missing.into_iter().map(https_443_row));
    Ok(out)
}

/// Whether `dest` is one of the rows a click on a full `group` removes: an
/// exact row for one of its own hosts, plain HTTPS on 443.
fn is_plain_row_of(dest: &AllowedDestination, group: EgressGroup) -> bool {
    let own = matches!(&dest.host_pattern,
        DnsHostPattern::Exact(h) if group.hosts().contains(&h.as_str()));
    let plain_https =
        dest.protocols == [Protocol::Https] && (dest.ports.is_empty() || dest.ports == [443]);
    own && plain_https
}

/// Refused while a group that requires `group`, at any depth (the closure
/// `full` and the add path use), still has a host the proxy admits under the
/// draft's real `allow_http`: its downloads still need the group, whether
/// they ride its own rows, a glob or an `http` row. The refusal names what
/// to edit: a row that is not one of the requirer's own plain rows (a click
/// on the requirer would never remove it), else the requirer and its `n/m`.
fn refuse_while_required(
    destinations: &[AllowedDestinationView],
    allow_http: bool,
    group: EgressGroup,
) -> Result<(), AppError> {
    let Some(real) = draft_policy(destinations, allow_http) else {
        return Ok(());
    };
    for requirer in EgressGroup::ALL
        .into_iter()
        .filter(|g| *g != group && g.with_requirements().contains(&group))
    {
        let reached: Vec<&str> = requirer
            .hosts()
            .iter()
            .copied()
            .filter(|h| reaches_443(&real, h))
            .collect();
        if reached.is_empty() {
            continue;
        }
        let other_row = destinations.iter().find(|d| {
            destination_from_view(d).is_ok_and(|dest| {
                !is_plain_row_of(&dest, requirer)
                    && NetworkPolicy::new(vec![dest], allow_http, false, None)
                        .is_ok_and(|one| reached.iter().any(|h| reaches_443(&one, h)))
            })
        });
        return Err(bad(match other_row {
            Some(row) => format!(
                "{} is required by {}, which is still reached through `{}`; edit that row \
                 first",
                group.label(),
                requirer.label(),
                row.pattern.trim()
            ),
            None => format!(
                "{} is required by {}, which still has {}/{} hosts; remove that group's rows \
                 first",
                group.label(),
                requirer.label(),
                reached.len(),
                requirer.hosts().len()
            ),
        }));
    }
    Ok(())
}

/// `destinations` without the plain HTTPS:443 rows for `group`'s own hosts.
/// Rows with other ports or protocols for the same host stay (an SSH row for
/// `github.com` is not the GitHub group's). Refused while a group that
/// requires this one is still reached ([`refuse_while_required`]), or while
/// another row would still let one of its hosts through the proxy (under the
/// draft's real `allow_http`).
fn with_group_removed(
    destinations: &[AllowedDestinationView],
    allow_http: bool,
    group: EgressGroup,
) -> Result<Vec<AllowedDestinationView>, AppError> {
    refuse_while_required(destinations, allow_http, group)?;
    let out: Vec<_> = destinations
        .iter()
        .filter(|d| {
            // Read the row as the proxy does (parsed, so `PyPI.org.` is
            // `pypi.org`), the same normalization presence counted it under.
            destination_from_view(d).map_or(true, |dest| !is_plain_row_of(&dest, group))
        })
        .cloned()
        .collect();
    // A glob, or a row with other ports or protocols on 443, still lets the
    // group through after its plain rows go: returning that list would show
    // the group removed while the proxy still admits it.
    if let Some(policy) = draft_policy(&out, allow_http)
        && let Some(host) = group.hosts().iter().find(|h| reaches_443(&policy, h))
    {
        return Err(bad(format!(
            "{host} is still allowed by another row below (a `*.` glob, extra ports or \
             protocols); edit those rows to remove {}",
            group.label()
        )));
    }
    Ok(out)
}

/// The egress-group catalog, in display order.
#[tauri::command]
pub fn egress_groups() -> Vec<EgressGroupView> {
    EgressGroup::ALL
        .into_iter()
        .map(|g| EgressGroupView {
            id: g.as_str().to_string(),
            label: g.label().to_string(),
            why: g.why().to_string(),
            hosts: g.hosts().iter().map(|h| h.to_string()).collect(),
            requires: g
                .requires()
                .iter()
                .map(|r| r.as_str().to_string())
                .collect(),
        })
        .collect()
}

/// Per row, the wildcard warning both proxd's startup WARN and the editor
/// show: the row read by the save's own parser, under the draft's real
/// `allow_http`.
fn wildcard_notes_of(
    destinations: &[AllowedDestinationView],
    allow_http: bool,
) -> Vec<Option<String>> {
    destinations
        .iter()
        .map(|d| {
            destination_from_view(d)
                .ok()
                .and_then(|dest| wildcard_note(&dest, allow_http))
                .map(|note| note.text)
        })
        .collect()
}

/// Per row, which catalog groups list its exact host (D6, 0236): the row
/// read by the save's own parser (so the host is normalized exactly as it
/// will be stored), compared with each group's own exact host list. A
/// wildcard row is Outside however much of a group it reaches.
fn row_membership_of(destinations: &[AllowedDestinationView]) -> Vec<RowMembershipView> {
    destinations
        .iter()
        .map(|d| match destination_from_view(d) {
            Err(_) => RowMembershipView::Invalid,
            Ok(dest) => {
                let DnsHostPattern::Exact(host) = &dest.host_pattern else {
                    return RowMembershipView::Outside;
                };
                let groups: Vec<String> = EgressGroup::ALL
                    .into_iter()
                    .filter(|g| g.hosts().iter().any(|h| h == host))
                    .map(|g| g.as_str().to_string())
                    .collect();
                if groups.is_empty() {
                    RowMembershipView::Outside
                } else {
                    RowMembershipView::Member { groups }
                }
            }
        })
        .collect()
}

/// Per row, whether a private-address opt-in can mean anything there (owed
/// t13/27): not on a `.mesh` row, whose name is never resolved. Read from the
/// host alone, so a `.mesh` row whose port is not valid yet reads `false` too;
/// a host still being typed reads `true`.
fn private_opt_in_applies_to(destinations: &[AllowedDestinationView]) -> Vec<bool> {
    destinations
        .iter()
        .map(|d| !DnsHostPattern::parse(&d.pattern).is_ok_and(|host| host.is_mesh()))
        .collect()
}

/// A hand-edited draft's read: how much of each group it reaches, under the
/// picker's reading (see [`picker_policy`]) plus what only `http` rows add
/// under the draft's real `allow_http`, and each row's wildcard warning. The
/// rows come back as sent.
#[tauri::command]
pub fn egress_group_presence(
    destinations: Vec<AllowedDestinationView>,
    allow_http: bool,
) -> EgressGroupToggleView {
    EgressGroupToggleView {
        presence: presence_of(&destinations, allow_http),
        wildcard_notes: wildcard_notes_of(&destinations, allow_http),
        row_membership: row_membership_of(&destinations),
        private_opt_in_applies: private_opt_in_applies_to(&destinations),
        destinations,
    }
}

/// What clicking group `id` does to a draft, decided once, in the core, on
/// one reading of these rows: a group that is not full is synced to full, a
/// full one has its own HTTPS:443 rows removed (or the typed refusal).
/// Returns the new rows and their presence.
fn toggled(
    destinations: &[AllowedDestinationView],
    allow_http: bool,
    id: &str,
) -> Result<EgressGroupToggleView, AppError> {
    let group = group_from_id(id)?;
    let policy = picker_policy(destinations);
    let counts = counts_of(policy.as_ref());
    let next = if is_full(&counts, group) {
        with_group_removed(destinations, allow_http, group)?
    } else {
        with_group_added(destinations, policy.as_ref(), group)?
    };
    Ok(EgressGroupToggleView {
        presence: presence_of(&next, allow_http),
        wildcard_notes: wildcard_notes_of(&next, allow_http),
        row_membership: row_membership_of(&next),
        private_opt_in_applies: private_opt_in_applies_to(&next),
        destinations: next,
    })
}

/// The editor's click on a group (see [`toggled`]).
#[tauri::command]
pub fn egress_group_toggle(
    destinations: Vec<AllowedDestinationView>,
    allow_http: bool,
    id: String,
) -> Result<EgressGroupToggleView, AppError> {
    toggled(&destinations, allow_http, &id)
}

#[cfg(test)]
mod tests {
    use super::*;

    // ---- egress groups (release-readiness F3) ----

    fn presence(dests: &[AllowedDestinationView], id: &str) -> (u32, u32) {
        let p = presence_of(dests, false)
            .into_iter()
            .find(|p| p.id == id)
            .unwrap();
        (p.included, p.total)
    }

    fn add(
        dests: &[AllowedDestinationView],
        id: &str,
    ) -> Result<Vec<AllowedDestinationView>, AppError> {
        with_group_added(dests, picker_policy(dests).as_ref(), group_from_id(id)?)
    }

    fn remove(
        dests: &[AllowedDestinationView],
        allow_http: bool,
        id: &str,
    ) -> Result<Vec<AllowedDestinationView>, AppError> {
        with_group_removed(dests, allow_http, group_from_id(id)?)
    }

    fn patterns(dests: &[AllowedDestinationView]) -> Vec<String> {
        dests.iter().map(|d| d.pattern.clone()).collect()
    }

    fn seeded_destinations() -> Vec<AllowedDestinationView> {
        recipe_view(&proxenos_recipes::claude_code_broker_recipe())
            .unwrap()
            .allowed_destinations
    }

    #[test]
    fn the_catalog_is_the_group_table() {
        let catalog = egress_groups();
        assert_eq!(catalog.len(), EgressGroup::ALL.len());
        for (view, g) in catalog.iter().zip(EgressGroup::ALL) {
            assert_eq!(view.id, g.as_str());
            assert_eq!(view.label, g.label());
            assert_eq!(view.why, g.why());
            assert_eq!(view.hosts, g.hosts());
            let req: Vec<&str> = g.requires().iter().map(|r| r.as_str()).collect();
            assert_eq!(view.requires, req);
        }
    }

    #[test]
    fn the_seeded_recipe_reads_as_part_of_node_and_all_of_github() {
        let dests = seeded_destinations();
        assert_eq!(presence(&dests, "node"), (1, 3));
        assert_eq!(presence(&dests, "github"), (1, 1));
        for id in ["github_api", "github_downloads", "python", "rust", "go"] {
            assert_eq!(presence(&dests, id).0, 0, "{id}");
        }
    }

    /// A row still being typed is skipped, never an error; an all-invalid
    /// draft reads as empty.
    #[test]
    fn presence_skips_rows_that_do_not_parse() {
        let mut dests = vec![https_443_row(""), https_443_row("not a host")];
        assert_eq!(presence(&dests, "python"), (0, 4));
        dests.push(https_443_row("pypi.org"));
        assert_eq!(presence(&dests, "python"), (1, 4));
    }

    /// Adding a partial group syncs it to full: only the missing hosts are
    /// appended, existing rows stay as they were, and a second add is a no-op.
    #[test]
    fn adding_a_partial_group_appends_only_its_missing_hosts() {
        let before = seeded_destinations();
        let after = add(&before, "node").unwrap();
        let rows = |d: &[AllowedDestinationView]| {
            d.iter()
                .map(|r| (r.pattern.clone(), r.ports.clone(), r.protocols.clone()))
                .collect::<Vec<_>>()
        };
        assert_eq!(
            rows(&after[..before.len()]),
            rows(&before),
            "existing rows untouched"
        );
        assert_eq!(
            patterns(&after[before.len()..]),
            ["registry.yarnpkg.com", "repo.yarnpkg.com"]
        );
        assert_eq!(presence(&after, "node"), (3, 3));
        let again = add(&after, "node").unwrap();
        assert_eq!(patterns(&again), patterns(&after));
    }

    #[test]
    fn adding_a_group_adds_the_groups_it_requires() {
        let after = add(&[], "github_downloads").unwrap();
        assert_eq!(presence(&after, "github_downloads"), (3, 3));
        assert_eq!(presence(&after, "github"), (1, 1));
        assert!(
            after
                .iter()
                .all(|d| d.ports == [443] && d.protocols == ["https"])
        );
    }

    /// A glob that already admits a host counts as having it: no duplicate row.
    #[test]
    fn adding_skips_hosts_a_glob_already_permits() {
        let before = vec![https_443_row("*.github.com")];
        let after = add(&before, "github_api").unwrap();
        assert_eq!(patterns(&after), ["*.github.com"]);
    }

    /// A row presence counts under the proxy's normalization (case, one
    /// trailing dot) is the same row remove drops — never a refusal.
    #[test]
    fn removing_a_group_drops_its_rows_in_any_spelling() {
        let before = vec![
            https_443_row("PyPI.org."),
            https_443_row("files.pythonhosted.org"),
            https_443_row("astral.sh"),
            https_443_row("releases.astral.sh"),
        ];
        assert_eq!(presence(&before, "python"), (4, 4));
        let after = remove(&before, false, "python").unwrap();
        assert!(after.is_empty(), "{:?}", patterns(&after));
    }

    /// owed t13/27: the editor offers the opt-in on every row but a `.mesh`
    /// one, in either spelling and whatever its port, and on a row whose host
    /// does not parse yet.
    #[test]
    fn the_private_opt_in_applies_to_every_row_but_a_mesh_one() {
        let ssh = |host: &str| AllowedDestinationView {
            ports: vec![22],
            protocols: vec!["ssh".into()],
            ..https_443_row(host)
        };
        let rows = vec![
            https_443_row("nas.lan.example"),
            https_443_row("*.lan.example"),
            https_443_row("192.0.2.20"),
            https_443_row(""),
            ssh("some-seat.mesh"),
            ssh("*.mesh"),
            AllowedDestinationView {
                ports: vec![70_000],
                ..ssh("some-seat.mesh")
            },
            ssh("git.lan.example"),
        ];
        let read = egress_group_presence(rows, false).private_opt_in_applies;
        assert_eq!(read, [true, true, true, true, false, false, false, true]);
    }

    /// A row's private-address opt-in changes nothing the host groups read
    /// (owed t13/27): the same counts, tags and notes as without it, no
    /// second row on an add, and the group's remove drops the row.
    #[test]
    fn a_group_row_with_the_private_opt_in_reads_as_the_same_row() {
        let plain: Vec<_> = EgressGroup::Python
            .hosts()
            .iter()
            .map(|h| https_443_row(h))
            .collect();
        let mut opted = plain.clone();
        opted[0].allow_private_addresses = Some(true);
        let read = |dests: &[AllowedDestinationView]| {
            let view = egress_group_presence(dests.to_vec(), false);
            serde_json::to_value((view.presence, view.wildcard_notes, view.row_membership)).unwrap()
        };
        assert_eq!(read(&opted), read(&plain));
        assert_eq!(presence(&opted, "python"), (4, 4));
        assert_eq!(
            patterns(&add(&opted, "python").unwrap()),
            patterns(&plain),
            "no second row for a host the draft already has"
        );
        assert!(remove(&opted, false, "python").unwrap().is_empty());
    }

    /// Removing drops only the group's own plain HTTPS:443 rows: an SSH row
    /// for the same host, and other groups' rows, stay.
    #[test]
    fn removing_a_group_keeps_rows_that_are_not_its_https_rows() {
        let ssh = AllowedDestinationView {
            pattern: "github.com".into(),
            ports: vec![],
            protocols: vec!["ssh".into()],
            allow_private_addresses: None,
        };
        let before = vec![
            https_443_row("github.com"),
            ssh.clone(),
            https_443_row("registry.npmjs.org"),
        ];
        let after = remove(&before, false, "github").unwrap();
        assert_eq!(patterns(&after), ["github.com", "registry.npmjs.org"]);
        assert_eq!(after[0].protocols, ["ssh"]);
        assert_eq!(presence(&after, "github"), (0, 1));
    }

    /// A remove that would leave the group reachable (here through a glob)
    /// is refused, never a silent no-op the picker would still show as full.
    #[test]
    fn removing_a_group_a_broader_row_still_reaches_is_refused() {
        let before = vec![
            https_443_row("api.github.com"),
            https_443_row("*.github.com"),
        ];
        let err = remove(&before, false, "github_api").unwrap_err();
        assert!(format!("{err:?}").contains("api.github.com"), "{err:?}");
    }

    /// The picker counts a group host an `ssh` or `tcp` row admits on 443,
    /// never one only an `http` row reaches (whatever `allow_http` is). A
    /// remove that would leave the host admitted by the proxy — under the
    /// draft's real `allow_http` — is refused.
    #[test]
    fn a_non_https_row_on_443_counts_unless_http_and_blocks_a_silent_remove() {
        let row = |protocol: &str| AllowedDestinationView {
            pattern: "api.github.com".into(),
            ports: vec![443],
            protocols: vec![protocol.into()],
            allow_private_addresses: None,
        };
        for (protocol, counted) in [("ssh", 1), ("tcp", 1), ("http", 0)] {
            assert_eq!(
                presence(&[row(protocol)], "github_api"),
                (counted, 1),
                "{protocol}"
            );
        }
        for (protocol, allow_http) in [("ssh", false), ("tcp", false), ("http", true)] {
            let both = vec![https_443_row("api.github.com"), row(protocol)];
            assert!(
                remove(&both, allow_http, "github_api").is_err(),
                "{protocol} allow_http={allow_http}: the remove must not succeed silently"
            );
        }
        // An http row is inert while allow_http is off: the remove goes ahead.
        let both = vec![https_443_row("api.github.com"), row("http")];
        assert_eq!(
            patterns(&remove(&both, false, "github_api").unwrap()),
            ["api.github.com"]
        );
    }

    /// A host the proxy admits only through an `http` row on 443, under the
    /// draft's real allow_http, is shown as `http_only` — never counted in
    /// `included`, never hidden: a group the picker reads as removed is not
    /// mistaken for unreachable.
    #[test]
    fn a_host_only_an_http_row_admits_is_shown_as_http_only() {
        let mut dests: Vec<_> = EgressGroup::Python
            .hosts()
            .iter()
            .map(|h| https_443_row(h))
            .collect();
        dests.push(AllowedDestinationView {
            pattern: "pypi.org".into(),
            ports: vec![443],
            protocols: vec!["http".into()],
            allow_private_addresses: None,
        });
        let removed = toggled(&dests, false, "python").unwrap();
        let read = |d: &[AllowedDestinationView], allow_http: bool| {
            let p = presence_of(d, allow_http)
                .into_iter()
                .find(|p| p.id == "python")
                .unwrap();
            (p.included, p.http_only)
        };
        assert_eq!(read(&removed.destinations, false), (0, 0));
        assert_eq!(read(&removed.destinations, true), (0, 1));
    }

    /// The recipes table shows a chip for every group a launch can reach: a
    /// stored recipe with allow_http on whose Python hosts ride only `http`
    /// rows reads `reached` (with `included` 0 and `http_only` 4), never as
    /// absent.
    #[test]
    fn the_table_reads_a_group_reached_only_through_http_as_reached() {
        let mut r = proxenos_recipes::claude_code_broker_recipe();
        r.network_policy = NetworkPolicy::new(
            EgressGroup::Python
                .hosts()
                .iter()
                .map(|h| {
                    AllowedDestination::new(
                        DnsHostPattern::parse(h).unwrap(),
                        vec![443],
                        vec![Protocol::Http],
                    )
                    .unwrap()
                })
                .collect(),
            true,
            false,
            None,
        )
        .unwrap();
        let view = recipe_view(&r).unwrap();
        let p = view
            .egress_presence
            .iter()
            .find(|p| p.id == "python")
            .unwrap();
        assert_eq!((p.included, p.http_only, p.reached), (0, 4, true));
        let node = view
            .egress_presence
            .iter()
            .find(|p| p.id == "node")
            .unwrap();
        assert!(!node.reached, "a group nothing reaches has no chip");
    }

    /// A group whose own hosts are all there but whose requirement is missing
    /// is not full: a click adds the requirement, never removes the group.
    #[test]
    fn a_group_missing_its_requirement_is_not_full_and_a_click_adds_it() {
        let own: Vec<_> = EgressGroup::GithubDownloads
            .hosts()
            .iter()
            .map(|h| https_443_row(h))
            .collect();
        let p = presence_of(&own, false)
            .into_iter()
            .find(|p| p.id == "github_downloads")
            .unwrap();
        assert_eq!((p.included, p.total, p.full), (3, 3, false));
        let after = toggled(&own, false, "github_downloads").unwrap();
        assert_eq!(patterns(&after.destinations[own.len()..]), ["github.com"]);
        let p = after
            .presence
            .iter()
            .find(|p| p.id == "github_downloads")
            .unwrap();
        assert!(p.full);
    }

    /// One allow_http rule: a group reached only through `http` rows on 443,
    /// with allow_http on, is not full to the picker; a click converts it to
    /// HTTPS rows rather than attempting (and refusing) a remove.
    #[test]
    fn a_group_reached_only_by_http_rows_is_converted_by_a_click() {
        let http_rows: Vec<_> = EgressGroup::Python
            .hosts()
            .iter()
            .map(|h| AllowedDestinationView {
                pattern: (*h).into(),
                ports: vec![443],
                protocols: vec!["http".into()],
                allow_private_addresses: None,
            })
            .collect();
        let after = toggled(&http_rows, true, "python").unwrap();
        for h in EgressGroup::Python.hosts() {
            assert!(
                after
                    .destinations
                    .iter()
                    .any(|d| d.pattern == *h && d.protocols == ["https"]),
                "{h}: {:?}",
                patterns(&after.destinations)
            );
        }
        assert_eq!(presence(&after.destinations, "python"), (4, 4));
    }

    /// An invalid row naming a host the group brings refuses the click: an
    /// append would duplicate the host, and the save would refuse the row.
    #[test]
    fn an_invalid_row_naming_a_group_host_refuses_the_add() {
        let invalid = AllowedDestinationView {
            pattern: "PyPI.org.".into(),
            ports: vec![443],
            protocols: vec![],
            allow_private_addresses: None,
        };
        let err = toggled(std::slice::from_ref(&invalid), false, "python").unwrap_err();
        assert!(format!("{err:?}").contains("pypi.org"), "{err:?}");
        // Nothing would be appended for a host a valid row already reaches:
        // the invalid twin is left for the save to name.
        let reached = vec![https_443_row("pypi.org"), invalid];
        let after = toggled(&reached, false, "python").unwrap();
        assert_eq!(
            after.destinations.len(),
            reached.len() + EgressGroup::Python.hosts().len() - 1
        );
        // An invalid row naming nothing the group brings is still skipped.
        let blank = https_443_row("");
        let after = toggled(&[blank], false, "python").unwrap();
        assert_eq!(
            after.destinations.len(),
            1 + EgressGroup::Python.hosts().len()
        );
    }

    #[test]
    fn removing_a_required_group_is_refused_while_its_requirer_is_present() {
        let dests = add(&[], "github_downloads").unwrap();
        let err = remove(&dests, false, "github").unwrap_err();
        assert!(
            format!("{err:?}").contains("GitHub downloads"),
            "the refusal names the requirer: {err:?}"
        );
        let without = remove(&dests, false, "github_downloads").unwrap();
        assert_eq!(patterns(&without), ["github.com"]);
        assert!(remove(&without, false, "github").unwrap().is_empty());
    }

    /// A requirer only partly present still needs its requirement: GitHub
    /// downloads at 2/3 keeps GitHub, and the hint names it and its n/m
    /// (operator ruling, 2026-10-12).
    #[test]
    fn removing_a_required_group_is_refused_while_its_requirer_is_partial() {
        let mut dests = add(&[], "github_downloads").unwrap();
        dests.retain(|d| d.pattern != "codeload.github.com");
        assert_eq!(presence(&dests, "github_downloads"), (2, 3));
        let err = toggled(&dests, false, "github").unwrap_err();
        let msg = format!("{err:?}");
        assert!(msg.contains("required by GitHub downloads"), "{msg}");
        assert!(msg.contains("2/3"), "{msg}");
        // With the requirer's hosts gone, GitHub removes as usual.
        dests.retain(|d| d.pattern == "github.com");
        assert!(
            toggled(&dests, false, "github")
                .unwrap()
                .destinations
                .is_empty()
        );
    }

    /// A requirer the proxy reaches only through an `http` row on 443 (under
    /// the draft's real `allow_http`) still needs its requirement, and the
    /// refusal names that row: a click on the requirer would never remove it.
    #[test]
    fn a_requirer_reached_only_over_http_blocks_removal_and_names_the_row() {
        let http_codeload = AllowedDestinationView {
            pattern: "codeload.github.com".into(),
            ports: vec![443],
            protocols: vec!["http".into()],
            allow_private_addresses: None,
        };
        let dests = vec![https_443_row("github.com"), http_codeload];
        let msg = format!("{:?}", toggled(&dests, true, "github").unwrap_err());
        assert!(
            msg.contains("required by GitHub downloads")
                && msg.contains("still reached through `codeload.github.com`"),
            "{msg}"
        );
        // With allow_http off the proxy refuses that row: nothing needs GitHub.
        let removed = toggled(&dests, false, "github").unwrap();
        assert_eq!(patterns(&removed.destinations), ["codeload.github.com"]);
    }

    /// A requirer reached through a glob names the glob, never "remove that
    /// group's rows" (its own rows are not what keeps it).
    #[test]
    fn a_requirer_reached_through_a_glob_names_the_glob() {
        let dests = vec![https_443_row("github.com"), https_443_row("*.github.com")];
        let msg = format!("{:?}", toggled(&dests, false, "github").unwrap_err());
        assert!(
            msg.contains("required by GitHub downloads")
                && msg.contains("still reached through `*.github.com`; edit that row first"),
            "{msg}"
        );
    }

    /// A host reachable only through an `http` row on 443 is missing to an
    /// add: the group must survive `allow_http` being turned off.
    #[test]
    fn adding_writes_https_for_a_host_only_an_http_row_reaches() {
        let http_pypi = AllowedDestinationView {
            pattern: "pypi.org".into(),
            ports: vec![443],
            protocols: vec!["http".into()],
            allow_private_addresses: None,
        };
        let after = toggled(&[http_pypi], true, "python").unwrap();
        assert!(
            after
                .destinations
                .iter()
                .any(|d| d.pattern == "pypi.org" && d.protocols == ["https"]),
            "{:?}",
            patterns(&after.destinations)
        );
        assert_eq!(presence(&after.destinations, "python"), (4, 4));
    }

    /// One click decides on the rows it is given: an absent or partial group
    /// is synced to full, a full one is removed, and the presence returned
    /// is the new rows'.
    #[test]
    fn toggle_adds_a_partial_group_and_removes_a_full_one() {
        let seeded = seeded_destinations();
        let added = toggled(&seeded, false, "node").unwrap();
        assert_eq!(presence(&added.destinations, "node"), (3, 3));
        let p = added.presence.iter().find(|p| p.id == "node").unwrap();
        assert_eq!((p.included, p.total), (3, 3), "presence is the new rows'");
        let removed = toggled(&added.destinations, false, "node").unwrap();
        assert_eq!(presence(&removed.destinations, "node"), (0, 3));
        assert_eq!(patterns(&removed.destinations), ["github.com"]);
    }

    /// The requirer rule is the core's: a click on a full group another
    /// present group requires is the typed refusal, never a silent partial
    /// remove.
    #[test]
    fn toggle_refuses_removing_a_required_group() {
        let dests = toggled(&[], false, "github_downloads")
            .unwrap()
            .destinations;
        let err = toggled(&dests, false, "github").unwrap_err();
        assert!(format!("{err:?}").contains("required by"), "{err:?}");
    }

    /// The editor's per-row note is the daemon WARN's text for the same
    /// stored row: the one `wildcard_note`, read through the editor's
    /// projection and the save's parser.
    #[test]
    fn the_editor_note_is_the_daemon_warn_text_for_the_stored_row() {
        let row = |host: &str, protocol: Protocol| {
            AllowedDestination::new(
                DnsHostPattern::parse(host).unwrap(),
                vec![443],
                vec![protocol],
            )
            .unwrap()
        };
        for allow_http in [false, true] {
            let mut r = proxenos_recipes::claude_code_broker_recipe();
            r.network_policy = NetworkPolicy::new(
                vec![
                    row("*.github.com", Protocol::Https),
                    row("github.com", Protocol::Https),
                    row("*.com", Protocol::Http),
                ],
                allow_http,
                false,
                None,
            )
            .unwrap();
            let view = recipe_view(&r).unwrap();
            let editor = egress_group_presence(view.allowed_destinations, allow_http);
            let daemon: Vec<Option<String>> = r
                .network_policy
                .allowed_destinations
                .iter()
                .map(|d| wildcard_note(d, allow_http).map(|n| n.text))
                .collect();
            assert_eq!(editor.wildcard_notes, daemon, "allow_http = {allow_http}");
            let github = editor.wildcard_notes[0].as_deref().unwrap();
            assert!(github.contains("ssh.github.com:443"), "{github}");
            assert_eq!(editor.wildcard_notes[1], None, "an exact row has no note");
            let http = editor.wildcard_notes[2].as_deref().unwrap();
            assert_eq!(http.contains("ssh.github.com"), allow_http, "{http}");
        }
    }

    /// A click's result carries the notes for its new rows; a row still being
    /// typed has none.
    #[test]
    fn a_toggle_and_a_hand_edit_carry_per_row_notes() {
        let typing = AllowedDestinationView {
            pattern: "*.".into(),
            ports: vec![443],
            protocols: vec!["https".into()],
            allow_private_addresses: None,
        };
        let dests = vec![https_443_row("*.example.com"), typing];
        let read = egress_group_presence(dests.clone(), false);
        assert_eq!(read.wildcard_notes.len(), 2);
        let note = read.wildcard_notes[0].as_deref().unwrap();
        assert!(
            note.contains("admits every name under example.com"),
            "{note}"
        );
        assert!(!note.contains("ssh.github.com"), "{note}");
        assert_eq!(read.wildcard_notes[1], None);
        let toggled = toggled(&dests, false, "python").unwrap();
        assert_eq!(toggled.wildcard_notes.len(), toggled.destinations.len());
        assert!(toggled.wildcard_notes[0].is_some());
        assert!(toggled.wildcard_notes[2..].iter().all(Option::is_none));
    }

    /// The pane's list reads presence from the projection, not a per-recipe
    /// call: the seeded recipe's view carries it.
    #[test]
    fn the_recipe_view_carries_its_presence() {
        let view = recipe_view(&proxenos_recipes::claude_code_broker_recipe()).unwrap();
        let got: Vec<(String, u32, u32)> = view
            .egress_presence
            .iter()
            .filter(|p| p.included > 0)
            .map(|p| (p.id.clone(), p.included, p.total))
            .collect();
        assert_eq!(
            got,
            [("node".to_string(), 1, 3), ("github".to_string(), 1, 1)]
        );
    }

    #[test]
    fn an_unknown_group_id_is_refused() {
        assert!(add(&[], "llm_apis").is_err());
        assert!(toggled(&[], false, "llm_apis").is_err());
        assert!(remove(&[], false, "").is_err());
    }

    /// The strongest drift guard available: a REAL seeded descriptor
    /// (the phase-7 brokered flagship) survives domain → DTO → domain
    /// byte-identically.
    #[test]
    fn seeded_claude_code_recipe_round_trips_through_the_dto() {
        let seed = proxenos_recipes::defaults::claude_code_broker_recipe();
        let view = recipe_view(&seed).expect("seed projects to a view");
        let back = view_to_recipe(&view).expect("view maps back to domain");
        assert_eq!(back, seed);
    }

    #[test]
    fn destination_pattern_text_is_parse_inverse() {
        for text in ["api.anthropic.com", "*.github.com"] {
            let parsed = DnsHostPattern::parse(text).unwrap();
            assert_eq!(pattern_text(&parsed), text);
        }
    }

    #[test]
    fn malformed_view_fails_before_any_mutation() {
        let seed = proxenos_recipes::defaults::claude_code_broker_recipe();
        let mut view = recipe_view(&seed).unwrap();
        view.endpoint_config.api_flavor = "haiku".into();
        let err = view_to_recipe(&view).unwrap_err();
        assert_eq!(err.code, "bad_request");
        assert!(err.message.contains("api flavor"));
    }

    #[test]
    fn empty_destinations_are_rejected_client_side() {
        let seed = proxenos_recipes::defaults::claude_code_broker_recipe();
        let mut view = recipe_view(&seed).unwrap();
        view.allowed_destinations.clear();
        let err = view_to_recipe(&view).unwrap_err();
        assert_eq!(err.code, "bad_request");
    }
    #[test]
    fn recipe_editor_preserves_agent_opt_in_and_recipe_content() {
        for enabled in [false, true] {
            let mut recipe = proxenos_recipes::claude_code_broker_recipe();
            recipe.agent_brokering = enabled;
            let view = recipe_view(&recipe).unwrap();
            assert_eq!(view.agent_brokering, enabled);
            let returned = view_to_recipe(&view).unwrap();
            assert_eq!(
                proxenos_recipes::content_hash(&returned).unwrap(),
                proxenos_recipes::content_hash(&recipe).unwrap()
            );
        }
    }

    /// future/0158: an app-side save must not CLEAR a destination's
    /// private-address opt-in the operator did not touch.
    /// The content hash is the pin, as for the forwarding target below; the
    /// JSON the frontend receives carries the field only where it is set.
    #[test]
    fn recipe_editor_preserves_a_private_address_opt_in_it_does_not_touch() {
        let mut recipe = proxenos_recipes::claude_code_broker_recipe();
        let lan = AllowedDestination::new(
            DnsHostPattern::parse("nas.lan.example").unwrap(),
            vec![22],
            vec![Protocol::Ssh],
        )
        .unwrap();
        recipe
            .network_policy
            .allowed_destinations
            .push(lan.with_private_addresses(true));
        let view = recipe_view(&recipe).unwrap();
        let json = serde_json::to_value(&view.allowed_destinations).unwrap();
        let flags: Vec<_> = json
            .as_array()
            .unwrap()
            .iter()
            .map(|d| d.get("allow_private_addresses").cloned())
            .collect();
        assert_eq!(flags.iter().filter(|f| f.is_some()).count(), 1, "{json}");
        assert!(flags.contains(&Some(serde_json::json!(true))), "{json}");
        let returned = view_to_recipe(&view).unwrap();
        assert_eq!(
            proxenos_recipes::content_hash(&returned).unwrap(),
            proxenos_recipes::content_hash(&recipe).unwrap()
        );
    }

    /// gortyn/4.3: an app-side save must not CLEAR a forwarding target the
    /// operator did not touch. The content hash is the pin that matters — an
    /// omitted field would pass an equality check on the fields the view does
    /// carry. (Written at S4a, when the editor had no input for this; the
    /// property outlives the input, since most saves never touch the field.)
    #[test]
    fn recipe_editor_preserves_a_forwarding_target_it_does_not_touch() {
        const TARGET: &str = "6f2a1c3e-9b4d-4e8f-8a1b-2c3d4e5f6a7b";
        let mut recipe = proxenos_recipes::claude_code_broker_recipe();
        recipe.agent_brokering = true;
        recipe.agent_forward_target = Some(TARGET.into());
        let view = recipe_view(&recipe).unwrap();
        assert_eq!(view.agent_forward_target.as_deref(), Some(TARGET));
        let returned = view_to_recipe(&view).unwrap();
        assert_eq!(returned.agent_forward_target.as_deref(), Some(TARGET));
        assert_eq!(
            proxenos_recipes::content_hash(&returned).unwrap(),
            proxenos_recipes::content_hash(&recipe).unwrap(),
            "an app-side save must not move the recipe's content hash"
        );
    }

    /// gortyn/4.3 (P4-47), the other direction: an operator who CLEARS the
    /// box means "sign on this computer", and that must reach the domain as
    /// `None`. An emptied HTML input yields `""`, which the domain refuses as
    /// a malformed device id, so the view boundary normalizes it — and the
    /// hash MOVES, because this is a real edit, unlike the untouched case
    /// above.
    #[test]
    fn clearing_the_forwarding_target_reaches_the_domain_as_absent() {
        const TARGET: &str = "6f2a1c3e-9b4d-4e8f-8a1b-2c3d4e5f6a7b";
        let mut recipe = proxenos_recipes::claude_code_broker_recipe();
        recipe.agent_brokering = true;
        recipe.agent_forward_target = Some(TARGET.into());
        let mut view = recipe_view(&recipe).unwrap();

        for cleared in ["", "   "] {
            view.agent_forward_target = Some(cleared.to_owned());
            let returned = view_to_recipe(&view).unwrap();
            assert_eq!(
                returned.agent_forward_target, None,
                "an emptied box is this seat's own agent, not a malformed target"
            );
            // The domain refuses `Some("")`, so a rig that skipped the
            // normalization would fail HERE rather than silently storing it.
            returned
                .validate()
                .expect("a cleared target leaves a valid recipe");
            assert_ne!(
                proxenos_recipes::content_hash(&returned).unwrap(),
                proxenos_recipes::content_hash(&recipe).unwrap(),
                "clearing a target is a real edit and must move the hash"
            );
        }
    }

    /// gortyn/phase-6 (P6-18): an app-side save must never silently narrow
    /// a `prompt` recipe registered elsewhere — the rung round-trips and the
    /// content hash does not move. A deny recipe renders `"deny"`; an unknown
    /// rung is a malformed DTO, refused before any daemon mutation.
    #[test]
    fn recipe_editor_preserves_an_approval_rung_it_does_not_touch() {
        let mut recipe = proxenos_recipes::claude_code_broker_recipe();
        recipe.agent_brokering = true;
        recipe.agent_approval = AgentApproval::Prompt;
        let view = recipe_view(&recipe).unwrap();
        assert_eq!(view.agent_approval, "prompt");
        let returned = view_to_recipe(&view).unwrap();
        assert_eq!(returned.agent_approval, AgentApproval::Prompt);
        assert_eq!(
            proxenos_recipes::content_hash(&returned).unwrap(),
            proxenos_recipes::content_hash(&recipe).unwrap(),
            "an app-side save must not move the recipe's content hash"
        );

        let deny = recipe_view(&proxenos_recipes::claude_code_broker_recipe()).unwrap();
        assert_eq!(deny.agent_approval, "deny");

        let mut unknown = view;
        unknown.agent_approval = "auto".into();
        let err = view_to_recipe(&unknown).unwrap_err();
        assert_eq!(err.code, "bad_request");
        assert!(
            err.message.contains("agent approval rung"),
            "{}",
            err.message
        );
    }

    /// A save from the app keeps the instructions as they were, in each state, and
    /// with it the recipe's content hash (`future/0214`).
    #[test]
    fn recipe_editor_keeps_the_agent_instructions_it_does_not_show() {
        let texts = [None, Some(""), Some("my own\ntext")];
        for (text, off) in texts.into_iter().flat_map(|t| [(t, false), (t, true)]) {
            let mut recipe = proxenos_recipes::claude_code_broker_recipe();
            recipe.agent_instructions = Some(AgentInstructions {
                command: "printf '%s\\n' \"$PROXENOS_INSTRUCTIONS\" > instructions.md".into(),
                text: text.map(Into::into),
                off,
            });
            let returned = view_to_recipe(&recipe_view(&recipe).unwrap()).unwrap();
            assert_eq!(returned.agent_instructions, recipe.agent_instructions);
            assert_eq!(
                proxenos_recipes::content_hash(&returned).unwrap(),
                proxenos_recipes::content_hash(&recipe).unwrap(),
            );
        }
        let mut without = proxenos_recipes::claude_code_broker_recipe();
        without.agent_instructions = None;
        let returned = view_to_recipe(&recipe_view(&without).unwrap()).unwrap();
        assert_eq!(returned.agent_instructions, None);
    }

    /// The list brings the daemon's own text and commands as they are, and says
    /// when a daemon sends none.
    #[test]
    fn the_recipe_list_brings_what_the_daemon_ships_for_the_instructions() {
        let sent = |defaults| proto::ListRecipesResponse {
            recipes: vec![recipe_to_proto(
                &proxenos_recipes::claude_code_broker_recipe(),
            )],
            agent_instructions_defaults: defaults,
        };
        let list = recipe_list_view(sent(Some(proto::AgentInstructionsDefaultsProto {
            text: "read this\nfirst".into(),
            presets: vec![proto::AgentInstructionsPresetProto {
                agent: "Pi".into(),
                command: "place it".into(),
            }],
        })))
        .unwrap();
        assert_eq!(list.recipes.len(), 1);
        let defaults = AgentInstructionsDefaultsView {
            text: "read this\nfirst".into(),
            presets: vec![AgentInstructionsPresetView {
                agent: "Pi".into(),
                command: "place it".into(),
            }],
        };
        assert_eq!(list.agent_instructions_defaults, Some(defaults));

        let older = recipe_list_view(sent(None)).unwrap();
        assert_eq!(older.recipes.len(), 1);
        assert_eq!(older.agent_instructions_defaults, None);
    }

    /// A launch's row carries the install command's word and exit code; one without
    /// says nothing, and exit code 0 is not the same as none.
    #[test]
    fn a_launch_row_says_how_its_install_command_ended() {
        let row = |result: &str, exit_code| {
            let payload = audit_proto::RecipeLaunchedPayload {
                sandbox_id: "s1".into(),
                agent_instructions_result: result.into(),
                agent_instructions_exit_code: exit_code,
                ..Default::default()
            };
            let event = launch_event(&proto::AuditEntry {
                payload: payload.encode_to_vec(),
                ..Default::default()
            })
            .unwrap();
            assert_eq!(event.sandbox_id, "s1");
            (
                event.agent_instructions_result,
                event.agent_instructions_exit_code,
            )
        };
        assert_eq!(row("", None), (None, None));
        assert_eq!(row("ran", Some(0)), (Some("ran".into()), Some(0)));
        assert_eq!(row("failed", Some(3)), (Some("failed".into()), Some(3)));
        assert_eq!(row("wall_clock", None), (Some("wall_clock".into()), None));
    }

    // ---- the editor's CPU ladder (operator ruling, 2026-10-01) ----

    fn host(cpus: usize) -> Option<std::num::NonZeroUsize> {
        Some(std::num::NonZeroUsize::new(cpus).unwrap())
    }

    /// The operator's case: 12 cores on an 18-core Mac was not on the old
    /// fixed 1/2/4/8/16 list. Now it is 1, then every even count, up to and
    /// including the host's own count.
    #[test]
    fn cpu_ladder_is_one_then_every_even_core_count_up_to_the_host() {
        assert_eq!(
            cpu_ladder(host(18)),
            [
                1000, 2000, 4000, 6000, 8000, 10000, 12000, 14000, 16000, 18000
            ]
        );
    }

    /// No odd count above 1, so an odd host stops one below its own count,
    /// and the ladder never offers more cores than the host has.
    #[test]
    fn cpu_ladder_never_offers_an_odd_count_above_one_or_more_than_the_host() {
        assert_eq!(cpu_ladder(host(11)), [1000, 2000, 4000, 6000, 8000, 10000]);
        assert_eq!(cpu_ladder(host(2)), [1000, 2000]);
        assert_eq!(cpu_ladder(host(1)), [1000]);
    }

    /// An unreadable host count keeps the old list's 16-core top rather
    /// than shrinking the choices.
    #[test]
    fn cpu_ladder_without_a_host_count_tops_out_at_sixteen_cores() {
        assert_eq!(
            cpu_ladder(None),
            [1000, 2000, 4000, 6000, 8000, 10000, 12000, 14000, 16000]
        );
    }

    // ---- the editor's memory ladder (operator ruling, 2026-10-01) ----

    fn gib(sizes: &[u64]) -> Vec<u64> {
        sizes.iter().map(|g| g * GIB).collect()
    }

    /// The ruling's four hosts: 128 GiB keeps 12 and tops out at 96 (a 116
    /// budget), 64 keeps 8 and tops out at 48 (56), 32 keeps 4 and tops out
    /// at 24 (28), and 16 keeps 4 and tops out at 12. On this Mac
    /// `hw.memsize` is exactly 2^37, the 128 case.
    #[test]
    fn memory_ladder_tops_out_at_the_host_less_its_reserve() {
        assert_eq!(
            memory_ladder(Some(128 * GIB)),
            gib(&[1, 2, 4, 8, 12, 16, 24, 32, 48, 64, 96])
        );
        assert_eq!(
            memory_ladder(Some(64 * GIB)),
            gib(&[1, 2, 4, 8, 12, 16, 24, 32, 48])
        );
        assert_eq!(
            memory_ladder(Some(32 * GIB)),
            gib(&[1, 2, 4, 8, 12, 16, 24])
        );
        assert_eq!(memory_ladder(Some(16 * GIB)), gib(&[1, 2, 4, 8, 12]));
    }

    /// The step boundaries are inclusive: exactly 32 GiB keeps 4, exactly 64
    /// keeps 8, and one byte more moves up a step. The list cannot show this
    /// (32 GiB tops out at 24 whether 4 or 8 is kept, and 64 at 48 whether 8
    /// or 12 is), so the reserve is checked directly.
    #[test]
    fn memory_reserve_steps_up_just_past_32_and_64_gib() {
        assert_eq!(memory_reserve(32 * GIB), 4 * GIB);
        assert_eq!(memory_reserve(32 * GIB + 1), 8 * GIB);
        assert_eq!(memory_reserve(64 * GIB), 8 * GIB);
        assert_eq!(memory_reserve(64 * GIB + 1), 12 * GIB);
    }

    /// A Linux `MemTotal` sits a little under the installed size. A 64 GB
    /// box reading 62.8 GiB keeps 8 and stops at 48, the same as an exact 64.
    /// A 16 GB box reading 15.5 GiB keeps 4 and stops at 8, one step below
    /// an exact 16. The budget itself is never added to the list.
    #[test]
    fn memory_ladder_never_offers_more_than_a_non_round_host_less_its_reserve() {
        assert_eq!(
            memory_ladder(Some(65_843_204 * 1024)),
            gib(&[1, 2, 4, 8, 12, 16, 24, 32, 48])
        );
        assert_eq!(memory_ladder(Some(16_303_000 * 1024)), gib(&[1, 2, 4, 8]));
    }

    /// An unreadable host keeps the old list's 64 GB top. No reserve comes
    /// off it, since there is no host total to take one from. It now has 12,
    /// 24 and 48 in it, so the list is never shorter than it was.
    #[test]
    fn memory_ladder_without_a_host_total_tops_out_at_64_gib_with_no_reserve() {
        assert_eq!(
            memory_ladder(None),
            gib(&[1, 2, 4, 8, 12, 16, 24, 32, 48, 64])
        );
    }

    /// A host the reserve swallows whole still gets the 1 GB floor rather
    /// than an empty list.
    #[test]
    fn memory_ladder_keeps_the_1_gib_floor_on_a_host_the_reserve_swallows() {
        assert_eq!(memory_ladder(Some(4 * GIB)), gib(&[1]));
        assert_eq!(memory_ladder(Some(512 << 20)), gib(&[1]));
    }

    // ---- the pre-launch memory check (operator ruling, 2026-10-01) ----

    fn sandbox(memory_gib: u64, terminated: bool) -> SandboxView {
        SandboxView {
            id: String::new(),
            kind: "native_macos_vm".into(),
            name: String::new(),
            owning_task: None,
            created_at: "2026-10-01T00:00:00Z".into(),
            terminated_at: terminated.then(|| "2026-10-01T01:00:00Z".into()),
            termination_reason: None,
            memory_bytes: memory_gib * GIB,
            cpu_millicores: 2000,
        }
    }

    /// The operator's example on this 128 GiB Mac (a 116 GiB budget): two
    /// 48 GB sandboxes are running, and a third 48 GB launch would bring
    /// them to 144. These are the numbers the warning prints.
    #[test]
    fn budget_check_reports_the_numbers_when_a_launch_goes_over() {
        let running = [sandbox(48, false), sandbox(48, false)];
        assert_eq!(
            memory_budget_check(Some(128 * GIB), &running, 48 * GIB),
            Some(MemoryOvercommit {
                host_bytes: 128 * GIB,
                reserve_bytes: 12 * GIB,
                budget_bytes: 116 * GIB,
                running_bytes: 96 * GIB,
                running_count: 2,
                new_bytes: 48 * GIB,
                total_bytes: 144 * GIB,
            })
        );
    }

    /// Under the budget there is nothing to say: 48 + 48 + 16 = 112 ≤ 116.
    /// This also pins the reserve to once per host. Taken once per
    /// sandbox, the budget would be 128 − 3 × 12 = 92, and this launch
    /// would warn.
    #[test]
    fn budget_check_is_silent_under_the_budget_with_the_reserve_counted_once() {
        let running = [sandbox(48, false), sandbox(48, false)];
        assert_eq!(
            memory_budget_check(Some(128 * GIB), &running, 16 * GIB),
            None
        );
    }

    /// The budget is inclusive: 48 + 48 + 20 = 116 exactly fits, and one
    /// byte more does not.
    #[test]
    fn budget_check_is_inclusive_at_the_budget() {
        let running = [sandbox(48, false), sandbox(48, false)];
        assert_eq!(
            memory_budget_check(Some(128 * GIB), &running, 20 * GIB),
            None
        );
        assert!(memory_budget_check(Some(128 * GIB), &running, 20 * GIB + 1).is_some());
    }

    /// A terminated sandbox holds no memory: 48 running plus a 64 launch is
    /// 112 and fits, though counting the terminated 64 would make it 176.
    #[test]
    fn budget_check_ignores_terminated_sandboxes() {
        let sandboxes = [sandbox(48, false), sandbox(64, true)];
        assert_eq!(
            memory_budget_check(Some(128 * GIB), &sandboxes, 64 * GIB),
            None
        );
        let over = memory_budget_check(Some(128 * GIB), &sandboxes, 96 * GIB).unwrap();
        assert_eq!((over.running_count, over.running_bytes), (1, 48 * GIB));
    }

    /// With nothing running, the launch is weighed alone: 96 fits, and a
    /// stored 128 GB recipe (off the editor's list) does not.
    #[test]
    fn budget_check_with_no_running_sandboxes_weighs_the_launch_alone() {
        assert_eq!(memory_budget_check(Some(128 * GIB), &[], 96 * GIB), None);
        let over = memory_budget_check(Some(128 * GIB), &[], 128 * GIB).unwrap();
        assert_eq!(
            (over.running_count, over.running_bytes, over.total_bytes),
            (0, 0, 128 * GIB)
        );
    }

    /// An unknown host total skips the check, whatever is running. There is
    /// no guess.
    #[test]
    fn budget_check_skips_an_unknown_host() {
        let running = [sandbox(48, false), sandbox(48, false)];
        assert_eq!(memory_budget_check(None, &running, 1024 * GIB), None);
    }

    #[test]
    fn meminfo_total_is_memtotal_in_bytes_or_absent() {
        let meminfo = "MemTotal:       65843204 kB\n\
                       MemFree:        12345678 kB\n\
                       MemAvailable:   40000000 kB\n";
        assert_eq!(meminfo_total_bytes(meminfo), Some(65_843_204 * 1024));
        assert_eq!(meminfo_total_bytes("MemFree: 1 kB\n"), None);
        assert_eq!(meminfo_total_bytes("MemTotal: lots kB\n"), None);
    }

    // ---- the in-place update door (release-readiness T13) ----

    use std::sync::{Arc, Mutex};

    const SEAT: &str = "c41d6486-5f89-4b3e-9e51-357baef8e1da";

    /// What the stub daemon holds and what it was asked, in order.
    #[derive(Default)]
    struct StubState {
        rows: Vec<HarnessRecipe>,
        rpcs: Vec<&'static str>,
    }

    /// A daemon stand-in serving the recipe RPCs the write doors drive. Its
    /// update half gives the refusals the real one
    /// (`SqliteRecipeRegistry::update_recipe`) gives: the compare-and-swap on
    /// the stored revision, the fleet-seat shape rule — the SAME named check
    /// — and migration 0005's enabled-name uniqueness. All are pinned against
    /// the real store in proxenos-recipes' `tests/registry.rs`; the real
    /// registry's audit log cannot be a dev-dependency here (the app's ts-rs
    /// lane builds tests with no protoc).
    async fn stub_daemon(
        dir: &std::path::Path,
        rows: Vec<HarnessRecipe>,
    ) -> (crate::daemon::DaemonSession, Arc<Mutex<StubState>>) {
        let state = Arc::new(Mutex::new(StubState {
            rows,
            rpcs: Vec::new(),
        }));
        let socket = dir.join("stub.sock");
        let listener = proxenos_ipc::Listener::bind(socket.clone(), dir.join("socket-path"))
            .await
            .unwrap();
        let served = state.clone();
        tokio::spawn(async move {
            let _listener_lives_with_the_task = &listener;
            let (_peer, mut conn) = listener.accept().await.unwrap();
            while let Ok(Some(frame)) = conn.recv::<proto::ClientFrame>().await {
                let body = stub_answer(&served, frame.body);
                let _ = conn
                    .send(&proto::ServerFrame {
                        request_id: frame.request_id,
                        body: Some(body),
                    })
                    .await;
            }
        });
        let conn = proxenos_ipc::Connection::connect(&socket).await.unwrap();
        let session = crate::daemon::DaemonSession::over_stub(
            conn,
            "stub-session",
            socket,
            dir.to_path_buf(),
        );
        (session, state)
    }

    fn stub_answer(
        state: &Mutex<StubState>,
        body: Option<proto::client_frame::Body>,
    ) -> proto::server_frame::Body {
        use proto::client_frame::Body as C;
        use proto::server_frame::Body as S;
        let refuse = |code: &str, message: String| {
            S::Error(proto::Error {
                code: code.into(),
                message,
            })
        };
        let mut st = state.lock().unwrap();
        match body {
            Some(C::GetRecipe(r)) => {
                st.rpcs.push("get");
                match st.rows.iter().find(|x| x.id.0.to_string() == r.recipe_id) {
                    Some(x) => S::GetRecipe(proto::GetRecipeResponse {
                        recipe: Some(recipe_to_proto(x)),
                    }),
                    None => refuse("not_found", "recipe not found".into()),
                }
            }
            Some(C::RemoveRecipe(r)) => {
                st.rpcs.push("remove");
                st.rows.retain(|x| x.id.0.to_string() != r.recipe_id);
                S::RemoveRecipe(proto::RemoveRecipeResponse::default())
            }
            Some(C::RegisterRecipe(r)) => {
                st.rpcs.push("register");
                let recipe = proto_to_recipe(r.recipe.unwrap()).unwrap();
                if let Err(e) = recipe.network_policy.check_mesh_shape() {
                    return refuse("bad_request", e.to_string());
                }
                if recipe.enabled && st.rows.iter().any(|x| x.enabled && x.name == recipe.name) {
                    return refuse(
                        "bad_request",
                        "an enabled recipe with this name already exists".into(),
                    );
                }
                let id = RecipeId(uuid::Uuid::new_v4());
                st.rows.push(HarnessRecipe { id, ..recipe });
                S::RegisterRecipe(proto::RegisterRecipeResponse {
                    recipe_id: id.0.to_string(),
                })
            }
            Some(C::UpdateRecipe(r)) => {
                st.rpcs.push("update");
                let recipe = proto_to_recipe(r.recipe.unwrap()).unwrap();
                let Some(at) = st.rows.iter().position(|x| x.id == recipe.id) else {
                    return refuse("not_found", "recipe not found".into());
                };
                if proxenos_recipes::content_hash(&st.rows[at]).unwrap() != r.expected_content_hash
                {
                    return refuse(
                        "bad_request",
                        "the recipe changed since it was loaded".into(),
                    );
                }
                if let Err(e) = recipe.network_policy.check_mesh_shape() {
                    return refuse("bad_request", e.to_string());
                }
                if recipe.enabled
                    && st
                        .rows
                        .iter()
                        .any(|x| x.id != recipe.id && x.enabled && x.name == recipe.name)
                {
                    return refuse(
                        "bad_request",
                        "an enabled recipe with this name already exists".into(),
                    );
                }
                let hash = proxenos_recipes::content_hash(&recipe).unwrap();
                st.rows[at] = recipe;
                S::UpdateRecipe(proto::UpdateRecipeResponse {
                    recipe_content_hash: hash,
                })
            }
            Some(C::ListCapabilities(_)) => {
                st.rpcs.push("caps");
                S::ListCapabilities(proto::ListCapabilitiesResponse {
                    capabilities: vec![proto::CapabilitySummary {
                        id: "cap-recipe".into(),
                        grant_kind: "recipe_manage".into(),
                        ..Default::default()
                    }],
                })
            }
            other => panic!("the write doors send only get/update/register/caps, got {other:?}"),
        }
    }

    /// The seeded flagship under `name`, with one extra ssh destination.
    fn with_ssh(name: &str, host: &str) -> HarnessRecipe {
        let mut r = proxenos_recipes::claude_code_broker_recipe();
        r.id = RecipeId(uuid::Uuid::new_v4());
        r.name = name.into();
        r.network_policy.allowed_destinations.push(
            AllowedDestination::new(
                DnsHostPattern::parse(host).unwrap(),
                vec![],
                vec![Protocol::Ssh],
            )
            .unwrap(),
        );
        r
    }

    /// A save is ONE in-place update carrying the hash the editor LOADED:
    /// the id is kept and nothing is removed. Splice: re-registering (the
    /// old remove → register) turns the rpc list and the kept id red.
    #[tokio::test]
    async fn a_save_updates_in_place_and_keeps_the_id() {
        let dir = tempfile::tempdir().unwrap();
        let original = with_ssh("mine", "github.com");
        let (session, state) = stub_daemon(dir.path(), vec![original.clone()]).await;
        let mut session = session.with_daemon_version("0.29.0");
        let mut view = view_of(&original);
        view.recipe_version = "2".into();
        let id = save_on(&mut session, "0.29.0", "stub-session", &view)
            .await
            .unwrap();
        assert_eq!(id, original.id.0.to_string());
        let st = state.lock().unwrap();
        assert_eq!(st.rpcs, vec!["caps", "update"]);
        assert_eq!(st.rows.len(), 1);
        assert_eq!(st.rows[0].id, original.id);
        assert_eq!(st.rows[0].recipe_version, "2");
    }

    /// A save from a stale load — another session toggled the recipe off
    /// after this editor loaded it — is refused, so it never silently
    /// re-enables it (the CAS token is the LOADED hash, not a fresh read).
    #[tokio::test]
    async fn a_save_from_a_stale_load_is_refused() {
        let dir = tempfile::tempdir().unwrap();
        let original = with_ssh("mine", "github.com");
        let (session, state) = stub_daemon(dir.path(), vec![original.clone()]).await;
        let mut session = session.with_daemon_version("0.29.0");
        let stale = view_of(&original);
        set_enabled_on(
            &mut session,
            "0.29.0",
            "stub-session",
            &original.id.0.to_string(),
            false,
        )
        .await
        .unwrap();
        let err = save_on(&mut session, "0.29.0", "stub-session", &stale)
            .await
            .unwrap_err();
        assert_eq!(err.code, "bad_request");
        assert!(
            err.message.contains("changed since it was loaded"),
            "{}",
            err.message
        );
        assert!(
            !state.lock().unwrap().rows[0].enabled,
            "the other session's toggle stands"
        );
        // A view with an id but no loaded hash never reaches the daemon.
        let mut unloaded = view_of(&original);
        unloaded.content_hash.clear();
        let err = save_on(&mut session, "0.29.0", "stub-session", &unloaded)
            .await
            .unwrap_err();
        assert!(err.message.contains("not loaded"), "{}", err.message);
    }

    /// gortyn/5.1 P5-1a under the update door: a malformed edit is refused by
    /// the writer and the stored row survives untouched — an update that
    /// fails wrote nothing, so the old restore hazard (#Codex Q5/Q8) is gone.
    #[tokio::test]
    async fn an_edit_to_a_malformed_seat_changes_nothing() {
        let dir = tempfile::tempdir().unwrap();
        let original = with_ssh("mine", &format!("{SEAT}.mesh"));
        let (session, state) = stub_daemon(dir.path(), vec![original.clone()]).await;
        let mut session = session.with_daemon_version("0.29.0");
        let mut next = with_ssh("mine", "bad.mesh");
        next.id = original.id;
        let mut view = view_of(&next);
        view.content_hash = view_of(&original).content_hash;
        let err = save_on(&mut session, "0.29.0", "stub-session", &view)
            .await
            .unwrap_err();
        assert_eq!(err.code, "bad_request");
        let st = state.lock().unwrap();
        assert_eq!(st.rows, vec![original]);
        assert_eq!(st.rpcs, vec!["caps", "update"]);
    }

    // ---- PRD ux.md 0142 option C: the write guard ----

    /// The five ruled cases (ux.md Locked decision 1): None, empty, older,
    /// newer, equal. Only equal writes.
    #[test]
    fn the_write_guard_allows_only_an_equal_reported_version() {
        assert_eq!(write_guard("0.29.0", None), Err(WriteRefusal::Unknown));
        assert_eq!(write_guard("0.29.0", Some("")), Err(WriteRefusal::Unknown));
        assert_eq!(
            write_guard("0.29.0", Some("  ")),
            Err(WriteRefusal::Unknown)
        );
        assert_eq!(
            write_guard("0.29.0", Some("0.28.0")),
            Err(WriteRefusal::DaemonOlder)
        );
        assert_eq!(
            write_guard("0.29.0", Some("0.30.0")),
            Err(WriteRefusal::AppOlder)
        );
        assert_eq!(write_guard("0.29.0", Some("0.29.0")), Ok(()));
        // Numeric, not lexical: 0.10 is newer than 0.9.
        assert_eq!(
            write_guard("0.10.0", Some("0.9.0")),
            Err(WriteRefusal::DaemonOlder)
        );
        // A suffix cannot be ordered; it is still refused.
        assert_eq!(
            write_guard("0.29.0", Some("0.29.0-dev")),
            Err(WriteRefusal::Unordered)
        );
    }

    fn view_of(r: &HarnessRecipe) -> RecipeView {
        recipe_view(r).unwrap()
    }

    /// Neither door reaches the daemon at all — no capability lookup, no get,
    /// update or register — when the version pair differs or is unknown.
    #[tokio::test]
    async fn a_version_mismatch_refuses_both_doors_before_any_rpc() {
        for daemon in ["0.28.0", "", "0.30.0"] {
            let dir = tempfile::tempdir().unwrap();
            let original = with_ssh("mine", "github.com");
            let (session, state) = stub_daemon(dir.path(), vec![original.clone()]).await;
            let mut session = session.with_daemon_version(daemon);
            let id = original.id.0.to_string();

            let err = save_on(&mut session, "0.29.0", "stub-session", &view_of(&original))
                .await
                .unwrap_err();
            assert_eq!(err.code, "bad_request");
            assert!(
                err.message.starts_with("App 0.29.0 · daemon "),
                "{}",
                err.message
            );
            let err = set_enabled_on(&mut session, "0.29.0", "stub-session", &id, false)
                .await
                .unwrap_err();
            assert_eq!(err.code, "bad_request");

            let st = state.lock().unwrap();
            assert!(st.rpcs.is_empty(), "daemon {daemon:?}: rpcs {:?}", st.rpcs);
            assert_eq!(st.rows, vec![original]);
        }
    }

    /// A draft opened under another session is refused even though the new
    /// session's versions match (a reconnect never blesses a stale snapshot).
    #[tokio::test]
    async fn a_changed_session_refuses_both_doors_before_any_rpc() {
        let dir = tempfile::tempdir().unwrap();
        let original = with_ssh("mine", "github.com");
        let (session, state) = stub_daemon(dir.path(), vec![original.clone()]).await;
        let mut session = session.with_daemon_version("0.29.0");
        let id = original.id.0.to_string();

        let err = save_on(
            &mut session,
            "0.29.0",
            "an-older-session",
            &view_of(&original),
        )
        .await
        .unwrap_err();
        assert!(
            err.message.contains("Connection changed"),
            "{}",
            err.message
        );
        let err = set_enabled_on(&mut session, "0.29.0", "an-older-session", &id, false)
            .await
            .unwrap_err();
        assert!(
            err.message.contains("Connection changed"),
            "{}",
            err.message
        );

        let st = state.lock().unwrap();
        assert!(st.rpcs.is_empty(), "rpcs {:?}", st.rpcs);
    }

    /// Positive control: equal versions on the same session write.
    #[tokio::test]
    async fn an_equal_version_on_the_same_session_writes() {
        let dir = tempfile::tempdir().unwrap();
        let original = with_ssh("mine", "github.com");
        let (session, state) = stub_daemon(dir.path(), vec![original.clone()]).await;
        let mut session = session.with_daemon_version("0.29.0");
        let id = original.id.0.to_string();
        set_enabled_on(&mut session, "0.29.0", "stub-session", &id, false)
            .await
            .unwrap();
        let st = state.lock().unwrap();
        assert_eq!(st.rpcs, vec!["caps", "get", "update"]);
        assert!(!st.rows[0].enabled);
        assert_eq!(st.rows[0].id.0.to_string(), id, "the toggle keeps the id");
    }

    // ---- 0141 A+: the launch plan and the harness target ----

    fn recipe_with(kind: &str, roles: &[&str]) -> RecipeView {
        let mut v = view_of(&with_ssh("pi", "github.com"));
        v.kind_requested = kind.into();
        v.mount_spec = roles
            .iter()
            .map(|r| RecipeMountView {
                role: (*r).into(),
                guest_path: format!("/{r}"),
                read_write: true,
            })
            .collect();
        v
    }

    #[test]
    fn the_plan_supplies_the_harness_only_where_it_binds() {
        let both = ["workspace", "harness"];
        for os in ["linux", "windows"] {
            let roles = plan_roles(os, &recipe_with("native_vm", &both));
            assert!(
                roles[0].pickable && !roles[0].required && roles[0].temporary,
                "{os}"
            );
            assert!(
                roles[1].image && !roles[1].managed && !roles[1].temporary,
                "{os}"
            );
        }
        let mac_vm = plan_roles("macos", &recipe_with("native_vm", &both));
        assert!(
            mac_vm[0].pickable && mac_vm[0].required && !mac_vm[0].temporary,
            "{mac_vm:?}"
        );
        assert!(
            mac_vm[1].managed && !mac_vm[1].image && !mac_vm[1].pickable && !mac_vm[1].required,
            "{mac_vm:?}"
        );
        let ws_only = plan_roles("macos", &recipe_with("native_vm", &["workspace"]));
        assert_eq!(ws_only.len(), 1);
        assert!(!ws_only[0].managed, "no harness role, no home");
    }

    /// release-readiness T13: the folder the plan shows is the daemon's own
    /// derivation, keyed by the recipe id — a name plays no part.
    #[test]
    fn the_plan_shows_the_managed_folder_by_id() {
        let home = tempfile::tempdir().unwrap();
        let root = || Some(home.path().to_path_buf());
        let id = "5eedc1a0-de00-4000-8000-000000000001";
        let got = harness_folder(root(), id).unwrap();
        #[cfg(unix)]
        assert_eq!(
            got,
            home.path()
                .join(".proxenos/recipes")
                .join(id)
                .join("harness")
        );
        #[cfg(windows)]
        assert_eq!(
            got,
            home.path()
                .join("proxenos-recipes")
                .join(id)
                .join("harness")
        );
        assert_eq!(harness_folder(None, id), None, "no home, no path");
        assert_eq!(harness_folder(root(), "not-an-id"), None);
        assert!(!got.exists(), "a path only: nothing is created");
    }

    // ---- D6 / 0236: per-row catalog membership ----

    fn row(pattern: &str, ports: Vec<u32>, protocols: &[&str]) -> AllowedDestinationView {
        AllowedDestinationView {
            pattern: pattern.into(),
            ports,
            protocols: protocols.iter().map(|p| (*p).to_string()).collect(),
            allow_private_addresses: None,
        }
    }

    /// The PRD's counterexample: `*.npmjs.org` plus the two Yarn hosts fills
    /// Node.js, yet the wildcard stays outside; an exact catalog host is a
    /// member whatever its port or protocol; a half-typed row is invalid.
    #[test]
    fn membership_is_exact_catalog_hosts_never_reachability() {
        let node = EgressGroup::ALL
            .into_iter()
            .find(|g| g.as_str() == "node")
            .expect("a node group");
        let exact = node.hosts()[0];
        let rows = vec![
            row(exact, vec![443], &["https"]),
            row("*.npmjs.org", vec![443], &["https"]),
            row("example.com", vec![443], &["https"]),
            row(exact, vec![22], &["ssh"]),
            row("", vec![443], &["https"]),
            row("exa mple.com", vec![443], &["https"]),
        ];
        let m = row_membership_of(&rows);
        assert!(
            matches!(&m[0], RowMembershipView::Member { groups } if groups.contains(&"node".to_string())),
            "{m:?}"
        );
        assert_eq!(
            m[1],
            RowMembershipView::Outside,
            "a wildcard is never a member"
        );
        assert_eq!(m[2], RowMembershipView::Outside);
        assert!(
            matches!(&m[3], RowMembershipView::Member { .. }),
            "membership is the host, not the port"
        );
        assert_eq!(m[4], RowMembershipView::Invalid);
        assert_eq!(m[5], RowMembershipView::Invalid);
        // The read and the click carry it for the same rows they return.
        let read = egress_group_presence(rows.clone(), false);
        assert_eq!(read.row_membership, m);
        let clicked = toggled(&rows[..3], false, "node").unwrap();
        assert_eq!(clicked.row_membership.len(), clicked.destinations.len());
    }

    /// The remove sheet's kept home is read from disk: only a real directory
    /// at the recipe's id-keyed path, never a link or a file.
    #[cfg(unix)]
    #[test]
    fn the_kept_home_is_the_id_folder_when_it_exists() {
        let home = tempfile::tempdir().unwrap();
        let root = || Some(home.path().to_path_buf());
        let id = "5eedc1a0-de00-4000-8000-000000000002";
        assert_eq!(kept_home(root(), id), None, "never launched");
        let path = home
            .path()
            .join(".proxenos/recipes")
            .join(id)
            .join("harness");
        std::fs::create_dir_all(&path).unwrap();
        assert_eq!(kept_home(root(), id), Some(path.display().to_string()));
        // A link where `harness` belongs is not a kept home.
        let other_id = "5eedc1a0-de00-4000-8000-000000000003";
        let elsewhere = home.path().join("elsewhere");
        std::fs::create_dir_all(&elsewhere).unwrap();
        std::fs::create_dir_all(home.path().join(".proxenos/recipes").join(other_id)).unwrap();
        std::os::unix::fs::symlink(
            &elsewhere,
            home.path()
                .join(".proxenos/recipes")
                .join(other_id)
                .join("harness"),
        )
        .unwrap();
        assert_eq!(kept_home(root(), other_id), None, "a link is not a home");
    }

    /// A remembered workspace is offered again only while proxd would share it: a
    /// path that is a link now, or goes through one, is not, whatever it leads to.
    #[cfg(unix)]
    #[test]
    fn a_remembered_workspace_behind_a_link_is_not_offered() {
        let tmp = tempfile::tempdir().unwrap();
        let base = tmp.path();
        std::fs::create_dir_all(base.join("real/sub")).unwrap();
        std::fs::write(base.join("file"), "x").unwrap();
        std::os::unix::fs::symlink("real", base.join("link")).unwrap();
        std::os::unix::fs::symlink("nowhere", base.join("dangling")).unwrap();
        let judge = |name: &str| Remembered::judge(base.join(name).display().to_string());
        // As remembered: the scratch folder lies behind `/var` on macOS.
        let same = |name: &str| Remembered::Folder(base.join(name).display().to_string());
        assert_eq!(judge("real"), same("real"));
        assert_eq!(judge("real/sub"), same("real/sub"));
        assert_eq!(judge("link"), Remembered::Link);
        assert_eq!(judge("link/sub"), Remembered::Link);
        assert_eq!(judge("dangling"), Remembered::Link);
        assert_eq!(judge("gone"), Remembered::Missing);
        assert_eq!(judge("file"), Remembered::Missing);
    }

    /// PR #632 F7 (operator ruling): the dialog's plan is the kernel's
    /// realization, cell for cell — every platform the app runs on, every
    /// requested kind, both roles. The app no longer keeps a mirror; this
    /// pins that its string-to-enum mapping (platform, kind, role) feeds the
    /// SHARED `launch_realization` and reads it the same way the kernel does.
    #[test]
    fn the_plan_is_the_shared_realization_for_every_cell() {
        let kinds = [
            ("<unknown kind>", SandboxKindRequest::Unknown(1)),
            ("native_vm", SandboxKindRequest::NativeVm),
            ("wasm", SandboxKindRequest::Wasm),
        ];
        for os in ["linux", "windows", "macos"] {
            let (linux, windows) = (os == "linux", os == "windows");
            for (name, kind) in kinds {
                let roles = plan_roles(os, &recipe_with(name, &["workspace", "harness"]));
                let expected = [MountRole::Workspace, MountRole::Harness];
                // Every cell: a plan that dropped a role must not pass by
                // zipping fewer pairs (#642 F6).
                assert_eq!(roles.len(), expected.len(), "{os} {name}");
                for (view, role) in roles.iter().zip(expected) {
                    let realization = launch_realization(linux, windows, kind, role, false, true);
                    let binds = realization == MountRealization::HostBind;
                    let cell = format!("{os} {name} {:?}", role);
                    assert_eq!(
                        view.temporary,
                        realization == MountRealization::GuestTmpfs,
                        "{cell}"
                    );
                    assert_eq!(
                        view.image,
                        realization == MountRealization::GuestImage,
                        "{cell}"
                    );
                    if role == MountRole::Harness {
                        assert_eq!(view.managed, binds, "{cell}");
                        assert!(!view.pickable && !view.required, "{cell}");
                    } else {
                        assert_eq!(view.required, binds, "{cell}");
                        assert!(view.pickable && !view.managed, "{cell}");
                    }
                }
            }
        }
    }

    /// #642 F7: a role this build cannot name is planned, not dropped — a
    /// required folder under its raw name that the app can neither pick nor
    /// supply, so the dialog can refuse naming it.
    #[test]
    fn an_unknown_role_is_planned_never_dropped() {
        let roles = plan_roles(
            "macos",
            &recipe_with("native_vm", &["workspace", "cache-v9"]),
        );
        assert_eq!(roles.len(), 2, "{roles:?}");
        let unknown = &roles[1];
        assert_eq!(unknown.role, "cache-v9");
        assert!(unknown.required && !unknown.pickable && !unknown.managed && !unknown.temporary);
        // Where the catch-all arm is scratch, nothing is asked of the operator.
        let vm = plan_roles(
            "linux",
            &recipe_with("native_vm", &["workspace", "cache-v9"]),
        );
        assert_eq!(vm.len(), 2, "{vm:?}");
        assert!(vm[1].temporary && !vm[1].required && !vm[1].known, "{vm:?}");
        assert!(!roles[1].known && roles[0].known, "{roles:?}");
    }
}
