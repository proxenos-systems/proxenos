// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! Owner-scoped file-ACL custody (byzantion/7.3, `future/0036` half b,
//! Windows) — the safe API behind `proxenos-mesh`'s key-file custody checks
//! (`proxenos-mesh` is `unsafe`-free; the Win32 FFI lives here, beside the
//! M12.5b named-pipe SDDL code in `pipe_security.rs`).
//!
//! The custody equivalence (the byzantion/7.3 parity contract): unix `0600` +
//! refuse-group/world ↔ Windows owner-only DACL + refuse any grant beyond
//! {file owner, SYSTEM, Administrators} — the Win32-OpenSSH user-key posture.
//! The check CANNOT exclude SYSTEM/Administrators: they can take ownership
//! regardless (SeTakeOwnership, and SeBackupPrivilege bypasses the DACL
//! wholesale) — a file ACL is not a boundary against the OS TCB, exactly as
//! unix `0600` is no boundary against root. The check's job is the same as
//! unix's: **no OTHER USER can read the key.**
//!
//! The create posture ([`owner_only_sddl`]) grants **owner + SYSTEM**, not
//! literally one ACE. Excluding SYSTEM buys zero (see above) while costing
//! real ACCESS_DENIED noise from OS-context services (Defender, VSS,
//! indexing) that open files by name without backup semantics. SYSTEM but
//! not Administrators: SYSTEM is the OS, with legitimate by-name opens;
//! Administrators is a set of *human* accounts with no such need. Tolerating
//! on read is not granting on create — Administrators on read is an
//! inheritance artifact we cannot prevent and whose exclusion buys nothing;
//! in our own SDDL it would be a grant we chose.
//!
//! Two Win32 error idioms sit side by side in this file — do not mix them:
//! `Get/SetNamedSecurityInfoW` / `Get/SetSecurityInfo` return a `WIN32_ERROR`
//! **directly** (`io::Error::from_raw_os_error(rc as i32)`); everything else
//! is `BOOL` + `GetLastError` (`io::Error::last_os_error()`). Using
//! `last_os_error()` after a failed `GetNamedSecurityInfoW` yields "The
//! operation completed successfully."
//!
//! Scope and failure notes:
//! - **File-scoped, not directories.** `SE_FILE_OBJECT` accepts a directory,
//!   but the owner-only DACL here carries no `OICI` inherit flags — applied
//!   to a directory it would silently break child inheritance. Key *files*
//!   only; the state DIRECTORY's posture is its own SDDL
//!   ([`crate::owner_only_dir_sddl`], gortyn/phase-8 review W44), written by
//!   [`create_owner_only_dir`] / [`adopt_owner_only_dir`] and read back for
//!   [`crate::state_custody`] by [`read_object_security`]. Its rule is exact
//!   (owner + SYSTEM), unlike [`acl_grants_beyond_owner`]'s, which tolerates
//!   Administrators on a key file.
//! - **Non-ACL filesystems fail closed.** On FAT32/exFAT/some SMB shares the
//!   security calls fail (or synthesize an Everyone DACL); the error/refusal
//!   propagates — a filesystem that cannot express a DACL cannot protect a
//!   key.
//! - **Never combine a caller-held `share_mode(0)` handle with the by-name
//!   functions** ([`set_owner_only_acl`], [`acl_grants_beyond_owner`]): they
//!   open the file by name internally and would fail
//!   `ERROR_SHARING_VIOLATION`. The create path avoids this by construction —
//!   [`create_owner_only_file`] does everything through its own handle.

use std::ffi::OsString;
use std::fs::File;
use std::io;
use std::os::windows::ffi::{OsStrExt, OsStringExt};
use std::os::windows::io::AsRawHandle;
use std::path::{Path, PathBuf};

use windows_sys::Win32::Foundation::{BOOL, ERROR_SUCCESS, HANDLE, LocalFree};
use windows_sys::Win32::Security::Authorization::{
    ConvertSidToStringSidW, ConvertStringSecurityDescriptorToSecurityDescriptorW,
    GetNamedSecurityInfoW, GetSecurityInfo, SE_FILE_OBJECT, SetNamedSecurityInfoW, SetSecurityInfo,
};
use windows_sys::Win32::Security::{
    ACCESS_ALLOWED_ACE, ACE_HEADER, ACL, ACL_SIZE_INFORMATION, AclSizeInformation,
    CreateWellKnownSid, DACL_SECURITY_INFORMATION, EqualSid, GetAce, GetAclInformation,
    GetSecurityDescriptorControl, GetSecurityDescriptorDacl, GetSecurityDescriptorOwner,
    LookupAccountSidW, OWNER_SECURITY_INFORMATION, PROTECTED_DACL_SECURITY_INFORMATION,
    PSECURITY_DESCRIPTOR, PSID, SE_DACL_PROTECTED, SECURITY_ATTRIBUTES,
    SECURITY_DESCRIPTOR_CONTROL, SECURITY_MAX_SID_SIZE, SID_NAME_USE, WELL_KNOWN_SID_TYPE,
    WinBuiltinAdministratorsSid, WinLocalSystemSid,
};
use windows_sys::Win32::Storage::FileSystem::{
    CreateDirectoryW, FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OPEN_REPARSE_POINT,
    FILE_READ_ATTRIBUTES, GetFinalPathNameByHandleW, READ_CONTROL,
};

use crate::dir_custody::{DaclEntry, ObjectSecurity, owner_only_dir_sddl};

/// SDDL revision passed to `ConvertStringSecurityDescriptorToSecurityDescriptorW`
/// (the `pipe_security.rs` twin — private there, redeclared rather than coupled).
const SDDL_REVISION_1: u32 = 1;

// DACL ACE types, from winnt.h (`ACCESS_*_ACE_TYPE`). Declared locally as `u8`
// to match `ACE_HEADER::AceType`: windows-sys types these `u32` and files them
// under `Win32_System_SystemServices` — a ~2600-constant module we would
// enable for nothing else, and which would still need the `as u8` cast. These
// values are frozen NT ABI.
const ACCESS_ALLOWED_ACE_TYPE: u8 = 0;
const ACCESS_DENIED_ACE_TYPE: u8 = 1;
const ACCESS_DENIED_OBJECT_ACE_TYPE: u8 = 6;
const ACCESS_ALLOWED_CALLBACK_ACE_TYPE: u8 = 9;
const ACCESS_DENIED_CALLBACK_ACE_TYPE: u8 = 10;
const ACCESS_DENIED_CALLBACK_OBJECT_ACE_TYPE: u8 = 12;

// File-access masks, from winnt.h. `WRITE_DAC` (0x40000) is the standard
// right `SetSecurityInfo` needs on the handle; `FILE_GENERIC_WRITE`
// (0x120116 = STANDARD_RIGHTS_WRITE | FILE_WRITE_DATA | FILE_WRITE_ATTRIBUTES
// | FILE_WRITE_EA | FILE_APPEND_DATA | SYNCHRONIZE) is what `write(true)`
// would have requested — with `access_mode` set, std passes the mask verbatim,
// so both must be named explicitly. STANDARD_RIGHTS_WRITE == READ_CONTROL
// (0x20000), which is what lets `GetSecurityInfo` read the owner off the same
// handle. windows-sys files these under `Win32_Storage_FileSystem` — not
// enabled, same reasoning as the ACE types above. Frozen NT ABI.
const WRITE_DAC: u32 = 0x0004_0000;
const FILE_GENERIC_WRITE: u32 = 0x0012_0116;

/// An owned `LocalAlloc`'d pointer (a self-relative `SECURITY_DESCRIPTOR` or a
/// `ConvertSidToStringSidW` string), freed exactly once on drop. Bind it to a
/// *named* variable (`let _sd = …`, never `let _ = …` — that drops at end of
/// statement) and keep it alive for as long as anything points INTO the
/// allocation (owner SIDs and DACLs returned by the security-info calls are
/// interior pointers, with no borrow-checker help).
struct LocalFreeGuard(*mut core::ffi::c_void);

impl Drop for LocalFreeGuard {
    fn drop(&mut self) {
        if !self.0.is_null() {
            // SAFETY: the pointer was LocalAlloc'd by the Win32 call that
            // produced it and is freed exactly once here.
            unsafe {
                LocalFree(self.0);
            }
        }
    }
}

/// `path` as a NUL-terminated UTF-16 buffer for `PCWSTR` parameters.
fn wide_path(path: &Path) -> Vec<u16> {
    path.as_os_str()
        .encode_wide()
        .chain(std::iter::once(0))
        .collect()
}

/// Render `sid` as its `S-1-…` string (locale-independent, always available).
fn sid_string(sid: PSID) -> io::Result<String> {
    let mut pw: *mut u16 = std::ptr::null_mut();
    // SAFETY: `sid` is a valid SID (kernel-produced by the callers); on
    // success `pw` receives a LocalAlloc'd NUL-terminated UTF-16 string,
    // owned by the guard below. BOOL + GetLastError idiom.
    let ok = unsafe { ConvertSidToStringSidW(sid, &mut pw) };
    if ok == 0 {
        return Err(io::Error::last_os_error());
    }
    let _guard = LocalFreeGuard(pw.cast());
    let mut len = 0usize;
    // SAFETY: `pw` is NUL-terminated by contract; we walk to the terminator.
    while unsafe { *pw.add(len) } != 0 {
        len += 1;
    }
    // SAFETY: `len` u16s at `pw` were just verified readable.
    Ok(String::from_utf16_lossy(unsafe {
        std::slice::from_raw_parts(pw, len)
    }))
}

