// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! Where Windows keeps its system folder, which holds the programs of Windows that
//! ours start (owed release-readiness/t9/156 and t9/168). It is not in
//! `proxenos-hcs`: `proxenos-doctor` has to start on a machine without HCS, and
//! that crate can bring a link to an HCS DLL.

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
        // Too long for the buffer: the call returned the size that the path needs.
        None => Err(io::Error::other(format!(
            "the Windows system folder's path takes {len} units"
        ))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_is_absolute_and_holds_the_windows_programs() {
        let folder = system_dir().unwrap();
        assert!(folder.is_absolute(), "{folder:?}");
        assert!(folder.join("sc.exe").is_file(), "{folder:?}");
    }
}
