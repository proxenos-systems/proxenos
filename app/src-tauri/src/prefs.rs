// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! App-local preferences (PRD ux.md §Data inventory): ONE JSON file in the
//! Tauri app-data dir, per OS account, holding three conveniences — the
//! Fleet pane's operator labels (0065, `device_uuid → label`), its
//! words/UUID toggle (D7), and the Sandboxes pane's remembered workspace
//! folder per recipe name (0141 A+).
//!
//! Disposable by design: none of it is a recipe field, a `config.toml` key,
//! a wire value or part of the ceremony compose preview, and losing it never
//! touches a harness home. The filename is an implementation choice, not a
//! compatibility promise.
//!
//! An unreadable file is surfaced, never silently replaced (operator ruling
//! 2026-10-13): the view reads empty and every write is refused until the
//! operator chooses Start fresh, which moves the file aside (nothing is
//! destroyed) and starts a new one. Writes are atomic (a temporary file in
//! the same directory, then a rename) and serialized by one lock.

use crate::types::{AppError, AppPrefsView};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use tauri::Manager;

const FILE: &str = "preferences.json";
const ASIDE: &str = "preferences.json.unreadable";

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Prefs {
    #[serde(default)]
    pub labels: BTreeMap<String, String>,
    #[serde(default)]
    pub show_uuids: bool,
    #[serde(default)]
    pub workspaces: BTreeMap<String, String>,
}

/// What a read found: the preferences, or why the file could not be read.
#[derive(Debug)]
pub(crate) enum Loaded {
    Ok(Prefs),
    Unreadable(String),
}

/// Serializes read-modify-write cycles (Tauri runs commands concurrently).
#[derive(Default)]
pub struct PrefsState(tokio::sync::Mutex<()>);

pub(crate) fn load(dir: &Path) -> Loaded {
    let path = dir.join(FILE);
    match std::fs::read(&path) {
        Ok(bytes) => match serde_json::from_slice::<Prefs>(&bytes) {
            Ok(p) => Loaded::Ok(p),
            Err(e) => Loaded::Unreadable(format!(
                "{} is not valid preferences JSON: {e}",
                path.display()
            )),
        },
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Loaded::Ok(Prefs::default()),
        Err(e) => Loaded::Unreadable(format!("{} cannot be read: {e}", path.display())),
    }
}

/// Write `prefs` atomically: a temporary sibling, then a rename over the file.
pub(crate) fn store(dir: &Path, prefs: &Prefs) -> Result<(), String> {
    std::fs::create_dir_all(dir)
        .map_err(|e| format!("{} cannot be created: {e}", dir.display()))?;
    let tmp = dir.join(format!("{FILE}.tmp"));
    let bytes = serde_json::to_vec_pretty(prefs).map_err(|e| e.to_string())?;
    std::fs::write(&tmp, bytes).map_err(|e| format!("{} cannot be written: {e}", tmp.display()))?;
    std::fs::rename(&tmp, dir.join(FILE))
        .map_err(|e| format!("{} cannot be replaced: {e}", dir.join(FILE).display()))
}

/// Move an unreadable file aside (never deleting it, nor an earlier
/// set-aside copy) and start an empty one. Returns the set-aside path. A
/// file that reads is left alone: the Fleet and Sandboxes panes each offer
/// Start fresh from their own earlier read, and a click on a stale offer
/// (the other pane already started fresh and new labels were saved) must
/// not set the good file aside.
pub(crate) fn start_fresh(dir: &Path) -> Result<Option<PathBuf>, String> {
    let path = dir.join(FILE);
    if matches!(load(dir), Loaded::Ok(_)) {
        return Ok(None);
    }
    let aside = if path.exists() {
        let mut aside = dir.join(ASIDE);
        let mut n = 1;
        while aside.exists() {
            aside = dir.join(format!("{ASIDE}.{n}"));
            n += 1;
        }
        std::fs::rename(&path, &aside)
            .map_err(|e| format!("{} cannot be moved aside: {e}", path.display()))?;
        Some(aside)
    } else {
        None
    };
    store(dir, &Prefs::default())?;
    Ok(aside)
}

/// Apply `change` to readable preferences and store them; an unreadable file
/// refuses the write (the operator decides with Start fresh).
pub(crate) fn update(dir: &Path, change: impl FnOnce(&mut Prefs)) -> Result<Prefs, String> {
    let mut prefs = match load(dir) {
        Loaded::Ok(p) => p,
        Loaded::Unreadable(why) => {
            return Err(format!(
                "{why}. Nothing was saved; choose Start fresh to replace it."
            ));
        }
    };
    change(&mut prefs);
    store(dir, &prefs)?;
    Ok(prefs)
}

fn view(loaded: Loaded) -> AppPrefsView {
    match loaded {
        Loaded::Ok(p) => AppPrefsView {
            labels: p.labels,
            show_uuids: p.show_uuids,
            workspaces: p.workspaces,
            unreadable: None,
        },
        Loaded::Unreadable(why) => AppPrefsView {
            labels: BTreeMap::new(),
            show_uuids: false,
            workspaces: BTreeMap::new(),
            unreadable: Some(why),
        },
    }
}

pub(crate) fn dir_of(app: &tauri::AppHandle) -> Result<PathBuf, AppError> {
    app.path()
        .app_data_dir()
        .map_err(|e| AppError::local("io", format!("resolve the app data folder: {e}")))
}

fn io(msg: String) -> AppError {
    AppError::local("io", msg)
}