/// Best-effort `DOMAIN\Name` for `sid` — `None` when unresolvable (an orphaned
/// SID, no lookup authority). The account *name* is locale/domain-dependent,
/// which is why callers always pair it with the SID string.
fn lookup_account(sid: PSID) -> Option<String> {
    let mut name_len: u32 = 0;
    let mut dom_len: u32 = 0;
    let mut use_kind: SID_NAME_USE = 0;
    // SAFETY: sizing call — null buffers with zero lengths; it fails with
    // ERROR_INSUFFICIENT_BUFFER and writes the required lengths.
    let ok = unsafe {
        LookupAccountSidW(
            std::ptr::null(),
            sid,
            std::ptr::null_mut(),
            &mut name_len,
            std::ptr::null_mut(),
            &mut dom_len,
            &mut use_kind,
        )
    };
    if ok != 0 || name_len == 0 {
        return None;
    }
    let mut name = vec![0u16; name_len as usize];
    let mut dom = vec![0u16; dom_len as usize];
    // SAFETY: both buffers are sized per the call above; the in/out lengths
    // are their capacities.
    let ok = unsafe {
        LookupAccountSidW(
            std::ptr::null(),
            sid,
            name.as_mut_ptr(),
            &mut name_len,
            dom.as_mut_ptr(),
            &mut dom_len,
            &mut use_kind,
        )
    };
    if ok == 0 {
        return None;
    }
    // On success the out-lengths EXCLUDE the terminating NUL.
    let name = String::from_utf16_lossy(&name[..name_len as usize]);
    let dom = String::from_utf16_lossy(&dom[..dom_len as usize]);
    Some(if dom.is_empty() {
        name
    } else {
        format!("{dom}\\{name}")
    })
}

/// Render a principal for an error message: `NAME (SID)` when the name
/// resolves, the bare SID string otherwise. The SID is ALWAYS present —
/// account names are locale-dependent (the ledger-3 icacls objection), so
/// operator-facing text and tests key on the SID.
fn render_sid(sid: PSID) -> String {
    let sid_str = match sid_string(sid) {
        Ok(s) => s,
        Err(_) => return "<unrenderable SID>".to_string(),
    };
    match lookup_account(sid) {
        Some(name) => format!("{name} ({sid_str})"),
        None => sid_str,
    }
}

/// A well-known SID in an 8-aligned buffer (`SID::SubAuthority` is `[u32]` at
/// offset 8; a byte buffer would hand advapi32 unaligned u32 accesses).
/// 72 bytes ≥ `SECURITY_MAX_SID_SIZE` (68).
fn well_known_sid(kind: WELL_KNOWN_SID_TYPE) -> io::Result<[u64; 9]> {
    const _: () = assert!(std::mem::size_of::<[u64; 9]>() >= SECURITY_MAX_SID_SIZE as usize);
    let mut buf = [0u64; 9];
    let mut len = std::mem::size_of_val(&buf) as u32;
    // SAFETY: `buf` is a writable 72-byte 8-aligned buffer, `len` its size
    // in/out; no domain SID is needed for the well-known kinds used here.
    // BOOL + GetLastError idiom.
    let ok = unsafe {
        CreateWellKnownSid(
            kind,
            std::ptr::null_mut(),
            buf.as_mut_ptr().cast(),
            &mut len,
        )
    };
    if ok == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(buf)
}

/// The decision-A create posture: full control for the file's owner and
/// SYSTEM, protected (`P` — inheritance blocked). See the module docs for why
/// SYSTEM is granted and Administrators deliberately is not.
fn owner_only_sddl(owner_sid: &str) -> String {
    format!("D:P(A;;FA;;;{owner_sid})(A;;FA;;;SY)")
}

/// Parse `sddl` into an owned security descriptor and the DACL pointer INTO
/// it. The returned guard must outlive every use of the DACL pointer. A
/// `D:NO_ACCESS_CONTROL` sddl yields a null DACL pointer, passed through
/// deliberately (assigning a NULL DACL = unrestricted — the tests use it).
fn parse_sddl_dacl(sddl: &str) -> io::Result<(LocalFreeGuard, *const ACL)> {
    let guard = parse_sddl(sddl)?;
    let sd: PSECURITY_DESCRIPTOR = guard.0;
    let mut present: BOOL = 0;
    let mut dacl: *mut ACL = std::ptr::null_mut();
    let mut defaulted: BOOL = 0;
    // SAFETY: `sd` is the valid descriptor parsed above; the out-params are
    // writable locals. `dacl` (possibly null) points INTO `sd` — the guard
    // keeps it alive. BOOL + GetLastError idiom.
    let ok = unsafe { GetSecurityDescriptorDacl(sd, &mut present, &mut dacl, &mut defaulted) };
    if ok == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok((guard, dacl as *const ACL))
}

/// Parse `sddl` into an owned self-relative security descriptor (the guard
/// owns it; its `.0` is the `PSECURITY_DESCRIPTOR`).
fn parse_sddl(sddl: &str) -> io::Result<LocalFreeGuard> {
    let wide: Vec<u16> = sddl.encode_utf16().chain(std::iter::once(0)).collect();
    let mut sd: PSECURITY_DESCRIPTOR = std::ptr::null_mut();
    // SAFETY: `wide` is a valid NUL-terminated UTF-16 buffer alive for the
    // call; on success `sd` receives a LocalAlloc'd self-relative descriptor
    // (owned by the guard); the optional out-size pointer is null. BOOL +
    // GetLastError idiom (mirrors `PipeSecurity::from_sddl`).
    let ok = unsafe {
        ConvertStringSecurityDescriptorToSecurityDescriptorW(
            wide.as_ptr(),
            SDDL_REVISION_1,
            &mut sd,
            std::ptr::null_mut(),
        )
    };
    if ok == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(LocalFreeGuard(sd))
}

/// The file's owner SID as its `S-1-…` string, queried by name.
fn file_owner_sid_string(path: &Path) -> io::Result<String> {
    let wide = wide_path(path);
    let mut owner: PSID = std::ptr::null_mut();
    let mut sd: PSECURITY_DESCRIPTOR = std::ptr::null_mut();
    // SAFETY: `wide` is NUL-terminated and alive for the call; the out-params
    // are writable locals. WIN32_ERROR-return idiom: on failure NOTHING is
    // allocated (the guard is constructed only after the success check); on
    // success `owner` points INTO `sd`, which the guard owns.
    let rc = unsafe {
        GetNamedSecurityInfoW(
            wide.as_ptr(),
            SE_FILE_OBJECT,
            OWNER_SECURITY_INFORMATION,
            &mut owner,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            &mut sd,
        )
    };
    if rc != ERROR_SUCCESS {
        return Err(io::Error::from_raw_os_error(rc as i32));
    }
    let _sd = LocalFreeGuard(sd);
    sid_string(owner)
}

/// Is `path` owned by an account the trusted files' owner rule refuses
/// ([`crate::file_owner_admitted`], for this process's account)?
/// `Ok(Some(owner))` names it, rendered `NAME (SID)`; `Ok(None)` means
/// the owner is admitted. The mesh key files' owner check (owed
/// release-readiness/t9/111): [`acl_grants_beyond_owner`] tolerates a grant
/// to the file's owner, and an owner can rewrite the DACL whatever it says,
/// so an owner from outside the set would pass that check and re-grant the
/// file.
pub fn file_owner_refused(path: &Path) -> io::Result<Option<String>> {
    let daemon_sid = crate::current_process_user_sid()?;
    let wide = wide_path(path);
    let mut owner: PSID = std::ptr::null_mut();
    let mut sd: PSECURITY_DESCRIPTOR = std::ptr::null_mut();
    // SAFETY: as file_owner_sid_string: `wide` is NUL-terminated and alive
    // for the call; the out-params are writable locals; on failure nothing is
    // allocated, on success `owner` points INTO `sd`, which the guard owns
    // through the rendering below.
    let rc = unsafe {
        GetNamedSecurityInfoW(
            wide.as_ptr(),
            SE_FILE_OBJECT,
            OWNER_SECURITY_INFORMATION,
            &mut owner,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            &mut sd,
        )
    };
    if rc != ERROR_SUCCESS {
        return Err(io::Error::from_raw_os_error(rc as i32));
    }
    let _sd = LocalFreeGuard(sd);
    if crate::file_owner_admitted(&sid_string(owner)?, &daemon_sid) {
        Ok(None)
    } else {
        Ok(Some(render_sid(owner)))
    }
}

