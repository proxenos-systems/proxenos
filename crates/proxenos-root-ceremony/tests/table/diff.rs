// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! The membership and relay diff: `CeremonyTests`' `DiffTable`, row by row.
//! The capability keys here are the fill repeated (iOS derives a real
//! Ed25519 point from it, which only signing needs).

use std::collections::BTreeMap;

use proxenos_root_ceremony::{
    Baseline, CapabilityKeyChange, ExistingMember, KeyChange, Member, MembershipDiff, NewMember,
    PriorBearer, Relay, StoredRelay, Tombstone,
};

use crate::decode::fixture_uuid;

fn cap(fill: &str) -> String {
    fill.to_lowercase().repeat(32)
}

/// `member`: the capability fill defaults to `c` plus the endpoint fill's
/// last character, as in iOS.
fn member(mnemonic: &str, fill: &str, cap_fill: Option<&str>) -> Member {
    let default = format!("c{}", fill.chars().last().unwrap());
    Member::new(
        &fixture_uuid(mnemonic),
        &fill.repeat(32),
        Some(&cap(cap_fill.unwrap_or(&default))),
    )
}

fn legacy_member(name: &str, fill: &str, cap_fill: &str) -> Member {
    Member::new(name, &fill.repeat(32), Some(&cap(cap_fill)))
}

fn existing(mnemonic: &str, fill: &str, cap_fill: Option<&str>) -> ExistingMember {
    let default = format!("c{}", fill.chars().last().unwrap());
    ExistingMember::new(
        &fixture_uuid(mnemonic),
        &fill.repeat(32),
        Some(&cap(cap_fill.unwrap_or(&default))),
    )
}

fn new_member(fill: &str, petname: Option<&str>) -> NewMember {
    let default = format!("c{}", fill.chars().last().unwrap());
    NewMember::new(&fill.repeat(32), Some(&cap(&default)), petname)
}

fn relay(name: &str, url: Option<&str>, region: Option<&str>) -> Relay {
    Relay {
        name: name.to_owned(),
        url: url.map_or_else(
            || format!("https://{name}.relay.example.com"),
            str::to_owned,
        ),
        region: region.map(str::to_owned),
    }
}

fn record(
    members: Vec<Member>,
    petnames: Option<BTreeMap<String, String>>,
    tombstones: Option<Vec<Tombstone>>,
    relays: Option<Vec<Relay>>,
) -> Baseline {
    Baseline {
        last_signed_epoch: 1,
        members,
        signed_request_digests: BTreeMap::new(),
        relays: relays.map(|r| r.iter().map(StoredRelay::from).collect()),
        petnames,
        tombstones,
        grants: None,
        known_user_ids: None,
    }
}

#[test]
fn a_mixed_diff() {
    let base = record(
        vec![
            member("keep", "11", None),
            member("drop", "22", None),
            member("rekey", "33", None),
        ],
        None,
        None,
        Some(vec![]),
    );
    let diff = MembershipDiff::compute(
        Some(&base),
        &[existing("keep", "11", None), existing("rekey", "44", None)],
        &[new_member("55", Some("fresh"))],
        &[],
    );
    assert_eq!(diff.new_members.len(), 1);
    assert_eq!(
        diff.new_members[0].proposed_petname.as_deref(),
        Some("fresh")
    );
    assert_eq!(diff.new_members[0].continuity_of_uuid, None);
    assert_eq!(diff.removed, [member("drop", "22", None)]);
    assert_eq!(diff.unchanged, [member("keep", "11", None)]);
    assert_eq!(
        diff.key_changed,
        [KeyChange {
            uuid: fixture_uuid("rekey"),
            old_endpoint_id_hex: "33".repeat(32),
            new_endpoint_id_hex: "44".repeat(32),
        }]
    );
    assert_eq!(
        diff.capability_key_changed,
        [CapabilityKeyChange {
            uuid: fixture_uuid("rekey"),
            old_capability_pubkey_hex: Some(cap("c3")),
            new_capability_pubkey_hex: cap("c4"),
        }]
    );
    assert!(diff.has_changes());
}

