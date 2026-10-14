// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! The proxd-managed harness folder (release-readiness `future/0141`
//! B-lite): where an omitted harness path on a binding tier lands, and the
//! rule that only one sandbox per daemon uses it at a time.
//!
//! The pure half — the name guard, the collection's location, the
//! case-sibling test — is `proxenos_recipes::harness_folder`. This half
//! touches the filesystem and the sandbox registry:
//!
//! - **Placement.** The collection must not overlap the daemon's ACTUAL state
//!   or runtime directory (0141 §Ruled contract): `--state-dir` is
//!   configurable, so `--state-dir ~/.proxenos` would otherwise put payloads
//!   in the store's directory.
//! - **Collision.** A name differing only in case from a registered recipe
//!   (enabled or not — the unique index is partial) or a kept folder is
//!   refused: a case-insensitive filesystem would give both ONE folder.
//! - **Create / adopt, no-follow.** Each level (collection, recipe folder,
//!   payload) must be a real directory, never a link or a Windows
//!   name-surrogate reparse point; on Unix it must be owned by the daemon's
//!   uid, and a new level is created `0700`. A folder an earlier launch (or
//!   the T4 app) made is adopted in place. The payload itself is never
//!   read, parsed, executed or recursively changed.
//! - **Exclusivity, per daemon.** [`HarnessFolderHolds`] refuses a second
//!   launch while this daemon has a launch in flight on the folder or a
//!   sandbox on it whose row is not terminated. In memory only, by the
//!   operator's 2026-10-13 ruling: a second daemon on the same account and
//!   sandboxes surviving a restart are NOT covered (`future/0250`).

use proxenos_recipes::harness_folder::{self as pure, CollectionUnavailable, NameRefusal};
use proxenos_sandbox::SandboxRegistry;
use proxenos_types::SandboxId;
use std::collections::HashMap;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};
use thiserror::Error;

/// Why the managed harness folder could not be used for this launch.
#[derive(Debug, Error)]
#[non_exhaustive]
pub enum HarnessFolderError {
    /// The recipe's name fails the folder-name guard.
    #[error(
        "recipe name {name:?} cannot name a harness folder: {reason}; launch it with an \
         explicit harness path instead"
    )]
    Name {
        /// The recipe name as registered.
        name: String,
        /// The guard's reason.
        reason: NameRefusal,
    },

    /// The collection has no location in this daemon's environment.
    #[error("{0}; launch with an explicit harness path instead")]
    CollectionUnavailable(CollectionUnavailable),

    /// The collection overlaps the daemon's state or runtime directory.
    #[error(
        "the harness folder collection {} overlaps the daemon's {which} {}; move one of \
         them, or launch with an explicit harness path",
        collection.display(),
        dir.display()
    )]
    Placement {
        /// The collection.
        collection: PathBuf,
        /// `state directory` or `runtime directory`.
        which: &'static str,
        /// The overlapped directory.
        dir: PathBuf,
    },

    /// A case-insensitive filesystem would give two names one folder.
    #[error(
        "recipe {name:?} would share a harness folder with {other:?} ({whose}) on a \
         case-insensitive filesystem; rename one of them, or launch with an explicit \
         harness path"
    )]
    CaseCollision {
        /// The launching recipe's name.
        name: String,
        /// The case sibling.
        other: String,
        /// `a registered recipe` or `a kept harness folder`.
        whose: &'static str,
    },

    /// A level of the folder exists but is not a directory this daemon may
    /// adopt (a link, a reparse point, a file, another owner).
    #[error(
        "{} cannot be used as a harness folder: {why}; fix or remove it, or launch with an \
         explicit harness path",
        path.display()
    )]
    NotAdoptable {
        /// The offending level.
        path: PathBuf,
        /// What is wrong with it.
        why: &'static str,
    },

    /// A managed level other local users can reach (any group or other mode
    /// bit). Proxenos creates every level `0700`, so a looser one means
    /// something outside Proxenos made or changed it: refused, never
    /// repaired, so the anomaly surfaces (the operator's ruling on PR #629
    /// round 1 F4, 2026-10-13: "F4: (a), refuse"). A level THIS launch just
    /// created `0700` that reads back looser sits on a filesystem that does
    /// not keep modes (CIFS without unix extensions, WSL drvfs, FAT): still
    /// refused, because the CIFS client enforces the mount's `dir_mode`
    /// locally (`fs/smb/client/cifsfs.c` `cifs_permission` →
    /// `generic_permission`, unless `noperm`), so other users CAN reach it —
    /// and the message names the mount, not `chmod` (the delta review's D1,
    /// ruled 2026-10-13: "Got it, I'm good with your plan for D1").
    #[error("{}", not_private_message(path, *mode, *created_here))]
    NotPrivate {
        /// The level.
        path: PathBuf,
        /// Its permission bits.
        mode: u32,
        /// Whether this launch created the level (with mode `0700`).
        created_here: bool,
    },

    /// A supplied harness path inside the collection that is not this
    /// recipe's own folder.
    #[error(
        "a harness path inside the managed collection must be this recipe's own folder, {}",
        expected.display()
    )]
    ForeignManagedPath {
        /// This recipe's payload path.
        expected: PathBuf,
    },

    /// Another launch of this folder is still in progress on this daemon.
    #[error("harness folder {} is in use by a launch still in progress", path.display())]
    LaunchInProgress {
        /// The payload path.
        path: PathBuf,
    },

    /// A sandbox this daemon started on the folder is still running.
    #[error(
        "harness folder {} is in use by sandbox {holder}: destroy it first, or launch \
         with an explicit harness path",
        path.display()
    )]
    InUse {
        /// The payload path.
        path: PathBuf,
        /// The holding sandbox.
        holder: SandboxId,
    },

    /// The holder's row could not be read, so whether it still runs is
    /// unknown — a conflict, never a silent share.
    #[error(
        "harness folder {} may be in use by sandbox {holder} (its state could not be \
         read: {reason})",
        path.display()
    )]
    HolderUnconfirmed {
        /// The payload path.
        path: PathBuf,
        /// The recorded holder.
        holder: SandboxId,
        /// The registry's error.
        reason: String,
    },

    /// Creating or inspecting the folder failed.
    #[error("could not prepare harness folder {}: {source}", path.display())]
    Io {
        /// The level being created or inspected.
        path: PathBuf,
        /// The OS error.
        source: io::Error,
    },
}

