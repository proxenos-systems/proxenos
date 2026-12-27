// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! The proxd-managed harness folder (release-readiness `future/0141`
//! B-lite): where an omitted harness path on a binding tier lands, and the
//! rule that only one sandbox per daemon uses it at a time.
//!
//! The pure half — the collection's location and the per-recipe path,
//! `<collection>/<recipe id>/harness` — is `proxenos_recipes::harness_folder`
//! (keyed by the stable recipe id since release-readiness T13, `future/0268`,
//! which retired the name guard and the case-sibling checks). This half
//! touches the filesystem and the sandbox registry:
//!
//! - **Placement.** The collection must not overlap the daemon's ACTUAL state
//!   or runtime directory (0141 §Ruled contract): `--state-dir` is
//!   configurable, so `--state-dir ~/.proxenos` would otherwise put payloads
//!   in the store's directory.
//! - **The collection refusal** (release-readiness T13, R-12). A recipe
//!   launch refuses any role's supplied host path inside or containing the
//!   collection, unless it is the HARNESS role's path to the recipe's own
//!   folder (`check_supplied_paths`).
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
//! - **Name and place.** The operator may link what stands above the
//!   collection, so a folder has a NAME, its configured path, which stays the
//!   same for proxd's life, and a PLACE, where it lies at this launch
//!   (`look_at_own`). The name decides whose a folder is and who holds it. The
//!   place is made, checked, bound and recorded. The overlap checks use both.

use crate::Kernel;
use proxenos_ipc::SharedPathError;
use proxenos_recipes::MountRole;
use proxenos_recipes::harness_folder::{self as pure, CollectionUnavailable};
use proxenos_sandbox::SandboxRegistry;
use proxenos_types::{RecipeId, SandboxId};
use std::collections::HashMap;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};
use thiserror::Error;

