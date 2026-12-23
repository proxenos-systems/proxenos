// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! Where Windows keeps its system folder, for a program that must not depend on
//! `proxenos-hcs` (owed release-readiness/t9/168). `proxenos-doctor` has to start
//! on a machine without HCS, and that crate can bring a link to an HCS DLL.
//! `proxenos_hcs::system_dir` gives `proxd` and the helper the same answer.

use std::ffi::OsString;
use std::io;
use std::os::windows::ffi::OsStringExt;
use std::path::PathBuf;

use windows_sys::Win32::Foundation::MAX_PATH;
use windows_sys::Win32::System::SystemInformation::GetSystemDirectoryW;

/// The Windows system folder (`System32`), asked of Windows and not read from the
/// `SystemRoot` environment variable: an account can set variables of its own.
pub fn system_dir() -> io::Result<PathBuf> {
    let mut path = [0u16; MAX_PATH as usize];
    // SAFETY: `path` is writable for the `MAX_PATH` units that the call is told of.
    let len = unsafe { GetSystemDirectoryW(path.as_mut_ptr(), MAX_PATH) } as usize;
    match path.get(..len) {
        Some([]) => Err(io::Error::last_os_error()),
        Some(units) => Ok(PathBuf::from(OsString::from_wide(units))),
        // Too long for the buffer: the call wrote nothing and returned the size it needs.
        None => Err(io::Error::other(format!(
            "the Windows system folder's path takes {len} units"
        ))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Two calls of Windows, one folder. Their spelling may differ, so both are
    /// canonicalized.
    #[test]
    fn it_is_the_folder_that_proxenos_hcs_names() {
        let folder = system_dir().unwrap();
        assert!(folder.is_absolute(), "{folder:?}");
        assert_eq!(
            folder.canonicalize().unwrap(),
            proxenos_hcs::system_dir().unwrap().canonicalize().unwrap()
        );
    }
}
