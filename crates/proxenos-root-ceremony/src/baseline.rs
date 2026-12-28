// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! The phone's own record of what it last signed, and its anchor.
//!
//! A port of the iOS app's `Baseline.swift`, its JSON form included: the
//! same key names as Swift's synthesized `Codable` (`lastSignedEpoch`,
//! `signedRequestDigests`, the binding as `{"sshAdmission": {...}}`), every
//! optional field absent when `None`, never `null`. Compatible, not
//! byte-identical: Swift's encoder leaves key order unspecified and writes
//! `/` as `\/`; this crate writes keys sorted and `/` plain, and each side
//! reads the other's output to an equal value, but for the iOS record's key
//! history (README). Storage is the caller's.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Deserializer, Serialize};

use crate::request::{GrantRecord, Relay};

/// The stored baseline.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Baseline {
    /// The epoch this phone last signed; 0 before its first ceremony.
    pub last_signed_epoch: u64,
    /// The membership it last signed.
    pub members: Vec<Member>,
    /// The replay ledger: canonical digest → the epoch it signed as (0 is
    /// the recovery rebuild's "epoch unknown").
    pub signed_request_digests: BTreeMap<String, u64>,
    /// The relay ceiling it last signed; `None` on a record from before
    /// relays existed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub relays: Option<Vec<StoredRelay>>,
    /// Local names by device uuid; never signed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub petnames: Option<BTreeMap<String, String>>,
    /// Retired identities.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tombstones: Option<Vec<Tombstone>>,
    /// The grant plane's record; `None` before any grant set was signed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub grants: Option<GrantPlaneBaseline>,
    /// Subject user ids this phone has signed, with the seq that first
    /// carried each (as a decimal string): the NEW-user badge's memory.
    #[serde(
        default,
        rename = "knownUserIDs",
        skip_serializing_if = "Option::is_none"
    )]
    pub known_user_ids: Option<BTreeMap<String, String>>,
}

/// A signed member. `name` holds the device uuid (the key kept its old
/// name so every stored record still reads).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Member {
    /// The device uuid.
    pub name: String,
    /// The endpoint id, hex.
    #[serde(rename = "endpoint_id")]
    pub endpoint_id_hex: String,
    /// The capability key, hex; `None` for none (a stored `""` reads as
    /// `None`, as in Swift).
    #[serde(
        rename = "capability_pubkey",
        default,
        deserialize_with = "empty_is_none",
        skip_serializing_if = "Option::is_none"
    )]
    pub capability_pubkey_hex: Option<String>,
}

impl Member {
    /// A member; an empty capability key is no key.
    pub fn new(name: &str, endpoint_id_hex: &str, capability_pubkey_hex: Option<&str>) -> Self {
        Self {
            name: name.to_owned(),
            endpoint_id_hex: endpoint_id_hex.to_owned(),
            capability_pubkey_hex: capability_pubkey_hex
                .filter(|key| !key.is_empty())
                .map(str::to_owned),
        }
    }
}

fn empty_is_none<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Option<String>, D::Error> {
    Ok(Option::<String>::deserialize(deserializer)?.filter(|key| !key.is_empty()))
}

/// A relay as stored: the request's shape.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StoredRelay {
    /// The handle.
    pub name: String,
    /// The URL.
    pub url: String,
    /// The advisory region.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub region: Option<String>,
}

impl From<&Relay> for StoredRelay {
    fn from(relay: &Relay) -> Self {
        Self {
            name: relay.name.clone(),
            url: relay.url.clone(),
            region: relay.region.clone(),
        }
    }
}

impl From<&StoredRelay> for Relay {
    fn from(relay: &StoredRelay) -> Self {
        Self {
            name: relay.name.clone(),
            url: relay.url.clone(),
            region: relay.region.clone(),
        }
    }
}

/// A retired identity, with the local name it last bore.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Tombstone {
    /// The retired device uuid.
    pub uuid: String,
    /// Its last local name, if any.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_petname: Option<String>,
}

/// The grant plane's record.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GrantPlaneBaseline {
    /// The seq this phone last signed.
    pub last_signed_seq: u64,
    /// The standing set it last signed, sorted by grant id bytes.
    pub records: Vec<GrantBaselineRecord>,
    /// That set's declared cadence.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub refresh_interval_secs: Option<u64>,
    /// That set's issue instant.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_issued_at_unix: Option<u64>,
    /// Set when the record was rebuilt from the anchor: the inventory is
    /// lost and removals cannot be shown.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rebuilt_from_anchor_at_seq: Option<u64>,
    /// Ids that left the standing set, with the seq that revoked each.
    #[serde(
        default,
        rename = "revokedIDs",
        skip_serializing_if = "Option::is_none"
    )]
    pub revoked_ids: Option<BTreeMap<String, u64>>,
}