/// Why the managed harness folder could not be used for this launch.
#[derive(Debug, Error)]
#[non_exhaustive]
pub enum HarnessFolderError {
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
    /// recipe's own folder (by the collection's configured spelling).
    #[error(
        "a harness path inside the managed collection must be this recipe's own folder, {}",
        expected.display()
    )]
    ForeignManagedPath {
        /// This recipe's payload path.
        expected: PathBuf,
    },

    /// A supplied host path for a role other than HARNESS inside the
    /// collection (release-readiness T13, R-12): only the harness role may
    /// name a managed folder, its own.
    #[error(
        "a {role} path inside the managed harness collection {} is refused; choose a folder \
         outside it",
        collection.display()
    )]
    ManagedCollectionPath {
        /// The role's append-only string.
        role: &'static str,
        /// The collection, in the spelling the path is inside.
        collection: PathBuf,
    },

    /// A supplied host path, for any role, that CONTAINS the collection — a
    /// home-directory workspace above all — and so would bind every recipe's
    /// harness data (release-readiness T13, R-12 with Q3).
    #[error(
        "the {role} path {} contains the managed harness collection; choose a folder that does \
         not contain {}",
        path.display(),
        collection.display()
    )]
    ContainsCollection {
        /// The role's append-only string.
        role: &'static str,
        /// The supplied path.
        path: PathBuf,
        /// The collection, in the spelling the path contains.
        collection: PathBuf,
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

    /// A sandbox this daemon started on the recipe's harness image is still
    /// running (release-readiness harness image; H1: the refusal names the
    /// holder and the command that frees the image — an image tier takes no
    /// explicit harness path, so there is no other way out).
    #[error(
        "harness image {} is in use by sandbox {holder}: destroy it first \
         (`proxenos-test-client sandbox destroy {holder}`)",
        path.display()
    )]
    ImageInUse {
        /// The image path.
        path: PathBuf,
        /// The holding sandbox.
        holder: SandboxId,
    },

    /// A refusal on the harness image's directory or reservation
    /// (release-readiness harness image): the folder refusal's own text,
    /// without its "explicit harness path" way out, which an image tier
    /// refuses. Its wire code is the inner refusal's.
    #[error("{}", image_message(inner))]
    ForImage {
        /// The refusal the folder path would have given.
        inner: Box<HarnessFolderError>,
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

/// The managed folder's payload path for the recipe `id` in `collection`,
/// after the placement check. Pure: creates and lists nothing.
pub(crate) fn plan_payload(
    collection: &Path,
    id: &RecipeId,
    state_dir: Option<&Path>,
    runtime_dirs: &[PathBuf],
) -> Result<PathBuf, HarnessFolderError> {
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
    Ok(pure::payload_path(collection, id))
}

/// The recipe `id`'s harness image in `collection` (release-readiness harness
/// image), after the same placement check as the folder: the image's
/// directory is the folder's parent, so the collection must not overlap the
/// state or runtime directory either. Pure: creates and lists nothing.
pub(crate) fn plan_image(
    collection: &Path,
    id: &RecipeId,
    windows: bool,
    state_dir: Option<&Path>,
    runtime_dirs: &[PathBuf],
) -> Result<PathBuf, HarnessFolderError> {
    plan_payload(collection, id, state_dir, runtime_dirs)?;
    Ok(pure::image_path(windows, collection, id))
}

/// Re-cast a folder refusal for the image arm: a holder becomes
/// [`HarnessFolderError::ImageInUse`], anything else [`HarnessFolderError::ForImage`].
pub(crate) fn for_image(err: HarnessFolderError) -> HarnessFolderError {
    match err {
        HarnessFolderError::InUse { path, holder } => {
            HarnessFolderError::ImageInUse { path, holder }
        }
        e @ (HarnessFolderError::ImageInUse { .. } | HarnessFolderError::ForImage { .. }) => e,
        e => HarnessFolderError::ForImage { inner: Box::new(e) },
    }
}

/// The folder refusals' "explicit harness path" ways out, in the spellings
/// they use. An image tier refuses a supplied harness path, so
/// [`HarnessFolderError::ForImage`] drops them (a test pins that no variant
/// keeps one).
const EXPLICIT_PATH_WAYS_OUT: [&str; 4] = [
    ", or launch with an explicit harness path on a local filesystem",
    "; or launch with an explicit harness path",
    ", or launch with an explicit harness path",
    "; launch with an explicit harness path instead",
];

fn image_message(inner: &HarnessFolderError) -> String {
    let mut text = inner.to_string();
    for way_out in EXPLICIT_PATH_WAYS_OUT {
        text = text.replace(way_out, "");
    }
    format!("{text} (the recipe's harness image)")
}

/// Create or adopt the harness image's directory, `<collection>/<recipe id>/`,
/// no-follow at both levels (the folder's checks: a real directory, owned by
/// this uid, private); the image FILE is the backend's to create or adopt,
/// because its format and lock are per tier. Returns which levels this call
/// created (rather than adopted).
pub(crate) fn prepare_image_dir(image: &Path) -> Result<CreatedLevels, HarnessFolderError> {
    let recipe_dir = image.parent().ok_or(HarnessFolderError::NotAdoptable {
        path: image.to_owned(),
        why: "it has no parent directory",
    })?;
    let collection = recipe_dir
        .parent()
        .ok_or(HarnessFolderError::NotAdoptable {
            path: recipe_dir.to_owned(),
            why: "it has no parent directory",
        })?;
    // The collection's own ancestors (`~`, `~/.proxenos`) are the operator's,
    // created as needed; only the managed levels are checked.
    if let Some(parent) = collection.parent() {
        std::fs::create_dir_all(parent).map_err(|source| HarnessFolderError::Io {
            path: parent.to_owned(),
            source,
        })?;
    }
    Ok(CreatedLevels {
        collection: create_or_adopt(collection)?,
        recipe_dir: create_or_adopt(recipe_dir)?,
    })
}

/// The managed levels of the image's directory that one
/// [`prepare_image_dir`] call created: each is its own non-recursive
/// `mkdir`'s `Ok`, so at most one launch ever reads `true` for a level.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct CreatedLevels {
    pub(crate) collection: bool,
    pub(crate) recipe_dir: bool,
}

