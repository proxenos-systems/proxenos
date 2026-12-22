// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! A rename that refuses a taken name (Windows; owed
//! release-readiness/t13/156). std has none: `std::fs::rename` replaces the
//! destination. `proxd join`, whose crate has no `unsafe`, calls it for its
//! first install record.

use std::io;
use std::os::windows::ffi::OsStrExt;
use std::path::{Path, PathBuf};

use windows_sys::Win32::Storage::FileSystem::MoveFileExW;

/// Rename the file `from` to `to`, never replacing: a taken `to` is
/// [`io::ErrorKind::AlreadyExists`] and neither file changes. Both must be on
/// one volume (nothing is copied).
pub fn rename_new(from: &Path, to: &Path) -> io::Result<()> {
    let from = wide(&long_form(from)?);
    let to = wide(&long_form(to)?);
    // SAFETY: both buffers are NUL-terminated and outlive the call. Flags 0:
    // without MOVEFILE_REPLACE_EXISTING a taken name is an error, and without
    // MOVEFILE_COPY_ALLOWED another volume is one. BOOL + GetLastError idiom.
    if unsafe { MoveFileExW(from.as_ptr(), to.as_ptr(), 0) } == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

/// `path` with its folder canonicalized, which gives the `\\?\` form: the call
/// refuses a plain path past 260 characters, which std's own calls take. The
/// file's name is kept as given. A folder that cannot be canonicalized is used
/// as given, and the call then answers for it.
fn long_form(path: &Path) -> io::Result<PathBuf> {
    let (Some(folder), Some(name)) = (path.parent(), path.file_name()) else {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "a path with no file name",
        ));
    };
    Ok(folder
        .canonicalize()
        .unwrap_or_else(|_| folder.to_path_buf())
        .join(name))
}

fn wide(path: &Path) -> Vec<u16> {
    path.as_os_str().encode_wide().chain([0]).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_free_name_is_taken_and_a_taken_one_is_refused_with_both_files_unchanged() {
        let dir = tempfile::tempdir().unwrap();
        let (from, to) = (dir.path().join("from"), dir.path().join("to"));
        std::fs::write(&from, b"first").unwrap();
        rename_new(&from, &to).unwrap();
        assert!(!from.exists(), "the old name stayed");
        assert_eq!(std::fs::read(&to).unwrap(), b"first");

        std::fs::write(&from, b"second").unwrap();
        let err = rename_new(&from, &to).unwrap_err();
        assert_eq!(err.kind(), io::ErrorKind::AlreadyExists, "{err}");
        assert_eq!(std::fs::read(&from).unwrap(), b"second");
        assert_eq!(std::fs::read(&to).unwrap(), b"first");
    }

    /// The call alone: that it takes a folder past 260 characters, as the hard
    /// link it stands in for does. Not that a whole join works there.
    #[test]
    fn a_folder_past_260_characters_is_renamed_in() {
        let dir = tempfile::tempdir().unwrap();
        let folder = (0..6).fold(dir.path().to_path_buf(), |p, _| p.join("d".repeat(50)));
        assert!(folder.as_os_str().len() > 260);
        assert!(!folder.to_string_lossy().starts_with(r"\\?\"), "{folder:?}");
        std::fs::create_dir_all(&folder).unwrap();
        let (from, to) = (folder.join("from"), folder.join("to"));
        std::fs::write(&from, b"bytes").unwrap();
        rename_new(&from, &to).unwrap();
        assert!(!from.exists(), "the old name stayed");
        assert_eq!(std::fs::read(&to).unwrap(), b"bytes");
    }
}
