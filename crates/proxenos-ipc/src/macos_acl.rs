// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! macOS extended access entries (owed release-readiness/t9/110): an entry
//! `chmod +a` adds grants access IN ADDITION to the mode (acl(3)), so a key
//! file or state directory whose mode and owner pass can still let another
//! local user in. The owner-only checks (the mesh key files in
//! `proxenos-mesh`, the state directory in `proxenos-store`) ask this one
//! question and refuse on yes.
//!
//! The rule: ANY entry that is not a deny entry refuses (an allow entry, or
//! a tag this code does not know), a deny entry passes. A deny entry only
//! narrows access, and macOS puts one (`everyone deny delete`) on home
//! folders. No entry's qualifier is read, so there is no user lookup; an
//! allow entry naming the owner itself (redundant, rare) is refused too,
//! stricter than it needs to be. Inherited entries count: a file created in
//! a directory with an inheritable allow entry carries a copy from its
//! creation (measured on macOS 2026-12-15: `chmod +a "nobody allow
//! read,file_inherit"` on a directory, then a file made in it under umask
//! 077 lists `user:nobody inherited allow read`).

use std::ffi::{c_int, c_void};
use std::fs::File;
use std::io;
use std::os::fd::AsRawFd;

/// `acl_t`: an opaque pointer to the working copy libSystem allocates.
type Acl = *mut c_void;
/// `acl_entry_t`: an opaque pointer into that copy.
type AclEntry = *mut c_void;

// <sys/acl.h>. These values are the macOS ABI and do not change.
const ACL_TYPE_EXTENDED: c_int = 0x0000_0100;
const ACL_FIRST_ENTRY: c_int = 0;
const ACL_NEXT_ENTRY: c_int = -1;
const ACL_EXTENDED_DENY: c_int = 2;

// libSystem, linked into every macOS binary; acl(3).
unsafe extern "C" {
    fn acl_get_fd_np(fd: c_int, ty: c_int) -> Acl;
    fn acl_get_entry(acl: Acl, entry_id: c_int, entry: *mut AclEntry) -> c_int;
    fn acl_get_tag_type(entry: AclEntry, tag: *mut c_int) -> c_int;
    fn acl_free(obj: *mut c_void) -> c_int;
}

/// Frees the working copy on every exit path.
struct Owned(Acl);

impl Drop for Owned {
    fn drop(&mut self) {
        // SAFETY: `self.0` is the non-null copy `acl_get_fd_np` returned,
        // freed only here, once; no entry pointer into it outlives this guard.
        unsafe { acl_free(self.0) };
    }
}

/// Whether the open `file` (a file or a directory) carries an extended
/// entry other than a deny entry (an ALLOW entry, or a tag this code does
/// not know), its own or inherited. `Ok(false)` when it carries none, or
/// deny entries only. A walk that fails for any reason but the end of the
/// list is an error, never "no entry". The read is on the handle, so the answer is about
/// the object the caller opened, not whatever its name points at later.
pub fn has_extended_allow_entry(file: &File) -> io::Result<bool> {
    // SAFETY: the descriptor is open for the call (`file` is borrowed);
    // the call only reads it and returns a new copy or null.
    let acl = unsafe { acl_get_fd_np(file.as_raw_fd(), ACL_TYPE_EXTENDED) };
    if acl.is_null() {
        let err = io::Error::last_os_error();
        // ENOENT on a handle means "no extended ACL", not a missing file:
        // the file is open. On exFAT too (measured 2026-12-15, a scratch image).
        return match err.raw_os_error() {
            Some(libc::ENOENT) => Ok(false),
            _ => Err(err),
        };
    }
    let acl = Owned(acl);
    let mut which = ACL_FIRST_ENTRY;
    loop {
        let mut entry: AclEntry = std::ptr::null_mut();
        // SAFETY: `acl.0` is a live copy (freed only by the guard's drop);
        // `entry` is a valid out-pointer for the call.
        if unsafe { acl_get_entry(acl.0, which, &mut entry) } != 0 {
            let err = io::Error::last_os_error();
            // -1 with EINVAL past the last entry: every entry has been read.
            // With a valid copy in hand that is the only EINVAL; any other
            // errno is an error, never "no entry". No call here can make
            // acl_get_entry fail otherwise, so this arm is not pinned.
            return match err.raw_os_error() {
                Some(libc::EINVAL) => Ok(false),
                _ => Err(err),
            };
        }
        which = ACL_NEXT_ENTRY;
        let mut tag: c_int = 0;
        // SAFETY: `entry` points into the live copy, just returned by
        // `acl_get_entry`; `tag` is a valid out-pointer.
        if unsafe { acl_get_tag_type(entry, &mut tag) } != 0 {
            return Err(io::Error::last_os_error());
        }
        // Only a deny entry passes: an allow entry refuses, and so does an
        // undefined or unknown tag (fail closed). No call here can make an
        // entry whose tag is neither, so that arm is not pinned.
        if tag != ACL_EXTENDED_DENY {
            return Ok(true);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;
    use std::process::Command;

    /// Add one extended entry with `chmod +a`. Its output is not read; only
    /// its exit status.
    pub(crate) fn add_entry(path: &Path, entry: &str) {
        let status = Command::new("/bin/chmod")
            .arg("+a")
            .arg(entry)
            .arg(path)
            .status()
            .expect("run /bin/chmod");
        assert!(status.success(), "chmod +a {entry:?} {}", path.display());
    }

    fn file_in(dir: &Path) -> std::path::PathBuf {
        let p = dir.join("f");
        std::fs::write(&p, b"x").unwrap();
        p
    }

    fn allow_entry_of(path: &Path) -> bool {
        has_extended_allow_entry(&File::open(path).unwrap()).unwrap()
    }

    #[test]
    fn a_file_with_no_extended_entry_has_no_allow_entry() {
        let dir = tempfile::tempdir().unwrap();
        assert!(!allow_entry_of(&file_in(dir.path())));
    }

    #[test]
    fn an_allow_entry_on_a_file_is_reported() {
        let dir = tempfile::tempdir().unwrap();
        let f = file_in(dir.path());
        add_entry(&f, "nobody allow read");
        assert!(allow_entry_of(&f));
    }

    #[test]
    fn deny_entries_alone_are_not_an_allow_entry() {
        let dir = tempfile::tempdir().unwrap();
        let f = file_in(dir.path());
        add_entry(&f, "everyone deny delete");
        add_entry(&f, "nobody deny read");
        assert!(!allow_entry_of(&f));
    }

    #[test]
    fn an_allow_entry_after_a_deny_entry_is_reported() {
        let dir = tempfile::tempdir().unwrap();
        let f = file_in(dir.path());
        add_entry(&f, "nobody allow read");
        // `chmod +a` puts deny entries first (canonical order).
        add_entry(&f, "everyone deny delete");
        assert!(allow_entry_of(&f));
    }

    #[test]
    fn a_directory_and_an_inherited_entry_are_judged_too() {
        let dir = tempfile::tempdir().unwrap();
        add_entry(dir.path(), "nobody allow list,file_inherit");
        assert!(allow_entry_of(dir.path()));
        assert!(allow_entry_of(&file_in(dir.path())));
    }
}
