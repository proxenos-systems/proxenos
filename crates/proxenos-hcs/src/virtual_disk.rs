// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! The recipe's harness image on HCS, the FFI half (`cfg(target_os =
//! "windows")`, release-readiness harness image): `CreateVirtualDisk`, the
//! image lock, the adopt checks, and the per-VM ACE. All of this module's
//! `unsafe` is Win32 calls with locally owned buffers; every allocation the
//! OS hands back is freed exactly once through [`LocalBox`].
//!
//! The shapes are the ones the 2026-10-20 mjolnir measurement ran: the image
//! is created by the per-user daemon itself (no privilege beyond write access
//! to its directory, F-1), locked by a READ-access handle (a read-write one
//! makes the worker's own open fail `ERROR_SHARING_VIOLATION`, H4) with an
//! exclusive byte-range lock past EOF, and opened by the worker only through
//! the per-VM ACE proxd grants (HCS grants nothing itself, F-4b).

use core::ffi::c_void;
use std::fs::File;
use std::os::windows::ffi::OsStrExt;
use std::os::windows::fs::OpenOptionsExt;
use std::os::windows::io::AsRawHandle;
use std::path::{Path, PathBuf};
use std::ptr;

use proxenos_types::Guid;
use windows_sys::Win32::Foundation::{
    CloseHandle, ERROR_FILE_EXISTS, ERROR_LOCK_VIOLATION, ERROR_SUCCESS, HANDLE, LocalFree,
};
use windows_sys::Win32::Security::Authorization::{
    ConvertSidToStringSidW, ConvertStringSecurityDescriptorToSecurityDescriptorW,
    ConvertStringSidToSidW, EXPLICIT_ACCESS_W, GRANT_ACCESS, GetNamedSecurityInfoW,
    GetSecurityInfo, NO_MULTIPLE_TRUSTEE, SDDL_REVISION_1, SE_FILE_OBJECT, SetEntriesInAclW,
    SetSecurityInfo, TRUSTEE_IS_SID, TRUSTEE_IS_UNKNOWN, TRUSTEE_W,
};
use windows_sys::Win32::Security::{
    ACCESS_ALLOWED_ACE, ACE_HEADER, ACL, DACL_SECURITY_INFORMATION, DeleteAce, GetAce,
    GetSecurityDescriptorControl, NO_INHERITANCE, OWNER_SECURITY_INFORMATION,
    PROTECTED_DACL_SECURITY_INFORMATION, PSECURITY_DESCRIPTOR, PSID, SE_DACL_PROTECTED,
};
use windows_sys::Win32::Storage::FileSystem::{
    BY_HANDLE_FILE_INFORMATION, DELETE, FILE_ATTRIBUTE_REPARSE_POINT, FILE_DISPOSITION_INFO,
    FILE_FLAG_OPEN_REPARSE_POINT, FILE_GENERIC_READ, FILE_GENERIC_WRITE, FILE_READ_ATTRIBUTES,
    FILE_SHARE_READ, FILE_SHARE_WRITE, FileDispositionInfo, GetFileInformationByHandle,
    LOCKFILE_EXCLUSIVE_LOCK, LOCKFILE_FAIL_IMMEDIATELY, LockFileEx, READ_CONTROL,
    SetFileInformationByHandle, UnlockFileEx, WRITE_DAC,
};
use windows_sys::Win32::Storage::Vhd::{
    CREATE_VIRTUAL_DISK_FLAG_NONE, CREATE_VIRTUAL_DISK_PARAMETERS, CREATE_VIRTUAL_DISK_VERSION_2,
    CreateVirtualDisk, GET_VIRTUAL_DISK_INFO, GET_VIRTUAL_DISK_INFO_PROVIDER_SUBTYPE,
    GET_VIRTUAL_DISK_INFO_SIZE, GetVirtualDiskInformation, OPEN_VIRTUAL_DISK_FLAG_NO_PARENTS,
    OPEN_VIRTUAL_DISK_PARAMETERS, OPEN_VIRTUAL_DISK_VERSION_2, OpenVirtualDisk,
    VIRTUAL_DISK_ACCESS_NONE, VIRTUAL_STORAGE_TYPE, VIRTUAL_STORAGE_TYPE_DEVICE_VHDX,
    VIRTUAL_STORAGE_TYPE_VENDOR_MICROSOFT,
};
use windows_sys::Win32::System::IO::OVERLAPPED;

