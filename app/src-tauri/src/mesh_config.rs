// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! The `[mesh].relay_selection` file surface (byzantion/6.3, ADR 0021 d3;
//! the `future/0043` §2 selection UX) — the app's ONE config-write surface
//! beside the pre-existing top-level `http_listen` (endpoint.rs).
//!
//! The daemon gains nothing here: selection is launch-default policy by
//! design (`[mesh]` is file-only config, read once at startup into the
//! mesh supervisor), so the app edits the file and offers the restart
//! that applies it. Writes are KEY-SCOPED (`toml_edit`): every other key
//! and its comments keep what they say. The layout can change, for example:
//! `toml_edit` writes line ends as LF, except inside a multi-line string, and
//! puts the dotted keys of one table together. A file that fails to parse
//! refuses the write outright (surface the error, never clobber). The
//! all-authorized default is
//! key-ABSENT — restoring it REMOVES the key rather than enumerating the
//! ceiling, so the transparency default survives future ceremonies. The
//! comments above the key, back to the key or header before, and the one
//! behind its value go with it. A changed selection is written as a new
//! list: the comments inside the old one are lost.
//!
//! Both commands target the CONNECTED daemon's state dir (the session's
//! resolved dir, not `default_state_dir()` blindly) — the same daemon
//! whose tag-98 mesh-status the Fleet pane reads, so the pane's
//! configured-vs-running staged diff is coherent by construction.

use crate::config_write;
use crate::daemon::DaemonState;
use crate::types::{AppError, FleetSelectionStatus};
use std::path::{Path, PathBuf};
use toml_edit::DocumentMut;

/// The parsed truth of the one key this surface owns.
#[derive(Debug)]
struct FileSelection {
    /// Whether a `[mesh]` table exists (mesh configured in this file).
    mesh_present: bool,
    /// `None` = key absent = all-authorized; `Some(vec![])` = the
    /// explicit opt-out; names = the narrowed selection — the daemon's
    /// exact three-state read (`MeshFileConfig::relay_selection`).
    selection: Option<Vec<String>>,
}

/// Read `[mesh].relay_selection` out of a config.toml text. `Err` is the
/// malformed-file surface: a TOML parse failure, a non-table `mesh`, or a
/// `relay_selection` that isn't an array of strings.
fn read_selection(text: &str) -> Result<FileSelection, String> {
    let doc: DocumentMut = text.parse().map_err(|e: toml_edit::TomlError| {
        let why = proxenos_ipc::config_error(text, e.span(), e.message());
        format!("TOML parse failed: {why}")
    })?;
    let Some(mesh_item) = doc.get("mesh") else {
        return Ok(FileSelection {
            mesh_present: false,
            selection: None,
        });
    };
    let Some(mesh) = mesh_item.as_table_like() else {
        return Err("`mesh` is not a table".to_string());
    };
    let selection = match mesh.get("relay_selection") {
        None => None,
        Some(item) => {
            let arr = item
                .as_array()
                .ok_or_else(|| "`[mesh].relay_selection` is not an array of strings".to_string())?;
            let mut names = Vec::with_capacity(arr.len());
            for v in arr.iter() {
                names.push(
                    v.as_str()
                        .ok_or_else(|| {
                            "`[mesh].relay_selection` is not an array of strings".to_string()
                        })?
                        .to_string(),
                );
            }
            Some(names)
        }
    };
    Ok(FileSelection {
        mesh_present: true,
        selection,
    })
}

/// The key-scoped edit: set the array (`Some`) or REMOVE the key (`None` —
/// the all-authorized default is key-ABSENT, never an enumerated array),
/// with the comments above it and the one behind its value.
/// Refuses a malformed file and an absent `[mesh]` table (mesh-off is not
/// this surface's business to change); every other key keeps what it says,
/// though the file's layout can change (the module doc says how).
//
// future/0045 (A′, the recorded upgrade): a capability-gated RPC telling
// the daemon to re-read this key and reconcile live — the file stays the
// single source of truth either way; this write's restart honesty
// collapses to an "apply now" affordance. Triggers: the multi-seat/org
// era, demonstrated restart pain. Needs its own ADR — never build it
// from here.
fn edit_relay_selection(text: &str, selection: Option<&[String]>) -> Result<String, String> {
    // One parser for status truth and write refusal: whatever
    // read_selection calls malformed, the write refuses to touch.
    let current = read_selection(text)?;
    if !current.mesh_present {
        return Err(
            "config.toml has no [mesh] table — mesh isn't configured in this file".to_string(),
        );
    }
    let mut doc: DocumentMut = text.parse().expect("parsed clean by read_selection");
    let mesh = doc
        .get_mut("mesh")
        .and_then(|i| i.as_table_like_mut())
        .expect("mesh table checked by read_selection");
    match selection {
        None => {
            mesh.remove("relay_selection");
        }
        Some(names) => {
            let mut arr = toml_edit::Array::new();
            for n in names {
                arr.push(n.as_str());
            }
            let item = toml_edit::value(arr);
            match mesh.get_mut("relay_selection") {
                // Assign in place: the key and its decor (a preceding
                // comment) survive a replace, and the value keeps its own
                // decor (a same-line trailing comment).
                Some(existing) => config_write::replace_keeping_decor(existing, item),
                None => {
                    mesh.insert("relay_selection", item);
                }
            }
        }
    }
    Ok(doc.to_string())
}

