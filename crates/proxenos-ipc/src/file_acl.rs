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
//!   only; a directory posture would be its own, different SDDL.
//! - **Non-ACL filesystems fail closed.** On FAT32/exFAT/some SMB shares the
//!   security calls fail (or synthesize an Everyone DACL); the error/refusal
//!   propagates — a filesystem that cannot express a DACL cannot protect a
//!   key.
//! - **Never combine a caller-held `share_mode(0)` handle with the by-name
//!   functions** ([`set_owner_only_acl`], [`acl_grants_beyond_owner`]): they
//!   open the file by name internally and would fail
//!   `ERROR_SHARING_VIOLATION`. The create path avoids this by construction —
//!   [`create_owner_only_file`] does everything through its own handle.

use std::fs::File;
use std::io;
use std::os::windows::ffi::OsStrExt;
use std::os::windows::io::AsRawHandle;
use std::path::Path;

use windows_sys::Win32::Foundation::{BOOL, ERROR_SUCCESS, HANDLE, LocalFree};
use windows_sys::Win32::Security::Authorization::{
    ConvertSidToStringSidW, ConvertStringSecurityDescriptorToSecurityDescriptorW,
    GetNamedSecurityInfoW, GetSecurityInfo, SE_FILE_OBJECT, SetNamedSecurityInfoW, SetSecurityInfo,
};
use windows_sys::Win32::Security::{
    ACCESS_ALLOWED_ACE, ACE_HEADER, ACL, ACL_SIZE_INFORMATION, AclSizeInformation,
    CreateWellKnownSid, DACL_SECURITY_INFORMATION, EqualSid, GetAce, GetAclInformation,
    GetSecurityDescriptorDacl, LookupAccountSidW, OWNER_SECURITY_INFORMATION,
    PROTECTED_DACL_SECURITY_INFORMATION, PSECURITY_DESCRIPTOR, PSID, SECURITY_MAX_SID_SIZE,
    SID_NAME_USE, WELL_KNOWN_SID_TYPE, WinBuiltinAdministratorsSid, WinLocalSystemSid,
};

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
    let guard = LocalFreeGuard(sd);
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
    match set_owner_only_acl_on_handle(&file) {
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
/// the handle, apply the protected owner-only DACL through the same handle.
fn set_owner_only_acl_on_handle(file: &File) -> io::Result<()> {
    let handle = file.as_raw_handle() as HANDLE;
    let mut owner: PSID = std::ptr::null_mut();
    let mut sd: PSECURITY_DESCRIPTOR = std::ptr::null_mut();
    // SAFETY: `handle` is a live file handle with READ_CONTROL (see the open
    // mask in the caller); out-params are writable locals. WIN32_ERROR-return
    // idiom: nothing is allocated on failure; on success `owner` points INTO
    // `sd`, owned by the named guard.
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
    let owner_str = sid_string(owner)?;
    let (_guard, dacl) = parse_sddl_dacl(&owner_only_sddl(&owner_str))?;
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

    #[test]
    fn missing_file_is_an_error() {
        let dir = tempfile::tempdir().unwrap();
        assert!(acl_grants_beyond_owner(&dir.path().join("absent")).is_err());
    }
}
