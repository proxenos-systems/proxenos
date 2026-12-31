// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! The Windows state directory's custody rule (gortyn/phase-8 code security
//! review, W44): the twin of Unix's `0700` state dir and `0600` `state.db`.
//!
//! The whole trust chain lives in the state directory (the pinned mesh root,
//! the grant set, the snapshot, `config.toml`, `state.db`), and Windows grants
//! a child whatever its own DACL says regardless of the directory above it
//! (every account holds the bypass-traverse privilege). So the directory must
//! be owned by the daemon's account and grant EXACTLY that account and
//! `LocalSystem`, inheritably, and the store must grant no one else either.
//! `BUILTIN\Administrators` is refused like any other entry: not because an
//! administrator could be stopped (they can take ownership regardless), but so
//! the check is exact (operator ruling, 2026-10-16; the review record's
//! §Administrators).
//!
//! The decision is here, platform-neutral, over entries already read, so its
//! tables run on every lane; the read and the writes are `file_acl`'s
//! (Windows). `proxenos-store`'s `Store::open` judges the directory and the
//! files it opens; [`read_trusted_file`] judges a file the daemon reads before
//! or beside the store (`config.toml`, gortyn/phase-8 Astra review A8-01, and
//! `join.toml`) on the handle it reads through, and [`read_trusted_file_and_dir`] judges the
//! mesh trust chain and the SSH host pins, and the directory holding each
//! (Astra review A8-02), at every read the daemon trusts.

use std::fmt;
use std::io;
use std::path::{Path, PathBuf};

use crate::LOCAL_SYSTEM_SID;

/// `BUILTIN\Administrators`. Never admitted by [`state_custody`]; tolerated
/// only by [`state_dir_adoptable`], which then removes it.
pub const BUILTIN_ADMINISTRATORS_SID: &str = "S-1-5-32-544";

/// `CREATOR OWNER`: a placeholder an inheritable ACE names, replaced by the
/// creating account on each child. Tolerated by [`state_dir_adoptable`], and by
/// [`others_who_can_change`] at a [`ProgramStep::NewDirectory`].
const CREATOR_OWNER_SID: &str = "S-1-3-0";

/// The SDDL a state directory proxd creates (or adopts) is given: owned by
/// `owner_sid`, a protected (`P`, nothing inherited from above) DACL granting
/// full control to `owner_sid` and `LocalSystem` and to no one else, each ACE
/// inherited by files (`OI`) and subdirectories (`CI`), so `state.db` and
/// everything beside it is created under the same two entries. The explicit
/// owner keeps an elevated proxd's directory owned by its account rather than
/// `BUILTIN\Administrators` (the token's default owner when elevated).
pub fn owner_only_dir_sddl(owner_sid: &str) -> String {
    format!("O:{owner_sid}D:P(A;OICI;FA;;;{owner_sid})(A;OICI;FA;;;SY)")
}

/// `OBJECT_INHERIT_ACE` (winnt.h): files created beneath inherit the entry.
/// Frozen NT ABI, declared here so the rule reads flags on every lane.
pub const OBJECT_INHERIT_ACE: u8 = 0x01;
/// `CONTAINER_INHERIT_ACE` (winnt.h): subdirectories created beneath inherit
/// the entry.
pub const CONTAINER_INHERIT_ACE: u8 = 0x02;
/// `NO_PROPAGATE_INHERIT_ACE` (winnt.h): the entry is inherited by the
/// directory's direct children only, and their copies inherit no further, so
/// a file created two levels down (`mesh\<file>`) falls back to the creating
/// token's default DACL (Astra review A8-05).
const NO_PROPAGATE_INHERIT_ACE: u8 = 0x04;
/// `INHERIT_ONLY_ACE` (winnt.h): the entry is for what is created beneath and
/// says nothing about the object that carries it.
const INHERIT_ONLY_ACE: u8 = 0x08;

/// One DACL entry as the custody rule reads it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DaclEntry {
    /// An access-allowed ACE (`ACCESS_ALLOWED_ACE_TYPE` or its callback
    /// variant) for `sid`. The custody rules are mask-blind, like the key-file
    /// check: ANY allow entry is a grant, inherit-only included (it is a grant
    /// to everything created beneath). To them the flags matter only for the
    /// directory's own two entries, which must be inherited by files and
    /// subdirectories. [`others_who_can_change`] reads the mask.
    Allow {
        /// The SID as `ConvertSidToStringSidW` writes it. A refusal renders
        /// its account name only when it names it (the read's job, on the
        /// refusal path; review #667 #14).
        sid: String,
        /// The ACE header's `AceFlags`, as read.
        flags: u8,
        /// The ACE's access mask, as read: the rights it allows.
        mask: u32,
    },
    /// An access-denied ACE of any kind: never a grant.
    Deny,
    /// Any other ACE type (an object ACE, a type this reader does not know):
    /// its SID cannot be located without a per-type parse, so it refuses.
    Other(u8),
}

/// An object's owner and DACL, as read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ObjectSecurity {
    /// The owner's SID string.
    pub owner_sid: String,
    /// The DACL is protected (`SE_DACL_PROTECTED`): nothing is inherited from
    /// the directory above.
    pub protected: bool,
    /// The DACL's entries in order; `None` is a NULL DACL (everyone, full
    /// control).
    pub dacl: Option<Vec<DaclEntry>>,
}

/// Which state object a check is about: the owner and inheritance rules
/// differ.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StateObject {
    /// The state directory: its owner must be the daemon's account. proxd sets
    /// that owner itself when it creates or adopts the directory, and an owner
    /// of the directory holds `WRITE_DAC` on it whatever the DACL says (Unix's
    /// `chmod 0700` likewise fails on a directory another user owns). Its DACL
    /// must also be protected and grant the account and `LocalSystem` each by
    /// an entry files and subdirectories inherit (`OI` + `CI`) all the way
    /// down (`NP` clear): everything created in it later (SQLite's files, the
    /// lock file, the `mesh` directory and its files) takes the directory's
    /// entries, so a non-inheriting, non-propagating or unprotected DACL would
    /// let those be created under the token's default DACL or the parent's
    /// entries (review #667 #4; Astra review A8-05).
    Directory,
    /// A file in the state directory that the daemon trusts on open:
    /// `state.db`, SQLite's `-wal` / `-shm` / `-journal` beside it (replayed
    /// into the store on open) and `config.toml` (the daemon's launch
    /// defaults). Its entries may be its own or inherited (a migrated
    /// directory's children carry only inherited ones); no inheritance flag or
    /// protection is required of a file. SQLite creates the database files, so
    /// the owner is the creating token's default owner, which for an elevated
    /// proxd is `BUILTIN\Administrators` and which proxd cannot choose: the
    /// owner must be the daemon's account, `LocalSystem` or
    /// `BUILTIN\Administrators`; another account owning it is refused.
    File,
}

/// Why a state object fails custody: the entry found, by SID. The message
/// names each principal through [`CustodyViolation::describe`], which the
/// Windows read renders as `NAME (SID)` only on the refusal path.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CustodyViolation {
    /// The DACL is NULL: everyone has full control.
    NullDacl,
    /// The object is owned by an account the rule does not admit (its SID).
    Owner(String),
    /// An allow entry names a principal other than the daemon's account and
    /// `LocalSystem` (its SID).
    Grant(String),
    /// An ACE type the reader cannot locate a SID in.
    UnrecognizedAce(u8),
    /// The directory's DACL is not protected: it takes entries inherited
    /// from the directory above.
    NotProtected,
    /// The directory grants no entry to this SID (the daemon's account or
    /// `LocalSystem`) that both files and subdirectories inherit. An entry
    /// whose inheritance stops at the direct children (`NP`) is not one
    /// (Astra review A8-05); the refusal's `((OI)(CI))` names the flags the
    /// remedy grants, which carry no `NP`.
    NotInherited(String),
}

