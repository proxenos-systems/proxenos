// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! The version-5 grant block's strict decode (the iOS app's
//! `CeremonyRequest.swift`, "The v5 grant-block decode").
//!
//! Inside the block every level refuses an unknown key by name, the
//! signer-owned fields (`seq`, `issued_at`, `scope_device_uuid`) with their
//! own reasons. iOS walks the keys in its dictionary's hash order, which
//! varies between launches; this decode walks them in document order, so
//! when one object carries two refused keys the named one may differ.
//!
//! The binding rules here are the approver-facing mirror with iOS's
//! messages. After them, every record is built through the signing crates
//! (`encode_binding`, `grant_record_signing_bytes`): what they refuse, this
//! decode refuses too, so the screen never shows a record that cannot be
//! signed. The decode refuses a superset of what iOS refuses, never less.

use std::collections::HashSet;
use std::net::Ipv6Addr;

use proxenos_grants::{Binding, ProviderScopeV1, SshSigningBindingV1, encode_binding};
use proxenos_mesh_cert::{
    GRANT_INFERENCE_EGRESS_PROFILE_V1, GRANT_SSH_ADMISSION_PROFILE_V1,
    GRANT_SSH_SIGNING_PROFILE_V1, GrantRecordPayload, grant_record_signing_bytes,
    grant_v1_string_has_allowed_scalars, is_canonical_device_uuid, is_canonical_grant_id,
};

use crate::json::{self, Json, Object};
use crate::request::{self, GrantClass, GrantRecord, Grants, GrantsReplace};
use crate::request_error::RequestError;
use crate::text;

/// Every integer in a request must be exactly representable in a JSON
/// number.
const JSON_SAFE_MAX: u64 = (1 << 53) - 1;
const MAX_RECORDS: usize = 1024;
const SIGN_KINDS: [&str; 2] = ["userauth", "sshsig"];
const REQUEST_CLASSES: [&str; 4] = ["small", "mid", "large", "frontier"];
const TARGET_SERVICES: [&str; 1] = ["ssh"];
const MAX_STRING_BYTES: usize = proxenos_grants::binding::BINDING_MAX_STRING_BYTES;
const MAX_SET_LEN: usize = proxenos_grants::binding::BINDING_MAX_SET_LEN;
const MAX_TOTAL_ROWS: usize = proxenos_grants::binding::BINDING_MAX_TOTAL_ROWS;

type Decoded<T> = Result<T, RequestError>;

/// Refuse a key outside `allowed`, the signer-owned ones by intent.
fn refuse_unknown_keys(object: &Object<'_>, allowed: &[&str], context: &str) -> Decoded<()> {
    for key in object.keys() {
        if allowed.contains(&key) {
            continue;
        }
        return Err(match key {
            "seq" => RequestError::GrantSeqSmuggled(context.to_owned()),
            "issued_at" | "issued_at_unix" => {
                RequestError::GrantIssuedAtSmuggled(context.to_owned())
            }
            "scope_device_uuid" => RequestError::GrantScopeSmuggled(context.to_owned()),
            _ => RequestError::GrantsUnknownField(context.to_owned(), key.to_owned()),
        });
    }
    Ok(())
}

fn missing_field(context: &str, key: &str) -> RequestError {
    RequestError::GrantsMissingField(context.to_owned(), key.to_owned())
}

/// `decodeIfPresent(UInt64)`, absent or `null` refused by name, then the
/// JSON-safe ceiling.
fn json_safe_u64(object: &Object<'_>, key: &str, context: &str) -> Decoded<u64> {
    let value = object
        .if_present(key, json::unsigned)?
        .ok_or_else(|| missing_field(context, key))?;
    if value > JSON_SAFE_MAX {
        return Err(RequestError::IntegerNotJsonSafe(
            context.to_owned(),
            key.to_owned(),
        ));
    }
    Ok(value)
}

fn required_string(object: &Object<'_>, key: &str, context: &str) -> Decoded<String> {
    object
        .if_present(key, json::string)?
        .ok_or_else(|| missing_field(context, key))
}

