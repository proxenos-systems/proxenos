// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! The grant-plane diff: `GrantReissueTests`' pairing rows. The approve
//! title's counts are pinned with the rows (`rows.rs`).

use std::collections::BTreeMap;

use proxenos_grants::{
    Binding, InferenceEgressBindingV1, ProviderScopeV1, SshAdmissionBindingV1, SshSigningBindingV1,
};
use proxenos_root_ceremony::{
    FieldChange, GrantBaselineRecord, GrantClass, GrantDiff, GrantPlaneBaseline, GrantRecord,
    Grants, GrantsReplace, StoredBinding, StoredProviderScope, reissue_key,
};

use crate::decode::fixture_uuid;

const T0: u64 = 1_800_000_000;
const DAY: u64 = 86_400;

/// With hex letters, so its uppercase spelling differs.
fn subject() -> String {
    fixture_uuid("user-z")
}

fn other_subject() -> String {
    fixture_uuid("user-2")
}

fn key(fill: char) -> String {
    format!("SHA256:{}A", fill.to_string().repeat(42))
}

fn template(
    class: &str,
    binding: StoredBinding,
    uses: Option<u32>,
    human: bool,
) -> GrantBaselineRecord {
    GrantBaselineRecord {
        grant_id: "template".into(),
        subject_user: subject(),
        seat_device_uuid: fixture_uuid("rs-a"),
        grant_class: class.into(),
        binding,
        not_before_unix: T0,
        expires_at_unix: T0 + 30 * DAY,
        use_count: uses,
        human_in_loop: human,
    }
}

pub(crate) fn admission() -> GrantBaselineRecord {
    template(
        "ssh-admission",
        StoredBinding::SshAdmission {
            dialer_device_uuids: vec![fixture_uuid("rs-b")],
            target_services: vec!["ssh".into()],
        },
        None,
        false,
    )
}

/// The signing template's dimensions, editable one at a time.
#[derive(Clone)]
struct SigningDims {
    allow_self: bool,
    requesters: Vec<String>,
    keys: Vec<String>,
    kinds: Vec<String>,
    any_user: bool,
    users: Vec<String>,
    any_destination: bool,
    hosts: Vec<String>,
    unbound: bool,
    namespaces: Vec<String>,
}

impl Default for SigningDims {
    fn default() -> Self {
        Self {
            allow_self: true,
            requesters: vec![fixture_uuid("rs-p")],
            keys: vec![format!("SHA256:{}", "A".repeat(43))],
            kinds: vec!["sshsig".into(), "userauth".into()],
            any_user: false,
            users: vec!["git".into()],
            any_destination: false,
            hosts: vec![key('B')],
            unbound: false,
            namespaces: vec!["git".into()],
        }
    }
}

impl SigningDims {
    fn binding(&self) -> StoredBinding {
        StoredBinding::SshSigning {
            allow_self_requester: self.allow_self,
            requester_device_uuids: self.requesters.clone(),
            key_fingerprints: self.keys.clone(),
            kinds: self.kinds.clone(),
            any_user: self.any_user,
            users: self.users.clone(),
            any_destination: self.any_destination,
            dest_hostkey_fingerprints: self.hosts.clone(),
            allow_unbound_destination: self.unbound,
            sshsig_namespaces: self.namespaces.clone(),
        }
    }
}

pub(crate) fn signing() -> GrantBaselineRecord {
    template(
        "ssh-signing",
        SigningDims::default().binding(),
        Some(4),
        true,
    )
}

fn scope(
    provider: &str,
    any_host: bool,
    host: &str,
    any_model: bool,
    models: &[&str],
) -> StoredProviderScope {
    StoredProviderScope {
        provider: provider.into(),
        any_endpoint_host: any_host,
        endpoint_host: if any_host { String::new() } else { host.into() },
        any_model,
        models: models.iter().map(|m| (*m).to_owned()).collect(),
    }
}

fn egress_binding(
    scopes: Vec<StoredProviderScope>,
    any_class: bool,
    classes: &[&str],
) -> StoredBinding {
    StoredBinding::InferenceEgress {
        provider_scopes: scopes,
        any_request_class: any_class,
        request_classes: classes.iter().map(|c| (*c).to_owned()).collect(),
    }
}

