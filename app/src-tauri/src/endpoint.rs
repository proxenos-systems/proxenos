// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! Inference-endpoint launch-default toggle (v1.0/8r, Finding A).
//!
//! The loopback inference listener (`http_listen` in `<state_dir>/config.toml`)
//! is enabled-and-**visible** by default for packaged installs (launchd's
//! `ensure_default_config` writes it). It is safe by default because the
//! endpoint refuses browser `Origin` / non-loopback `Host` requests
//! (`proxenos_endpoint`'s `host_loopback_guard`) and asks for a key
//! (`future/0179`; `endpoint_key.rs` shows, copies and renews it), so the
//! operator never flips an ON gate — the app's job here is disclosure plus an
//! OFF escape hatch for the rare operator who runs no local harness, and one for
//! the key check (`http_listen_require_key`).
//!
//! The commands target the CONNECTED daemon's state dir (the session's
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
//! top-level key that is asked for is touched, so an operator-owned config —
//! comments, other keys, a `[mesh]` table — keeps what it says. Its layout can
//! change, for example: `toml_edit` writes line ends as LF, except inside a
//! multi-line string, and puts the dotted keys of one table together. The
//! comments above a top-level key that is removed stay in the file, above its
//! first table or at its end; the one behind the key's value goes with it.
//! One write reaches into `[mesh]`: the repair of a leftover `http_listen` there,
//! which takes that key out with the comments above it.
//! The predecessor line-strip-and-append idiom appended the key at EOF, where a
//! trailing `[mesh]` table captured it and the daemon's `deny_unknown_fields`
//! parse then refused startup; `edit_http_listen` also repairs that.

use crate::config_write;
use crate::daemon::DaemonState;
use crate::mesh_config::connected_state_dir;
use crate::recipes::{WriteRefusal, write_guard};
use crate::settings::app_version;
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
    /// Read raw: the library's own error for a wrong type repeats the value,
    /// which can be a key pasted into the wrong place.
    http_listen_require_key: Option<toml::Value>,
}

