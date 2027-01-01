// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! The ONE guarded writer behind the app's three sanctioned `config.toml` keys
//! (`[mesh].relay_selection` in mesh_config.rs, top-level `http_listen` and
//! `http_listen_require_key` in endpoint.rs) — release-readiness T4 E, PRD ux.md "E implementation
//! contract".
//!
//! Both doors used to `std::fs::write` the file in place: a second app
//! process (or the other key's writer) could read, then lose an update
//! written between its read and its write, and an interrupted write could
//! leave the daemon a truncated config. Here every write:
//!
//! 1. takes an exclusive lock on a SIDECAR file, `config.toml.lock`, beside
//!    the config. Never the config's own inode: the write below replaces
//!    that inode, so a lock on it would not exclude a writer that opened the
//!    new file. It sits beside the resolved file when the config is a
//!    link, so writers through two links share it. The sidecar is created
//!    once, holds no bytes and is never
//!    replaced or removed (removing it under contenders would let two
//!    writers lock two different files). It is a known state-dir artefact
//!    (PRD ux.md §Data inventory, as built 2026-10-13); a missing-file no-op
//!    or refusal decides before the lock and creates nothing. Under the
//!    lock, temp files an interrupted writer left behind are removed;
//! 2. re-reads the file under the lock and, when the caller names one,
//!    compares its revision with the revision the caller's review was built
//!    on (a mismatch is the app-local code `conflict`, file untouched);
//! 3. applies the caller's key-scoped edit to the fresh text;
//! 4. writes a temp file in the same directory, synced, and renames it over
//!    the target, so a reader sees the old bytes or the new bytes, never a
//!    prefix. On unix the original's permission bits carry over; its owner
//!    and group, and on Windows its ACLs, cannot be kept without
//!    privileges, so the new file takes the writer's.
//!
//! Cooperating writers are the app's own processes. A hand edit or an older
//! app build takes no lock; its change is caught by the revision check when
//! it lands before our re-read, and otherwise shows on the next read (the
//! PRD puts noncooperating writers outside this contract). No revision
//! journal is kept: the revision is a hash of the bytes on disk.

use crate::types::AppError;
use sha2::Digest;
use std::fs::{File, OpenOptions, TryLockError};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};
use toml_edit::visit_mut::{VisitMut, visit_table_like_mut, visit_table_mut};

/// The revision of a config file that does not exist.
pub(crate) const ABSENT_REVISION: &str = "absent";

/// How long a writer waits for another app process's write to finish. A
/// holder keeps the lock for one read, one edit and one rename, so a wait
/// this long means a stuck process, not a busy one.
const LOCK_WAIT: Duration = Duration::from_secs(2);

/// The revision of a config file's bytes (`None` = no file): a hash, so two
/// reads agree exactly when the bytes do.
pub(crate) fn revision_of(bytes: Option<&[u8]>) -> String {
    match bytes {
        None => ABSENT_REVISION.to_string(),
        Some(b) => format!("sha256:{:x}", sha2::Sha256::digest(b)),
    }
}

/// Remove a top-level key and the comment behind its value. The comments above
/// it stay in the file, above its first table or at its end: the library alone
/// drops them, back to the key before or the top of the file. They stay out of
/// every table, where a commented-out setting would be another one.
pub(crate) fn remove_keeping_comments(doc: &mut toml_edit::DocumentMut, key: &str) {
    let above = doc.key(key).and_then(|k| k.leaf_decor().prefix()?.as_str());
    let above = above.unwrap_or_default();
    // Not the key's own indent: it would move to the line that comes next.
    let above = above.trim_end_matches([' ', '\t']).to_string();
    doc.remove(key);
    if above.trim().is_empty() {
        return;
    }
    let mut header = FirstHeader::default();
    visit_table_like_mut(&mut header, doc.as_table_mut());
    if header.at.is_some() {
        header.above = Some(above);
        visit_table_like_mut(&mut header, doc.as_table_mut());
    } else {
        let end = doc.trailing().as_str().unwrap_or_default();
        doc.set_trailing(format!("{above}{end}"));
    }
}