use crate::image::{IMAGE_LOCK_OFFSET, ImageError, image_sddl, is_vm_account_sid, vm_account_sid};

// winnt.h ACE types whose body is `ACCESS_ALLOWED_ACE`'s (header, mask, SID).
// windows-sys carries them only under Win32_System_SystemServices.
const ACCESS_ALLOWED_ACE_TYPE: u8 = 0;
const ACCESS_DENIED_ACE_TYPE: u8 = 1;

/// `GET_VIRTUAL_DISK_INFO.ProviderSubtype` of a dynamically expanding disk
/// (2 is fixed, 4 differencing — a differencing disk is the one with a
/// parent).
const PROVIDER_SUBTYPE_DYNAMIC: u32 = 3;

fn wide(p: &Path) -> Vec<u16> {
    p.as_os_str().encode_wide().chain(Some(0)).collect()
}

fn wide_str(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(Some(0)).collect()
}

fn io_err(context: &'static str) -> ImageError {
    ImageError::Io {
        context,
        source: std::io::Error::last_os_error(),
    }
}

fn win32_err(context: &'static str, code: u32) -> ImageError {
    ImageError::Io {
        context,
        source: std::io::Error::from_raw_os_error(code as i32),
    }
}

/// A buffer the OS allocated for us with `LocalAlloc` semantics (a converted
/// SID or descriptor, a built ACL, a SID string): freed once, on drop.
struct LocalBox(*mut c_void);

impl Drop for LocalBox {
    fn drop(&mut self) {
        if !self.0.is_null() {
            // SAFETY: the pointer came from one of the Win32 calls documented
            // to allocate with LocalAlloc (ConvertString*, Get*SecurityInfo,
            // SetEntriesInAcl, ConvertSidToStringSid), is owned only by this
            // box, and is freed exactly once here.
            unsafe { LocalFree(self.0) };
        }
    }
}

/// A SID's string form (`S-1-…`).
///
/// # Safety
/// `sid` must point to a valid SID for the duration of the call.
unsafe fn sid_string(sid: PSID) -> Result<String, ImageError> {
    let mut text: *mut u16 = ptr::null_mut();
    // SAFETY: the caller guarantees `sid`; `text` receives a LocalAlloc'd
    // NUL-terminated string, owned below by `LocalBox`.
    if unsafe { ConvertSidToStringSidW(sid, &mut text) } == 0 {
        return Err(io_err("ConvertSidToStringSid"));
    }
    let owned = LocalBox(text.cast());
    let mut n = 0usize;
    // SAFETY: `text` is NUL-terminated (the call's contract) and lives while
    // `owned` does; the slice ends before the terminator.
    let s = unsafe {
        while *text.add(n) != 0 {
            n += 1;
        }
        String::from_utf16_lossy(std::slice::from_raw_parts(text, n))
    };
    drop(owned);
    Ok(s)
}

/// A binary SID from its string form, without any account lookup.
fn sid_from_string(sid: &str) -> Result<LocalBox, ImageError> {
    let text = wide_str(sid);
    let mut psid: PSID = ptr::null_mut();
    // SAFETY: `text` is a NUL-terminated UTF-16 buffer that outlives the
    // call; `psid` receives a LocalAlloc'd SID owned by the returned box.
    if unsafe { ConvertStringSidToSidW(text.as_ptr(), &mut psid) } == 0 {
        return Err(io_err("ConvertStringSidToSid"));
    }
    Ok(LocalBox(psid))
}

fn file_information(file: &File) -> Result<BY_HANDLE_FILE_INFORMATION, ImageError> {
    // SAFETY: an all-zero BY_HANDLE_FILE_INFORMATION is a valid value of
    // this plain-data out struct.
    let mut info: BY_HANDLE_FILE_INFORMATION = unsafe { std::mem::zeroed() };
    // SAFETY: the handle is live for `file`'s lifetime; `info` is a valid
    // out pointer for the synchronous call.
    if unsafe { GetFileInformationByHandle(file.as_raw_handle(), &mut info) } == 0 {
        return Err(io_err("GetFileInformationByHandle"));
    }
    Ok(info)
}

fn vhdx_storage_type() -> VIRTUAL_STORAGE_TYPE {
    VIRTUAL_STORAGE_TYPE {
        DeviceId: VIRTUAL_STORAGE_TYPE_DEVICE_VHDX,
        VendorId: VIRTUAL_STORAGE_TYPE_VENDOR_MICROSOFT,
    }
}

