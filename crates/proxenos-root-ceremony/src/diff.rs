// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! Both diffs against the phone's own record: membership and relays (the
//! iOS app's `MembershipDiff.swift`) and the grant plane (`GrantDiff.swift`).
//!
//! Two Swift behaviours are carried on purpose. Swift's `String ==` folds
//! canonically equivalent spellings, so the petname-collision check compares
//! NFC forms; the grant field rows compare bytes, as Swift does there. And
//! where Swift searches a dictionary for the first match (a petname borne by
//! two identities), the order is its hash order, which varies between
//! launches; this crate takes the lowest uuid.

use std::collections::{BTreeMap, BTreeSet};

use unicode_normalization::UnicodeNormalization;

use crate::baseline::{
    Baseline, GrantBaselineRecord, GrantPlaneBaseline, Member, StoredBinding, StoredProviderScope,
    Tombstone,
};
use crate::grants::record_signing_bytes;
use crate::request::{ExistingMember, GrantClass, GrantRecord, Grants, NewMember, Relay};

/// Swift's `String ==`: canonical equivalence.
fn swift_eq(a: &str, b: &str) -> bool {
    a == b || a.nfc().eq(b.nfc())
}

/// An `existing` member whose endpoint id changed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KeyChange {
    /// The member.
    pub uuid: String,
    /// The recorded endpoint id.
    pub old_endpoint_id_hex: String,
    /// The requested endpoint id.
    pub new_endpoint_id_hex: String,
}

/// A relay whose URL or region changed under the same name.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RelayChange {
    /// The relay's name.
    pub name: String,
    /// As recorded.
    pub old: Relay,
    /// As requested.
    pub new: Relay,
}

/// A capability key added to or changed on an `existing` member.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CapabilityKeyChange {
    /// The member.
    pub uuid: String,
    /// The recorded key; `None` makes this an addition.
    pub old_capability_pubkey_hex: Option<String>,
    /// The requested key.
    pub new_capability_pubkey_hex: String,
}

impl CapabilityKeyChange {
    /// A key where the record had none.
    pub fn is_addition(&self) -> bool {
        self.old_capability_pubkey_hex.is_none()
    }
}

/// The identity already bearing a proposed petname.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PriorBearer {
    /// The petname.
    pub petname: String,
    /// Its bearer.
    pub uuid: String,
    /// The bearer is retired.
    pub is_tombstone: bool,
}

/// One `new` member's row.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewRow {
    /// Its index in the request's `new` array.
    pub index: usize,
    /// The composer's proposal.
    pub proposed_petname: Option<String>,
    /// The endpoint id.
    pub endpoint_id_hex: String,
    /// The capability key.
    pub capability_pubkey_hex: Option<String>,
    /// A removed member with the same key pair: a re-enrollment.
    pub continuity_of_uuid: Option<String>,
    /// Another identity already bearing the proposed petname.
    pub petname_collision: Option<PriorBearer>,
}

/// The membership and relay diff.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MembershipDiff {
    /// Members enrolling, in request order.
    pub new_members: Vec<NewRow>,
    /// Recorded members the request does not carry, by uuid.
    pub removed: Vec<Member>,
    /// Carried with neither key changed, by uuid.
    pub unchanged: Vec<Member>,
    /// Endpoint changes, by uuid.
    pub key_changed: Vec<KeyChange>,
    /// Capability-key additions and changes, by uuid.
    pub capability_key_changed: Vec<CapabilityKeyChange>,
    /// Relays newly authorized, by name.
    pub relays_added: Vec<Relay>,
    /// Relays no longer authorized, by name.
    pub relays_removed: Vec<Relay>,
    /// Relays changed under their name, by name.
    pub relay_changed: Vec<RelayChange>,
}

impl MembershipDiff {
    /// Whether anything changes: else the ceremony only refreshes
    /// validity.
    pub fn has_changes(&self) -> bool {
        !(self.new_members.is_empty()
            && self.removed.is_empty()
            && self.key_changed.is_empty()
            && self.capability_key_changed.is_empty()
            && self.relays_added.is_empty()
            && self.relays_removed.is_empty()
            && self.relay_changed.is_empty())
    }

