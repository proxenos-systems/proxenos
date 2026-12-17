// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! The version-5 ceremony request and its strict decode.
//!
//! A port of the iOS app's `CeremonyRequest.swift`: the same checks in the
//! same order, so the first refusal, the one the approver reads, is the same
//! one. Decoding IS the validation: what decodes is what the screen renders
//! and what the signer signs. Baseline-dependent rules (membership,
//! tombstones, the epoch floor) are the engine's.
//!
//! Where this decode and iOS differ, it is stricter: the crate README's
//! decode table lists each difference, among them a key named twice, a
//! trailing comma, a non-UTF-8 file and a float literal for an integer.
//! Every grant record also passes through the signing crates' own builder.

use std::collections::HashSet;

use proxenos_grants::{
    Binding, InferenceEgressBindingV1, ProviderScopeV1, SshAdmissionBindingV1, SshSigningBindingV1,
};
use proxenos_mesh_cert::{RelayEntry, is_canonical_device_uuid, relay_set_input_errors};

use crate::grants;
use crate::json::{self, Json, Malformed, Object, Read};
use crate::request_error::RequestError;
use crate::text;

/// The only request version this crate accepts.
pub const SUPPORTED_VERSION: i64 = 5;

/// A decoded, validated version-5 ceremony request.
#[derive(Debug, Clone, PartialEq)]
pub struct CeremonyRequest {
    /// Always [`SUPPORTED_VERSION`] after decode; part of the digest domain.
    pub version: i64,
    /// The per-ceremony id: what tells a replay from a fresh re-mint.
    pub ceremony_id: String,
    /// The fleet's installed epoch: the anti-rollback floor.
    pub installed_epoch: u64,
    /// Members carried forward from the phone's baseline.
    pub existing: Vec<ExistingMember>,
    /// Members enrolling from zero; the phone allocates their uuids.
    pub new: Vec<NewMember>,
    /// The authorized-relay ceiling; empty is the LAN-only posture.
    pub relays: Vec<Relay>,
    /// The grant block.
    pub grants: Grants,
}

/// One `existing` member.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExistingMember {
    /// The canonical device uuid.
    pub uuid: String,
    /// The 32-byte Ed25519 endpoint id, hex.
    pub endpoint_id_hex: String,
    /// The 32-byte capability key, hex, or `None` for a member that holds
    /// none. Build with [`ExistingMember::new`], which reads `""` as `None`.
    pub capability_pubkey_hex: Option<String>,
}

impl ExistingMember {
    /// A member; an empty capability key is no key.
    pub fn new(uuid: &str, endpoint_id_hex: &str, capability_pubkey_hex: Option<&str>) -> Self {
        Self {
            uuid: uuid.to_owned(),
            endpoint_id_hex: endpoint_id_hex.to_owned(),
            capability_pubkey_hex: non_empty(capability_pubkey_hex),
        }
    }
}

/// One `new` member: keys and an optional proposed petname, never a uuid.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewMember {
    /// The 32-byte Ed25519 endpoint id, hex.
    pub endpoint_id_hex: String,
    /// The capability key, hex, or `None`. Build with [`NewMember::new`].
    pub capability_pubkey_hex: Option<String>,
    /// The composer's untrusted, editable naming suggestion.
    pub proposed_petname: Option<String>,
}

impl NewMember {
    /// A member; an empty capability key is no key.
    pub fn new(
        endpoint_id_hex: &str,
        capability_pubkey_hex: Option<&str>,
        proposed_petname: Option<&str>,
    ) -> Self {
        Self {
            endpoint_id_hex: endpoint_id_hex.to_owned(),
            capability_pubkey_hex: non_empty(capability_pubkey_hex),
            proposed_petname: proposed_petname.map(str::to_owned),
        }
    }

    /// The handle in refusals before an identity exists: the proposed
    /// petname, else the endpoint's first eight characters and an ellipsis.
    pub fn label(&self) -> String {
        match &self.proposed_petname {
            Some(petname) => petname.clone(),
            None => format!("{}…", text::prefix(&self.endpoint_id_hex, 8)),
        }
    }
}

