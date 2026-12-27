// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! Owner-only custody of a small secret file: the check before it is read, and
//! the create that never replaces one. The mesh keys (`proxenos-mesh`
//! `keyfile.rs`, whose module docs state the custody equivalence between unix
//! and Windows) and the host listener's key (`http_listen_key`) are its callers.

use std::io::Write;
use std::path::Path;

/// Why a secret file could not be checked or created. A caller with words of
/// its own for its file maps the variants; these name it "key file".
#[derive(Debug, thiserror::Error)]
pub enum OwnerOnlyError {
    /// Reading, creating, or renaming the key file failed.
    #[error("key file io at {path}: {source}")]
    Io {
        /// The offending path.
        path: String,
        /// The underlying error.
        source: std::io::Error,
    },
    /// The key file is readable beyond its owner — refused wholesale (the
    /// sshd posture). Unix: group/world bits set; fix the mode (0600).
    /// Windows: the DACL grants a principal beyond owner/SYSTEM/
    /// Administrators; fix the ACL or re-provision. The custody equivalence
    /// is in `proxenos-mesh`'s `keyfile.rs`; the fields are per-platform
    /// because the unix evidence is a mode word and the Windows evidence is a
    /// principal — a sentinel in the other field would be a field that lies.
    #[cfg_attr(
        unix,
        error("key file at {path} is group/world-accessible (mode {mode:o}); refusing")
    )]
    #[cfg_attr(
        windows,
        error(
            "key file at {path} is accessible to {principal} beyond owner/SYSTEM/Administrators; refusing"
        )
    )]
    InsecurePermissions {
        /// The offending path.
        path: String,
        /// The observed permission bits.
        #[cfg(unix)]
        mode: u32,
        /// The offending principal, rendered `NAME (SID)` (the SID is always
        /// present — account names are locale-dependent).
        #[cfg(windows)]
        principal: String,
    },
    /// The key file is owned by someone who can rewrite or re-grant it —
    /// refused wholesale, as a mode beyond the owner is. Unix: a user other
    /// than the process's effective user; fix the owner (chown it to the
    /// user the service runs as) or re-provision. Windows (owed
    /// release-readiness/t9/111): an owner outside the trusted files' set
    /// (the daemon's account, SYSTEM, Administrators); fix it, from an
    /// elevated prompt, with `icacls "<path>" /setowner *<daemon-account-sid>`
    /// (the message prints it filled in, and says the next load also refuses
    /// a DACL that still lets another account in) or re-provision.
    #[cfg(any(unix, windows))]
    #[cfg_attr(
        unix,
        error(
            "key file at {path} is owned by uid {owner}, not this process's user (uid {euid}); refusing"
        )
    )]
    #[cfg_attr(
        windows,
        error(
            "key file at {path} is owned by {owner}, not this process's account, SYSTEM or Administrators; refusing. Fixing the owner may not be enough: the next load also refuses the file if its permissions let another account in, and names that account. Make this process's account its owner, from an elevated prompt: icacls \"{path}\" /setowner *{account}"
        )
    )]
    ForeignOwner {
        /// The offending path.
        path: String,
        /// The file's owner: a uid.
        #[cfg(unix)]
        owner: u32,
        /// The file's owner, `NAME (SID)`, the SID always present, as in
        /// `InsecurePermissions`.
        #[cfg(windows)]
        owner: String,
        /// This process's account SID, the owner the printed fix sets.
        #[cfg(windows)]
        account: String,
        /// The process's effective user.
        #[cfg(unix)]
        euid: u32,
    },
    /// macOS (owed release-readiness/t9/110): the key file carries an
    /// extended access entry that ALLOWS access, its own or inherited. Such
    /// an entry grants access in addition to the mode (acl(3)), so a 0600
    /// file can still let another user in; refused like a mode beyond the
    /// owner. Deny entries pass. Fix: remove the file's entries.
    #[cfg(target_os = "macos")]
    #[error(
        "key file at {path} carries an extended access entry allowing access its mode does \
         not show; refusing. Remove the file's entries: chmod -N '{path}'"
    )]
    ExtendedAllowEntry {
        /// The offending path.
        path: String,
    },
    /// macOS (owed release-readiness/t9/110): a new key file, opened
    /// owner-only, came with an extended allow entry inherited from its
    /// directory; it is removed before any secret byte is written. Fix:
    /// remove the directory's entries.
    #[cfg(target_os = "macos")]
    #[error(
        "a new key file at {path} inherited an extended access entry allowing access from \
         {dir}; refusing, and nothing was written. Remove the entries of the directory \
         and of everything in it: chmod -R -N '{dir}'"
    )]
    InheritedAllowEntry {
        /// The key's path.
        path: String,
        /// The directory it inherits from.
        dir: String,
    },
}

