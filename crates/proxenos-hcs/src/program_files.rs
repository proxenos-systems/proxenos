// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! Where Windows keeps two of its folders: Program Files, which the helper
//! service is installed under (owed release-readiness/t9/20), and the system
//! folder, which holds the programs the helper starts (owed
//! release-readiness/t9/156).

use std::ffi::OsString;
use std::io;
use std::os::windows::ffi::OsStringExt;
use std::path::PathBuf;

use windows_sys::Win32::System::Com::CoTaskMemFree;
use windows_sys::Win32::UI::Shell::{
    FOLDERID_ProgramFiles, FOLDERID_System, KF_FLAG_DEFAULT, SHGetKnownFolderPath,
};
use windows_sys::core::GUID;

/// The machine's Program Files folder, asked of Windows and not read from the
/// `ProgramFiles` environment variable: an account can set variables of its
/// own, and the caller is an elevated installer choosing where LocalSystem runs
/// an exe from.
pub fn program_files_dir() -> io::Result<PathBuf> {
    known_folder(&FOLDERID_ProgramFiles)
}

/// The Windows system folder (`System32`), asked of Windows for the same reason
/// as [`program_files_dir`].
pub fn system_dir() -> io::Result<PathBuf> {
    known_folder(&FOLDERID_System)
}

fn known_folder(id: &GUID) -> io::Result<PathBuf> {
    let mut path: *mut u16 = std::ptr::null_mut();
    // SAFETY: `id` is a valid GUID, a null token means the calling user, and
    // `path` is a writable local that receives a CoTaskMem string.
    let hr = unsafe {
        SHGetKnownFolderPath(id, KF_FLAG_DEFAULT as u32, std::ptr::null_mut(), &mut path)
    };
    let result = if hr >= 0 && !path.is_null() {
        let mut len = 0usize;
        // SAFETY: on success `path` is a NUL-terminated UTF-16 string, so every
        // read up to the NUL, and the slice without it, is in bounds.
        let units = unsafe {
            while *path.add(len) != 0 {
                len += 1;
            }
            std::slice::from_raw_parts(path, len)
        };
        Ok(PathBuf::from(OsString::from_wide(units)))
    } else {
        Err(io::Error::other(format!(
            "SHGetKnownFolderPath failed (hr={hr:#010x})"
        )))
    };
    // SAFETY: the caller frees the string whether or not the call succeeded;
    // null is allowed. Nothing borrows it any more.
    unsafe { CoTaskMemFree(path.cast()) };
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn program_files_is_an_existing_absolute_folder() {
        let folder = program_files_dir().unwrap();
        assert!(folder.is_absolute() && folder.is_dir(), "{folder:?}");
    }

    #[test]
    fn the_system_folder_is_absolute_and_holds_the_windows_programs() {
        let folder = system_dir().unwrap();
        assert!(folder.is_absolute(), "{folder:?}");
        assert!(folder.join("sc.exe").is_file(), "{folder:?}");
    }
}