/// Does `path`'s DACL grant access to any principal beyond {file owner,
/// SYSTEM, Administrators}? `Ok(Some(principal))` names the first offending
/// principal (rendered `NAME (SID)`); `Ok(None)` means the custody posture
/// holds. The Windows twin of the unix `mode & 0o077 != 0` refusal — and like
/// it, deliberately mask-blind: ANY allow-ACE for a non-tolerated SID refuses,
/// whatever rights it grants (unix refuses `0o610` too). Unrecognized ACE
/// types refuse (fail closed): a false refusal is a loud startup error; a
/// false accept silently shares a key forever. Deny ACEs are skipped — a deny
/// is not a grant. A NULL DACL (unrestricted) refuses.
pub fn acl_grants_beyond_owner(path: &Path) -> io::Result<Option<String>> {
    let wide = wide_path(path);
    let mut owner: PSID = std::ptr::null_mut();
    let mut dacl: *mut ACL = std::ptr::null_mut();
    let mut sd: PSECURITY_DESCRIPTOR = std::ptr::null_mut();
    // SAFETY: `wide` is NUL-terminated and alive for the call; the out-params
    // are writable locals. WIN32_ERROR-return idiom: on failure NOTHING is
    // allocated (guard constructed after the check); on success `owner` and
    // `dacl` point INTO `sd`, owned by the named guard below — which must
    // stay alive through the whole ACE walk.
    let rc = unsafe {
        GetNamedSecurityInfoW(
            wide.as_ptr(),
            SE_FILE_OBJECT,
            OWNER_SECURITY_INFORMATION | DACL_SECURITY_INFORMATION,
            &mut owner,
            std::ptr::null_mut(),
            &mut dacl,
            std::ptr::null_mut(),
            &mut sd,
        )
    };
    if rc != ERROR_SUCCESS {
        return Err(io::Error::from_raw_os_error(rc as i32));
    }
    let _sd = LocalFreeGuard(sd);

    // A NULL DACL is "everyone: full control" — the opposite of custody.
    // (An EMPTY DACL — present, zero ACEs — denies everyone and passes.)
    if dacl.is_null() {
        return Ok(Some("<NULL DACL - unrestricted>".to_string()));
    }

    let system = well_known_sid(WinLocalSystemSid)?;
    let admins = well_known_sid(WinBuiltinAdministratorsSid)?;
    let system_sid = system.as_ptr() as PSID;
    let admins_sid = admins.as_ptr() as PSID;

    let mut info = ACL_SIZE_INFORMATION {
        AceCount: 0,
        AclBytesInUse: 0,
        AclBytesFree: 0,
    };
    // SAFETY: `dacl` is non-null (checked above) and points into the live
    // `sd`; `info` is a writable ACL_SIZE_INFORMATION sized by size_of. BOOL
    // + GetLastError idiom.
    let ok = unsafe {
        GetAclInformation(
            dacl,
            (&raw mut info).cast(),
            std::mem::size_of::<ACL_SIZE_INFORMATION>() as u32,
            AclSizeInformation,
        )
    };
    if ok == 0 {
        return Err(io::Error::last_os_error());
    }

    for i in 0..info.AceCount {
        let mut ace: *mut core::ffi::c_void = std::ptr::null_mut();
        // SAFETY: `i < AceCount` per the size query above; on success `ace`
        // points to a kernel-validated ACE inside `dacl` (alive via `_sd`).
        // BOOL + GetLastError idiom.
        let ok = unsafe { GetAce(dacl, i, &mut ace) };
        if ok == 0 {
            return Err(io::Error::last_os_error());
        }
        // SAFETY: every ACE begins with an ACE_HEADER; we read the type
        // through the raw pointer without materializing the struct.
        let ace_type = unsafe { (*(ace as *const ACE_HEADER)).AceType };
        match ace_type {
            // Types 0 and 9 share ACCESS_ALLOWED_ACE's exact layout
            // ({Header, Mask, SidStart}); the callback variant appends its
            // conditional expression AFTER the SID.
            ACCESS_ALLOWED_ACE_TYPE | ACCESS_ALLOWED_CALLBACK_ACE_TYPE => {
                // SAFETY: layout per the arm above. `SidStart` is the first
                // u32 of a VARIABLE-LENGTH SID: take its address through the
                // raw pointer — NEVER materialize the ACE struct (it is
                // `Copy`; `let a = *ptr; &a.SidStart` would point into a
                // 12-byte stack copy and EqualSid would read off the end).
                let sid =
                    unsafe { &raw const (*(ace as *const ACCESS_ALLOWED_ACE)).SidStart } as PSID;
                // SAFETY: both SIDs of each pair are valid and alive (`sid`
                // inside `_sd`; owner inside `_sd`; the well-known buffers on
                // this stack frame). EqualSid's FALSE covers both "not equal"
                // and "invalid SID" — either way not tolerated, which is the
                // fail-closed answer we want; we deliberately don't
                // distinguish.
                let tolerated = unsafe {
                    EqualSid(sid, owner) != 0
                        || EqualSid(sid, system_sid) != 0
                        || EqualSid(sid, admins_sid) != 0
                };
                if !tolerated {
                    return Ok(Some(render_sid(sid)));
                }
            }
            // A deny never grants — identifiable by type alone, no layout
            // parse needed.
            ACCESS_DENIED_ACE_TYPE
            | ACCESS_DENIED_OBJECT_ACE_TYPE
            | ACCESS_DENIED_CALLBACK_ACE_TYPE
            | ACCESS_DENIED_CALLBACK_OBJECT_ACE_TYPE => {}
            // Object ACEs (5/11) and anything future: the SID is NOT at
            // ACCESS_ALLOWED_ACE::SidStart (object ACEs interpose Flags +
            // up to two GUIDs, offset varying with Flags) — we cannot locate
            // it without a per-type layout parse, so refuse rather than
            // guess. Object ACEs are a directory-service construct that
            // never legitimately appears on a key file.
            other => return Ok(Some(format!("<unrecognized ACE type {other}>"))),
        }
    }
    Ok(None)
}

/// Replace `path`'s DACL with the protected owner-only posture (owner +
/// SYSTEM full control, inheritance blocked — decision A; see the module
/// docs). For files that already exist — provisioning, test fixtures; the
/// create path uses [`create_owner_only_file`] instead, which never exposes
/// the file under an inherited ACL at all.
pub fn set_owner_only_acl(path: &Path) -> io::Result<()> {
    let owner = file_owner_sid_string(path)?;
    let (_guard, dacl) = parse_sddl_dacl(&owner_only_sddl(&owner))?;
    let wide = wide_path(path);
    // SAFETY: `wide` is NUL-terminated and alive for the call; `dacl` points
    // into `_guard`'s descriptor, alive past the call (named binding, scope
    // end). PROTECTED blocks inheritance so the explicit DACL is the whole
    // story. WIN32_ERROR-return idiom.
    let rc = unsafe {
        SetNamedSecurityInfoW(
            wide.as_ptr(),
            SE_FILE_OBJECT,
            DACL_SECURITY_INFORMATION | PROTECTED_DACL_SECURITY_INFORMATION,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            dacl,
            std::ptr::null(),
        )
    };
    if rc != ERROR_SUCCESS {
        return Err(io::Error::from_raw_os_error(rc as i32));
    }
    Ok(())
}

/// Create `path` exclusively (`create_new`) with the protected owner-only
/// DACL applied **before the file is ever openable by anyone else**, and
/// return the writable handle. The Windows twin of unix mode-at-`open(2)`:
/// the open holds `share_mode(0)`, so between creation and the handle-based
/// DACL set no other process can open the file AT ALL — the inherited-ACL
/// window a by-name set would leave is closed unconditionally, no
/// parent-directory premise needed. On any failure after creation the file
/// is removed (a stranded tmp would make every later `create_new` fail
/// forever).
///
/// The returned handle carries `FILE_GENERIC_WRITE` — callers write, sync,
/// and drop it as with any `File`. While it is held, all by-name opens of
/// `path` (including [`acl_grants_beyond_owner`]) fail with a sharing
/// violation; check custody after the handle is dropped.
pub fn create_owner_only_file(path: &Path) -> io::Result<File> {
    create_protected_file(path, None)
}

/// Create `path` as [`create_owner_only_file`] does, but granting this
/// daemon's ACCOUNT and SYSTEM rather than the file's OWNER and SYSTEM (Astra
/// review A8-02): the posture [`read_trusted_file_and_dir`]'s rule admits,
/// for a file proxd writes and later trusts (`ssh\host-pins`). The two differ
/// only for an elevated proxd: its files are owned by
/// `BUILTIN\Administrators` (the elevated token's default owner), which
/// [`create_owner_only_file`] would then grant, and the rule refuses.
pub fn create_custody_file(path: &Path) -> io::Result<File> {
    let account = crate::current_process_user_sid()?;
    create_protected_file(path, Some(&account))
}