/// The managed folder's payload path for `name` in `collection`, after the
/// name guard, the placement check and the collision check. Creates nothing.
///
/// `registered` is every recipe name in the registry, DISABLED rows
/// included.
pub(crate) fn plan_payload(
    collection: &Path,
    name: &str,
    registered: &[String],
    state_dir: Option<&Path>,
    runtime_dirs: &[PathBuf],
) -> Result<PathBuf, HarnessFolderError> {
    let segment = pure::segment(name).map_err(|reason| HarnessFolderError::Name {
        name: name.to_owned(),
        reason,
    })?;
    let overlapping = state_dir
        .map(|d| ("state directory", d))
        .into_iter()
        .chain(
            runtime_dirs
                .iter()
                .map(|d| ("runtime directory", d.as_path())),
        )
        .find(|(_, dir)| crate::sandbox_create::paths_overlap(collection, dir));
    if let Some((which, dir)) = overlapping {
        return Err(HarnessFolderError::Placement {
            collection: collection.to_owned(),
            which,
            dir: dir.to_owned(),
        });
    }
    if let Some(other) = pure::case_sibling(segment, registered.iter().map(String::as_str)) {
        return Err(HarnessFolderError::CaseCollision {
            name: name.to_owned(),
            other: other.to_owned(),
            whose: "a registered recipe",
        });
    }
    let kept = kept_folder_names(collection)?;
    if let Some(other) = pure::case_sibling(segment, kept.iter().map(String::as_str)) {
        return Err(HarnessFolderError::CaseCollision {
            name: name.to_owned(),
            other: other.to_owned(),
            whose: "a kept harness folder",
        });
    }
    Ok(pure::payload_path(collection, segment))
}

/// The names of the folders already in the collection (none if it does not
/// exist yet). Entries that are not valid UTF-8 cannot collide with a
/// guarded name and are skipped.
fn kept_folder_names(collection: &Path) -> Result<Vec<String>, HarnessFolderError> {
    let entries = match std::fs::read_dir(collection) {
        Ok(entries) => entries,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(e) if e.kind() == io::ErrorKind::NotADirectory => {
            return Err(HarnessFolderError::NotAdoptable {
                path: collection.to_owned(),
                why: "it is not a directory",
            });
        }
        Err(source) => {
            return Err(HarnessFolderError::Io {
                path: collection.to_owned(),
                source,
            });
        }
    };
    let mut names = Vec::new();
    for entry in entries {
        let entry = entry.map_err(|source| HarnessFolderError::Io {
            path: collection.to_owned(),
            source,
        })?;
        if let Ok(name) = entry.file_name().into_string() {
            names.push(name);
        }
    }
    Ok(names)
}