impl OwnerOnlyError {
    pub(crate) fn io(path: &Path, source: std::io::Error) -> Self {
        Self::Io {
            path: path.display().to_string(),
            source,
        }
    }
}

/// The sshd-posture refusal: a key file readable beyond its owner is never
/// read (the custody equivalence in `proxenos-mesh`'s `keyfile.rs`), nor on
/// unix one owned by another user, nor on Windows one owned outside the
/// daemon's account, SYSTEM and Administrators. Check-then-read has the same
/// TOCTOU shape on both platforms (`metadata`/ACL read, then a fresh open) —
/// deliberate parity with the unix arm, not a Windows gap.
pub fn check_owner_only(path: &Path, meta: &std::fs::Metadata) -> Result<(), OwnerOnlyError> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        check_unix(path, meta.mode(), meta.uid(), rustix::process::geteuid())?;
    }
    // After the mode and owner, which do not show an extended entry.
    #[cfg(target_os = "macos")]
    {
        let file = std::fs::File::open(path).map_err(|e| OwnerOnlyError::io(path, e))?;
        if crate::has_extended_allow_entry(&file).map_err(|e| OwnerOnlyError::io(path, e))? {
            return Err(OwnerOnlyError::ExtendedAllowEntry {
                path: path.display().to_string(),
            });
        }
    }
    #[cfg(windows)]
    {
        // ACLs live on the file's security descriptor, not in `Metadata` —
        // the callers' stat result is only their existence probe here.
        let _ = meta;
        // The owner first, as the trusted files' rule judges it: an owner can
        // rewrite the DACL, and the DACL check below tolerates the owner.
        if let Some(owner) =
            crate::file_owner_refused(path).map_err(|e| OwnerOnlyError::io(path, e))?
        {
            return Err(OwnerOnlyError::ForeignOwner {
                path: path.display().to_string(),
                owner,
                account: crate::current_process_user_sid()
                    .map_err(|e| OwnerOnlyError::io(path, e))?,
            });
        }
        if let Some(principal) =
            crate::acl_grants_beyond_owner(path).map_err(|e| OwnerOnlyError::io(path, e))?
        {
            return Err(OwnerOnlyError::InsecurePermissions {
                path: path.display().to_string(),
                principal,
            });
        }
    }
    #[cfg(not(any(unix, windows)))]
    compile_error!(
        "owner-only custody is unimplemented on this target: owner_only.rs enforces 0600 on \
         unix and an owner-only DACL on Windows. A new target must add its arm here - \
         never fall through to Ok(())."
    );
    Ok(())
}

/// [`check_owner_only`]'s rule on an open file, judged on the handle that its
/// bytes are then read from.
#[cfg(unix)]
pub(crate) fn check_open_file(path: &Path, file: &std::fs::File) -> Result<(), OwnerOnlyError> {
    use std::os::unix::fs::MetadataExt;
    let meta = file.metadata().map_err(|e| OwnerOnlyError::io(path, e))?;
    check_unix(path, meta.mode(), meta.uid(), rustix::process::geteuid())?;
    #[cfg(target_os = "macos")]
    if crate::has_extended_allow_entry(file).map_err(|e| OwnerOnlyError::io(path, e))? {
        return Err(OwnerOnlyError::ExtendedAllowEntry {
            path: path.display().to_string(),
        });
    }
    Ok(())
}

/// The unix rule on a file's `mode` and `owner` for a process whose
/// effective user is `euid`: no group/world bit (checked first), and the
/// owner is `euid` itself. Root is not also accepted: a root process's
/// own files pass, and a non-root process reads a root-owned key only
/// through a grant beyond its mode, the case this refuses.
#[cfg(unix)]
pub fn check_unix(
    path: &Path,
    mode: u32,
    owner: u32,
    euid: rustix::process::Uid,
) -> Result<(), OwnerOnlyError> {
    if mode & 0o077 != 0 {
        return Err(OwnerOnlyError::InsecurePermissions {
            path: path.display().to_string(),
            mode: mode & 0o777,
        });
    }
    if owner != euid.as_raw() {
        return Err(OwnerOnlyError::ForeignOwner {
            path: path.display().to_string(),
            owner,
            euid: euid.as_raw(),
        });
    }
    Ok(())
}