/// Undo [`prepare_image_dir`] for a launch that ended before it held a sandbox
/// (owed release-readiness/t4/12 and t4/18): remove
/// `<collection>/<recipe id>/` only when
/// `created` says this launch made it, and only while it is empty —
/// `remove_dir`, never a recursive removal, so a directory that holds
/// anything (the backend's image file included) stays as it is. Returns
/// whether it removed the directory.
///
/// The collection is never removed: every recipe shares it and no
/// reservation covers it, so another recipe's launch may have adopted it
/// and not yet made its own directory. The caller holds the image's
/// reservation until this returns, which keeps out an image-tier launch of
/// the same recipe on this daemon. Not excluded: a folder-tier launch of the
/// same recipe id (its reservation is the `harness` payload, another key),
/// reachable only after an in-place recipe update changes the kind while
/// this launch is in flight. That launch either finds its leaf here (the
/// removal fails, the directory stays) or, if the removal lands between its
/// adopting this directory and creating its leaf, is refused once with the
/// folder's I/O error; nothing is removed that holds data. Nor is a second
/// daemon on this account (the reservation is per daemon): one that adopted
/// this directory and has not made its image yet is refused once.
pub(crate) fn remove_created_recipe_dir(image: &Path, created: CreatedLevels) -> io::Result<bool> {
    let Some(recipe_dir) = image.parent().filter(|_| created.recipe_dir) else {
        return Ok(false);
    };
    std::fs::remove_dir(recipe_dir)?;
    Ok(true)
}

/// The collection refusal (release-readiness T13, R-12 with Q2, Q3 and Q5):
/// every supplied `(role, path)` of a recipe launch, read-only included, is
/// refused when it is inside the collection or CONTAINS it, under any of the
/// collection's `spellings` (the configured one first, then what
/// [`record_collection`] recorded beside it) — unless it is the HARNESS role's
/// path to this recipe's own folder, `own` (mutual [`inside`], one spelling
/// only: the configured one for paths as given, for resolved paths the place
/// found at this launch, else the bound one).
///
/// Lexical, like [`inside`] (whose fold it keeps): a collection-side alias is
/// caught by the second spelling. The launch asks twice, with the paths as given
/// and as resolved, so a caller-side link is caught too; an alias that is no
/// link (a Windows short name, …) is not. Stricter than N12's WARN on purpose: these paths
/// are the daemon's own and the operator's, and the message names the way
/// out. Not a boundary against the owner session, which can raw-create the
/// same bind.
pub(crate) fn check_supplied_paths(
    spellings: &[PathBuf],
    own: &Path,
    host_paths: &[(MountRole, PathBuf)],
) -> Result<(), HarnessFolderError> {
    for (role, path) in host_paths {
        // The one exemption, by the one spelling of the own folder that `own` is;
        // the same folder named through another spelling is refused below.
        if *role == MountRole::Harness && inside(path, own) && inside(own, path) {
            continue;
        }
        for collection in spellings {
            let within = inside(path, collection);
            if !within && !inside(collection, path) {
                continue;
            }
            let role_str = proxenos_recipes::types::mount_role_str(*role);
            if !within {
                return Err(HarnessFolderError::ContainsCollection {
                    role: role_str,
                    path: path.clone(),
                    collection: collection.clone(),
                });
            }
            if *role != MountRole::Harness {
                return Err(HarnessFolderError::ManagedCollectionPath {
                    role: role_str,
                    collection: collection.clone(),
                });
            }
            return Err(HarnessFolderError::ForeignManagedPath {
                expected: own.to_owned(),
            });
        }
    }
    Ok(())
}

/// Record where the collection is, ONCE at daemon startup, never a probe per
/// launch: the configured spelling, and beside it the bound and the canonical one
/// where they differ. What cannot be resolved records nothing (the configured
/// spelling alone).
pub fn record_collection(kernel: &Kernel, collection: Result<PathBuf, CollectionUnavailable>) {
    if let Ok(collection) = &collection {
        if let Some(bound) = bound_spelling(collection) {
            let _ = kernel.harness_collection_bound.set(bound);
        }
        if let Some(canonical) = canonical_spelling(collection) {
            let _ = kernel.harness_collection_canonical.set(canonical);
        }
    }
    let _ = kernel.harness_collection.set(collection);
}

/// The collection as the managed folder is prepared and bound by: what stands
/// above it is the operator's to link, so that is resolved. The collection keeps
/// its own name, so a link in its place is still seen, and not adopted.
fn bound_spelling(collection: &Path) -> Option<PathBuf> {
    Some(canonical_spelling(collection.parent()?)?.join(collection.file_name()?))
}

