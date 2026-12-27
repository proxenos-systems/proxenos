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
use std::time::Duration;

use proxenos_types::Guid;
use windows_sys::Win32::Foundation::{GENERIC_ALL, LocalFree};
use windows_sys::Win32::System::HostComputeSystem::{
    HCS_OPERATION, HCS_SYSTEM, HcsCloseComputeSystem, HcsCloseOperation, HcsCreateComputeSystem,
    HcsCreateOperation, HcsEnumerateComputeSystems, HcsModifyComputeSystem, HcsOpenComputeSystem,
    HcsShutDownComputeSystem, HcsStartComputeSystem, HcsTerminateComputeSystem,
    HcsWaitForOperationResult,
};

use crate::document::add_plan9_share_request;
use crate::error::HcsError;
use crate::system_list::{self, Listed};
use crate::user_token::UserToken;

// Match the spike's operation waits.
const CREATE_TIMEOUT_MS: u32 = 60_000;
const START_TIMEOUT_MS: u32 = 60_000;
const SHUTDOWN_TIMEOUT_MS: u32 = 30_000;
// The forced stop after a failed graceful one gets the same bound (no
// separate measurement).
const TERMINATE_TIMEOUT_MS: u32 = SHUTDOWN_TIMEOUT_MS;
// Not measured. A list that takes longer is an error, and the stop is asked for again.
const LIST_TIMEOUT_MS: u32 = 10_000;
/// The longest that a stop waits for HCS's operations: [`ComputeSystem::shutdown`], then
/// [`ComputeSystem::terminate`], and when both fail [`ComputeSystem::look_up`] and
/// [`ComputeSystem::terminate`] on a new handle. The calls that start an operation and
/// [`ComputeSystem::open`] have no bound and are not in it, so a caller's own deadline has to
/// be longer.
pub const STOP_WAITS_MS: u32 =
    SHUTDOWN_TIMEOUT_MS + TERMINATE_TIMEOUT_MS + LIST_TIMEOUT_MS + TERMINATE_TIMEOUT_MS;
