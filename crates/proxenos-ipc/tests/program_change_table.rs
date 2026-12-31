// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! Table twin of `program_change_proptest.rs` (owed release-readiness/t9/156):
//! who, besides the account itself and Windows, can change what runs from one
//! step of a program's path. The rights are written out here, not taken from the
//! crate, so a wrong constant there does not agree with itself.
//!
//! The Win32 read that feeds the rule is Windows-only and not observed here.

use proxenos_ipc::ProgramStep::{self, Directory, DirectoryAbove, NewDirectory, Program, Root};
use proxenos_ipc::{
    BUILTIN_ADMINISTRATORS_SID, CustodyViolation, DaclEntry, LOCAL_SYSTEM_SID, ObjectSecurity,
    others_who_can_change,
};

const OWN: &str = "S-1-5-21-720390108-2935705586-3133287330-1000";
const OTHER: &str = "S-1-5-21-720390108-2935705586-3133287330-1005";
const AUTHENTICATED_USERS: &str = "S-1-5-11";
const USERS: &str = "S-1-5-32-545";
const TRUSTED_INSTALLER: &str = "S-1-5-80-956008885-3418522649-1831038044-1853292631-2271478464";

const FULL: u32 = 0x001f_01ff;
const MODIFY: u32 = 0x0013_01bf;
const READ_AND_EXECUTE: u32 = 0x0012_00a9;
const INHERIT_ONLY: u8 = 0x08;

fn allow(sid: &str, flags: u8, mask: u32) -> DaclEntry {
    DaclEntry::Allow {
        sid: sid.to_string(),
        flags,
        mask,
    }
}

fn owned_by(owner: &str, dacl: Option<Vec<DaclEntry>>) -> ObjectSecurity {
    ObjectSecurity {
        owner_sid: owner.to_string(),
        protected: false,
        dacl,
    }
}

/// Which single rights count at which step. Each right is given to another
/// account alone, so a right that is dropped from the rule shows by name.
#[test]
fn each_right_counts_at_the_steps_where_it_changes_what_runs_table() {
    // (right, mask, root, directory above, directory, program)
    let cases: &[(&str, u32, bool, bool, bool, bool)] = &[
        ("write data / add file", 0x0002, false, false, true, true),
        (
            "append data / add subdirectory",
            0x0004,
            false,
            false,
            true,
            true,
        ),
        ("delete child", 0x0040, true, true, true, false),
        ("delete", 0x0001_0000, false, true, true, true),
        ("write DAC", 0x0004_0000, true, true, true, true),
        ("write owner", 0x0008_0000, true, true, true, true),
        ("generic all", 0x1000_0000, true, true, true, true),
        ("generic write", 0x4000_0000, true, true, true, true),
        ("read data / list", 0x0001, false, false, false, false),
        (
            "read extended attributes",
            0x0008,
            false,
            false,
            false,
            false,
        ),
        (
            "write extended attributes",
            0x0010,
            false,
            false,
            false,
            false,
        ),
        ("execute / traverse", 0x0020, false, false, false, false),
        ("read attributes", 0x0080, false, false, false, false),
        ("write attributes", 0x0100, false, false, false, true),
        ("read control", 0x0002_0000, false, false, false, false),
        ("synchronize", 0x0010_0000, false, false, false, false),
        ("generic execute", 0x2000_0000, false, false, false, false),
        ("generic read", 0x8000_0000, false, false, false, false),
        ("no right at all", 0, false, false, false, false),
    ];
    for (right, mask, root, above, directory, program) in cases {
        for (step, counts) in [
            (Root, root),
            (DirectoryAbove, above),
            (Directory, directory),
            (Program, program),
        ] {
            let object = owned_by(OWN, Some(vec![allow(OTHER, 0, *mask)]));
            let expected: &[CustodyViolation] = if *counts {
                &[CustodyViolation::Grant(OTHER.into())]
            } else {
                &[]
            };
            assert_eq!(
                others_who_can_change(&object, step, OWN),
                expected,
                "{right} at {step:?}"
            );
        }
    }
}

