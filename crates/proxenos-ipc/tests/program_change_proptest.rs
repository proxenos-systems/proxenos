// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! Property test for who can change what runs from a step of a program's path
//! (owed release-readiness/t9/156): for every owner and access list, exactly the
//! SIDs outside the admitted four that own the step or hold a counted right on
//! it are named. The table twin is `program_change_table.rs`.
//!
//! The case count is set in code (`PROPTEST_CASES` still takes precedence).

use std::collections::BTreeSet;

use proptest::prelude::*;
use proxenos_ipc::{
    BUILTIN_ADMINISTRATORS_SID, CustodyViolation, DaclEntry, LOCAL_SYSTEM_SID, ObjectSecurity,
    ProgramStep, others_who_can_change,
};

const CASES: u32 = 1024;
const TRUSTED_INSTALLER: &str = "S-1-5-80-956008885-3418522649-1831038044-1853292631-2271478464";

fn cfg() -> ProptestConfig {
    ProptestConfig {
        cases: CASES,
        ..ProptestConfig::default()
    }
}

/// A few accounts and the admitted SIDs, so that both turn up often.
fn sid() -> impl Strategy<Value = String> {
    prop_oneof![
        "S-1-5-21-[1-3]-100[0-3]",
        Just("S-1-1-0".to_string()),
        Just(LOCAL_SYSTEM_SID.to_string()),
        Just(BUILTIN_ADMINISTRATORS_SID.to_string()),
        Just(TRUSTED_INSTALLER.to_string()),
    ]
}

/// One right or a few, among all 32 bits.
fn mask() -> impl Strategy<Value = u32> {
    prop::collection::vec(0u32..32, 0..4)
        .prop_map(|bits| bits.into_iter().fold(0, |mask, bit| mask | 1 << bit))
}

fn step() -> impl Strategy<Value = (ProgramStep, u32)> {
    // Beside each step the rights that count there, written out.
    prop_oneof![
        Just((ProgramStep::Root, 0x500c_0040)),
        Just((ProgramStep::DirectoryAbove, 0x500d_0040)),
        Just((ProgramStep::Directory, 0x500d_0046)),
        Just((ProgramStep::Program, 0x500d_0106)),
    ]
}

proptest! {
    #![proptest_config(cfg())]

    #[test]
    fn exactly_the_others_with_a_counted_right_are_named(
        account in sid(),
        owner in sid(),
        entries in prop::collection::vec((sid(), any::<u8>(), mask()), 0..6),
        (step, counted) in step(),
    ) {
        let object = ObjectSecurity {
            owner_sid: owner.clone(),
            protected: false,
            dacl: Some(
                entries
                    .iter()
                    .map(|(sid, flags, mask)| DaclEntry::Allow {
                        sid: sid.clone(),
                        flags: *flags,
                        mask: *mask,
                    })
                    .collect(),
            ),
        };
        let admitted = [
            account.as_str(),
            LOCAL_SYSTEM_SID,
            BUILTIN_ADMINISTRATORS_SID,
            TRUSTED_INSTALLER,
        ];
        let expected: BTreeSet<(bool, &str)> = entries
            .iter()
            .filter(|(_, flags, mask)| flags & 0x08 == 0 && mask & counted != 0)
            .map(|(sid, ..)| (false, sid.as_str()))
            .chain([(true, owner.as_str())])
            .filter(|(_, sid)| !admitted.contains(sid))
            .collect();

        let found = others_who_can_change(&object, step, &account);
        let named: BTreeSet<(bool, &str)> = found
            .iter()
            .map(|other| match other {
                CustodyViolation::Owner(sid) => (true, sid.as_str()),
                CustodyViolation::Grant(sid) => (false, sid.as_str()),
                other => panic!("not generated: {other:?}"),
            })
            .collect();
        prop_assert_eq!(&named, &expected);
        prop_assert_eq!(found.len(), named.len(), "each once");
    }

    /// A new directory names whom the same entries would name on a directory or on
    /// the program, if each entry said something about the object that carries it.
    #[test]
    fn a_new_directory_names_whom_a_directory_or_a_program_would(
        account in sid(),
        owner in sid(),
        entries in prop::collection::vec(
            (prop_oneof![sid(), Just("S-1-3-0".to_string())], any::<u8>(), mask()),
            0..6,
        ),
    ) {
        let object = |entries: Vec<(String, u8, u32)>| ObjectSecurity {
            owner_sid: owner.clone(),
            protected: false,
            dacl: Some(
                entries
                    .into_iter()
                    .map(|(sid, flags, mask)| DaclEntry::Allow { sid, flags, mask })
                    .collect(),
            ),
        };
        let effective = object(
            entries
                .iter()
                .filter(|(sid, flags, _)| flags & 0x08 == 0 || sid != "S-1-3-0")
                .map(|(sid, flags, mask)| (sid.clone(), flags & !0x08, *mask))
                .collect(),
        );
        let names = |object: &ObjectSecurity, step| -> BTreeSet<String> {
            others_who_can_change(object, step, &account)
                .iter()
                .map(|other| format!("{other:?}"))
                .collect()
        };
        let mut expected = names(&effective, ProgramStep::Directory);
        expected.extend(names(&effective, ProgramStep::Program));
        prop_assert_eq!(names(&object(entries), ProgramStep::NewDirectory), expected);
    }
}
