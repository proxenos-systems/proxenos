// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! Approval-screen rows `the_screen_reads_in_order` does not reach. Each
//! expected text is a literal copied from `ApprovalRows.swift`,
//! `MembershipRows.swift` or `GrantDiff.swift` at f69999aa, never one of the
//! crate's own constants. Most of them no iOS test states: the list is in
//! `docs/prds/android/README.md`, "Handoff from S1 to S3".

use std::collections::BTreeMap;

use proxenos_root_ceremony::{
    Baseline, BlockKind, CardSection, CeremonyRequest, ExistingMember, GrantDiff, Grants, Member,
    MembershipDiff, NewMember, Relay, ScreenEmphasis, ScreenEntry, ScreenInput, ScreenRow,
    StoredRelay, Tombstone, approval_screen, identity_detail,
};

use crate::decode::fixture_uuid;
use crate::grant_diff::{admission, diff_of, egress, named, renewed, signing};

const DAY: u64 = 86_400;

fn fill(byte: &str) -> String {
    byte.repeat(32)
}

/// One standing member, one relay; each test changes what it is about.
fn baseline() -> Baseline {
    Baseline {
        last_signed_epoch: 4,
        members: vec![Member::new(
            &fixture_uuid("keep"),
            &fill("11"),
            Some(&fill("c1")),
        )],
        signed_request_digests: BTreeMap::new(),
        relays: Some(vec![]),
        petnames: None,
        tombstones: None,
        grants: None,
        known_user_ids: None,
    }
}

fn keep() -> ExistingMember {
    ExistingMember::new(&fixture_uuid("keep"), &fill("11"), Some(&fill("c1")))
}

fn relay(name: &str, url: &str) -> Relay {
    Relay {
        name: name.into(),
        url: url.into(),
        region: None,
    }
}

/// The membership half of the screen, after its validity line.
fn membership_screen(
    baseline: &Baseline,
    existing: &[ExistingMember],
    new: &[NewMember],
    relays: &[Relay],
) -> Vec<ScreenEntry> {
    let request = CeremonyRequest {
        version: 5,
        ceremony_id: "s".into(),
        installed_epoch: 4,
        existing: existing.to_vec(),
        new: new.to_vec(),
        relays: relays.to_vec(),
        grants: Grants::None,
    };
    let membership = MembershipDiff::compute(Some(baseline), existing, new, relays);
    let mut screen = approval_screen(&ScreenInput {
        request: &request,
        baseline: Some(baseline),
        recovered_baseline: None,
        preflight_refusals: &[],
        membership: Some(&membership),
        grants: None,
        allocated_new_uuids: &[],
        now_unix: 0,
        pending_epoch: None,
    });
    screen.remove(0);
    screen
}

fn row(label: &'static str, value: &str, emphasis: ScreenEmphasis) -> ScreenRow {
    ScreenRow {
        label,
        value: value.into(),
        emphasis,
    }
}

fn blocks(screen: &[ScreenEntry], wanted: BlockKind) -> Vec<&[ScreenRow]> {
    screen
        .iter()
        .filter_map(|entry| match entry {
            ScreenEntry::Block { kind, rows } if *kind == wanted => Some(rows.as_slice()),
            _ => None,
        })
        .collect()
}

#[test]
fn a_re_mint_with_no_relays_says_both() {
    assert_eq!(
        membership_screen(&baseline(), &[keep()], &[], &[]),
        [
            ScreenEntry::Row(row(
                "no changes",
                "Membership and relay ceiling unchanged — a re-mint refreshing validity windows.",
                ScreenEmphasis::Secondary,
            )),
            ScreenEntry::Row(row("unchanged", "1 unchanged", ScreenEmphasis::Secondary)),
            ScreenEntry::Row(row(
                "lan only",
                "LAN-only — no relays authorized by this ceremony",
                ScreenEmphasis::Banner,
            )),
        ]
    );
}

/// The banner is the empty ceiling's alone.
#[test]
fn a_ceremony_with_a_relay_shows_no_lan_only_banner() {
    let screen = membership_screen(
        &baseline(),
        &[keep()],
        &[],
        &[relay("fsn1", "https://fsn1.relay.proxenos.systems")],
    );
    assert!(!format!("{screen:?}").contains("LAN-only"), "{screen:?}");
}