/// [`create_owner_only_file`] and [`create_custody_file`]: the DACL grants
/// `grantee`, or the file's owner when `None`, and SYSTEM.
fn create_protected_file(path: &Path, grantee: Option<&str>) -> io::Result<File> {
    use std::os::windows::fs::OpenOptionsExt;
    // `write(true)` satisfies std's create_new validation; `access_mode`
    // then replaces the derived mask verbatim, so it must re-request the
    // generic-write rights alongside WRITE_DAC (for the DACL set) — and
    // FILE_GENERIC_WRITE's STANDARD_RIGHTS_WRITE == READ_CONTROL is what
    // lets GetSecurityInfo read the owner off this same handle.
    let file = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .share_mode(0)
        .access_mode(FILE_GENERIC_WRITE | WRITE_DAC)
        .open(path)?;
    match set_owner_only_acl_on_handle(&file, grantee) {
        Ok(()) => Ok(file),
        Err(e) => {
            // Close before removing (share_mode(0) blocks even our own
            // by-name delete while the handle is open).
            drop(file);
            let _ = std::fs::remove_file(path);
            Err(e)
        }
    }
}

/// The handle-based half of [`create_owner_only_file`]: read the owner off
/// the handle (unless `grantee` names the SID to grant instead), apply the
/// protected DACL granting it and SYSTEM through the same handle.
fn set_owner_only_acl_on_handle(file: &File, grantee: Option<&str>) -> io::Result<()> {
    let handle = file.as_raw_handle() as HANDLE;
    let grantee = match grantee {
        Some(sid) => sid.to_string(),
        None => {
            let mut owner: PSID = std::ptr::null_mut();
            let mut sd: PSECURITY_DESCRIPTOR = std::ptr::null_mut();
            // SAFETY: `handle` is a live file handle with READ_CONTROL (see
            // the open mask in the caller); out-params are writable locals.
            // WIN32_ERROR-return idiom: nothing is allocated on failure; on
            // success `owner` points INTO `sd`, owned by the named guard.
            let rc = unsafe {
                GetSecurityInfo(
                    handle,
                    SE_FILE_OBJECT,
                    OWNER_SECURITY_INFORMATION,
                    &mut owner,
                    std::ptr::null_mut(),
                    std::ptr::null_mut(),
                    std::ptr::null_mut(),
                    &mut sd,
                )
            };
            if rc != ERROR_SUCCESS {
                return Err(io::Error::from_raw_os_error(rc as i32));
            }
            let _sd = LocalFreeGuard(sd);
            sid_string(owner)?
        }
    };
    let (_guard, dacl) = parse_sddl_dacl(&owner_only_sddl(&grantee))?;
    // SAFETY: `handle` is live and carries WRITE_DAC (the open mask); `dacl`
    // points into `_guard`'s descriptor, alive past the call. WIN32_ERROR-
    // return idiom.
    let rc = unsafe {
        SetSecurityInfo(
            handle,
            SE_FILE_OBJECT,
            DACL_SECURITY_INFORMATION | PROTECTED_DACL_SECURITY_INFORMATION,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            dacl,
            std::ptr::null(),
        )
    };
    if rc != ERROR_SUCCESS {
        return Err(io::Error::from_raw_os_error(rc as i32));
    }
    Ok(())
}

/// One [`read_object_security`]: the owner and DACL in
/// [`crate::state_custody`]'s terms, plus what a refusal needs to name a
/// principal. Account names are NOT looked up by the read (review #667 #14:
/// `LookupAccountSidW` can be a domain round trip per entry, and a passing
/// read never shows a name); [`Self::describe`] renders them on the refusal
/// path, from the SIDs inside the descriptor this value keeps alive. Not
/// `Send`: it holds pointers into that descriptor.
pub struct SecurityRead {
    security: ObjectSecurity,
    /// The owner and each allow entry's SID: its string and the SID itself,
    /// inside `_sd`.
    sids: Vec<(String, PSID)>,
    /// The descriptor the `sids` point into; dropped (freed) last, with the
    /// value.
    _sd: LocalFreeGuard,
}

impl SecurityRead {
    /// The owner and DACL as read.
    pub fn security(&self) -> &ObjectSecurity {
        &self.security
    }

    /// `violation` as the refusal states it, each SID it names rendered
    /// `NAME (SID)` when it is one of this read's and its name resolves, the
    /// bare SID otherwise (a SID the DACL lacks, such as a missing SYSTEM
    /// entry). The text the eager read produced.
    pub fn describe(&self, violation: &crate::CustodyViolation) -> String {
        violation.describe(
            |wanted| match self.sids.iter().find(|(sid, _)| sid == wanted) {
                Some((_, psid)) => render_sid(*psid),
                None => wanted.to_string(),
            },
        )
    }
}

/// `path`'s owner and DACL in [`crate::state_custody`]'s terms, read by name
/// (gortyn/phase-8 review W44): the owner's SID, whether the DACL is protected
/// (`SE_DACL_PROTECTED`), and each entry — an allow entry with its SID string,
/// ACE flags (the directory rule reads `OI` / `CI`) and access mask
/// ([`crate::others_who_can_change`] reads it), a deny entry typed
/// only, any other ACE type by number (its SID is not located — the same
/// fail-closed reading as [`acl_grants_beyond_owner`]). A NULL DACL reads as
/// `dacl: None`. No account name is looked up here (see [`SecurityRead`]).
pub fn read_object_security(path: &Path) -> io::Result<SecurityRead> {
    let wide = wide_path(path);
    let mut owner: PSID = std::ptr::null_mut();
    let mut dacl: *mut ACL = std::ptr::null_mut();
    let mut sd: PSECURITY_DESCRIPTOR = std::ptr::null_mut();
    // SAFETY: as `acl_grants_beyond_owner`'s read: `wide` is NUL-terminated
    // and alive for the call; the out-params are writable locals; nothing is
    // allocated on failure (WIN32_ERROR-return idiom); on success `owner` and
    // `dacl` point INTO `sd`, owned by the guard below, which the returned
    // `SecurityRead` keeps alive with every SID pointer taken from it.
    let rc = unsafe {
        GetNamedSecurityInfoW(
            wide.as_ptr(),
            SE_FILE_OBJECT,
            OWNER_SECURITY_INFORMATION | DACL_SECURITY_INFORMATION,
            &mut owner,
            std::ptr::null_mut(),
            &mut dacl,
            std::ptr::null_mut(),
            &mut sd,
        )
    };
    if rc != ERROR_SUCCESS {
        return Err(io::Error::from_raw_os_error(rc as i32));
    }
    // SAFETY: the call succeeded, so `sd` is the descriptor it allocated and
    // `owner` and `dacl` point into it (`dacl` null for a NULL DACL).
    unsafe { security_read(sd, owner, dacl) }
}

/// [`read_object_security`] for a `path` that must not be a link itself: a
/// symbolic link or a junction there is an error. A read by name follows a link
/// and tells of its target, not of who can point the link elsewhere. The look and
/// the read share one handle, so nothing can change between them. A link ABOVE
/// `path` is still followed: a caller that walks a path asks for each step.
pub fn read_object_security_no_link(path: &Path) -> io::Result<SecurityRead> {
    use std::os::windows::fs::OpenOptionsExt as _;
    let object = std::fs::OpenOptions::new()
        .access_mode(READ_CONTROL | FILE_READ_ATTRIBUTES)
        // The first opens a directory, the second a link instead of its target.
        .custom_flags(FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT)
        .open(path)?;
    // True for a junction too: std asks whether the reparse tag stands for
    // another name, so a cloud file's placeholder is none.
    if object.metadata()?.file_type().is_symlink() {
        return Err(io::Error::other("it is a link"));
    }
    read_handle_security(&object)
}

/// Where the open `file` lies: its full path with links followed, in
/// `std::fs::canonicalize`'s form, asked of the handle and not of a name.
pub fn opened_path(file: &File) -> io::Result<PathBuf> {
    // The longest path that Windows has is shorter than this.
    let mut path = vec![0u16; 32_768];
    // SAFETY: `file` owns the live handle for the call, and `path` is writable
    // for the length that is passed. Flags 0: the normalized name, with a drive
    // letter.
    let len = unsafe {
        GetFinalPathNameByHandleW(
            file.as_raw_handle() as HANDLE,
            path.as_mut_ptr(),
            path.len() as u32,
            0,
        )
    } as usize;
    match path.get(..len) {
        Some([]) => Err(io::Error::last_os_error()),
        Some(units) => Ok(PathBuf::from(OsString::from_wide(units))),
        None => Err(io::Error::other(format!("the path takes {len} units"))),
    }
}

