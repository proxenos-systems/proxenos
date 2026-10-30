// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! Property twin of `diff_table.rs` (release-readiness T13). Three
//! properties of [`proxenos_recipes::diff`]:
//! 1. **Member texts are one-to-one:** distinct component lists give distinct
//!    texts, whatever the components hold (`:` and `;` included), and two
//!    distinct destination or mount records never share one — a collision
//!    would empty `added` and hide a change.
//! 2. **Set fields record exactly the set differences:** `added` is the new
//!    member texts less the old, `removed` the old less the new, against an
//!    independent formatter.
//! 3. **A set field is named iff its list changed.**

use proptest::prelude::*;
use proxenos_capabilities::{AllowedDestination, DnsHostPattern, Protocol};
use proxenos_recipes::diff::{diff, member};
use proxenos_recipes::{HarnessRecipe, MountRole, RecipeMount, claude_code_broker_recipe};
use std::collections::BTreeSet;
use std::path::PathBuf;

const CASES: u32 = 512;

fn component() -> impl Strategy<Value = String> {
    // Small alphabet with the separator characters, so collisions would be
    // likely if the encoding were not one-to-one.
    proptest::string::string_regex("[a1:;]{0,4}").unwrap()
}

fn destination() -> impl Strategy<Value = AllowedDestination> {
    (
        any::<bool>(),
        prop::sample::select(vec!["a.com", "b.com", "a.com;1", "x"]),
        prop::collection::vec(prop::sample::select(vec![22u16, 80, 443, 4431]), 0..3),
        prop::collection::vec(
            prop::sample::select(vec![
                Protocol::Https,
                Protocol::Http,
                Protocol::Ssh,
                Protocol::Tcp,
            ]),
            1..3,
        ),
        any::<bool>(),
    )
        .prop_map(
            |(glob, host, ports, protocols, private)| AllowedDestination {
                host_pattern: if glob {
                    DnsHostPattern::SubdomainGlob(host.into())
                } else {
                    DnsHostPattern::Exact(host.into())
                },
                ports,
                protocols,
                allow_private_addresses: private,
            },
        )
}

fn mount() -> impl Strategy<Value = RecipeMount> {
    (
        any::<bool>(),
        prop::sample::select(vec!["/a", "/b", "/a;rw", "/c:1"]),
        any::<bool>(),
    )
        .prop_map(|(harness, path, rw)| RecipeMount {
            role: if harness {
                MountRole::Harness
            } else {
                MountRole::Workspace
            },
            guest_path: PathBuf::from(path),
            read_write: rw,
        })
}

/// The member text, written from the documented encoding rather than the
/// module's own formatter.
fn mount_member(m: &RecipeMount) -> String {
    let role = match m.role {
        MountRole::Harness => "harness",
        _ => "workspace",
    };
    member(&[
        role,
        m.guest_path.to_str().unwrap(),
        if m.read_write { "rw" } else { "ro" },
    ])
}

fn with_mounts(mounts: Vec<RecipeMount>) -> HarnessRecipe {
    HarnessRecipe {
        mount_spec: mounts,
        ..claude_code_broker_recipe()
    }
}

fn with_destinations(dests: Vec<AllowedDestination>) -> HarnessRecipe {
    let mut r = claude_code_broker_recipe();
    r.network_policy.allowed_destinations = dests;
    r
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(CASES))]

    #[test]
    fn member_is_one_to_one(
        a in prop::collection::vec(component(), 0..4),
        b in prop::collection::vec(component(), 0..4),
    ) {
        let ra: Vec<&str> = a.iter().map(String::as_str).collect();
        let rb: Vec<&str> = b.iter().map(String::as_str).collect();
        prop_assert_eq!(a == b, member(&ra) == member(&rb));
    }

    #[test]
    fn distinct_destinations_never_share_a_text(a in destination(), b in destination()) {
        let d = diff(&with_destinations(vec![a.clone()]), &with_destinations(vec![b.clone()]));
        if a == b {
            prop_assert!(d.changed_fields.is_empty());
        } else {
            prop_assert_eq!(&d.changed_fields, &vec!["network_policy.allowed_destinations"]);
            prop_assert_eq!(d.changes[0].added.len(), 1);
            prop_assert_eq!(d.changes[0].removed.len(), 1);
        }
    }

    #[test]
    fn mount_changes_are_exactly_the_set_differences(
        old in prop::collection::vec(mount(), 0..5),
        new in prop::collection::vec(mount(), 0..5),
    ) {
        let d = diff(&with_mounts(old.clone()), &with_mounts(new.clone()));
        let texts = |ms: &[RecipeMount]| -> BTreeSet<String> {
            ms.iter().map(mount_member).collect()
        };
        let (old_t, new_t) = (texts(&old), texts(&new));
        if old == new {
            prop_assert!(d.changed_fields.is_empty());
            prop_assert!(d.changes.is_empty());
        } else {
            prop_assert_eq!(&d.changed_fields, &vec!["mount_spec"]);
            let added: Vec<String> = new_t.difference(&old_t).cloned().collect();
            let removed: Vec<String> = old_t.difference(&new_t).cloned().collect();
            prop_assert_eq!(&d.changes[0].added, &added);
            prop_assert_eq!(&d.changes[0].removed, &removed);
        }
    }
}
