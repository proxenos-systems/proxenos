// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Dustin Douglas

//! Command DTOs — the single source of truth for the frontend's
//! TypeScript types.
//!
//! Every type a Tauri command sends across the webview boundary lives
//! here with a `#[derive(TS)]`; `cargo test -p proxenos-app --lib`
//! regenerates `app/src/lib/bindings/*.ts` (the `export_bindings_*`
//! tests ts-rs derives), and CI fails on a dirty diff — the drift
//! check. This module is deliberately cross-platform: the codegen
//! check runs on plain Linux CI with none of the macOS half's deps.

use serde::Serialize;
use ts_rs::TS;

/// The daemon-connection pane's whole state: one snapshot answering
/// "am I connected, as whom, over what". All `Option` fields are
/// `None` while disconnected.
#[derive(Debug, Clone, Serialize, TS)]
#[ts(export, export_to = "../../src/lib/bindings/")]
pub struct DaemonStatus {
    /// Whether an IPC session to `proxd` is currently open.
    pub connected: bool,
    /// The daemon's self-reported version (from `Ping`).
    pub daemon_version: Option<String>,
    /// The open session's id, as the daemon allocated it.
    pub session_id: Option<String>,
    /// The identity the session authenticated as.
    pub user_handle: Option<String>,
    /// Session-bound capabilities instantiated at open (the owner
    /// template count — 7 for a fresh owner session).
    pub capabilities_issued: Option<u32>,
    /// The daemon socket the session is connected over.
    pub socket_path: Option<String>,
}

impl DaemonStatus {
    /// The disconnected snapshot.
    pub fn disconnected() -> Self {
        Self {
            connected: false,
            daemon_version: None,
            session_id: None,
            user_handle: None,
            capabilities_issued: None,
            socket_path: None,
        }
    }
}

/// One session-visible capability, as the daemon's `ListCapabilities`
/// reports it (the compact `CapabilitySummary` view — the structured
/// grant stays daemon-side; the pane shows what the session *holds*,
/// it never interprets authority).
#[derive(Debug, Clone, Serialize, TS)]
#[ts(export, export_to = "../../src/lib/bindings/")]
pub struct SessionCapability {
    /// Capability id (UUID).
    pub id: String,
    /// Append-only grant-kind discriminant (e.g. `"sandbox_lifecycle"`).
    pub grant_kind: String,
    /// `"session"` | `"task"` | `"user"`.
    pub binding: String,
    /// Operator-facing label from the issuing template (may be empty).
    pub label: String,
    /// RFC 3339 issue timestamp.
    pub issued_at: String,
    /// RFC 3339 expiry; empty when none.
    pub expires_at: String,
    /// Whether the capability has been revoked.
    pub revoked: bool,
}

/// A command failure crossing the webview boundary. `code` carries the
/// daemon's wire error code verbatim when the failure came from IPC
/// (the eight append-only strings), or one of the app-local codes
/// (`"disconnected"`, `"io"`) when it didn't reach the daemon.
#[derive(Debug, Clone, Serialize, TS)]
#[ts(export, export_to = "../../src/lib/bindings/")]
pub struct AppError {
    /// Machine-readable discriminant (wire code or app-local).
    pub code: String,
    /// Human-readable detail.
    pub message: String,
}

impl AppError {
    /// An app-local error (never reached the daemon).
    pub fn local(code: &str, message: impl Into<String>) -> Self {
        Self {
            code: code.to_string(),
            message: message.into(),
        }
    }
}