pub(crate) fn egress() -> GrantBaselineRecord {
    template(
        "inference-egress",
        egress_binding(
            vec![scope(
                "anthropic",
                false,
                "api.anthropic.com",
                false,
                &["claude-haiku-4-5"],
            )],
            false,
            &["small"],
        ),
        Some(500),
        false,
    )
}

pub(crate) fn renewed(
    record: &GrantBaselineRecord,
    id: &str,
    uses: Option<u32>,
) -> GrantBaselineRecord {
    let mut next = record.clone();
    next.grant_id = id.into();
    next.not_before_unix += 30 * DAY;
    next.expires_at_unix += 30 * DAY;
    next.use_count = uses;
    next
}

pub(crate) fn named(record: &GrantBaselineRecord, id: &str) -> GrantBaselineRecord {
    let mut next = record.clone();
    next.grant_id = id.into();
    next
}

/// The request record a composer would send for `record`.
fn request_record(record: &GrantBaselineRecord) -> GrantRecord {
    let binding = match &record.binding {
        StoredBinding::SshAdmission {
            dialer_device_uuids,
            target_services,
        } => Binding::SshAdmissionV1(SshAdmissionBindingV1 {
            dialer_device_uuids: dialer_device_uuids.clone(),
            target_services: target_services.clone(),
        }),
        StoredBinding::SshSigning {
            allow_self_requester,
            requester_device_uuids,
            key_fingerprints,
            kinds,
            any_user,
            users,
            any_destination,
            dest_hostkey_fingerprints,
            allow_unbound_destination,
            sshsig_namespaces,
        } => Binding::SshSigningV1(SshSigningBindingV1 {
            allow_self_requester: *allow_self_requester,
            requester_device_uuids: requester_device_uuids.clone(),
            key_fingerprints: key_fingerprints.clone(),
            kinds: kinds.clone(),
            any_user: *any_user,
            users: users.clone(),
            any_destination: *any_destination,
            dest_hostkey_fingerprints: dest_hostkey_fingerprints.clone(),
            allow_unbound_destination: *allow_unbound_destination,
            sshsig_namespaces: sshsig_namespaces.clone(),
        }),
        StoredBinding::InferenceEgress {
            provider_scopes,
            any_request_class,
            request_classes,
        } => Binding::InferenceEgressV1(InferenceEgressBindingV1 {
            provider_scopes: provider_scopes
                .iter()
                .map(|s| ProviderScopeV1 {
                    provider: s.provider.clone(),
                    any_endpoint_host: s.any_endpoint_host,
                    endpoint_host: s.endpoint_host.clone(),
                    any_model: s.any_model,
                    models: s.models.clone(),
                })
                .collect(),
            any_request_class: *any_request_class,
            request_classes: request_classes.clone(),
        }),
    };
    GrantRecord {
        grant_id: record.grant_id.clone(),
        subject_user: record.subject_user.clone(),
        seat_device_uuid: record.seat_device_uuid.clone(),
        grant_class: GrantClass::from_wire(&record.grant_class).expect("a known class"),
        binding,
        not_before_unix: record.not_before_unix,
        expires_at_unix: record.expires_at_unix,
        use_count: record.use_count,
        human_in_loop: record.human_in_loop,
    }
}

pub(crate) fn diff_of(
    baseline: Vec<GrantBaselineRecord>,
    requested: &[GrantBaselineRecord],
    revoked_ids: Option<BTreeMap<String, u64>>,
) -> GrantDiff {
    GrantDiff::compute(
        Some(&GrantPlaneBaseline {
            last_signed_seq: 7,
            records: baseline,
            refresh_interval_secs: None,
            last_issued_at_unix: None,
            rebuilt_from_anchor_at_seq: None,
            revoked_ids,
        }),
        Some(&BTreeMap::from([
            (subject(), "1".into()),
            (other_subject(), "1".into()),
        ])),
        &Grants::Replace(GrantsReplace {
            installed_seq: 7,
            refresh_interval_secs: None,
            records: requested.iter().map(request_record).collect(),
        }),
    )
}

fn diff(baseline: Vec<GrantBaselineRecord>, requested: &[GrantBaselineRecord]) -> GrantDiff {
    diff_of(baseline, requested, None)
}

fn fc(field: &str, old: &str, new: &str) -> FieldChange {
    FieldChange {
        field: field.into(),
        old: old.into(),
        new: new.into(),
    }
}

fn describe_uses(uses: Option<u32>) -> String {
    uses.map_or_else(|| "unbounded".into(), |n| n.to_string())
}