/// Create or adopt `payload` = `<collection>/<name>/harness`, no-follow at
/// each of the three levels; returns whether any level was created.
pub(crate) fn prepare(payload: &Path) -> Result<bool, HarnessFolderError> {
    let recipe_dir = payload.parent().ok_or(HarnessFolderError::NotAdoptable {
        path: payload.to_owned(),
        why: "it has no parent directory",
    })?;
    let collection = recipe_dir
        .parent()
        .ok_or(HarnessFolderError::NotAdoptable {
            path: recipe_dir.to_owned(),
            why: "it has no parent directory",
        })?;
    // The collection's own ancestors (`~`, `~/.proxenos`) are the operator's,
    // created as needed; only the three managed levels are checked.
    if let Some(parent) = collection.parent() {
        std::fs::create_dir_all(parent).map_err(|source| HarnessFolderError::Io {
            path: parent.to_owned(),
            source,
        })?;
    }
    let mut created = false;
    for level in [collection, recipe_dir, payload] {
        created |= create_or_adopt(level)?;
    }
    Ok(created)
}

fn create_or_adopt(level: &Path) -> Result<bool, HarnessFolderError> {
    let created = match private_dir_builder().create(level) {
        Ok(()) => true,
        Err(e) if e.kind() == io::ErrorKind::AlreadyExists => false,
        Err(source) => {
            return Err(HarnessFolderError::Io {
                path: level.to_owned(),
                source,
            });
        }
    };
    // `symlink_metadata` never follows: a link (or, on Windows, a
    // name-surrogate reparse point such as a junction) reports as one, and
    // `is_dir` is false for it.
    let meta = std::fs::symlink_metadata(level).map_err(|source| HarnessFolderError::Io {
        path: level.to_owned(),
        source,
    })?;
    if meta.file_type().is_symlink() {
        return Err(HarnessFolderError::NotAdoptable {
            path: level.to_owned(),
            why: "it is a link, which is never followed",
        });
    }
    if !meta.is_dir() {
        return Err(HarnessFolderError::NotAdoptable {
            path: level.to_owned(),
            why: "it is not a directory",
        });
    }
    check_owner(level, &meta, created)?;
    Ok(created)
}

/// The refusal text for a level other users can reach: `chmod` for a level
/// someone else made, the mount for one this launch just created `0700`
/// (`chmod` cannot fix a filesystem that does not keep modes).
fn not_private_message(path: &Path, mode: u32, created_here: bool) -> String {
    let path = path.display();
    if created_here {
        format!(
            "{path} is accessible to other users (mode {mode:o}) although Proxenos just \
             created it 0700: this filesystem does not keep the mode, so `chmod 700` cannot \
             fix it — mount it so the folder is private (for CIFS, \
             dir_mode=0700,file_mode=0600), or launch with an explicit harness path on a \
             local filesystem"
        )
    } else {
        format!(
            "{path} is accessible to other users (mode {mode:o}); Proxenos creates it 0700 — \
             run `chmod 700 {path}` if you made it, or investigate if you didn't (if the mode \
             does not hold after `chmod`, the filesystem does not keep modes: mount it so the \
             folder is private, for CIFS dir_mode=0700,file_mode=0600); or launch with an \
             explicit harness path"
        )
    }
}

/// A level with any group or other bit is refused, never repaired. Pure, so
/// both messages test on every lane; only Unix production code calls it.
#[cfg_attr(not(unix), allow(dead_code))]
fn check_mode(level: &Path, mode: u32, created_here: bool) -> Result<(), HarnessFolderError> {
    if mode & 0o077 != 0 {
        return Err(HarnessFolderError::NotPrivate {
            path: level.to_owned(),
            mode,
            created_here,
        });
    }
    Ok(())
}

#[cfg(unix)]
fn private_dir_builder() -> std::fs::DirBuilder {
    use std::os::unix::fs::DirBuilderExt;
    let mut builder = std::fs::DirBuilder::new();
    builder.mode(0o700);
    builder
}