/// Finds the first header in the file, `[a]`, `[a.b]` or `[[a.b]]`; then, with a
/// text to put `above` it, puts it there.
#[derive(Default)]
struct FirstHeader {
    at: Option<isize>,
    above: Option<String>,
}

impl VisitMut for FirstHeader {
    fn visit_table_mut(&mut self, table: &mut toml_edit::Table) {
        let has_header = !table.is_implicit() && !table.is_dotted();
        if let Some(at) = table.position().filter(|_| has_header) {
            match &self.above {
                None => self.at = Some(self.at.map_or(at, |first| first.min(at))),
                Some(above) if self.at == Some(at) => {
                    let decor = table.decor_mut();
                    let own = decor.prefix().and_then(|p| p.as_str());
                    let text = format!("{above}{}", own.unwrap_or_default());
                    decor.set_prefix(text);
                }
                Some(_) => {}
            }
        }
        visit_table_mut(self, table);
    }
}

/// Replace a key's value in place, keeping the old value's decor (the
/// space before it and a same-line trailing comment). Comments inside the
/// old value are not kept. The sanctioned keys' edits use it.
pub(crate) fn replace_keeping_decor(existing: &mut toml_edit::Item, new: toml_edit::Item) {
    let decor = existing.as_value().map(|v| v.decor().clone());
    *existing = new;
    if let (Some(decor), Some(value)) = (decor, existing.as_value_mut()) {
        *value.decor_mut() = decor;
    }
}

/// Create `path` with `body` only if nothing is there yet, through the
/// guarded writer: the lock, the atomic rename (a crash never leaves an
/// empty or partial config), and the dangling-link refusal (never write at
/// the end of a link). An existing file, including one another writer
/// creates meanwhile, is left untouched. The launch-at-login doors
/// (launchd.rs / systemd.rs `ensure_default_config`) use it.
#[cfg_attr(windows, allow(dead_code))] // no launch-at-login door there yet
pub(crate) fn create_if_absent(path: &Path, body: &str) -> Result<(), AppError> {
    // An existing file (followed through a link) is a plain no-op, decided
    // without the lock: enabling launch-at-login never depends on creating a
    // sidecar beside it (a read-only link target), reading it, or another
    // writer's lock. A dangling link fails this check and reaches the
    // guarded refusal; an absent file takes the locked, atomic create.
    if std::fs::metadata(path).is_ok() {
        return Ok(());
    }
    guarded_edit(path, None, |existing| {
        Ok(existing.is_none().then(|| body.to_string()))
    })
}