#[test]
fn an_empty_baseline_shows_all_new() {
    let base = record(vec![], None, None, Some(vec![]));
    let diff = MembershipDiff::compute(
        Some(&base),
        &[],
        &[new_member("11", None), new_member("22", None)],
        &[],
    );
    assert_eq!(diff.new_members.len(), 2);
    assert!(
        diff.new_members
            .iter()
            .all(|row| row.continuity_of_uuid.is_none())
    );
    assert!(diff.removed.is_empty() && diff.unchanged.is_empty() && diff.key_changed.is_empty());
    assert!(diff.capability_key_changed.is_empty());
    // No baseline at all reads the same.
    assert_eq!(
        MembershipDiff::compute(
            None,
            &[],
            &[new_member("11", None), new_member("22", None)],
            &[]
        ),
        diff
    );
}

#[test]
fn identical_membership_has_no_changes() {
    let base = record(
        vec![member("dev-b", "22", None), member("dev-a", "11", None)],
        None,
        None,
        Some(vec![]),
    );
    let diff = MembershipDiff::compute(
        Some(&base),
        &[existing("dev-a", "11", None), existing("dev-b", "22", None)],
        &[],
        &[],
    );
    assert!(!diff.has_changes());
    assert_eq!(
        diff.unchanged,
        [member("dev-a", "11", None), member("dev-b", "22", None)]
    );
}

#[test]
fn hex_case_does_not_fake_a_key_change() {
    let base = record(vec![member("dev-a", "aa", None)], None, None, Some(vec![]));
    let diff = MembershipDiff::compute(Some(&base), &[existing("dev-a", "AA", None)], &[], &[]);
    assert!(!diff.has_changes());
    assert_eq!(diff.unchanged.len(), 1);
}

#[test]
fn a_capability_addition_is_its_own_row() {
    let base = record(
        vec![Member::new(&fixture_uuid("dev-a"), &"11".repeat(32), None)],
        None,
        None,
        Some(vec![]),
    );
    let diff = MembershipDiff::compute(Some(&base), &[existing("dev-a", "11", None)], &[], &[]);
    assert!(diff.removed.is_empty() && diff.key_changed.is_empty() && diff.unchanged.is_empty());
    assert_eq!(diff.capability_key_changed.len(), 1);
    assert!(
        diff.capability_key_changed
            .iter()
            .all(CapabilityKeyChange::is_addition)
    );
    assert!(diff.has_changes());
}

#[test]
fn a_capability_rotation_is_a_change_not_an_addition() {
    let base = record(
        vec![member("dev-a", "11", Some("d1"))],
        None,
        None,
        Some(vec![]),
    );
    let diff = MembershipDiff::compute(
        Some(&base),
        &[existing("dev-a", "11", Some("d2"))],
        &[],
        &[],
    );
    assert_eq!(
        diff.capability_key_changed,
        [CapabilityKeyChange {
            uuid: fixture_uuid("dev-a"),
            old_capability_pubkey_hex: Some(cap("d1")),
            new_capability_pubkey_hex: cap("d2"),
        }]
    );
    assert!(!diff.capability_key_changed[0].is_addition());
    assert!(diff.unchanged.is_empty() && diff.key_changed.is_empty());
}

#[test]
fn both_keys_changed_appears_in_both_lists() {
    let base = record(
        vec![member("dev-a", "11", Some("d1"))],
        None,
        None,
        Some(vec![]),
    );
    let diff = MembershipDiff::compute(
        Some(&base),
        &[existing("dev-a", "22", Some("d2"))],
        &[],
        &[],
    );
    assert_eq!(diff.key_changed.len(), 1);
    assert_eq!(diff.capability_key_changed.len(), 1);
    assert!(diff.new_members.is_empty() && diff.removed.is_empty() && diff.unchanged.is_empty());
}

/// A dropped key is a preflight refusal, never a diff row.
#[test]
fn a_dropped_key_is_no_row() {
    let base = record(vec![member("dev-a", "11", None)], None, None, Some(vec![]));
    let keyless = ExistingMember::new(&fixture_uuid("dev-a"), &"11".repeat(32), None);
    let diff = MembershipDiff::compute(Some(&base), &[keyless], &[], &[]);
    assert!(diff.capability_key_changed.is_empty());
    assert_eq!(diff.unchanged.len(), 1);
}