// Windows: the folder inherits `%LOCALAPPDATA%`'s per-user ACL; no owner
// check is made (an honest downgrade — the only safe ACL helper in the tree,
// `proxenos-ipc`'s `file_acl`, is file-only).
#[cfg(not(unix))]
fn private_dir_builder() -> std::fs::DirBuilder {
    std::fs::DirBuilder::new()
}

#[cfg(unix)]
fn check_owner(
    level: &Path,
    meta: &std::fs::Metadata,
    created_here: bool,
) -> Result<(), HarnessFolderError> {
    use std::os::unix::fs::MetadataExt;
    if meta.uid() != rustix::process::geteuid().as_raw() {
        return Err(HarnessFolderError::NotAdoptable {
            path: level.to_owned(),
            why: "it is owned by another user",
        });
    }
    check_mode(level, meta.mode() & 0o7777, created_here)
}

#[cfg(not(unix))]
fn check_owner(
    _level: &Path,
    _meta: &std::fs::Metadata,
    _created_here: bool,
) -> Result<(), HarnessFolderError> {
    Ok(())
}

// `network_filesystem`: the filesystem type when `path` sits on a network
// filesystem, for the advisory warn (the operator's 2026-10-13 ruling, "Warn
// and proceed"). A synced LOCAL folder (iCloud, OneDrive, Dropbox) is
// invisible to it, and FUSE also hosts some local filesystems (an advisory
// false positive, accepted: the line is a warn, never a refusal).

#[cfg(target_os = "linux")]
pub(crate) fn network_filesystem(path: &Path) -> Option<String> {
    // statfs(2) `f_type` magics (linux/magic.h; Lustre's 0x0BD00BD0 and
    // FUSE's 0x65735546 as mpv's check_stream_network lists them,
    // mpv-player/mpv stream/stream_file.c).
    // FUSE covers sshfs, rclone, gcsfuse, s3fs and GlusterFS's client.
    const NETWORK: [(u64, &str); 9] = [
        (0x6969, "nfs"),
        (0x517B, "smb"),
        (0xFF53_4D42, "cifs"),
        (0xFE53_4D42, "smb2"),
        (0x5346_414F, "afs"),
        (0x0102_1997, "9p"),
        (0x00C3_6400, "ceph"),
        (0x6573_5546, "fuse"),
        (0x0BD0_0BD0, "lustre"),
    ];
    let st = rustix::fs::statfs(path).ok()?;
    #[allow(clippy::useless_conversion, clippy::unnecessary_cast)]
    let magic = (st.f_type as u64) & 0xFFFF_FFFF;
    NETWORK
        .iter()
        .find(|(m, _)| *m == magic)
        .map(|(_, name)| (*name).to_owned())
}

#[cfg(target_os = "macos")]
pub(crate) fn network_filesystem(path: &Path) -> Option<String> {
    // `f_fstypename`s, as mpv's check_stream_network lists them
    // (mpv-player/mpv stream/stream_file.c, the BSD statfs arm): macFUSE
    // reports "macfuse", legacy osxfuse "osxfusefs", plain FUSE "fuse",
    // sshfs "fusefs.sshfs". fuse-t serves its mounts over NFS, so it
    // reports "nfs" (already listed).
    const NETWORK: [&str; 9] = [
        "nfs",
        "smbfs",
        "afpfs",
        "webdav",
        "cifs",
        "macfuse",
        "osxfusefs",
        "fuse",
        "fusefs.sshfs",
    ];
    let st = rustix::fs::statfs(path).ok()?;
    let bytes: Vec<u8> = st
        .f_fstypename
        .iter()
        .take_while(|c| **c != 0)
        .map(|c| *c as u8)
        .collect();
    let name = String::from_utf8(bytes).ok()?;
    NETWORK.contains(&name.as_str()).then_some(name)
}

// Windows: a UNC spelling only. A mapped drive letter or a DFS-redirected
// `%LOCALAPPDATA%` is NOT detected — that needs `GetDriveTypeW`, new `unsafe`
// FFI for an advisory line; revisit once gortyn/phase-8 merges and brings
// `Win32_Storage_FileSystem` to `proxenos-ipc` (PR #629 round 1, F5).
#[cfg(windows)]
pub(crate) fn network_filesystem(path: &Path) -> Option<String> {
    use std::path::{Component, Prefix};
    match path.components().next() {
        Some(Component::Prefix(p))
            if matches!(p.kind(), Prefix::UNC(..) | Prefix::VerbatimUNC(..)) =>
        {
            Some("a UNC share".to_owned())
        }
        _ => None,
    }
}