impl CustodyViolation {
    /// The violation as a refusal states it, each SID rendered by `principal`
    /// (the Windows read's `NAME (SID)`; [`fmt::Display`] passes the bare SID).
    pub fn describe(&self, principal: impl Fn(&str) -> String) -> String {
        match self {
            Self::NullDacl => "it has a NULL DACL (everyone has full control)".to_string(),
            Self::Owner(sid) => format!("it is owned by {}", principal(sid)),
            Self::Grant(sid) => format!("its DACL grants {}", principal(sid)),
            Self::UnrecognizedAce(kind) => {
                format!("its DACL holds an ACE of type {kind}, which is not read")
            }
            Self::NotProtected => "its DACL is not protected: it takes entries inherited from \
                                   the directory above"
                .to_string(),
            Self::NotInherited(sid) => format!(
                "its DACL has no entry for {} that files and subfolders inherit ((OI)(CI))",
                principal(sid)
            ),
        }
    }
}

impl fmt::Display for CustodyViolation {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.describe(str::to_string))
    }
}

/// The custody rule: `Ok` iff `security` is owned as `object` requires and
/// its DACL grants exactly `daemon_sid` and `LocalSystem` — every allow entry
/// names one of those two, deny entries are ignored, any other entry type and
/// a NULL DACL refuse — and, for the [`StateObject::Directory`], the DACL is
/// protected and grants each of the two by an entry carrying both `OI` and
/// `CI` with `NP` clear (Astra review A8-05: an `NP` entry stops at the
/// direct children). `INHERIT_ONLY` is not read: it removes the entry's
/// effect on the directory ITSELF, never on what is created beneath, so every
/// child still inherits the two entries; what it can cost is the daemon's own
/// access to the directory, which fails closed, never a grant to anyone
/// else. A file's EMPTY DACL (no entries) grants no one and passes; a
/// directory's cannot (it has no inheritable entries). The first offending
/// entry is returned. Exact string comparison, as
/// [`crate::pipe_server_admitted`]: both sides come from
/// `ConvertSidToStringSidW`.
pub fn state_custody(
    security: &ObjectSecurity,
    daemon_sid: &str,
    object: StateObject,
) -> Result<(), CustodyViolation> {
    let owner_admitted = match object {
        StateObject::Directory => security.owner_sid == daemon_sid,
        StateObject::File => file_owner_admitted(&security.owner_sid, daemon_sid),
    };
    if !owner_admitted {
        return Err(CustodyViolation::Owner(security.owner_sid.clone()));
    }
    let Some(entries) = &security.dacl else {
        return Err(CustodyViolation::NullDacl);
    };
    for entry in entries {
        match entry {
            DaclEntry::Allow { sid, .. } => {
                if sid != daemon_sid && sid != LOCAL_SYSTEM_SID {
                    return Err(CustodyViolation::Grant(sid.clone()));
                }
            }
            DaclEntry::Deny => {}
            DaclEntry::Other(kind) => return Err(CustodyViolation::UnrecognizedAce(*kind)),
        }
    }
    if object == StateObject::Directory {
        if !security.protected {
            return Err(CustodyViolation::NotProtected);
        }
        const INHERITED_BY_BOTH: u8 = OBJECT_INHERIT_ACE | CONTAINER_INHERIT_ACE;
        // Both inheritance bits set and the no-propagate bit clear: the entry
        // reaches every level beneath, not only the direct children.
        const INHERIT_MASK: u8 = INHERITED_BY_BOTH | NO_PROPAGATE_INHERIT_ACE;
        for required in [daemon_sid, LOCAL_SYSTEM_SID] {
            let inherited = entries.iter().any(|entry| {
                matches!(entry, DaclEntry::Allow { sid, flags, .. }
                    if sid == required && flags & INHERIT_MASK == INHERITED_BY_BOTH)
            });
            if !inherited {
                return Err(CustodyViolation::NotInherited(required.to_string()));
            }
        }
    }
    Ok(())
}

/// The owners a trusted FILE may have: the daemon's account, `LocalSystem`
/// or `BUILTIN\Administrators` (the creating token's default owner when
/// proxd runs elevated, which proxd cannot choose; see
/// [`StateObject::File`]). An owner holds `WRITE_DAC` whatever the DACL
/// says, so any other owner could re-grant the file. The state files' rule
/// and the mesh key files' (owed release-readiness/t9/111) are this one set.
/// Exact string comparison, as [`state_custody`].
pub fn file_owner_admitted(owner_sid: &str, daemon_sid: &str) -> bool {
    [daemon_sid, LOCAL_SYSTEM_SID, BUILTIN_ADMINISTRATORS_SID].contains(&owner_sid)
}

/// `NT SERVICE\TrustedInstaller`, the account of Windows' own installer service.
const TRUSTED_INSTALLER_SID: &str =
    "S-1-5-80-956008885-3418522649-1831038044-1853292631-2271478464";

// Access rights, from winnt.h. Frozen NT ABI, declared here so the rule reads
// them on every lane.
const FILE_WRITE_DATA: u32 = 0x0002;
const FILE_APPEND_DATA: u32 = 0x0004;
/// On a directory, `FILE_WRITE_DATA`'s bit: create a file in it.
const FILE_ADD_FILE: u32 = 0x0002;
/// On a directory, `FILE_APPEND_DATA`'s bit: create a subdirectory in it.
const FILE_ADD_SUBDIRECTORY: u32 = 0x0004;
const FILE_DELETE_CHILD: u32 = 0x0040;
const FILE_WRITE_ATTRIBUTES: u32 = 0x0100;
const DELETE: u32 = 0x0001_0000;
const WRITE_DAC: u32 = 0x0004_0000;
const WRITE_OWNER: u32 = 0x0008_0000;
const GENERIC_ALL: u32 = 0x1000_0000;
const GENERIC_WRITE: u32 = 0x4000_0000;

/// What a step of a program's path is, for [`others_who_can_change`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProgramStep {
    /// The drive's root, above the directory that holds the program. A root that
    /// holds the program itself is a [`Self::Directory`].
    Root,
    /// A directory above the one that holds the program, but not the root.
    DirectoryAbove,
    /// The directory that holds the program.
    Directory,
    /// The program.
    Program,
    /// A directory that was just made for a program and is still empty. It answers
    /// for the program too, which inherits from it.
    NewDirectory,
}

impl ProgramStep {
    /// The rights that let their holder decide what runs. On every step: to
    /// give oneself more rights. On every step but the root: to rename or delete
    /// it. Windows renames no root and deletes no directory that holds something,
    /// as this one holds the next step. A directory above may let others create
    /// something new in it, as a root can: that replaces nothing on the path. In
    /// the program's own directory it counts, because Windows looks there for the
    /// program's DLLs. On the program, writing its attributes counts too: it is not
    /// known to be enough to change what runs, but nobody else needs that right.
    /// On a new directory, what counts on a directory or on the program counts.
    fn changing_rights(self) -> u32 {
        const ANY: u32 = WRITE_DAC | WRITE_OWNER | GENERIC_ALL | GENERIC_WRITE;
        ANY | match self {
            Self::Root => FILE_DELETE_CHILD,
            Self::DirectoryAbove => DELETE | FILE_DELETE_CHILD,
            Self::Directory => DELETE | FILE_DELETE_CHILD | FILE_ADD_FILE | FILE_ADD_SUBDIRECTORY,
            Self::Program => DELETE | FILE_WRITE_DATA | FILE_APPEND_DATA | FILE_WRITE_ATTRIBUTES,
            Self::NewDirectory => {
                Self::Directory.changing_rights() | Self::Program.changing_rights()
            }
        }
    }
}