/// Who may hold every right, as the owner and by an entry: the account, Windows
/// and its administrators.
#[test]
fn the_account_and_windows_own_may_change_a_step_and_nobody_else_table() {
    let cases: &[(&str, &str, bool)] = &[
        ("the account", OWN, true),
        ("LocalSystem", LOCAL_SYSTEM_SID, true),
        ("Administrators", BUILTIN_ADMINISTRATORS_SID, true),
        ("TrustedInstaller", TRUSTED_INSTALLER, true),
        ("another account", OTHER, false),
        ("Everyone", "S-1-1-0", false),
        ("Authenticated Users", AUTHENTICATED_USERS, false),
        ("Users", USERS, false),
        ("another service", "S-1-5-80-1-2-3-4-5", false),
        ("the account's SID with a suffix", &format!("{OWN}0"), false),
    ];
    for (case, sid, admitted) in cases {
        for step in [Root, DirectoryAbove, Directory, Program] {
            let granted = owned_by(OWN, Some(vec![allow(sid, 0, FULL)]));
            let owned = owned_by(sid, Some(vec![]));
            let (grant, owner): (Vec<_>, Vec<_>) = if *admitted {
                (vec![], vec![])
            } else {
                (
                    vec![CustodyViolation::Grant((*sid).into())],
                    vec![CustodyViolation::Owner((*sid).into())],
                )
            };
            assert_eq!(
                others_who_can_change(&granted, step, OWN),
                grant,
                "{case}, an entry, {step:?}"
            );
            assert_eq!(
                others_who_can_change(&owned, step, OWN),
                owner,
                "{case}, the owner, {step:?}"
            );
        }
    }
}

/// The access lists as a whole.
#[test]
fn others_who_can_change_reads_the_whole_list_table() {
    // A drive's root in which others may create a folder, and may then change
    // what is in it.
    let root = vec![
        allow(BUILTIN_ADMINISTRATORS_SID, 0x03, FULL),
        allow(LOCAL_SYSTEM_SID, 0x03, FULL),
        allow(USERS, 0x03, READ_AND_EXECUTE),
        allow(AUTHENTICATED_USERS, 0x03 | INHERIT_ONLY, MODIFY),
        allow(AUTHENTICATED_USERS, 0, 0x0004),
    ];
    let grant = |sid: &str| CustodyViolation::Grant(sid.to_string());
    type Row = (
        &'static str,
        ProgramStep,
        ObjectSecurity,
        Vec<CustodyViolation>,
    );
    let cases: Vec<Row> = vec![
        (
            "a drive's root above the program's directory",
            Root,
            owned_by(TRUSTED_INSTALLER, Some(root.clone())),
            vec![],
        ),
        (
            "a root that others may also delete, which Windows does not do",
            Root,
            owned_by(
                TRUSTED_INSTALLER,
                Some(vec![allow(AUTHENTICATED_USERS, 0, MODIFY)]),
            ),
            vec![],
        ),
        (
            "the same root holding the program itself",
            Directory,
            owned_by(TRUSTED_INSTALLER, Some(root)),
            vec![grant(AUTHENTICATED_USERS)],
        ),
        (
            "a folder made in the root, which inherited the entry",
            DirectoryAbove,
            owned_by(OWN, Some(vec![allow(AUTHENTICATED_USERS, 0x13, MODIFY)])),
            vec![grant(AUTHENTICATED_USERS)],
        ),
        (
            "an app's entry on a user's folder: pass through and wait",
            DirectoryAbove,
            owned_by(
                OWN,
                Some(vec![allow("S-1-15-3-1024-1-2-3-4", 0, 0x0010_0020)]),
            ),
            vec![],
        ),
        (
            "an inherit-only entry",
            Directory,
            owned_by(OWN, Some(vec![allow(OTHER, 0x03 | INHERIT_ONLY, FULL)])),
            vec![],
        ),
        (
            "a deny entry before the grant it takes back",
            Program,
            owned_by(OWN, Some(vec![DaclEntry::Deny, allow(OTHER, 0, FULL)])),
            vec![grant(OTHER)],
        ),
        (
            "an empty list grants no one",
            Program,
            owned_by(OWN, Some(vec![])),
            vec![],
        ),
        (
            "no list at all",
            Program,
            owned_by(OWN, None),
            vec![CustodyViolation::NullDacl],
        ),
        (
            "an entry of a type that is not read",
            Program,
            owned_by(OWN, Some(vec![DaclEntry::Other(5)])),
            vec![CustodyViolation::UnrecognizedAce(5)],
        ),
        (
            "everyone found is named, each once",
            Program,
            owned_by(
                OTHER,
                Some(vec![
                    allow(USERS, 0, FULL),
                    allow(OWN, 0, FULL),
                    allow(AUTHENTICATED_USERS, 0, MODIFY),
                    allow(USERS, 0x10, MODIFY),
                ]),
            ),
            vec![
                CustodyViolation::Owner(OTHER.into()),
                grant(USERS),
                grant(AUTHENTICATED_USERS),
            ],
        ),
    ];
    for (case, step, object, expected) in cases {
        assert_eq!(
            others_who_can_change(&object, step, OWN),
            expected,
            "{case}"
        );
    }
}