#[test]
fn a_same_id_unicode_byte_change_stays_visible_beside_a_reissue() {
    let mut old = named(&signing(), "carried");
    let mut dims = SigningDims {
        users: vec!["caf\u{e9}".into()],
        ..SigningDims::default()
    };
    old.binding = dims.binding();
    let mut new = old.clone();
    dims.users = vec!["cafe\u{301}".into()];
    new.binding = dims.binding();
    assert_ne!(reissue_key(&old).unwrap(), reissue_key(&new).unwrap());

    let renewal = named(&admission(), "adm-1");
    let change = diff(
        vec![old.clone(), renewal.clone()],
        &[new.clone(), renewed(&renewal, "adm-2", None)],
    )
    .change
    .unwrap();
    assert!(change.unchanged.is_empty());
    assert_eq!(
        change
            .changed
            .iter()
            .map(|r| r.new.grant_id.as_str())
            .collect::<Vec<_>>(),
        ["carried"]
    );
    assert_eq!(
        change
            .reissued
            .iter()
            .map(|r| r.new.grant_id.as_str())
            .collect::<Vec<_>>(),
        ["adm-2"]
    );
    assert_eq!(
        change.changed[0].field_changes[0],
        fc("users", "\"caf\\u{E9}\"", "\"cafe\\u{301}\"")
    );
    let unpaired = diff(vec![old.clone()], &[named(&new, "new-id")])
        .change
        .unwrap();
    assert!(unpaired.reissued.is_empty());
    assert_eq!((unpaired.revoked.len(), unpaired.added.len()), (1, 1));
    assert_eq!(
        diff(vec![old.clone()], &[old])
            .change
            .unwrap()
            .unchanged
            .len(),
        1
    );
}

#[test]
fn a_binding_change_cannot_collide_through_display_separators() {
    let mut cases: Vec<(GrantBaselineRecord, GrantBaselineRecord, &str)> = Vec::new();
    for field in ["users", "sshsig_namespaces"] {
        for (left, right) in [
            (vec!["a, b"], vec!["a", "b"]),
            (vec!["\\u{E9}"], vec!["\u{e9}"]),
            (vec!["\"a\""], vec!["a"]),
            (vec!["a b"], vec!["ab"]),
        ] {
            let set = |values: &[&str]| values.iter().map(|v| (*v).to_owned()).collect::<Vec<_>>();
            let (mut before, mut after) = (SigningDims::default(), SigningDims::default());
            if field == "users" {
                before.users = set(&left);
                after.users = set(&right);
            } else {
                before.namespaces = set(&left);
                after.namespaces = set(&right);
            }
            let mut old = named(&signing(), "carried");
            old.binding = before.binding();
            let mut new = old.clone();
            new.binding = after.binding();
            cases.push((old, new, field));
        }
    }
    for (before, after) in [
        (
            vec![scope("p", false, "h", false, &["a, b"])],
            vec![scope("p", false, "h", false, &["a", "b"])],
        ),
        (
            vec![scope("p host=h models=[m]; q", false, "h", false, &["m"])],
            vec![
                scope("p", false, "h", false, &["m"]),
                scope("q", false, "h", false, &["m"]),
            ],
        ),
    ] {
        let mut old = named(&egress(), "carried");
        old.binding = egress_binding(before, false, &["small"]);
        let mut new = old.clone();
        new.binding = egress_binding(after, false, &["small"]);
        cases.push((old, new, "provider_scopes"));
    }
    for (old, new, field) in cases {
        assert_ne!(
            reissue_key(&old).unwrap(),
            reissue_key(&new).unwrap(),
            "{field}"
        );
        let change = diff(vec![old], &[new]).change.unwrap();
        assert!(change.unchanged.is_empty(), "{field}");
        assert_eq!(change.changed[0].field_changes.len(), 1, "{field}");
        let row = &change.changed[0].field_changes[0];
        assert_eq!(row.field, field);
        assert_ne!(row.old, row.new);
        assert!(
            row.old.contains('"'),
            "a delimiter-bearing member is quoted: {field}"
        );
    }
}