/// Who, besides `account` and Windows itself, can change what runs from one
/// step of a program's path (owed release-readiness/t9/156). Empty: nobody.
///
/// `account`, `LocalSystem`, `BUILTIN\Administrators` and `TrustedInstaller`
/// may. Any other owner is named, because an owner can rewrite the DACL whatever
/// it says; so is any other SID that an entry allows one of the step's
/// `changing_rights`, once. A NULL DACL and an entry of a type that is not read
/// are named too. An inherit-only entry says nothing about the step itself, so it
/// counts at a [`ProgramStep::NewDirectory`] alone, whatever is to inherit it. Not
/// `CREATOR OWNER`'s there: that names whoever will own the program, and the
/// caller makes both, so it is the owner looked at here. A deny entry is ignored,
/// so a grant that one takes back still counts.
pub fn others_who_can_change(
    security: &ObjectSecurity,
    step: ProgramStep,
    account: &str,
) -> Vec<CustodyViolation> {
    let admitted = |sid: &str| file_owner_admitted(sid, account) || sid == TRUSTED_INSTALLER_SID;
    let mut found = Vec::new();
    if !admitted(&security.owner_sid) {
        found.push(CustodyViolation::Owner(security.owner_sid.clone()));
    }
    let Some(entries) = &security.dacl else {
        found.push(CustodyViolation::NullDacl);
        return found;
    };
    for entry in entries {
        let other = match entry {
            DaclEntry::Allow { sid, flags, mask }
                if (flags & INHERIT_ONLY_ACE == 0
                    || (step == ProgramStep::NewDirectory && sid != CREATOR_OWNER_SID))
                    && mask & step.changing_rights() != 0
                    && !admitted(sid) =>
            {
                CustodyViolation::Grant(sid.clone())
            }
            DaclEntry::Allow { .. } | DaclEntry::Deny => continue,
            DaclEntry::Other(kind) => CustodyViolation::UnrecognizedAce(*kind),
        };
        if !found.contains(&other) {
            found.push(other);
        }
    }
    found
}

/// Whether an EXISTING state directory that fails [`state_custody`] may be
/// adopted — re-owned by the daemon's account and given
/// [`owner_only_dir_sddl`] — instead of refused: only when it is `empty` (it
/// holds no trust chain to vouch for) and nobody outside the daemon's account
/// and the OS could have touched it: owned by the daemon's account,
/// `LocalSystem` or `BUILTIN\Administrators`, and granting only those (and
/// `CREATOR OWNER`, which names whoever creates a child). That is the shape of
/// a directory the daemon's own account just made under its profile (a
/// temporary directory, an operator's `mkdir`) — elevated or not. A directory
/// another account could have written into, or could still hold a handle to,
/// is never adopted: it refuses like a populated one.
pub fn state_dir_adoptable(security: &ObjectSecurity, daemon_sid: &str, empty: bool) -> bool {
    let tolerated = |sid: &str| {
        sid == daemon_sid || sid == LOCAL_SYSTEM_SID || sid == BUILTIN_ADMINISTRATORS_SID
    };
    empty
        && tolerated(&security.owner_sid)
        && security.dacl.as_ref().is_some_and(|entries| {
            entries.iter().all(|entry| match entry {
                DaclEntry::Allow { sid, .. } => tolerated(sid) || sid == CREATOR_OWNER_SID,
                DaclEntry::Deny => true,
                DaclEntry::Other(_) => false,
            })
        })
}

/// A file the daemon trusts, refused when it was read (gortyn/phase-8 Astra
/// review A8-01): the file a custody-checked read opened fails the
/// [`StateObject::File`] rule, or its owner and DACL could not be read off the
/// handle that opened it. It travels inside the read's [`io::Error`], of kind
/// `PermissionDenied`, so a caller's absent arm (`ErrorKind::NotFound`) never
/// takes a refused file for a missing one; [`custody_refusal`] finds it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CustodyRefusal {
    /// The object refused.
    pub path: PathBuf,
    /// What was found, as [`CustodyViolation::describe`] states it, or why
    /// the owner and DACL could not be read.
    pub found: String,
    /// The daemon's account SID.
    pub account: String,
}

impl fmt::Display for CustodyRefusal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{path} is not in this daemon's custody: {found}. A file proxd trusts when it reads \
             it, and the directory holding a mesh or SSH file it trusts, must be owned by this \
             daemon's account ({account}), SYSTEM (S-1-5-18) or BUILTIN\\Administrators \
             (S-1-5-32-544), and grant exactly that account and SYSTEM, nothing else \
             (BUILTIN\\Administrators included). Copy a file into place rather than move it \
             (a move within a volume keeps the entries it had), or reset it to inherit its \
             directory's: icacls \"{path}\" /reset. Refusing to trust a file another account \
             could have written.",
            path = self.path.display(),
            found = self.found,
            account = self.account
        )
    }
}

impl std::error::Error for CustodyRefusal {}

impl From<CustodyRefusal> for io::Error {
    fn from(refusal: CustodyRefusal) -> Self {
        io::Error::new(io::ErrorKind::PermissionDenied, refusal)
    }
}

/// The [`CustodyRefusal`] inside `error` when a custody-checked read refused;
/// `None` for every plain read failure.
pub fn custody_refusal(error: &io::Error) -> Option<&CustodyRefusal> {
    error.get_ref()?.downcast_ref::<CustodyRefusal>()
}

/// Read `path` whole, exactly as [`std::fs::read`]: the twin of the Windows
/// custody-checked read (`file_acl`), which judges the file rule on the handle
/// it reads through. Off Windows the state directory's custody is its `0700`
/// mode, which `Store::open` sets; nothing more is checked here, so the Unix
/// path is the read it always was.
#[cfg(not(windows))]
pub fn read_trusted_file(path: &Path) -> io::Result<Vec<u8>> {
    std::fs::read(path)
}

/// [`read_trusted_file`]'s twin for a file outside the state directory's own
/// level (the mesh root, snapshot and grant set, the SSH host pins: Astra
/// review A8-02), exactly [`std::fs::read`] off Windows. The Windows read
/// (`file_acl`) also judges the directory holding the file, by
/// [`trusted_file_custody`], and the directory of a file it does not find,
/// by [`absent_file_custody`].
#[cfg(not(windows))]
pub fn read_trusted_file_and_dir(path: &Path) -> io::Result<Vec<u8>> {
    std::fs::read(path)
}

/// `ERROR_SHARING_VIOLATION` (winerror.h): another process holds the file
/// open without sharing it for reading. Frozen ABI.
pub const ERROR_SHARING_VIOLATION: i32 = 32;

/// The pause between boot-read attempts: the 100 ms slow-retry pause the
/// accept loops already use (`listener.rs`'s `PIPE_CREATE_RETRY_PAUSE` and
/// `ACCEPT_EXHAUSTION_BACKOFF`), a retry that is never a spin.
pub const BOOT_READ_RETRY_PAUSE: std::time::Duration = std::time::Duration::from_millis(100);

/// Boot-read attempts in all: ten, so nine pauses, under a second of
/// waiting. The bound is an unmeasured choice (how long a courier's copy
/// holds a file open has not been measured), sized so a boot waits at most
/// about a second on a held file before it refuses.
pub const BOOT_READ_ATTEMPTS: u32 = 10;

/// Whether `error` is Windows' sharing violation; never elsewhere, where the
/// same number is another error (`EPIPE` on Unix).
pub fn is_sharing_violation(error: &io::Error) -> bool {
    cfg!(windows) && error.raw_os_error() == Some(ERROR_SHARING_VIOLATION)
}

/// A BOOT read of a trusted file (Astra delta): `read` is tried again while
/// `held` says another process holds the file (a sharing violation), at most
/// [`BOOT_READ_ATTEMPTS`] tries `pause` apart, then the last failure is
/// returned; every other outcome returns at once. The boot callers take only
/// NotFound as "none yet" and refuse every other failure, so a file still
/// held after the bound refuses startup.
pub async fn retry_boot_read<ReadFut>(
    mut read: impl FnMut() -> ReadFut,
    held: impl Fn(&io::Error) -> bool,
    pause: std::time::Duration,
) -> io::Result<Vec<u8>>
where
    ReadFut: std::future::Future<Output = io::Result<Vec<u8>>>,
{
    let mut attempt = 1;
    loop {
        match read().await {
            Err(e) if held(&e) && attempt < BOOT_READ_ATTEMPTS => {
                attempt += 1;
                tokio::time::sleep(pause).await;
            }
            other => return other,
        }
    }
}