#[test]
fn key_continuity_marks_reenrollments_and_foreign_keys() {
    let base = record(
        vec![
            legacy_member("mac", "11", "c1"),
            legacy_member("odin", "22", "c2"),
        ],
        None,
        None,
        Some(vec![]),
    );
    let diff = MembershipDiff::compute(
        Some(&base),
        &[],
        &[
            new_member("11", Some("mac")),
            new_member("22", Some("odin")),
            new_member("99", Some("sneaky")),
        ],
        &[],
    );
    assert_eq!(diff.removed.len(), 2);
    assert_eq!(
        diff.new_members[0].continuity_of_uuid.as_deref(),
        Some("mac")
    );
    assert_eq!(
        diff.new_members[1].continuity_of_uuid.as_deref(),
        Some("odin")
    );
    assert_eq!(diff.new_members[2].continuity_of_uuid, None);
    assert!(
        diff.new_members
            .iter()
            .all(|row| row.petname_collision.is_none())
    );
}

#[test]
fn a_petname_collision_names_the_prior_bearer_only() {
    let base = record(
        vec![member("dev-a", "11", None)],
        Some(BTreeMap::from([(fixture_uuid("dev-a"), "odin".to_owned())])),
        Some(vec![Tombstone {
            uuid: fixture_uuid("dev-t"),
            last_petname: Some("frigg".to_owned()),
        }]),
        Some(vec![]),
    );
    let diff = MembershipDiff::compute(
        Some(&base),
        &[existing("dev-a", "11", None)],
        &[
            new_member("22", Some("odin")),
            new_member("33", Some("frigg")),
            new_member("44", Some("odin-old")),
            new_member("55", None),
        ],
        &[],
    );
    assert_eq!(
        diff.new_members[0].petname_collision,
        Some(PriorBearer {
            petname: "odin".to_owned(),
            uuid: fixture_uuid("dev-a"),
            is_tombstone: false
        })
    );
    assert_eq!(
        diff.new_members[1].petname_collision,
        Some(PriorBearer {
            petname: "frigg".to_owned(),
            uuid: fixture_uuid("dev-t"),
            is_tombstone: true
        })
    );
    assert_eq!(diff.new_members[2].petname_collision, None);
    assert_eq!(diff.new_members[3].petname_collision, None);
}

/// Swift names the first match in its dictionary's hash order; this crate
/// names the lowest uuid.
#[test]
fn a_petname_two_members_bear_names_the_lowest_uuid() {
    let base = record(
        vec![member("dev-b", "11", None), member("dev-a", "33", None)],
        Some(BTreeMap::from([
            (fixture_uuid("dev-b"), "odin".to_owned()),
            (fixture_uuid("dev-a"), "odin".to_owned()),
        ])),
        None,
        Some(vec![]),
    );
    let diff = MembershipDiff::compute(
        Some(&base),
        &[existing("dev-b", "11", None), existing("dev-a", "33", None)],
        &[new_member("22", Some("odin"))],
        &[],
    );
    assert_eq!(
        diff.new_members[0].petname_collision,
        Some(PriorBearer {
            petname: "odin".to_owned(),
            uuid: fixture_uuid("dev-a"),
            is_tombstone: false
        })
    );
}

/// Swift's `String ==` folds canonically equivalent spellings: a
/// decomposed proposal collides with a precomposed petname.
#[test]
fn a_canonically_equivalent_petname_collides() {
    let base = record(
        vec![member("dev-a", "11", None)],
        Some(BTreeMap::from([(
            fixture_uuid("dev-a"),
            "jos\u{e9}".to_owned(),
        )])),
        None,
        Some(vec![]),
    );
    let diff = MembershipDiff::compute(
        Some(&base),
        &[existing("dev-a", "11", None)],
        &[new_member("22", Some("jose\u{301}"))],
        &[],
    );
    assert_eq!(
        diff.new_members[0].petname_collision,
        Some(PriorBearer {
            petname: "jos\u{e9}".to_owned(),
            uuid: fixture_uuid("dev-a"),
            is_tombstone: false
        })
    );
}