#[test]
fn a_re_enrollment_reads_as_one() {
    let gone = fixture_uuid("gone");
    let mut baseline = baseline();
    baseline
        .members
        .push(Member::new(&gone, &fill("22"), Some(&fill("c2"))));
    baseline.petnames = Some(BTreeMap::from([(gone, "odin".to_owned())]));
    let new = [NewMember::new(&fill("22"), Some(&fill("c2")), None)];
    let screen = membership_screen(&baseline, &[keep()], &new, &[]);
    assert_eq!(
        blocks(&screen, BlockKind::Reenrollment),
        [[
            row(
                "heading",
                "Re-enrollment of odin — same keys, fresh identity",
                ScreenEmphasis::Heading,
            ),
            row(
                "endpoint",
                "endpoint 2222222222222222…",
                ScreenEmphasis::Mono,
            ),
            row(
                "capability key",
                "Capability key c2c2c2c2c2c2c2c2…",
                ScreenEmphasis::Mono,
            ),
        ]
        .as_slice()]
    );
    assert!(blocks(&screen, BlockKind::NewMember).is_empty());
}

#[test]
fn a_changed_relay_reads_old_to_new() {
    let fsn1 = "https://fsn1.relay.proxenos.systems";
    let beta = "https://usw1-1.relay.beta.proxenos.systems";
    let mut baseline = baseline();
    baseline.relays = Some(vec![StoredRelay {
        name: "usw1-1".into(),
        url: fsn1.into(),
        region: None,
    }]);
    let screen = membership_screen(&baseline, &[keep()], &[], &[relay("usw1-1", beta)]);
    assert_eq!(
        blocks(&screen, BlockKind::RelayChanged),
        [[
            row("relay", "Relay changed — usw1-1", ScreenEmphasis::Heading,),
            row(
                "url",
                "https://fsn1.relay.proxenos.systems → https://usw1-1.relay.beta.proxenos.systems",
                ScreenEmphasis::Mono,
            ),
        ]
        .as_slice()]
    );
}

#[test]
fn a_changed_capability_key_reads_old_to_new_with_both_word_rows() {
    let keep = fixture_uuid("keep");
    let mut baseline = baseline();
    baseline.petnames = Some(BTreeMap::from([(keep.clone(), "odin".to_owned())]));
    let rekeyed = [ExistingMember::new(&keep, &fill("11"), Some(&fill("c8")))];
    let screen = membership_screen(&baseline, &rekeyed, &[], &[]);
    let words = |capability: u8| {
        proxenos_mesh_cert::key_binding_confirmation_words(&[0x11; 32], &[capability; 32])
    };
    assert_eq!(
        blocks(&screen, BlockKind::CapabilityKeyChanged),
        [[
            row(
                "name",
                "odin — capability key changed",
                ScreenEmphasis::Heading,
            ),
            row(
                "capability key",
                "c1c1c1c1… → c8c8c8c8…",
                ScreenEmphasis::Mono,
            ),
            row(
                "was",
                &format!("was: {}", words(0xc1)),
                ScreenEmphasis::Mono,
            ),
            row(
                "now",
                &format!("now: {}", words(0xc8)),
                ScreenEmphasis::Mono,
            ),
        ]
        .as_slice()]
    );
}

#[test]
fn a_retired_bearer_is_named_retired() {
    let retired = fixture_uuid("retire");
    let mut baseline = baseline();
    baseline.tombstones = Some(vec![Tombstone {
        uuid: retired.clone(),
        last_petname: Some("odin".into()),
    }]);
    let new = [NewMember::new(&fill("22"), Some(&fill("c2")), Some("odin"))];
    let screen = membership_screen(&baseline, &[keep()], &new, &[]);
    let collision = ScreenEntry::Row(row(
        "petname collision",
        &format!(
            "Proposed name “odin” is already borne by RETIRED member {} — legitimate if intended \
             (e.g. odin-old beside odin); edit above otherwise.",
            identity_detail(&retired)
        ),
        ScreenEmphasis::Footnote,
    ));
    assert!(screen.contains(&collision), "{screen:?}");
}