/// Persist `bytes` at `path`, owner-only from creation. `Ok(false)` when a file
/// is at `path` already, or appears there meanwhile: it is never replaced. The
/// directory must exist. The bytes go through a temporary sibling (`path` with
/// the extension `key.tmp`), which is never replaced either: one that is there,
/// from a second creation at the same time or a crash before its removal, is an
/// `Io` error that names it.
pub fn create_owner_only(path: &Path, bytes: &[u8]) -> Result<bool, OwnerOnlyError> {
    create_owner_only_seams(
        path,
        bytes,
        &|from, to| std::fs::hard_link(from, to),
        &write_and_sync,
    )
}

/// [`create_owner_only`] for a file that a trusted-file read
/// (`read_trusted_file_and_dir`) must admit later. On Windows it grants this
/// process's ACCOUNT, not the file's owner, which for an elevated process is
/// `BUILTIN\\Administrators` and would be refused ([`crate::create_custody_file`]).
/// Elsewhere the two are the same.
pub(crate) fn create_custody(path: &Path, bytes: &[u8]) -> Result<bool, OwnerOnlyError> {
    #[cfg(windows)]
    let open: Open<'_> = &|path| crate::create_custody_file(path);
    #[cfg(not(windows))]
    let open: Open<'_> = &open_owner_only;
    create_by(
        path,
        bytes,
        open,
        &|from, to| std::fs::hard_link(from, to),
        &write_and_sync,
    )
}

/// The sibling that a file's bytes are written to before it takes `path`.
pub(crate) fn temporary(path: &Path) -> std::path::PathBuf {
    path.with_extension("key.tmp")
}

/// The create-new open of an owner-only file.
type Open<'a> = &'a dyn Fn(&Path) -> std::io::Result<std::fs::File>;
/// The hard link that puts the finished file at its name.
pub type Link<'a> = &'a dyn Fn(&Path, &Path) -> std::io::Result<()>;
/// The write and sync of all the bytes.
pub type WriteAll<'a> = &'a dyn Fn(&mut std::fs::File, &[u8]) -> std::io::Result<()>;

/// [`create_owner_only`] with the hard link and each file's write and sync as
/// seams: the tests make a link fail, or a write fail part-way, as a full disk
/// does.
pub fn create_owner_only_seams(
    path: &Path,
    bytes: &[u8],
    link: Link<'_>,
    write: WriteAll<'_>,
) -> Result<bool, OwnerOnlyError> {
    create_by(path, bytes, &open_owner_only, link, write)
}

fn create_by(
    path: &Path,
    bytes: &[u8],
    open: Open<'_>,
    link: Link<'_>,
    write: WriteAll<'_>,
) -> Result<bool, OwnerOnlyError> {
    // Custody at creation: `<path>.tmp` is written owner-only before the
    // first secret byte lands (unix 0600 at open(2); Windows a share-nothing
    // handle with the protected owner-only DACL), then hard-linked to `path`,
    // which never replaces a file and is the same file, DACL included.
    let tmp = temporary(path);
    write_new_owner_only(&tmp, path, bytes, open, write)?;
    let linked = link(&tmp, path);
    let removed = std::fs::remove_file(&tmp);
    // Only a file system with no hard links answers these (macOS exFAT
    // answers ENOTSUP, measured). Linux's link(2) gives EPERM for one too, as
    // vfat, which has no link operation (read, not measured). Its other three
    // EPERM causes (a directory, another owner's file under
    // protected_hardlinks, a file marked immutable or append-only) do not fit
    // the temp, our own file just created, and the in-place path never
    // replaces a key either way. Elsewhere EPERM means other things, so it
    // stays Linux only. Windows has no such code here, so no link
    // error there takes the in-place path; an existing key is still loaded.
    #[cfg(unix)]
    let no_hard_links = |e: &std::io::Error| {
        e.raw_os_error().is_some_and(|code| {
            code == libc::ENOTSUP
                || code == libc::EOPNOTSUPP
                || (cfg!(target_os = "linux") && code == libc::EPERM)
        })
    };
    #[cfg(not(unix))]
    let no_hard_links = |_: &std::io::Error| false;
    let placed = match linked {
        Ok(()) => Ok(true),
        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => Ok(false),
        // No hard link here: create the key at its name directly,
        // create-new, so still never a replace. A write cut short leaves a
        // file the load path refuses as malformed.
        Err(e) if no_hard_links(&e) => match write_new_owner_only(path, path, bytes, open, write) {
            Err(OwnerOnlyError::Io { source, .. })
                if source.kind() == std::io::ErrorKind::AlreadyExists =>
            {
                Ok(false)
            }
            other => other.map(|()| true),
        },
        // Any other link error is returned, never hidden behind a write in
        // place: the temp is removed and nothing is at the key's name.
        Err(e) => Err(OwnerOnlyError::io(path, e)),
    };
    match placed {
        // The link step failed (or the write in place after it): its error
        // is the cause, and a temp that could not be removed is named on it,
        // never hidden behind it.
        Err(OwnerOnlyError::Io { path, source }) => Err(OwnerOnlyError::Io {
            path,
            source: left_behind(source, &tmp, removed),
        }),
        // Not `Io`: on macOS, `InheritedAllowEntry` (the new file inherited
        // an allow entry). The removal's error comes first, as before.
        Err(other) => {
            removed.map_err(|e| OwnerOnlyError::io(&tmp, e))?;
            Err(other)
        }
        Ok(placed) => {
            removed.map_err(|e| OwnerOnlyError::io(&tmp, e))?;
            Ok(placed)
        }
    }
}