/// A grant as the baseline remembers it: the semantic fields, its class as
/// the wire string (a later build's class still reads).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GrantBaselineRecord {
    /// The ledger key.
    #[serde(rename = "grantID")]
    pub grant_id: String,
    /// The subject user uuid.
    pub subject_user: String,
    /// The seat device uuid.
    #[serde(rename = "seatDeviceUUID")]
    pub seat_device_uuid: String,
    /// The class's wire string.
    pub grant_class: String,
    /// The binding.
    pub binding: StoredBinding,
    /// Window start.
    pub not_before_unix: u64,
    /// Window end.
    pub expires_at_unix: u64,
    /// The use budget.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub use_count: Option<u32>,
    /// The human-in-loop mark.
    pub human_in_loop: bool,
}

/// One provider scope as stored.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StoredProviderScope {
    /// The provider.
    pub provider: String,
    /// Any endpoint host.
    pub any_endpoint_host: bool,
    /// The pinned host, empty when any.
    pub endpoint_host: String,
    /// Any model.
    pub any_model: bool,
    /// The models.
    pub models: Vec<String>,
}

/// The binding as stored: Swift's enum with associated values, encoded as
/// `{"<case>": {<labels>}}`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum StoredBinding {
    /// ssh-admission.
    #[serde(rename = "sshAdmission", rename_all = "camelCase")]
    SshAdmission {
        /// Dialer device uuids.
        #[serde(rename = "dialerDeviceUUIDs")]
        dialer_device_uuids: Vec<String>,
        /// Target services.
        target_services: Vec<String>,
    },
    /// ssh-signing.
    #[serde(rename = "sshSigning", rename_all = "camelCase")]
    SshSigning {
        /// The seat itself may request.
        allow_self_requester: bool,
        /// Requester device uuids.
        #[serde(rename = "requesterDeviceUUIDs")]
        requester_device_uuids: Vec<String>,
        /// Key fingerprints.
        key_fingerprints: Vec<String>,
        /// Sign kinds.
        kinds: Vec<String>,
        /// Any user.
        any_user: bool,
        /// Users.
        users: Vec<String>,
        /// Any destination.
        any_destination: bool,
        /// Destination host-key fingerprints.
        dest_hostkey_fingerprints: Vec<String>,
        /// Unbound destinations allowed.
        allow_unbound_destination: bool,
        /// sshsig namespaces.
        sshsig_namespaces: Vec<String>,
    },
    /// inference-egress.
    #[serde(rename = "inferenceEgress", rename_all = "camelCase")]
    InferenceEgress {
        /// Provider scopes.
        provider_scopes: Vec<StoredProviderScope>,
        /// Any request class.
        any_request_class: bool,
        /// Request classes.
        request_classes: Vec<String>,
    },
}

impl From<&GrantRecord> for GrantBaselineRecord {
    fn from(record: &GrantRecord) -> Self {
        use proxenos_grants::Binding;
        let binding = match &record.binding {
            Binding::SshAdmissionV1(b) => StoredBinding::SshAdmission {
                dialer_device_uuids: b.dialer_device_uuids.clone(),
                target_services: b.target_services.clone(),
            },
            Binding::SshSigningV1(b) => StoredBinding::SshSigning {
                allow_self_requester: b.allow_self_requester,
                requester_device_uuids: b.requester_device_uuids.clone(),
                key_fingerprints: b.key_fingerprints.clone(),
                kinds: b.kinds.clone(),
                any_user: b.any_user,
                users: b.users.clone(),
                any_destination: b.any_destination,
                dest_hostkey_fingerprints: b.dest_hostkey_fingerprints.clone(),
                allow_unbound_destination: b.allow_unbound_destination,
                sshsig_namespaces: b.sshsig_namespaces.clone(),
            },
            Binding::InferenceEgressV1(b) => StoredBinding::InferenceEgress {
                provider_scopes: b
                    .provider_scopes
                    .iter()
                    .map(|scope| StoredProviderScope {
                        provider: scope.provider.clone(),
                        any_endpoint_host: scope.any_endpoint_host,
                        endpoint_host: scope.endpoint_host.clone(),
                        any_model: scope.any_model,
                        models: scope.models.clone(),
                    })
                    .collect(),
                any_request_class: b.any_request_class,
                request_classes: b.request_classes.clone(),
            },
        };
        Self {
            grant_id: record.grant_id.clone(),
            subject_user: record.subject_user.clone(),
            seat_device_uuid: record.seat_device_uuid.clone(),
            grant_class: record.grant_class.as_str().to_owned(),
            binding,
            not_before_unix: record.not_before_unix,
            expires_at_unix: record.expires_at_unix,
            use_count: record.use_count,
            human_in_loop: record.human_in_loop,
        }
    }
}

