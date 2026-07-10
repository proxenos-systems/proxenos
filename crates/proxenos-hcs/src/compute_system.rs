// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! The HCS compute-system lifecycle (`cfg(target_os = "windows")`). Ports the
//! spike harness's create/start/shutdown/close + async-operation handling
//! (`HcsCreateOperation` / `HcsWaitForOperationResult`) into a safe RAII surface.
//! All HCS `unsafe` FFI is confined here.

use core::ffi::c_void;
use std::ffi::OsStr;
use std::os::windows::ffi::OsStrExt;
use std::ptr;

use proxenos_types::Guid;
use windows_sys::Win32::Foundation::LocalFree;
use windows_sys::Win32::System::HostComputeSystem::{
    HCS_OPERATION, HCS_SYSTEM, HcsCloseComputeSystem, HcsCloseOperation, HcsCreateComputeSystem,
    HcsCreateOperation, HcsShutDownComputeSystem, HcsStartComputeSystem, HcsWaitForOperationResult,
};

use crate::error::HcsError;

// Match the spike's operation waits.
const CREATE_TIMEOUT_MS: u32 = 60_000;
const START_TIMEOUT_MS: u32 = 60_000;
const SHUTDOWN_TIMEOUT_MS: u32 = 30_000;

/// UTF-16, NUL-terminated, for the HCS wide-string params.
fn wide(s: &str) -> Vec<u16> {
    OsStr::new(s)
        .encode_wide()
        .chain(std::iter::once(0))
        .collect()
}

/// Read an HCS-returned UTF-16 result document into an owned `String` and free the
/// HCS-allocated buffer with `LocalFree`. `null` -> empty.
///
/// # Safety
///
/// `p` must be null or a `LocalAlloc`'d, NUL-terminated UTF-16 string owned by the
/// caller (the HCS result-document contract).
unsafe fn take_result_document(p: *mut u16) -> String {
    if p.is_null() {
        return String::new();
    }
    let mut len = 0usize;
    // SAFETY: p is a NUL-terminated UTF-16 string per the caller's contract.
    while unsafe { *p.add(len) } != 0 {
        len += 1;
    }
    // SAFETY: p..p+len is a valid UTF-16 region (the string without its NUL).
    let s = String::from_utf16_lossy(unsafe { std::slice::from_raw_parts(p, len) });
    // SAFETY: HCS allocates the result document with LocalAlloc; free with LocalFree.
    unsafe {
        LocalFree(p.cast::<c_void>());
    }
    s
}

/// RAII over an `HCS_OPERATION`; `Drop` closes it so `?`-propagation can't leak it.
struct Operation(HCS_OPERATION);

impl Operation {
    fn new() -> Result<Self, HcsError> {
        // SAFETY: HcsCreateOperation with a null context and no callback returns a
        // fresh operation handle, or null on allocation failure.
        let op = unsafe { HcsCreateOperation(ptr::null(), None) };
        if op.is_null() {
            return Err(HcsError::Handle {
                context: "HcsCreateOperation",
                detail: "returned null",
            });
        }
        Ok(Self(op))
    }

    fn handle(&self) -> HCS_OPERATION {
        self.0
    }

    /// Block until the operation completes; return its result document on success,
    /// or an error carrying the HRESULT + result document.
    fn wait(&self, context: &'static str, timeout_ms: u32) -> Result<String, HcsError> {
        let mut result: *mut u16 = ptr::null_mut();
        // SAFETY: self.0 is a valid operation handle; &mut result receives an
        // HCS-allocated result-document pointer (freed by take_result_document).
        let hr = unsafe { HcsWaitForOperationResult(self.0, timeout_ms, &mut result) };
        // SAFETY: result is null or the HCS result-document buffer from the call above.
        let doc = unsafe { take_result_document(result) };
        if hr >= 0 {
            Ok(doc)
        } else {
            Err(HcsError::Hcs {
                context,
                hr,
                result_doc: doc,
            })
        }
    }
}

impl Drop for Operation {
    fn drop(&mut self) {
        // SAFETY: self.0 is a valid operation handle owned by this guard.
        unsafe {
            HcsCloseOperation(self.0);
        }
    }
}

/// A Hyper-V compute system (a Linux UVM).
///
/// The `id` passed to [`ComputeSystem::create`] is the HvSocket `VmId` (the
/// hypervisor stamps it onto an inbound control connection). Handle lifetime is
/// manual: [`ComputeSystem::close`] and `Drop` close the handle exactly once
/// (`ShouldTerminateOnLastHandleClosed` in the document terminates the UVM when the
/// last handle closes).
pub struct ComputeSystem {
    system: Option<HCS_SYSTEM>,
}