/// The launch-default posture of the `config.toml` in `state_dir` — the twin of
/// `mesh_config::status_for`. A missing file is the default-off case (a bare
/// `proxd` serves no endpoint), not an error; a malformed file is refused
/// rather than silently read as off.
///
/// The state dir is a PARAMETER and is never resolved here — that is what makes
/// this surface follow the connected session instead of the host default.
pub(crate) fn status_for(state_dir: &Path) -> Result<EndpointListenStatus, AppError> {
    let path = state_dir.join("config.toml");
    let text = match std::fs::read_to_string(&path) {
        Ok(text) => text,
        // No config.toml ⇒ a bare proxd is default-off; the launchd flow
        // writes one (default-on) when launch-at-login is enabled.
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            return Ok(EndpointListenStatus {
                enabled: false,
                address: None,
                require_key: true,
            });
        }
        Err(e) => {
            return Err(AppError::local(
                "io",
                format!("read {}: {e}", path.display()),
            ));
        }
    };
    let refuse =
        |why: &str| AppError::local("bad_request", format!("parse {}: {why}", path.display()));
    let parsed: EndpointConfigFile = toml::from_str(&text)
        .map_err(|e| refuse(&proxenos_ipc::config_error(&text, e.span(), e.message())))?;
    // proxd's own rule: absent means yes, and anything but a boolean stops its
    // next start.
    let require_key = match parsed.http_listen_require_key {
        None => true,
        Some(value) => value.as_bool().ok_or_else(|| {
            refuse("http_listen_require_key must be true or false (the value is not shown)")
        })?,
    };
    let configured = parsed.http_listen.filter(|s| !s.trim().is_empty());
    Ok(EndpointListenStatus {
        enabled: configured.is_some(),
        // A key that was pasted here is not shown. It is no error either: the
        // switch has to work, for it is what puts an address in its place.
        address: configured.filter(|s| !proxenos_ipc::shows_a_key(s)),
        require_key,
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

/// [`set_in_file`]'s twin for `http_listen_require_key`: `false` writes the
/// line and `true` removes it, because an older proxd refuses a file that
/// contains it.
fn set_require_key_in_file(path: &Path, require: bool) -> Result<(), AppError> {
    config_write::guarded_edit(path, None, |existing| {
        if require && existing.is_none() {
            return Ok(None);
        }
        let edited = edit_require_key(existing, require)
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
/// `<state_dir>/config.toml`. Other keys and comments are preserved, bar the one
/// behind a removed value; a leftover `http_listen` under `[mesh]` is removed
/// together with the comments above it, back to the key or header before. The
/// change applies on that daemon's next (re)start.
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

/// The one version that has builds with `http_listen_require_key` and builds
/// without it: the setting came between two version bumps, and the version is
/// all that a daemon says of itself. It can go after the next version.
const VERSION_WITH_AND_WITHOUT_THE_SETTING: &str = "0.31.1";

/// [`set_require_key_in_file`], but the line is not written for a daemon that
/// may not know it: one whose version is older than the app's, does not order,
/// or is [`VERSION_WITH_AND_WITHOUT_THE_SETTING`]. A proxd from before the
/// setting refuses a file that contains it, and would not start again.
fn set_require_key_for(
    state_dir: &Path,
    require: bool,
    app: &str,
    daemon: &str,
) -> Result<EndpointListenStatus, AppError> {
    if !require {
        let by_hand = "this daemon may not know this setting, and then it would not start again: \
                       if it already asks for a key, write http_listen_require_key = false into \
                       its config.toml yourself";
        let may_not_know = match write_guard(app, Some(daemon)) {
            _ if daemon.trim() == VERSION_WITH_AND_WITHOUT_THE_SETTING => Some(by_hand),
            Err(WriteRefusal::Unordered | WriteRefusal::Unknown) => Some(by_hand),
            Err(WriteRefusal::DaemonOlder) => Some(
                "this daemon may not know this setting, and then it would not start again: \
                 update the daemon first",
            ),
            Ok(()) | Err(WriteRefusal::AppOlder) => None,
        };
        if let Some(why) = may_not_know {
            return Err(AppError::local("bad_request", why));
        }
    }
    set_require_key_in_file(&state_dir.join("config.toml"), require)?;
    status_for(state_dir)
}

/// Turn the key check of the CONNECTED daemon's listener on or off, as
/// [`endpoint_listen_set`] does for the listener itself.
#[tauri::command]
pub async fn endpoint_require_key_set(
    state: tauri::State<'_, DaemonState>,
    require: bool,
) -> Result<EndpointListenStatus, AppError> {
    // One look at the session: the version is of the daemon whose file it is.
    let (state_dir, daemon) = {
        let slot = state.lock().await;
        let session = slot
            .as_ref()
            .ok_or_else(|| AppError::local("disconnected", "not connected to a daemon"))?;
        let version = session.daemon_version().to_string();
        (session.state_dir().to_path_buf(), version)
    };
    tauri::async_runtime::spawn_blocking(move || {
        set_require_key_for(&state_dir, require, &app_version(), &daemon)
    })
    .await
    .map_err(|e| AppError::local("io", format!("http_listen_require_key write task: {e}")))?
}

/// The edit behind [`set_require_key_in_file`], top level like
/// [`edit_http_listen`].
fn edit_require_key(existing: Option<&str>, require: bool) -> Result<String, String> {
    const KEY: &str = "http_listen_require_key";
    let mut doc = parse_document(existing)?;
    if require {
        config_write::remove_keeping_comments(&mut doc, KEY);
    } else {
        let item = toml_edit::value(false);
        match doc.get_mut(KEY) {
            Some(existing) => config_write::replace_keeping_decor(existing, item),
            None => {
                doc.insert(KEY, item);
            }
        }
    }
    Ok(with_header(existing, doc.to_string()))
}

fn parse_document(existing: Option<&str>) -> Result<DocumentMut, String> {
    let text = existing.unwrap_or("");
    text.parse().map_err(|e: toml_edit::TomlError| {
        let why = proxenos_ipc::config_error(text, e.span(), e.message());
        format!("parse: {why}")
    })
}

/// The key-scoped edit: set (`true`) or remove (`false`) the **top-level**
/// `http_listen` assignment. `None` input is the fresh-file
/// case (enable-only by the caller's early return) and gets the friendly
/// header. Refuses a malformed file rather than clobbering it.
///
/// Scoping through `DocumentMut`'s root table means the key can never land
/// inside `[mesh]` — the corruption the old line-strip-and-append idiom
/// produced (appended at EOF, a trailing table captured the key, and the
/// daemon's `deny_unknown_fields` parse refused startup). A file already
/// carrying that corruption is repaired here: `http_listen` under `[mesh]`
/// can only be the old bug's residue (`MeshFileConfig` has no such field),
/// so it is dropped on either toggle direction, with the comments above it.
fn edit_http_listen(existing: Option<&str>, enabled: bool) -> Result<String, String> {
    let mut doc = parse_document(existing)?;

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
        config_write::remove_keeping_comments(&mut doc, "http_listen");
    }

    Ok(with_header(existing, doc.to_string()))
}

/// Fresh file: prepend the header textually — a comment-only prefix parsed into
/// the document would render as TRAILING decor, after the inserted key.
fn with_header(existing: Option<&str>, body: String) -> String {
    match existing {
        None => format!("{FRESH_FILE_HEADER}{body}"),
        Some(_) => body,
    }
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

    /// Disabling removes only the top-level key; other keys' comments, other
    /// keys, and the `[mesh]` table round-trip byte-for-byte.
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

    /// The comments above a removed key stay in the file, at the top level: above
    /// its first header, or at its end. The one behind the value goes.
    #[test]
    fn the_comments_above_a_removed_key_stay_out_of_every_table() {
        let mine = "# top\n\n# log_level = \"debug\"\n";
        for (above, below, kept) in [
            ("", "", ""),
            ("\n", "a = 1\n", "a = 1\n"),
            (mine, "", "{mine}"),
            (mine, "# end\n", "{mine}# end\n"),
            ("# in\n  ", "# end", "# in\n# end"),
            ("# in\n\t", "[mesh]\n", "# in\n[mesh]\n"),
            (mine, "# a\na = 1\n", "# a\na = 1\n{mine}"),
            (mine, "a.b = 1\nc = 2\n", "a.b = 1\nc = 2\n{mine}"),
            (
                mine,
                "a = 1\n\n# m\n[mesh]\nb = 2\n",
                "a = 1\n{mine}\n# m\n[mesh]\nb = 2\n",
            ),
            (mine, "[z.y]\n\n[mesh]\n", "{mine}[z.y]\n\n[mesh]\n"),
            (mine, "[mesh.x]\n\n[mesh]\n", "{mine}[mesh.x]\n\n[mesh]\n"),
            (
                mine,
                "[[mesh.peers]]\n\n[z]\n",
                "{mine}[[mesh.peers]]\n\n[z]\n",
            ),
        ] {
            let kept = kept.replace("{mine}", mine);
            let port = format!("{above}http_listen = \"127.0.0.1:8645\" # goes\n{below}");
            assert_eq!(edit_http_listen(Some(&port), false).unwrap(), kept);
            let check = format!("{above}http_listen_require_key = false # goes\n{below}");
            assert_eq!(edit_require_key(Some(&check), true).unwrap(), kept);

            let on = edit_http_listen(Some(&kept), true).unwrap();
            let read: EndpointConfigFile = toml::from_str(&on).unwrap();
            assert_eq!(read.http_listen.as_deref(), Some(DEFAULT_HTTP_LISTEN));
            assert!(on.contains(above.trim()), "{on}");
        }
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

    /// The key check is on until the file says `false`; turning it back on
    /// removes the line, which an older proxd would refuse.
    #[test]
    fn the_key_switch_writes_false_and_removes_it_again() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.toml");
        assert!(status_for(dir.path()).unwrap().require_key);
        set_require_key_in_file(&path, true).unwrap();
        assert!(!path.exists(), "nothing to remove, nothing written");

        let mine = "http_listen = \"127.0.0.1:9999\" # mine\n\n[mesh]\nlisten_port = 7411\n";
        std::fs::write(&path, mine).unwrap();
        set_require_key_in_file(&path, false).unwrap();
        let off = status_for(dir.path()).unwrap();
        assert!(off.enabled && !off.require_key);
        let written: toml::Value =
            toml::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
        assert_eq!(written["http_listen_require_key"].as_bool(), Some(false));
        assert!(written["mesh"].get("http_listen_require_key").is_none());

        set_require_key_in_file(&path, true).unwrap();
        assert!(status_for(dir.path()).unwrap().require_key);
        assert_eq!(std::fs::read_to_string(&path).unwrap(), mine);
    }

    /// No error shows what the file holds, only the line's number: it can be a
    /// key, pasted into the wrong place.
    #[test]
    fn an_error_does_not_show_what_the_file_holds() {
        const KEY: &str = "pxk_0123456789abcdef";
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.toml");
        for (line, reads) in [
            (format!("http_listen_require_key = {KEY}"), false),
            (format!("log_level = {KEY}"), false),
            (format!("http_listen_require_key = \"{KEY}\""), true),
            (format!("http_listen_require_key = [\"{KEY}\"]"), true),
        ] {
            std::fs::write(&path, format!("# one\n{line}\n")).unwrap();
            let mut errors = vec![status_for(dir.path()).unwrap_err()];
            if !reads {
                errors.push(set_in_file(&path, true).unwrap_err());
                errors.push(set_require_key_in_file(&path, false).unwrap_err());
                for error in &errors {
                    assert!(
                        format!("{error:?}").contains("line 2: "),
                        "{line}: {error:?}"
                    );
                }
            }
            for error in errors {
                assert!(!format!("{error:?}").contains("pxk_"), "{line}: {error:?}");
            }
        }
        // A write puts a wrong value right. The pane does not offer one then: it
        // shows the read's error, and its switch stays off.
        set_require_key_in_file(&path, false).unwrap();
        assert!(!status_for(dir.path()).unwrap().require_key);
    }

    /// A key that was pasted in place of the address is not shown, and the
    /// switch repairs the file: off and on again writes the default address.
    #[test]
    fn a_key_in_place_of_the_address_is_hidden_and_can_be_repaired() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.toml");
        for pasted in ["pxk_0123456789abcdef", "127.0.0.1:pxk_0123456789abcdef"] {
            std::fs::write(&path, format!("http_listen = \"{pasted}\"\n")).unwrap();
            let shown = status_for(dir.path()).unwrap();
            assert!(shown.enabled && shown.address.is_none(), "{shown:?}");

            set_in_file(&path, false).unwrap();
            assert!(!status_for(dir.path()).unwrap().enabled);
            set_in_file(&path, true).unwrap();
            let repaired = status_for(dir.path()).unwrap();
            assert_eq!(repaired.address.as_deref(), Some(DEFAULT_HTTP_LISTEN));
            assert!(!std::fs::read_to_string(&path).unwrap().contains("pxk_"));
        }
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

    /// A proxd from before the setting would not start with it, so the line is
    /// not written for an older version, nor for the one version that has builds
    /// of both kinds. Taking it out is always right.
    #[test]
    fn the_key_check_is_not_turned_off_for_a_daemon_that_may_not_know_it() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.toml");
        let line = "http_listen_require_key = false\n";
        let by_hand = "into its config.toml yourself";
        for (app, daemon, refused) in [
            ("0.32.0", "0.32.0", None),
            ("0.32.0", "0.33.0", None),
            ("0.32.0", "0.31.9", Some("update the daemon first")),
            ("0.32.0", "0.32.0-dev", Some(by_hand)),
            ("0.32.0", "", Some(by_hand)),
            ("0.31.1", "0.31.1", Some(by_hand)),
            ("0.31.0", "0.31.1", Some(by_hand)),
            ("0.31.1", "0.32.0", None),
        ] {
            let written = refused.is_none();
            std::fs::write(&path, "log_level = \"info\"\n").unwrap();
            let off = set_require_key_for(dir.path(), false, app, daemon);
            assert_eq!(off.is_ok(), written, "{app} {daemon}: {off:?}");
            if let (Err(error), Some(way_out)) = (&off, refused) {
                let said = format!("{error:?}");
                assert!(said.ends_with(&format!("{way_out}\" }}")), "{said}");
            }
            let text = std::fs::read_to_string(&path).unwrap();
            assert_eq!(text.contains(line), written, "{app} {daemon}: {text}");

            std::fs::write(&path, line).unwrap();
            let on = set_require_key_for(dir.path(), true, app, daemon);
            assert!(on.unwrap().require_key, "{app} {daemon}");
            assert!(!std::fs::read_to_string(&path).unwrap().contains(line));
        }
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
