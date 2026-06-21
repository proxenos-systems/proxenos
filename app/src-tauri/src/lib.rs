// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Dustin Douglas

//! Proxenos control-plane app — the Rust core (v1.0/8.3).
//!
//! Two halves with one boundary: [`types`] is the cross-platform
//! command DTO surface (ts-rs single source of truth for the
//! frontend's `src/lib/bindings/`), and the macOS-gated `daemon`
//! module holds the Tauri commands that speak the existing IPC frame
//! protocol to `proxd` — the app is a *client* of the daemon like any
//! other; it carries no authority of its own and no daemon code knows
//! it is the caller (Principle 17).

pub mod types;

#[cfg(target_os = "macos")]
mod attach;
#[cfg(target_os = "macos")]
mod audit;
#[cfg(target_os = "macos")]
mod credentials;
#[cfg(target_os = "macos")]
mod critic;
#[cfg(target_os = "macos")]
mod daemon;
#[cfg(target_os = "macos")]
mod endpoint;
#[cfg(target_os = "macos")]
mod jobs;
#[cfg(target_os = "macos")]
mod launchd;
#[cfg(target_os = "macos")]
mod onboarding;
#[cfg(target_os = "macos")]
mod pools;
#[cfg(target_os = "macos")]
mod recipes;
#[cfg(target_os = "macos")]
mod routing;
#[cfg(target_os = "macos")]
mod settings;

/// Build and run the Tauri app. macOS-only in v1.0 (phase-8 PRD); the
/// Linux fast-follow flips the cfg gates.
#[cfg(target_os = "macos")]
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
            settings::app_version,
            settings::default_state_dir,
            launchd::launch_agent_status,
            launchd::launch_agent_set,
            endpoint::endpoint_listen_status,
            endpoint::endpoint_listen_set,
            critic::stage_responses,
            critic::stage_git_context,
            critic::run_critic,
        ])
        .run(tauri::generate_context!())
        .expect("error while running the Proxenos app");
}
