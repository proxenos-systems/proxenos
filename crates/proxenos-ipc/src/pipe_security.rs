// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! Named-pipe security descriptor from an SDDL string (v1.0/phase-12 M12.5b,
//! Windows).
//!
//! The helper <-> daemon control pipe is the project's first named-pipe trust
//! boundary, so unlike the default-ACL host listener it is created with a SCOPED
//! security descriptor (CONNECT restricted to the per-user daemon's SID + the
//! helper / `LocalSystem`). This wraps the
//! `ConvertStringSecurityDescriptorToSecurityDescriptorW` ->
//! `SECURITY_ATTRIBUTES` path; the owned descriptor lives as long as the listener
//! (each accepted pipe instance is recreated with it) and is freed with
//! `LocalFree` on drop.
//!
//! All `unsafe` Win32 FFI in this crate stays here + `peer.rs` + `file_acl.rs`
//! (`proxenos-ipc` is one of the allowed-`unsafe` crates).

use std::ffi::c_void;
use std::io;

use windows_sys::Win32::Foundation::LocalFree;
use windows_sys::Win32::Security::Authorization::ConvertStringSecurityDescriptorToSecurityDescriptorW;
use windows_sys::Win32::Security::SECURITY_ATTRIBUTES;

/// SDDL revision passed to `ConvertStringSecurityDescriptorToSecurityDescriptorW`.
const SDDL_REVISION_1: u32 = 1;

/// An owned, self-relative `SECURITY_DESCRIPTOR` parsed from an SDDL string,
/// suitable for building the `SECURITY_ATTRIBUTES` passed when creating a
/// named-pipe instance. Immutable after construction (the kernel copies the
/// descriptor into the pipe object at `CreateNamedPipe` time), so it is
/// `Send`/`Sync`.
pub(crate) struct PipeSecurity {
    /// `LocalAlloc`'d by `ConvertStringSecurityDescriptorToSecurityDescriptorW`;
    /// freed exactly once in `Drop`. Never null after a successful construction.
    descriptor: *mut c_void,
}

impl PipeSecurity {
    /// Parse `sddl` (e.g. `"D:P(A;;FA;;;SY)(A;;FA;;;<sid>)"`) into an owned
    /// security descriptor, or an OS error if the string is malformed.
    pub(crate) fn from_sddl(sddl: &str) -> io::Result<Self> {
        let wide: Vec<u16> = sddl.encode_utf16().chain(std::iter::once(0)).collect();
        let mut descriptor: *mut c_void = std::ptr::null_mut();
        // SAFETY: `wide` is a valid NUL-terminated UTF-16 buffer alive for the
        // call. On success the function LocalAlloc's a self-relative security
        // descriptor into `descriptor` (owned by us, freed in Drop); the optional
        // out-size pointer is null. On failure it returns 0 and leaves
        // `descriptor` null.
        let ok = unsafe {
            ConvertStringSecurityDescriptorToSecurityDescriptorW(
                wide.as_ptr(),
                SDDL_REVISION_1,
                &mut descriptor,
                std::ptr::null_mut(),
            )
        };
        if ok == 0 {
            return Err(io::Error::last_os_error());
        }
        debug_assert!(!descriptor.is_null());
        Ok(Self { descriptor })
    }

    /// A `SECURITY_ATTRIBUTES` referencing this descriptor. The returned value
    /// borrows `self` (its `lpSecurityDescriptor` points into `self.descriptor`),
    /// so it must not outlive `self` and is only valid to pass to a
    /// `CreateNamedPipe`-family call while `self` is alive.
    pub(crate) fn attributes(&self) -> SECURITY_ATTRIBUTES {
        SECURITY_ATTRIBUTES {
            nLength: std::mem::size_of::<SECURITY_ATTRIBUTES>() as u32,
            lpSecurityDescriptor: self.descriptor,
            bInheritHandle: 0,
        }
    }
}

impl Drop for PipeSecurity {
    fn drop(&mut self) {
        if !self.descriptor.is_null() {
            // SAFETY: `descriptor` was LocalAlloc'd by
            // ConvertStringSecurityDescriptorToSecurityDescriptorW and is freed
            // exactly once here.
            unsafe {
                LocalFree(self.descriptor as _);
            }
        }
    }
}

// SAFETY: the descriptor is immutable after construction and only read by the
// kernel during CreateNamedPipe; there is no interior mutability.
unsafe impl Send for PipeSecurity {}
unsafe impl Sync for PipeSecurity {}