    /// The diff of `existing`, `new` and the requested relays against the
    /// baseline. An `existing` entry not in the baseline is a preflight
    /// refusal, never a row.
    pub fn compute(
        baseline: Option<&Baseline>,
        existing: &[ExistingMember],
        new: &[NewMember],
        requested_relays: &[Relay],
    ) -> Self {
        let members: &[Member] = baseline.map_or(&[], |b| &b.members);
        let by_uuid: BTreeMap<&str, &Member> =
            members.iter().map(|m| (m.name.as_str(), m)).collect();

        let mut unchanged = Vec::new();
        let mut key_changed = Vec::new();
        let mut capability_key_changed = Vec::new();
        for member in existing {
            let Some(prior) = by_uuid.get(member.uuid.as_str()) else {
                continue;
            };
            let endpoint_changed =
                prior.endpoint_id_hex.to_lowercase() != member.endpoint_id_hex.to_lowercase();
            if endpoint_changed {
                key_changed.push(KeyChange {
                    uuid: member.uuid.clone(),
                    old_endpoint_id_hex: prior.endpoint_id_hex.clone(),
                    new_endpoint_id_hex: member.endpoint_id_hex.clone(),
                });
            }
            let capability_changed = member.capability_pubkey_hex.as_ref().is_some_and(|new| {
                prior
                    .capability_pubkey_hex
                    .as_ref()
                    .map(|old| old.to_lowercase())
                    != Some(new.to_lowercase())
            });
            if let (true, Some(new_key)) = (capability_changed, &member.capability_pubkey_hex) {
                capability_key_changed.push(CapabilityKeyChange {
                    uuid: member.uuid.clone(),
                    old_capability_pubkey_hex: prior.capability_pubkey_hex.clone(),
                    new_capability_pubkey_hex: new_key.clone(),
                });
            }
            if !endpoint_changed && !capability_changed {
                unchanged.push((*prior).clone());
            }
        }
        let carried: BTreeSet<&str> = existing.iter().map(|m| m.uuid.as_str()).collect();
        let removed: Vec<Member> = members
            .iter()
            .filter(|m| !carried.contains(m.name.as_str()))
            .cloned()
            .collect();

        let key_pair = |endpoint: &str, capability: Option<&String>| {
            format!(
                "{}|{}",
                endpoint.to_lowercase(),
                capability.map(|key| key.to_lowercase()).unwrap_or_default()
            )
        };
        // The first removed member with a key pair wins it.
        let mut removed_by_keys: BTreeMap<String, &str> = BTreeMap::new();
        for member in &removed {
            removed_by_keys
                .entry(key_pair(
                    &member.endpoint_id_hex,
                    member.capability_pubkey_hex.as_ref(),
                ))
                .or_insert(&member.name);
        }
        let petnames = baseline.and_then(|b| b.petnames.as_ref());
        let tombstones: &[Tombstone] = baseline
            .and_then(|b| b.tombstones.as_deref())
            .unwrap_or_default();
        let new_members = new
            .iter()
            .enumerate()
            .map(|(index, member)| {
                let petname_collision = member.proposed_petname.as_deref().and_then(|proposed| {
                    // A live bearer names the collision before a retired one.
                    let live = petnames.and_then(|names| {
                        names.iter().find(|(_, name)| swift_eq(name, proposed)).map(
                            |(uuid, name)| PriorBearer {
                                petname: name.clone(),
                                uuid: uuid.clone(),
                                is_tombstone: false,
                            },
                        )
                    });
                    live.or_else(|| {
                        tombstones
                            .iter()
                            .find(|t| {
                                t.last_petname
                                    .as_deref()
                                    .is_some_and(|n| swift_eq(n, proposed))
                            })
                            .map(|t| PriorBearer {
                                petname: proposed.to_owned(),
                                uuid: t.uuid.clone(),
                                is_tombstone: true,
                            })
                    })
                });
                NewRow {
                    index,
                    proposed_petname: member.proposed_petname.clone(),
                    endpoint_id_hex: member.endpoint_id_hex.clone(),
                    capability_pubkey_hex: member.capability_pubkey_hex.clone(),
                    continuity_of_uuid: removed_by_keys
                        .get(&key_pair(
                            &member.endpoint_id_hex,
                            member.capability_pubkey_hex.as_ref(),
                        ))
                        .map(|uuid| (*uuid).to_owned()),
                    petname_collision,
                }
            })
            .collect();

        // Keyed by the stable name. A never-recorded set: every requested
        // relay is an addition and nothing reads as removed.
        let prior_relays: Vec<Relay> = baseline
            .and_then(|b| b.relays.as_ref())
            .map(|relays| relays.iter().map(Relay::from).collect())
            .unwrap_or_default();
        let prior_by_name: BTreeMap<&str, &Relay> =
            prior_relays.iter().map(|r| (r.name.as_str(), r)).collect();
        let mut relays_added = Vec::new();
        let mut relay_changed = Vec::new();
        for relay in requested_relays {
            let Some(prior) = prior_by_name.get(relay.name.as_str()) else {
                relays_added.push(relay.clone());
                continue;
            };
            let region = |r: &Relay| r.region.clone().unwrap_or_default();
            if !swift_eq(&prior.url, &relay.url) || !swift_eq(&region(prior), &region(relay)) {
                relay_changed.push(RelayChange {
                    name: relay.name.clone(),
                    old: (*prior).clone(),
                    new: relay.clone(),
                });
            }
        }
        let requested_names: BTreeSet<&str> =
            requested_relays.iter().map(|r| r.name.as_str()).collect();
        let mut relays_removed: Vec<Relay> = prior_relays
            .iter()
            .filter(|r| !requested_names.contains(r.name.as_str()))
            .cloned()
            .collect();

        let mut removed = removed;
        removed.sort_by(|a, b| a.name.cmp(&b.name));
        unchanged.sort_by(|a, b| a.name.cmp(&b.name));
        key_changed.sort_by(|a, b| a.uuid.cmp(&b.uuid));
        capability_key_changed.sort_by(|a, b| a.uuid.cmp(&b.uuid));
        relays_added.sort_by(|a, b| a.name.cmp(&b.name));
        relays_removed.sort_by(|a, b| a.name.cmp(&b.name));
        relay_changed.sort_by(|a, b| a.name.cmp(&b.name));
        Self {
            new_members,
            removed,
            unchanged,
            key_changed,
            capability_key_changed,
            relays_added,
            relays_removed,
            relay_changed,
        }
    }
}