/// One authorized relay.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Relay {
    /// The stable human handle.
    pub name: String,
    /// The canonical https URL: the enforcement key.
    pub url: String,
    /// Advisory region.
    pub region: Option<String>,
}

/// The grant block: a closed `op`.
#[derive(Debug, Clone, PartialEq)]
pub enum Grants {
    /// The grant plane is untouched.
    None,
    /// Sign a complete replacement set.
    Replace(GrantsReplace),
}

/// The `replace` body.
#[derive(Debug, Clone, PartialEq)]
pub struct GrantsReplace {
    /// The fleet's installed grant seq: the grant plane's floor.
    pub installed_seq: u64,
    /// The declared refresh cadence, if any.
    pub refresh_interval_secs: Option<u64>,
    /// The complete desired standing set, in request order.
    pub records: Vec<GrantRecord>,
}

/// The classes a request can name. `privileged-command` has no codec and
/// refuses at decode.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GrantClass {
    /// `ssh-admission`.
    SshAdmission,
    /// `ssh-signing`.
    SshSigning,
    /// `inference-egress`.
    InferenceEgress,
}

impl GrantClass {
    /// The wire name.
    pub fn as_str(self) -> &'static str {
        match self {
            GrantClass::SshAdmission => "ssh-admission",
            GrantClass::SshSigning => "ssh-signing",
            GrantClass::InferenceEgress => "inference-egress",
        }
    }

    /// The class named by `value`, if a request can name it.
    pub fn from_wire(value: &str) -> Option<Self> {
        match value {
            "ssh-admission" => Some(GrantClass::SshAdmission),
            "ssh-signing" => Some(GrantClass::SshSigning),
            "inference-egress" => Some(GrantClass::InferenceEgress),
            _ => None,
        }
    }

    /// The validity ceiling a seat honours, from `proxenos-grants`.
    pub fn max_validity_secs(self) -> u64 {
        proxenos_grants::class_max_validity_secs(self.registry_class())
    }

    pub(crate) fn registry_class(self) -> proxenos_grants::GrantClass {
        match self {
            GrantClass::SshAdmission => proxenos_grants::GrantClass::SshAdmission,
            GrantClass::SshSigning => proxenos_grants::GrantClass::SshSigning,
            GrantClass::InferenceEgress => proxenos_grants::GrantClass::InferenceEgress,
        }
    }
}

/// One desired standing grant, validated.
#[derive(Debug, Clone, PartialEq)]
pub struct GrantRecord {
    /// The ledger key.
    pub grant_id: String,
    /// The canonical user uuid.
    pub subject_user: String,
    /// The canonical seat device uuid.
    pub seat_device_uuid: String,
    /// The class; always the binding's variant.
    pub grant_class: GrantClass,
    /// The binding, as the `proxenos-grants` codec's types.
    pub binding: Binding,
    /// Window start, unix seconds.
    pub not_before_unix: u64,
    /// Window end, unix seconds.
    pub expires_at_unix: u64,
    /// The use budget; `None` is unbounded.
    pub use_count: Option<u32>,
    /// The human-in-loop mark.
    pub human_in_loop: bool,
}

fn non_empty(value: Option<&str>) -> Option<String> {
    value.filter(|text| !text.is_empty()).map(str::to_owned)
}

/// The proposed-petname bound: non-empty after trimming whitespace and
/// newlines, at most 64 UTF-8 bytes, every scalar passing the frozen
/// grant-v1 rule. `None` is acceptable; otherwise the reason. As given: no
/// normalization.
pub fn petname_error(petname: &str) -> Option<&'static str> {
    // Foundation's `.whitespacesAndNewlines` holds U+200B; `White_Space`,
    // which `char::is_whitespace` reads, does not. No other scalar differs.
    let trimmed = |c: char| c.is_whitespace() || c == '\u{200b}';
    if petname.chars().all(trimmed) {
        Some("empty after trim")
    } else if petname.len() > 64 {
        Some("longer than 64 UTF-8 bytes")
    } else if !proxenos_mesh_cert::grant_v1_string_has_allowed_scalars(petname) {
        Some("carries a scalar the frozen grant-v1 renderability rule refuses")
    } else {
        None
    }
}

