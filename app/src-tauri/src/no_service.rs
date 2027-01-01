// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! The daemon-lifecycle commands on Windows, where the app does not start, stop or
//! refresh `proxd` yet (owed release-readiness/t13/229). Launch at login is not
//! available, no refresh is offered, and every call to change something is refused,
//! in words that the app uses on macOS.

use crate::proxd_refresh::refresh_state;
use crate::types::{AppError, LaunchAgentStatus, ProxdRefreshState};

#[tauri::command]
pub fn launch_agent_status() -> LaunchAgentStatus {
    LaunchAgentStatus {
        available: false,
        default_dir: crate::daemon::looks_in_default_dir(),
        registered: false,
        running: false,
        proxd_path: None,
        notice: None,
    }
}

#[tauri::command]
pub fn launch_agent_set() -> Result<LaunchAgentStatus, AppError> {
    Err(AppError::local(
        "unavailable",
        "launch at login is available only in the packaged app (no bundled proxd found)",
    ))
}

#[tauri::command]
pub fn proxd_refresh_status(running_version: Option<String>) -> ProxdRefreshState {
    refresh_state(None, running_version)
}

#[tauri::command]
pub fn proxd_refresh() -> Result<LaunchAgentStatus, AppError> {
    Err(AppError::local(
        "unavailable",
        "no proxd resolved to refresh",
    ))
}

#[tauri::command]
pub fn proxd_restart() -> Result<LaunchAgentStatus, AppError> {
    Err(AppError::local(
        "unavailable",
        "the daemon isn't running as the login item — restart it manually",
    ))
}