#[test]
fn relay_rows_are_their_own_categories() {
    let base = record(
        vec![member("dev-a", "11", None)],
        None,
        None,
        Some(vec![
            relay("fsn1", None, Some("eu-fsn1")),
            relay("hel1", None, Some("eu-fsn1")),
            relay("old", None, Some("eu-fsn1")),
        ]),
    );
    let carried = [existing("dev-a", "11", None)];
    let diff = MembershipDiff::compute(
        Some(&base),
        &carried,
        &[],
        &[
            relay("fsn1", None, Some("eu-central")),
            relay("hel1", None, Some("eu-fsn1")),
            relay("new1", None, Some("eu-fsn1")),
        ],
    );
    assert!(diff.new_members.is_empty() && diff.removed.is_empty() && diff.key_changed.is_empty());
    assert_eq!(diff.unchanged, base.members);
    assert_eq!(diff.relays_added, [relay("new1", None, Some("eu-fsn1"))]);
    assert_eq!(diff.relays_removed, [relay("old", None, Some("eu-fsn1"))]);
    assert_eq!(diff.relay_changed.len(), 1);
    assert_eq!(diff.relay_changed[0].name, "fsn1");
    assert_eq!(
        diff.relay_changed[0].new.region.as_deref(),
        Some("eu-central")
    );
    assert!(diff.has_changes());

    let mut no_relays = base.clone();
    no_relays.relays = Some(vec![]);
    let relays_only = MembershipDiff::compute(
        Some(&no_relays),
        &carried,
        &[],
        &[relay("fsn1", None, None)],
    );
    assert!(relays_only.has_changes());
    assert_eq!(relays_only.relays_added, [relay("fsn1", None, None)]);
}

#[test]
fn a_relay_url_rotation_is_a_change_not_churn() {
    let base = record(
        vec![member("dev-a", "11", None)],
        None,
        None,
        Some(vec![relay("fsn1", None, None)]),
    );
    let diff = MembershipDiff::compute(
        Some(&base),
        &[existing("dev-a", "11", None)],
        &[],
        &[relay("fsn1", Some("https://fsn1.other.example.com"), None)],
    );
    assert!(diff.relays_added.is_empty() && diff.relays_removed.is_empty());
    assert_eq!(diff.relay_changed.len(), 1);
    assert_eq!(diff.relay_changed[0].old, relay("fsn1", None, None));
    assert_eq!(
        diff.relay_changed[0].new.url,
        "https://fsn1.other.example.com"
    );
}

#[test]
fn a_never_recorded_ceiling_shows_every_relay_added() {
    let base = record(vec![member("dev-a", "11", None)], None, None, None);
    let diff = MembershipDiff::compute(
        Some(&base),
        &[existing("dev-a", "11", None)],
        &[],
        &[relay("fsn1", None, None)],
    );
    assert_eq!(diff.relays_added, [relay("fsn1", None, None)]);
    assert!(diff.relays_removed.is_empty() && diff.relay_changed.is_empty());
    assert!(diff.has_changes());
    let lan_only = MembershipDiff::compute(Some(&base), &[existing("dev-a", "11", None)], &[], &[]);
    assert!(!lan_only.has_changes());
}

#[test]
fn an_identical_ceiling_has_no_relay_changes() {
    let ceiling = vec![relay("fsn1", None, Some("eu")), relay("hel1", None, None)];
    let base = record(vec![member("dev-a", "11", None)], None, None, Some(ceiling));
    let diff = MembershipDiff::compute(
        Some(&base),
        &[existing("dev-a", "11", None)],
        &[],
        &[relay("hel1", None, None), relay("fsn1", None, Some("eu"))],
    );
    assert!(!diff.has_changes());
    // An empty region and an absent one are the same region.
    let empty_region = MembershipDiff::compute(
        Some(&base),
        &[existing("dev-a", "11", None)],
        &[],
        &[
            relay("hel1", None, Some("")),
            relay("fsn1", None, Some("eu")),
        ],
    );
    assert!(!empty_region.has_changes());
}
