// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! The relay draft's close prompt (release-readiness T4 E, PRD ux.md "E
//! implementation contract": "On a normal close that would discard D,
//! offer Save, Discard and Keep editing").
//!
//! The draft lives in the webview's RAM, so the webview arms this guard
//! while one exists. A close of the main window (the close button, Cmd+W,
//! Alt+F4) is then held and the frontend asked; its Save or Discard calls
//! `close_guard_release`, which disarms and closes. App-defined commands
//! need no capability, so the permission set is unchanged (the frontend's
//! own `onCloseRequested` would need `core:window:allow-destroy`).
//!
//! Not covered, measured: on macOS, Quit (Cmd+Q) is muda's predefined menu
//! item, which sends `terminate:` to NSApp (muda 0.19.2
//! `platform_impl/macos/mod.rs:994`), and tao 0.35.3 installs no
//! `applicationShouldTerminate` delegate, so the process ends with no
//! window or exit event to hold. A draft is lost there, as on a crash; it
//! is never written. Saved changes are untouched either way.

use crate::types::AppError;
use std::sync::atomic::{AtomicBool, Ordering};
use tauri::{Emitter, Window, WindowEvent};

/// Keep in lockstep with CLOSE_REQUESTED_EVENT in
/// app/src/lib/relays.svelte.ts.
pub(crate) const CLOSE_REQUESTED_EVENT: &str = "relay-close-requested";

/// Whether the webview holds a relay draft.
#[derive(Default)]
pub struct CloseGuard(AtomicBool);

/// The builder's window-event hook: hold a close while armed.
pub fn on_window_event(window: &Window, event: &WindowEvent) {
    use tauri::Manager;
    let WindowEvent::CloseRequested { api, .. } = event else {
        return;
    };
    if window.state::<CloseGuard>().0.load(Ordering::SeqCst) {
        api.prevent_close();
        let _ = window.emit(CLOSE_REQUESTED_EVENT, ());
    }
}

/// Arm or disarm the hold (the webview reports whether a draft exists).
#[tauri::command]
pub fn close_guard_set(guard: tauri::State<'_, CloseGuard>, armed: bool) {
    guard.0.store(armed, Ordering::SeqCst);
}

/// Disarm and close the calling window: the close prompt resolved.
#[tauri::command]
pub fn close_guard_release(
    window: Window,
    guard: tauri::State<'_, CloseGuard>,
) -> Result<(), AppError> {
    guard.0.store(false, Ordering::SeqCst);
    window
        .close()
        .map_err(|e| AppError::local("io", format!("close the window: {e}")))
}