/// A path as error text shows it: without Windows' `\\?\` verbatim prefix,
/// which `canonicalize` adds. Display only; the paths used stay verbatim.
fn shown(path: &Path) -> String {
    let s = path.display().to_string();
    if let Some(rest) = s.strip_prefix(r"\\?\UNC\") {
        return format!(r"\\{rest}");
    }
    s.strip_prefix(r"\\?\").map(str::to_owned).unwrap_or(s)
}

/// Whether `path` names nothing at all (not even a symlink): the guarded
/// writer's pre-lock peek.
fn is_absent(path: &Path) -> bool {
    matches!(std::fs::symlink_metadata(path), Err(e) if e.kind() == std::io::ErrorKind::NotFound)
}

/// Read a config file's text; `None` = no file.
pub(crate) fn read_text(path: &Path) -> Result<Option<String>, AppError> {
    match std::fs::read_to_string(path) {
        Ok(t) => Ok(Some(t)),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(AppError::local(
            "io",
            format!("read {}: {e}", path.display()),
        )),
    }
}

/// The conflict refusal: the file is not the one the caller reviewed.
pub(crate) fn conflict(path: &Path) -> AppError {
    AppError::local(
        "conflict",
        format!(
            "{} changed after it was read; review the current file before saving",
            path.display()
        ),
    )
}

/// Lock, re-read, check `expected_revision` (when `Some`), apply `edit`, and
/// atomically replace the file. `edit` receives the fresh text (`None` = no
/// file) and returns `Ok(None)` for no change (nothing is written) or the new
/// text.
pub(crate) fn guarded_edit(
    path: &Path,
    expected_revision: Option<&str>,
    edit: impl Fn(Option<&str>) -> Result<Option<String>, AppError>,
) -> Result<(), AppError> {
    guarded_edit_waiting(path, expected_revision, LOCK_WAIT, edit)
}

fn guarded_edit_waiting(
    path: &Path,
    expected_revision: Option<&str>,
    wait: Duration,
    edit: impl Fn(Option<&str>) -> Result<Option<String>, AppError>,
) -> Result<(), AppError> {
    // A missing file is decided before the lock, so a no-op or a refusal
    // creates nothing (no directory, no sidecar). A caller that reviewed a
    // real file is told the file changed; otherwise the caller's own edit
    // decides, and is asked again under the lock if it would write.
    if is_absent(path) {
        if let Some(expected) = expected_revision
            && expected != ABSENT_REVISION
        {
            return Err(conflict(path));
        }
        if edit(None)?.is_none() {
            return Ok(());
        }
    }
    // One resolution for the lock, the sweep and the write.
    let target = resolve_target(path)?;
    let _lock = lock_sidecar(&target, wait)?;
    sweep_abandoned_temps(&target);
    let current = read_text(&target)?;
    if let Some(expected) = expected_revision
        && revision_of(current.as_deref().map(str::as_bytes)) != expected
    {
        return Err(conflict(path));
    }
    let Some(next) = edit(current.as_deref())? else {
        return Ok(());
    };
    replace_atomically(&target, &next)
}

/// The file a guarded write locks beside, sweeps beside and replaces,
/// resolved ONCE per write. A link is followed to its file (a link whose
/// file is missing is refused: never replace the link, never create a file
/// at its end). Otherwise the PARENT is resolved and the name joined, so
/// the location never depends on whether the file exists yet: every writer
/// of one config, through any link in its directory path, meets the same
/// sidecar.
fn resolve_target(path: &Path) -> Result<PathBuf, AppError> {
    let io = |what: &str, e: std::io::Error| {
        AppError::local("io", format!("{what} {}: {e}", path.display()))
    };
    match std::fs::symlink_metadata(path) {
        Ok(m) if m.file_type().is_symlink() => match std::fs::canonicalize(path) {
            Ok(p) => Ok(p),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Err(AppError::local(
                "io",
                format!(
                    "{} is a link to a missing file; create the file or remove the link",
                    path.display()
                ),
            )),
            Err(e) => Err(io("resolve", e)),
        },
        Ok(_) => resolve_in_parent(path).map_err(|e| io("resolve", e)),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            if let Some(parent) = path.parent() {
                std::fs::create_dir_all(parent).map_err(|e| io("create the directory of", e))?;
            }
            resolve_in_parent(path).map_err(|e| io("resolve", e))
        }
        Err(e) => Err(io("read", e)),
    }
}

/// `path`'s resolved directory joined with its own file name.
fn resolve_in_parent(path: &Path) -> std::io::Result<PathBuf> {
    let parent = match path.parent() {
        Some(p) if !p.as_os_str().is_empty() => p,
        _ => Path::new("."),
    };
    let name = path.file_name().unwrap_or_default();
    Ok(std::fs::canonicalize(parent)?.join(name))
}

/// Remove the temp files an interrupted writer left beside the config.
/// Only called under the lock, so no cooperating writer owns one. Deletes
/// ONLY a regular file (by `symlink_metadata`, never through a link) in the
/// directory `replace_atomically` writes its temp files to, no recursion,
/// whose name is exactly that function's shape (`is_writer_temp_name`).
/// Best effort: a leftover is harmless bytes, never read as the config.
fn sweep_abandoned_temps(target: &Path) {
    let (Some(dir), Some(name)) = (target.parent(), target.file_name()) else {
        return;
    };
    let Some(name) = name.to_str() else {
        return;
    };
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let candidate = entry.path();
        let Some(file) = candidate.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        if !is_writer_temp_name(file, name) {
            continue;
        }
        let is_regular =
            std::fs::symlink_metadata(&candidate).is_ok_and(|m| m.file_type().is_file());
        if is_regular {
            let _ = std::fs::remove_file(&candidate);
        }
    }
}