/// Create the image: `CreateVirtualDisk`, VHDX named explicitly, dynamic (no
/// fixed or sparse flag), `size_bytes` virtual, with [`image_sddl`]'s
/// security descriptor for `owner_sid` — protected, so nothing inherits in.
/// Fails if the file exists (create-new). Sets no NTFS sparse, compressed
/// or encrypted attribute (the measured file is Archive only, F-2).
pub fn create_virtual_disk(
    path: &Path,
    size_bytes: u64,
    owner_sid: &str,
) -> Result<(), ImageError> {
    let sddl = wide_str(&image_sddl(owner_sid));
    let mut sd: PSECURITY_DESCRIPTOR = ptr::null_mut();
    // SAFETY: `sddl` is NUL-terminated and outlives the call; `sd` receives a
    // LocalAlloc'd self-relative descriptor owned by `_sd` below; the size
    // out-pointer is optional (null).
    if unsafe {
        ConvertStringSecurityDescriptorToSecurityDescriptorW(
            sddl.as_ptr(),
            SDDL_REVISION_1,
            &mut sd,
            ptr::null_mut(),
        )
    } == 0
    {
        return Err(io_err(
            "ConvertStringSecurityDescriptorToSecurityDescriptor",
        ));
    }
    let _sd = LocalBox(sd);

    let path_w = wide(path);
    let storage = vhdx_storage_type();
    // SAFETY: an all-zero CREATE_VIRTUAL_DISK_PARAMETERS is the documented
    // "every default" value; only Version and the Version2 arm's MaximumSize
    // are set below.
    let mut params: CREATE_VIRTUAL_DISK_PARAMETERS = unsafe { std::mem::zeroed() };
    params.Version = CREATE_VIRTUAL_DISK_VERSION_2;
    params.Anonymous.Version2.MaximumSize = size_bytes;
    let mut handle: HANDLE = ptr::null_mut();
    // SAFETY: every pointer is to a live local (`storage`, `path_w`, `sd`
    // held by `_sd`, `params`, `handle`); overlapped is null, so the call is
    // synchronous; Version 2 requires VIRTUAL_DISK_ACCESS_NONE.
    let rc = unsafe {
        CreateVirtualDisk(
            &storage,
            path_w.as_ptr(),
            VIRTUAL_DISK_ACCESS_NONE,
            sd,
            CREATE_VIRTUAL_DISK_FLAG_NONE,
            0,
            &params,
            ptr::null(),
            &mut handle,
        )
    };
    if rc != ERROR_SUCCESS {
        if rc == ERROR_FILE_EXISTS {
            return Err(ImageError::Io {
                context: "CreateVirtualDisk",
                source: std::io::ErrorKind::AlreadyExists.into(),
            });
        }
        return Err(win32_err("CreateVirtualDisk", rc));
    }
    if !handle.is_null() {
        // SAFETY: the handle was just returned by CreateVirtualDisk and is
        // closed once; nothing else holds it.
        unsafe { CloseHandle(handle) };
    }
    Ok(())
}

/// The owner SID of the file at `path` (the helper's M5 check). Follows a
/// link at the name, as the worker's own open would.
pub fn file_owner_sid(path: &Path) -> Result<String, ImageError> {
    let path_w = wide(path);
    let mut owner: PSID = ptr::null_mut();
    let mut sd: PSECURITY_DESCRIPTOR = ptr::null_mut();
    // SAFETY: `path_w` is NUL-terminated and outlives the call; `owner`
    // points into `sd`, a LocalAlloc'd descriptor owned by `_sd` below; the
    // unused out-pointers are null.
    let rc = unsafe {
        GetNamedSecurityInfoW(
            path_w.as_ptr(),
            SE_FILE_OBJECT,
            OWNER_SECURITY_INFORMATION,
            &mut owner,
            ptr::null_mut(),
            ptr::null_mut(),
            ptr::null_mut(),
            &mut sd,
        )
    };
    if rc != ERROR_SUCCESS {
        return Err(win32_err("GetNamedSecurityInfo", rc));
    }
    let _sd = LocalBox(sd);
    if owner.is_null() {
        return Err(ImageError::NotAdoptable("has no owner".into()));
    }
    // SAFETY: `owner` is a valid SID inside `sd`, alive while `_sd` is.
    unsafe { sid_string(owner) }
}

