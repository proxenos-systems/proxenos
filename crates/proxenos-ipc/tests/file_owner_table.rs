// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! Table twin of `file_owner_proptest.rs` (owed release-readiness/t9/111):
//! the trusted files' owner set, which the mesh key files share.

use proxenos_ipc::{
    BUILTIN_ADMINISTRATORS_SID, DaclEntry, LOCAL_SYSTEM_SID, ObjectSecurity, StateObject,
    file_owner_admitted, state_custody,
};

const OWN: &str = "S-1-5-21-720390108-2935705586-3133287330-1000";
const OTHER: &str = "S-1-5-21-720390108-2935705586-3133287330-1005";
const AUTHENTICATED_USERS: &str = "S-1-5-11";
const APP_CAPABILITY: &str = "S-1-15-3-1024-1065365936-1281604716-3511738428-1654721687";

/// A protected DACL granting only `sid`, with no inheritance flags.
fn security(owner: &str, sid: &str) -> ObjectSecurity {
    ObjectSecurity {
        owner_sid: owner.to_string(),
        protected: true,
        dacl: Some(vec![DaclEntry::Allow {
            sid: sid.to_string(),
            flags: 0,
            mask: 0x001f_01ff, // FILE_ALL_ACCESS
        }]),
    }
}

/// The trusted files' owner set (owed release-readiness/t9/111), which
/// the mesh key files share through `file_acl::file_owner_refused`:
/// the daemon's account, `LocalSystem` and `BUILTIN\Administrators`
/// own a file; another account, a group and a capability SID do not. The
/// Win32 owner read that feeds it is Windows-only and not observed here.
#[test]
fn file_owner_admitted_is_exactly_the_account_system_and_administrators_table() {
    let cases: &[(&str, &str, bool)] = &[
        ("the daemon's account", OWN, true),
        ("LocalSystem", LOCAL_SYSTEM_SID, true),
        ("BUILTIN\\Administrators", BUILTIN_ADMINISTRATORS_SID, true),
        ("another account", OTHER, false),
        ("a group (Authenticated Users)", AUTHENTICATED_USERS, false),
        ("BUILTIN\\Users", "S-1-5-32-545", false),
        ("a capability SID", APP_CAPABILITY, false),
        ("the empty string", "", false),
        (
            "the account's SID with a suffix",
            "S-1-5-21-720390108-2935705586-3133287330-10000",
            false,
        ),
    ];
    for (case, owner, admitted) in cases {
        assert_eq!(file_owner_admitted(owner, OWN), *admitted, "{case}");
        // The state files' rule is the same set: a file granting only the
        // daemon's account passes exactly when its owner is admitted.
        let file = security(owner, OWN);
        assert_eq!(
            state_custody(&file, OWN, StateObject::File).is_ok(),
            *admitted,
            "{case}: the state files' rule agrees"
        );
    }
}
