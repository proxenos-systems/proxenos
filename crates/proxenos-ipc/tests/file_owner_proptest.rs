// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! Property tests for the trusted files' owner set (owed
//! release-readiness/t9/111), which the mesh key files share: an owner is
//! admitted exactly when it is the daemon's account, `LocalSystem` or
//! `BUILTIN\Administrators`, and the state files' rule
//! (`state_custody` on a `StateObject::File`) agrees with it for every
//! owner. The table twin is `file_owner_table.rs`.
//! The Win32 owner read that feeds the rule on Windows is not observed here.
//!
//! The case count is set in code (`PROPTEST_CASES` still takes precedence).

use proptest::prelude::*;
use proxenos_ipc::{
    BUILTIN_ADMINISTRATORS_SID, DaclEntry, LOCAL_SYSTEM_SID, ObjectSecurity, StateObject,
    file_owner_admitted, state_custody,
};

const CASES: u32 = 1024;

fn cfg() -> ProptestConfig {
    ProptestConfig {
        cases: CASES,
        ..ProptestConfig::default()
    }
}

/// SID-shaped strings, plus the three admitted SIDs often enough to matter.
fn sid() -> impl Strategy<Value = String> {
    prop_oneof![
        "S-1-5(-[0-9]{1,10}){1,5}",
        Just(LOCAL_SYSTEM_SID.to_string()),
        Just(BUILTIN_ADMINISTRATORS_SID.to_string()),
    ]
}

proptest! {
    #![proptest_config(cfg())]

    #[test]
    fn an_owner_is_admitted_exactly_when_it_is_the_account_system_or_administrators(
        owner in sid(),
        daemon in sid(),
        same in any::<bool>(),
    ) {
        // Half the cases make the owner the daemon's own account, which two
        // independent draws almost never do outside the two well-known SIDs.
        let owner = if same { daemon.clone() } else { owner };
        let expected = owner == daemon
            || owner == LOCAL_SYSTEM_SID
            || owner == BUILTIN_ADMINISTRATORS_SID;
        prop_assert_eq!(file_owner_admitted(&owner, &daemon), expected);
    }

    #[test]
    fn the_state_files_rule_agrees_with_the_owner_set(
        owner in sid(),
        daemon in sid(),
        same in any::<bool>(),
    ) {
        let owner = if same { daemon.clone() } else { owner };
        let file = ObjectSecurity {
            owner_sid: owner.clone(),
            protected: false,
            dacl: Some(vec![DaclEntry::Allow { sid: daemon.clone(), flags: 0, mask: 0x001f_01ff }]),
        };
        prop_assert_eq!(
            state_custody(&file, &daemon, StateObject::File).is_ok(),
            file_owner_admitted(&owner, &daemon)
        );
    }
}