fn required_bool(object: &Object<'_>, key: &str, context: &str) -> Decoded<bool> {
    object
        .if_present(key, json::boolean)?
        .ok_or_else(|| missing_field(context, key))
}

fn required_strings(object: &Object<'_>, key: &str, context: &str) -> Decoded<Vec<String>> {
    object
        .if_present(key, json::strings)?
        .ok_or_else(|| missing_field(context, key))
}

/// Decode the `grants` value.
pub(crate) fn decode(value: &Json, path: &str) -> Decoded<Grants> {
    let block = json::object(value, path)?;
    let op = block
        .if_present("op", json::string)?
        .ok_or(RequestError::MissingGrantOp)?;
    match op.as_str() {
        "none" => {
            refuse_unknown_keys(&block, &["op"], "grants")?;
            Ok(Grants::None)
        }
        "replace" => {
            refuse_unknown_keys(
                &block,
                &["op", "installed_seq", "refresh_interval_secs", "records"],
                "grants",
            )?;
            let installed_seq = json_safe_u64(&block, "installed_seq", "grants")?;
            let refresh_interval_secs = if block.contains("refresh_interval_secs") {
                let value = json_safe_u64(&block, "refresh_interval_secs", "grants")?;
                if value == 0 {
                    return Err(RequestError::ZeroRefreshInterval);
                }
                Some(value)
            } else {
                None
            };
            let records = match block.get("records") {
                None | Some(Json::Null) => return Err(missing_field("grants", "records")),
                Some(records) => {
                    let path = block.path_of("records");
                    json::array(records, &path)?
                        .iter()
                        .enumerate()
                        .map(|(index, item)| decode_record(item, &format!("{path}[{index}]")))
                        .collect::<Decoded<Vec<_>>>()?
                }
            };
            if records.len() > MAX_RECORDS {
                return Err(RequestError::TooManyGrantRecords(records.len()));
            }
            let mut ids = HashSet::new();
            if let Some(record) = records.iter().find(|record| !ids.insert(&record.grant_id)) {
                return Err(RequestError::DuplicateGrantId(record.grant_id.clone()));
            }
            // After every record's iOS checks, so a refusal iOS has is still
            // the one named.
            for record in &records {
                if let Err(reason) = record_signing_bytes(record) {
                    return Err(RequestError::MintRefusesGrant(
                        record.grant_id.clone(),
                        reason,
                    ));
                }
            }
            Ok(Grants::Replace(GrantsReplace {
                installed_seq,
                refresh_interval_secs,
                records,
            }))
        }
        _ => Err(RequestError::UnknownGrantOp(op)),
    }
}

/// The composer's grant-id grammar with iOS's per-reason text; `None` when
/// canonical. The verdict is `proxenos_mesh_cert::is_canonical_grant_id`'s
/// (a table row pins the two agree); only the reason is chosen here.
pub fn grant_id_error(id: &str) -> Option<&'static str> {
    if is_canonical_grant_id(id) {
        return None;
    }
    let bytes = id.as_bytes();
    let alphanumeric = |byte: u8| byte.is_ascii_lowercase() || byte.is_ascii_digit();
    Some(if bytes.is_empty() {
        "empty"
    } else if bytes.len() > 128 {
        "longer than 128 bytes"
    } else if !bytes
        .iter()
        .all(|byte| alphanumeric(*byte) || *byte == b'-')
    {
        "only lowercase ASCII alphanumerics and hyphens are allowed"
    } else if !bytes.first().copied().is_some_and(alphanumeric)
        || !bytes.last().copied().is_some_and(alphanumeric)
    {
        "must start and end with an alphanumeric"
    } else {
        "no doubled hyphens"
    })
}

