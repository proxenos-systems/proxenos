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
//! Both commands target the CONNECTED daemon's state dir (the session's
//! resolved dir, not `default_state_dir()` blindly) — the rule `mesh_config.rs`
//! states in its own module doc for the sibling `[mesh].relay_selection`
//! surface, and the one this older surface predated. The app is pointed at a
//! non-default daemon two ways (the Settings state-dir override, and
//! `PROXENOS_STATE_DIR`, which `daemon.rs::resolve_state_and_socket` honours
//! for the `tools/selfhost` dev daemon), and under both the previous
//! `default_state_dir()` resolution silently read — and WROTE — a different
//! daemon's `config.toml` than the app was connected to. Disconnected is
//! therefore a refusal (`AppError` code `disconnected`), exactly as the Fleet
//! selection editor behaves: editing an unknown daemon's file would be a lie.
//! (The launch-at-login flows are the deliberate exception and keep resolving
//! the DEFAULT dir — `systemd.rs::ensure_default_config` and `launchd.rs` write
//! launch defaults for a unit that `ExecStart`s a *bare* `proxd`, which reads
//! the default dir.)
//!
//! There is no runtime reload: a change applies when the daemon next (re)starts.
//! Edits are key-scoped via `toml_edit` (the `mesh_config.rs` idiom): only the
//! top-level `http_listen` key is touched, so an operator-owned config —
//! comments, other keys, a `[mesh]` table — is preserved byte-for-byte. The
//! predecessor line-strip-and-append idiom appended the key at EOF, where a
//! trailing `[mesh]` table captured it and the daemon's `deny_unknown_fields`
//! parse then refused startup; `edit_http_listen` also repairs that.

use crate::config_write;
use crate::daemon::DaemonState;
use crate::mesh_config::connected_state_dir;
use crate::types::{AppError, EndpointListenStatus};
use serde::Deserialize;
use std::path::Path;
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

/// The launch-default posture of the `config.toml` in `state_dir` — the twin of
/// `mesh_config::status_for`. A missing file is the default-off case (a bare
/// `proxd` serves no endpoint), not an error; a malformed file is refused
/// rather than silently read as off.
///
/// The state dir is a PARAMETER and is never resolved here — that is what makes
/// this surface follow the connected session instead of the host default.
fn status_for(state_dir: &Path) -> Result<EndpointListenStatus, AppError> {
    let path = state_dir.join("config.toml");
    let text = match std::fs::read_to_string(&path) {
        Ok(text) => text,
        // No config.toml ⇒ a bare proxd is default-off; the launchd flow
        // writes one (default-on) when launch-at-login is enabled.
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            return Ok(EndpointListenStatus {
                enabled: false,
                address: None,
            });
        }
        Err(e) => {
            return Err(AppError::local(
                "io",
                format!("read {}: {e}", path.display()),
            ));
        }
    };
    let parsed: EndpointConfigFile = toml::from_str(&text)
        .map_err(|e| AppError::local("bad_request", format!("parse {}: {e}", path.display())))?;
    let address = parsed.http_listen.filter(|s| !s.trim().is_empty());
    Ok(EndpointListenStatus {
        enabled: address.is_some(),
        address,
    })
}

/// Apply the toggle to one config file on disk — the twin of
/// `mesh_config::set_in_file`, through the same guarded writer
/// (config_write.rs: the sidecar lock, a re-read under it, an atomic
/// replace), so this key's write and a relay-selection save from another
/// app window serialize instead of losing one another's update. The toggle
/// names its end state, so it carries no expected revision: the fresh
/// text under the lock is the base. Writes only when the key-scoped edit
/// changed something; a missing file plus "disable" is already-off, not a
/// write.
///
/// Like `status_for`, the path is a PARAMETER: nothing in this module resolves
/// a state dir of its own.
fn set_in_file(path: &Path, enabled: bool) -> Result<(), AppError> {
    config_write::guarded_edit(path, None, |existing| {
        if !enabled && existing.is_none() {
            // Already off (no file) and asked to disable — nothing to write.
            return Ok(None);
        }
        let edited = edit_http_listen(existing, enabled)
            .map_err(|e| AppError::local("bad_request", format!("{}: {e}", path.display())))?;
        Ok((existing != Some(edited.as_str())).then_some(edited))
    })
}

