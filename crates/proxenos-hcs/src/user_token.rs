// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! The connected process's own rights, for the folders it shares (owed
//! release-readiness/t6/03, `cfg(target_os = "windows")`).
//!
//! The helper is LocalSystem, and a share that it adds without more has rights
//! that the user does not have. So it takes the token of the process on its pipe,
//! cuts the admin rights out, lowers the integrity level to an ordinary program's,
//! and checks what came out (`token_rule`). With that token it opens the folder
//! itself, and Windows serves the share.

use std::fs::{File, OpenOptions};
use std::io;
use std::os::windows::fs::OpenOptionsExt as _;
use std::os::windows::io::{AsRawHandle as _, BorrowedHandle, FromRawHandle as _, OwnedHandle};
use std::path::Path;
use std::ptr;

use windows_sys::Win32::Foundation::{HANDLE, LUID, LocalFree};
use windows_sys::Win32::Security::Authorization::ConvertSidToStringSidW;
use windows_sys::Win32::Security::{
    CreateRestrictedToken, CreateWellKnownSid, GetLengthSid, GetSidSubAuthority,
    GetSidSubAuthorityCount, GetTokenInformation, ImpersonateLoggedOnUser, IsWellKnownSid,
    LUA_TOKEN, LUID_AND_ATTRIBUTES, LookupPrivilegeValueW, PSID, RevertToSelf, SE_BACKUP_NAME,
    SE_RESTORE_NAME, SE_TAKE_OWNERSHIP_NAME, SECURITY_MAX_SID_SIZE, SID_AND_ATTRIBUTES,
    SetTokenInformation, TOKEN_ADJUST_DEFAULT, TOKEN_ASSIGN_PRIMARY, TOKEN_DUPLICATE,
    TOKEN_ELEVATION, TOKEN_GROUPS, TOKEN_IMPERSONATE, TOKEN_INFORMATION_CLASS,
    TOKEN_MANDATORY_LABEL, TOKEN_PRIVILEGES, TOKEN_QUERY, TOKEN_USER, TokenElevation, TokenGroups,
    TokenIntegrityLevel, TokenPrivileges, TokenUser, WinBuiltinAdministratorsSid,
    WinMediumLabelSid,
};
use windows_sys::Win32::Storage::FileSystem::{
    FILE_FLAG_BACKUP_SEMANTICS, FILE_GENERIC_READ, FILE_LIST_DIRECTORY, FILE_READ_ATTRIBUTES,
    FILE_SHARE_READ, FILE_SHARE_WRITE, SYNCHRONIZE,
};
use windows_sys::Win32::System::Threading::OpenProcessToken;

use crate::token_rule::{MEDIUM_LEVEL, TokenFacts, UserTokenError, check_cut, check_user};

// winnt.h; windows-sys carries them only under Win32_System_SystemServices.
const SE_GROUP_ENABLED: u32 = 0x4;
const SE_GROUP_INTEGRITY: u32 = 0x20;

/// The connected user's rights without admin rights: a primary token of theirs, cut
/// by `CreateRestrictedToken` and at medium integrity or lower. There is no way to
/// have one that failed the check.
#[derive(Debug)]
pub struct UserToken(OwnedHandle);

impl UserToken {
    /// The token of `process`, cut. `pipe_user` is the SID that the pipe reported
    /// for its client: the process was found by an id that Windows can give away
    /// again, and the pipe's answer does not depend on it.
    pub fn of_process(
        process: BorrowedHandle<'_>,
        pipe_user: &str,
    ) -> Result<Self, UserTokenError> {
        let mut own: HANDLE = ptr::null_mut();
        // SAFETY: `process` is borrowed for the call; `own` is a live local that
        // receives a handle nothing else owns.
        let ok = unsafe {
            OpenProcessToken(
                process.as_raw_handle(),
                TOKEN_QUERY
                    | TOKEN_DUPLICATE
                    | TOKEN_IMPERSONATE
                    | TOKEN_ASSIGN_PRIMARY
                    | TOKEN_ADJUST_DEFAULT,
                &mut own,
            )
        };
        if ok == 0 {
            return Err(last_error("OpenProcessToken"));
        }
        // SAFETY: the handle that the successful call above opened.
        let own = unsafe { OwnedHandle::from_raw_handle(own) };
        check_user(&user_of(&own)?, pipe_user)?;

        let cut = without_admin_rights(&own)?;
        if level_of(&cut)? > MEDIUM_LEVEL {
            lower_to_medium(&cut)?;
        }
        check_cut(&facts_of(&cut)?)?;
        Ok(Self(cut))
    }