/// The owner and DACL of the object `file` opened, read off that handle
/// rather than by name (gortyn/phase-8 Astra review A8-01), in
/// [`read_object_security`]'s terms. `file` must carry `READ_CONTROL`, which
/// a std read open does (`GENERIC_READ` includes it).
fn read_handle_security(file: &File) -> io::Result<SecurityRead> {
    let handle = file.as_raw_handle() as HANDLE;
    let mut owner: PSID = std::ptr::null_mut();
    let mut dacl: *mut ACL = std::ptr::null_mut();
    let mut sd: PSECURITY_DESCRIPTOR = std::ptr::null_mut();
    // SAFETY: `handle` is the live handle `file` owns, borrowed for the call;
    // the out-params are writable locals; nothing is allocated on failure
    // (WIN32_ERROR-return idiom); on success `owner` and `dacl` point INTO
    // `sd`, which `security_read` takes ownership of.
    let rc = unsafe {
        GetSecurityInfo(
            handle,
            SE_FILE_OBJECT,
            OWNER_SECURITY_INFORMATION | DACL_SECURITY_INFORMATION,
            &mut owner,
            std::ptr::null_mut(),
            &mut dacl,
            std::ptr::null_mut(),
            &mut sd,
        )
    };
    if rc != ERROR_SUCCESS {
        return Err(io::Error::from_raw_os_error(rc as i32));
    }
    // SAFETY: as `read_object_security`'s: the call succeeded, so `sd` is the
    // descriptor it allocated and `owner` and `dacl` point into it.
    unsafe { security_read(sd, owner, dacl) }
}

/// The half [`read_object_security`] and [`read_handle_security`] share: the
/// descriptor's protection flag, the owner and each DACL entry.
///
/// # Safety
///
/// `sd` is a `LocalAlloc`'d self-relative descriptor this call takes
/// ownership of (freed when the returned read drops, or before an error
/// returns), and `owner` and `dacl` point into it; `dacl` may be null (a NULL
/// DACL).
unsafe fn security_read(
    sd: PSECURITY_DESCRIPTOR,
    owner: PSID,
    dacl: *mut ACL,
) -> io::Result<SecurityRead> {
    let guard = LocalFreeGuard(sd);
    let mut control: SECURITY_DESCRIPTOR_CONTROL = 0;
    let mut revision: u32 = 0;
    // SAFETY: `sd` is the valid self-relative descriptor just returned, alive
    // via `guard`; `control` and `revision` are writable locals. Review #667
    // #4: the directory rule needs `SE_DACL_PROTECTED`. BOOL + GetLastError
    // idiom.
    let ok = unsafe { GetSecurityDescriptorControl(sd, &mut control, &mut revision) };
    if ok == 0 {
        return Err(io::Error::last_os_error());
    }
    let owner_sid = sid_string(owner)?;
    let mut sids = vec![(owner_sid.clone(), owner)];
    let protected = control & SE_DACL_PROTECTED != 0;
    if dacl.is_null() {
        return Ok(SecurityRead {
            security: ObjectSecurity {
                owner_sid,
                protected,
                dacl: None,
            },
            sids,
            _sd: guard,
        });
    }

    let mut info = ACL_SIZE_INFORMATION {
        AceCount: 0,
        AclBytesInUse: 0,
        AclBytesFree: 0,
    };
    // SAFETY: `dacl` is non-null (checked above) and points into the live
    // `sd`; `info` is a writable ACL_SIZE_INFORMATION sized by size_of. BOOL
    // + GetLastError idiom.
    let ok = unsafe {
        GetAclInformation(
            dacl,
            (&raw mut info).cast(),
            std::mem::size_of::<ACL_SIZE_INFORMATION>() as u32,
            AclSizeInformation,
        )
    };
    if ok == 0 {
        return Err(io::Error::last_os_error());
    }
    let mut entries = Vec::with_capacity(info.AceCount as usize);
    for i in 0..info.AceCount {
        let mut ace: *mut core::ffi::c_void = std::ptr::null_mut();
        // SAFETY: `i < AceCount` per the size query above; on success `ace`
        // points to a kernel-validated ACE inside `dacl` (alive via `guard`).
        // BOOL + GetLastError idiom.
        let ok = unsafe { GetAce(dacl, i, &mut ace) };
        if ok == 0 {
            return Err(io::Error::last_os_error());
        }
        // SAFETY: every ACE begins with an ACE_HEADER, a fixed 4-byte `Copy`
        // struct ({AceType, AceFlags, AceSize}): copying the header alone
        // reads only those bytes (unlike an ACE struct copy, which would cut
        // its variable-length SID).
        let header = unsafe { *(ace as *const ACE_HEADER) };
        entries.push(match header.AceType {
            ACCESS_ALLOWED_ACE_TYPE | ACCESS_ALLOWED_CALLBACK_ACE_TYPE => {
                // SAFETY: types 0 and 9 share ACCESS_ALLOWED_ACE's layout
                // ({Header, Mask, SidStart}); `SidStart`'s ADDRESS is taken
                // through the raw pointer, never via a struct copy (see
                // `acl_grants_beyond_owner`), so the variable-length SID is
                // read in place inside `guard`'s descriptor.
                let sid =
                    unsafe { &raw const (*(ace as *const ACCESS_ALLOWED_ACE)).SidStart } as PSID;
                // SAFETY: as above; `Mask` is the fixed-size u32 between the
                // header and the SID.
                let mask = unsafe { (*(ace as *const ACCESS_ALLOWED_ACE)).Mask };
                let sid_str = sid_string(sid)?;
                sids.push((sid_str.clone(), sid));
                DaclEntry::Allow {
                    sid: sid_str,
                    flags: header.AceFlags,
                    mask,
                }
            }
            ACCESS_DENIED_ACE_TYPE
            | ACCESS_DENIED_OBJECT_ACE_TYPE
            | ACCESS_DENIED_CALLBACK_ACE_TYPE
            | ACCESS_DENIED_CALLBACK_OBJECT_ACE_TYPE => DaclEntry::Deny,
            other => DaclEntry::Other(other),
        });
    }
    Ok(SecurityRead {
        security: ObjectSecurity {
            owner_sid,
            protected,
            dacl: Some(entries),
        },
        sids,
        _sd: guard,
    })
}

/// Read `path` whole through ONE handle, trusting it only when the custody
/// rule admits the file that handle opened (gortyn/phase-8 Astra review
/// A8-01): the owner and DACL are read off the handle and judged by
/// [`crate::state_custody`]'s [`crate::StateObject::File`] rule, then the bytes
/// are read from the same handle. A by-name check beside a by-name read is two
/// opens: a file another account could change, or remove once read, between
/// them is judged on one object and consumed from another.
///
/// An absent file is the open's own `NotFound`, passed through unchanged (the
/// caller's absent arm). A file the rule refuses, or whose owner and DACL
/// cannot be read, is a [`crate::CustodyRefusal`] (kind `PermissionDenied`).
/// Any other failure is the open's or the read's own error, and once the file
/// is open never `NotFound`: only a file the open did not find is absent.
///
/// For a file directly in the state directory (`config.toml`): the directory
/// is `Store::open`'s to judge, by the stricter directory rule.
pub fn read_trusted_file(path: &Path) -> io::Result<Vec<u8>> {
    read_in_custody(path, false)
}

/// [`read_trusted_file`], and the directory holding the file judged too, by
/// [`crate::trusted_file_custody`] (Astra review A8-02): for the mesh root,
/// snapshot and grant set and the SSH host pins, wherever a config key puts
/// them. The directory's owner and DACL are read by name after the file is
/// open. A file the open does not find is absent (`NotFound`) only when its
/// directory is absent too or passes [`crate::absent_file_custody`]: an
/// account that could delete a file in custody there is refused like one
/// that could swap it.
pub fn read_trusted_file_and_dir(path: &Path) -> io::Result<Vec<u8>> {
    read_in_custody(path, true)
}

/// An error raised after the file was found: never `NotFound`, which only
/// the open of an absent file may return.
fn not_absent(e: io::Error) -> io::Error {
    if e.kind() == io::ErrorKind::NotFound {
        io::Error::other(e)
    } else {
        e
    }
}

/// The directory a trusted file is judged in: its parent, `.` for a bare
/// name; none for a path with no parent (a root), which refuses.
fn containing_dir(path: &Path) -> Option<&Path> {
    match path.parent() {
        Some(dir) if dir.as_os_str().is_empty() => Some(Path::new(".")),
        other => other,
    }
}

