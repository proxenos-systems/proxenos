// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! Where this process loads its DLLs from (owed release-readiness/t9/156
//! and t9/168).

use std::io;

use windows_sys::Win32::System::LibraryLoader::{
    LOAD_LIBRARY_SEARCH_SYSTEM32, LoadLibraryExW, SetDefaultDllDirectories,
};

/// From this call on, a DLL that is loaded by its name alone comes from the
/// Windows system folder or not at all: not from this exe's own folder, the
/// working directory or `PATH`, which other users may be able to write. It holds
/// for the whole process, and Windows cannot take it back.
///
/// It comes too late for the DLLs the exe is linked to, which Windows loads
/// before `main`: those need the linker's `/DEPENDENTLOADFLAG`, which the build
/// scripts of our programs set through this crate's `windows_link_args.rs`. That
/// flag does not cover a DLL that one of those hands a function on to (what `proxd`
/// does about it stands there). A DLL named by its full path, or loaded with search
/// flags of its own, is not covered by this call.
pub fn load_dlls_from_system_dir_only() -> io::Result<()> {
    // SAFETY: takes one flag by value; no memory of ours is involved.
    if unsafe { SetDefaultDllDirectories(LOAD_LIBRARY_SEARCH_SYSTEM32) } == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

/// Load a DLL of Windows from its system folder now and keep it. For one that would
/// else be loaded in the middle of a run: a missing one is an error here.
pub fn load_system_dll(name: &str) -> io::Result<()> {
    let wide: Vec<u16> = name.encode_utf16().chain([0]).collect();
    // SAFETY: `wide` is a NUL-terminated UTF-16 string that outlives the call; the
    // second argument is reserved and null.
    let module = unsafe {
        LoadLibraryExW(
            wide.as_ptr(),
            std::ptr::null_mut(),
            LOAD_LIBRARY_SEARCH_SYSTEM32,
        )
    };
    if module.is_null() {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows_sys::Win32::Foundation::{ERROR_BAD_EXE_FORMAT, ERROR_MOD_NOT_FOUND};
    use windows_sys::Win32::System::Diagnostics::Debug::{SEM_FAILCRITICALERRORS, SetErrorMode};
    use windows_sys::Win32::System::LibraryLoader::LoadLibraryW;

    /// Load `name`, which is no DLL, and return Windows' error.
    fn load_error(name: &str) -> u32 {
        let wide: Vec<u16> = name.encode_utf16().chain([0]).collect();
        // SAFETY: `wide` is a NUL-terminated UTF-16 string that outlives the call.
        let module = unsafe { LoadLibraryW(wide.as_ptr()) };
        let error = io::Error::last_os_error();
        assert!(module.is_null(), "{name} was loaded");
        error.raw_os_error().unwrap() as u32
    }

    #[test]
    fn a_missing_system_dll_is_an_error() {
        load_system_dll("cryptbase.dll").unwrap();
        let missing = load_system_dll("proxenos-no-such-t9-168.dll").unwrap_err();
        assert_eq!(missing.raw_os_error(), Some(ERROR_MOD_NOT_FOUND as i32));
    }

    /// A planted file in the working directory is found by its name before the
    /// call (Windows opens it, and it is no DLL) and not after it. The first half
    /// is the control. `load_system_dll` does not find it before the call either. The
    /// call changes this process for good, so the test needs nextest's one process per
    /// test (rr-process-4; listed in `.config/nextest.toml`).
    #[test]
    fn a_planted_dll_is_not_found_after_the_call() {
        if std::env::var_os("NEXTEST").is_none() {
            eprintln!("skipping: it needs nextest's one process per test (.config/nextest.toml)");
            return;
        }
        // Else Windows may show an error box for the planted file and wait for someone
        // to close it.
        // SAFETY: takes one flag by value; no memory of ours is involved.
        unsafe { SetErrorMode(SEM_FAILCRITICALERRORS) };
        const NAME: &str = "proxenos-planted-t9-156.dll";
        let folder = std::env::temp_dir().join(format!("proxenos-t9-156-{}", std::process::id()));
        std::fs::create_dir(&folder).unwrap();
        std::fs::write(folder.join(NAME), b"not a DLL").unwrap();
        let before_dir = std::env::current_dir().unwrap();
        std::env::set_current_dir(&folder).unwrap();

        let before = load_error(NAME);
        let system_only = load_system_dll(NAME);
        let set = load_dlls_from_system_dir_only();
        let after = load_error(NAME);

        std::env::set_current_dir(before_dir).unwrap();
        std::fs::remove_dir_all(&folder).unwrap();
        assert_eq!(before, ERROR_BAD_EXE_FORMAT, "INSTRUMENT: found before");
        let system_only = system_only.unwrap_err().raw_os_error();
        assert_eq!(system_only, Some(ERROR_MOD_NOT_FOUND as i32));
        set.unwrap();
        assert_eq!(after, ERROR_MOD_NOT_FOUND);
    }
}
