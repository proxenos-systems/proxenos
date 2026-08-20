// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! Proxenos control-plane app — the Rust core (v1.0/8.3).
//!
//! Two halves with one boundary: [`types`] is the cross-platform
//! command DTO surface (ts-rs single source of truth for the
//! frontend's `src/lib/bindings/`), and the `desktop`-gated `daemon`
//! module holds the Tauri commands that speak the existing IPC frame
//! protocol to `proxd` — the app is a *client* of the daemon like any
//! other; it carries no authority of its own and no daemon code knows
//! it is the caller (Principle 17).

pub mod types;

// The functional modules are platform-neutral IPC-client code; they compile on
// every desktop OS. v1.0/10.2 — the Linux fast-follow: the gate moved from
// `cfg(target_os = "macos")` to the `desktop` feature so Linux builds the same
// half (the platform split is now launchd-vs-systemd below, not the whole app).
#[cfg(feature = "desktop")]
mod attach;
#[cfg(feature = "desktop")]
mod audit;
#[cfg(feature = "desktop")]
mod ceremony;
#[cfg(feature = "desktop")]
mod credentials;
#[cfg(feature = "desktop")]
mod critic;
#[cfg(feature = "desktop")]
mod daemon;
#[cfg(feature = "desktop")]
mod endpoint;
#[cfg(feature = "desktop")]
mod fleet;
#[cfg(feature = "desktop")]
mod grants;
#[cfg(feature = "desktop")]
mod jobs;
#[cfg(feature = "desktop")]
mod mesh_config;
#[cfg(feature = "desktop")]
mod onboarding;
#[cfg(feature = "desktop")]
mod pools;
#[cfg(feature = "desktop")]
mod recipes;
#[cfg(feature = "desktop")]
mod routing;
#[cfg(feature = "desktop")]
mod settings;

// The daemon-lifecycle helper is the one platform-specific module: macOS uses a
// launchd LaunchAgent, Linux a systemd user service. Both compile only under
// `desktop`, expose the same #[tauri::command] set (launch_agent_status /
// launch_agent_set / proxd_refresh_status / proxd_refresh / proxd_restart),
// and are aliased to `daemon_lifecycle` so the handler list (and the
// frontend's ipc.ts) name a single path regardless of OS (v1.0/10.2).
#[cfg(all(feature = "desktop", target_os = "macos"))]
mod launchd;
#[cfg(all(feature = "desktop", target_os = "macos"))]
use launchd as daemon_lifecycle;

#[cfg(all(feature = "desktop", target_os = "linux"))]
mod systemd;
#[cfg(all(feature = "desktop", target_os = "linux"))]
use systemd as daemon_lifecycle;

/// Build and run the Tauri app. Behind the `desktop` feature (macOS + Linux as
/// of v1.0/10.2) — a no-feature build compiles only the cross-platform `types`
/// half so the webkit2gtk-less `--workspace` gate stays green.
#[cfg(feature = "desktop")]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        // v1.0/8.6: in-app updates (download + verify in the Rust core)
        // and the relaunch-into-the-new-version that follows. The
        // updater is inert until the production endpoint + pinned pubkey
        // are configured (plugins.updater in tauri.conf.json — the
        // founder's keygen-bound release step); the Settings "Check for
        // updates" control reports that state gracefully.
        .plugin(tauri_plugin_updater::Builder::new().build())
        .plugin(tauri_plugin_process::init())
        .manage(daemon::DaemonState::default())
        .manage(attach::AttachRegistry::default())
        .invoke_handler(tauri::generate_handler![
            daemon::daemon_connect,
            daemon::daemon_status,
            daemon::daemon_disconnect,
            daemon::daemon_capabilities,
            pools::backends_list,
            pools::pools_list,
            pools::pool_set_enablement,
            pools::class_override_set,
            pools::omlx_detect,
            pools::omlx_open,
            pools::host_memory_total,
            onboarding::local_engine_probe,
            onboarding::local_engine_register,
            onboarding::hosted_register,
            jobs::calibrate_submit,
            jobs::jobs_list,
            audit::route_decisions_recent,
            credentials::credentials_list,
            credentials::credential_enroll,
            credentials::credential_rotate,
            credentials::credential_revoke,
            credentials::credential_usage,
            recipes::recipes_list,
            recipes::recipe_save,
            recipes::recipe_set_enabled,
            recipes::recipe_remove,
            recipes::recipe_launch_submit,
            recipes::host_os,
            recipes::sandboxes_list,
            recipes::sandbox_destroy,
            recipes::recipe_launches_recent,
            attach::attach_open,
            attach::attach_stdin,
            attach::attach_resize,
            attach::attach_close,
            routing::route_aliases_list,
            routing::route_alias_set,
            routing::route_alias_remove,
            routing::route_dry_run,
            fleet::fleet_status,
            fleet::fleet_merge_refusals,
            grants::installed_grants,
            mesh_config::fleet_selection_status,
            mesh_config::fleet_selection_set,
            ceremony::ceremony_preview,
            ceremony::compose_ceiling_request,
            settings::app_version,
            settings::default_state_dir,
            daemon_lifecycle::launch_agent_status,
            daemon_lifecycle::launch_agent_set,
            daemon_lifecycle::proxd_refresh_status,
            daemon_lifecycle::proxd_refresh,
            daemon_lifecycle::proxd_restart,
            endpoint::endpoint_listen_status,
            endpoint::endpoint_listen_set,
            critic::stage_responses,
            critic::stage_git_context,
            critic::run_critic,
        ])
        .run(tauri::generate_context!())
        .expect("error while running the Proxenos app");
}
