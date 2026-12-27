// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! The host path of a folder or file that a sandbox is given: every part of
//! it is looked at once, and a link in it is refused, its target named.
//!
//! A sandbox that may write in a folder can leave a link there, and it is the
//! user's own like every file the sandbox makes. So a link is followed only
//! where no sandbox can have put it or moved it to: root owns the link, the
//! folder that holds it and every folder above, and nobody else may write in any
//! of them (`/tmp` and `/var` on macOS, `/home` on some Linux systems). Windows
//! has no such rule: every symbolic link, junction and mounted volume is refused
//! there.
//!
//! The look is made once. It does not hold the path: a caller that opens it
//! later opens what is there then.

use std::ffi::OsString;
use std::fmt::Write as _;
use std::io;
use std::path::{Component, Path, PathBuf};
use std::time::Duration;

/// As many links as Linux follows in one path (`MAXSYMLINKS`).
const MAX_LINKS: u32 = 40;

/// How long a caller waits for one path that is shared: for the look at it, and
/// for the open of it where the backend opens the folder itself. A sleeping disk
/// or an automount takes some seconds; a network mount whose server is gone may
/// never answer.
pub const SHARED_PATH_LIMIT: Duration = Duration::from_secs(30);

/// How many looks can be under way at once in one daemon, and, counted apart, how
/// many opens, or second looks where the backend opens nothing itself. One that
/// never gets an answer keeps its thread, and the pool those threads come from
/// (512 by tokio's default) also serves the rest of the daemon.
pub const SHARED_PATH_PLACES: usize = 64;

/// Why a host path is not shared.
#[derive(Debug, thiserror::Error)]
pub enum SharedPathError {
    /// The path is a link, or goes through one.
    #[error("{}", link_refusal(path, link, target))]
    Link {
        /// The path as given.
        path: PathBuf,
        /// The link: the path itself, or a part of it.
        link: PathBuf,
        /// What the link points to.
        target: PathBuf,
    },
    /// A part of the path could not be looked at.
    #[error(
        "cannot share \"{}\" with the sandbox: \"{}\" cannot be checked: {source}",
        printable(path),
        printable(part)
    )]
    Unreadable {
        /// The path as given.
        path: PathBuf,
        /// The part that could not be looked at.
        part: PathBuf,
        /// What the look answered.
        source: io::Error,
    },
}

/// The refusal of a link. `target` may be text that a sandbox chose.
fn link_refusal(path: &Path, link: &Path, target: &Path) -> String {
    let what = if path.components().eq(link.components()) {
        "it is".to_string()
    } else {
        format!("\"{}\" in it is", printable(link))
    };
    format!(
        "cannot share \"{}\" with the sandbox: {what} a link to \"{}\". Proxenos does not \
         follow this link. If you made the link, share the folder or file it points to. If you \
         did not, check what put it there.",
        printable(path),
        printable(target)
    )
}

/// `path` for a message: a quote and every character that does not print is
/// escaped, a backslash is not.
fn printable(path: &Path) -> String {
    let mut text = String::new();
    for c in path.to_string_lossy().chars() {
        match c {
            '\\' | '\'' => text.push(c),
            // Writing to a `String` does not fail.
            _ => {
                let _ = write!(text, "{}", c.escape_debug());
            }
        }
    }
    text
}

/// What one look saw at a path.
enum Found {
    Folder,
    /// A file, or anything else that has nothing below it.
    File,
    Link(Link),
}

/// A link, as one look saw it.
#[derive(Debug, Clone)]
struct Link {
    target: PathBuf,
    /// Root owns the link itself.
    roots: bool,
}

/// `path` with no link in it, or why it is not shared.
///
/// Links of the system (the module docs) are followed, `..` is resolved as the
/// kernel does, and refused where it is not behind a folder. A path whose end
/// does not exist comes back with that end as given: opening it fails as it
/// would have.
pub fn resolve_shared_path(path: &Path) -> Result<PathBuf, SharedPathError> {
    // A relative path is one below this process's working folder.
    let absolute = std::path::absolute(path).map_err(|source| SharedPathError::Unreadable {
        path: path.to_owned(),
        part: path.to_owned(),
        source,
    })?;
    walk(path, &absolute, look_at, only_root_writes)
}