    /// Open a folder as this user, to list and read it, and hold it open. An error is
    /// Windows' own answer to the user, or `NotADirectory`.
    ///
    /// While it is held, other programs may read and write in it, but not rename
    /// or delete it.
    pub fn open_folder(&self, path: &Path) -> io::Result<File> {
        let folder = self.act(|| {
            OpenOptions::new()
                .access_mode(FILE_LIST_DIRECTORY | FILE_READ_ATTRIBUTES | SYNCHRONIZE)
                .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE)
                .custom_flags(FILE_FLAG_BACKUP_SEMANTICS)
                .open(path)
        })?;
        if !folder.metadata()?.is_dir() {
            return Err(io::Error::from(io::ErrorKind::NotADirectory));
        }
        Ok(folder)
    }

    /// Open a file as this user, to read it, and hold it open as
    /// [`Self::open_folder`] holds a folder.
    pub fn open_file(&self, path: &Path) -> io::Result<File> {
        self.act(|| {
            OpenOptions::new()
                .access_mode(FILE_GENERIC_READ)
                .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE)
                .open(path)
        })
    }

    /// The handle, for the one HCS call that takes it.
    pub(crate) fn raw(&self) -> HANDLE {
        self.0.as_raw_handle()
    }

    /// Run `action` on this thread as the user. A thread that may not act as them
    /// gets a token good only for looking, and every open then fails.
    fn act<T>(&self, action: impl FnOnce() -> io::Result<T>) -> io::Result<T> {
        // SAFETY: `self.0` is a live primary token with TOKEN_QUERY and
        // TOKEN_DUPLICATE, which the call needs. FALSE leaves the thread as it was.
        if unsafe { ImpersonateLoggedOnUser(self.raw()) } == 0 {
            return Err(io::Error::last_os_error());
        }
        let _revert = Revert;
        action()
    }
}

/// Gives the thread its own token back on every way out. A thread that cannot have
/// it back would run the next request as this user, so the process ends instead
/// (the rule of `proxenos-ipc`'s own guard).
struct Revert;

impl Drop for Revert {
    fn drop(&mut self) {
        // SAFETY: no arguments; it ends this thread's impersonation.
        if unsafe { RevertToSelf() } == 0 {
            eprintln!(
                "RevertToSelf failed after acting as a user: {}; aborting",
                io::Error::last_os_error()
            );
            std::process::abort();
        }
    }
}

fn last_error(context: &'static str) -> UserTokenError {
    UserTokenError::Io {
        context,
        source: io::Error::last_os_error(),
    }
}

/// The same token as a new one, without its admin rights.
fn without_admin_rights(token: &OwnedHandle) -> Result<OwnedHandle, UserTokenError> {
    let mut cut: HANDLE = ptr::null_mut();
    // SAFETY: `token` is live and has TOKEN_DUPLICATE; the three lists are null with
    // length 0; `cut` is a live local that receives a handle nothing else owns.
    let ok = unsafe {
        CreateRestrictedToken(
            token.as_raw_handle(),
            LUA_TOKEN,
            0,
            ptr::null(),
            0,
            ptr::null(),
            0,
            ptr::null(),
            &mut cut,
        )
    };
    if ok == 0 {
        return Err(last_error("CreateRestrictedToken"));
    }
    // SAFETY: the handle that the successful call above made.
    Ok(unsafe { OwnedHandle::from_raw_handle(cut) })
}