/// One entry of the grant plane: its text, or its card's section, grant id
/// and field-change rows.
#[derive(Debug, PartialEq)]
enum Plane {
    Text(String),
    Card(CardSection, &'static str, Vec<ScreenRow>),
}

/// The four sections in order, each under its header, with the field changes
/// a reissued and a changed card carry, then the unchanged count.
#[test]
fn every_grant_section_reads_in_order_with_its_field_changes() {
    let kept = named(&egress(), "egr-keep");
    let old = named(&egress(), "egr-move");
    let mut moved = old.clone();
    moved.expires_at_unix += DAY;
    let mut added = named(&signing(), "sign-new");
    added.subject_user = fixture_uuid("user-2");
    let mut leaving = named(&admission(), "adm-1");
    leaving.subject_user = fixture_uuid("user-3");
    let mut gone = named(&signing(), "sign-gone");
    gone.subject_user.clone_from(&leaving.subject_user);
    let diff: GrantDiff = diff_of(
        vec![kept.clone(), old, leaving.clone(), gone],
        &[kept, moved, renewed(&leaving, "adm-2", Some(9)), added],
        None,
    );
    let request = CeremonyRequest {
        version: 5,
        ceremony_id: "g".into(),
        installed_epoch: 0,
        existing: vec![],
        new: vec![],
        relays: vec![],
        grants: Grants::None,
    };
    let screen = approval_screen(&ScreenInput {
        request: &request,
        baseline: None,
        recovered_baseline: None,
        preflight_refusals: &[],
        membership: None,
        grants: Some(&diff),
        allocated_new_uuids: &[],
        now_unix: 0,
        pending_epoch: None,
    });
    // Only user-3 is new to this phone. The reissued card says so; the
    // revoked card, for the same user, does not.
    for entry in &screen {
        if let ScreenEntry::Card { section, card, .. } = entry {
            let badge = "NEW user identifier — first appearance on this phone";
            assert_eq!(
                card.rows.iter().any(|r| r.value == badge),
                *section == CardSection::Reissued,
                "{section:?}"
            );
        }
    }
    let ids = ["sign-gone", "adm-2", "sign-new", "egr-move", "egr-keep"];
    let read: Vec<Plane> = screen
        .into_iter()
        .map(|entry| match entry {
            ScreenEntry::Row(row) => Plane::Text(row.value),
            ScreenEntry::Card {
                section,
                card,
                field_changes,
            } => {
                let id = ids
                    .into_iter()
                    .find(|id| card.rows.iter().any(|r| r.value == *id))
                    .expect("a card names its grant");
                Plane::Card(section, id, field_changes)
            }
            other => panic!("not a grant-plane entry: {other:?}"),
        })
        .collect();
    let text = |value: &str| Plane::Text(value.into());
    let field = |value: &str| row("field change", value, ScreenEmphasis::FieldChange);
    assert_eq!(
        read,
        [
            text("Grant set: sequence 7 → 8"),
            text("No declared refresh cadence"),
            text("Complete for: the whole fleet (every seat)"),
            text("Revoked by this ceremony (1)"),
            Plane::Card(CardSection::Revoked, "sign-gone", vec![]),
            text("Reissued by this ceremony (1)"),
            Plane::Card(
                CardSection::Reissued,
                "adm-2",
                vec![
                    field("grant_id: adm-1 → adm-2"),
                    field("not_before: 1800000000 → 1802592000"),
                    field("expires_at: 1802592000 → 1805184000"),
                    field("use_count: unbounded → 9"),
                ],
            ),
            text("Added by this ceremony (1)"),
            Plane::Card(CardSection::Added, "sign-new", vec![]),
            text("Changed by this ceremony (1)"),
            Plane::Card(
                CardSection::Changed,
                "egr-move",
                vec![field("expires_at: 1802592000 → 1802678400")],
            ),
            text("1 grants unchanged"),
        ]
    );
}