/// `err`, the failed step's error, after the removal of `left`, a file this
/// creation made: when that removal failed too (other than NotFound, a file
/// already gone), the error says the file was left and to delete it, with
/// `err` underneath. Its kind stays `err`'s, which the in-place branch
/// matches on.
fn left_behind(err: std::io::Error, left: &Path, removal: std::io::Result<()>) -> std::io::Error {
    match removal {
        Ok(()) => err,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => err,
        Err(e) => std::io::Error::new(
            err.kind(),
            format!(
                "{} was left, since removing it failed ({e}); delete it by hand: {err}",
                left.display()
            ),
        ),
    }
}

/// Create `path` (it must not exist) for its owner only, from the open itself.
fn open_owner_only(path: &Path) -> std::io::Result<std::fs::File> {
    #[cfg(unix)]
    {
        let mut opts = std::fs::OpenOptions::new();
        opts.write(true).create_new(true);
        std::os::unix::fs::OpenOptionsExt::mode(&mut opts, 0o600);
        opts.open(path)
    }
    #[cfg(windows)]
    crate::create_owner_only_file(path)
}

/// Create `path` (it must not exist) owner-only from creation, write `bytes`
/// and sync. On a failed write the file this call created is removed, and a
/// removal that fails too is named on the error ([`left_behind`]). `key` is
/// the key's own path, which a refusal names (`path` may be its temp).
fn write_new_owner_only(
    path: &Path,
    key: &Path,
    bytes: &[u8],
    open: Open<'_>,
    write: WriteAll<'_>,
) -> Result<(), OwnerOnlyError> {
    // Only the macOS ACL refusal names it.
    #[cfg(not(target_os = "macos"))]
    let _ = key;
    let mut file = open(path).map_err(|e| OwnerOnlyError::io(path, e))?;
    // The mode is 0600 from the open, but on macOS the new file also takes a
    // copy of each inheritable entry of its directory, allow entries
    // included (measured: module docs of `macos_acl`). So it is judged here,
    // before the first secret byte, and removed if it fails.
    #[cfg(target_os = "macos")]
    {
        let refusal = match crate::has_extended_allow_entry(&file) {
            Ok(false) => None,
            // Named by the key's path, not the temp's (`key` is `path` or
            // its sibling, so the directory is the same).
            Ok(true) => Some(OwnerOnlyError::InheritedAllowEntry {
                path: key.display().to_string(),
                // A bare file name's parent is the empty path, which the
                // pasted fix could not name: the current directory then.
                dir: key
                    .parent()
                    .filter(|dir| !dir.as_os_str().is_empty())
                    .unwrap_or_else(|| Path::new("."))
                    .display()
                    .to_string(),
            }),
            Err(e) => Some(OwnerOnlyError::io(path, e)),
        };
        if let Some(refusal) = refusal {
            drop(file);
            let removed = std::fs::remove_file(path);
            if removed.is_err() {
                let cause = std::io::Error::other(refusal.to_string());
                return Err(OwnerOnlyError::io(path, left_behind(cause, path, removed)));
            }
            return Err(refusal);
        }
    }
    // Closed before any cleanup: with the share-nothing Windows handle open,
    // even our own by-name remove_file would fail.
    let written = write(&mut file, bytes);
    drop(file);
    if let Err(e) = written {
        let removed = std::fs::remove_file(path);
        return Err(OwnerOnlyError::io(path, left_behind(e, path, removed)));
    }
    Ok(())
}

/// The real write: all of `bytes`, then a sync.
pub fn write_and_sync(file: &mut std::fs::File, bytes: &[u8]) -> std::io::Result<()> {
    file.write_all(bytes).and_then(|()| file.sync_all())
}