#[test]
fn a_clean_pair_is_one_reissued_card_for_every_class() {
    for (old, budget) in [
        (named(&admission(), "adm-1"), Some(10)),
        (named(&signing(), "sign-1"), None),
        (named(&egress(), "egr-1"), Some(800)),
    ] {
        let new = renewed(&old, &format!("{}-2", old.grant_id), budget);
        assert!(reissue_key(&old).is_some(), "{}", old.grant_class);
        assert_eq!(reissue_key(&old), reissue_key(&new), "{}", old.grant_class);
        let change = diff(vec![old.clone()], std::slice::from_ref(&new))
            .change
            .unwrap();
        assert!(change.revoked.is_empty() && change.added.is_empty());
        assert_eq!(change.reissued.len(), 1);
        let row = &change.reissued[0];
        assert_eq!((&row.old, &row.new), (&old, &new));
        assert_eq!(
            row.field_changes,
            [
                fc("grant_id", &old.grant_id, &new.grant_id),
                fc(
                    "not_before",
                    &old.not_before_unix.to_string(),
                    &new.not_before_unix.to_string()
                ),
                fc(
                    "expires_at",
                    &old.expires_at_unix.to_string(),
                    &new.expires_at_unix.to_string()
                ),
                fc(
                    "use_count",
                    &describe_uses(old.use_count),
                    &describe_uses(new.use_count)
                ),
            ]
        );
    }
}

#[test]
fn a_standing_record_reissued_with_a_new_window_pairs() {
    let old = named(&admission(), "adm-1");
    let new = renewed(&old, "adm-2", old.use_count);
    let change = diff(vec![old], &[new]).change.unwrap();
    let fields: Vec<_> = change.reissued[0]
        .field_changes
        .iter()
        .map(|c| c.field.as_str())
        .collect();
    assert_eq!(fields, ["grant_id", "not_before", "expires_at"]);
}

#[test]
fn every_other_field_unpairs() {
    let mutated = |record: GrantBaselineRecord, change: &dyn Fn(&mut GrantBaselineRecord)| {
        let mut next = record;
        change(&mut next);
        next
    };
    let signing_with = |change: &dyn Fn(&mut SigningDims)| {
        let mut dims = SigningDims::default();
        change(&mut dims);
        mutated(signing(), &|r| r.binding = dims.binding())
    };
    let egress_with = |s: StoredProviderScope, any_class: bool, classes: &[&str]| {
        let binding = egress_binding(vec![s], any_class, classes);
        mutated(egress(), &|r| r.binding = binding.clone())
    };
    let base_scope = || {
        scope(
            "anthropic",
            false,
            "api.anthropic.com",
            false,
            &["claude-haiku-4-5"],
        )
    };
    let mut cases: Vec<(&str, GrantBaselineRecord, GrantBaselineRecord)> = Vec::new();
    for base in [admission(), signing(), egress()] {
        cases.push((
            "subject",
            base.clone(),
            mutated(base.clone(), &|r| r.subject_user = other_subject()),
        ));
        cases.push((
            "seat",
            base.clone(),
            mutated(base.clone(), &|r| r.seat_device_uuid = fixture_uuid("rs-c")),
        ));
        cases.push((
            "human_in_loop",
            base.clone(),
            mutated(base.clone(), &|r| r.human_in_loop = !r.human_in_loop),
        ));
    }
    cases.extend([
        ("class", admission(), signing()),
        (
            "dialers",
            admission(),
            mutated(admission(), &|r| {
                r.binding = StoredBinding::SshAdmission {
                    dialer_device_uuids: vec![fixture_uuid("rs-p")],
                    target_services: vec!["ssh".into()],
                }
            }),
        ),
        (
            "allow_self_requester",
            signing(),
            signing_with(&|d| d.allow_self = false),
        ),
        (
            "requesters",
            signing(),
            signing_with(&|d| d.requesters = vec![fixture_uuid("rs-p2")]),
        ),
        (
            "keys",
            signing(),
            signing_with(&|d| d.keys = vec![key('C')]),
        ),
        (
            "kinds",
            signing(),
            signing_with(&|d| {
                d.kinds = vec!["userauth".into()];
                d.namespaces = vec![];
            }),
        ),
        (
            "any_user",
            signing(),
            signing_with(&|d| {
                d.any_user = true;
                d.users = vec![];
            }),
        ),
        (
            "users",
            signing(),
            signing_with(&|d| d.users = vec!["deploy".into()]),
        ),
        (
            "any_destination",
            signing(),
            signing_with(&|d| {
                d.any_destination = true;
                d.hosts = vec![];
            }),
        ),
        (
            "dest_hostkeys",
            signing(),
            signing_with(&|d| d.hosts = vec![key('D')]),
        ),
        (
            "allow_unbound_destination",
            signing(),
            signing_with(&|d| d.unbound = true),
        ),
        (
            "sshsig_namespaces",
            signing(),
            signing_with(&|d| d.namespaces = vec!["file".into()]),
        ),
        (
            "provider",
            egress(),
            egress_with(
                StoredProviderScope {
                    provider: "openai_compatible".into(),
                    ..base_scope()
                },
                false,
                &["small"],
            ),
        ),
        (
            "endpoint_host",
            egress(),
            egress_with(
                StoredProviderScope {
                    endpoint_host: "api.groq.com".into(),
                    ..base_scope()
                },
                false,
                &["small"],
            ),
        ),
        (
            "any_endpoint_host",
            egress(),
            egress_with(
                scope("anthropic", true, "", false, &["claude-haiku-4-5"]),
                false,
                &["small"],
            ),
        ),
        (
            "models",
            egress(),
            egress_with(
                StoredProviderScope {
                    models: vec!["claude-sonnet-4-5".into()],
                    ..base_scope()
                },
                false,
                &["small"],
            ),
        ),
        (
            "any_model",
            egress(),
            egress_with(
                scope("anthropic", false, "api.anthropic.com", true, &[]),
                false,
                &["small"],
            ),
        ),
        (
            "request_classes",
            egress(),
            egress_with(base_scope(), false, &["mid"]),
        ),
        (
            "any_request_class",
            egress(),
            egress_with(base_scope(), true, &[]),
        ),
    ]);
    for (field, base, changed) in cases {
        let old = named(&base, "old-1");
        let new = renewed(&changed, "new-1", changed.use_count);
        let (old_key, new_key) = (reissue_key(&old), reissue_key(&new));
        assert!(
            old_key.is_some() && new_key.is_some(),
            "{field}: both keys derive"
        );
        assert_ne!(old_key, new_key, "{field}");
        let change = diff(vec![old.clone()], &[new]).change.unwrap();
        assert!(change.reissued.is_empty(), "{field}");
        assert_eq!(change.revoked, std::slice::from_ref(&old), "{field}");
        assert_eq!(change.added.len(), 1, "{field}");
        assert_eq!(change.added[0].record.grant_id, "new-1", "{field}");
        let carried = diff(vec![old.clone()], &[named(&changed, &old.grant_id)])
            .change
            .unwrap();
        assert!(carried.unchanged.is_empty(), "{field}");
        assert_eq!(carried.changed.len(), 1, "{field}");
        assert!(!carried.changed[0].field_changes.is_empty(), "{field}");
    }
}