/// A directory just made for a program: what counts on a directory or on the
/// program counts, also in an entry that only what is made in it inherits.
#[test]
fn a_new_directory_answers_for_the_program_too_table() {
    const CREATOR_OWNER: &str = "S-1-3-0";
    const APP_PACKAGES: &str = "S-1-15-2-1";
    const FILES: u8 = 0x01;
    const FOLDERS: u8 = 0x02;
    const ONE_LEVEL: u8 = 0x04;
    const INHERITED: u8 = 0x10;
    const ALL: u32 = 0x1000_0000;
    const READ_AND_RUN: u32 = 0xa000_0000;
    const INSTALL: &str = BUILTIN_ADMINISTRATORS_SID;
    let grant = |sid: &str| CustodyViolation::Grant(sid.to_string());

    for flags in [
        0,
        FILES | FOLDERS,
        INHERIT_ONLY | FILES,
        INHERIT_ONLY | FOLDERS,
        INHERIT_ONLY | FILES | FOLDERS,
        INHERIT_ONLY | FILES | ONE_LEVEL | INHERITED,
    ] {
        for bit in 0..32 {
            let mask = 1 << bit;
            let object = owned_by(INSTALL, Some(vec![allow(OTHER, flags, mask)]));
            // Both steps' rights in the first table, together.
            let expected = if mask & 0x500d_0146 != 0 {
                vec![grant(OTHER)]
            } else {
                vec![]
            };
            assert_eq!(
                others_who_can_change(&object, NewDirectory, INSTALL),
                expected,
                "{mask:#x}, flags {flags:#x}"
            );
        }
    }

    // What a new folder in Program Files gets from Windows' own list there, when
    // `owner` makes it.
    let in_program_files = |owner: &str| {
        let for_all = INHERITED | FILES | FOLDERS | INHERIT_ONLY;
        let mut entries = vec![
            allow(TRUSTED_INSTALLER, INHERITED, FULL),
            allow(TRUSTED_INSTALLER, INHERITED | FOLDERS | INHERIT_ONLY, ALL),
            allow(owner, INHERITED, FULL),
            allow(CREATOR_OWNER, for_all, ALL),
        ];
        for sid in [LOCAL_SYSTEM_SID, BUILTIN_ADMINISTRATORS_SID] {
            entries.push(allow(sid, INHERITED, FULL));
            entries.push(allow(sid, for_all, ALL));
        }
        for sid in [USERS, APP_PACKAGES] {
            entries.push(allow(sid, INHERITED, READ_AND_EXECUTE));
            entries.push(allow(sid, for_all, READ_AND_RUN));
        }
        owned_by(owner, Some(entries))
    };
    let cases = [
        (
            "Program Files, made by Administrators",
            in_program_files(INSTALL),
            vec![],
        ),
        (
            "Program Files, made by the person's own account",
            in_program_files(OWN),
            vec![CustodyViolation::Owner(OWN.into()), grant(OWN)],
        ),
        (
            "CREATOR OWNER in an entry for the folder itself",
            owned_by(INSTALL, Some(vec![allow(CREATOR_OWNER, FILES, FULL)])),
            vec![grant(CREATOR_OWNER)],
        ),
    ];
    for (case, object, expected) in cases {
        assert_eq!(
            others_who_can_change(&object, NewDirectory, INSTALL),
            expected,
            "{case}"
        );
    }
}