/// The walk. `look_at` tells what there is at a path, never following a link;
/// `only_root_writes` whether a folder is root's and nobody else may write in it.
fn walk(
    given: &Path,
    absolute: &Path,
    look_at: impl Fn(&Path) -> io::Result<Found>,
    only_root_writes: impl Fn(&Path) -> io::Result<bool>,
) -> Result<PathBuf, SharedPathError> {
    let unreadable = |part: &Path, source: io::Error| SharedPathError::Unreadable {
        path: given.to_owned(),
        part: part.to_owned(),
        source,
    };
    // The parts still to go, the next one last.
    let mut parts: Vec<Part> = Vec::new();
    push_parts(&mut parts, absolute);
    let mut resolved = PathBuf::new();
    let mut links = 0;
    while let Some(part) = parts.pop() {
        let name = match part {
            Part::Start(start) => {
                resolved = start;
                continue;
            }
            // `resolved` holds no link, so its parent is the folder above it.
            Part::Up => {
                resolved.pop();
                continue;
            }
            Part::Name(name) => name,
        };
        let next = resolved.join(name);
        let link = match look_at(&next) {
            Ok(Found::Link(link)) => link,
            Ok(Found::File) if matches!(parts.last(), Some(Part::Up)) => {
                return Err(unreadable(&next, io::ErrorKind::NotADirectory.into()));
            }
            Ok(Found::Folder | Found::File) => {
                resolved = next;
                continue;
            }
            Err(e)
                if matches!(
                    e.kind(),
                    io::ErrorKind::NotFound | io::ErrorKind::NotADirectory
                ) && parts.iter().all(|part| matches!(part, Part::Name(_))) =>
            {
                resolved = next;
                while let Some(Part::Name(name)) = parts.pop() {
                    resolved.push(name);
                }
                return Ok(resolved);
            }
            // A `..` after a missing part is among these: it names no file.
            Err(e) => return Err(unreadable(&next, e)),
        };
        // Who may write in a folder above can move the folders below it, and root's
        // link with them.
        let mut the_systems = link.roots;
        for folder in resolved.ancestors() {
            the_systems =
                the_systems && only_root_writes(folder).map_err(|e| unreadable(folder, e))?;
        }
        if !the_systems {
            return Err(SharedPathError::Link {
                path: given.to_owned(),
                link: next,
                target: target_from(&resolved, &link.target),
            });
        }
        links += 1;
        if links > MAX_LINKS {
            return Err(unreadable(&next, io::Error::other("too many links")));
        }
        push_parts(&mut parts, &link.target);
    }
    Ok(resolved)
}

/// One step of a walk.
enum Part {
    /// Start again here: the root, or a Windows drive or share.
    Start(PathBuf),
    /// `..`
    Up,
    Name(OsString),
}

/// Put `path`'s parts on the stack, its first part on top.
fn push_parts(stack: &mut Vec<Part>, path: &Path) {
    let mut start = PathBuf::new();
    let mut parts = Vec::new();
    for component in path.components() {
        match component {
            Component::Prefix(_) | Component::RootDir => start.push(component),
            Component::CurDir => {}
            Component::ParentDir => parts.push(Part::Up),
            Component::Normal(name) => parts.push(Part::Name(name.to_owned())),
        }
    }
    stack.extend(parts.into_iter().rev());
    if !start.as_os_str().is_empty() {
        stack.push(Part::Start(start));
    }
}

/// `target`, as a link in `holder` names it, as an absolute path. Only the
/// `..` it begins with are resolved: `holder` has no link in it, what follows
/// may have one.
fn target_from(holder: &Path, target: &Path) -> PathBuf {
    let mut shown = holder.to_owned();
    let mut leading = true;
    for component in target.components() {
        match component {
            Component::CurDir => {}
            Component::ParentDir if leading => {
                shown.pop();
            }
            _ => {
                leading = false;
                shown.push(component);
            }
        }
    }
    shown
}

#[cfg(unix)]
fn look_at(path: &Path) -> io::Result<Found> {
    use std::os::unix::fs::MetadataExt as _;
    let meta = std::fs::symlink_metadata(path)?;
    if meta.is_dir() {
        return Ok(Found::Folder);
    }
    if !meta.file_type().is_symlink() {
        return Ok(Found::File);
    }
    Ok(Found::Link(Link {
        target: std::fs::read_link(path)?,
        // Where proxd itself is root, root's links are nobody's in particular.
        roots: meta.uid() == 0 && !rustix::process::geteuid().is_root(),
    }))
}

#[cfg(unix)]
fn only_root_writes(folder: &Path) -> io::Result<bool> {
    use std::os::unix::fs::MetadataExt as _;
    // Not opened: a folder may let everyone through and not be readable (a
    // `/home` of mode 0711).
    let meta = std::fs::symlink_metadata(folder)?;
    // On Linux an access list shows in the group bits, which hold its mask.
    let roots_alone = meta.uid() == 0 && meta.mode() & 0o022 == 0;
    // On macOS it shows on an open folder only.
    #[cfg(target_os = "macos")]
    let roots_alone =
        roots_alone && !crate::has_extended_allow_entry(&std::fs::File::open(folder)?)?;
    Ok(roots_alone)
}

#[cfg(windows)]
fn look_at(path: &Path) -> io::Result<Found> {
    let meta = std::fs::symlink_metadata(path)?;
    // `is_symlink` asks for the name-surrogate bit of the reparse tag: true for
    // a symbolic link, a junction and a mounted volume, false for the
    // placeholder of a cloud folder.
    if !meta.file_type().is_symlink() {
        return Ok(if meta.is_dir() {
            Found::Folder
        } else {
            Found::File
        });
    }
    Ok(Found::Link(Link {
        target: std::fs::read_link(path)?,
        roots: false,
    }))
}

#[cfg(windows)]
fn only_root_writes(_folder: &Path) -> io::Result<bool> {
    Ok(false)
}

#[cfg(test)]
#[path = "shared_path_tests.rs"]
mod tests;