impl From<Malformed> for RequestError {
    fn from(error: Malformed) -> Self {
        RequestError::Malformed {
            kind: error.kind,
            path: error.path,
        }
    }
}

/// Decode a request file's bytes, refusing exactly what iOS refuses (and the
/// few things listed in the module doc), first refusal first.
pub fn decode_request(bytes: &[u8]) -> Result<CeremonyRequest, RequestError> {
    let tree = json::parse(bytes).map_err(|_| RequestError::Malformed {
        kind: json::MalformedKind::Format,
        path: String::new(),
    })?;
    if let Some(key) = json::first_repeated_key(&tree) {
        return Err(RequestError::RepeatedKey(key.to_owned()));
    }
    decode_tree(&tree)
}

fn decode_tree(tree: &Json) -> Result<CeremonyRequest, RequestError> {
    let top = json::object(tree, "")?;
    let version = top
        .if_present("version", json::signed)?
        .ok_or(RequestError::Unversioned)?;
    if version != SUPPORTED_VERSION {
        return Err(RequestError::UnsupportedVersion(version));
    }
    let ceremony_id = top
        .if_present("ceremony_id", json::string)?
        .filter(|id| !id.is_empty())
        .ok_or(RequestError::MissingCeremonyId)?;
    let installed_epoch = top
        .if_present("installed_epoch", json::unsigned)?
        .ok_or(RequestError::MissingInstalledEpoch)?;
    let existing = top
        .if_present("existing", |value, path| list(value, path, read_existing))?
        .ok_or(RequestError::MissingExisting)?;
    let new = match top.get("new") {
        None | Some(Json::Null) => return Err(RequestError::MissingNew),
        Some(value) => {
            let path = top.path_of("new");
            json::array(value, &path)?
                .iter()
                .enumerate()
                .map(|(index, item)| read_new(item, &format!("{path}[{index}]")))
                .collect::<Result<Vec<_>, _>>()?
        }
    };
    if existing.is_empty() && new.is_empty() {
        return Err(RequestError::Empty);
    }
    check_members(&existing, &new)?;

    let relays = top
        .if_present("relays", |value, path| list(value, path, read_relay))?
        .ok_or(RequestError::MissingRelays)?;
    let entries: Vec<RelayEntry> = relays
        .iter()
        .map(|relay| RelayEntry {
            name: relay.name.clone(),
            url: relay.url.clone(),
            roles: 0,
            region: relay.region.clone().unwrap_or_default(),
        })
        .collect();
    if let Some((position, reason)) = relay_set_input_errors(&entries).into_iter().next() {
        return Err(RequestError::BadRelayEntry(position, reason));
    }

    let Some(grants_value) = top.get("grants") else {
        return Err(RequestError::MissingGrants);
    };
    let grants = grants::decode(grants_value, &top.path_of("grants"))?;
    Ok(CeremonyRequest {
        version,
        ceremony_id,
        installed_epoch,
        existing,
        new,
        relays,
        grants,
    })
}

fn list<T>(value: &Json, path: &str, read: fn(&Json, &str) -> Read<T>) -> Read<Vec<T>> {
    json::array(value, path)?
        .iter()
        .enumerate()
        .map(|(index, item)| read(item, &format!("{path}[{index}]")))
        .collect()
}

fn read_existing(value: &Json, path: &str) -> Read<ExistingMember> {
    let member = json::object(value, path)?;
    let uuid = member.required("uuid", json::string)?;
    let endpoint = member.required("endpoint_id", json::string)?;
    let capability = member.if_present("capability_pubkey", json::string)?;
    Ok(ExistingMember::new(&uuid, &endpoint, capability.as_deref()))
}

/// A `new` entry: the petname is read first, then a present `uuid` key
/// (even `null`) refuses by name before the keys are read.
fn read_new(value: &Json, path: &str) -> Result<NewMember, RequestError> {
    let member: Object<'_> = json::object(value, path)?;
    let petname = member.if_present("proposed_petname", json::string)?;
    if member.contains("uuid") {
        let label = petname.unwrap_or_else(|| "unnamed".to_owned());
        return Err(RequestError::NewCarriesUuid(label));
    }
    let endpoint = member.required("endpoint_id", json::string)?;
    let capability = member.if_present("capability_pubkey", json::string)?;
    Ok(NewMember::new(
        &endpoint,
        capability.as_deref(),
        petname.as_deref(),
    ))
}