/// Set the integrity level to medium. The caller has seen that it is higher.
fn lower_to_medium(token: &OwnedHandle) -> Result<(), UserTokenError> {
    // u32s, for a SID's alignment.
    let mut sid = [0u32; (SECURITY_MAX_SID_SIZE as usize).div_ceil(4)];
    let mut len = SECURITY_MAX_SID_SIZE;
    // SAFETY: `sid` is a writable buffer of `len` bytes; no domain SID is needed.
    let ok = unsafe {
        CreateWellKnownSid(
            WinMediumLabelSid,
            ptr::null_mut(),
            sid.as_mut_ptr().cast(),
            &mut len,
        )
    };
    if ok == 0 {
        return Err(last_error("CreateWellKnownSid"));
    }
    let label = TOKEN_MANDATORY_LABEL {
        Label: SID_AND_ATTRIBUTES {
            Sid: sid.as_mut_ptr().cast(),
            Attributes: SE_GROUP_INTEGRITY,
        },
    };
    // SAFETY: `token` has TOKEN_ADJUST_DEFAULT; `label` and the SID that it points
    // at outlive the call; the length is the documented one, label plus SID.
    let ok = unsafe {
        SetTokenInformation(
            token.as_raw_handle(),
            TokenIntegrityLevel,
            (&raw const label).cast(),
            size_of::<TOKEN_MANDATORY_LABEL>() as u32 + GetLengthSid(label.Label.Sid),
        )
    };
    if ok == 0 {
        return Err(last_error("SetTokenInformation(TokenIntegrityLevel)"));
    }
    Ok(())
}

/// One `GetTokenInformation` answer, in memory aligned for any of its structs. The
/// pointers in it point into it.
fn info(token: &OwnedHandle, class: TOKEN_INFORMATION_CLASS) -> Result<Vec<u64>, UserTokenError> {
    let mut len = 0u32;
    // SAFETY: `token` has TOKEN_QUERY. A null buffer of length 0 only asks for the
    // size, and fails doing so.
    unsafe { GetTokenInformation(token.as_raw_handle(), class, ptr::null_mut(), 0, &mut len) };
    if len == 0 {
        return Err(last_error("GetTokenInformation (size)"));
    }
    let mut buffer = vec![0u64; (len as usize).div_ceil(8)];
    // SAFETY: `buffer` has at least `len` writable bytes.
    let ok = unsafe {
        GetTokenInformation(
            token.as_raw_handle(),
            class,
            buffer.as_mut_ptr().cast(),
            len,
            &mut len,
        )
    };
    if ok == 0 {
        return Err(last_error("GetTokenInformation"));
    }
    Ok(buffer)
}

fn user_of(token: &OwnedHandle) -> Result<String, UserTokenError> {
    let buffer = info(token, TokenUser)?;
    let mut text: *mut u16 = ptr::null_mut();
    // SAFETY: `buffer` holds the TOKEN_USER of its class, and lives past the call
    // that reads the SID in it. `text` is a live local.
    let ok = unsafe {
        let sid = (*buffer.as_ptr().cast::<TOKEN_USER>()).User.Sid;
        ConvertSidToStringSidW(sid, &mut text)
    };
    if ok == 0 {
        return Err(last_error("ConvertSidToStringSid"));
    }
    // SAFETY: `text` is the NUL-terminated string that the call allocated; it is
    // copied, then freed once.
    unsafe {
        let len = (0..).take_while(|&i| *text.add(i) != 0).count();
        let sid = String::from_utf16_lossy(std::slice::from_raw_parts(text, len));
        LocalFree(text.cast());
        Ok(sid)
    }
}