/// Apply the edit to a config file on disk through the shared guarded
/// writer (config_write.rs): under the sidecar lock, the fresh file must
/// still be the revision the caller reviewed (`None` = no review to hold
/// it to), else code `conflict`. Refuses when the file is missing (mesh
/// was never configured here) or `edit_relay_selection` refuses; writes
/// only when the edit changed anything.
fn set_in_file(
    path: &Path,
    selection: Option<&[String]>,
    expected_revision: Option<&str>,
) -> Result<(), AppError> {
    let missing = || {
        AppError::local(
            "bad_request",
            format!(
                "no config.toml at {} — mesh isn't configured here",
                path.display()
            ),
        )
    };
    config_write::guarded_edit(path, expected_revision, |text| {
        let Some(text) = text else {
            return Err(missing());
        };
        let edited = edit_relay_selection(text, selection)
            .map_err(|e| AppError::local("bad_request", format!("{}: {e}", path.display())))?;
        Ok((edited != text).then_some(edited))
    })
}

/// The selection posture of `<state_dir>/config.toml`. A missing file is
/// the mesh-off case (`mesh_present: false`), not an error; a malformed
/// file surfaces as `parse_error` (the editor disables, writes refuse).
fn status_for(state_dir: &Path) -> Result<FleetSelectionStatus, AppError> {
    let path = state_dir.join("config.toml");
    let default_state_dir = proxenos_store::default_state_dir()
        .map(|d| d.as_path() == state_dir)
        .unwrap_or(false);
    let base = FleetSelectionStatus {
        config_path: path.display().to_string(),
        default_state_dir,
        mesh_present: false,
        selection: None,
        parse_error: None,
        revision: config_write::ABSENT_REVISION.to_string(),
    };
    let Some(text) = config_write::read_text(&path)? else {
        return Ok(base);
    };
    let base = FleetSelectionStatus {
        revision: config_write::revision_of(Some(text.as_bytes())),
        ..base
    };
    match read_selection(&text) {
        Ok(f) => Ok(FleetSelectionStatus {
            mesh_present: f.mesh_present,
            selection: f.selection,
            ..base
        }),
        Err(e) => Ok(FleetSelectionStatus {
            parse_error: Some(e),
            ..base
        }),
    }
}

/// The connected session's resolved state dir — the daemon this surface
/// edits (and whose root-pub the 6.4 composer fingerprints).
/// Disconnected is a refusal: the editor only renders connected, and
/// editing an unknown daemon's file would be a lie.
pub(crate) async fn connected_state_dir(
    state: &tauri::State<'_, DaemonState>,
) -> Result<PathBuf, AppError> {
    let slot = state.lock().await;
    let Some(session) = slot.as_ref() else {
        return Err(AppError::local("disconnected", "not connected to a daemon"));
    };
    Ok(session.state_dir().to_path_buf())
}

/// The `[mesh].relay_selection` posture of the CONNECTED daemon's
/// config.toml.
#[tauri::command]
pub async fn fleet_selection_status(
    state: tauri::State<'_, DaemonState>,
) -> Result<FleetSelectionStatus, AppError> {
    let state_dir = connected_state_dir(&state).await?;
    status_for(&state_dir)
}