#[test]
fn a_dropped_human_mark_is_revoked_plus_added_never_reissued() {
    let old = named(&signing(), "sign-1");
    let mut new = renewed(&old, "sign-2", old.use_count);
    new.human_in_loop = false;
    assert_eq!(old.binding, new.binding);
    let change = diff(vec![old.clone()], &[new]).change.unwrap();
    assert!(change.reissued.is_empty());
    assert_eq!(change.revoked, [old]);
    assert_eq!(change.added[0].record.grant_id, "sign-2");
}

#[test]
fn ambiguous_groups_stay_unpaired() {
    let (r1, r2) = (named(&signing(), "sign-1"), named(&signing(), "sign-2"));
    let (a1, a2) = (
        renewed(&signing(), "sign-3", Some(9)),
        renewed(&signing(), "sign-4", Some(9)),
    );
    let count = |c: &proxenos_root_ceremony::SetChange| c.revoked.len() + c.added.len();
    let two_by_two = diff(vec![r1.clone(), r2.clone()], &[a1.clone(), a2.clone()])
        .change
        .unwrap();
    assert!(two_by_two.reissued.is_empty());
    assert_eq!(count(&two_by_two), 4);
    let one_by_two = diff(vec![r1.clone()], &[a1.clone(), a2.clone()])
        .change
        .unwrap();
    assert!(one_by_two.reissued.is_empty());
    assert_eq!(count(&one_by_two), 3);
    let two_by_one = diff(vec![r1.clone(), r2], std::slice::from_ref(&a1))
        .change
        .unwrap();
    assert!(two_by_one.reissued.is_empty());
    assert_eq!(count(&two_by_one), 3);
    let clean = named(&egress(), "egr-1");
    let mixed = diff(
        vec![r1, clean.clone()],
        &[a1, a2, renewed(&clean, "egr-2", Some(900))],
    )
    .change
    .unwrap();
    assert_eq!(
        mixed
            .reissued
            .iter()
            .map(|r| r.new.grant_id.as_str())
            .collect::<Vec<&str>>(),
        ["egr-2"]
    );
    assert_eq!(
        mixed
            .revoked
            .iter()
            .map(|r| r.grant_id.as_str())
            .collect::<Vec<&str>>(),
        ["sign-1"]
    );
    assert_eq!(
        mixed
            .added
            .iter()
            .map(|r| r.record.grant_id.as_str())
            .collect::<Vec<&str>>(),
        ["sign-3", "sign-4"]
    );
}