fn decode_record(value: &Json, path: &str) -> Decoded<GrantRecord> {
    let record = json::object(value, path)?;
    // The id first, so every later refusal can name the grant.
    let grant_id = record
        .if_present("grant_id", json::string)?
        .ok_or_else(|| missing_field("a grant record", "grant_id"))?;
    if let Some(reason) = grant_id_error(&grant_id) {
        return Err(RequestError::BadGrantId(grant_id, reason.to_owned()));
    }
    let context = format!("grant {grant_id}");
    refuse_unknown_keys(
        &record,
        &[
            "grant_id",
            "subject_user",
            "seat_device_uuid",
            "class",
            "binding",
            "not_before_unix",
            "expires_at_unix",
            "use_count",
            "human_in_loop",
        ],
        &context,
    )?;
    let subject_user = required_string(&record, "subject_user", &context)?;
    if !is_canonical_device_uuid(&subject_user) {
        return Err(RequestError::NonCanonicalGrantSubject(
            grant_id,
            subject_user,
        ));
    }
    let seat = required_string(&record, "seat_device_uuid", &context)?;
    if !is_canonical_device_uuid(&seat) {
        return Err(RequestError::NonCanonicalGrantSeat(grant_id, seat));
    }
    let class_name = required_string(&record, "class", &context)?;
    let Some(grant_class) = GrantClass::from_wire(&class_name) else {
        if class_name == "privileged-command" {
            return Err(RequestError::GrantClassHasNoCodec(grant_id));
        }
        return Err(RequestError::UnknownGrantClass(grant_id, class_name));
    };
    let not_before = json_safe_u64(&record, "not_before_unix", &context)?;
    let expires_at = json_safe_u64(&record, "expires_at_unix", &context)?;
    if expires_at <= not_before {
        return Err(RequestError::BadGrantWindow(
            grant_id,
            format!(
                "expires_at_unix ({expires_at}) must be strictly after not_before_unix \
                 ({not_before})"
            ),
        ));
    }
    let ceiling = grant_class.max_validity_secs();
    if expires_at - not_before > ceiling {
        return Err(RequestError::BadGrantWindow(
            grant_id,
            format!(
                "the {}s window exceeds the {class_name} class ceiling of {ceiling}s",
                expires_at - not_before
            ),
        ));
    }
    let use_count = if record.contains("use_count") {
        let value = json_safe_u64(&record, "use_count", &context)?;
        if value == 0 {
            return Err(RequestError::ZeroGrantUseCount(grant_id));
        }
        let Ok(bounded) = u32::try_from(value) else {
            return Err(RequestError::UseCountBeyondBudgetRange(grant_id));
        };
        Some(bounded)
    } else {
        None
    };
    let Some(human_in_loop) = record.if_present("human_in_loop", json::boolean)? else {
        return Err(RequestError::MissingHumanInLoop(grant_id));
    };
    let Some(binding_value) = record.get("binding") else {
        return Err(missing_field(&context, "binding"));
    };
    let binding_object = json::object(binding_value, &record.path_of("binding"))?;
    let binding = decode_binding(&binding_object, grant_class, &grant_id)?;

    Ok(GrantRecord {
        grant_id,
        subject_user,
        seat_device_uuid: seat,
        grant_class,
        binding,
        not_before_unix: not_before,
        expires_at_unix: expires_at,
        use_count,
        human_in_loop,
    })
}

/// The record's signing bytes through the signing crates, as the iOS shim
/// builds them at sign: `encode_binding` validates and canonicalizes, and
/// `grant_record_signing_bytes` checks the header and labels the bytes.
pub(crate) fn record_signing_bytes(record: &GrantRecord) -> Result<Vec<u8>, String> {
    let profile = match record.grant_class {
        GrantClass::SshAdmission => GRANT_SSH_ADMISSION_PROFILE_V1,
        GrantClass::SshSigning => GRANT_SSH_SIGNING_PROFILE_V1,
        GrantClass::InferenceEgress => GRANT_INFERENCE_EGRESS_PROFILE_V1,
    };
    let binding = encode_binding(&record.binding).map_err(|error| error.to_string())?;
    let payload = GrantRecordPayload {
        format_version: profile.format_version(),
        grant_id: record.grant_id.clone(),
        subject_user: record.subject_user.clone(),
        seat_device_uuid: record.seat_device_uuid.clone(),
        class: profile.class(),
        binding,
        not_before_unix: record.not_before_unix,
        expires_at_unix: record.expires_at_unix,
        use_count: record.use_count,
        human_in_loop: record.human_in_loop,
    };
    grant_record_signing_bytes(profile, payload).map_err(|error| error.to_string())
}

