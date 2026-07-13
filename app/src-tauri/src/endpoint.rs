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
//! Edits are key-scoped via `toml_edit` (the `mesh_config.rs` idiom): only the
//! top-level `http_listen` key is touched, so an operator-owned config —
//! comments, other keys, a `[mesh]` table — is preserved byte-for-byte. The
//! predecessor line-strip-and-append idiom appended the key at EOF, where a
//! trailing `[mesh]` table captured it and the daemon's `deny_unknown_fields`
//! parse then refused startup; `edit_http_listen` also repairs that.

use crate::types::{AppError, EndpointListenStatus};
use serde::Deserialize;
use toml_edit::DocumentMut;

/// The default loopback address written when enabling — matches launchd's
/// `DEFAULT_HTTP_LISTEN` and the daemon README example.
const DEFAULT_HTTP_LISTEN: &str = "127.0.0.1:8645";

/// The header written above a fresh file — the same friendly two lines the
/// launchd flow writes.
const FRESH_FILE_HEADER: &str = "# Proxenos daemon launch defaults (written by the control-plane app).\n\
     # A CLI flag or PROXENOS_* env still overrides these; edit freely.\n";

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

    let edited = edit_http_listen(existing.as_deref(), enabled)
        .map_err(|e| AppError::local("bad_request", format!("{}: {e}", path.display())))?;

    if existing.as_deref() != Some(edited.as_str()) {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)
                .map_err(|e| AppError::local("io", format!("create state dir: {e}")))?;
        }
        std::fs::write(&path, edited)
            .map_err(|e| AppError::local("io", format!("write {}: {e}", path.display())))?;
    }

    endpoint_listen_status()
}

