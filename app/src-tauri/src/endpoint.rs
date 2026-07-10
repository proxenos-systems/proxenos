// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! Inference-endpoint launch-default toggle (v1.0/8r, Finding A).
//!
//! The loopback inference listener (`http_listen` in `<state_dir>/config.toml`)
//! is enabled-and-**visible** by default for packaged installs (launchd's
//! `ensure_default_config` writes it). It is safe by default because the
//! endpoint refuses browser `Origin` / non-loopback `Host` requests
//! (`proxenos_endpoint`'s `host_loopback_guard`), so the operator never flips an
//! ON gate — the app's job here is disclosure plus an OFF escape hatch for the
//! rare operator who runs no local harness.
//!
//! There is no runtime reload: a change applies when the daemon next (re)starts.
//! Edits are line-scoped to the top-level `http_listen` key so an operator-owned
//! config (comments, other keys) is preserved.

use crate::types::{AppError, EndpointListenStatus};
use serde::Deserialize;

/// The default loopback address written when enabling — matches launchd's
/// `DEFAULT_HTTP_LISTEN` and the daemon README example.
const DEFAULT_HTTP_LISTEN: &str = "127.0.0.1:8645";

/// Minimal read-shape of `config.toml`: only the key this surface owns. Unknown
/// keys are ignored by serde, so reading never disturbs them.
#[derive(Deserialize)]
struct EndpointConfigFile {
    http_listen: Option<String>,
}

fn config_path() -> Result<std::path::PathBuf, AppError> {
    let state_dir = proxenos_store::default_state_dir()
        .map_err(|e| AppError::local("io", format!("resolve default state dir: {e}")))?;
    Ok(state_dir.join("config.toml"))
}

/// The launch-default state of the loopback inference listener.
#[tauri::command]
pub fn endpoint_listen_status() -> Result<EndpointListenStatus, AppError> {
    let path = config_path()?;
    let Ok(text) = std::fs::read_to_string(&path) else {
        // No config.toml ⇒ a bare proxd is default-off; the launchd flow writes
        // one (default-on) when launch-at-login is enabled.
        return Ok(EndpointListenStatus {
            enabled: false,
            address: None,
        });
    };
    let parsed: EndpointConfigFile = toml::from_str(&text)
        .map_err(|e| AppError::local("bad_request", format!("parse {}: {e}", path.display())))?;
    let address = parsed.http_listen.filter(|s| !s.trim().is_empty());
    Ok(EndpointListenStatus {
        enabled: address.is_some(),
        address,
    })
}

/// Turn the launch-default loopback inference listener on or off by editing the
/// top-level `http_listen` key in `<state_dir>/config.toml`. Comments and other
/// keys are preserved; the change applies on the daemon's next (re)start.
#[tauri::command]
pub fn endpoint_listen_set(enabled: bool) -> Result<EndpointListenStatus, AppError> {
    let path = config_path()?;
    let existing = std::fs::read_to_string(&path).ok();

    if !enabled && existing.is_none() {
        // Already off (no file) and asked to disable — nothing to write.
        return Ok(EndpointListenStatus {
            enabled: false,
            address: None,
        });
    }

    // Drop any current top-level `http_listen = …` line; keep everything else
    // (comments, other keys) verbatim.
    let mut lines: Vec<String> = existing
        .as_deref()
        .unwrap_or("")
        .lines()
        .filter(|l| !is_http_listen_line(l))
        .map(str::to_string)
        .collect();

    if enabled {
        if lines.is_empty() {
            // Fresh file: the same friendly header the launchd flow writes.
            lines.push(
                "# Proxenos daemon launch defaults (written by the control-plane app).".to_string(),
            );
            lines.push(
                "# A CLI flag or PROXENOS_* env still overrides these; edit freely.".to_string(),
            );
        }
        lines.push(format!("http_listen = \"{DEFAULT_HTTP_LISTEN}\""));
    }

    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)
            .map_err(|e| AppError::local("io", format!("create state dir: {e}")))?;
    }
    let mut body = lines.join("\n");
    body.push('\n');
    std::fs::write(&path, body)
        .map_err(|e| AppError::local("io", format!("write {}: {e}", path.display())))?;

    endpoint_listen_status()
}

/// Whether a config line assigns the top-level `http_listen` key (ignoring
/// leading whitespace). Used to strip the old value before rewriting; a
/// commented or differently-named line is left alone.
fn is_http_listen_line(line: &str) -> bool {
    line.trim_start()
        .strip_prefix("http_listen")
        .map(|rest| rest.trim_start().starts_with('='))
        .unwrap_or(false)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_only_the_top_level_http_listen_assignment() {
        assert!(is_http_listen_line("http_listen = \"127.0.0.1:8645\""));
        assert!(is_http_listen_line("  http_listen=\"x\""));
        assert!(!is_http_listen_line("# http_listen = ..."));
        assert!(!is_http_listen_line("pool_probe_interval_secs = 30"));
        assert!(!is_http_listen_line("http_listen_extra = 1"));
    }
}