/// Whether `file` is exactly a temp name `replace_atomically` gives the
/// config `config_name`: `.<config_name>.<pid>.<nanos>.tmp`, both numbers
/// ASCII digits. Never the config itself or its `.lock`.
fn is_writer_temp_name(file: &str, config_name: &str) -> bool {
    let Some(rest) = file
        .strip_prefix('.')
        .and_then(|r| r.strip_prefix(config_name))
        .and_then(|r| r.strip_prefix('.'))
        .and_then(|r| r.strip_suffix(".tmp"))
    else {
        return false;
    };
    let mut parts = rest.split('.');
    let digits =
        |p: Option<&str>| p.is_some_and(|p| !p.is_empty() && p.bytes().all(|b| b.is_ascii_digit()));
    digits(parts.next()) && digits(parts.next()) && parts.next().is_none()
}

/// The sidecar lock (`<config>.lock`), held until the returned file drops.
/// `target` is the RESOLVED config (`resolve_target`), where the temp files
/// are written and swept: every writer of one file shares one lock.
fn lock_sidecar(target: &Path, wait: Duration) -> Result<File, AppError> {
    let mut name = target.file_name().unwrap_or_default().to_os_string();
    name.push(".lock");
    let lock_path = target.with_file_name(name);
    if let Some(parent) = lock_path.parent() {
        std::fs::create_dir_all(parent)
            .map_err(|e| AppError::local("io", format!("create {}: {e}", shown(parent))))?;
    }
    let file = OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(&lock_path)
        .map_err(|e| AppError::local("io", format!("open {}: {e}", shown(&lock_path))))?;
    let deadline = Instant::now() + wait;
    loop {
        match file.try_lock() {
            Ok(()) => return Ok(file),
            Err(TryLockError::WouldBlock) if Instant::now() < deadline => {
                std::thread::sleep(Duration::from_millis(20));
            }
            Err(TryLockError::WouldBlock) => {
                return Err(AppError::local(
                    "io",
                    format!(
                        "another app process is still writing {}; try again",
                        shown(target)
                    ),
                ));
            }
            Err(TryLockError::Error(e)) => {
                return Err(AppError::local(
                    "io",
                    format!("lock {}: {e}", shown(&lock_path)),
                ));
            }
        }
    }
}