/// The key-scoped, format-preserving edit: set (`true`) or remove (`false`)
/// the **top-level** `http_listen` assignment. `None` input is the fresh-file
/// case (enable-only by the caller's early return) and gets the friendly
/// header. Refuses a malformed file rather than clobbering it.
///
/// Scoping through `DocumentMut`'s root table means the key can never land
/// inside `[mesh]` — the corruption the old line-strip-and-append idiom
/// produced (appended at EOF, a trailing table captured the key, and the
/// daemon's `deny_unknown_fields` parse refused startup). A file already
/// carrying that corruption is repaired here: `http_listen` under `[mesh]`
/// can only be the old bug's residue (`MeshFileConfig` has no such field),
/// so it is dropped on either toggle direction.
fn edit_http_listen(existing: Option<&str>, enabled: bool) -> Result<String, String> {
    let mut doc: DocumentMut = existing
        .unwrap_or("")
        .parse()
        .map_err(|e| format!("parse: {e}"))?;

    if let Some(mesh) = doc.get_mut("mesh").and_then(|i| i.as_table_like_mut()) {
        mesh.remove("http_listen");
    }

    if enabled {
        let item = toml_edit::value(DEFAULT_HTTP_LISTEN);
        match doc.get_mut("http_listen") {
            // Assign in place: the key and its decor (a preceding comment)
            // survive a replace.
            Some(existing) => *existing = item,
            None => {
                doc.insert("http_listen", item);
            }
        }
    } else {
        doc.remove("http_listen");
    }

    let body = doc.to_string();
    Ok(match existing {
        // Fresh file: prepend the header textually — a comment-only prefix
        // parsed into the document would render as TRAILING decor, after the
        // inserted key.
        None => format!("{FRESH_FILE_HEADER}{body}"),
        Some(_) => body,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The old idiom's failure mode (the adversarial-review F1 finding): with
    /// a `[mesh]` table present, the enabled key must land at TOP level, never
    /// inside the table — where the daemon's `deny_unknown_fields` parse of
    /// `MeshFileConfig` would refuse startup.
    #[test]
    fn enabling_with_a_mesh_table_keeps_http_listen_top_level() {
        let config = "\
# operator-owned config
pool_probe_interval_secs = 30

[mesh]
listen_port = 7411
relay_selection = [\"fsn1\"]
";
        let edited = edit_http_listen(Some(config), true).unwrap();

        let parsed: toml::Value = toml::from_str(&edited).unwrap();
        assert_eq!(
            parsed.get("http_listen").and_then(|v| v.as_str()),
            Some(DEFAULT_HTTP_LISTEN),
            "http_listen must be a top-level key:\n{edited}"
        );
        let mesh = parsed.get("mesh").unwrap();
        assert!(
            mesh.get("http_listen").is_none(),
            "http_listen must not land under [mesh]:\n{edited}"
        );
        // Everything the operator owned survives.
        assert!(edited.contains("# operator-owned config"));
        assert!(edited.contains("pool_probe_interval_secs = 30"));
        assert_eq!(
            mesh.get("listen_port").and_then(|v| v.as_integer()),
            Some(7411)
        );
    }

    /// A file the OLD idiom already corrupted (`http_listen` inside `[mesh]`)
    /// is repaired on the next toggle: the stray key is dropped from the table
    /// and the top-level assignment written.
    #[test]
    fn repairs_http_listen_stranded_inside_the_mesh_table() {
        let corrupted = "\
[mesh]
listen_port = 7411
http_listen = \"127.0.0.1:8645\"
";
        let edited = edit_http_listen(Some(corrupted), true).unwrap();
        let parsed: toml::Value = toml::from_str(&edited).unwrap();
        assert!(parsed.get("mesh").unwrap().get("http_listen").is_none());
        assert_eq!(
            parsed.get("http_listen").and_then(|v| v.as_str()),
            Some(DEFAULT_HTTP_LISTEN)
        );

        // The repair applies on disable too: the stray key does not survive.
        let disabled = edit_http_listen(Some(corrupted), false).unwrap();
        let parsed: toml::Value = toml::from_str(&disabled).unwrap();
        assert!(parsed.get("mesh").unwrap().get("http_listen").is_none());
        assert!(parsed.get("http_listen").is_none());
    }

    /// Disabling removes only the top-level key (with its own attached
    /// decor); other keys' comments, other keys, and the `[mesh]` table
    /// round-trip byte-for-byte.
    #[test]
    fn disabling_removes_only_the_top_level_key() {
        let config = "\
http_listen = \"127.0.0.1:8645\"
# keep me
pool_probe_interval_secs = 30

[mesh]
listen_port = 7411
";
        let edited = edit_http_listen(Some(config), false).unwrap();
        assert!(!edited.contains("http_listen"));
        assert!(edited.contains("# keep me"));
        assert!(edited.contains("pool_probe_interval_secs = 30"));
        assert!(edited.contains("[mesh]"));
        assert!(edited.contains("listen_port = 7411"));
    }

    /// The fresh-file case writes the same friendly header the launchd flow
    /// writes, plus the assignment.
    #[test]
    fn fresh_file_gets_the_friendly_header() {
        let edited = edit_http_listen(None, true).unwrap();
        assert!(edited.starts_with("# Proxenos daemon launch defaults"));
        let parsed: toml::Value = toml::from_str(&edited).unwrap();
        assert_eq!(
            parsed.get("http_listen").and_then(|v| v.as_str()),
            Some(DEFAULT_HTTP_LISTEN)
        );
    }

    /// Toggling on over an existing assignment replaces the value in place, so
    /// a comment the operator attached to the key survives.
    #[test]
    fn re_enabling_preserves_the_keys_decor() {
        let config = "\
# my listener note
http_listen = \"127.0.0.1:9999\"
";
        let edited = edit_http_listen(Some(config), true).unwrap();
        assert!(edited.contains("# my listener note"));
        assert!(edited.contains(&format!("http_listen = \"{DEFAULT_HTTP_LISTEN}\"")));
    }

    /// A malformed file is refused, never clobbered.
    #[test]
    fn malformed_file_is_refused() {
        assert!(edit_http_listen(Some("not = = toml"), true).is_err());
        assert!(edit_http_listen(Some("not = = toml"), false).is_err());
    }
}