/// One field that differs between two versions of a grant, as text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FieldChange {
    /// The wire field's name.
    pub field: String,
    /// Before.
    pub old: String,
    /// After.
    pub new: String,
}

/// A grant newly in the set.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AddedRow {
    /// The grant.
    pub record: GrantBaselineRecord,
    /// The seq that revoked this id before, if it did.
    pub previously_revoked_at_seq: Option<u64>,
}

/// A grant whose id stays and whose fields change.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChangedRow {
    /// As recorded.
    pub old: GrantBaselineRecord,
    /// As requested.
    pub new: GrantBaselineRecord,
    /// The changed fields.
    pub field_changes: Vec<FieldChange>,
}

/// A revoked and an added grant that authorize the same thing: one
/// reissue, never an addition and a revocation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReissuedRow {
    /// The revoked grant.
    pub old: GrantBaselineRecord,
    /// The added grant.
    pub new: GrantBaselineRecord,
    /// The seq that revoked the new id before, if it did.
    pub previously_revoked_at_seq: Option<u64>,
    /// `grant_id` first, then each changed field.
    pub field_changes: Vec<FieldChange>,
}

/// What a `replace` changes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SetChange {
    /// The recorded seq.
    pub old_seq: u64,
    /// The seq this ceremony signs.
    pub new_seq: u64,
    /// The declared cadence.
    pub refresh_interval_secs: Option<u64>,
    /// Revoked, by id bytes.
    pub revoked: Vec<GrantBaselineRecord>,
    /// Reissued, by the new id's bytes.
    pub reissued: Vec<ReissuedRow>,
    /// Added, by id bytes.
    pub added: Vec<AddedRow>,
    /// Changed, by id bytes.
    pub changed: Vec<ChangedRow>,
    /// Unchanged, by id bytes.
    pub unchanged: Vec<GrantBaselineRecord>,
    /// The set is empty and something was or may have been standing.
    pub revokes_everything: bool,
    /// Subject users this phone has never signed.
    pub new_user_identifiers: BTreeSet<String>,
}

/// The grant-plane diff.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GrantDiff {
    /// `None` for op `none`.
    pub change: Option<SetChange>,
    /// The record was rebuilt from the anchor: removals cannot be shown.
    pub inventory_rebuilt: bool,
}