/// The monotonic quantities a regressed record must not fall below,
/// stored apart from the baseline (decision 16's anchor).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BaselineAnchor {
    /// The epoch high-water.
    pub last_signed_epoch: u64,
    /// Every replay-ledger key ever recorded.
    pub signed_request_digest_keys: BTreeSet<String>,
    /// Every retired uuid ever recorded.
    #[serde(rename = "tombstoneUUIDs")]
    pub tombstone_uuids: BTreeSet<String>,
    /// The grant-seq high-water.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_signed_grant_seq: Option<u64>,
}

impl BaselineAnchor {
    /// The anchor of a phone that has signed nothing.
    pub fn empty() -> Self {
        Self {
            last_signed_epoch: 0,
            signed_request_digest_keys: BTreeSet::new(),
            tombstone_uuids: BTreeSet::new(),
            last_signed_grant_seq: None,
        }
    }

    /// Why `baseline` went backwards against this anchor, or `None`.
    pub fn regression(&self, baseline: &Baseline) -> Option<String> {
        if baseline.last_signed_epoch < self.last_signed_epoch {
            return Some(format!(
                "last-signed epoch went backwards ({} < the recorded high-water {})",
                baseline.last_signed_epoch, self.last_signed_epoch
            ));
        }
        let baseline_seq = baseline
            .grants
            .as_ref()
            .map_or(0, |grants| grants.last_signed_seq);
        if let Some(anchor_seq) = self
            .last_signed_grant_seq
            .filter(|anchor_seq| baseline_seq < *anchor_seq)
        {
            return Some(format!(
                "the last-signed grant seq went backwards ({baseline_seq} < the recorded \
                 high-water {anchor_seq})"
            ));
        }
        let lost = self
            .signed_request_digest_keys
            .iter()
            .filter(|key| !baseline.signed_request_digests.contains_key(*key))
            .count();
        if lost > 0 {
            return Some(format!(
                "the replay ledger lost {lost} recorded entr(ies) — a rolled-back ledger \
                 re-arms replay"
            ));
        }
        let held: BTreeSet<&str> = baseline
            .tombstones
            .iter()
            .flatten()
            .map(|tombstone| tombstone.uuid.as_str())
            .collect();
        let lost = self
            .tombstone_uuids
            .iter()
            .filter(|uuid| !held.contains(uuid.as_str()))
            .count();
        if lost > 0 {
            return Some(format!(
                "the tombstone set lost {lost} retired identit(ies) — a shrunken tombstone set \
                 re-arms identity reuse"
            ));
        }
        None
    }

    /// The anchor advanced by `baseline`: every quantity by union or max.
    pub fn advanced(&self, baseline: &Baseline) -> Self {
        let mut keys = self.signed_request_digest_keys.clone();
        keys.extend(baseline.signed_request_digests.keys().cloned());
        let mut uuids = self.tombstone_uuids.clone();
        uuids.extend(
            baseline
                .tombstones
                .iter()
                .flatten()
                .map(|tombstone| tombstone.uuid.clone()),
        );
        let baseline_seq = baseline
            .grants
            .as_ref()
            .map(|grants| grants.last_signed_seq);
        Self {
            last_signed_epoch: self.last_signed_epoch.max(baseline.last_signed_epoch),
            signed_request_digest_keys: keys,
            tombstone_uuids: uuids,
            last_signed_grant_seq: [self.last_signed_grant_seq, baseline_seq]
                .into_iter()
                .flatten()
                .max(),
        }
    }
}

/// The JSON a store writes: keys sorted, `/` unescaped, optional fields
/// absent.
pub fn baseline_to_json(baseline: &Baseline) -> Vec<u8> {
    sorted_json(baseline)
}

/// Read a stored baseline, Swift's output included. The caller must run
/// [`BaselineAnchor::regression`] against the stored anchor before it uses the
/// value.
pub fn baseline_from_json(bytes: &[u8]) -> Result<Baseline, serde_json::Error> {
    serde_json::from_slice(bytes)
}

/// The anchor's JSON, as [`baseline_to_json`].
pub fn anchor_to_json(anchor: &BaselineAnchor) -> Vec<u8> {
    sorted_json(anchor)
}

/// Read a stored anchor.
pub fn anchor_from_json(bytes: &[u8]) -> Result<BaselineAnchor, serde_json::Error> {
    serde_json::from_slice(bytes)
}

/// Through `serde_json::Value`, whose objects are sorted maps in this
/// workspace's build (no `preserve_order`).
fn sorted_json<T: Serialize>(value: &T) -> Vec<u8> {
    let tree = serde_json::to_value(value).expect("plain strings, integers and maps serialize");
    serde_json::to_vec(&tree).expect("a JSON value serializes")
}