#[cfg(not(any(target_os = "linux", target_os = "macos", windows)))]
pub(crate) fn network_filesystem(_path: &Path) -> Option<String> {
    None
}

/// Who holds a managed folder on this daemon.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Hold {
    Launching,
    Sandbox(SandboxId),
}

/// The per-daemon exclusivity map: payload path → its holder. Entries are
/// replaced, never removed once a sandbox holds them, so the map is bounded
/// by the folders launched since daemon start; the only per-launch resource
/// is the `Reservation`, released by drop on every exit path.
#[derive(Debug, Default)]
pub struct HarnessFolderHolds {
    holds: Mutex<HashMap<PathBuf, Hold>>,
}

impl HarnessFolderHolds {
    /// Reserve `payload` for one launch, or refuse naming the holder.
    pub(crate) async fn reserve(
        self: &Arc<Self>,
        payload: &Path,
        registry: &dyn SandboxRegistry,
    ) -> Result<Reservation, HarnessFolderError> {
        loop {
            let seen = self.lock().get(payload).copied();
            match seen {
                None => {}
                Some(Hold::Launching) => {
                    return Err(HarnessFolderError::LaunchInProgress {
                        path: payload.to_owned(),
                    });
                }
                Some(Hold::Sandbox(holder)) => match registry.get(holder).await {
                    Ok(Some(s)) if s.terminated_at.is_none() => {
                        return Err(HarnessFolderError::InUse {
                            path: payload.to_owned(),
                            holder,
                        });
                    }
                    // Terminated (an observation, by the sandbox layer's
                    // invariant) or no longer known: free.
                    Ok(_) => {}
                    Err(e) => {
                        return Err(HarnessFolderError::HolderUnconfirmed {
                            path: payload.to_owned(),
                            holder,
                            reason: e.to_string(),
                        });
                    }
                },
            }
            // The registry read awaited without the lock: claim only if
            // nothing changed meanwhile, else look again.
            let mut holds = self.lock();
            if holds.get(payload).copied() == seen {
                holds.insert(payload.to_owned(), Hold::Launching);
                return Ok(Reservation {
                    holds: Arc::clone(self),
                    payload: payload.to_owned(),
                    committed: false,
                });
            }
        }
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, HashMap<PathBuf, Hold>> {
        self.holds.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// One launch's claim on a folder. [`Reservation::commit`] hands it to the
/// created sandbox; dropping it uncommitted (any failure before create
/// returned a sandbox, or a cancelled launch) frees the folder. It owns its
/// map handle, so it can travel into the blocking task that prepares the
/// folder and outlive a cancelled launch future until that work is done.
pub(crate) struct Reservation {
    holds: Arc<HarnessFolderHolds>,
    payload: PathBuf,
    committed: bool,
}

impl Reservation {
    /// The folder now belongs to `sandbox` until its row is terminated.
    pub(crate) fn commit(mut self, sandbox: SandboxId) {
        self.holds
            .lock()
            .insert(self.payload.clone(), Hold::Sandbox(sandbox));
        self.committed = true;
    }
}

impl Drop for Reservation {
    fn drop(&mut self) {
        if !self.committed {
            let mut holds = self.holds.lock();
            if holds.get(&self.payload) == Some(&Hold::Launching) {
                holds.remove(&self.payload);
            }
        }
    }
}

/// Whether `path` lies inside `collection` (lexically, `..` collapsed — the
/// N12 normalizer). On macOS and Windows, whose default filesystems fold
/// case, the comparison folds ASCII case too: `~/.proxenos/Recipes/pi` IS the
/// collection there, and treating it as outside would let that spelling
/// escape the one-sandbox rule. On a case-sensitive volume this errs toward
/// treating a distinct path as managed, the safe side.
///
/// On Windows a verbatim spelling (`\\?\C:\…`, `\\?\UNC\srv\share\…`, what
/// `std::fs::canonicalize` returns) names the same directory as the plain one,
/// so the verbatim prefix is dropped first.
pub(crate) fn inside(path: &Path, collection: &Path) -> bool {
    if cfg!(any(target_os = "macos", windows)) {
        let fold = |p: &Path| {
            let plain = if cfg!(windows) {
                without_verbatim_prefix(&p.to_string_lossy())
            } else {
                p.to_string_lossy().into_owned()
            };
            PathBuf::from(plain.to_ascii_lowercase())
        };
        crate::sandbox_create::is_within(&fold(path), &fold(collection))
    } else {
        crate::sandbox_create::is_within(path, collection)
    }
}

/// `\\?\C:\x` → `C:\x`; `\\?\UNC\srv\share\x` → `\\srv\share\x`; any other
/// spelling unchanged (a verbatim device path such as `\\?\Volume{…}` keeps
/// its prefix and so stays "outside", the pre-existing override).
fn without_verbatim_prefix(path: &str) -> String {
    // Windows resolves the `UNC` device name case-insensitively.
    const UNC: &str = r"\\?\UNC\";
    if path.len() >= UNC.len()
        && path.is_char_boundary(UNC.len())
        && path[..UNC.len()].eq_ignore_ascii_case(UNC)
    {
        return format!(r"\\{}", &path[UNC.len()..]);
    }
    if let Some(rest) = path.strip_prefix(r"\\?\")
        && rest.as_bytes().get(1) == Some(&b':')
        && rest.as_bytes().first().is_some_and(u8::is_ascii_alphabetic)
    {
        return rest.to_owned();
    }
    path.to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    /// Fixture directories made the way Proxenos makes them (`0700` on
    /// Unix), so a test about one refusal is not tripped by the mode check.
    fn private_dirs(path: &Path) {
        let mut builder = std::fs::DirBuilder::new();
        builder.recursive(true);
        #[cfg(unix)]
        std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
        builder.create(path).unwrap();
    }

    fn names(n: &[&str]) -> Vec<String> {
        n.iter().map(|s| (*s).to_owned()).collect()
    }

    #[test]
    fn plan_refuses_a_case_sibling_of_any_registered_recipe() {
        let tmp = TempDir::new().unwrap();
        let collection = tmp.path().join("recipes");
        // A disabled `Hermes` row is in `registered` too: the partial unique
        // index lets it coexist with an enabled `hermes`.
        let err = plan_payload(
            &collection,
            "hermes",
            &names(&["Hermes", "hermes"]),
            None,
            &[],
        )
        .unwrap_err();
        assert!(
            matches!(err, HarnessFolderError::CaseCollision { ref other, whose: "a registered recipe", .. } if other == "Hermes"),
            "{err}"
        );
    }

    #[test]
    fn plan_refuses_a_case_sibling_of_a_kept_folder() {
        let tmp = TempDir::new().unwrap();
        let collection = tmp.path().join("recipes");
        std::fs::create_dir_all(collection.join("Hermes")).unwrap();
        let err = plan_payload(&collection, "hermes", &names(&["hermes"]), None, &[]).unwrap_err();
        assert!(
            matches!(
                err,
                HarnessFolderError::CaseCollision {
                    whose: "a kept harness folder",
                    ..
                }
            ),
            "{err}"
        );
        // The exact name reuses its folder.
        assert_eq!(
            plan_payload(&collection, "Hermes", &names(&["Hermes"]), None, &[]).unwrap(),
            collection.join("Hermes").join("harness")
        );
    }

    #[test]
    fn plan_refuses_a_collection_overlapping_the_state_or_runtime_dir() {
        let tmp = TempDir::new().unwrap();
        let collection = tmp.path().join(".proxenos").join("recipes");
        for (state, runtime) in [
            (Some(tmp.path().join(".proxenos")), vec![]),
            (Some(collection.join("x")), vec![]),
            (None, vec![tmp.path().join(".proxenos/recipes/../recipes")]),
        ] {
            let err = plan_payload(&collection, "pi", &[], state.as_deref(), &runtime).unwrap_err();
            assert!(matches!(err, HarnessFolderError::Placement { .. }), "{err}");
        }
        // A sibling state dir (selfhost's `~/.proxenos/selfhost/state`) is fine.
        let selfhost = tmp.path().join(".proxenos/selfhost/state");
        assert!(plan_payload(&collection, "pi", &[], Some(&selfhost), &[]).is_ok());
    }

    #[test]
    fn plan_refuses_a_guarded_name() {
        let tmp = TempDir::new().unwrap();
        let err = plan_payload(tmp.path(), "con.txt", &[], None, &[]).unwrap_err();
        assert!(
            matches!(
                err,
                HarnessFolderError::Name {
                    reason: NameRefusal::DeviceName,
                    ..
                }
            ),
            "{err}"
        );
    }

    #[test]
    fn prepare_creates_then_adopts() {
        let tmp = TempDir::new().unwrap();
        let payload = tmp.path().join("home/.proxenos/recipes/pi/harness");
        assert!(prepare(&payload).unwrap(), "first launch creates");
        std::fs::write(payload.join("login.json"), b"{}").unwrap();
        assert!(!prepare(&payload).unwrap(), "a later launch adopts");
        assert!(
            payload.join("login.json").exists(),
            "the payload is kept as is"
        );
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            for level in [&payload, &payload.parent().unwrap().to_path_buf()] {
                let mode = std::fs::metadata(level).unwrap().permissions().mode() & 0o777;
                assert_eq!(mode, 0o700, "{}", level.display());
            }
        }
    }

    #[cfg(unix)]
    #[test]
    fn prepare_refuses_a_link_at_any_level() {
        let tmp = TempDir::new().unwrap();
        let elsewhere = tmp.path().join("elsewhere");
        private_dirs(&elsewhere);
        let collection = tmp.path().join("recipes");
        private_dirs(&collection.join("pi"));
        // The payload level a sandbox could plant.
        std::os::unix::fs::symlink(&elsewhere, collection.join("pi/harness")).unwrap();
        let err = prepare(&collection.join("pi/harness")).unwrap_err();
        assert!(
            matches!(err, HarnessFolderError::NotAdoptable { .. }),
            "{err}"
        );
        // The recipe level.
        std::os::unix::fs::symlink(&elsewhere, collection.join("hermes")).unwrap();
        let err = prepare(&collection.join("hermes/harness")).unwrap_err();
        assert!(
            matches!(err, HarnessFolderError::NotAdoptable { .. }),
            "{err}"
        );
    }

    #[test]
    fn prepare_refuses_a_file_where_the_payload_belongs() {
        let tmp = TempDir::new().unwrap();
        let recipe = tmp.path().join("recipes/pi");
        private_dirs(&recipe);
        std::fs::write(recipe.join("harness"), b"").unwrap();
        let err = prepare(&recipe.join("harness")).unwrap_err();
        assert!(
            matches!(
                err,
                HarnessFolderError::NotAdoptable {
                    why: "it is not a directory",
                    ..
                }
            ),
            "{err}"
        );
    }

    #[test]
    fn inside_is_lexical() {
        let c = Path::new("/h/.proxenos/recipes");
        assert!(inside(Path::new("/h/.proxenos/recipes/pi/harness"), c));
        assert!(inside(Path::new("/h/.proxenos/recipes"), c));
        assert!(inside(Path::new("/h/x/../.proxenos/recipes/pi"), c));
        assert!(!inside(Path::new("/h/.proxenos/recipes2/pi"), c));
        assert!(!inside(Path::new("/h/.proxenos"), c));
        // Case: folded where the default filesystem folds it.
        assert_eq!(
            inside(Path::new("/h/.proxenos/Recipes/pi/harness"), c),
            cfg!(any(target_os = "macos", windows))
        );
    }

    #[test]
    fn verbatim_prefixes_are_dropped() {
        assert_eq!(without_verbatim_prefix(r"\\?\C:\Users\op"), r"C:\Users\op");
        assert_eq!(
            without_verbatim_prefix(r"\\?\UNC\srv\share\x"),
            r"\\srv\share\x"
        );
        for spelling in [r"\\?\unc\srv\share\x", r"\\?\Unc\srv\share\x"] {
            assert_eq!(
                without_verbatim_prefix(spelling),
                r"\\srv\share\x",
                "{spelling}"
            );
        }
        assert_eq!(without_verbatim_prefix(r"C:\Users\op"), r"C:\Users\op");
        assert_eq!(
            without_verbatim_prefix(r"\\?\Volume{1}\x"),
            r"\\?\Volume{1}\x"
        );
    }

    #[cfg(windows)]
    #[test]
    fn inside_sees_through_a_verbatim_spelling() {
        let c = Path::new(r"C:\Users\op\AppData\Local\proxenos-recipes");
        assert!(inside(
            Path::new(r"\\?\C:\Users\op\AppData\Local\proxenos-recipes\pi\harness"),
            c
        ));
        let unc = Path::new(r"\\srv\share\proxenos-recipes");
        assert!(inside(
            Path::new(r"\\?\UNC\srv\share\proxenos-recipes\pi\harness"),
            unc
        ));
    }

    #[cfg(unix)]
    #[test]
    fn prepare_refuses_a_link_at_the_collection_level() {
        let tmp = TempDir::new().unwrap();
        let elsewhere = tmp.path().join("elsewhere");
        private_dirs(&elsewhere);
        let collection = tmp.path().join("recipes");
        std::os::unix::fs::symlink(&elsewhere, &collection).unwrap();
        let err = prepare(&collection.join("pi/harness")).unwrap_err();
        assert!(
            matches!(&err, HarnessFolderError::NotAdoptable { path, .. } if *path == collection),
            "{err}"
        );
    }

    /// A level owned by another user is refused. `/` is root's; the test
    /// cannot discriminate when it runs AS root, so it says so and returns.
    #[cfg(unix)]
    #[test]
    fn check_owner_refuses_another_users_directory() {
        if rustix::process::geteuid().is_root() {
            eprintln!("SKIP check_owner_refuses_another_users_directory: running as root");
            return;
        }
        let root = Path::new("/");
        let meta = std::fs::symlink_metadata(root).unwrap();
        let err = check_owner(root, &meta, false).unwrap_err();
        assert!(
            matches!(
                err,
                HarnessFolderError::NotAdoptable {
                    why: "it is owned by another user",
                    ..
                }
            ),
            "{err}"
        );
        let tmp = TempDir::new().unwrap();
        let own = tmp.path().join("own");
        private_dirs(&own);
        let mine = std::fs::symlink_metadata(&own).unwrap();
        assert!(check_owner(&own, &mine, false).is_ok());
    }

    /// A level other users can reach is refused, not repaired, at every
    /// level; the folder is left exactly as found.
    #[cfg(unix)]
    #[test]
    fn prepare_refuses_a_group_or_world_accessible_level() {
        use std::os::unix::fs::PermissionsExt;
        for (level, mode) in [
            ("recipes", 0o755),
            ("recipes/pi", 0o750),
            ("recipes/pi/harness", 0o707),
        ] {
            let tmp = TempDir::new().unwrap();
            let payload = tmp.path().join("recipes/pi/harness");
            prepare(&payload).unwrap();
            let loose = tmp.path().join(level);
            std::fs::set_permissions(&loose, std::fs::Permissions::from_mode(mode)).unwrap();
            let err = prepare(&payload).unwrap_err();
            assert!(
                matches!(&err, HarnessFolderError::NotPrivate { path, mode: m, created_here: false } if *path == loose && *m == mode),
                "{level}: {err}"
            );
            assert!(err.to_string().contains(&format!("{mode:o}")), "{err}");
            let after = std::fs::metadata(&loose).unwrap().permissions().mode() & 0o777;
            assert_eq!(after, mode, "{level}: never chmodded");
        }
    }

    /// D1: a level this launch just created 0700 that reads back looser is
    /// a mode-less filesystem — the message names the mount; an adopted one
    /// names `chmod`. Both are refusals.
    #[test]
    fn a_loose_level_names_the_right_way_out() {
        let level = Path::new("/h/.proxenos/recipes/pi");
        let created = check_mode(level, 0o755, true).unwrap_err().to_string();
        assert!(created.contains("does not keep the mode"), "{created}");
        assert!(
            created.contains("dir_mode=0700,file_mode=0600"),
            "{created}"
        );
        assert!(!created.contains("run `chmod"), "{created}");
        let adopted = check_mode(level, 0o755, false).unwrap_err().to_string();
        assert!(adopted.contains("run `chmod 700"), "{adopted}");
        assert!(!adopted.contains("does not keep the mode"), "{adopted}");
        assert!(check_mode(level, 0o700, true).is_ok());
    }

    #[test]
    fn plan_refuses_a_collection_that_is_a_file() {
        let tmp = TempDir::new().unwrap();
        let collection = tmp.path().join("recipes");
        std::fs::write(&collection, b"").unwrap();
        let err = plan_payload(&collection, "pi", &[], None, &[]).unwrap_err();
        assert!(
            matches!(err, HarnessFolderError::NotAdoptable { .. }),
            "{err}"
        );
    }
}