fn level_of(token: &OwnedHandle) -> Result<u32, UserTokenError> {
    let buffer = info(token, TokenIntegrityLevel)?;
    // SAFETY: `buffer` holds the TOKEN_MANDATORY_LABEL of its class, whose SID is
    // valid; the level is the SID's last part.
    unsafe {
        let sid = (*buffer.as_ptr().cast::<TOKEN_MANDATORY_LABEL>()).Label.Sid;
        let parts = u32::from(*GetSidSubAuthorityCount(sid));
        if parts == 0 {
            return Err(UserTokenError::StillPrivileged("no integrity level".into()));
        }
        Ok(*GetSidSubAuthority(sid, parts - 1))
    }
}

fn facts_of(token: &OwnedHandle) -> Result<TokenFacts, UserTokenError> {
    let elevation = info(token, TokenElevation)?;
    // SAFETY: the buffer holds the struct of its class.
    let elevated = unsafe { (*elevation.as_ptr().cast::<TOKEN_ELEVATION>()).TokenIsElevated } != 0;
    Ok(TokenFacts {
        elevated,
        level: level_of(token)?,
        administrator: is_administrator(token)?,
        past_access_lists: past_access_lists(token)?,
    })
}

/// Whether the Administrators group can grant this token anything. A group that is
/// there "for deny only" is not enabled.
fn is_administrator(token: &OwnedHandle) -> Result<bool, UserTokenError> {
    let buffer = info(token, TokenGroups)?;
    // SAFETY: the buffer holds a TOKEN_GROUPS and its GroupCount entries.
    let groups = unsafe {
        let groups = buffer.as_ptr().cast::<TOKEN_GROUPS>();
        let first: *const SID_AND_ATTRIBUTES = (&raw const (*groups).Groups).cast();
        std::slice::from_raw_parts(first, (*groups).GroupCount as usize)
    };
    Ok(groups.iter().any(|group| {
        let sid: PSID = group.Sid;
        // SAFETY: the SID points into the live buffer.
        let administrators = unsafe { IsWellKnownSid(sid, WinBuiltinAdministratorsSid) } != 0;
        administrators && group.Attributes & SE_GROUP_ENABLED != 0
    }))
}