fn decode_binding(object: &Object<'_>, class: GrantClass, grant: &str) -> Decoded<Binding> {
    let context = format!("grant {grant} binding");
    match class {
        GrantClass::SshAdmission => {
            refuse_unknown_keys(
                object,
                &["dialer_device_uuids", "target_services"],
                &context,
            )?;
            let dialers = required_strings(object, "dialer_device_uuids", &context)?;
            let services = required_strings(object, "target_services", &context)?;
            check_uuid_set(&dialers, "dialer_device_uuids", true, grant)?;
            check_set(&services, "target_services", true, grant)?;
            check_vocabulary(&services, &TARGET_SERVICES, "target_services", grant)?;
            Ok(request::admission(dialers, services))
        }
        GrantClass::SshSigning => {
            refuse_unknown_keys(
                object,
                &[
                    "allow_self_requester",
                    "requester_device_uuids",
                    "key_fingerprints",
                    "kinds",
                    "any_user",
                    "users",
                    "any_destination",
                    "dest_hostkey_fingerprints",
                    "allow_unbound_destination",
                    "sshsig_namespaces",
                ],
                &context,
            )?;
            let binding = SshSigningBindingV1 {
                allow_self_requester: required_bool(object, "allow_self_requester", &context)?,
                requester_device_uuids: required_strings(
                    object,
                    "requester_device_uuids",
                    &context,
                )?,
                key_fingerprints: required_strings(object, "key_fingerprints", &context)?,
                kinds: required_strings(object, "kinds", &context)?,
                any_user: required_bool(object, "any_user", &context)?,
                users: required_strings(object, "users", &context)?,
                any_destination: required_bool(object, "any_destination", &context)?,
                dest_hostkey_fingerprints: required_strings(
                    object,
                    "dest_hostkey_fingerprints",
                    &context,
                )?,
                allow_unbound_destination: required_bool(
                    object,
                    "allow_unbound_destination",
                    &context,
                )?,
                sshsig_namespaces: required_strings(object, "sshsig_namespaces", &context)?,
            };
            validate_signing(&binding, grant)?;
            Ok(request::signing(binding))
        }
        GrantClass::InferenceEgress => {
            refuse_unknown_keys(
                object,
                &["provider_scopes", "any_request_class", "request_classes"],
                &context,
            )?;
            let Some(scopes_value) = object.get("provider_scopes") else {
                return Err(missing_field(&context, "provider_scopes"));
            };
            let scope_context = format!("grant {grant} provider scope");
            let scopes_path = object.path_of("provider_scopes");
            let mut scopes = Vec::new();
            for (index, item) in json::array(scopes_value, &scopes_path)?.iter().enumerate() {
                let scope = json::object(item, &format!("{scopes_path}[{index}]"))?;
                refuse_unknown_keys(
                    &scope,
                    &[
                        "provider",
                        "any_endpoint_host",
                        "endpoint_host",
                        "any_model",
                        "models",
                    ],
                    &scope_context,
                )?;
                scopes.push(ProviderScopeV1 {
                    provider: required_string(&scope, "provider", &scope_context)?,
                    any_endpoint_host: required_bool(&scope, "any_endpoint_host", &scope_context)?,
                    endpoint_host: required_string(&scope, "endpoint_host", &scope_context)?,
                    any_model: required_bool(&scope, "any_model", &scope_context)?,
                    models: required_strings(&scope, "models", &scope_context)?,
                });
            }
            let any_request_class = required_bool(object, "any_request_class", &context)?;
            let request_classes = required_strings(object, "request_classes", &context)?;
            validate_egress(&scopes, any_request_class, &request_classes, grant)?;
            Ok(request::egress(scopes, any_request_class, request_classes))
        }
    }
}