/// Write `text` to a same-directory temp file and rename it over `target`
/// (the resolved config, `resolve_target`): a symlinked config stays a link
/// and its file gets the new bytes; the original's permissions carry over.
fn replace_atomically(target: &Path, text: &str) -> Result<(), AppError> {
    let dir = target.parent().unwrap_or(Path::new("."));
    std::fs::create_dir_all(dir)
        .map_err(|e| AppError::local("io", format!("create {}: {e}", shown(dir))))?;
    let permissions = std::fs::metadata(target).ok().map(|m| m.permissions());
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let mut tmp_name = std::ffi::OsString::from(".");
    tmp_name.push(target.file_name().unwrap_or_default());
    tmp_name.push(format!(".{}.{stamp}.tmp", std::process::id()));
    let tmp = dir.join(tmp_name);

    let written = (|| -> std::io::Result<()> {
        let mut opts = OpenOptions::new();
        opts.write(true).create_new(true);
        // Create the temp file with the original's mode, so a 0600 config's
        // new bytes are never readable more widely before the copy below.
        #[cfg(unix)]
        if let Some(p) = &permissions {
            use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
            opts.mode(p.mode());
        }
        let mut f = opts.open(&tmp)?;
        f.write_all(text.as_bytes())?;
        if let Some(p) = &permissions {
            f.set_permissions(p.clone())?;
        }
        f.sync_all()?;
        drop(f);
        std::fs::rename(&tmp, target)
    })();
    if let Err(e) = written {
        // Our own temp file; the target is untouched.
        let _ = std::fs::remove_file(&tmp);
        return Err(AppError::local(
            "io",
            format!("write {}: {e}", shown(target)),
        ));
    }
    // Make the rename itself durable where the platform allows a directory
    // handle (best effort: the bytes are already whole either way).
    #[cfg(unix)]
    if let Ok(d) = File::open(dir) {
        let _ = d.sync_all();
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{Arc, Barrier};

    fn set(text: &str) -> impl Fn(Option<&str>) -> Result<Option<String>, AppError> + '_ {
        move |_| Ok(Some(text.to_string()))
    }

    #[test]
    fn revision_tracks_bytes_and_absence() {
        assert_eq!(revision_of(None), ABSENT_REVISION);
        assert_eq!(revision_of(Some(b"a")), revision_of(Some(b"a")));
        assert_ne!(revision_of(Some(b"a")), revision_of(Some(b"b")));
        // An empty file is a file, not an absent one.
        assert_ne!(revision_of(Some(b"")), ABSENT_REVISION);
    }

    #[test]
    fn a_stale_revision_is_a_conflict_and_leaves_the_file_alone() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.toml");
        std::fs::write(&path, "one\n").unwrap();
        let reviewed = revision_of(Some(b"one\n"));
        // Another writer lands between the review and the save.
        std::fs::write(&path, "two\n").unwrap();
        let err = guarded_edit(&path, Some(&reviewed), set("three\n")).unwrap_err();
        assert_eq!(err.code, "conflict");
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "two\n");
    }

    #[test]
    fn the_reviewed_revision_writes() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.toml");
        std::fs::write(&path, "one\n").unwrap();
        let reviewed = revision_of(Some(b"one\n"));
        guarded_edit(&path, Some(&reviewed), set("two\n")).unwrap();
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "two\n");
        // A review of a missing file expects it still missing.
        let missing = dir.path().join("other.toml");
        let err = guarded_edit(&path, Some(ABSENT_REVISION), set("x")).unwrap_err();
        assert_eq!(err.code, "conflict");
        guarded_edit(&missing, Some(ABSENT_REVISION), set("x\n")).unwrap();
        assert_eq!(std::fs::read_to_string(&missing).unwrap(), "x\n");
    }

    #[test]
    fn the_edit_sees_the_fresh_text_under_the_lock() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.toml");
        std::fs::write(&path, "fresh\n").unwrap();
        guarded_edit(&path, None, |t| {
            assert_eq!(t, Some("fresh\n"));
            Ok(Some(format!("{}more\n", t.unwrap())))
        })
        .unwrap();
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "fresh\nmore\n");
    }

    #[test]
    fn a_refused_or_empty_edit_writes_nothing() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.toml");
        std::fs::write(&path, "keep\n").unwrap();
        let before = std::fs::metadata(&path).unwrap().modified().unwrap();
        guarded_edit(&path, None, |_| Ok(None)).unwrap();
        let err =
            guarded_edit(&path, None, |_| Err(AppError::local("bad_request", "no"))).unwrap_err();
        assert_eq!(err.code, "bad_request");
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "keep\n");
        assert_eq!(
            std::fs::metadata(&path).unwrap().modified().unwrap(),
            before
        );
        // No temp file is left beside it.
        let names: Vec<_> = std::fs::read_dir(dir.path())
            .unwrap()
            .map(|e| e.unwrap().file_name().into_string().unwrap())
            .collect();
        assert!(names.iter().all(|n| !n.ends_with(".tmp")), "{names:?}");
    }

    /// Writers that each reviewed the same revision: exactly one may land;
    /// every other one sees the conflict, so no update is silently lost.
    #[test]
    fn racing_writers_on_one_revision_land_exactly_once() {
        let dir = tempfile::tempdir().unwrap();
        let path = Arc::new(dir.path().join("config.toml"));
        std::fs::write(&*path, "base\n").unwrap();
        let reviewed = Arc::new(revision_of(Some(b"base\n")));
        const WRITERS: usize = 8;
        let barrier = Arc::new(Barrier::new(WRITERS));
        let handles: Vec<_> = (0..WRITERS)
            .map(|i| {
                let (path, reviewed, barrier) = (path.clone(), reviewed.clone(), barrier.clone());
                std::thread::spawn(move || {
                    barrier.wait();
                    guarded_edit(&path, Some(&reviewed), |t| {
                        // Widen the read-to-replace window so an unlocked
                        // writer would interleave.
                        std::thread::sleep(Duration::from_millis(30));
                        Ok(Some(format!("{}writer {i}\n", t.unwrap())))
                    })
                })
            })
            .collect();
        let results: Vec<_> = handles.into_iter().map(|h| h.join().unwrap()).collect();
        let ok = results.iter().filter(|r| r.is_ok()).count();
        assert_eq!(ok, 1, "{results:?}");
        assert!(
            results
                .iter()
                .filter_map(|r| r.as_ref().err())
                .all(|e| e.code == "conflict")
        );
        let text = std::fs::read_to_string(&*path).unwrap();
        assert_eq!(text.lines().count(), 2, "{text}");
    }

    /// A held lock (another app process mid-write) waits, then refuses —
    /// never writes around it.
    #[test]
    fn a_held_lock_refuses_after_the_wait() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.toml");
        std::fs::write(&path, "held\n").unwrap();
        let holder = lock_sidecar(&path, LOCK_WAIT).unwrap();
        let err =
            guarded_edit_waiting(&path, None, Duration::from_millis(100), set("x\n")).unwrap_err();
        assert_eq!(err.code, "io");
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "held\n");
        drop(holder);
        guarded_edit_waiting(&path, None, Duration::from_millis(100), set("x\n")).unwrap();
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "x\n");
    }

    /// A temp file an interrupted writer left behind is removed by the next
    /// guarded write; other files beside the config are left alone.
    #[test]
    fn abandoned_temp_files_are_swept_under_the_lock() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.toml");
        std::fs::write(&path, "a\n").unwrap();
        let stray = dir.path().join(".config.toml.4242.1.tmp");
        std::fs::write(&stray, "half").unwrap();
        let other = dir.path().join("notes.tmp");
        std::fs::write(&other, "keep").unwrap();
        // Close to the shape, but not this writer's: left alone.
        let near = dir.path().join(".config.toml.backup.tmp");
        std::fs::write(&near, "keep").unwrap();
        guarded_edit(&path, None, set("b\n")).unwrap();
        assert!(!stray.exists());
        assert!(other.exists());
        assert!(near.exists());
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "b\n");
    }

    #[test]
    fn only_the_writers_exact_temp_shape_matches() {
        let n = "config.toml";
        assert!(is_writer_temp_name(".config.toml.4242.17.tmp", n));
        for no in [
            "config.toml",
            "config.toml.lock",
            ".config.toml.lock",
            ".config.toml.tmp",
            ".config.toml.4242.tmp",
            ".config.toml.42a.17.tmp",
            ".config.toml.4242.17.18.tmp",
            ".config.toml.4242..tmp",
            ".config.toml.4242.17.tmp.bak",
            ".other.toml.4242.17.tmp",
            "config.toml.4242.17.tmp",
        ] {
            assert!(!is_writer_temp_name(no, n), "{no}");
        }
    }

    /// A link named like a temp file is never deleted (nor what it points
    /// at); neither is a directory, nor anything in a subdirectory.
    #[cfg(unix)]
    #[test]
    fn the_sweep_never_removes_a_link_or_a_directory() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.toml");
        std::fs::write(&path, "a\n").unwrap();
        let precious = dir.path().join("precious");
        std::fs::write(&precious, "keep").unwrap();
        let link = dir.path().join(".config.toml.1.2.tmp");
        std::os::unix::fs::symlink(&precious, &link).unwrap();
        let subdir = dir.path().join(".config.toml.3.4.tmp");
        std::fs::create_dir(&subdir).unwrap();
        let nested = dir.path().join("sub");
        std::fs::create_dir(&nested).unwrap();
        let deep = nested.join(".config.toml.5.6.tmp");
        std::fs::write(&deep, "x").unwrap();
        guarded_edit(&path, None, set("b\n")).unwrap();
        assert!(std::fs::symlink_metadata(&link).is_ok());
        assert!(precious.exists());
        assert!(subdir.is_dir());
        assert!(deep.exists());
        assert!(dir.path().join("config.toml.lock").exists());
    }

    /// The target is resolved once and the same whether or not the file
    /// exists yet, with the state dir behind a linked directory; and a lock
    /// taken through either spelling of the directory excludes the other.
    #[cfg(unix)]
    #[test]
    fn one_resolution_whether_or_not_the_file_exists() {
        let dir = tempfile::tempdir().unwrap();
        let real = dir.path().join("real");
        std::fs::create_dir(&real).unwrap();
        let linked = dir.path().join("linked");
        std::os::unix::fs::symlink(&real, &linked).unwrap();
        let path = linked.join("config.toml");
        let before = resolve_target(&path).unwrap();
        guarded_edit(&path, None, set("a\n")).unwrap();
        let after = resolve_target(&path).unwrap();
        assert_eq!(before, after);
        assert_eq!(
            before,
            std::fs::canonicalize(&real).unwrap().join("config.toml")
        );
        let held = lock_sidecar(&linked.join("config.toml"), LOCK_WAIT).unwrap();
        let err =
            guarded_edit_waiting(&path, None, Duration::from_millis(100), set("b\n")).unwrap_err();
        assert_eq!(err.code, "io");
        drop(held);
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "a\n");
    }

    /// Two links to one file share one lock, beside the file itself, so
    /// neither writer's sweep can take the other's live temp file.
    #[cfg(unix)]
    #[test]
    fn writers_through_two_links_share_the_lock_beside_the_target() {
        let dir = tempfile::tempdir().unwrap();
        let shared = dir.path().join("shared");
        std::fs::create_dir(&shared).unwrap();
        let real = shared.join("config.toml");
        std::fs::write(&real, "a\n").unwrap();
        let (a, b) = (dir.path().join("a"), dir.path().join("b"));
        std::fs::create_dir(&a).unwrap();
        std::fs::create_dir(&b).unwrap();
        std::os::unix::fs::symlink(&real, a.join("config.toml")).unwrap();
        std::os::unix::fs::symlink(&real, b.join("config.toml")).unwrap();
        let held =
            lock_sidecar(&resolve_target(&a.join("config.toml")).unwrap(), LOCK_WAIT).unwrap();
        // The second link's writer meets the same lock.
        let err = guarded_edit_waiting(
            &b.join("config.toml"),
            None,
            Duration::from_millis(100),
            set("x\n"),
        )
        .unwrap_err();
        assert_eq!(err.code, "io");
        drop(held);
        assert!(shared.join("config.toml.lock").exists());
        assert!(!a.join("config.toml.lock").exists());
        assert!(!b.join("config.toml.lock").exists());
    }

    /// A plain file's permission bits survive the rename-replace.
    #[cfg(unix)]
    #[test]
    fn the_mode_survives_a_write() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.toml");
        std::fs::write(&path, "a\n").unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o640)).unwrap();
        guarded_edit(&path, None, set("b\n")).unwrap();
        assert_eq!(
            std::fs::metadata(&path).unwrap().permissions().mode() & 0o777,
            0o640
        );
    }

    #[test]
    fn create_if_absent_creates_once_and_never_overwrites() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("state").join("config.toml");
        create_if_absent(&path, "first\n").unwrap();
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "first\n");
        create_if_absent(&path, "second\n").unwrap();
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "first\n");
    }

    /// An existing config in a directory the app cannot write is a no-op:
    /// no lock, no read, no error.
    #[cfg(unix)]
    #[test]
    fn create_if_absent_leaves_an_existing_read_only_config_alone() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let ro = dir.path().join("ro");
        std::fs::create_dir(&ro).unwrap();
        let path = ro.join("config.toml");
        std::fs::write(&path, "kept\n").unwrap();
        std::fs::set_permissions(&ro, std::fs::Permissions::from_mode(0o555)).unwrap();
        let result = create_if_absent(&path, "new\n");
        std::fs::set_permissions(&ro, std::fs::Permissions::from_mode(0o755)).unwrap();
        result.unwrap();
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "kept\n");
        assert!(!ro.join("config.toml.lock").exists());
    }

    /// The launch-default write never writes at the end of a dangling link.
    #[cfg(unix)]
    #[test]
    fn create_if_absent_refuses_a_dangling_link() {
        let dir = tempfile::tempdir().unwrap();
        let target = dir.path().join("elsewhere.toml");
        let link = dir.path().join("config.toml");
        std::os::unix::fs::symlink(&target, &link).unwrap();
        let err = create_if_absent(&link, "x\n").unwrap_err();
        assert_eq!(err.code, "io");
        assert!(!target.exists());
        assert!(
            std::fs::symlink_metadata(&link)
                .unwrap()
                .file_type()
                .is_symlink()
        );
    }

    #[test]
    fn a_verbatim_prefix_is_not_shown() {
        assert_eq!(
            shown(Path::new(r"\\?\C:\state\config.toml")),
            r"C:\state\config.toml"
        );
        assert_eq!(
            shown(Path::new(r"\\?\UNC\srv\share\c.toml")),
            r"\\srv\share\c.toml"
        );
        assert_eq!(shown(Path::new("/state/config.toml")), "/state/config.toml");
    }

    /// The write replaces the config's inode; the sidecar's stays.
    #[cfg(unix)]
    #[test]
    fn the_config_inode_is_replaced_and_the_sidecar_is_not() {
        use std::os::unix::fs::MetadataExt;
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.toml");
        std::fs::write(&path, "a\n").unwrap();
        guarded_edit(&path, None, set("b\n")).unwrap();
        let lock = dir.path().join("config.toml.lock");
        let (cfg_ino, lock_ino) = (
            std::fs::metadata(&path).unwrap().ino(),
            std::fs::metadata(&lock).unwrap().ino(),
        );
        guarded_edit(&path, None, set("c\n")).unwrap();
        assert_ne!(std::fs::metadata(&path).unwrap().ino(), cfg_ino);
        assert_eq!(std::fs::metadata(&lock).unwrap().ino(), lock_ino);
        assert_eq!(std::fs::metadata(&lock).unwrap().len(), 0);
    }

    /// A dangling link is refused: the link stays, and nothing is created
    /// at its target.
    #[cfg(unix)]
    #[test]
    fn a_link_to_a_missing_file_is_refused() {
        let dir = tempfile::tempdir().unwrap();
        let target = dir.path().join("elsewhere").join("config.toml");
        let link = dir.path().join("config.toml");
        std::os::unix::fs::symlink(&target, &link).unwrap();
        let err = guarded_edit(&link, None, set("x\n")).unwrap_err();
        assert_eq!(err.code, "io");
        assert!(
            err.message.contains("link to a missing file"),
            "{}",
            err.message
        );
        assert!(
            std::fs::symlink_metadata(&link)
                .unwrap()
                .file_type()
                .is_symlink()
        );
        assert!(!target.exists());
        assert!(!dir.path().join("elsewhere").exists());
    }

    #[test]
    fn revision_is_the_sha256_hex() {
        assert_eq!(
            revision_of(Some(b"")),
            "sha256:e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
        );
    }

    #[cfg(unix)]
    #[test]
    fn permissions_and_a_symlinked_config_survive() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let real = dir.path().join("real.toml");
        std::fs::write(&real, "a\n").unwrap();
        std::fs::set_permissions(&real, std::fs::Permissions::from_mode(0o600)).unwrap();
        let link = dir.path().join("config.toml");
        std::os::unix::fs::symlink(&real, &link).unwrap();
        guarded_edit(&link, None, set("b\n")).unwrap();
        assert!(
            std::fs::symlink_metadata(&link)
                .unwrap()
                .file_type()
                .is_symlink()
        );
        assert_eq!(std::fs::read_to_string(&real).unwrap(), "b\n");
        assert_eq!(
            std::fs::metadata(&real).unwrap().permissions().mode() & 0o777,
            0o600
        );
    }
}