#[tauri::command]
pub async fn prefs_get(
    app: tauri::AppHandle,
    state: tauri::State<'_, PrefsState>,
) -> Result<AppPrefsView, AppError> {
    let dir = dir_of(&app)?;
    let _held = state.0.lock().await;
    Ok(view(load(&dir)))
}

/// The one write path: resolve the folder, take the lock, apply `change` to
/// readable preferences, and return the new view.
async fn apply(
    app: &tauri::AppHandle,
    state: &tauri::State<'_, PrefsState>,
    change: impl FnOnce(&mut Prefs),
) -> Result<AppPrefsView, AppError> {
    let dir = dir_of(app)?;
    let _held = state.0.lock().await;
    update(&dir, change)
        .map(|p| view(Loaded::Ok(p)))
        .map_err(io)
}

/// Set (non-empty after trimming) or clear one seat's display label.
#[tauri::command]
pub async fn prefs_set_label(
    app: tauri::AppHandle,
    state: tauri::State<'_, PrefsState>,
    device_uuid: String,
    label: Option<String>,
) -> Result<AppPrefsView, AppError> {
    let label = label
        .map(|l| l.trim().to_string())
        .filter(|l| !l.is_empty());
    apply(&app, &state, |p| match label {
        Some(l) => {
            p.labels.insert(device_uuid, l);
        }
        None => {
            p.labels.remove(&device_uuid);
        }
    })
    .await
}

#[tauri::command]
pub async fn prefs_set_show_uuids(
    app: tauri::AppHandle,
    state: tauri::State<'_, PrefsState>,
    show: bool,
) -> Result<AppPrefsView, AppError> {
    apply(&app, &state, |p| p.show_uuids = show).await
}

/// Remember (or forget) the workspace folder for a recipe, by its stable id
/// (release-readiness T13: an edit keeps the id, so the memory survives a
/// rename; an entry from before ids is simply never looked up).
#[tauri::command]
pub async fn prefs_set_workspace(
    app: tauri::AppHandle,
    state: tauri::State<'_, PrefsState>,
    recipe_id: String,
    path: Option<String>,
) -> Result<AppPrefsView, AppError> {
    apply(&app, &state, |p| match path {
        Some(path) => {
            p.workspaces.insert(recipe_id, path);
        }
        None => {
            p.workspaces.remove(&recipe_id);
        }
    })
    .await
}

/// The operator's Start fresh: move the unreadable file aside and begin again.
#[tauri::command]
pub async fn prefs_start_fresh(
    app: tauri::AppHandle,
    state: tauri::State<'_, PrefsState>,
) -> Result<AppPrefsView, AppError> {
    let dir = dir_of(&app)?;
    let _held = state.0.lock().await;
    start_fresh(&dir).map_err(io)?;
    Ok(view(load(&dir)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_missing_file_reads_empty_and_writes_round_trip() {
        let dir = tempfile::tempdir().unwrap();
        assert!(matches!(load(dir.path()), Loaded::Ok(p) if p == Prefs::default()));
        update(dir.path(), |p| {
            p.labels.insert("u-1".into(), "dev seat".into());
            p.show_uuids = true;
            p.workspaces.insert("claude-code".into(), "/code/x".into());
        })
        .unwrap();
        let Loaded::Ok(p) = load(dir.path()) else {
            panic!("unreadable")
        };
        assert_eq!(p.labels["u-1"], "dev seat");
        assert!(p.show_uuids);
        assert_eq!(p.workspaces["claude-code"], "/code/x");
        assert!(
            !dir.path().join("preferences.json.tmp").exists(),
            "renamed into place"
        );
    }

    #[test]
    fn an_unreadable_file_refuses_writes_and_is_never_overwritten() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join(FILE), b"{ not json").unwrap();
        assert!(matches!(load(dir.path()), Loaded::Unreadable(_)));
        let err = update(dir.path(), |p| p.show_uuids = true).unwrap_err();
        assert!(err.contains("Start fresh"), "{err}");
        assert_eq!(std::fs::read(dir.path().join(FILE)).unwrap(), b"{ not json");
    }

    #[test]
    fn start_fresh_moves_the_file_aside_and_keeps_earlier_copies() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join(FILE), b"first").unwrap();
        let aside = start_fresh(dir.path()).unwrap().unwrap();
        assert_eq!(aside, dir.path().join(ASIDE));
        assert_eq!(std::fs::read(&aside).unwrap(), b"first");
        std::fs::write(dir.path().join(FILE), b"second").unwrap();
        let aside2 = start_fresh(dir.path()).unwrap().unwrap();
        assert_eq!(aside2, dir.path().join(format!("{ASIDE}.1")));
        assert_eq!(std::fs::read(dir.path().join(ASIDE)).unwrap(), b"first");
        assert!(matches!(load(dir.path()), Loaded::Ok(p) if p == Prefs::default()));
    }

    #[test]
    fn start_fresh_leaves_a_readable_file_alone() {
        let dir = tempfile::tempdir().unwrap();
        update(dir.path(), |p| p.show_uuids = true).unwrap();
        assert_eq!(start_fresh(dir.path()).unwrap(), None);
        assert!(!dir.path().join(ASIDE).exists());
        assert!(matches!(load(dir.path()), Loaded::Ok(p) if p.show_uuids));
    }

    #[test]
    fn unknown_fields_and_missing_keys_still_read() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join(FILE), br#"{"show_uuids":true,"later":1}"#).unwrap();
        let Loaded::Ok(p) = load(dir.path()) else {
            panic!("unreadable")
        };
        assert!(p.show_uuids);
        assert!(p.labels.is_empty());
    }
}