/// Sorted strictly ascending by UTF-8 bytes, bounded, members non-empty,
/// within the string ceiling and passing the frozen scalar rule.
fn check_set(set: &[String], field: &str, required: bool, grant: &str) -> Decoded<()> {
    if required && set.is_empty() {
        return Err(RequestError::EmptyBindingDimension(
            grant.to_owned(),
            field.to_owned(),
        ));
    }
    if set.len() > MAX_SET_LEN {
        return Err(RequestError::BindingSetTooLarge(
            grant.to_owned(),
            field.to_owned(),
        ));
    }
    let mut previous: Option<&str> = None;
    for member in set {
        if member.is_empty() || member.len() > MAX_STRING_BYTES {
            return Err(RequestError::MalformedBinding(
                grant.to_owned(),
                format!(
                    "{field} member {}… is empty or over {MAX_STRING_BYTES} bytes",
                    text::prefix(member, 24)
                ),
            ));
        }
        if !grant_v1_string_has_allowed_scalars(member) {
            return Err(RequestError::MalformedBinding(
                grant.to_owned(),
                format!("{field} member carries a scalar the frozen rule refuses"),
            ));
        }
        if previous.is_some_and(|previous| previous.as_bytes() >= member.as_bytes()) {
            return Err(RequestError::UnsortedBindingSet(
                grant.to_owned(),
                field.to_owned(),
            ));
        }
        previous = Some(member);
    }
    Ok(())
}

fn check_uuid_set(set: &[String], field: &str, required: bool, grant: &str) -> Decoded<()> {
    check_set(set, field, required, grant)?;
    if let Some(member) = set.iter().find(|member| !is_canonical_device_uuid(member)) {
        return Err(RequestError::MalformedBinding(
            grant.to_owned(),
            format!("{field} member {member} is not a canonical device UUID"),
        ));
    }
    Ok(())
}

/// An `any` flag and its set: mutually exclusive, jointly exhaustive.
fn check_wildcard(any: bool, set: &[String], field: &str, grant: &str) -> Decoded<()> {
    match (any, set.is_empty()) {
        (true, true) => Ok(()),
        (false, false) => check_set(set, field, true, grant),
        (true, false) => Err(RequestError::AmbiguousWildcard(
            grant.to_owned(),
            field.to_owned(),
        )),
        (false, true) => Err(RequestError::EmptyBindingDimension(
            grant.to_owned(),
            field.to_owned(),
        )),
    }
}

/// Swift interpolates the vocabulary array as its description:
/// `["small", "mid", "large", "frontier"]`.
fn check_vocabulary(set: &[String], vocabulary: &[&str], field: &str, grant: &str) -> Decoded<()> {
    if let Some(member) = set
        .iter()
        .find(|member| !vocabulary.contains(&member.as_str()))
    {
        let listed = vocabulary
            .iter()
            .map(|word| format!("\"{word}\""))
            .collect::<Vec<_>>()
            .join(", ");
        return Err(RequestError::MalformedBinding(
            grant.to_owned(),
            format!("{field} value {member} is outside the closed vocabulary [{listed}]"),
        ));
    }
    Ok(())
}

/// An OpenSSH SHA-256 fingerprint: `SHA256:` and exactly 43 unpadded base64
/// characters whose last sextet's two low bits are zero.
fn check_fingerprints(set: &[String], grant: &str) -> Decoded<()> {
    fn sextet(byte: u8) -> Option<u8> {
        match byte {
            b'A'..=b'Z' => Some(byte - b'A'),
            b'a'..=b'z' => Some(byte - b'a' + 26),
            b'0'..=b'9' => Some(byte - b'0' + 52),
            b'+' => Some(62),
            b'/' => Some(63),
            _ => None,
        }
    }
    for fingerprint in set {
        let ok = fingerprint.strip_prefix("SHA256:").is_some_and(|b64| {
            let bytes = b64.as_bytes();
            bytes.len() == 43
                && bytes.iter().all(|byte| sextet(*byte).is_some())
                && sextet(bytes[42]).is_some_and(|last| last & 0b11 == 0)
        });
        if !ok {
            return Err(RequestError::BadFingerprint(
                grant.to_owned(),
                fingerprint.clone(),
            ));
        }
    }
    Ok(())
}