/// The privileges in the token that let a program pass over an access list. One that
/// is there and not enabled counts: its holder can enable it.
fn past_access_lists(token: &OwnedHandle) -> Result<Vec<&'static str>, UserTokenError> {
    let buffer = info(token, TokenPrivileges)?;
    // SAFETY: the buffer holds a TOKEN_PRIVILEGES and its PrivilegeCount entries.
    let held = unsafe {
        let privileges = buffer.as_ptr().cast::<TOKEN_PRIVILEGES>();
        let first: *const LUID_AND_ATTRIBUTES = (&raw const (*privileges).Privileges).cast();
        std::slice::from_raw_parts(first, (*privileges).PrivilegeCount as usize)
    };
    let mut found = Vec::new();
    for (name, text) in [
        (SE_BACKUP_NAME, "SeBackupPrivilege"),
        (SE_RESTORE_NAME, "SeRestorePrivilege"),
        (SE_TAKE_OWNERSHIP_NAME, "SeTakeOwnershipPrivilege"),
    ] {
        let mut luid = LUID {
            LowPart: 0,
            HighPart: 0,
        };
        // SAFETY: `name` is a NUL-terminated constant; `luid` is a live local.
        if unsafe { LookupPrivilegeValueW(ptr::null(), name, &mut luid) } == 0 {
            return Err(last_error("LookupPrivilegeValue"));
        }
        if held
            .iter()
            .any(|entry| entry.Luid.LowPart == luid.LowPart && entry.Luid.HighPart == luid.HighPart)
        {
            found.push(text);
        }
    }
    Ok(found)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicU32, Ordering};
    use windows_sys::Win32::Foundation::{ERROR_ACCESS_DENIED, ERROR_SHARING_VIOLATION};
    use windows_sys::Win32::System::Threading::GetCurrentProcess;

    fn this_process() -> BorrowedHandle<'static> {
        // SAFETY: the pseudo handle of this process is valid for its whole life
        // and is never closed.
        unsafe { BorrowedHandle::borrow_raw(GetCurrentProcess()) }
    }

    fn own_token() -> UserToken {
        let user = crate::current_user_sid().expect("INSTRUMENT: the user");
        UserToken::of_process(this_process(), &user).expect("this test's own token, cut")
    }

    /// A folder of the test's own, removed at its end with the one above it. That one
    /// passes the user's entry down, so that a new folder in it has only inherited
    /// entries. Straight in the temp folder it can have entries of its own for its maker,
    /// which stay when the inherited ones are taken away.
    struct Folder(PathBuf);

    /// Give `path` the entries that it inherits and no others, take those away, and name
    /// `sid` in it.
    fn icacls(path: &Path, sid: &str) {
        let named = format!("*{sid}:(OI)(CI)F");
        for args in [&["/reset"][..], &["/inheritance:r", "/grant:r", &named]] {
            let done = std::process::Command::new("icacls")
                .arg(path)
                .args(args)
                .output()
                .expect("INSTRUMENT: icacls runs");
            assert!(done.status.success(), "INSTRUMENT: icacls {done:?}");
        }
    }

    impl Folder {
        fn new(tag: &str) -> Self {
            static NEXT: AtomicU32 = AtomicU32::new(0);
            let above = std::env::temp_dir().join(format!(
                "proxenos-user-token-{tag}-{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
            std::fs::create_dir(&above).expect("INSTRUMENT: create");
            icacls(
                &above,
                &crate::current_user_sid().expect("INSTRUMENT: the user"),
            );
            let path = above.join("folder");
            std::fs::create_dir(&path).expect("INSTRUMENT: create");
            Self(path)
        }

        /// Name `sid` in the folder's access list, and nobody else: read back.
        fn open_to(&self, sid: &str) {
            use proxenos_ipc::DaclEntry;

            icacls(&self.0, sid);
            let read = proxenos_ipc::read_object_security(&self.0).expect("INSTRUMENT: read");
            let entries = read.security().dacl.as_deref();
            assert!(
                matches!(entries, Some([DaclEntry::Allow { sid: named, .. }]) if named == sid),
                "INSTRUMENT: not {sid} alone: {entries:?}"
            );
        }
    }

    impl Drop for Folder {
        fn drop(&mut self) {
            // The owner may always give the folder its inherited list back.
            let _ = std::process::Command::new("icacls")
                .arg(&self.0)
                .arg("/reset")
                .output();
            let _ = std::fs::remove_dir_all(self.0.parent().expect("the one above"));
        }
    }

    /// Whatever this test runs as (an administrator, a service account, a user), what
    /// comes out is an ordinary user's token of the same user. It shows the cut only
    /// where this process's own token calls itself elevated; elsewhere it passes without
    /// the cut too.
    #[test]
    fn the_cut_token_is_the_users_without_admin_rights() {
        let token = own_token();
        assert_eq!(
            user_of(&token.0).unwrap(),
            crate::current_user_sid().unwrap()
        );
        let facts = facts_of(&token.0).unwrap();
        assert!(!facts.elevated && !facts.administrator, "{facts:?}");
        assert!(facts.level <= MEDIUM_LEVEL, "{facts:?}");
        assert!(facts.past_access_lists.is_empty(), "{facts:?}");
    }

    #[test]
    fn a_process_of_another_user_than_the_pipes_is_refused() {
        let error = UserToken::of_process(this_process(), "S-1-5-21-1-2-3-4242").unwrap_err();
        assert!(matches!(error, UserTokenError::OtherUser { .. }), "{error}");
    }

    /// The folder's own list decides, for the user and not for this process. An
    /// elevated run could open the second folder itself. The same folder then opens
    /// once the list names the user, so nothing but the list was the reason.
    #[test]
    fn a_folder_opens_only_if_its_list_admits_the_user() {
        let token = own_token();
        for closed_to_the_user in ["S-1-5-18", "S-1-5-32-544"] {
            let folder = Folder::new("list");
            folder.open_to(closed_to_the_user);
            let error = token
                .open_folder(&folder.0)
                .expect_err("closed to the user");
            assert_eq!(
                error.raw_os_error(),
                Some(ERROR_ACCESS_DENIED as i32),
                "{closed_to_the_user}: {error}"
            );
            folder.open_to(&crate::current_user_sid().unwrap());
            token.open_folder(&folder.0).expect("the user's own");
        }
    }

    /// Whether this thread acts as somebody: the answer of the call that opens a
    /// thread's own token.
    fn thread_has_a_token() -> io::Result<()> {
        use windows_sys::Win32::System::Threading::{GetCurrentThread, OpenThreadToken};

        let mut thread: HANDLE = ptr::null_mut();
        // SAFETY: a pseudo handle, and a live local for the result.
        if unsafe { OpenThreadToken(GetCurrentThread(), TOKEN_QUERY, 1, &mut thread) } == 0 {
            return Err(io::Error::last_os_error());
        }
        // SAFETY: the handle that the successful call above opened.
        drop(unsafe { OwnedHandle::from_raw_handle(thread) });
        Ok(())
    }

    /// The thread acts as the user for the open and is itself again afterwards,
    /// whether the open worked or not.
    #[test]
    fn an_open_as_the_user_leaves_the_thread_as_it_was() {
        use windows_sys::Win32::Foundation::ERROR_NO_TOKEN;

        let token = own_token();
        token.act(thread_has_a_token).expect("the user, inside");
        let folder = Folder::new("thread");
        folder.open_to(&crate::current_user_sid().unwrap());
        token.open_folder(&folder.0).expect("the user's own");
        token
            .open_folder(&folder.0.join("missing"))
            .expect_err("not there");
        let error = thread_has_a_token().expect_err("the thread still acts as the user");
        assert_eq!(error.raw_os_error(), Some(ERROR_NO_TOKEN as i32), "{error}");
    }

    #[test]
    fn a_file_is_no_folder_and_opens_as_a_file() {
        let token = own_token();
        let folder = Folder::new("file");
        folder.open_to(&crate::current_user_sid().unwrap());
        let file = folder.0.join("file");
        std::fs::write(&file, b"x").expect("INSTRUMENT: write");
        let error = token.open_folder(&file).expect_err("a file");
        assert_eq!(error.kind(), io::ErrorKind::NotADirectory, "{error}");
        token.open_file(&file).expect("the user's own file");
    }

    /// A held folder stays where it is, and so does the one above it. The same two
    /// renames work once it is let go.
    #[test]
    fn a_held_folder_cannot_be_moved_from_under_the_share() {
        let token = own_token();
        let above = Folder::new("held");
        above.open_to(&crate::current_user_sid().unwrap());
        let folder = above.0.join("shared");
        std::fs::create_dir(&folder).expect("INSTRUMENT: create");
        let moved = above.0.join("moved");
        let above_moved = above.0.with_extension("moved");

        let held = token.open_folder(&folder).expect("the user's own");
        let error = std::fs::rename(&folder, &moved).expect_err("the folder is held");
        assert_eq!(
            error.raw_os_error(),
            Some(ERROR_SHARING_VIOLATION as i32),
            "{error}"
        );
        std::fs::rename(&above.0, &above_moved).expect_err("a folder in it is held");
        // It can still be read and written in.
        std::fs::write(folder.join("new"), b"x").expect("write while held");

        drop(held);
        std::fs::rename(&folder, &moved).expect("let go");
        std::fs::rename(&above.0, &above_moved).expect("let go");
        std::fs::rename(&above_moved, &above.0).expect("INSTRUMENT: back for the clean-up");
    }
}