/// Where `own`, a path of the daemon's in `collection`, lies today. With no link
/// of the operator's on it that is the path itself. A link above the collection
/// is followed only while it leads where it led when proxd started, which is
/// `at_start` ([`bound_spelling`]); one that came or changed since is refused.
pub(crate) fn look_at_own(
    collection: &Path,
    at_start: &Path,
    own: &Path,
) -> Result<PathBuf, SharedPathError> {
    // Below a home that is no absolute path: handed back as it is, not completed
    // from proxd's working folder, so a folder to bind is refused by the launch.
    if !own.is_absolute() {
        return Ok(own.to_owned());
    }
    let refusal = match proxenos_ipc::resolve_shared_path(own) {
        Err(e @ SharedPathError::Link { .. }) => e,
        looked => return looked,
    };
    let today = bound_spelling(collection);
    match own.strip_prefix(collection) {
        Ok(below) if today.as_deref().unwrap_or(collection) == at_start => {
            proxenos_ipc::resolve_shared_path(&at_start.join(below))
        }
        _ => Err(refusal),
    }
}

/// The collection's other spelling, if it has one: its canonical form, which
/// `check_supplied_paths` tests beside the configured one (the runtime-dir
/// precedent). The collection may not exist yet (it is made on first
/// launch), so this canonicalizes its deepest existing ancestor and appends
/// the rest.
fn canonical_spelling(collection: &Path) -> Option<PathBuf> {
    let mut existing = collection;
    let mut rest = Vec::new();
    let canonical = loop {
        if let Ok(c) = std::fs::canonicalize(existing) {
            break c;
        }
        rest.push(existing.file_name()?);
        existing = existing.parent()?;
    };
    let spelled = rest
        .iter()
        .rev()
        .fold(canonical, |acc, part| acc.join(part));
    (spelled != collection).then_some(spelled)
}

/// The recipe `id`'s harness folder in `collection` if it exists as a real
/// directory — what a remove reports as kept (the daemon never deletes it).
pub(crate) fn kept_payload(collection: &Path, id: &RecipeId) -> Option<PathBuf> {
    let payload = pure::payload_path(collection, id);
    std::fs::symlink_metadata(&payload)
        .ok()
        .filter(std::fs::Metadata::is_dir)
        .map(|_| payload)
}