/// The composition triple on a pinned endpoint host: lowercase; none of
/// `/ @ [ ]` or whitespace; `:` only in an IPv6 literal. iOS compares
/// Characters (grapheme clusters); this compares scalars, so a mark combined
/// onto one of `/ @ [ ] :` still refuses here. Marked whitespace refuses on
/// both: Swift's `isWhitespace` reads a Character's first scalar. `Ipv6Addr`
/// takes fewer spellings than iOS's `inet_pton` (the crate README's table).
fn check_endpoint_host(host: &str, grant: &str) -> Decoded<()> {
    let refuse = |reason: String| Err(RequestError::BadEndpointHost(grant.to_owned(), reason));
    if host.bytes().any(|byte| byte.is_ascii_uppercase()) {
        return refuse(format!(
            "{host} carries uppercase — the seat derives lowercase"
        ));
    }
    if host
        .chars()
        .any(|c| matches!(c, '/' | '@' | '[' | ']') || c.is_whitespace())
    {
        return refuse(format!(
            "{host} carries a scheme/userinfo/bracket/whitespace byte — the seat derives the \
             bare host only"
        ));
    }
    if host.contains(':') && host.parse::<Ipv6Addr>().is_err() {
        return refuse(format!(
            "{host} carries a colon but is not an IPv6 literal — a port is never part of the \
             derived host"
        ));
    }
    Ok(())
}

/// The ssh-signing kind-scoped rules (`SshSigningBindingV1::validate`'s
/// mirror).
fn validate_signing(binding: &SshSigningBindingV1, grant: &str) -> Decoded<()> {
    if !binding.allow_self_requester && binding.requester_device_uuids.is_empty() {
        return Err(RequestError::EmptyBindingDimension(
            grant.to_owned(),
            "requester".to_owned(),
        ));
    }
    check_uuid_set(
        &binding.requester_device_uuids,
        "requester_device_uuids",
        false,
        grant,
    )?;
    check_set(&binding.key_fingerprints, "key_fingerprints", true, grant)?;
    check_fingerprints(&binding.key_fingerprints, grant)?;
    check_set(&binding.kinds, "kinds", true, grant)?;
    check_vocabulary(&binding.kinds, &SIGN_KINDS, "kinds", grant)?;

    let userauth = binding.kinds.iter().any(|kind| kind == "userauth");
    let sshsig = binding.kinds.iter().any(|kind| kind == "sshsig");
    if userauth {
        check_wildcard(binding.any_user, &binding.users, "users", grant)?;
        if !binding.any_destination
            && binding.dest_hostkey_fingerprints.is_empty()
            && !binding.allow_unbound_destination
        {
            return Err(RequestError::EmptyBindingDimension(
                grant.to_owned(),
                "destination".to_owned(),
            ));
        }
        if binding.any_destination && !binding.dest_hostkey_fingerprints.is_empty() {
            return Err(RequestError::AmbiguousWildcard(
                grant.to_owned(),
                "destination".to_owned(),
            ));
        }
        check_set(
            &binding.dest_hostkey_fingerprints,
            "dest_hostkey_fingerprints",
            false,
            grant,
        )?;
        check_fingerprints(&binding.dest_hostkey_fingerprints, grant)?;
    } else if binding.any_user
        || !binding.users.is_empty()
        || binding.any_destination
        || !binding.dest_hostkey_fingerprints.is_empty()
        || binding.allow_unbound_destination
    {
        return Err(RequestError::MalformedBinding(
            grant.to_owned(),
            "userauth-scoped dimensions on a grant whose kinds do not cover userauth would \
             render as constraints that constrain nothing"
                .to_owned(),
        ));
    }
    if sshsig {
        check_set(&binding.sshsig_namespaces, "sshsig_namespaces", true, grant)?;
    } else if !binding.sshsig_namespaces.is_empty() {
        return Err(RequestError::MalformedBinding(
            grant.to_owned(),
            "sshsig_namespaces on a grant whose kinds do not cover sshsig".to_owned(),
        ));
    }
    let rows = binding.requester_device_uuids.len()
        + binding.key_fingerprints.len()
        + binding.kinds.len()
        + binding.users.len()
        + binding.dest_hostkey_fingerprints.len()
        + binding.sshsig_namespaces.len();
    if rows > MAX_TOTAL_ROWS {
        return Err(RequestError::TooManyBindingRows(grant.to_owned()));
    }
    Ok(())
}