/// The launch-default state of the CONNECTED daemon's loopback inference
/// listener. Disconnected refuses with code `disconnected`; the pane renders an
/// inert section rather than a toggle over some other daemon's file.
#[tauri::command]
pub async fn endpoint_listen_status(
    state: tauri::State<'_, DaemonState>,
) -> Result<EndpointListenStatus, AppError> {
    let state_dir = connected_state_dir(&state).await?;
    status_for(&state_dir)
}

/// Turn the CONNECTED daemon's launch-default loopback inference listener on or
/// off by editing the top-level `http_listen` key in ITS
/// `<state_dir>/config.toml`. Comments and other keys are preserved; the change
/// applies on that daemon's next (re)start.
#[tauri::command]
pub async fn endpoint_listen_set(
    state: tauri::State<'_, DaemonState>,
    enabled: bool,
) -> Result<EndpointListenStatus, AppError> {
    let state_dir = connected_state_dir(&state).await?;
    // Blocking file work (the sidecar lock may wait up to its timeout), so
    // off the async runtime like the other blocking commands (launchd.rs).
    tauri::async_runtime::spawn_blocking(move || {
        set_in_file(&state_dir.join("config.toml"), enabled)?;
        status_for(&state_dir)
    })
    .await
    .map_err(|e| AppError::local("io", format!("http_listen write task: {e}")))?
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
            // survive a replace, and the value keeps its own decor (a
            // same-line trailing comment).
            Some(existing) => config_write::replace_keeping_decor(existing, item),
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

    /// R36: the read and the write both act on the state dir they are GIVEN —
    /// the connected session's dir — and never resolve one of their own.
    ///
    /// This is the assertion the pre-fix surface could not make at all: both
    /// commands went through a `config_path()` that hardcoded
    /// `proxenos_store::default_state_dir()`, so a directory like this tempdir
    /// was unreachable from the surface. Restore that resolution inside either
    /// helper and this test fires — the write lands somewhere else (the
    /// `path.exists()` assert) and the read reports the host's own config
    /// rather than this one (the address asserts).
    #[test]
    fn status_and_set_act_on_the_state_dir_they_are_given() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.toml");

        // A dir with no config.toml reads off — whatever the host's default
        // state dir happens to hold.
        let off = status_for(dir.path()).unwrap();
        assert!(!off.enabled);
        assert_eq!(off.address, None);

        // Enabling writes THIS dir's file, and the read sees it.
        set_in_file(&path, true).unwrap();
        assert!(
            path.exists(),
            "the write must create the given dir's config.toml, not another dir's"
        );
        let on = status_for(dir.path()).unwrap();
        assert!(on.enabled);
        assert_eq!(on.address.as_deref(), Some(DEFAULT_HTTP_LISTEN));

        // The read reflects THAT file's contents, not a default-dir file's.
        std::fs::write(&path, "http_listen = \"127.0.0.1:9999\"\n").unwrap();
        assert_eq!(
            status_for(dir.path()).unwrap().address.as_deref(),
            Some("127.0.0.1:9999")
        );

        // And disabling removes the key from the same file.
        set_in_file(&path, false).unwrap();
        assert!(!status_for(dir.path()).unwrap().enabled);
        assert!(
            !std::fs::read_to_string(&path)
                .unwrap()
                .contains("http_listen")
        );
    }

    /// Disabling against a state dir with no config.toml is already-off and
    /// writes nothing — it must not conjure a file into a daemon's state dir
    /// just because the operator flipped an already-off switch.
    #[test]
    fn disabling_a_dir_with_no_config_writes_nothing() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.toml");
        set_in_file(&path, false).unwrap();
        assert!(!path.exists());
        assert!(!status_for(dir.path()).unwrap().enabled);
    }

    #[test]
    fn config_read_failures_are_not_misreported_as_absent() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.toml");
        std::fs::create_dir(&path).unwrap();

        assert!(status_for(dir.path()).is_err());
        assert!(set_in_file(&path, false).is_err());
    }

    /// Disable with no config file is a true no-op: no directory, no
    /// sidecar lock file (the guarded writer is never entered).
    #[test]
    fn disable_with_no_file_creates_nothing() {
        let dir = tempfile::tempdir().unwrap();
        let state = dir.path().join("state");
        set_in_file(&state.join("config.toml"), false).unwrap();
        assert!(!state.exists());
    }

    /// A same-line trailing comment on the value survives a replace.
    #[test]
    fn a_trailing_comment_on_http_listen_survives() {
        let text = "http_listen = \"127.0.0.1:9999\" # keep me\n";
        let out = edit_http_listen(Some(text), true).unwrap();
        assert_eq!(out, "http_listen = \"127.0.0.1:8645\" # keep me\n");
    }
}