/// [`read_trusted_file`] and [`read_trusted_file_and_dir`].
fn read_in_custody(path: &Path, directory: bool) -> io::Result<Vec<u8>> {
    use std::io::Read as _;
    // std's default sharing: a courier's copy or rename-over, or the app's
    // write, is never blocked by a read (the Astra delta backed out a
    // READ-only share). `config.toml`'s read: an absent file is absent; the
    // state directory is `Store::open`'s to judge.
    let opened = match File::open(path) {
        Err(absent) if absent.kind() == io::ErrorKind::NotFound && !directory => {
            return Err(absent);
        }
        other => other,
    };
    let account = crate::current_process_user_sid().map_err(not_absent)?;
    let refused = |object: &Path, found: String| crate::CustodyRefusal {
        path: object.to_path_buf(),
        found,
        account: account.clone(),
    };
    let dir = match directory.then(|| containing_dir(path)) {
        None => None,
        Some(Some(dir)) => Some(dir),
        Some(None) => {
            return Err(refused(path, "it has no directory to judge".to_string()).into());
        }
    };
    // One absent path per reader: `config.toml`'s returned above; this arm
    // is the directory-judging reader's.
    let mut file = match (opened, dir) {
        (Ok(file), _) => file,
        (Err(absent), Some(dir)) if absent.kind() == io::ErrorKind::NotFound => {
            // Absent only beside the FIRST EXISTING directory above it, judged
            // by the file rule: whoever could delete the file, or a directory
            // holding it, must not make it read as absent.
            for judged in dir.ancestors() {
                let judged = if judged.as_os_str().is_empty() {
                    Path::new(".")
                } else {
                    judged
                };
                let judged_read = match read_object_security(judged) {
                    Err(e) if e.kind() == io::ErrorKind::NotFound => continue,
                    Err(e) => {
                        return Err(refused(
                            judged,
                            format!(
                                "its owner and DACL could not be read ({e}), so the file below \
                                 it is not known to be absent"
                            ),
                        )
                        .into());
                    }
                    Ok(judged_read) => judged_read,
                };
                return match crate::absent_file_custody(Some(judged_read.security()), &account) {
                    Ok(()) => Err(absent),
                    Err(violation) => Err(refused(judged, judged_read.describe(&violation)).into()),
                };
            }
            return Err(refused(path, "no directory above it exists to judge".to_string()).into());
        }
        (Err(e), _) => return Err(e),
    };
    let read = read_handle_security(&file).map_err(|e| {
        refused(
            path,
            format!("its owner and DACL could not be read off the handle that opened it ({e})"),
        )
    })?;
    if let Some(dir) = dir {
        let dir_read = read_object_security(dir).map_err(|e| {
            refused(
                dir,
                format!("its owner and DACL could not be read ({e}), so the file in it is not"),
            )
        })?;
        crate::trusted_file_custody(dir_read.security(), read.security(), &account).map_err(
            |(object, violation)| match object {
                crate::TrustedObject::Directory => refused(dir, dir_read.describe(&violation)),
                crate::TrustedObject::File => refused(path, read.describe(&violation)),
            },
        )?;
    } else {
        crate::state_custody(read.security(), &account, crate::StateObject::File)
            .map_err(|violation| refused(path, read.describe(&violation)))?;
    }
    drop(read);
    let mut bytes = Vec::new();
    file.read_to_end(&mut bytes).map_err(not_absent)?;
    Ok(bytes)
}