impl GrantDiff {
    /// The diff of the request's grant block against the record.
    pub fn compute(
        baseline: Option<&GrantPlaneBaseline>,
        known_user_ids: Option<&BTreeMap<String, String>>,
        grants: &Grants,
    ) -> Self {
        let inventory_rebuilt = baseline.is_some_and(|b| b.rebuilt_from_anchor_at_seq.is_some());
        let Grants::Replace(replace) = grants else {
            return Self {
                change: None,
                inventory_rebuilt,
            };
        };
        let requested: Vec<GrantBaselineRecord> = replace
            .records
            .iter()
            .map(GrantBaselineRecord::from)
            .collect();
        let prior: &[GrantBaselineRecord] = baseline.map_or(&[], |b| &b.records);
        let prior_by_id: BTreeMap<&str, &GrantBaselineRecord> =
            prior.iter().map(|r| (r.grant_id.as_str(), r)).collect();
        let requested_ids: BTreeSet<&str> = requested.iter().map(|r| r.grant_id.as_str()).collect();
        let revoked_at = baseline.and_then(|b| b.revoked_ids.as_ref());

        let mut added = Vec::new();
        let mut changed = Vec::new();
        let mut unchanged = Vec::new();
        for record in &requested {
            let Some(old) = prior_by_id.get(record.grant_id.as_str()) else {
                added.push(AddedRow {
                    record: record.clone(),
                    previously_revoked_at_seq: revoked_at
                        .and_then(|ids| ids.get(&record.grant_id))
                        .copied(),
                });
                continue;
            };
            let field_changes = field_changes(old, record);
            if field_changes.is_empty() {
                unchanged.push(record.clone());
            } else {
                changed.push(ChangedRow {
                    old: (*old).clone(),
                    new: record.clone(),
                    field_changes,
                });
            }
        }
        let revoked: Vec<GrantBaselineRecord> = prior
            .iter()
            .filter(|r| !requested_ids.contains(r.grant_id.as_str()))
            .cloned()
            .collect();
        let (mut revoked, mut reissued, mut added) = pair_reissues(revoked, added);

        let by_id = |a: &str, b: &str| a.as_bytes().cmp(b.as_bytes());
        revoked.sort_by(|a, b| by_id(&a.grant_id, &b.grant_id));
        reissued.sort_by(|a, b| by_id(&a.new.grant_id, &b.new.grant_id));
        added.sort_by(|a, b| by_id(&a.record.grant_id, &b.record.grant_id));
        changed.sort_by(|a, b| by_id(&a.new.grant_id, &b.new.grant_id));
        unchanged.sort_by(|a, b| by_id(&a.grant_id, &b.grant_id));
        let old_seq = baseline.map_or(0, |b| b.last_signed_seq);
        let new_user_identifiers = requested
            .iter()
            .map(|r| r.subject_user.clone())
            .filter(|user| known_user_ids.is_none_or(|known| !known.contains_key(user)))
            .collect();
        Self {
            change: Some(SetChange {
                old_seq,
                new_seq: old_seq + 1,
                refresh_interval_secs: replace.refresh_interval_secs,
                revoked,
                reissued,
                added,
                changed,
                unchanged,
                revokes_everything: requested.is_empty()
                    && (!prior.is_empty() || inventory_rebuilt),
                new_user_identifiers,
            }),
            inventory_rebuilt,
        }
    }
}

/// Pair a revoked and an added grant whose reissue keys are equal and
/// unique on both sides.
fn pair_reissues(
    revoked: Vec<GrantBaselineRecord>,
    added: Vec<AddedRow>,
) -> (Vec<GrantBaselineRecord>, Vec<ReissuedRow>, Vec<AddedRow>) {
    let index = |keys: Vec<Option<Vec<u8>>>| {
        let mut by_key: BTreeMap<Vec<u8>, Vec<usize>> = BTreeMap::new();
        for (i, key) in keys.into_iter().enumerate() {
            if let Some(key) = key {
                by_key.entry(key).or_default().push(i);
            }
        }
        by_key
    };
    let revoked_by_key = index(revoked.iter().map(reissue_key).collect());
    let added_by_key = index(added.iter().map(|row| reissue_key(&row.record)).collect());
    let mut paired_revoked = BTreeSet::new();
    let mut paired_added = BTreeSet::new();
    let mut reissued = Vec::new();
    for (key, revoked_indices) in &revoked_by_key {
        let Some(added_indices) = added_by_key.get(key) else {
            continue;
        };
        if revoked_indices.len() != 1 || added_indices.len() != 1 {
            continue;
        }
        let (old, new) = (&revoked[revoked_indices[0]], &added[added_indices[0]]);
        let mut field_changes = vec![FieldChange {
            field: "grant_id".to_owned(),
            old: old.grant_id.clone(),
            new: new.record.grant_id.clone(),
        }];
        field_changes.extend(self::field_changes(old, &new.record));
        reissued.push(ReissuedRow {
            old: old.clone(),
            new: new.record.clone(),
            previously_revoked_at_seq: new.previously_revoked_at_seq,
            field_changes,
        });
        paired_revoked.insert(revoked_indices[0]);
        paired_added.insert(added_indices[0]);
    }
    let revoked = revoked
        .into_iter()
        .enumerate()
        .filter(|(i, _)| !paired_revoked.contains(i))
        .map(|(_, r)| r)
        .collect();
    let added = added
        .into_iter()
        .enumerate()
        .filter(|(i, _)| !paired_added.contains(i))
        .map(|(_, r)| r)
        .collect();
    (revoked, reissued, added)
}

