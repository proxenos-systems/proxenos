// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! Settings-pane support commands (v1.0/8.6): the read-only facts the
//! Settings pane shows. No daemon surface and no authority — `app_version`
//! is this bundle's build constant, and `default_state_dir` resolves the
//! same per-OS path the daemon socket discovery uses (so "default" reads
//! as a real path, not a mystery). Operator *preferences* (the state-dir
//! override, the auto-refresh cadence) live entirely client-side in
//! localStorage (`settings.svelte.ts`); nothing here persists them.

use crate::types::AppError;

/// This app bundle's own version (its `CARGO_PKG_VERSION`) — for the
/// Settings facts and the app-vs-daemon version-skew callout.
#[tauri::command]
pub fn app_version() -> String {
    env!("CARGO_PKG_VERSION").to_string()
}

/// The resolved default state directory — where socket discovery looks
/// when no override is set. Shown in the facts so the default is a
/// concrete path the operator can see.
#[tauri::command]
pub fn default_state_dir() -> Result<String, AppError> {
    proxenos_store::default_state_dir()
        .map(|p| p.display().to_string())
        .map_err(|e| AppError::local("io", format!("resolve default state dir: {e}")))
}