/// How long a stop waits before it asks for the list again, when the first one lacks a VM
/// whose handle is held. Chosen, not measured.
pub const LIST_AGAIN_AFTER_MS: u32 = 3_000;
// The second list comes in place of the last terminate, so STOP_WAITS_MS holds for it too.
const _: () = assert!(
    SHUTDOWN_TIMEOUT_MS
        + TERMINATE_TIMEOUT_MS
        + LIST_TIMEOUT_MS
        + LIST_AGAIN_AFTER_MS
        + LIST_TIMEOUT_MS
        <= STOP_WAITS_MS
);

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
/// last handle closes, but not after a restart of Windows' VM service: owed
/// release-readiness/t6/08).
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
// sound. The macOS counterpart is `proxenos-avf`'s `OnQueue`, on a different ground:
// every access is on the VM's serial queue.
unsafe impl Send for ComputeSystem {}
// SAFETY: see the `Send` impl above — `&ComputeSystem` exposes only `start`,
// `add_plan9_share`, `shutdown` and `terminate` (HCS calls valid from any thread); no
// `&`-method mutates the handle, and teardown (`close`/`Drop`) takes ownership, so
// concurrent shared access cannot race a close.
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
        // R18: adopt the handle BEFORE any fallible step. HCS populates
        // `system` on the synchronous dispatch, so both the `hr < 0` arm
        // and — far worse — `op.wait`'s error/timeout arm used to return
        // with a live `HCS_SYSTEM` that no `ComputeSystem` owned, so
        // `Drop`/`close_handle` could never run for it. On the
        // CREATE_TIMEOUT_MS (60 s) expiry the create can still complete
        // afterwards, producing a fully live Hyper-V UVM whose only
        // handle has been leaked: the elevated helper inserts into its
        // `VmMap` only on `Ok`, and the daemon errors out before writing
        // the `sandboxes` row, so nothing on the machine can ever shut
        // it down again. Adopting first makes `?`-propagation close the
        // handle, which terminates the UVM via
        // `ShouldTerminateOnLastHandleClosed`.
        let adopted = Self::adopt(system);
        if hr < 0 {
            return Err(HcsError::Hcs {
                context: "HcsCreateComputeSystem",
                hr,
                result_doc: String::new(),
            });
        }
        op.wait("HcsCreateComputeSystem", CREATE_TIMEOUT_MS)?;
        if adopted.system.is_none() {
            return Err(HcsError::Handle {
                context: "HcsCreateComputeSystem",
                detail: "succeeded but returned a null handle",
            });
        }
        Ok(adopted)
    }

    /// Ask Windows whether it knows a compute system of this `id`, and whether it is
    /// ours. It opens none: closing the last handle of one can end it.
    pub fn look_up(id: Guid) -> Result<Listed, HcsError> {
        let op = Operation::new()?;
        // SAFETY: a null query asks for every system; op is valid.
        let hr = unsafe { HcsEnumerateComputeSystems(ptr::null(), op.handle()) };
        if hr < 0 {
            return Err(HcsError::Hcs {
                context: "HcsEnumerateComputeSystems",
                hr,
                result_doc: String::new(),
            });
        }
        let list = op.wait("HcsEnumerateComputeSystems", LIST_TIMEOUT_MS)?;
        system_list::find(&list, id)
    }

    /// Open the compute system `id`, which another handle or another process made. The
    /// caller has seen [`Listed::Ours`] for it, or [`Listed::Unowned`] for one that it made
    /// itself and still holds.
    pub fn open(id: Guid) -> Result<Self, HcsError> {
        let id_w = wide(&id.to_string());
        let mut system: HCS_SYSTEM = ptr::null_mut();
        // SAFETY: id_w is a NUL-terminated UTF-16 buffer that outlives the call;
        // &mut system receives the handle.
        let hr = unsafe { HcsOpenComputeSystem(id_w.as_ptr(), GENERIC_ALL, &mut system) };
        // Before any return, as in `create` (R18).
        let adopted = Self::adopt(system);
        if hr < 0 {
            return Err(HcsError::Hcs {
                context: "HcsOpenComputeSystem",
                hr,
                result_doc: String::new(),
            });
        }
        if adopted.system.is_none() {
            return Err(HcsError::Handle {
                context: "HcsOpenComputeSystem",
                detail: "succeeded but returned a null handle",
            });
        }
        Ok(adopted)
    }

    /// Take ownership of a raw, possibly-null compute-system handle.
    ///
    /// The ONLY constructor of a `ComputeSystem` from a raw handle, and
    /// deliberately infallible: a null handle yields an owning value
    /// with nothing to close, so the caller can adopt unconditionally
    /// before it has decided whether the operation succeeded (R18).
    fn adopt(system: HCS_SYSTEM) -> Self {
        Self {
            system: (!system.is_null()).then_some(system),
        }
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

    /// Add a folder as the Plan9 share `aname`, served with the rights of `user`
    /// (owed release-readiness/t6/03). The compute system runs already: Windows
    /// refuses to add one before the start (measured). Blocks for `timeout` at most;
    /// after an error the share may still come, so the caller ends the compute system.
    pub fn add_plan9_share(
        &self,
        aname: &str,
        host_path: &str,
        readonly: bool,
        user: &UserToken,
        timeout: Duration,
    ) -> Result<(), HcsError> {
        let system = self.handle()?;
        let op = Operation::new()?;
        let request = wide(&add_plan9_share_request(aname, host_path, readonly));
        // SAFETY: system is a live compute-system handle; op is valid; request is a
        // NUL-terminated UTF-16 buffer and user a live token, both outliving the call.
        let hr =
            unsafe { HcsModifyComputeSystem(system, op.handle(), request.as_ptr(), user.raw()) };
        if hr < 0 {
            return Err(HcsError::Hcs {
                context: "HcsModifyComputeSystem",
                hr,
                result_doc: String::new(),
            });
        }
        // u32::MAX itself would be a wait without end.
        let timeout_ms = u32::try_from(timeout.as_millis()).unwrap_or(u32::MAX - 1);
        op.wait("HcsModifyComputeSystem", timeout_ms)?;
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

    /// Terminate (force off) the compute system. Blocks on the terminate
    /// operation, so `Ok` is HCS's report that the system stopped — closing
    /// the handle only starts that teardown.
    pub fn terminate(&self) -> Result<(), HcsError> {
        let system = self.handle()?;
        let op = Operation::new()?;
        // SAFETY: system is a live compute-system handle; op is valid.
        let hr = unsafe { HcsTerminateComputeSystem(system, op.handle(), ptr::null()) };
        if hr < 0 {
            return Err(HcsError::Hcs {
                context: "HcsTerminateComputeSystem",
                hr,
                result_doc: String::new(),
            });
        }
        op.wait("HcsTerminateComputeSystem", TERMINATE_TIMEOUT_MS)?;
        Ok(())
    }

    /// Close the compute-system handle (terminates the UVM via
    /// `ShouldTerminateOnLastHandleClosed`, but not after a restart of Windows' VM
    /// service: owed release-readiness/t6/08). Idempotent with `Drop`.
    pub fn close(mut self) {
        self.close_handle();
    }

    fn close_handle(&mut self) {
        if let Some(system) = self.system.take() {
            #[cfg(test)]
            CLOSED_HANDLES.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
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

/// Count of compute-system handles actually closed. The ONLY
/// observation seam over `HcsCloseComputeSystem`, which returns nothing
/// and has no queryable side effect from this process (R18).
#[cfg(test)]
static CLOSED_HANDLES: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

#[cfg(test)]
mod tests {
    use super::*;

    fn test_guid() -> Guid {
        Guid::from_bytes(*uuid::Uuid::new_v4().as_bytes())
    }

    /// R18 (repo-correctness hardening): `create` must never return an
    /// error while a compute-system handle it caused to exist is still
    /// outstanding.
    ///
    /// Measured on Mjolnir (the Windows fleet box), UNELEVATED: HCS
    /// answers a malformed document by populating `system` with a
    /// NON-NULL handle and then failing the operation. So the leak is
    /// not confined to the exotic timeout arm the finding described —
    /// any refused create leaked a handle, on every Windows host, with
    /// no privilege needed to reach it. That is what makes this test
    /// discriminate: the counter is 1 after the fix and 0 before it.
    ///
    /// HONEST LIMIT, stated rather than implied: this reaches the
    /// refusal arms, not the `CREATE_TIMEOUT_MS` expiry — the arm that
    /// can leave a fully LIVE UVM behind, not merely a handle. Making
    /// HCS hang for 60 s on demand is not something this process can
    /// arrange, so that arm rests on the type change alone: `system` is
    /// no longer a raw pointer at any point after the FFI call returns,
    /// so no `?` between here and `Ok` can step past it.
    #[test]
    fn create_failure_never_leaves_a_handle_unowned() {
        use std::sync::atomic::Ordering;

        let before = CLOSED_HANDLES.load(Ordering::SeqCst);
        let err = match ComputeSystem::create(test_guid(), "{\"not\": \"a compute system\"}") {
            Ok(cs) => {
                cs.close();
                panic!("a malformed compute-system document must be refused");
            }
            Err(e) => e,
        };

        // The refusal must be HCS's, not a panic or a null-handle
        // misclassification.
        assert!(
            matches!(err, HcsError::Hcs { .. } | HcsError::Handle { .. }),
            "unexpected error shape: {err:?}"
        );

        let closed = CLOSED_HANDLES.load(Ordering::SeqCst) - before;
        assert_eq!(
            closed, 1,
            "create must adopt whatever handle it produced (even a null one) so the failure \
             path closes it — pre-fix no ComputeSystem was ever constructed and the handle \
             leaked with the UVM it may have created"
        );
    }
}
