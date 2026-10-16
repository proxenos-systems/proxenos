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
//! (Windows), and `proxenos-store`'s `Store::open` is the one caller.

use std::fmt;

use crate::LOCAL_SYSTEM_SID;

/// `BUILTIN\Administrators`. Never admitted by [`state_custody`]; tolerated
/// only by [`state_dir_adoptable`], which then removes it.
pub const BUILTIN_ADMINISTRATORS_SID: &str = "S-1-5-32-544";

/// `CREATOR OWNER`: a placeholder an inheritable ACE names, replaced by the
/// creating account on each child. Tolerated only by [`state_dir_adoptable`].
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

/// One DACL entry as the custody rule reads it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DaclEntry {
    /// An access-allowed ACE (`ACCESS_ALLOWED_ACE_TYPE` or its callback
    /// variant) for `sid`. `principal` is how a refusal names it: `NAME (SID)`
    /// when the name resolves, the bare SID otherwise. Mask- and flag-blind,
    /// like the key-file check: ANY allow entry is a grant, inherit-only
    /// included (it is a grant to everything created beneath).
    Allow {
        /// The SID as `ConvertSidToStringSidW` writes it.
        sid: String,
        /// The SID for a message, with its account name when one resolves.
        principal: String,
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
    /// The owner for a message (`NAME (SID)` or the bare SID).
    pub owner: String,
    /// The DACL's entries in order; `None` is a NULL DACL (everyone, full
    /// control).
    pub dacl: Option<Vec<DaclEntry>>,
}

/// Which state object a check is about: the owner rule differs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StateObject {
    /// The state directory: its owner must be the daemon's account. proxd sets
    /// that owner itself when it creates or adopts the directory, and an owner
    /// of the directory holds `WRITE_DAC` on it whatever the DACL says (Unix's
    /// `chmod 0700` likewise fails on a directory another user owns).
    Directory,
    /// `state.db`: SQLite creates it, so its owner is the creating token's
    /// default owner, which for an elevated proxd is `BUILTIN\Administrators`
    /// and which proxd cannot choose. Its owner must be the daemon's account,
    /// `LocalSystem` or `BUILTIN\Administrators`; another account owning it is
    /// refused.
    Database,
}

/// Why a state object fails custody: the entry found, named for the message.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CustodyViolation {
    /// The DACL is NULL: everyone has full control.
    NullDacl,
    /// The object is owned by an account the rule does not admit.
    Owner(String),
    /// An allow entry names a principal other than the daemon's account and
    /// `LocalSystem`.
    Grant(String),
    /// An ACE type the reader cannot locate a SID in.
    UnrecognizedAce(u8),
}

impl fmt::Display for CustodyViolation {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NullDacl => f.write_str("it has a NULL DACL (everyone has full control)"),
            Self::Owner(owner) => write!(f, "it is owned by {owner}"),
            Self::Grant(principal) => write!(f, "its DACL grants {principal}"),
            Self::UnrecognizedAce(kind) => {
                write!(f, "its DACL holds an ACE of type {kind}, which is not read")
            }
        }
    }
}