/// Write the selection (`None` = remove the key = the all-authorized
/// default; `[]` = the explicit opt-out). Key-scoped (the module doc says
/// what a write keeps); refuses a malformed file or a missing `[mesh]`
/// table. Applies at the daemon's next restart.
///
/// Guarded (release-readiness T4 E): `expected_config_path` is the
/// `config_path` the caller's review was read from and `expected_revision`
/// its `revision`. A different connected config (the app reconnected to
/// another daemon) or a file changed since the review is code `conflict`
/// and writes nothing: the caller re-reads and reviews before retrying.
#[tauri::command]
pub async fn fleet_selection_set(
    state: tauri::State<'_, DaemonState>,
    selection: Option<Vec<String>>,
    expected_config_path: String,
    expected_revision: String,
) -> Result<FleetSelectionStatus, AppError> {
    let state_dir = connected_state_dir(&state).await?;
    let path = state_dir.join("config.toml");
    if path.display().to_string() != expected_config_path {
        return Err(AppError::local(
            "conflict",
            format!(
                "the app is now connected to the daemon at {}, not the one this change was made for",
                path.display()
            ),
        ));
    }
    // Blocking file work (the sidecar lock may wait up to its timeout), so
    // off the async runtime like the other blocking commands (launchd.rs).
    tauri::async_runtime::spawn_blocking(move || {
        set_in_file(&path, selection.as_deref(), Some(&expected_revision))?;
        status_for(&state_dir)
    })
    .await
    .map_err(|e| AppError::local("io", format!("relay selection write task: {e}")))?
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The canonical operator-tended file: comments, top-level keys, a
    /// multi-line array, an editor-unknown key, and a trailing sub-table
    /// — everything the writer must leave byte-identical.
    const FIXTURE: &str = r#"# Proxenos daemon launch defaults (hand-tended; the app edits one key).
http_listen = "127.0.0.1:8645"
log_level = "info"

[mesh]
root_pub_path = "mesh/root.pub"
# Bootstrap relays (epoch 0 only; the installed ceiling governs after).
relay_urls = [
    "https://fsn1.relay.proxenos.systems",
    "https://hel1.relay.proxenos.systems",
]
future_key = 1

[[mesh.coordinators]]
endpoint_id = "abc123"
"#;

    /// FIXTURE with a selection key present (between the [mesh] scalars
    /// and the sub-table), including a comment ABOVE the key that a
    /// replace must preserve.
    const FIXTURE_SELECTED: &str = r#"# Proxenos daemon launch defaults (hand-tended; the app edits one key).
http_listen = "127.0.0.1:8645"
log_level = "info"

[mesh]
root_pub_path = "mesh/root.pub"
# Bootstrap relays (epoch 0 only; the installed ceiling governs after).
relay_urls = [
    "https://fsn1.relay.proxenos.systems",
    "https://hel1.relay.proxenos.systems",
]
future_key = 1
# Selection beneath the ceiling — the app's one write.
relay_selection = ["fsn1", "hel1"]

[[mesh.coordinators]]
endpoint_id = "abc123"
"#;

    fn sel(names: &[&str]) -> Vec<String> {
        names.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn set_adds_the_key_and_touches_nothing_else() {
        let out = edit_relay_selection(FIXTURE, Some(&sel(&["fsn1"]))).unwrap();
        let expected = FIXTURE.replace(
            "future_key = 1\n",
            "future_key = 1\nrelay_selection = [\"fsn1\"]\n",
        );
        assert_eq!(out, expected);
    }

    #[test]
    fn replace_preserves_comments_layout_and_every_other_key() {
        let out = edit_relay_selection(FIXTURE_SELECTED, Some(&sel(&["fsn1"]))).unwrap();
        let expected = FIXTURE_SELECTED.replace(
            "relay_selection = [\"fsn1\", \"hel1\"]",
            "relay_selection = [\"fsn1\"]",
        );
        // The comment above the key + the multi-line relay_urls array +
        // the unknown key + the sub-table all survive byte-for-byte.
        assert_eq!(out, expected);
    }

    #[test]
    fn remove_restores_the_default_byte_for_byte() {
        let out = edit_relay_selection(FIXTURE_SELECTED, None).unwrap();
        let expected = FIXTURE_SELECTED.replace(
            "# Selection beneath the ceiling — the app's one write.\nrelay_selection = [\"fsn1\", \"hel1\"]\n",
            "",
        );
        assert_eq!(out, expected);
    }

    #[test]
    fn set_then_remove_round_trips_to_the_original_bytes() {
        let set = edit_relay_selection(FIXTURE, Some(&sel(&["fsn1", "hel1"]))).unwrap();
        let removed = edit_relay_selection(&set, None).unwrap();
        assert_eq!(removed, FIXTURE);
    }

    #[test]
    fn remove_when_absent_is_a_no_op() {
        let out = edit_relay_selection(FIXTURE, None).unwrap();
        assert_eq!(out, FIXTURE);
    }

    #[test]
    fn explicit_empty_is_the_opt_out_array() {
        let out = edit_relay_selection(FIXTURE, Some(&[])).unwrap();
        assert!(out.contains("relay_selection = []"));
        // And it reads back as Some([]) — never collapsed to absent.
        let read = read_selection(&out).unwrap();
        assert_eq!(read.selection, Some(vec![]));
    }

    #[test]
    fn missing_mesh_table_refuses_set() {
        let err = edit_relay_selection("http_listen = \"127.0.0.1:8645\"\n", Some(&sel(&["fsn1"])))
            .unwrap_err();
        assert!(err.contains("[mesh]"), "{err}");
        let err = edit_relay_selection("", None).unwrap_err();
        assert!(err.contains("[mesh]"), "{err}");
    }

    #[test]
    fn malformed_file_refuses_and_names_the_error() {
        let broken = "[mesh]\nrelay_selection = \"unclosed\n";
        let err = edit_relay_selection(broken, Some(&sel(&["fsn1"]))).unwrap_err();
        assert!(err.contains("TOML parse failed"), "{err}");
        assert!(read_selection(broken).is_err());
    }

    #[test]
    fn wrong_typed_key_refuses_read_and_write() {
        for bad in [
            "[mesh]\nrelay_selection = \"fsn1\"\n",
            "[mesh]\nrelay_selection = [1]\n",
        ] {
            let err = read_selection(bad).unwrap_err();
            assert!(err.contains("array of strings"), "{err}");
            // The write refuses too — never clobber a file we can't read.
            assert!(edit_relay_selection(bad, None).is_err());
        }
    }

    #[test]
    fn status_truth_table() {
        // Key absent = all-authorized.
        let read = read_selection("[mesh]\nroot_pub_path = \"x\"\n").unwrap();
        assert!(read.mesh_present);
        assert_eq!(read.selection, None);
        // Explicit empty = the opt-out posture.
        let read = read_selection("[mesh]\nrelay_selection = []\n").unwrap();
        assert_eq!(read.selection, Some(vec![]));
        // Partial selection, verbatim.
        let read = read_selection("[mesh]\nrelay_selection = [\"fsn1\"]\n").unwrap();
        assert_eq!(read.selection, Some(sel(&["fsn1"])));
        // Unknown names pass through verbatim — the ceiling join (and the
        // warning row) is the pane's job, mirroring the daemon's WARN.
        let read = read_selection("[mesh]\nrelay_selection = [\"ghost\"]\n").unwrap();
        assert_eq!(read.selection, Some(sel(&["ghost"])));
        // No [mesh] table = mesh-off.
        let read = read_selection("http_listen = \"x\"\n").unwrap();
        assert!(!read.mesh_present);
        assert_eq!(read.selection, None);
    }

    #[test]
    fn inline_mesh_table_works() {
        let text = "mesh = { root_pub_path = \"x\", relay_selection = [\"fsn1\"] }\n";
        let read = read_selection(text).unwrap();
        assert!(read.mesh_present);
        assert_eq!(read.selection, Some(sel(&["fsn1"])));
        let out = edit_relay_selection(text, None).unwrap();
        assert!(!out.contains("relay_selection"));
        assert!(out.contains("root_pub_path"));
    }

    #[test]
    fn set_in_file_round_trips_and_status_reads_it_back() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.toml");
        std::fs::write(&path, FIXTURE).unwrap();

        set_in_file(&path, Some(&sel(&["fsn1"])), None).unwrap();
        let status = status_for(dir.path()).unwrap();
        assert!(status.mesh_present);
        assert_eq!(status.selection, Some(sel(&["fsn1"])));
        assert_eq!(status.parse_error, None);
        // A tempdir is never the per-OS default state dir.
        assert!(!status.default_state_dir);

        // Restore the default: the key is removed, the file is the
        // original bytes again.
        set_in_file(&path, None, None).unwrap();
        assert_eq!(std::fs::read_to_string(&path).unwrap(), FIXTURE);
    }

    #[test]
    fn missing_file_is_mesh_off_for_status_and_a_refusal_for_set() {
        let dir = tempfile::tempdir().unwrap();
        let status = status_for(dir.path()).unwrap();
        assert!(!status.mesh_present);
        assert_eq!(status.selection, None);
        assert_eq!(status.parse_error, None);

        let err =
            set_in_file(&dir.path().join("config.toml"), Some(&sel(&["fsn1"])), None).unwrap_err();
        assert_eq!(err.code, "bad_request");
    }

    #[test]
    fn malformed_file_surfaces_as_parse_error_in_status() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.toml");
        std::fs::write(&path, "[mesh]\nrelay_selection = \"unclosed\n").unwrap();
        let status = status_for(dir.path()).unwrap();
        assert!(!status.mesh_present);
        assert!(status.parse_error.is_some());
        // And the write refuses — the file is never rewritten.
        let before = std::fs::read_to_string(&path).unwrap();
        assert!(set_in_file(&path, None, None).is_err());
        assert_eq!(std::fs::read_to_string(&path).unwrap(), before);
    }

    /// The PRD's "another config-key writer" sequence: the relay review is
    /// read, the app's `http_listen` writer lands, then the relay save. The
    /// save is a conflict (no blind overwrite); a re-read review saves and
    /// keeps the other key's write.
    #[test]
    fn another_key_writer_between_review_and_save_is_a_conflict() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.toml");
        std::fs::write(&path, FIXTURE).unwrap();
        let reviewed = status_for(dir.path()).unwrap();

        config_write::guarded_edit(&path, None, |t| {
            Ok(Some(t.unwrap().replace("127.0.0.1:8645", "127.0.0.1:9000")))
        })
        .unwrap();

        let err = set_in_file(&path, Some(&sel(&["fsn1"])), Some(&reviewed.revision)).unwrap_err();
        assert_eq!(err.code, "conflict");
        assert_eq!(status_for(dir.path()).unwrap().selection, None);

        let fresh = status_for(dir.path()).unwrap();
        assert_ne!(fresh.revision, reviewed.revision);
        set_in_file(&path, Some(&sel(&["fsn1"])), Some(&fresh.revision)).unwrap();
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(text.contains("http_listen = \"127.0.0.1:9000\""), "{text}");
        assert!(text.contains("relay_selection = [\"fsn1\"]"), "{text}");
    }

    /// Two app windows reviewed the same file; the second save must not
    /// overwrite the first one's newer selection unnoticed.
    #[test]
    fn a_second_window_cannot_overwrite_a_newer_selection() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.toml");
        std::fs::write(&path, FIXTURE_SELECTED).unwrap();
        let window_a = status_for(dir.path()).unwrap();
        let window_b = status_for(dir.path()).unwrap();
        set_in_file(&path, Some(&sel(&["fsn1"])), Some(&window_a.revision)).unwrap();
        let err = set_in_file(&path, None, Some(&window_b.revision)).unwrap_err();
        assert_eq!(err.code, "conflict");
        assert_eq!(
            status_for(dir.path()).unwrap().selection,
            Some(sel(&["fsn1"]))
        );
    }

    #[test]
    fn status_revision_is_the_file_bytes() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(
            status_for(dir.path()).unwrap().revision,
            config_write::ABSENT_REVISION
        );
        std::fs::write(dir.path().join("config.toml"), FIXTURE).unwrap();
        assert_eq!(
            status_for(dir.path()).unwrap().revision,
            config_write::revision_of(Some(FIXTURE.as_bytes()))
        );
    }

    /// The missing-file refusal leaves no sidecar behind.
    #[test]
    fn a_refused_save_with_no_file_leaves_no_lock() {
        let dir = tempfile::tempdir().unwrap();
        let err = set_in_file(&dir.path().join("config.toml"), None, None).unwrap_err();
        assert_eq!(err.code, "bad_request");
        assert!(!dir.path().join("config.toml.lock").exists());
    }

    /// A file reviewed and then removed is a conflict ("File changed"),
    /// never the missing-file refusal: the review is what changed.
    #[test]
    fn a_reviewed_file_that_vanished_is_a_conflict() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.toml");
        std::fs::write(&path, FIXTURE).unwrap();
        let reviewed = status_for(dir.path()).unwrap();
        std::fs::remove_file(&path).unwrap();
        let err = set_in_file(&path, None, Some(&reviewed.revision)).unwrap_err();
        assert_eq!(err.code, "conflict");
        // A review of no file still gets the refusal.
        let err = set_in_file(&path, None, Some(config_write::ABSENT_REVISION)).unwrap_err();
        assert_eq!(err.code, "bad_request");
        assert!(!dir.path().join("config.toml.lock").exists());
    }

    /// A same-line trailing comment on the value survives a replace.
    #[test]
    fn a_trailing_comment_on_relay_selection_survives() {
        let text = "[mesh]\nrelay_selection = [\"a\"] # mine\n";
        let out = edit_relay_selection(text, Some(&sel(&["b"]))).unwrap();
        assert_eq!(out, "[mesh]\nrelay_selection = [\"b\"] # mine\n");
    }
}