/// What a grant authorizes, as the signing crates encode it: its signing
/// bytes with the id, window and budget replaced by fixed placeholders.
/// `None` (never pairs) for a class this build does not know, a class that
/// disagrees with the binding, or any builder refusal.
pub fn reissue_key(record: &GrantBaselineRecord) -> Option<Vec<u8>> {
    use proxenos_grants::{
        Binding, InferenceEgressBindingV1, ProviderScopeV1, SshAdmissionBindingV1,
        SshSigningBindingV1,
    };
    let class = GrantClass::from_wire(&record.grant_class)?;
    let binding = match (class, &record.binding) {
        (
            GrantClass::SshAdmission,
            StoredBinding::SshAdmission {
                dialer_device_uuids,
                target_services,
            },
        ) => Binding::SshAdmissionV1(SshAdmissionBindingV1 {
            dialer_device_uuids: dialer_device_uuids.clone(),
            target_services: target_services.clone(),
        }),
        (
            GrantClass::SshSigning,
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
            },
        ) => Binding::SshSigningV1(SshSigningBindingV1 {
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
        (
            GrantClass::InferenceEgress,
            StoredBinding::InferenceEgress {
                provider_scopes,
                any_request_class,
                request_classes,
            },
        ) => Binding::InferenceEgressV1(InferenceEgressBindingV1 {
            provider_scopes: provider_scopes
                .iter()
                .map(|scope| ProviderScopeV1 {
                    provider: scope.provider.clone(),
                    any_endpoint_host: scope.any_endpoint_host,
                    endpoint_host: scope.endpoint_host.clone(),
                    any_model: scope.any_model,
                    models: scope.models.clone(),
                })
                .collect(),
            any_request_class: *any_request_class,
            request_classes: request_classes.clone(),
        }),
        _ => return None,
    };
    record_signing_bytes(&GrantRecord {
        grant_id: "reissue-key".to_owned(),
        subject_user: record.subject_user.clone(),
        seat_device_uuid: record.seat_device_uuid.clone(),
        grant_class: class,
        binding,
        not_before_unix: 1,
        expires_at_unix: 2,
        use_count: None,
        human_in_loop: record.human_in_loop,
    })
    .ok()
}

/// Each field whose text differs, by bytes, in wire order.
fn field_changes(old: &GrantBaselineRecord, new: &GrantBaselineRecord) -> Vec<FieldChange> {
    let mut changes = Vec::new();
    let mut compare = |field: &str, old: String, new: String| {
        if old != new {
            changes.push(FieldChange {
                field: field.to_owned(),
                old,
                new,
            });
        }
    };
    compare(
        "subject_user",
        old.subject_user.clone(),
        new.subject_user.clone(),
    );
    compare(
        "seat",
        old.seat_device_uuid.clone(),
        new.seat_device_uuid.clone(),
    );
    compare("class", old.grant_class.clone(), new.grant_class.clone());
    compare(
        "not_before",
        old.not_before_unix.to_string(),
        new.not_before_unix.to_string(),
    );
    compare(
        "expires_at",
        old.expires_at_unix.to_string(),
        new.expires_at_unix.to_string(),
    );
    compare(
        "use_count",
        describe_uses(old.use_count),
        describe_uses(new.use_count),
    );
    compare(
        "human_in_loop",
        old.human_in_loop.to_string(),
        new.human_in_loop.to_string(),
    );
    match (&old.binding, &new.binding) {
        (
            StoredBinding::SshAdmission {
                dialer_device_uuids: old_dialers,
                target_services: old_services,
            },
            StoredBinding::SshAdmission {
                dialer_device_uuids: new_dialers,
                target_services: new_services,
            },
        ) => {
            compare(
                "dialer_device_uuids",
                describe(old_dialers),
                describe(new_dialers),
            );
            compare(
                "target_services",
                describe(old_services),
                describe(new_services),
            );
        }
        (StoredBinding::SshSigning { .. }, StoredBinding::SshSigning { .. }) => {
            for ((field, old), (_, new)) in signing_dimensions(&old.binding)
                .into_iter()
                .zip(signing_dimensions(&new.binding))
            {
                compare(field, old, new);
            }
        }
        (
            StoredBinding::InferenceEgress {
                provider_scopes: old_scopes,
                any_request_class: old_any,
                request_classes: old_classes,
            },
            StoredBinding::InferenceEgress {
                provider_scopes: new_scopes,
                any_request_class: new_any,
                request_classes: new_classes,
            },
        ) => {
            compare(
                "provider_scopes",
                describe_scopes(old_scopes),
                describe_scopes(new_scopes),
            );
            compare(
                "any_request_class",
                old_any.to_string(),
                new_any.to_string(),
            );
            compare(
                "request_classes",
                describe(old_classes),
                describe(new_classes),
            );
        }
        (old_binding, new_binding) => {
            compare(
                "binding",
                describe_binding(old_binding),
                describe_binding(new_binding),
            );
        }
    }
    changes
}

fn signing_dimensions(binding: &StoredBinding) -> Vec<(&'static str, String)> {
    let StoredBinding::SshSigning {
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
    } = binding
    else {
        return Vec::new();
    };
    vec![
        ("allow_self_requester", allow_self_requester.to_string()),
        ("requester_device_uuids", describe(requester_device_uuids)),
        ("key_fingerprints", describe(key_fingerprints)),
        ("kinds", describe(kinds)),
        ("any_user", any_user.to_string()),
        ("users", describe(users)),
        ("any_destination", any_destination.to_string()),
        (
            "dest_hostkey_fingerprints",
            describe(dest_hostkey_fingerprints),
        ),
        (
            "allow_unbound_destination",
            allow_unbound_destination.to_string(),
        ),
        ("sshsig_namespaces", describe(sshsig_namespaces)),
    ]
}

fn describe(list: &[String]) -> String {
    list.iter()
        .map(|value| describe_member(value))
        .collect::<Vec<_>>()
        .join(", ")
}

/// A list member as it reads in a field row: bare when it is printable
/// ASCII free of list syntax, else quoted with every other scalar escaped,
/// so a member boundary can never be forged.
fn describe_member(value: &str) -> String {
    const SYNTAX: &str = "\\\",;=[]";
    let bare = !value.is_empty()
        && value
            .chars()
            .all(|c| ('\u{21}'..='\u{7e}').contains(&c) && !SYNTAX.contains(c));
    if bare {
        return value.to_owned();
    }
    let mut escaped = String::from("\"");
    for c in value.chars() {
        match c {
            '"' => escaped.push_str("\\\""),
            '\\' => escaped.push_str("\\\\"),
            '\u{20}'..='\u{7e}' => escaped.push(c),
            _ => escaped.push_str(&format!("\\u{{{:X}}}", c as u32)),
        }
    }
    escaped.push('"');
    escaped
}

fn describe_uses(uses: Option<u32>) -> String {
    uses.map_or_else(|| "unbounded".to_owned(), |n| n.to_string())
}

fn describe_scopes(scopes: &[StoredProviderScope]) -> String {
    scopes
        .iter()
        .map(|scope| {
            format!(
                "{} any_endpoint_host={} endpoint_host={} any_model={} models=[{}]",
                describe_member(&scope.provider),
                scope.any_endpoint_host,
                describe_member(&scope.endpoint_host),
                scope.any_model,
                describe(&scope.models)
            )
        })
        .collect::<Vec<_>>()
        .join("; ")
}

fn describe_binding(binding: &StoredBinding) -> String {
    match binding {
        StoredBinding::SshAdmission {
            dialer_device_uuids,
            target_services,
        } => format!(
            "ssh-admission dialers=[{}] services=[{}]",
            describe(dialer_device_uuids),
            describe(target_services)
        ),
        StoredBinding::SshSigning { .. } => format!(
            "ssh-signing {}",
            signing_dimensions(binding)
                .into_iter()
                .map(|(field, value)| format!("{field}={value}"))
                .collect::<Vec<_>>()
                .join(" ")
        ),
        StoredBinding::InferenceEgress {
            provider_scopes,
            any_request_class,
            request_classes,
        } => format!(
            "inference-egress scopes=[{}] any_request_class={any_request_class} classes=[{}]",
            describe_scopes(provider_scopes),
            describe(request_classes)
        ),
    }
}