/// The custody rule: `Ok` iff `security` is owned as `object` requires and
/// its DACL grants exactly `daemon_sid` and `LocalSystem` — every allow entry
/// names one of those two, deny entries are ignored, any other entry type and
/// a NULL DACL refuse. The first offending entry is returned. An EMPTY DACL
/// (no entries) grants no one and passes. Exact string comparison, as
/// [`crate::pipe_server_admitted`]: both sides come from
/// `ConvertSidToStringSidW`.
pub fn state_custody(
    security: &ObjectSecurity,
    daemon_sid: &str,
    object: StateObject,
) -> Result<(), CustodyViolation> {
    let owner_admitted = match object {
        StateObject::Directory => security.owner_sid == daemon_sid,
        StateObject::Database => [daemon_sid, LOCAL_SYSTEM_SID, BUILTIN_ADMINISTRATORS_SID]
            .contains(&security.owner_sid.as_str()),
    };
    if !owner_admitted {
        return Err(CustodyViolation::Owner(security.owner.clone()));
    }
    let Some(entries) = &security.dacl else {
        return Err(CustodyViolation::NullDacl);
    };
    for entry in entries {
        match entry {
            DaclEntry::Allow { sid, principal } => {
                if sid != daemon_sid && sid != LOCAL_SYSTEM_SID {
                    return Err(CustodyViolation::Grant(principal.clone()));
                }
            }
            DaclEntry::Deny => {}
            DaclEntry::Other(kind) => return Err(CustodyViolation::UnrecognizedAce(*kind)),
        }
    }
    Ok(())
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

#[cfg(test)]
mod tests {
    use super::*;

    const OWN: &str = "S-1-5-21-720390108-2935705586-3133287330-1000";
    const OTHER: &str = "S-1-5-21-720390108-2935705586-3133287330-1005";
    const AUTHENTICATED_USERS: &str = "S-1-5-11";
    const APP_CAPABILITY: &str = "S-1-15-3-1024-1065365936-1281604716-3511738428-1654721687";

    fn allow(sid: &str) -> DaclEntry {
        DaclEntry::Allow {
            sid: sid.to_string(),
            principal: format!("NAME ({sid})"),
        }
    }

    fn security(owner: &str, dacl: Option<Vec<DaclEntry>>) -> ObjectSecurity {
        ObjectSecurity {
            owner_sid: owner.to_string(),
            owner: format!("OWNER ({owner})"),
            dacl,
        }
    }

    /// The rule, both objects: exactly the daemon's account and `LocalSystem`
    /// are granted; `BUILTIN\Administrators`, a capability SID and every other
    /// principal refuse, named; the directory's owner must be the daemon's
    /// account, the store's may also be `LocalSystem` or Administrators.
    #[test]
    fn state_custody_admits_exactly_owner_and_system_table() {
        use StateObject::{Database, Directory};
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
                "the account alone",
                OWN,
                Some(vec![allow(OWN)]),
                Directory,
                Ok(()),
            ),
            (
                "an empty DACL grants no one",
                OWN,
                Some(vec![]),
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
                Err(CustodyViolation::Grant(format!("NAME ({ba})"))),
            ),
            (
                "a drive root's Authenticated Users",
                OWN,
                Some(vec![allow(OWN), allow(sy), allow(AUTHENTICATED_USERS)]),
                Directory,
                Err(CustodyViolation::Grant(format!(
                    "NAME ({AUTHENTICATED_USERS})"
                ))),
            ),
            (
                "a capability SID",
                OWN,
                Some(vec![allow(OWN), allow(APP_CAPABILITY)]),
                Directory,
                Err(CustodyViolation::Grant(format!("NAME ({APP_CAPABILITY})"))),
            ),
            (
                "another account",
                OWN,
                Some(vec![allow(OWN), allow(OTHER)]),
                Directory,
                Err(CustodyViolation::Grant(format!("NAME ({OTHER})"))),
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
                Err(CustodyViolation::Owner(format!("OWNER ({ba})"))),
            ),
            (
                "a directory owned by SYSTEM",
                sy,
                Some(vec![allow(OWN), allow(sy)]),
                Directory,
                Err(CustodyViolation::Owner(format!("OWNER ({sy})"))),
            ),
            (
                "a directory another account owns",
                OTHER,
                Some(vec![allow(OWN), allow(sy)]),
                Directory,
                Err(CustodyViolation::Owner(format!("OWNER ({OTHER})"))),
            ),
            (
                "the store, owned by the account",
                OWN,
                Some(vec![allow(OWN), allow(sy)]),
                Database,
                Ok(()),
            ),
            (
                "the store an elevated proxd created",
                ba,
                Some(vec![allow(OWN), allow(sy)]),
                Database,
                Ok(()),
            ),
            (
                "the store, owned by SYSTEM",
                sy,
                Some(vec![allow(OWN), allow(sy)]),
                Database,
                Ok(()),
            ),
            (
                "a store another account owns",
                OTHER,
                Some(vec![allow(OWN), allow(sy)]),
                Database,
                Err(CustodyViolation::Owner(format!("OWNER ({OTHER})"))),
            ),
            (
                "a store granting Administrators",
                ba,
                Some(vec![allow(OWN), allow(sy), allow(ba)]),
                Database,
                Err(CustodyViolation::Grant(format!("NAME ({ba})"))),
            ),
            (
                "a store with a NULL DACL",
                OWN,
                None,
                Database,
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
        assert_eq!(
            found,
            Err(CustodyViolation::Grant(format!("NAME ({lower})")))
        );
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
}