#[test]
fn a_same_id_edit_stays_changed() {
    let old = named(&signing(), "sign-1");
    let new = renewed(&old, "sign-1", Some(9));
    let change = diff(vec![old], &[new]).change.unwrap();
    assert!(change.reissued.is_empty());
    let fields: Vec<_> = change.changed[0]
        .field_changes
        .iter()
        .map(|c| c.field.as_str())
        .collect();
    assert_eq!(fields, ["not_before", "expires_at", "use_count"]);
}

#[test]
fn a_paired_added_id_keeps_its_history() {
    let old = named(&signing(), "sign-1");
    let new = renewed(&old, "sign-2", Some(4));
    let change = diff_of(
        vec![old],
        &[new],
        Some(BTreeMap::from([("sign-2".into(), 5)])),
    )
    .change
    .unwrap();
    assert_eq!(change.reissued[0].previously_revoked_at_seq, Some(5));
}

#[test]
fn a_record_with_no_derivable_key_never_pairs() {
    let mut unknown = named(&admission(), "adm-1");
    unknown.grant_class = "privileged-command".into();
    let mut mismatched = named(&admission(), "adm-1");
    mismatched.grant_class = "ssh-signing".into();
    assert_eq!(reissue_key(&unknown), None);
    assert_eq!(reissue_key(&mismatched), None);
    for old in [unknown, mismatched] {
        let new = renewed(&named(&admission(), "adm-1"), "adm-2", None);
        assert!(diff(vec![old], &[new]).change.unwrap().reissued.is_empty());
    }
    // A record the builders refuse (a non-canonical subject) derives no
    // key. iOS also runs this through the diff; here a request can never
    // carry one (the decode refuses it), so only the stored side is shown.
    let mut refused = named(&admission(), "adm-1");
    refused.subject_user = subject().to_uppercase();
    assert_eq!(reissue_key(&refused), None);
}

/// The plane untouched, a rebuilt inventory and revoke-everything.
#[test]
fn the_set_level_facts() {
    let none = GrantDiff::compute(None, None, &Grants::None);
    assert_eq!(none.change, None);
    assert!(!none.inventory_rebuilt);
    let rebuilt = GrantPlaneBaseline {
        last_signed_seq: 4,
        records: vec![],
        refresh_interval_secs: None,
        last_issued_at_unix: None,
        rebuilt_from_anchor_at_seq: Some(4),
        revoked_ids: None,
    };
    let empty = Grants::Replace(GrantsReplace {
        installed_seq: 0,
        refresh_interval_secs: Some(60),
        records: vec![],
    });
    let diff = GrantDiff::compute(Some(&rebuilt), None, &empty);
    assert!(diff.inventory_rebuilt);
    let change = diff.change.unwrap();
    assert!(change.revokes_everything);
    assert_eq!((change.old_seq, change.new_seq), (4, 5));
    assert_eq!(change.refresh_interval_secs, Some(60));
    // An empty set over an empty, authoritative record revokes nothing.
    let quiet = GrantDiff::compute(None, None, &empty).change.unwrap();
    assert!(!quiet.revokes_everything);
    assert_eq!((quiet.old_seq, quiet.new_seq), (0, 1));
    // A subject this phone never signed is new; one it did is not.
    let requested = [named(&admission(), "adm-1")];
    let fresh = GrantDiff::compute(
        None,
        None,
        &Grants::Replace(GrantsReplace {
            installed_seq: 0,
            refresh_interval_secs: None,
            records: requested.iter().map(request_record).collect(),
        }),
    )
    .change
    .unwrap();
    assert!(fresh.new_user_identifiers.contains(&subject()));
    let known = diff_of(vec![], &requested, None).change.unwrap();
    assert!(known.new_user_identifiers.is_empty());
}