/// [`read_trusted_file_and_dir`](crate::read_trusted_file_and_dir) at boot:
/// [`retry_boot_read`] over it, with [`is_sharing_violation`] and
/// [`BOOT_READ_RETRY_PAUSE`]. For the root's and the snapshot's boot reads and
/// the grant set's boot check. Each attempt runs on the blocking pool (#676
/// round 1): the open, the owner and DACL reads and the read are synchronous
/// Win32 calls, kept off the async runtime thread as the tick reads keep
/// theirs. A failed blocking task is a failed read, never "absent".
pub async fn read_trusted_file_and_dir_at_boot(path: &Path) -> io::Result<Vec<u8>> {
    retry_boot_read(
        || {
            let path = path.to_path_buf();
            async move {
                tokio::task::spawn_blocking(move || crate::read_trusted_file_and_dir(&path))
                    .await
                    .unwrap_or_else(|e| Err(io::Error::other(e)))
            }
        },
        is_sharing_violation,
        BOOT_READ_RETRY_PAUSE,
    )
    .await
}

/// Which object of a [`trusted_file_custody`] check refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TrustedObject {
    /// The directory holding the file.
    Directory,
    /// The file.
    File,
}

/// The custody rule for a file the daemon trusts when it reads it and for the
/// directory holding it (Astra review A8-02): each must pass the
/// [`StateObject::File`] rule — owned by the daemon's account, `LocalSystem`
/// or `BUILTIN\Administrators`, granting exactly the account and
/// `LocalSystem`. The directory needs no protection and no inheritance flag:
/// `mesh\` and `ssh\` are inherited subdirectories of a state directory in
/// custody (its `(OI)(CI)` entries reach them), and an elevated proxd creates
/// them owned by Administrators. It is judged because an entry another
/// account holds there (`FILE_ADD_FILE`, `FILE_DELETE_CHILD`) would let it
/// swap a file in custody for another. The directory is judged first.
pub fn trusted_file_custody(
    directory: &ObjectSecurity,
    file: &ObjectSecurity,
    daemon_sid: &str,
) -> Result<(), (TrustedObject, CustodyViolation)> {
    state_custody(directory, daemon_sid, StateObject::File)
        .map_err(|violation| (TrustedObject::Directory, violation))?;
    state_custody(file, daemon_sid, StateObject::File)
        .map_err(|violation| (TrustedObject::File, violation))
}

/// Whether a file a custody-checked read did not find may be reported
/// ABSENT (Astra review A8-02 and the pre-check): only when the FIRST
/// EXISTING directory above it — its own directory when that exists — passes
/// the [`StateObject::File`] rule (`None`: no directory above it exists at
/// all). An entry another account holds there (`FILE_DELETE_CHILD`, or
/// `DELETE` on a subdirectory it could remove) lets it delete a file in
/// custody, or the directory holding it, instead of swapping it, and the
/// absent file is then trusted as such: no pins (the next `.mesh` dial pins
/// whatever key it is served), no snapshot (the epoch-0 bootstrap), no grant
/// set. So a directory out of custody refuses even when the file is gone. For
/// the default paths the directory judged is `mesh\` or `ssh\`, or the state
/// directory before either exists, all in custody.
pub fn absent_file_custody(
    directory: Option<&ObjectSecurity>,
    daemon_sid: &str,
) -> Result<(), CustodyViolation> {
    match directory {
        None => Ok(()),
        Some(directory) => state_custody(directory, daemon_sid, StateObject::File),
    }
}

/// A polled file's modification time and length: what tells one refused
/// delivery from the next for [`RefusalLatch`]. By name and never trusted
/// (no bytes are read on it); take it off the async thread, with the read.
pub type FileStamp = (std::time::SystemTime, u64);

/// `path`'s [`FileStamp`], `None` when its metadata cannot be read.
pub fn file_stamp(path: &Path) -> Option<FileStamp> {
    let meta = std::fs::metadata(path).ok()?;
    Some((meta.modified().ok()?, meta.len()))
}

/// The WARN budget for a POLLED trusted file the custody check refuses (Astra
/// review A8-02). The refused read gives the poller no bytes, as an absent or
/// unreadable file does, so it keeps the set it has installed; the WARN says
/// so once per refused file. The same refusal of the same file is not repeated
/// every tick, the way a snapshot or grant set that fails to decode or verify
/// is judged once per delivered artifact. A different refusal, or the same one
/// on a file replaced since (another modification time or length), WARNs
/// again, so a second refused delivery is never silent. A read that succeeds
/// or finds no file re-arms it; any other failure leaves it as it was. The
/// grant-set poller appends its `grant.set_rejected` row on the same budget.
#[derive(Debug, Default)]
pub struct RefusalLatch {
    warned: Option<(String, Option<FileStamp>)>,
}