/// One proxd's hold on an image: a READ-access handle (sharing read and
/// write so the worker's open is admitted, never delete, so the name cannot
/// be renamed or replaced while held) carrying an exclusive one-byte
/// `LockFileEx` at [`IMAGE_LOCK_OFFSET`]. Dropping it unlocks and closes —
/// the only release.
#[derive(Debug)]
pub struct ImageLock {
    file: File,
    path: PathBuf,
}

impl ImageLock {
    /// Open the existing image without following a reparse point and take
    /// its lock. A reparse point at the name is [`ImageError::NotAdoptable`];
    /// a held lock is [`ImageError::InUse`]; a missing file is an
    /// [`ImageError::Io`] whose [`ImageError::is_not_found`] holds.
    pub fn acquire(path: &Path) -> Result<Self, ImageError> {
        let file = std::fs::OpenOptions::new()
            .read(true)
            .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE)
            .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
            .open(path)
            .map_err(|source| ImageError::Io {
                context: "open",
                source,
            })?;
        let info = file_information(&file)?;
        if info.dwFileAttributes & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
            return Err(ImageError::NotAdoptable(
                "is a reparse point (a link)".into(),
            ));
        }
        let mut ov = lock_overlapped();
        // SAFETY: the handle is live for `file`'s lifetime and was opened
        // synchronous (no FILE_FLAG_OVERLAPPED), so `ov` only carries the
        // offset and outlives the call; one byte, exclusive, fail at once.
        let ok = unsafe {
            LockFileEx(
                file.as_raw_handle(),
                LOCKFILE_EXCLUSIVE_LOCK | LOCKFILE_FAIL_IMMEDIATELY,
                0,
                1,
                0,
                &mut ov,
            )
        };
        if ok == 0 {
            let e = std::io::Error::last_os_error();
            if e.raw_os_error() == Some(ERROR_LOCK_VIOLATION as i32) {
                return Err(ImageError::InUse);
            }
            return Err(ImageError::Io {
                context: "LockFileEx",
                source: e,
            });
        }
        Ok(Self {
            file,
            path: path.to_path_buf(),
        })
    }

    /// The image's path.
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// The adopt checks (F-7), on the held file, before any attach: one
    /// link; owned by `owner_sid`; a protected DACL; and, read through the
    /// host's VHDX driver (which parses the container, never the guest
    /// filesystem), a dynamic VHDX with no parent whose virtual size is
    /// `virtual_size`. The reparse-point check ran at [`Self::acquire`].
    pub fn check_adoptable(&self, owner_sid: &str, virtual_size: u64) -> Result<(), ImageError> {
        let info = file_information(&self.file)?;
        if info.nNumberOfLinks != 1 {
            return Err(ImageError::NotAdoptable("has more than one link".into()));
        }

        let mut owner: PSID = ptr::null_mut();
        let mut dacl: *mut ACL = ptr::null_mut();
        let mut sd: PSECURITY_DESCRIPTOR = ptr::null_mut();
        // SAFETY: the handle is live and was opened with GENERIC_READ, which
        // carries READ_CONTROL; `owner` and `dacl` point into `sd`, a
        // LocalAlloc'd descriptor owned by `_sd` below.
        let rc = unsafe {
            GetSecurityInfo(
                self.file.as_raw_handle(),
                SE_FILE_OBJECT,
                OWNER_SECURITY_INFORMATION | DACL_SECURITY_INFORMATION,
                &mut owner,
                ptr::null_mut(),
                &mut dacl,
                ptr::null_mut(),
                &mut sd,
            )
        };
        if rc != ERROR_SUCCESS {
            return Err(win32_err("GetSecurityInfo", rc));
        }
        let _sd = LocalBox(sd);
        if owner.is_null() {
            return Err(ImageError::NotAdoptable("has no owner".into()));
        }
        // SAFETY: `owner` is a valid SID inside `sd`, alive while `_sd` is.
        if unsafe { sid_string(owner) }? != owner_sid {
            return Err(ImageError::NotAdoptable(
                "is owned by another account".into(),
            ));
        }
        if dacl.is_null() {
            return Err(ImageError::NotAdoptable(
                "has no access list (everyone may write it)".into(),
            ));
        }
        let mut control: u16 = 0;
        let mut revision: u32 = 0;
        // SAFETY: `sd` is the valid descriptor GetSecurityInfo returned; the
        // two out-pointers are locals.
        if unsafe { GetSecurityDescriptorControl(sd, &mut control, &mut revision) } == 0 {
            return Err(io_err("GetSecurityDescriptorControl"));
        }
        if control & SE_DACL_PROTECTED == 0 {
            return Err(ImageError::NotAdoptable(
                "has an access list that inherits from its folder".into(),
            ));
        }

        let path_w = wide(&self.path);
        let storage = vhdx_storage_type();
        // SAFETY: an all-zero OPEN_VIRTUAL_DISK_PARAMETERS is a valid value;
        // the Version2 arm's GetInfoOnly is set below.
        let mut params: OPEN_VIRTUAL_DISK_PARAMETERS = unsafe { std::mem::zeroed() };
        params.Version = OPEN_VIRTUAL_DISK_VERSION_2;
        params.Anonymous.Version2.GetInfoOnly = 1;
        let mut vhd: HANDLE = ptr::null_mut();
        // SAFETY: every pointer is to a live local; a Version 2 open takes
        // VIRTUAL_DISK_ACCESS_NONE; NO_PARENTS so a differencing disk is
        // refused by its subtype below rather than by a missing parent.
        let rc = unsafe {
            OpenVirtualDisk(
                &storage,
                path_w.as_ptr(),
                VIRTUAL_DISK_ACCESS_NONE,
                OPEN_VIRTUAL_DISK_FLAG_NO_PARENTS,
                &params,
                &mut vhd,
            )
        };
        if rc != ERROR_SUCCESS {
            return Err(ImageError::NotAdoptable(format!(
                "is not a VHDX the host can open ({})",
                std::io::Error::from_raw_os_error(rc as i32)
            )));
        }
        let shape = virtual_disk_shape(vhd);
        // SAFETY: `vhd` was just returned by OpenVirtualDisk and is closed
        // once; `virtual_disk_shape` has returned and holds no copy.
        unsafe { CloseHandle(vhd) };
        let (subtype, size) = shape?;
        if subtype != PROVIDER_SUBTYPE_DYNAMIC {
            return Err(ImageError::NotAdoptable(
                "is not a dynamic VHDX (a fixed or differencing disk)".into(),
            ));
        }
        if size != virtual_size {
            return Err(ImageError::NotAdoptable(
                "has a virtual size that is not the harness image's".into(),
            ));
        }
        Ok(())
    }

    /// Grant the VM's worker account (`S-1-5-83-1-<GUID>`, the raw SID, no
    /// account lookup) read and write on the image, keeping the DACL
    /// protected. proxd does this itself, never the helper.
    pub fn grant_vm_ace(&self, vm_id: &Guid) -> Result<(), ImageError> {
        let sid = sid_from_string(&vm_account_sid(vm_id))?;
        let handle = self.dacl_handle()?;
        let mut old: *mut ACL = ptr::null_mut();
        let mut sd: PSECURITY_DESCRIPTOR = ptr::null_mut();
        // SAFETY: the handle is live and carries READ_CONTROL; `old` points
        // into `sd`, owned by `_sd` below.
        let rc = unsafe {
            GetSecurityInfo(
                handle.as_raw_handle(),
                SE_FILE_OBJECT,
                DACL_SECURITY_INFORMATION,
                ptr::null_mut(),
                ptr::null_mut(),
                &mut old,
                ptr::null_mut(),
                &mut sd,
            )
        };
        if rc != ERROR_SUCCESS {
            return Err(win32_err("GetSecurityInfo", rc));
        }
        let _sd = LocalBox(sd);
        let entry = EXPLICIT_ACCESS_W {
            grfAccessPermissions: FILE_GENERIC_READ | FILE_GENERIC_WRITE,
            grfAccessMode: GRANT_ACCESS,
            grfInheritance: NO_INHERITANCE,
            Trustee: TRUSTEE_W {
                pMultipleTrustee: ptr::null_mut(),
                MultipleTrusteeOperation: NO_MULTIPLE_TRUSTEE,
                TrusteeForm: TRUSTEE_IS_SID,
                TrusteeType: TRUSTEE_IS_UNKNOWN,
                ptstrName: sid.0.cast(),
            },
        };
        let mut new: *mut ACL = ptr::null_mut();
        // SAFETY: `entry` names the SID owned by `sid` (alive for the call);
        // `old` is valid while `_sd` lives; `new` receives a LocalAlloc'd
        // ACL owned by `_new` below.
        let rc = unsafe { SetEntriesInAclW(1, &entry, old, &mut new) };
        if rc != ERROR_SUCCESS {
            return Err(win32_err("SetEntriesInAcl", rc));
        }
        let _new = LocalBox(new.cast());
        set_protected_dacl(&handle, new)
    }

    /// Remove every ACE for this VM's worker account. Returns how many went.
    pub fn revoke_vm_ace(&self, vm_id: &Guid) -> Result<usize, ImageError> {
        let sid = vm_account_sid(vm_id);
        self.remove_aces(|s| s == sid)
    }

    /// Remove every per-VM worker-account ACE (`S-1-5-83-1-*`), whichever
    /// VM it names: the reconcile sweep, run only while this proxd holds
    /// the lock, so no live VM of a running proxd is ever stripped.
    pub fn strip_vm_aces(&self) -> Result<usize, ImageError> {
        self.remove_aces(is_vm_account_sid)
    }

    /// Release the lock and delete the image: the reset for a file this
    /// proxd created and nothing ever wrote. The lock handle never shares
    /// delete (the name stays bound while held), so the delete runs through
    /// a fresh handle opened at once with no sharing at all, which only an
    /// unopened file admits, and only if it is still the file this lock
    /// held (same volume and file index); otherwise the file stays.
    pub fn delete(self) -> Result<(), ImageError> {
        let held = file_information(&self.file)?;
        let path = self.path.clone();
        drop(self);
        let file = std::fs::OpenOptions::new()
            .access_mode(DELETE | FILE_READ_ATTRIBUTES)
            .share_mode(0)
            .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
            .open(&path)
            .map_err(|source| ImageError::Io {
                context: "open for delete",
                source,
            })?;
        let now = file_information(&file)?;
        if (
            now.dwVolumeSerialNumber,
            now.nFileIndexHigh,
            now.nFileIndexLow,
        ) != (
            held.dwVolumeSerialNumber,
            held.nFileIndexHigh,
            held.nFileIndexLow,
        ) {
            return Err(ImageError::Io {
                context: "delete: the file was replaced after its lock was released; left in place",
                source: std::io::Error::from(std::io::ErrorKind::AlreadyExists),
            });
        }
        let info = FILE_DISPOSITION_INFO { DeleteFile: 1 };
        // SAFETY: the handle is live and carries DELETE; `info` is a valid
        // FILE_DISPOSITION_INFO whose size is passed, outliving the call.
        let ok = unsafe {
            SetFileInformationByHandle(
                file.as_raw_handle(),
                FileDispositionInfo,
                ptr::from_ref(&info).cast(),
                size_of::<FILE_DISPOSITION_INFO>() as u32,
            )
        };
        if ok == 0 {
            return Err(io_err("SetFileInformationByHandle"));
        }
        Ok(())
    }

    /// A short-lived handle that may read and write the DACL, opened without
    /// following a link (the lock handle's no-delete sharing keeps the name
    /// bound to the locked file meanwhile).
    fn dacl_handle(&self) -> Result<File, ImageError> {
        std::fs::OpenOptions::new()
            .access_mode(READ_CONTROL | WRITE_DAC)
            .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE)
            .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
            .open(&self.path)
            .map_err(|source| ImageError::Io {
                context: "open for the access list",
                source,
            })
    }

    fn remove_aces(&self, matches: impl Fn(&str) -> bool) -> Result<usize, ImageError> {
        let handle = self.dacl_handle()?;
        let mut dacl: *mut ACL = ptr::null_mut();
        let mut sd: PSECURITY_DESCRIPTOR = ptr::null_mut();
        // SAFETY: the handle is live and carries READ_CONTROL; `dacl` points
        // into `sd`, a LocalAlloc'd descriptor owned by `_sd` below and
        // edited in place.
        let rc = unsafe {
            GetSecurityInfo(
                handle.as_raw_handle(),
                SE_FILE_OBJECT,
                DACL_SECURITY_INFORMATION,
                ptr::null_mut(),
                ptr::null_mut(),
                &mut dacl,
                ptr::null_mut(),
                &mut sd,
            )
        };
        if rc != ERROR_SUCCESS {
            return Err(win32_err("GetSecurityInfo", rc));
        }
        let _sd = LocalBox(sd);
        if dacl.is_null() {
            return Ok(0);
        }
        // SAFETY: `dacl` is a valid ACL inside `sd`.
        let count = unsafe { (*dacl).AceCount };
        let mut removed = 0usize;
        // Highest index first, so a deletion never shifts an index still to
        // visit.
        for index in (0..u32::from(count)).rev() {
            let mut ace: *mut c_void = ptr::null_mut();
            // SAFETY: `index` < AceCount of the valid `dacl`; `ace` receives
            // a pointer into it.
            if unsafe { GetAce(dacl, index, &mut ace) } == 0 {
                return Err(io_err("GetAce"));
            }
            // SAFETY: every ACE begins with an ACE_HEADER.
            let kind = unsafe { (*ace.cast::<ACE_HEADER>()).AceType };
            if kind != ACCESS_ALLOWED_ACE_TYPE && kind != ACCESS_DENIED_ACE_TYPE {
                continue;
            }
            // SAFETY: allowed and denied ACEs share ACCESS_ALLOWED_ACE's
            // layout; the SID starts at `SidStart` and lies inside the ACE.
            let sid = unsafe { ptr::addr_of_mut!((*ace.cast::<ACCESS_ALLOWED_ACE>()).SidStart) };
            // SAFETY: `sid` points to the ACE's valid SID.
            if matches(&unsafe { sid_string(sid.cast()) }?) {
                // SAFETY: `index` is a valid index of the writable `dacl`
                // (no earlier index has been deleted in this pass).
                if unsafe { DeleteAce(dacl, index) } == 0 {
                    return Err(io_err("DeleteAce"));
                }
                removed += 1;
            }
        }
        if removed > 0 {
            set_protected_dacl(&handle, dacl)?;
        }
        Ok(removed)
    }
}