/// The inference-egress scope-pair and ordering rules
/// (`InferenceEgressBindingV1::validate`'s mirror).
fn validate_egress(
    scopes: &[ProviderScopeV1],
    any_request_class: bool,
    request_classes: &[String],
    grant: &str,
) -> Decoded<()> {
    if scopes.is_empty() {
        return Err(RequestError::EmptyBindingDimension(
            grant.to_owned(),
            "provider_scopes".to_owned(),
        ));
    }
    if scopes.len() > MAX_SET_LEN {
        return Err(RequestError::BindingSetTooLarge(
            grant.to_owned(),
            "provider_scopes".to_owned(),
        ));
    }
    let mut previous: Option<(&[u8], bool, &[u8])> = None;
    for scope in scopes {
        if scope.provider.is_empty()
            || scope.provider.len() > MAX_STRING_BYTES
            || !grant_v1_string_has_allowed_scalars(&scope.provider)
        {
            return Err(RequestError::MalformedBinding(
                grant.to_owned(),
                format!(
                    "provider {} is empty, oversized, or unrenderable",
                    text::prefix(&scope.provider, 24)
                ),
            ));
        }
        match (scope.any_endpoint_host, scope.endpoint_host.is_empty()) {
            (true, true) => {}
            (false, false) => {
                if scope.endpoint_host.len() > MAX_STRING_BYTES
                    || !grant_v1_string_has_allowed_scalars(&scope.endpoint_host)
                {
                    return Err(RequestError::MalformedBinding(
                        grant.to_owned(),
                        "endpoint_host is oversized or unrenderable".to_owned(),
                    ));
                }
                check_endpoint_host(&scope.endpoint_host, grant)?;
            }
            (true, false) => {
                return Err(RequestError::AmbiguousWildcard(
                    grant.to_owned(),
                    "endpoint_host".to_owned(),
                ));
            }
            (false, true) => {
                return Err(RequestError::EmptyBindingDimension(
                    grant.to_owned(),
                    "endpoint_host".to_owned(),
                ));
            }
        }
        // One scope per (provider, host), in canonical order: provider
        // bytes, then a pinned host before the any-host scope, then host
        // bytes.
        let key = (
            scope.provider.as_bytes(),
            scope.any_endpoint_host,
            scope.endpoint_host.as_bytes(),
        );
        if let Some(previous) = previous {
            let ascending = previous.0 < key.0
                || (previous.0 == key.0
                    && ((!previous.1 && key.1) || (previous.1 == key.1 && previous.2 < key.2)));
            if !ascending {
                return Err(RequestError::UnsortedBindingSet(
                    grant.to_owned(),
                    "provider_scopes".to_owned(),
                ));
            }
        }
        previous = Some(key);
        check_wildcard(scope.any_model, &scope.models, "models", grant)?;
    }
    check_wildcard(any_request_class, request_classes, "request_classes", grant)?;
    if !any_request_class {
        check_vocabulary(request_classes, &REQUEST_CLASSES, "request_classes", grant)?;
    }
    let rows = scopes.len()
        + scopes.iter().map(|scope| scope.models.len()).sum::<usize>()
        + request_classes.len();
    if rows > MAX_TOTAL_ROWS {
        return Err(RequestError::TooManyBindingRows(grant.to_owned()));
    }
    Ok(())
}