fn read_relay(value: &Json, path: &str) -> Read<Relay> {
    let relay = json::object(value, path)?;
    Ok(Relay {
        name: relay.required("name", json::string)?,
        url: relay.required("url", json::string)?,
        region: relay.if_present("region", json::string)?,
    })
}

fn key_bytes(hex: &str) -> Option<Vec<u8>> {
    text::hex_decode(hex).filter(|bytes| bytes.len() == 32)
}

/// One member's key shapes and the slot rule; returns the lowercase
/// endpoint and capability (empty for none) for the uniqueness sets.
fn check_keys(
    label: &str,
    endpoint_hex: &str,
    capability_hex: Option<&str>,
) -> Result<(String, String), RequestError> {
    if key_bytes(endpoint_hex).is_none() {
        return Err(RequestError::BadEndpointId(label.to_owned()));
    }
    if capability_hex.is_some_and(|hex| key_bytes(hex).is_none()) {
        return Err(RequestError::BadCapabilityKey(label.to_owned()));
    }
    let endpoint = endpoint_hex.to_lowercase();
    let capability = capability_hex.unwrap_or_default().to_lowercase();
    if capability == endpoint {
        return Err(RequestError::CapabilityEqualsEndpoint(label.to_owned()));
    }
    Ok((endpoint, capability))
}

/// The member rules, in Swift's order: per `existing` member its uuid, key
/// shapes, then uuid, endpoint and capability uniqueness; per `new` member
/// its petname, key shapes, then endpoint and capability uniqueness. The
/// endpoint and capability sets span both arrays; an empty capability slot
/// is "no key" and never collides.
fn check_members(existing: &[ExistingMember], new: &[NewMember]) -> Result<(), RequestError> {
    let mut uuids = HashSet::new();
    let mut endpoints = HashSet::new();
    let mut capabilities = HashSet::new();
    let mut unique = |label: &str, endpoint: String, capability: String| {
        if !endpoints.insert(endpoint) {
            return Err(RequestError::DuplicateEndpointId(label.to_owned()));
        }
        if !capability.is_empty() && !capabilities.insert(capability) {
            return Err(RequestError::DuplicateCapabilityKey(label.to_owned()));
        }
        Ok(())
    };
    for member in existing {
        if !is_canonical_device_uuid(&member.uuid) {
            return Err(RequestError::NonCanonicalExistingUuid(member.uuid.clone()));
        }
        let (endpoint, capability) = check_keys(
            &member.uuid,
            &member.endpoint_id_hex,
            member.capability_pubkey_hex.as_deref(),
        )?;
        if !uuids.insert(member.uuid.as_str()) {
            return Err(RequestError::DuplicateUuid(member.uuid.clone()));
        }
        unique(&member.uuid, endpoint, capability)?;
    }
    for member in new {
        let label = member.label();
        if let Some(reason) = member.proposed_petname.as_deref().and_then(petname_error) {
            return Err(RequestError::BadPetname(label, reason.to_owned()));
        }
        let (endpoint, capability) = check_keys(
            &label,
            &member.endpoint_id_hex,
            member.capability_pubkey_hex.as_deref(),
        )?;
        unique(&label, endpoint, capability)?;
    }
    Ok(())
}

/// The binding as the request carries it, for the builders.
pub(crate) fn admission(dialers: Vec<String>, services: Vec<String>) -> Binding {
    Binding::SshAdmissionV1(SshAdmissionBindingV1 {
        dialer_device_uuids: dialers,
        target_services: services,
    })
}

pub(crate) fn signing(binding: SshSigningBindingV1) -> Binding {
    Binding::SshSigningV1(binding)
}

pub(crate) fn egress(
    scopes: Vec<ProviderScopeV1>,
    any_request_class: bool,
    request_classes: Vec<String>,
) -> Binding {
    Binding::InferenceEgressV1(InferenceEgressBindingV1 {
        provider_scopes: scopes,
        any_request_class,
        request_classes,
    })
}