impl RefusalLatch {
    /// One polled read, judged: the bytes to hand the poller (`None` when
    /// there are none to install: absent, unreadable or refused), and the
    /// refusal to WARN about now, if any. `stamp` is the file's
    /// [`file_stamp`], taken beside the read, off the async thread.
    pub fn judge(
        &mut self,
        read: io::Result<Vec<u8>>,
        stamp: Option<FileStamp>,
    ) -> (Option<Vec<u8>>, Option<CustodyRefusal>) {
        let error = match read {
            Ok(bytes) => {
                self.warned = None;
                return (Some(bytes), None);
            }
            Err(error) => error,
        };
        let Some(refusal) = custody_refusal(&error) else {
            if error.kind() == io::ErrorKind::NotFound {
                self.warned = None;
            }
            return (None, None);
        };
        let key = (refusal.to_string(), stamp);
        if self.warned.as_ref() == Some(&key) {
            return (None, None);
        }
        self.warned = Some(key);
        (None, Some(refusal.clone()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const OWN: &str = "S-1-5-21-720390108-2935705586-3133287330-1000";
    const OTHER: &str = "S-1-5-21-720390108-2935705586-3133287330-1005";
    const AUTHENTICATED_USERS: &str = "S-1-5-11";
    const APP_CAPABILITY: &str = "S-1-15-3-1024-1065365936-1281604716-3511738428-1654721687";
    const OICI: u8 = OBJECT_INHERIT_ACE | CONTAINER_INHERIT_ACE;
    /// `INHERITED_ACE` (winnt.h): the entry came from the parent. The rule
    /// does not read it (a child's inherited owner and SYSTEM entries are its
    /// custody); the tables name it for the migrated posture.
    const INHERITED_ACE: u8 = 0x10;
    /// `INHERIT_ONLY_ACE` (winnt.h).
    const INHERIT_ONLY: u8 = 0x08;

    /// An allow entry as the created posture writes it: `(A;OICI;FA;;;sid)`.
    fn allow(sid: &str) -> DaclEntry {
        allow_flagged(sid, OICI)
    }

    fn allow_flagged(sid: &str, flags: u8) -> DaclEntry {
        DaclEntry::Allow {
            sid: sid.to_string(),
            flags,
            mask: 0x001f_01ff, // FILE_ALL_ACCESS
        }
    }

    /// A protected DACL (`D:P…`), the created and migrated posture.
    fn security(owner: &str, dacl: Option<Vec<DaclEntry>>) -> ObjectSecurity {
        ObjectSecurity {
            owner_sid: owner.to_string(),
            protected: true,
            dacl,
        }
    }

    fn unprotected(owner: &str, dacl: Option<Vec<DaclEntry>>) -> ObjectSecurity {
        ObjectSecurity {
            protected: false,
            ..security(owner, dacl)
        }
    }

    /// The rule, both objects: exactly the daemon's account and `LocalSystem`
    /// are granted; `BUILTIN\Administrators`, a capability SID and every other
    /// principal refuse, by SID; the directory's owner must be the daemon's
    /// account, a file's may also be `LocalSystem` or Administrators.
    #[test]
    fn state_custody_admits_exactly_owner_and_system_table() {
        use StateObject::{Directory, File};
        let sy = LOCAL_SYSTEM_SID;
        let ba = BUILTIN_ADMINISTRATORS_SID;
        // (case, owner, dacl, object, expected)
        type Row = (
            &'static str,
            &'static str,
            Option<Vec<DaclEntry>>,
            StateObject,
            Result<(), CustodyViolation>,
        );
        let cases: Vec<Row> = vec![
            (
                "the created posture",
                OWN,
                Some(vec![allow(OWN), allow(sy)]),
                Directory,
                Ok(()),
            ),
            (
                "a deny entry is not a grant",
                OWN,
                Some(vec![DaclEntry::Deny, allow(OWN), allow(sy)]),
                Directory,
                Ok(()),
            ),
            (
                "the profile's inherited Administrators entry (mjolnir, measured)",
                OWN,
                Some(vec![allow(sy), allow(ba), allow(OWN)]),
                Directory,
                Err(CustodyViolation::Grant(ba.to_string())),
            ),
            (
                "a drive root's Authenticated Users",
                OWN,
                Some(vec![allow(OWN), allow(sy), allow(AUTHENTICATED_USERS)]),
                Directory,
                Err(CustodyViolation::Grant(AUTHENTICATED_USERS.to_string())),
            ),
            (
                "a capability SID",
                OWN,
                Some(vec![allow(OWN), allow(APP_CAPABILITY)]),
                Directory,
                Err(CustodyViolation::Grant(APP_CAPABILITY.to_string())),
            ),
            (
                "another account",
                OWN,
                Some(vec![allow(OWN), allow(OTHER)]),
                Directory,
                Err(CustodyViolation::Grant(OTHER.to_string())),
            ),
            (
                "an inherit-only grant to another account is a grant",
                OWN,
                Some(vec![
                    allow(OWN),
                    allow(sy),
                    allow_flagged(OTHER, OICI | INHERIT_ONLY),
                ]),
                Directory,
                Err(CustodyViolation::Grant(OTHER.to_string())),
            ),
            (
                "a NULL DACL",
                OWN,
                None,
                Directory,
                Err(CustodyViolation::NullDacl),
            ),
            (
                "an unrecognized ACE type",
                OWN,
                Some(vec![allow(OWN), DaclEntry::Other(5)]),
                Directory,
                Err(CustodyViolation::UnrecognizedAce(5)),
            ),
            (
                "a directory owned by Administrators",
                ba,
                Some(vec![allow(OWN), allow(sy)]),
                Directory,
                Err(CustodyViolation::Owner(ba.to_string())),
            ),
            (
                "a directory owned by SYSTEM",
                sy,
                Some(vec![allow(OWN), allow(sy)]),
                Directory,
                Err(CustodyViolation::Owner(sy.to_string())),
            ),
            (
                "a directory another account owns",
                OTHER,
                Some(vec![allow(OWN), allow(sy)]),
                Directory,
                Err(CustodyViolation::Owner(OTHER.to_string())),
            ),
            (
                "the store, owned by the account",
                OWN,
                Some(vec![allow(OWN), allow(sy)]),
                File,
                Ok(()),
            ),
            (
                "the store an elevated proxd created",
                ba,
                Some(vec![allow(OWN), allow(sy)]),
                File,
                Ok(()),
            ),
            (
                "the store, owned by SYSTEM",
                sy,
                Some(vec![allow(OWN), allow(sy)]),
                File,
                Ok(()),
            ),
            (
                "a file's account alone",
                OWN,
                Some(vec![allow_flagged(OWN, 0)]),
                File,
                Ok(()),
            ),
            (
                "a file's empty DACL grants no one",
                OWN,
                Some(vec![]),
                File,
                Ok(()),
            ),
            (
                "a store another account owns",
                OTHER,
                Some(vec![allow(OWN), allow(sy)]),
                File,
                Err(CustodyViolation::Owner(OTHER.to_string())),
            ),
            (
                "a store granting Administrators",
                ba,
                Some(vec![allow(OWN), allow(sy), allow(ba)]),
                File,
                Err(CustodyViolation::Grant(ba.to_string())),
            ),
            (
                "a store with a NULL DACL",
                OWN,
                None,
                File,
                Err(CustodyViolation::NullDacl),
            ),
        ];
        for (case, owner, dacl, object, expected) in cases {
            assert_eq!(
                state_custody(&security(owner, dacl), OWN, object),
                expected,
                "{case}"
            );
        }
    }

    /// Review #667 #4: the DIRECTORY passes only when its DACL is protected
    /// and grants the account and SYSTEM each by an entry files AND
    /// subdirectories inherit, so everything SQLite creates in it later takes
    /// the same two entries — at every level, so not `NP` (Astra review
    /// A8-05). A FILE needs neither: a migrated directory's children carry
    /// only INHERITED owner and SYSTEM entries, unprotected, and pass (the
    /// coordinator's staged migration, 2026-10-16).
    #[test]
    fn the_directory_must_be_protected_and_inherited_a_file_need_not_be_table() {
        use StateObject::{Directory, File};
        let sy = LOCAL_SYSTEM_SID;
        let inherited = |sid: &str| allow_flagged(sid, INHERITED_ACE);
        // (case, protected, dacl, object, expected)
        type Row = (
            &'static str,
            bool,
            Vec<DaclEntry>,
            StateObject,
            Result<(), CustodyViolation>,
        );
        let cases: Vec<Row> = vec![
            (
                "the migrated directory: /inheritance:r, both (OI)(CI)",
                true,
                vec![allow(OWN), allow(sy)],
                Directory,
                Ok(()),
            ),
            (
                "inherit-only entries still reach every child",
                true,
                vec![
                    allow_flagged(OWN, OICI | INHERIT_ONLY),
                    allow_flagged(sy, OICI | INHERIT_ONLY),
                ],
                Directory,
                Ok(()),
            ),
            (
                "A8-05: the account's entry stops at the direct children (OI)(CI)(NP)",
                true,
                vec![
                    allow_flagged(OWN, OICI | NO_PROPAGATE_INHERIT_ACE),
                    allow(sy),
                ],
                Directory,
                Err(CustodyViolation::NotInherited(OWN.to_string())),
            ),
            (
                "A8-05: SYSTEM's entry stops at the direct children (OI)(CI)(NP)",
                true,
                vec![
                    allow(OWN),
                    allow_flagged(sy, OICI | NO_PROPAGATE_INHERIT_ACE),
                ],
                Directory,
                Err(CustodyViolation::NotInherited(sy.to_string())),
            ),
            (
                "A8-05: a propagating entry beside a no-propagate one still reaches every level",
                true,
                vec![
                    allow_flagged(OWN, OICI | NO_PROPAGATE_INHERIT_ACE),
                    allow(OWN),
                    allow(sy),
                ],
                Directory,
                Ok(()),
            ),
            (
                "a hand migration without (OI)(CI): D:P(A;;FA;;;<sid>)(A;;FA;;;SY)",
                true,
                vec![allow_flagged(OWN, 0), allow_flagged(sy, 0)],
                Directory,
                Err(CustodyViolation::NotInherited(OWN.to_string())),
            ),
            (
                "the account's entry reaches files only (OI)",
                true,
                vec![allow_flagged(OWN, OBJECT_INHERIT_ACE), allow(sy)],
                Directory,
                Err(CustodyViolation::NotInherited(OWN.to_string())),
            ),
            (
                "the account's entry reaches subfolders only (CI)",
                true,
                vec![allow_flagged(OWN, CONTAINER_INHERIT_ACE), allow(sy)],
                Directory,
                Err(CustodyViolation::NotInherited(OWN.to_string())),
            ),
            (
                "SYSTEM's entry does not inherit",
                true,
                vec![allow(OWN), allow_flagged(sy, 0)],
                Directory,
                Err(CustodyViolation::NotInherited(sy.to_string())),
            ),
            (
                "the account alone: no SYSTEM entry",
                true,
                vec![allow(OWN)],
                Directory,
                Err(CustodyViolation::NotInherited(sy.to_string())),
            ),
            (
                "an empty directory DACL inherits nothing",
                true,
                vec![],
                Directory,
                Err(CustodyViolation::NotInherited(OWN.to_string())),
            ),
            (
                "the right entries, but inheritance from above left on",
                false,
                vec![allow(OWN), allow(sy)],
                Directory,
                Err(CustodyViolation::NotProtected),
            ),
            (
                "a migrated directory's child: inherited owner + SYSTEM only",
                false,
                vec![inherited(OWN), inherited(sy)],
                File,
                Ok(()),
            ),
            (
                "a child with no inheritance flag at all",
                false,
                vec![allow_flagged(OWN, 0), allow_flagged(sy, 0)],
                File,
                Ok(()),
            ),
            (
                "a child inheriting a third principal still refuses",
                false,
                vec![inherited(OWN), inherited(sy), inherited(OTHER)],
                File,
                Err(CustodyViolation::Grant(OTHER.to_string())),
            ),
        ];
        for (case, protected, dacl, object, expected) in cases {
            let read = ObjectSecurity {
                protected,
                ..security(OWN, Some(dacl))
            };
            assert_eq!(state_custody(&read, OWN, object), expected, "{case}");
        }
        // A file's owner rule holds for a migrated child too: one an
        // elevated process created is owned by Administrators and passes.
        assert_eq!(
            state_custody(
                &unprotected(
                    BUILTIN_ADMINISTRATORS_SID,
                    Some(vec![inherited(OWN), inherited(sy)])
                ),
                OWN,
                File
            ),
            Ok(())
        );
    }

    /// Review #667 #14: the refusal names each principal through the
    /// renderer it is handed (the Windows read's `NAME (SID)`, rendered only
    /// on the refusal path) — the text the eager rendering produced, byte for
    /// byte — and the bare SID through `Display`.
    #[test]
    fn a_violation_renders_each_principal_only_through_describe_table() {
        let named = |sid: &str| format!("NAME ({sid})");
        let ba = BUILTIN_ADMINISTRATORS_SID;
        // (violation, described with names, displayed bare)
        let cases: Vec<(CustodyViolation, String, String)> = vec![
            (
                CustodyViolation::Grant(ba.to_string()),
                format!("its DACL grants NAME ({ba})"),
                format!("its DACL grants {ba}"),
            ),
            (
                CustodyViolation::Owner(OTHER.to_string()),
                format!("it is owned by NAME ({OTHER})"),
                format!("it is owned by {OTHER}"),
            ),
            (
                CustodyViolation::NullDacl,
                "it has a NULL DACL (everyone has full control)".to_string(),
                "it has a NULL DACL (everyone has full control)".to_string(),
            ),
            (
                CustodyViolation::UnrecognizedAce(5),
                "its DACL holds an ACE of type 5, which is not read".to_string(),
                "its DACL holds an ACE of type 5, which is not read".to_string(),
            ),
            (
                CustodyViolation::NotProtected,
                "its DACL is not protected: it takes entries inherited from the directory above"
                    .to_string(),
                "its DACL is not protected: it takes entries inherited from the directory above"
                    .to_string(),
            ),
            (
                CustodyViolation::NotInherited(OWN.to_string()),
                format!(
                    "its DACL has no entry for NAME ({OWN}) that files and subfolders inherit \
                     ((OI)(CI))"
                ),
                format!(
                    "its DACL has no entry for {OWN} that files and subfolders inherit ((OI)(CI))"
                ),
            ),
        ];
        for (violation, described, displayed) in cases {
            assert_eq!(violation.describe(named), described);
            assert_eq!(violation.to_string(), displayed);
        }
    }

    /// Exact comparison: a spelling `ConvertSidToStringSidW` never produces is
    /// not the daemon's account (the `pipe_server_admitted` precedent).
    #[test]
    fn the_comparison_is_exact() {
        let lower = OWN.to_lowercase();
        let found = state_custody(
            &security(OWN, Some(vec![allow(&lower)])),
            OWN,
            StateObject::Directory,
        );
        assert_eq!(found, Err(CustodyViolation::Grant(lower)));
    }

    /// Adoption is for an empty directory nobody but the account and the OS
    /// could have touched; anything else refuses like a populated directory.
    #[test]
    fn only_an_empty_untouched_directory_is_adoptable_table() {
        let sy = LOCAL_SYSTEM_SID;
        let ba = BUILTIN_ADMINISTRATORS_SID;
        let profile = || Some(vec![allow(sy), allow(ba), allow(OWN)]);
        // (case, owner, dacl, empty, adoptable)
        type Row = (
            &'static str,
            &'static str,
            Option<Vec<DaclEntry>>,
            bool,
            bool,
        );
        let cases: Vec<Row> = vec![
            (
                "a fresh directory under the profile",
                OWN,
                profile(),
                true,
                true,
            ),
            (
                "an elevated account's fresh directory",
                ba,
                profile(),
                true,
                true,
            ),
            ("a SYSTEM-made fresh directory", sy, profile(), true, true),
            (
                "CREATOR OWNER is a placeholder",
                OWN,
                Some(vec![allow(OWN), allow(CREATOR_OWNER_SID)]),
                true,
                true,
            ),
            (
                "a deny entry",
                OWN,
                Some(vec![DaclEntry::Deny, allow(OWN)]),
                true,
                true,
            ),
            (
                "the same directory, populated",
                OWN,
                profile(),
                false,
                false,
            ),
            ("another account's directory", OTHER, profile(), true, false),
            (
                "granting another account",
                OWN,
                Some(vec![allow(OWN), allow(OTHER)]),
                true,
                false,
            ),
            (
                "granting Authenticated Users (a drive root's child)",
                OWN,
                Some(vec![allow(OWN), allow(AUTHENTICATED_USERS)]),
                true,
                false,
            ),
            ("a NULL DACL", OWN, None, true, false),
            (
                "an unrecognized ACE",
                OWN,
                Some(vec![allow(OWN), DaclEntry::Other(5)]),
                true,
                false,
            ),
        ];
        for (case, owner, dacl, empty, adoptable) in cases {
            assert_eq!(
                state_dir_adoptable(&security(owner, dacl), OWN, empty),
                adoptable,
                "{case}"
            );
        }
    }

    /// The created posture, byte for byte: owned by the account, protected,
    /// exactly the account and SYSTEM, each inherited by files and
    /// subdirectories.
    #[test]
    fn the_created_posture_is_owner_and_system_inherited() {
        assert_eq!(
            owner_only_dir_sddl(OWN),
            format!("O:{OWN}D:P(A;OICI;FA;;;{OWN})(A;OICI;FA;;;SY)")
        );
    }

    /// Astra review A8-01: a refused read is never an absent file. The
    /// refusal travels as `PermissionDenied`, so every caller's
    /// `ErrorKind::NotFound` arm (the absent path) passes it by, and
    /// [`custody_refusal`] finds it again; a plain failure, absent or not, is
    /// no refusal. The message names the object, what was found and the rule.
    #[test]
    fn a_custody_refusal_is_never_absent_and_names_the_file_and_the_rule_table() {
        let refusal = CustodyRefusal {
            path: PathBuf::from(r"C:\state\config.toml"),
            found: "its DACL grants Everyone (S-1-1-0)".to_string(),
            account: OWN.to_string(),
        };
        let refused = io::Error::from(refusal.clone());
        assert_eq!(refused.kind(), io::ErrorKind::PermissionDenied);
        assert_ne!(refused.kind(), io::ErrorKind::NotFound);
        assert_eq!(custody_refusal(&refused), Some(&refusal));
        // (case, a plain failure)
        let plain: [(&str, io::Error); 3] = [
            ("absent", io::Error::from(io::ErrorKind::NotFound)),
            (
                "denied by the OS",
                io::Error::from(io::ErrorKind::PermissionDenied),
            ),
            ("a payload of another type", io::Error::other("refused")),
        ];
        for (case, error) in plain {
            assert_eq!(custody_refusal(&error), None, "{case}");
        }
        let text = refused.to_string();
        for named in [
            r"C:\state\config.toml is not in this daemon's custody",
            "its DACL grants Everyone (S-1-1-0)",
            OWN,
            "SYSTEM (S-1-5-18)",
            "grant exactly that account and SYSTEM",
            // The remedy (A8-02): copy rather than move, or reset in place.
            "Copy a file into place rather than move it",
            r#"icacls "C:\state\config.toml" /reset"#,
        ] {
            assert!(text.contains(named), "{named}: {text}");
        }
    }

    /// Astra review A8-02, the directory rule: a mesh or SSH file and the
    /// directory holding it each take the FILE rule. The directory needs no
    /// protection or inheritance flag (an inherited `mesh\` passes), may be
    /// owned by Administrators (an elevated proxd's `create_dir_all`), and
    /// refuses any other grant, a foreign owner, a NULL DACL; it is judged
    /// before the file, and a clean directory still refuses a granting file.
    #[test]
    fn a_trusted_file_and_its_directory_each_take_the_file_rule_table() {
        use TrustedObject::{Directory, File};
        let sy = LOCAL_SYSTEM_SID;
        let ba = BUILTIN_ADMINISTRATORS_SID;
        let inherited = |sid: &str| allow_flagged(sid, OICI | INHERITED_ACE);
        let mesh_dir = |owner: &str, extra: Option<DaclEntry>| {
            let mut entries = vec![inherited(OWN), inherited(sy)];
            entries.extend(extra);
            unprotected(owner, Some(entries))
        };
        let file = |extra: Option<DaclEntry>| {
            let mut entries = vec![
                allow_flagged(OWN, INHERITED_ACE),
                allow_flagged(sy, INHERITED_ACE),
            ];
            entries.extend(extra);
            unprotected(OWN, Some(entries))
        };
        // (case, directory, file, expected)
        type Row = (
            &'static str,
            ObjectSecurity,
            ObjectSecurity,
            Result<(), (TrustedObject, CustodyViolation)>,
        );
        let rows: Vec<Row> = vec![
            (
                "an inherited mesh dir and file (the measured seats)",
                mesh_dir(OWN, None),
                file(None),
                Ok(()),
            ),
            (
                "an elevated proxd's mesh dir, owned by Administrators",
                mesh_dir(ba, None),
                file(None),
                Ok(()),
            ),
            (
                "a protected directory passes too",
                security(OWN, Some(vec![allow(OWN), allow(sy)])),
                file(None),
                Ok(()),
            ),
            (
                "a directory granting another account (add-file, delete-child)",
                mesh_dir(OWN, Some(allow_flagged(OTHER, 0))),
                file(None),
                Err((Directory, CustodyViolation::Grant(OTHER.to_string()))),
            ),
            (
                "a directory granting Administrators",
                mesh_dir(OWN, Some(allow_flagged(ba, 0))),
                file(None),
                Err((Directory, CustodyViolation::Grant(ba.to_string()))),
            ),
            (
                "a directory another account owns",
                mesh_dir(OTHER, None),
                file(None),
                Err((Directory, CustodyViolation::Owner(OTHER.to_string()))),
            ),
            (
                "a directory with a NULL DACL",
                unprotected(OWN, None),
                file(None),
                Err((Directory, CustodyViolation::NullDacl)),
            ),
            (
                "a clean directory, a file granting Administrators (moved in)",
                mesh_dir(OWN, None),
                file(Some(allow_flagged(ba, 0))),
                Err((File, CustodyViolation::Grant(ba.to_string()))),
            ),
            (
                "a clean directory, a file another account owns",
                mesh_dir(OWN, None),
                unprotected(OTHER, Some(vec![allow_flagged(OWN, INHERITED_ACE)])),
                Err((File, CustodyViolation::Owner(OTHER.to_string()))),
            ),
            (
                "both refuse: the directory is named first",
                mesh_dir(OWN, Some(allow_flagged(OTHER, 0))),
                file(Some(allow_flagged(ba, 0))),
                Err((Directory, CustodyViolation::Grant(OTHER.to_string()))),
            ),
        ];
        for (case, directory, file, expected) in rows {
            assert_eq!(
                trusted_file_custody(&directory, &file, OWN),
                expected,
                "{case}"
            );
        }
    }

    /// Astra review A8-02, the delete half: a file the read did not find is
    /// absent only when its directory is absent too or passes the file rule;
    /// a directory another account could delete from refuses, so a deleted
    /// pin file, snapshot or grant set is never taken for "none yet".
    #[test]
    fn an_absent_file_is_absent_only_beside_a_directory_in_custody_table() {
        let sy = LOCAL_SYSTEM_SID;
        let ba = BUILTIN_ADMINISTRATORS_SID;
        let inherited = |sid: &str| allow_flagged(sid, OICI | INHERITED_ACE);
        let dir = |owner: &str, extra: Option<DaclEntry>| {
            let mut entries = vec![inherited(OWN), inherited(sy)];
            entries.extend(extra);
            unprotected(owner, Some(entries))
        };
        // (case, the directory, expected)
        let rows: Vec<(&str, Option<ObjectSecurity>, Result<(), CustodyViolation>)> = vec![
            ("no directory either (no ssh\\ yet)", None, Ok(())),
            (
                "an inherited directory (saga's mesh\\, no grant set)",
                Some(dir(OWN, None)),
                Ok(()),
            ),
            ("an elevated proxd's directory", Some(dir(ba, None)), Ok(())),
            (
                "a directory granting another account (delete-child)",
                Some(dir(OWN, Some(allow_flagged(OTHER, 0)))),
                Err(CustodyViolation::Grant(OTHER.to_string())),
            ),
            (
                "a directory granting Administrators",
                Some(dir(OWN, Some(allow_flagged(ba, 0)))),
                Err(CustodyViolation::Grant(ba.to_string())),
            ),
            (
                "a directory another account owns",
                Some(dir(OTHER, None)),
                Err(CustodyViolation::Owner(OTHER.to_string())),
            ),
            (
                "a directory with a NULL DACL",
                Some(unprotected(OWN, None)),
                Err(CustodyViolation::NullDacl),
            ),
            (
                "no mesh\\ yet: the first existing directory is the state directory",
                Some(security(OWN, Some(vec![allow(OWN), allow(sy)]))),
                Ok(()),
            ),
            (
                "a redirect's parent deleted: its first existing ancestor grants Users",
                Some(unprotected(
                    OWN,
                    Some(vec![
                        inherited(OWN),
                        inherited(sy),
                        inherited(AUTHENTICATED_USERS),
                    ]),
                )),
                Err(CustodyViolation::Grant(AUTHENTICATED_USERS.to_string())),
            ),
        ];
        for (case, directory, expected) in rows {
            assert_eq!(
                absent_file_custody(directory.as_ref(), OWN),
                expected,
                "{case}"
            );
        }
    }

    /// Astra review A8-02, the polled read: the bytes reach the poller only
    /// on success; absent, unreadable and refused reads give none (the
    /// poller keeps its installed set); a refusal WARNs once per refused
    /// file, again for a replaced file or a different refusal, and a success
    /// or an absent file re-arms it. A real file supplies the stamp.
    #[test]
    fn a_polled_refusal_warns_once_per_refused_file_and_gives_no_bytes_table() {
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().join("grant-set.bin");
        std::fs::write(&path, b"one").unwrap();
        let refused = |found: &str| {
            io::Error::from(CustodyRefusal {
                path: path.clone(),
                found: found.to_string(),
                account: OWN.to_string(),
            })
        };
        let moved_in = "its DACL grants BUILTIN\\Administrators (S-1-5-32-544)";
        let mut latch = RefusalLatch::default();
        // (case, rewrite the file first, the read, bytes given, WARN found)
        type Row = (
            &'static str,
            Option<&'static [u8]>,
            io::Result<Vec<u8>>,
            Option<Vec<u8>>,
            Option<String>,
        );
        let rows: Vec<Row> = vec![
            (
                "first refusal: WARN, no bytes",
                None,
                Err(refused(moved_in)),
                None,
                Some(moved_in.to_string()),
            ),
            (
                "the same refusal of the same file: quiet",
                None,
                Err(refused(moved_in)),
                None,
                None,
            ),
            (
                "an unreadable file between: quiet, still latched",
                None,
                Err(io::Error::other("sharing violation")),
                None,
                None,
            ),
            (
                "still the same refused file: quiet",
                None,
                Err(refused(moved_in)),
                None,
                None,
            ),
            (
                "a NEW delivery refused the same way: WARN again",
                Some(b"a second, longer delivery"),
                Err(refused(moved_in)),
                None,
                Some(moved_in.to_string()),
            ),
            (
                "a different refusal: WARN",
                None,
                Err(refused("its DACL grants Everyone (S-1-1-0)")),
                None,
                Some("its DACL grants Everyone (S-1-1-0)".to_string()),
            ),
            (
                "a read in custody: the bytes, re-armed",
                None,
                Ok(b"set".to_vec()),
                Some(b"set".to_vec()),
                None,
            ),
            (
                "refused again after a good read: WARN",
                None,
                Err(refused("its DACL grants Everyone (S-1-1-0)")),
                None,
                Some("its DACL grants Everyone (S-1-1-0)".to_string()),
            ),
            (
                "absent: no bytes, quiet, re-armed",
                None,
                Err(io::Error::from(io::ErrorKind::NotFound)),
                None,
                None,
            ),
            (
                "refused after absent: WARN",
                None,
                Err(refused("its DACL grants Everyone (S-1-1-0)")),
                None,
                Some("its DACL grants Everyone (S-1-1-0)".to_string()),
            ),
        ];
        for (case, rewrite, read, bytes, warned) in rows {
            if let Some(contents) = rewrite {
                std::fs::write(&path, contents).unwrap();
            }
            let (given, warn) = latch.judge(read, file_stamp(&path));
            assert_eq!(given, bytes, "{case}");
            assert_eq!(warn.map(|r| r.found), warned, "{case}");
        }
    }

    /// Astra delta, the boot read's retry, on every lane: a read another
    /// process holds (a sharing violation) is tried again, up to
    /// `BOOT_READ_ATTEMPTS` reads in all, and its last failure returned;
    /// every other outcome returns at the first read that gives it.
    #[tokio::test]
    async fn a_held_boot_read_is_retried_a_bounded_number_of_times_table() {
        use std::collections::VecDeque;
        let held = || io::Error::from_raw_os_error(ERROR_SHARING_VIOLATION);
        let refusal = || {
            io::Error::from(CustodyRefusal {
                path: PathBuf::from("mesh/snapshot.bin"),
                found: "its DACL grants Everyone (S-1-1-0)".to_string(),
                account: OWN.to_string(),
            })
        };
        let bound = BOOT_READ_ATTEMPTS as usize;
        // (case, the reads in order, the outcome, the reads taken)
        type Row = (
            &'static str,
            Vec<io::Result<Vec<u8>>>,
            Result<Vec<u8>, &'static str>,
            usize,
        );
        let rows: Vec<Row> = vec![
            (
                "held twice, then read",
                vec![Err(held()), Err(held()), Ok(b"x".to_vec())],
                Ok(b"x".to_vec()),
                3,
            ),
            (
                "held through the last allowed read, then read",
                (0..bound - 1)
                    .map(|_| Err(held()))
                    .chain([Ok(b"x".to_vec())])
                    .collect(),
                Ok(b"x".to_vec()),
                bound,
            ),
            (
                "held past the bound",
                (0..bound + 3).map(|_| Err(held())).collect(),
                Err("held"),
                bound,
            ),
            (
                "absent",
                vec![Err(io::Error::from(io::ErrorKind::NotFound))],
                Err("absent"),
                1,
            ),
            (
                "absent once the hold lifts",
                vec![Err(held()), Err(io::Error::from(io::ErrorKind::NotFound))],
                Err("absent"),
                2,
            ),
            ("a custody refusal", vec![Err(refusal())], Err("refused"), 1),
            (
                "another failure",
                vec![Err(io::Error::other("the disk went away"))],
                Err("other"),
                1,
            ),
        ];
        for (case, reads, expected, taken) in rows {
            let mut reads: VecDeque<io::Result<Vec<u8>>> = reads.into();
            let mut count = 0;
            let got = retry_boot_read(
                || {
                    count += 1;
                    let read = reads.pop_front().expect("the script ran out");
                    async move { read }
                },
                |e| e.raw_os_error() == Some(ERROR_SHARING_VIOLATION),
                std::time::Duration::ZERO,
            )
            .await;
            let got = got.map_err(|e| {
                if e.raw_os_error() == Some(ERROR_SHARING_VIOLATION) {
                    "held"
                } else if e.kind() == io::ErrorKind::NotFound {
                    "absent"
                } else if custody_refusal(&e).is_some() {
                    "refused"
                } else {
                    "other"
                }
            });
            assert_eq!(got, expected, "{case}");
            assert_eq!(count, taken, "{case}: reads taken");
        }
        // The production test of a hold: Windows' os error 32 only.
        assert_eq!(is_sharing_violation(&held()), cfg!(windows));
        assert!(!is_sharing_violation(&io::Error::from(
            io::ErrorKind::NotFound
        )));
        assert!(
            BOOT_READ_RETRY_PAUSE * (BOOT_READ_ATTEMPTS - 1) <= std::time::Duration::from_secs(1)
        );
    }

    /// #676 round 1, on every lane: each boot attempt's read (the
    /// synchronous Win32 open, owner and DACL reads and read) runs on the
    /// blocking pool, never on the async runtime thread, and a failed
    /// blocking task is a failed read.
    #[test]
    fn each_boot_read_attempt_runs_on_the_blocking_pool() {
        let code: String = include_str!("dir_custody.rs")
            .replace("\r\n", "\n")
            .lines()
            .filter(|line| !line.trim_start().starts_with("//"))
            .map(|line| format!("{line}\n"))
            .collect();
        let body = code
            .split_once(concat!(
                "pub async fn read_trusted_file_and_dir_at_boot",
                "(path: &Path)"
            ))
            .expect("the boot reader")
            .1
            .split_once("\n}\n")
            .expect("the boot reader is unclosed")
            .0;
        let body = body.split_whitespace().collect::<Vec<_>>().join(" ");
        assert!(
            body.contains(concat!(
                "tokio::task::spawn_blocking(move || crate::read_trusted_file",
                "_and_dir(&path))"
            )),
            "{body}"
        );
        assert!(
            body.contains(".unwrap_or_else(|e| Err(io::Error::other(e)))"),
            "{body}"
        );
        assert_eq!(
            body.matches("read_trusted_file_and_dir(").count(),
            1,
            "the read happens only inside the blocking task: {body}"
        );
    }

    /// Astra pre-check, the Windows reader's glue, on every lane (its source
    /// is read, not compiled, here): an absent file is judged against the
    /// first existing directory above it, walking `ancestors()`, by
    /// [`absent_file_custody`].
    #[test]
    fn the_windows_reader_judges_an_absent_file_by_its_first_existing_ancestor() {
        let code: String = include_str!("file_acl.rs")
            .replace("\r\n", "\n")
            .lines()
            .filter(|line| !line.trim_start().starts_with("//"))
            .map(|line| format!("{line}\n"))
            .collect();
        let body = code
            .split_once(concat!(
                "fn read_in_custody",
                "(path: &Path, directory: bool)"
            ))
            .expect("the reader")
            .1
            .split_once("\n}\n")
            .expect("the reader is unclosed")
            .0;
        // Whitespace-blind: rustfmt decides where a long call wraps.
        let body = body.split_whitespace().collect::<Vec<_>>().join(" ");
        assert!(body.contains("for judged in dir.ancestors() {"), "{body}");
        assert!(
            body.contains("crate::absent_file_custody(Some(judged_read.security()), &account)"),
            "{body}"
        );
    }
}
