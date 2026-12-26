// Copyright 2020 The ChromiumOS Authors
// Use of this source code is governed by a BSD-style license that can be
// found in the LICENSE file.

use std::ffi::CStr;
use std::io::Error;
use std::io::Result;
use std::os::unix::io::AsRawFd;

use libc::F_DUPFD_CLOEXEC;

use crate::protocol::P9String;

pub struct DirEntry {
    pub ino: libc::ino64_t,
    pub offset: u64,
    pub type_: u8,
    pub name: P9String,
}

pub struct ReadDir {
    dir: *mut libc::DIR,
}

impl Drop for ReadDir {
    fn drop(&mut self) {
        // SAFETY: We know that `self.dir` is a valid pointer allocated by the C library.
        unsafe { libc::closedir(self.dir) };
    }
}

// PROXENOS PATCH (third_party/p9-server-hardening.patch): the name of an entry that the C library
// gives, read up to its NUL: it can be longer than the 256 bytes that the type declares. Public
// for its test, which lives with the others in fc_shares.rs.
/// # Safety
///
/// `entry` must point to an entry whose name ends with a NUL in the same piece of memory.
pub unsafe fn dirent_name(entry: *const libc::dirent64) -> Result<P9String> {
    // SAFETY: the caller's promise. The name is reached by its address, not as the declared array.
    let name = unsafe { CStr::from_ptr(std::ptr::addr_of!((*entry).d_name).cast()) };
    P9String::new(name.to_bytes())
}

impl ReadDir {
    /// Return the next directory entry. This is implemented as a separate method rather than via
    /// the `Iterator` trait because rust doesn't currently support generic associated types.
    #[allow(clippy::should_implement_trait)]
    pub fn next(&mut self) -> Option<Result<DirEntry>> {
        // PROXENOS PATCH (third_party/p9-server-hardening.patch): readdir64 gives NULL at the end
        // and at an error, and only errno tells the two apart.
        // SAFETY: errno is this thread's own.
        unsafe { *libc::__errno_location() = 0 };
        let dirent64 = unsafe { libc::readdir64(self.dir) };
        if dirent64.is_null() {
            let error = Error::last_os_error();
            return (error.raw_os_error() != Some(0)).then_some(Err(error));
        }

        // SAFETY: `dirent64` is a non-NULL pointer, as checked above.
        // We trust the C library to return a correctly-aligned, valid pointer.
        let (d_ino, d_off, d_type) =
            unsafe { ((*dirent64).d_ino, (*dirent64).d_off, (*dirent64).d_type) };

        // SAFETY: as above; the C library ends every name with a NUL.
        let name = match unsafe { dirent_name(dirent64) } {
            Ok(name) => name,
            Err(e) => return Some(Err(e)),
        };

        let entry = DirEntry {
            ino: d_ino,
            offset: d_off as u64,
            type_: d_type,
            name,
        };

        Some(Ok(entry))
    }
}

pub fn read_dir<D: AsRawFd>(dir: &mut D, offset: libc::c_long) -> Result<ReadDir> {
    let dup_fd = unsafe { libc::fcntl(dir.as_raw_fd(), F_DUPFD_CLOEXEC, 0) };
    let dir = unsafe { libc::fdopendir(dup_fd) };
    if dir.is_null() {
        unsafe { libc::close(dup_fd) };
        return Err(std::io::Error::last_os_error());
    }

    let read_dir = ReadDir { dir };

    // Safe because this doesn't modify any memory and we check the return value.
    unsafe { libc::seekdir(read_dir.dir, offset) };

    Ok(read_dir)
}