/// Create or adopt `payload` = `<collection>/<recipe id>/harness`, no-follow at
/// each of the three levels; returns whether any level was created. The two
/// upper levels are the image directory's ([`prepare_image_dir`]).
pub(crate) fn prepare(payload: &Path) -> Result<bool, HarnessFolderError> {
    let upper = prepare_image_dir(payload)?;
    let leaf = create_or_adopt(payload)?;
    Ok(upper.collection || upper.recipe_dir || leaf)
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

/// The per-daemon exclusivity map: a payload's name (module docs) → its holder. Entries are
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

    fn rid(n: u128) -> RecipeId {
        RecipeId(uuid::Uuid::from_u128(n))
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
            let err = plan_payload(&collection, &rid(1), state.as_deref(), &runtime).unwrap_err();
            assert!(matches!(err, HarnessFolderError::Placement { .. }), "{err}");
        }
        // A sibling state dir (selfhost's `~/.proxenos/selfhost/state`) is fine.
        let selfhost = tmp.path().join(".proxenos/selfhost/state");
        assert_eq!(
            plan_payload(&collection, &rid(1), Some(&selfhost), &[]).unwrap(),
            collection
                .join("00000000-0000-0000-0000-000000000001")
                .join("harness")
        );
    }

    /// release-readiness harness image: the image sits in the recipe's own
    /// directory, behind the folder's placement check, `.vhdx` on Windows.
    #[test]
    fn plan_image_places_the_image_beside_the_folder() {
        let tmp = TempDir::new().unwrap();
        let collection = tmp.path().join(".proxenos").join("recipes");
        let image = plan_image(&collection, &rid(1), false, None, &[]).unwrap();
        assert_eq!(
            image,
            collection
                .join("00000000-0000-0000-0000-000000000001")
                .join("harness_image")
        );
        assert!(
            plan_image(&collection, &rid(1), true, None, &[])
                .unwrap()
                .ends_with("harness_image.vhdx")
        );
        let err = plan_image(&collection, &rid(1), false, Some(&collection), &[]).unwrap_err();
        assert!(matches!(err, HarnessFolderError::Placement { .. }), "{err}");
    }

    /// The image's directory is created private, two levels, and the image
    /// FILE is never created here (the backend's, per tier); a later launch
    /// adopts the directory and leaves what is in it alone.
    #[test]
    fn prepare_image_dir_creates_the_directory_never_the_file() {
        let tmp = TempDir::new().unwrap();
        let image = tmp.path().join("home/.proxenos/recipes/rid/harness_image");
        let both = CreatedLevels {
            collection: true,
            recipe_dir: true,
        };
        let neither = CreatedLevels {
            collection: false,
            recipe_dir: false,
        };
        assert_eq!(
            prepare_image_dir(&image).unwrap(),
            both,
            "first launch creates"
        );
        assert!(!image.exists(), "the file is the backend's");
        std::fs::write(&image, b"").unwrap();
        assert_eq!(
            prepare_image_dir(&image).unwrap(),
            neither,
            "a later launch adopts"
        );
        assert!(image.exists(), "the image is kept as is");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            for level in [
                image.parent().unwrap(),
                image.parent().unwrap().parent().unwrap(),
            ] {
                let mode = std::fs::metadata(level).unwrap().permissions().mode() & 0o777;
                assert_eq!(mode, 0o700, "{}", level.display());
            }
        }
    }

    /// owed release-readiness/t4/12: each level reports its own creation,
    /// so a launch knows which recipe directory is its own to remove.
    #[test]
    fn prepare_image_dir_reports_each_level_it_created() {
        let tmp = TempDir::new().unwrap();
        let collection = tmp.path().join("home/.proxenos/recipes");
        private_dirs(&collection);
        let image = collection.join("rid/harness_image");
        assert_eq!(
            prepare_image_dir(&image).unwrap(),
            CreatedLevels {
                collection: false,
                recipe_dir: true,
            },
            "the collection is adopted, the recipe's directory is new"
        );
    }

    /// owed release-readiness/t4/12: after a refused create, only the
    /// recipe directory this launch made is removed, and only while empty;
    /// the collection always stays.
    #[test]
    fn a_refused_launch_removes_only_the_recipe_dir_it_created() {
        let made = CreatedLevels {
            collection: true,
            recipe_dir: true,
        };
        let tmp = TempDir::new().unwrap();

        // Made by this launch and empty: removed; the collection stays.
        let image = tmp.path().join("a/recipes/rid/harness_image");
        assert_eq!(prepare_image_dir(&image).unwrap(), made);
        assert!(remove_created_recipe_dir(&image, made).unwrap());
        assert!(!image.parent().unwrap().exists());
        assert!(image.parent().unwrap().parent().unwrap().is_dir());

        // Made by this launch but no longer empty: kept, its file untouched.
        // The file stays open across the removal, as a backend may hold it;
        // the caller tells this refusal from the others by its kind.
        let image = tmp.path().join("b/recipes/rid/harness_image");
        assert_eq!(prepare_image_dir(&image).unwrap(), made);
        std::fs::write(&image, b"image bytes").unwrap();
        let held = std::fs::File::open(&image).unwrap();
        assert_eq!(
            remove_created_recipe_dir(&image, made).unwrap_err().kind(),
            io::ErrorKind::DirectoryNotEmpty
        );
        drop(held);
        assert_eq!(std::fs::read(&image).unwrap(), b"image bytes");

        // Adopted (it existed before the launch) and empty: kept.
        let image = tmp.path().join("c/recipes/rid/harness_image");
        private_dirs(image.parent().unwrap());
        let adopted = prepare_image_dir(&image).unwrap();
        assert!(!adopted.recipe_dir);
        assert!(!remove_created_recipe_dir(&image, adopted).unwrap());
        assert!(image.parent().unwrap().is_dir());
    }

    #[cfg(unix)]
    #[test]
    fn prepare_image_dir_refuses_a_linked_recipe_directory() {
        let tmp = TempDir::new().unwrap();
        let elsewhere = tmp.path().join("elsewhere");
        private_dirs(&elsewhere);
        let collection = tmp.path().join("recipes");
        private_dirs(&collection);
        std::os::unix::fs::symlink(&elsewhere, collection.join("rid")).unwrap();
        let err = prepare_image_dir(&collection.join("rid/harness_image")).unwrap_err();
        assert!(
            matches!(err, HarnessFolderError::NotAdoptable { .. }),
            "{err}"
        );
    }

    /// H1 for the image: the in-use refusal names the holder and the destroy
    /// command; every other re-cast refusal drops the folder's "explicit
    /// harness path" way out, which an image tier refuses.
    #[test]
    fn image_refusals_name_the_destroy_command_and_never_an_explicit_path() {
        let holder = SandboxId(uuid::Uuid::from_u128(9));
        let path = PathBuf::from("/c/rid/harness_image");
        let in_use = for_image(HarnessFolderError::InUse {
            path: path.clone(),
            holder,
        });
        let text = in_use.to_string();
        assert!(
            matches!(in_use, HarnessFolderError::ImageInUse { .. }),
            "{text}"
        );
        assert!(
            text.contains(&format!("proxenos-test-client sandbox destroy {holder}")),
            "{text}"
        );
        let every_folder_refusal = [
            HarnessFolderError::CollectionUnavailable(CollectionUnavailable::NoHome),
            HarnessFolderError::Placement {
                collection: path.clone(),
                which: "state directory",
                dir: path.clone(),
            },
            HarnessFolderError::NotAdoptable {
                path: path.clone(),
                why: "it is a link",
            },
            HarnessFolderError::NotPrivate {
                path: path.clone(),
                mode: 0o755,
                created_here: false,
            },
            HarnessFolderError::NotPrivate {
                path: path.clone(),
                mode: 0o755,
                created_here: true,
            },
            HarnessFolderError::LaunchInProgress { path: path.clone() },
            HarnessFolderError::InUse {
                path: path.clone(),
                holder,
            },
            HarnessFolderError::HolderUnconfirmed {
                path: path.clone(),
                holder,
                reason: "store".into(),
            },
        ];
        for err in every_folder_refusal {
            let text = for_image(err).to_string();
            assert!(!text.contains("explicit harness path"), "{text}");
        }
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
    fn prepare_refuses_a_collection_that_is_a_file() {
        let tmp = TempDir::new().unwrap();
        let collection = tmp.path().join("recipes");
        std::fs::write(&collection, b"").unwrap();
        let err = prepare(&pure::payload_path(&collection, &rid(1))).unwrap_err();
        assert!(
            matches!(err, HarnessFolderError::NotAdoptable { .. }),
            "{err}"
        );
    }

    // ---- release-readiness T13 (R-12): the collection refusal ----------

    fn refusal(paths: &[(MountRole, &str)]) -> Result<(), HarnessFolderError> {
        let spellings = [
            PathBuf::from("/home/op/.proxenos/recipes"),
            PathBuf::from("/var/home/op/.proxenos/recipes"),
        ];
        let own = pure::payload_path(&spellings[0], &rid(7));
        let host_paths: Vec<(MountRole, PathBuf)> = paths
            .iter()
            .map(|(role, p)| (*role, PathBuf::from(p)))
            .collect();
        check_supplied_paths(&spellings, &own, &host_paths)
    }

    const OWN: &str = "/home/op/.proxenos/recipes/00000000-0000-0000-0000-000000000007/harness";
    const OTHER: &str = "/home/op/.proxenos/recipes/00000000-0000-0000-0000-000000000008/harness";

    #[test]
    fn a_path_outside_the_collection_and_the_own_folder_pass() {
        assert!(refusal(&[(MountRole::Workspace, "/home/op/code")]).is_ok());
        assert!(refusal(&[(MountRole::Workspace, "/home/op/.proxenos/selfhost")]).is_ok());
        assert!(refusal(&[(MountRole::Harness, OWN), (MountRole::Workspace, "/srv/w")]).is_ok());
    }

    #[test]
    fn any_role_inside_the_collection_is_refused_but_the_own_harness() {
        // Another recipe's folder, through the workspace role or the harness one.
        assert!(matches!(
            refusal(&[(MountRole::Workspace, OTHER)]),
            Err(HarnessFolderError::ManagedCollectionPath {
                role: "workspace",
                ..
            })
        ));
        assert!(matches!(
            refusal(&[(MountRole::Harness, OTHER)]),
            Err(HarnessFolderError::ForeignManagedPath { .. })
        ));
        // Q2: the OWN folder through a role other than harness.
        assert!(matches!(
            refusal(&[(MountRole::Workspace, OWN)]),
            Err(HarnessFolderError::ManagedCollectionPath { .. })
        ));
        // Below or beside the own folder (a planted link, the lease/image).
        for near in [
            "/home/op/.proxenos/recipes/00000000-0000-0000-0000-000000000007/harness/x",
            "/home/op/.proxenos/recipes/00000000-0000-0000-0000-000000000007",
            "/home/op/.proxenos/recipes",
        ] {
            assert!(
                matches!(
                    refusal(&[(MountRole::Harness, near)]),
                    Err(HarnessFolderError::ForeignManagedPath { .. })
                ),
                "{near}"
            );
        }
    }

    #[test]
    fn a_path_containing_the_collection_is_refused_for_every_role() {
        for ancestor in ["/home/op", "/home/op/.proxenos", "/home", "/"] {
            for role in [MountRole::Workspace, MountRole::Harness] {
                let err = refusal(&[(role, ancestor)]).unwrap_err();
                assert!(
                    matches!(err, HarnessFolderError::ContainsCollection { .. }),
                    "{ancestor}: {err}"
                );
                assert!(
                    err.to_string()
                        .contains("choose a folder that does not contain"),
                    "{err}"
                );
            }
        }
    }

    #[test]
    fn the_canonical_spelling_is_tested_and_never_exempts() {
        // Inside, and containing, the collection by its OTHER spelling only.
        assert!(matches!(
            refusal(&[(MountRole::Workspace, "/var/home/op/.proxenos/recipes/x")]),
            Err(HarnessFolderError::ManagedCollectionPath { .. })
        ));
        assert!(matches!(
            refusal(&[(MountRole::Workspace, "/var/home/op")]),
            Err(HarnessFolderError::ContainsCollection { .. })
        ));
        // The own folder named by the canonical spelling: refused with the
        // expected (configured) path, never bound unreserved.
        let err = refusal(&[(
            MountRole::Harness,
            "/var/home/op/.proxenos/recipes/00000000-0000-0000-0000-000000000007/harness",
        )])
        .unwrap_err();
        assert!(
            matches!(&err, HarnessFolderError::ForeignManagedPath { expected } if expected == Path::new(OWN)),
            "{err}"
        );
    }

    #[test]
    fn the_refusal_is_lexical() {
        // `..` collapses lexically into the collection, then is refused.
        assert!(matches!(
            refusal(&[(MountRole::Workspace, "/home/op/x/../.proxenos/recipes/y")]),
            Err(HarnessFolderError::ManagedCollectionPath { .. })
        ));
    }

    #[test]
    fn the_canonical_spelling_resolves_the_deepest_existing_ancestor() {
        let tmp = TempDir::new().unwrap();
        let real = tmp.path().join("real");
        std::fs::create_dir(&real).unwrap();
        #[cfg(unix)]
        {
            let link = tmp.path().join("link");
            std::os::unix::fs::symlink(&real, &link).unwrap();
            // The collection does not exist yet: its existing ancestor is
            // resolved and the rest appended.
            let collection = link.join(".proxenos").join("recipes");
            let canonical = canonical_spelling(&collection).expect("an alias");
            assert_eq!(
                canonical,
                std::fs::canonicalize(&real)
                    .unwrap()
                    .join(".proxenos")
                    .join("recipes")
            );
        }
        // A spelling that is already canonical has no other.
        let plain = std::fs::canonicalize(&real).unwrap().join("recipes");
        assert_eq!(canonical_spelling(&plain), None);
    }

    #[test]
    fn a_kept_payload_is_reported_only_when_it_is_a_directory() {
        let tmp = TempDir::new().unwrap();
        let collection = tmp.path().join("recipes");
        assert_eq!(kept_payload(&collection, &rid(3)), None);
        let payload = pure::payload_path(&collection, &rid(3));
        std::fs::create_dir_all(&payload).unwrap();
        assert_eq!(kept_payload(&collection, &rid(3)), Some(payload));
    }
}