/// Create the directory `path` (its parent must exist) owned by `owner_sid`
/// and carrying [`crate::owner_only_dir_sddl`]'s protected, inheritable
/// owner + SYSTEM DACL **from the moment it exists** — the descriptor is
/// `CreateDirectoryW`'s own, so there is no window under an inherited ACL
/// (the [`create_owner_only_file`] posture, for a directory). An existing
/// `path` fails `AlreadyExists`. `owner_sid` must be one the caller's token
/// may assign as owner: its own user SID always is.
pub fn create_owner_only_dir(path: &Path, owner_sid: &str) -> io::Result<()> {
    let sd = parse_sddl(&owner_only_dir_sddl(owner_sid))?;
    let attributes = SECURITY_ATTRIBUTES {
        nLength: std::mem::size_of::<SECURITY_ATTRIBUTES>() as u32,
        lpSecurityDescriptor: sd.0,
        bInheritHandle: 0,
    };
    let wide = wide_path(path);
    // SAFETY: `wide` is NUL-terminated and alive for the call; `attributes`
    // points at `sd`'s descriptor, alive past the call (named guard, scope
    // end); the kernel copies the descriptor into the new directory. BOOL +
    // GetLastError idiom.
    let ok = unsafe { CreateDirectoryW(wide.as_ptr(), &attributes) };
    if ok == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

/// Re-own the EXISTING directory `path` to `owner_sid` and replace its DACL
/// with [`crate::owner_only_dir_sddl`]'s (protected: every inherited entry is
/// dropped). For the one directory [`crate::state_dir_adoptable`] admits — an
/// empty one only the daemon's account and the OS could have touched; never a
/// migration of a populated one (the operator's, by hand).
pub fn adopt_owner_only_dir(path: &Path, owner_sid: &str) -> io::Result<()> {
    let sd = parse_sddl(&owner_only_dir_sddl(owner_sid))?;
    let mut owner: PSID = std::ptr::null_mut();
    let mut owner_defaulted: BOOL = 0;
    // SAFETY: `sd.0` is the valid descriptor parsed above; the out-params are
    // writable locals; `owner` points INTO `sd`, kept alive by the guard past
    // the set below. BOOL + GetLastError idiom.
    let ok = unsafe { GetSecurityDescriptorOwner(sd.0, &mut owner, &mut owner_defaulted) };
    if ok == 0 {
        return Err(io::Error::last_os_error());
    }
    let mut present: BOOL = 0;
    let mut dacl: *mut ACL = std::ptr::null_mut();
    let mut dacl_defaulted: BOOL = 0;
    // SAFETY: as above; `dacl` points INTO `sd`.
    let ok =
        unsafe { GetSecurityDescriptorDacl(sd.0, &mut present, &mut dacl, &mut dacl_defaulted) };
    if ok == 0 {
        return Err(io::Error::last_os_error());
    }
    if owner.is_null() || dacl.is_null() {
        return Err(io::Error::other(
            "the owner-only directory descriptor parsed without an owner or a DACL",
        ));
    }
    let wide = wide_path(path);
    // SAFETY: `wide` is NUL-terminated and alive for the call; `owner` and
    // `dacl` point into `sd`'s descriptor, alive past the call. PROTECTED
    // drops the inherited entries so the explicit DACL is the whole story.
    // WIN32_ERROR-return idiom.
    let rc = unsafe {
        SetNamedSecurityInfoW(
            wide.as_ptr(),
            SE_FILE_OBJECT,
            OWNER_SECURITY_INFORMATION
                | DACL_SECURITY_INFORMATION
                | PROTECTED_DACL_SECURITY_INFORMATION,
            owner,
            std::ptr::null_mut(),
            dacl,
            std::ptr::null(),
        )
    };
    if rc != ERROR_SUCCESS {
        return Err(io::Error::from_raw_os_error(rc as i32));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    // All hermetic: tempdir files + DACLs this module sets itself. NEVER
    // assert `None` on a file whose ACL a test did not set — ambient %TEMP%
    // DACLs vary by box (a volume-root TEMP inherits C:\'s BUILTIN\Users
    // grant). Type-9 (callback-allow) ACEs are untested: SDDL conditional-ACE
    // syntax is its own grammar and a fragile fixture; the arm shares type
    // 0's layout and the default arm fails closed regardless.

    /// Grant Everyone (S-1-1-0) read alongside the owner — the Windows twin
    /// of `chmod 0640`.
    fn make_loose(path: &Path) {
        let owner = file_owner_sid_string(path).unwrap();
        let sddl = format!("D:P(A;;FA;;;{owner})(A;;FR;;;WD)");
        let (_guard, dacl) = parse_sddl_dacl(&sddl).unwrap();
        let wide = wide_path(path);
        // SAFETY: test-only twin of set_owner_only_acl with a different SDDL;
        // same invariants (wide NUL-terminated, dacl inside _guard).
        let rc = unsafe {
            SetNamedSecurityInfoW(
                wide.as_ptr(),
                SE_FILE_OBJECT,
                DACL_SECURITY_INFORMATION | PROTECTED_DACL_SECURITY_INFORMATION,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                dacl,
                std::ptr::null(),
            )
        };
        assert_eq!(rc, ERROR_SUCCESS, "test DACL apply failed: {rc}");
    }

    /// Apply an arbitrary SDDL DACL — the hermetic loose-ACL fixture (no
    /// icacls subprocess, no locale dependence).
    fn apply_sddl(path: &Path, sddl: &str) {
        let (_guard, dacl) = parse_sddl_dacl(sddl).unwrap();
        let wide = wide_path(path);
        // SAFETY: as make_loose.
        let rc = unsafe {
            SetNamedSecurityInfoW(
                wide.as_ptr(),
                SE_FILE_OBJECT,
                DACL_SECURITY_INFORMATION | PROTECTED_DACL_SECURITY_INFORMATION,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                dacl,
                std::ptr::null(),
            )
        };
        assert_eq!(rc, ERROR_SUCCESS, "test DACL apply failed: {rc}");
    }

    #[test]
    fn owner_only_acl_round_trips() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("k");
        std::fs::write(&path, b"x").unwrap();
        set_owner_only_acl(&path).unwrap();
        assert_eq!(acl_grants_beyond_owner(&path).unwrap(), None);
        // The owner still reads their own file.
        assert_eq!(std::fs::read(&path).unwrap(), b"x");
    }

    #[test]
    fn create_owner_only_file_round_trips() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("k");
        let mut f = create_owner_only_file(&path).unwrap();
        f.write_all(b"seed").unwrap();
        f.sync_all().unwrap();
        drop(f);
        assert_eq!(acl_grants_beyond_owner(&path).unwrap(), None);
        assert_eq!(std::fs::read(&path).unwrap(), b"seed");
        // create_new semantics survive the custom access mask.
        let err = create_owner_only_file(&path).unwrap_err();
        assert_eq!(err.kind(), std::io::ErrorKind::AlreadyExists);
    }

    #[test]
    fn everyone_grant_is_named() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("k");
        std::fs::write(&path, b"x").unwrap();
        make_loose(&path);
        let principal = acl_grants_beyond_owner(&path).unwrap().expect("loose");
        assert!(
            principal.contains("S-1-1-0"),
            "principal must carry the locale-independent SID: {principal}"
        );
    }

    #[test]
    fn null_dacl_is_refused() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("k");
        std::fs::write(&path, b"x").unwrap();
        apply_sddl(&path, "D:NO_ACCESS_CONTROL");
        assert!(acl_grants_beyond_owner(&path).unwrap().is_some());
    }

    #[test]
    fn deny_ace_is_not_a_grant() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("k");
        std::fs::write(&path, b"x").unwrap();
        let owner = file_owner_sid_string(&path).unwrap();
        apply_sddl(&path, &format!("D:P(D;;FA;;;WD)(A;;FA;;;{owner})"));
        assert_eq!(acl_grants_beyond_owner(&path).unwrap(), None);
    }

    #[test]
    fn system_and_administrators_are_tolerated() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("k");
        std::fs::write(&path, b"x").unwrap();
        let owner = file_owner_sid_string(&path).unwrap();
        apply_sddl(
            &path,
            &format!("D:P(A;;FA;;;{owner})(A;;FA;;;SY)(A;;FA;;;BA)"),
        );
        assert_eq!(acl_grants_beyond_owner(&path).unwrap(), None);
    }

    /// W44, the create posture: a directory `create_owner_only_dir` made reads
    /// back owned by this account, protected, with exactly this account and
    /// SYSTEM, each inherited by files and subfolders (review #667 #4), and a
    /// file created inside inherits the same two entries (`OICI`).
    #[test]
    fn a_created_state_dir_is_owner_and_system_and_its_children_inherit() {
        let sid = crate::current_process_user_sid().unwrap();
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().join("state");
        create_owner_only_dir(&dir, &sid).unwrap();
        let read = read_object_security(&dir).unwrap();
        let read = read.security();
        assert_eq!(
            crate::state_custody(read, &sid, crate::StateObject::Directory),
            Ok(()),
            "{read:?}"
        );
        assert!(read.protected, "{read:?}");
        let allowed: Vec<(&str, u8)> = read
            .dacl
            .iter()
            .flatten()
            .filter_map(|entry| match entry {
                DaclEntry::Allow { sid, flags, .. } => Some((sid.as_str(), *flags)),
                _ => None,
            })
            .collect();
        let oici = crate::OBJECT_INHERIT_ACE | crate::CONTAINER_INHERIT_ACE;
        assert_eq!(
            allowed,
            [(sid.as_str(), oici), (crate::LOCAL_SYSTEM_SID, oici)],
            "exactly the two, in order, each OICI"
        );
        std::fs::write(dir.join("state.db"), b"x").unwrap();
        let child = read_object_security(&dir.join("state.db")).unwrap();
        assert_eq!(
            crate::state_custody(child.security(), &sid, crate::StateObject::File),
            Ok(()),
            "{:?}",
            child.security()
        );
        // An existing path is not re-created.
        assert_eq!(
            create_owner_only_dir(&dir, &sid).unwrap_err().kind(),
            std::io::ErrorKind::AlreadyExists
        );
    }

    /// Owed release-readiness/t9/156: each entry's own rights come back, not
    /// another's and not a fixed value.
    #[test]
    fn an_entrys_rights_are_read_as_set() {
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().join("proxd.exe");
        std::fs::write(&path, b"x").unwrap();
        let owner = file_owner_sid_string(&path).unwrap();
        apply_sddl(
            &path,
            &format!("D:P(A;;FA;;;{owner})(A;;0x1200a9;;;BU)(A;;0x4;;;AU)"),
        );
        let read = read_object_security(&path).unwrap();
        let rights: Vec<(&str, u32)> = read
            .security()
            .dacl
            .iter()
            .flatten()
            .filter_map(|entry| match entry {
                DaclEntry::Allow { sid, mask, .. } => Some((sid.as_str(), *mask)),
                _ => None,
            })
            .collect();
        assert_eq!(
            rights,
            [
                (owner.as_str(), 0x001f_01ff),
                ("S-1-5-32-545", 0x0012_00a9),
                ("S-1-5-11", 0x4),
            ]
        );
    }

    /// W44, the refusal: one extra allow entry on the state directory — here
    /// Everyone, inheritable — fails custody by its SID, and the refusal
    /// renders it `NAME (S-1-1-0)`: the name is looked up on this path only
    /// (review #667 #14), and the text is the eager read's.
    #[test]
    fn an_extra_entry_on_a_state_dir_fails_custody_by_name() {
        let sid = crate::current_process_user_sid().unwrap();
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().join("state");
        create_owner_only_dir(&dir, &sid).unwrap();
        apply_sddl(
            &dir,
            &format!("D:P(A;OICI;FA;;;{sid})(A;OICI;FA;;;SY)(A;OICI;FR;;;WD)"),
        );
        let read = read_object_security(&dir).unwrap();
        let violation = crate::state_custody(read.security(), &sid, crate::StateObject::Directory)
            .expect_err("Everyone's grant refuses");
        assert_eq!(violation, crate::CustodyViolation::Grant("S-1-1-0".into()));
        let text = read.describe(&violation);
        // Everyone always resolves; its name is locale-dependent, its SID not.
        assert!(
            text.starts_with("its DACL grants ")
                && text.ends_with(" (S-1-1-0)")
                && text.len() > "its DACL grants  (S-1-1-0)".len(),
            "{text}"
        );
    }

    /// Review #667 #4: a hand migration that grants the two WITHOUT `(OI)(CI)`
    /// fails custody, naming the account whose entry does not inherit.
    #[test]
    fn a_state_dir_granting_the_two_without_inheritance_fails_custody() {
        let sid = crate::current_process_user_sid().unwrap();
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().join("state");
        create_owner_only_dir(&dir, &sid).unwrap();
        apply_sddl(&dir, &format!("D:P(A;;FA;;;{sid})(A;;FA;;;SY)"));
        let read = read_object_security(&dir).unwrap();
        assert_eq!(
            crate::state_custody(read.security(), &sid, crate::StateObject::Directory),
            Err(crate::CustodyViolation::NotInherited(sid.clone()))
        );
    }

    /// Astra review A8-05, the read's half: the OS hands the no-propagate
    /// flag through, so entries that stop at the direct children
    /// (`(OI)(CI)(NP)`) fail custody, naming the account first.
    #[test]
    fn a_state_dir_whose_two_entries_do_not_propagate_fails_custody() {
        let sid = crate::current_process_user_sid().unwrap();
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().join("state");
        create_owner_only_dir(&dir, &sid).unwrap();
        apply_sddl(&dir, &format!("D:P(A;OICINP;FA;;;{sid})(A;OICINP;FA;;;SY)"));
        let read = read_object_security(&dir).unwrap();
        assert_eq!(
            crate::state_custody(read.security(), &sid, crate::StateObject::Directory),
            Err(crate::CustodyViolation::NotInherited(sid.clone()))
        );
    }

    /// W44, adoption: an existing empty directory (inheriting whatever its
    /// parent grants) is re-owned and protected, and then passes custody.
    #[test]
    fn an_adopted_dir_is_owner_and_system() {
        let sid = crate::current_process_user_sid().unwrap();
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().join("state");
        std::fs::create_dir(&dir).unwrap();
        adopt_owner_only_dir(&dir, &sid).unwrap();
        let read = read_object_security(&dir).unwrap();
        assert_eq!(
            crate::state_custody(read.security(), &sid, crate::StateObject::Directory),
            Ok(()),
            "{:?}",
            read.security()
        );
    }

    #[test]
    fn missing_file_is_an_error() {
        let dir = tempfile::tempdir().unwrap();
        assert!(acl_grants_beyond_owner(&dir.path().join("absent")).is_err());
    }

    /// Astra review A8-01, the reader: in a directory in custody, a file that
    /// inherits the two entries reads back whole; the same file granting
    /// Everyone is a custody refusal (never `NotFound`) naming it by SID, its
    /// bytes unread; an absent file is the open's own `NotFound`, no refusal.
    #[test]
    fn read_trusted_file_reads_an_inherited_file_and_refuses_one_granting_another() {
        let sid = crate::current_process_user_sid().unwrap();
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().join("state");
        create_owner_only_dir(&dir, &sid).unwrap();
        let file = dir.join("config.toml");
        std::fs::write(&file, b"log_level = \"debug\"\n").unwrap();
        assert_eq!(
            read_trusted_file(&file).unwrap(),
            b"log_level = \"debug\"\n"
        );

        apply_sddl(
            &file,
            &format!("D:P(A;;FA;;;{sid})(A;;FA;;;SY)(A;;FR;;;WD)"),
        );
        let refused = read_trusted_file(&file).unwrap_err();
        assert_eq!(refused.kind(), std::io::ErrorKind::PermissionDenied);
        let refusal = crate::custody_refusal(&refused).expect("a custody refusal");
        assert_eq!(refusal.path, file);
        assert!(
            refusal.found.starts_with("its DACL grants ") && refusal.found.ends_with(" (S-1-1-0)"),
            "{}",
            refusal.found
        );

        let absent = read_trusted_file(&dir.join("absent.toml")).unwrap_err();
        assert_eq!(absent.kind(), std::io::ErrorKind::NotFound);
        assert!(crate::custody_refusal(&absent).is_none());
    }

    /// Astra review A8-02, the reader with its directory: a file in an
    /// inherited `mesh\` under a state directory in custody reads back; a
    /// non-inheriting grant to Everyone on `mesh\` alone (the file untouched)
    /// refuses, naming the DIRECTORY; the same on the file names the file. An
    /// absent file, or an absent `mesh\`, is the open's `NotFound`.
    #[test]
    fn read_trusted_file_and_dir_judges_the_directory_holding_the_file() {
        let sid = crate::current_process_user_sid().unwrap();
        let tmp = tempfile::tempdir().unwrap();
        let state = tmp.path().join("state");
        create_owner_only_dir(&state, &sid).unwrap();
        let absent =
            read_trusted_file_and_dir(&state.join("mesh").join("snapshot.bin")).unwrap_err();
        assert_eq!(absent.kind(), std::io::ErrorKind::NotFound, "no mesh dir");
        let mesh = state.join("mesh");
        std::fs::create_dir(&mesh).unwrap();
        let file = mesh.join("snapshot.bin");
        std::fs::write(&file, b"snapshot").unwrap();
        assert_eq!(read_trusted_file_and_dir(&file).unwrap(), b"snapshot");
        let absent = read_trusted_file_and_dir(&mesh.join("grant-set.bin")).unwrap_err();
        assert_eq!(absent.kind(), std::io::ErrorKind::NotFound, "no grant set");
        assert!(crate::custody_refusal(&absent).is_none());

        let status = std::process::Command::new("icacls")
            .arg(&mesh)
            .args(["/grant", "*S-1-1-0:(W)"])
            .stdout(std::process::Stdio::null())
            .status()
            .expect("INSTRUMENT: icacls runs");
        assert!(status.success(), "INSTRUMENT: icacls /grant");
        let file_read = read_object_security(&file).unwrap();
        assert_eq!(
            crate::state_custody(file_read.security(), &sid, crate::StateObject::File),
            Ok(()),
            "INSTRUMENT: the grant reached the directory only"
        );
        drop(file_read);
        let refused = read_trusted_file_and_dir(&file).unwrap_err();
        let refusal = crate::custody_refusal(&refused).expect("a custody refusal");
        assert_eq!(refusal.path, mesh, "the directory is named");
        assert!(refusal.found.ends_with(" (S-1-1-0)"), "{}", refusal.found);
        // The file-only read does not judge the directory (config.toml's).
        assert_eq!(read_trusted_file(&file).unwrap(), b"snapshot");

        let status = std::process::Command::new("icacls")
            .arg(&mesh)
            .args(["/remove:g", "*S-1-1-0"])
            .stdout(std::process::Stdio::null())
            .status()
            .expect("INSTRUMENT: icacls runs");
        assert!(status.success(), "INSTRUMENT: icacls /remove:g");
        apply_sddl(
            &file,
            &format!("D:P(A;;FA;;;{sid})(A;;FA;;;SY)(A;;FR;;;BA)"),
        );
        let refused = read_trusted_file_and_dir(&file).unwrap_err();
        let refusal = crate::custody_refusal(&refused).expect("a custody refusal");
        assert_eq!(refusal.path, file, "the file is named");
        assert!(
            refusal.found.ends_with(" (S-1-5-32-544)"),
            "{}",
            refusal.found
        );
    }

    /// Astra review A8-02, the delete half: a file the open does not find, in
    /// a directory granting Everyone, is a custody refusal naming the
    /// DIRECTORY (an account that could delete a file in custody there must
    /// not make it read as absent); in a clean directory, or with no
    /// directory at all, it is `NotFound`. `config.toml`'s file-only read
    /// still takes an absent file as absent (its directory is the store's).
    #[test]
    fn an_absent_file_in_a_directory_granting_another_principal_is_refused() {
        let sid = crate::current_process_user_sid().unwrap();
        let tmp = tempfile::tempdir().unwrap();
        let state = tmp.path().join("state");
        create_owner_only_dir(&state, &sid).unwrap();
        let ssh = state.join("ssh");
        let pins = ssh.join("host-pins");
        let absent = read_trusted_file_and_dir(&pins).unwrap_err();
        assert_eq!(absent.kind(), std::io::ErrorKind::NotFound, "no ssh dir");
        std::fs::create_dir(&ssh).unwrap();
        let absent = read_trusted_file_and_dir(&pins).unwrap_err();
        assert_eq!(
            absent.kind(),
            std::io::ErrorKind::NotFound,
            "a clean ssh dir"
        );
        assert!(crate::custody_refusal(&absent).is_none());

        let status = std::process::Command::new("icacls")
            .arg(&ssh)
            .args(["/grant", "*S-1-1-0:(M)"])
            .stdout(std::process::Stdio::null())
            .status()
            .expect("INSTRUMENT: icacls runs");
        assert!(status.success(), "INSTRUMENT: icacls /grant");
        let refused = read_trusted_file_and_dir(&pins).unwrap_err();
        assert_ne!(refused.kind(), std::io::ErrorKind::NotFound);
        let refusal = crate::custody_refusal(&refused).expect("a custody refusal");
        assert_eq!(refusal.path, ssh, "the directory is named");
        assert!(refusal.found.ends_with(" (S-1-1-0)"), "{}", refusal.found);
        let absent = read_trusted_file(&ssh.join("config.toml")).unwrap_err();
        assert_eq!(
            absent.kind(),
            std::io::ErrorKind::NotFound,
            "file-only read"
        );
    }

    /// Astra pre-check, the ancestors: a file whose directory is gone too is
    /// judged against the FIRST EXISTING directory above it. Under a state
    /// directory in custody that is absent (`NotFound`); under a directory
    /// granting Everyone (a redirect whose parent another account deleted)
    /// it refuses, naming that directory.
    #[test]
    fn an_absent_file_and_parent_are_judged_by_the_first_existing_ancestor() {
        let sid = crate::current_process_user_sid().unwrap();
        let tmp = tempfile::tempdir().unwrap();
        let state = tmp.path().join("state");
        create_owner_only_dir(&state, &sid).unwrap();
        let absent =
            read_trusted_file_and_dir(&state.join("gone").join("snapshot.bin")).unwrap_err();
        assert_eq!(absent.kind(), std::io::ErrorKind::NotFound, "in custody");
        let loose = state.join("redirect");
        std::fs::create_dir(&loose).unwrap();
        let status = std::process::Command::new("icacls")
            .arg(&loose)
            .args(["/grant", "*S-1-1-0:(OI)(CI)(M)"])
            .stdout(std::process::Stdio::null())
            .status()
            .expect("INSTRUMENT: icacls runs");
        assert!(status.success(), "INSTRUMENT: icacls /grant");
        let refused =
            read_trusted_file_and_dir(&loose.join("gone").join("snapshot.bin")).unwrap_err();
        let refusal = crate::custody_refusal(&refused).expect("a custody refusal");
        assert_eq!(refusal.path, loose, "the first existing ancestor is named");
        assert!(refusal.found.ends_with(" (S-1-1-0)"), "{}", refusal.found);
    }

    /// Astra review A8-02, the writer: a file `create_custody_file` made in a
    /// directory in custody grants exactly this account and SYSTEM, and reads
    /// back through the directory-judging read. (It differs from
    /// `create_owner_only_file` only when elevated, where the owner is
    /// Administrators: that half waits for an elevated run.)
    #[test]
    fn a_custody_file_grants_the_account_and_system_and_reads_back() {
        let sid = crate::current_process_user_sid().unwrap();
        let tmp = tempfile::tempdir().unwrap();
        let state = tmp.path().join("state");
        create_owner_only_dir(&state, &sid).unwrap();
        let ssh = state.join("ssh");
        std::fs::create_dir(&ssh).unwrap();
        let path = ssh.join("host-pins");
        let mut f = create_custody_file(&path).unwrap();
        f.write_all(b"pins").unwrap();
        f.sync_all().unwrap();
        drop(f);
        let read = read_object_security(&path).unwrap();
        let allowed: Vec<&str> = read
            .security()
            .dacl
            .iter()
            .flatten()
            .filter_map(|entry| match entry {
                DaclEntry::Allow { sid, .. } => Some(sid.as_str()),
                _ => None,
            })
            .collect();
        assert_eq!(allowed, [sid.as_str(), crate::LOCAL_SYSTEM_SID]);
        assert!(read.security().protected);
        drop(read);
        assert_eq!(read_trusted_file_and_dir(&path).unwrap(), b"pins");
        assert_eq!(
            create_custody_file(&path).unwrap_err().kind(),
            std::io::ErrorKind::AlreadyExists
        );
    }
}