impl Drop for ImageLock {
    fn drop(&mut self) {
        let mut ov = lock_overlapped();
        // SAFETY: the handle is live until `file` drops after this; unlocking
        // the byte this handle locked at `acquire` (an explicit unlock, as
        // Windows releases a closed handle's locks only eventually).
        unsafe { UnlockFileEx(self.file.as_raw_handle(), 0, 1, 0, &mut ov) };
    }
}

fn lock_overlapped() -> OVERLAPPED {
    // SAFETY: an all-zero OVERLAPPED is a valid value; only the offset is set.
    let mut ov: OVERLAPPED = unsafe { std::mem::zeroed() };
    ov.Anonymous.Anonymous.Offset = IMAGE_LOCK_OFFSET as u32;
    ov.Anonymous.Anonymous.OffsetHigh = (IMAGE_LOCK_OFFSET >> 32) as u32;
    ov
}

/// Write `dacl` as the file's DACL and keep it protected (an unflagged
/// write would let the parent's inheritable ACEs flow back in).
fn set_protected_dacl(handle: &File, dacl: *const ACL) -> Result<(), ImageError> {
    // SAFETY: the handle is live and carries WRITE_DAC; `dacl` is a valid
    // ACL owned by the caller for the call's duration; owner, group and
    // SACL are not written (null).
    let rc = unsafe {
        SetSecurityInfo(
            handle.as_raw_handle(),
            SE_FILE_OBJECT,
            DACL_SECURITY_INFORMATION | PROTECTED_DACL_SECURITY_INFORMATION,
            ptr::null_mut(),
            ptr::null_mut(),
            dacl,
            ptr::null(),
        )
    };
    if rc != ERROR_SUCCESS {
        return Err(win32_err("SetSecurityInfo", rc));
    }
    Ok(())
}