// SAFETY: `HCS_SYSTEM` is an opaque process-wide handle to a Host Compute Service
// system, not a thread-affine resource (unlike a COM apartment object): the HCS C
// entry points (`HcsStartComputeSystem`/`HcsShutDownComputeSystem`/
// `HcsCloseComputeSystem`) are callable from any thread, and the handle carries no
// interior mutability of its own. The owning `NativeWindowsVmBackend` further
// serializes all access behind an `Arc<RwLock<..>>` (the `active_vms` map). Sending
// the handle between tokio worker threads and sharing it by reference are therefore
// sound. This mirrors the arcbox-vz `VirtualMachine` Send/Sync treatment on macOS.
unsafe impl Send for ComputeSystem {}
// SAFETY: see the `Send` impl above — `&ComputeSystem` exposes only `start`/`shutdown`
// (HCS calls valid from any thread); no `&`-method mutates the handle, and teardown
// (`close`/`Drop`) takes ownership, so concurrent shared access cannot race a close.
unsafe impl Sync for ComputeSystem {}

impl ComputeSystem {
    /// Create (but do not start) a compute system from a SchemaVersion-2.1
    /// document. `id` becomes the HvSocket `VmId`.
    pub fn create(id: Guid, document: &str) -> Result<Self, HcsError> {
        let op = Operation::new()?;
        let id_w = wide(&id.to_string());
        let doc_w = wide(document);
        let mut system: HCS_SYSTEM = ptr::null_mut();
        // SAFETY: id_w/doc_w are NUL-terminated UTF-16 buffers that outlive the
        // call; op is valid; &mut system receives the new compute-system handle.
        let hr = unsafe {
            HcsCreateComputeSystem(
                id_w.as_ptr(),
                doc_w.as_ptr(),
                op.handle(),
                ptr::null(),
                &mut system,
            )
        };
        if hr < 0 {
            return Err(HcsError::Hcs {
                context: "HcsCreateComputeSystem",
                hr,
                result_doc: String::new(),
            });
        }
        op.wait("HcsCreateComputeSystem", CREATE_TIMEOUT_MS)?;
        if system.is_null() {
            return Err(HcsError::Handle {
                context: "HcsCreateComputeSystem",
                detail: "succeeded but returned a null handle",
            });
        }
        Ok(Self {
            system: Some(system),
        })
    }

    /// Start (boot) the compute system. Blocks on the start operation.
    pub fn start(&self) -> Result<(), HcsError> {
        let system = self.handle()?;
        let op = Operation::new()?;
        // SAFETY: system is a live compute-system handle; op is valid.
        let hr = unsafe { HcsStartComputeSystem(system, op.handle(), ptr::null()) };
        if hr < 0 {
            return Err(HcsError::Hcs {
                context: "HcsStartComputeSystem",
                hr,
                result_doc: String::new(),
            });
        }
        op.wait("HcsStartComputeSystem", START_TIMEOUT_MS)?;
        Ok(())
    }

    /// Shut down (power off) the compute system. Blocks on the shutdown operation.
    pub fn shutdown(&self) -> Result<(), HcsError> {
        let system = self.handle()?;
        let op = Operation::new()?;
        // SAFETY: system is a live compute-system handle; op is valid.
        let hr = unsafe { HcsShutDownComputeSystem(system, op.handle(), ptr::null()) };
        if hr < 0 {
            return Err(HcsError::Hcs {
                context: "HcsShutDownComputeSystem",
                hr,
                result_doc: String::new(),
            });
        }
        op.wait("HcsShutDownComputeSystem", SHUTDOWN_TIMEOUT_MS)?;
        Ok(())
    }

    /// Close the compute-system handle (terminates the UVM via
    /// `ShouldTerminateOnLastHandleClosed`). Idempotent with `Drop`.
    pub fn close(mut self) {
        self.close_handle();
    }

    fn close_handle(&mut self) {
        if let Some(system) = self.system.take() {
            // SAFETY: system is a valid handle, taken exactly once (Option::take).
            unsafe {
                HcsCloseComputeSystem(system);
            }
        }
    }

    fn handle(&self) -> Result<HCS_SYSTEM, HcsError> {
        self.system.ok_or(HcsError::Handle {
            context: "compute system",
            detail: "already closed",
        })
    }
}

impl Drop for ComputeSystem {
    fn drop(&mut self) {
        self.close_handle();
    }
}