/// The provider subtype and virtual size of an opened virtual disk.
fn virtual_disk_shape(vhd: HANDLE) -> Result<(u32, u64), ImageError> {
    let query = |version| -> Result<GET_VIRTUAL_DISK_INFO, ImageError> {
        // SAFETY: an all-zero GET_VIRTUAL_DISK_INFO is a valid value; only
        // Version is set before the call fills the union.
        let mut info: GET_VIRTUAL_DISK_INFO = unsafe { std::mem::zeroed() };
        info.Version = version;
        let mut size = std::mem::size_of::<GET_VIRTUAL_DISK_INFO>() as u32;
        // SAFETY: `vhd` is a live virtual-disk handle (the caller's); `info`
        // is `size` bytes, enough for the fixed-size SIZE and
        // PROVIDER_SUBTYPE arms; the size-used out-pointer is optional.
        let rc = unsafe { GetVirtualDiskInformation(vhd, &mut size, &mut info, ptr::null_mut()) };
        if rc != ERROR_SUCCESS {
            return Err(win32_err("GetVirtualDiskInformation", rc));
        }
        Ok(info)
    };
    let subtype = query(GET_VIRTUAL_DISK_INFO_PROVIDER_SUBTYPE)?;
    let size = query(GET_VIRTUAL_DISK_INFO_SIZE)?;
    // SAFETY: each union arm read is the one its Version asked the call to
    // fill.
    Ok(unsafe {
        (
            subtype.Anonymous.ProviderSubtype,
            size.Anonymous.Size.VirtualSize,
        )
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::image::ImageError;
    use std::str::FromStr;

    const GIB: u64 = 1 << 30;

    fn owner() -> String {
        crate::current_user_sid().unwrap()
    }

    /// Runs unelevated (the CI windows lane): the daemon creates its own
    /// image, the adopt checks pass on it, the lock is exclusive across
    /// opens and released on drop, and a second create of the same name
    /// fails rather than replacing it.
    #[test]
    fn create_lock_and_adopt() {
        let tmp = tempfile_dir();
        let path = tmp.join("harness_image.vhdx");
        create_virtual_disk(&path, GIB, &owner()).unwrap();
        let err = create_virtual_disk(&path, GIB, &owner()).unwrap_err();
        assert!(
            matches!(&err, ImageError::Io { source, .. } if source.kind() == std::io::ErrorKind::AlreadyExists),
            "{err}"
        );

        let lock = ImageLock::acquire(&path).unwrap();
        lock.check_adoptable(&owner(), GIB).unwrap();
        let wrong = lock.check_adoptable(&owner(), 2 * GIB).unwrap_err();
        assert!(matches!(wrong, ImageError::NotAdoptable(_)), "{wrong}");
        assert!(matches!(ImageLock::acquire(&path), Err(ImageError::InUse)));
        drop(lock);
        drop(ImageLock::acquire(&path).expect("free once the holder dropped"));

        let missing = ImageLock::acquire(&tmp.join("absent.vhdx")).unwrap_err();
        assert!(missing.is_not_found(), "{missing}");
        let _ = std::fs::remove_dir_all(&tmp);
    }

    /// The reset delete removes the held file, and refuses while another
    /// handle has it open (the worker's, in production) — the file stays.
    #[test]
    fn delete_removes_only_an_unopened_image() {
        let tmp = tempfile_dir();
        let path = tmp.join("harness_image.vhdx");
        create_virtual_disk(&path, GIB, &owner()).unwrap();
        let other = std::fs::OpenOptions::new()
            .read(true)
            .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE)
            .open(&path)
            .unwrap();
        let err = ImageLock::acquire(&path).unwrap().delete().unwrap_err();
        assert!(matches!(err, ImageError::Io { .. }), "{err}");
        assert!(path.exists(), "an opened image is never deleted");
        drop(other);
        ImageLock::acquire(&path).unwrap().delete().unwrap();
        assert!(!path.exists());
        let _ = std::fs::remove_dir_all(&tmp);
    }

    /// The per-VM ACE is granted once per VM and removed exactly: a revoke
    /// takes only its own VM's ACE; the sweep takes every per-VM ACE and
    /// leaves the owner's.
    #[test]
    fn vm_aces_are_granted_revoked_and_swept() {
        let tmp = tempfile_dir();
        let path = tmp.join("harness_image.vhdx");
        create_virtual_disk(&path, GIB, &owner()).unwrap();
        let lock = ImageLock::acquire(&path).unwrap();
        let a = Guid::from_str("01234567-89ab-cdef-0123-456789abcdef").unwrap();
        let b = Guid::from_str("6f2a1c3e-9b4d-4e8f-8a1b-2c3d4e5f6a7b").unwrap();
        lock.grant_vm_ace(&a).unwrap();
        lock.grant_vm_ace(&b).unwrap();
        assert_eq!(lock.revoke_vm_ace(&a).unwrap(), 1);
        assert_eq!(lock.revoke_vm_ace(&a).unwrap(), 0);
        lock.grant_vm_ace(&a).unwrap();
        assert_eq!(lock.strip_vm_aces().unwrap(), 2);
        assert_eq!(lock.strip_vm_aces().unwrap(), 0);
        // The DACL stayed protected and the owner's ACE stayed.
        lock.check_adoptable(&owner(), GIB).unwrap();
        assert_eq!(file_owner_sid(&path).unwrap(), owner());
        drop(lock);
        let _ = std::fs::remove_dir_all(&tmp);
    }

    /// A fresh, uniquely named directory under the system temp dir (this
    /// crate takes no tempfile dependency); each test removes its own.
    fn tempfile_dir() -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "proxenos-hcs-image-{}",
            uuid::Uuid::new_v4().simple()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }
}
