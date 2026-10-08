// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC
//! Compose-side grant machinery for ceremony-request v5 (gortyn/1.1 Chunk E).
//!
//! The composer is untrusted by design — the phone's baseline diff is the
//! gate — so everything here is CONVENIENCE that catches mistakes before the
//! AirDrop, plus the one rule that is genuinely the composer's to enforce:
//! the narrow-only in-place edit, through the production
//! [`proxenos_grants::mint_compare`] (its first production caller; spike gate
//! G5's honesty note closes here).
//!
//! Parsing is strict on purpose: every level refuses an unknown key by name
//! (a typo'd optional key that silently vanished would compose a DIFFERENT
//! authorization than the operator wrote), the signer-owned fields (`seq`,
//! `issued_at`, `scope_device_uuid`) refuse by PRESENCE with their own
//! messages, and every binding is built through the production codecs —
//! [`encode_binding`] validates and canonicalizes, so what the manifest
//! carries in operator order is emitted in exactly the canonical order the
//! phone will accept and the crate will sign.

use std::collections::{HashMap, HashSet};

use anyhow::{Context, anyhow, bail};
use prost::Message as _;
use proxenos_grants::{
    Binding, GrantClass, InferenceEgressBindingV1, ProviderScopeV1, SshAdmissionBindingV1,
    SshSigningBindingV1, canonical_endpoint_host, class_max_validity_secs, decode_binding,
    encode_binding, mint_compare,
};
use proxenos_mesh_cert::{
    GRANT_SET_MAX_RECORDS, GrantRecordPayload, GrantSet, GrantSetPayload, VerifiedGrantRecord,
    resolve_grant_profile, resolve_mint_current_grant_profile,
};

/// The rail-wide integer ceiling: every integer in a ceremony request must be
/// exactly representable in a JSON number (the `GRANT_SET_MAX_SEQ` reasoning
/// applied to the whole rail — a value a JS-family reader would silently
/// round is a value two readers can disagree about).
const JSON_SAFE_MAX: u64 = (1 << 53) - 1;

/// One desired standing grant, parsed strictly from the operator's manifest.
/// The binding is stored in its CANONICAL form (post encode/decode round
/// trip), so rendering and comparison both read exactly what will be signed.
#[derive(Debug, Clone)]
pub struct GrantRecordRow {
    pub grant_id: String,
    pub subject_user: String,
    pub seat_device_uuid: String,
    pub class: GrantClass,
    pub binding: Binding,
    pub not_before_unix: u64,
    pub expires_at_unix: u64,
    pub use_count: Option<u32>,
    pub human_in_loop: bool,
}

/// The operator's grants manifest (`--grants <file>`): the COMPLETE desired
/// standing set — revocation is by omission, never a delta.
#[derive(Debug, Clone)]
pub struct GrantsManifest {
    pub refresh_interval_secs: Option<u64>,
    pub records: Vec<GrantRecordRow>,
}

/// The v5 request's `grants` block, typed. `installed_seq` is stamped from
/// the installed artifact by the CLI — it is not a manifest field, exactly as
/// `installed_epoch` is not.
#[derive(Debug, Clone)]
pub enum GrantsBlock {
    /// A membership-only ceremony: the grant plane is structurally untouched
    /// (no set signed; the phone's `lastSignedSeq` does not move).
    None,
    /// Sign a complete replacement set at the phone's `last_signed_seq + 1`.
    Replace {
        installed_seq: u64,
        refresh_interval_secs: Option<u64>,
        records: Vec<GrantRecordRow>,
    },
}

impl GrantsBlock {
    /// Render the v5 `grants` value. The `op` discriminant is REQUIRED and
    /// closed — never null, never absence-as-meaning.
    pub fn to_v5_json(&self) -> serde_json::Value {
        match self {
            Self::None => serde_json::json!({ "op": "none" }),
            Self::Replace {
                installed_seq,
                refresh_interval_secs,
                records,
            } => {
                let mut block = serde_json::json!({
                    "op": "replace",
                    "installed_seq": installed_seq,
                    "records": records.iter().map(GrantRecordRow::to_v5_json).collect::<Vec<_>>(),
                });
                if let Some(secs) = refresh_interval_secs {
                    block
                        .as_object_mut()
                        .expect("block is an object")
                        .insert("refresh_interval_secs".into(), (*secs).into());
                }
                block
            }
        }
    }
}

impl GrantRecordRow {
    /// Render one v5 record object. Every key mirrors its
    /// [`GrantRecordPayload`] / binding-struct field name exactly (one JSON
    /// key per prost tag); `use_count` is omitted when absent (the
    /// `region`/`proposed_petname` precedent); the binding arrays are the
    /// CANONICAL order — the composer canonicalizes, so the phone (which
    /// refuses unsorted input rather than sorting) never sees operator order.
    pub fn to_v5_json(&self) -> serde_json::Value {
        let mut record = serde_json::json!({
            "grant_id": self.grant_id,
            "subject_user": self.subject_user,
            "seat_device_uuid": self.seat_device_uuid,
            "class": self.class.as_str(),
            "binding": binding_to_v5_json(&self.binding),
            "not_before_unix": self.not_before_unix,
            "expires_at_unix": self.expires_at_unix,
            "human_in_loop": self.human_in_loop,
        });
        if let Some(uses) = self.use_count {
            record
                .as_object_mut()
                .expect("record is an object")
                .insert("use_count".into(), uses.into());
        }
        record
    }

    /// The mint-shape payload for this row — what the phone's FFI builds from
    /// the same fields (format version stamped from the mint-current profile).
    pub fn to_payload(&self) -> anyhow::Result<GrantRecordPayload> {
        let profile = resolve_mint_current_grant_profile(self.class.discriminant())
            .map_err(|e| anyhow!("grant {:?}: {e}", self.grant_id))?;
        Ok(GrantRecordPayload {
            format_version: profile.format_version(),
            grant_id: self.grant_id.clone(),
            subject_user: self.subject_user.clone(),
            seat_device_uuid: self.seat_device_uuid.clone(),
            class: self.class.discriminant(),
            binding: encode_binding(&self.binding)
                .map_err(|e| anyhow!("grant {:?}: binding: {e}", self.grant_id))?,
            not_before_unix: self.not_before_unix,
            expires_at_unix: self.expires_at_unix,
            use_count: self.use_count,
            human_in_loop: self.human_in_loop,
        })
    }
}

/// Render one signature-verified record for the ceremony's offline semantic
/// read-back. The record's lower bound is a guaranteed-live instant for every
/// verified non-empty window; entering through that instant preserves the
/// [`VerifiedGrantRecord::valid_at`] gate without pretending that read-back is
/// an authorization decision at the operator's current wall clock.
///
/// The opaque binding is decoded through the production class/profile codec.
/// A binding that the codec refuses makes the whole record unrenderable: a
/// partial record would hide an authorization dimension from the operator.
pub fn verified_record_to_json(record: &VerifiedGrantRecord) -> anyhow::Result<serde_json::Value> {
    let current = record
        .valid_at(record.not_before_unix())
        .ok_or_else(|| anyhow!("verified grant {:?} has no live instant", record.grant_id()))?;
    let class = GrantClass::from_discriminant(current.class())
        .map_err(|e| anyhow!("grant {:?}: class: {e}", current.grant_id()))?;
    let binding = decode_binding(current.profile(), current.binding())
        .map_err(|e| anyhow!("grant {:?}: binding: {e}", current.grant_id()))?;

    Ok(serde_json::json!({
        "grant_id": current.grant_id(),
        "subject_user": current.subject_user(),
        "seat_device_uuid": current.seat_device_uuid(),
        "class": class.as_str(),
        "binding": binding_to_v5_json(&binding),
        "not_before_unix": current.not_before_unix(),
        "expires_at_unix": current.expires_at_unix(),
        "use_count": current.use_count(),
        "human_in_loop": current.human_in_loop(),
    }))
}

fn binding_to_v5_json(binding: &Binding) -> serde_json::Value {
    match binding {
        Binding::SshAdmissionV1(b) => serde_json::json!({
            "dialer_device_uuids": b.dialer_device_uuids,
            "target_services": b.target_services,
        }),
        Binding::SshSigningV1(b) => serde_json::json!({
            "allow_self_requester": b.allow_self_requester,
            "requester_device_uuids": b.requester_device_uuids,
            "key_fingerprints": b.key_fingerprints,
            "kinds": b.kinds,
            "any_user": b.any_user,
            "users": b.users,
            "any_destination": b.any_destination,
            "dest_hostkey_fingerprints": b.dest_hostkey_fingerprints,
            "allow_unbound_destination": b.allow_unbound_destination,
            "sshsig_namespaces": b.sshsig_namespaces,
        }),
        Binding::InferenceEgressV1(b) => serde_json::json!({
            "provider_scopes": b.provider_scopes.iter().map(|s| serde_json::json!({
                "provider": s.provider,
                "any_endpoint_host": s.any_endpoint_host,
                "endpoint_host": s.endpoint_host,
                "any_model": s.any_model,
                "models": s.models,
            })).collect::<Vec<_>>(),
            "any_request_class": b.any_request_class,
            "request_classes": b.request_classes,
        }),
    }
}

// --- strict JSON plumbing -------------------------------------------------

/// The signer-owned fields, refused by PRESENCE wherever they appear: the
/// phone stamps `seq` (baseline + 1), its own clock, and — one set per fleet
/// — no scope at all. A manifest carrying one is a composer trying to steer
/// the signer.
const SMUGGLED_FIELDS: &[(&str, &str)] = &[
    (
        "seq",
        "the signer owns the sequence (baseline + 1); a composer never carries one",
    ),
    ("issued_at", "the phone stamps its own clock"),
    ("issued_at_unix", "the phone stamps its own clock"),
    (
        "scope_device_uuid",
        "one set per fleet is the composed default; a scoped set is the format's escape hatch, \
         not a manifest field",
    ),
];

/// Refuse unknown keys by name — with the smuggled signer-owned fields called
/// out with their own reasons, since those are refusals of INTENT rather than
/// of spelling.
fn check_keys(
    obj: &serde_json::Map<String, serde_json::Value>,
    allowed: &[&str],
    where_: &str,
) -> anyhow::Result<()> {
    for key in obj.keys() {
        if allowed.contains(&key.as_str()) {
            continue;
        }
        if let Some((_, why)) = SMUGGLED_FIELDS.iter().find(|(name, _)| name == key) {
            bail!("{where_}: field {key:?} refused: {why}");
        }
        bail!("{where_}: unknown field {key:?} (a typo here would compose a different grant)");
    }
    Ok(())
}

fn as_object<'v>(
    v: &'v serde_json::Value,
    where_: &str,
) -> anyhow::Result<&'v serde_json::Map<String, serde_json::Value>> {
    v.as_object()
        .ok_or_else(|| anyhow!("{where_}: expected an object"))
}

fn required<'v>(
    obj: &'v serde_json::Map<String, serde_json::Value>,
    key: &str,
    where_: &str,
) -> anyhow::Result<&'v serde_json::Value> {
    obj.get(key)
        .ok_or_else(|| anyhow!("{where_}: required field {key:?} is absent"))
}

fn json_safe_u64(v: &serde_json::Value, key: &str, where_: &str) -> anyhow::Result<u64> {
    let n = v
        .as_u64()
        .ok_or_else(|| anyhow!("{where_}: {key} must be a non-negative integer, got {v}"))?;
    if n > JSON_SAFE_MAX {
        bail!("{where_}: {key} = {n} exceeds 2^53-1 — not JSON-safe (rail-wide integer rule)");
    }
    Ok(n)
}

fn string_field(
    obj: &serde_json::Map<String, serde_json::Value>,
    key: &str,
    where_: &str,
) -> anyhow::Result<String> {
    Ok(required(obj, key, where_)?
        .as_str()
        .ok_or_else(|| anyhow!("{where_}: {key} must be a string"))?
        .to_owned())
}

fn bool_field(
    obj: &serde_json::Map<String, serde_json::Value>,
    key: &str,
    where_: &str,
) -> anyhow::Result<bool> {
    required(obj, key, where_)?
        .as_bool()
        .ok_or_else(|| anyhow!("{where_}: {key} must be a boolean (never defaulted)"))
}

fn string_array(
    obj: &serde_json::Map<String, serde_json::Value>,
    key: &str,
    where_: &str,
) -> anyhow::Result<Vec<String>> {
    required(obj, key, where_)?
        .as_array()
        .ok_or_else(|| anyhow!("{where_}: {key} must be an array"))?
        .iter()
        .map(|v| {
            v.as_str()
                .map(str::to_owned)
                .ok_or_else(|| anyhow!("{where_}: {key} members must be strings, got {v}"))
        })
        .collect()
}

/// The composer's grant_id convenience mirror of the canonical grammar
/// (`[a-z0-9]+(?:-[a-z0-9]+)*`, ≤ 128 bytes) — the crate re-enforces
/// authoritatively at mint.
fn grant_id_error(id: &str) -> Option<&'static str> {
    if id.is_empty() {
        return Some("empty");
    }
    if id.len() > 128 {
        return Some("longer than 128 bytes");
    }
    let alnum = |b: u8| b.is_ascii_lowercase() || b.is_ascii_digit();
    if !id.bytes().all(|b| alnum(b) || b == b'-') {
        return Some("only lowercase ASCII alphanumerics and hyphens are allowed");
    }
    if !alnum(id.as_bytes()[0]) || !alnum(*id.as_bytes().last().expect("non-empty")) {
        return Some("must start and end with an alphanumeric");
    }
    if id.contains("--") {
        return Some("no doubled hyphens");
    }
    None
}

// --- the manifest ----------------------------------------------------------

/// Parse and validate the operator's grants manifest. Strict at every level;
/// every binding goes through the production codec round trip
/// ([`encode_binding`] → [`decode_binding`]) so the stored form is canonical;
/// every pinned inference-egress host is checked against
/// [`canonical_endpoint_host`] refuse-with-suggestion (the arming-runbook §2
/// triple — the mismatch class that renders as a perfectly correct grant and
/// is a silent, total hosted-inference outage).
pub fn parse_grants_manifest(bytes: &[u8]) -> anyhow::Result<GrantsManifest> {
    let top: serde_json::Value =
        serde_json::from_slice(bytes).context("grants manifest is not JSON")?;
    let obj = as_object(&top, "grants manifest")?;
    check_keys(
        obj,
        &["records", "refresh_interval_secs"],
        "grants manifest",
    )?;

    let refresh_interval_secs = match obj.get("refresh_interval_secs") {
        None => None,
        Some(v) => {
            let secs = json_safe_u64(v, "refresh_interval_secs", "grants manifest")?;
            if secs == 0 {
                bail!(
                    "grants manifest: refresh_interval_secs = 0 declares every set stale at \
                     birth — omit the field for no declared cadence"
                );
            }
            Some(secs)
        }
    };

    let rows_json = required(obj, "records", "grants manifest")?
        .as_array()
        .ok_or_else(|| anyhow!("grants manifest: records must be an array"))?;
    if rows_json.len() > GRANT_SET_MAX_RECORDS {
        bail!(
            "grants manifest: {} records exceed the set ceiling of {GRANT_SET_MAX_RECORDS}",
            rows_json.len()
        );
    }

    let mut records = Vec::with_capacity(rows_json.len());
    let mut seen_ids = HashSet::new();
    for (index, row) in rows_json.iter().enumerate() {
        let record = parse_record(row, index)?;
        if !seen_ids.insert(record.grant_id.clone()) {
            bail!(
                "grants manifest: duplicate grant_id {:?} — ids are the ledger key and the \
                 revocation reference, so a duplicate refuses the whole import",
                record.grant_id
            );
        }
        records.push(record);
    }
    Ok(GrantsManifest {
        refresh_interval_secs,
        records,
    })
}

fn parse_record(row: &serde_json::Value, index: usize) -> anyhow::Result<GrantRecordRow> {
    let where_ = format!("records[{index}]");
    let obj = as_object(row, &where_)?;
    check_keys(
        obj,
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
        &where_,
    )?;

    let grant_id = string_field(obj, "grant_id", &where_)?;
    if let Some(reason) = grant_id_error(&grant_id) {
        bail!("{where_}: grant_id {grant_id:?}: {reason}");
    }
    let where_ = format!("grant {grant_id:?}");

    let subject_user = string_field(obj, "subject_user", &where_)?;
    if !proxenos_mesh_cert::is_canonical_device_uuid(&subject_user) {
        bail!("{where_}: subject_user {subject_user:?} is not the canonical UUID form");
    }
    let seat_device_uuid = string_field(obj, "seat_device_uuid", &where_)?;
    if !proxenos_mesh_cert::is_canonical_device_uuid(&seat_device_uuid) {
        bail!("{where_}: seat_device_uuid {seat_device_uuid:?} is not the canonical UUID form");
    }

    let class_str = string_field(obj, "class", &where_)?;
    let class = match class_str.as_str() {
        "ssh-admission" => GrantClass::SshAdmission,
        "ssh-signing" => GrantClass::SshSigning,
        "inference-egress" => GrantClass::InferenceEgress,
        "privileged-command" => bail!(
            "{where_}: class \"privileged-command\" has no binding codec — nothing to render \
             means nothing a human can approve"
        ),
        other => bail!("{where_}: unknown class {other:?}"),
    };

    let not_before_unix = json_safe_u64(
        required(obj, "not_before_unix", &where_)?,
        "not_before_unix",
        &where_,
    )?;
    let expires_at_unix = json_safe_u64(
        required(obj, "expires_at_unix", &where_)?,
        "expires_at_unix",
        &where_,
    )?;
    if expires_at_unix <= not_before_unix {
        bail!(
            "{where_}: expires_at_unix ({expires_at_unix}) must be strictly after \
             not_before_unix ({not_before_unix})"
        );
    }
    let ceiling = class_max_validity_secs(class);
    if expires_at_unix - not_before_unix > ceiling {
        bail!(
            "{where_}: validity window of {}s exceeds the {} class ceiling of {ceiling}s",
            expires_at_unix - not_before_unix,
            class.as_str(),
        );
    }

    let use_count = match obj.get("use_count") {
        None => None,
        Some(v) => {
            let n = json_safe_u64(v, "use_count", &where_)?;
            if n == 0 {
                bail!("{where_}: use_count = 0 authorizes nothing — omit the field for unbounded");
            }
            Some(
                u32::try_from(n).map_err(|_| {
                    anyhow!("{where_}: use_count = {n} exceeds the u32 budget range")
                })?,
            )
        }
    };
    let human_in_loop = bool_field(obj, "human_in_loop", &where_)?;

    let binding = parse_binding(required(obj, "binding", &where_)?, class, &where_)?;

    Ok(GrantRecordRow {
        grant_id,
        subject_user,
        seat_device_uuid,
        class,
        binding,
        not_before_unix,
        expires_at_unix,
        use_count,
        human_in_loop,
    })
}

fn parse_binding(
    v: &serde_json::Value,
    class: GrantClass,
    where_: &str,
) -> anyhow::Result<Binding> {
    let obj = as_object(v, &format!("{where_}: binding"))?;
    let where_ = format!("{where_}: binding");
    let built = match class {
        GrantClass::SshAdmission => {
            check_keys(obj, &["dialer_device_uuids", "target_services"], &where_)?;
            Binding::SshAdmissionV1(SshAdmissionBindingV1 {
                dialer_device_uuids: string_array(obj, "dialer_device_uuids", &where_)?,
                target_services: string_array(obj, "target_services", &where_)?,
            })
        }
        GrantClass::SshSigning => {
            check_keys(
                obj,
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
                &where_,
            )?;
            Binding::SshSigningV1(SshSigningBindingV1 {
                allow_self_requester: bool_field(obj, "allow_self_requester", &where_)?,
                requester_device_uuids: string_array(obj, "requester_device_uuids", &where_)?,
                key_fingerprints: string_array(obj, "key_fingerprints", &where_)?,
                kinds: string_array(obj, "kinds", &where_)?,
                any_user: bool_field(obj, "any_user", &where_)?,
                users: string_array(obj, "users", &where_)?,
                any_destination: bool_field(obj, "any_destination", &where_)?,
                dest_hostkey_fingerprints: string_array(obj, "dest_hostkey_fingerprints", &where_)?,
                allow_unbound_destination: bool_field(obj, "allow_unbound_destination", &where_)?,
                sshsig_namespaces: string_array(obj, "sshsig_namespaces", &where_)?,
            })
        }
        GrantClass::InferenceEgress => {
            check_keys(
                obj,
                &["provider_scopes", "any_request_class", "request_classes"],
                &where_,
            )?;
            let scopes = required(obj, "provider_scopes", &where_)?
                .as_array()
                .ok_or_else(|| anyhow!("{where_}: provider_scopes must be an array"))?
                .iter()
                .enumerate()
                .map(|(i, scope)| {
                    let sw = format!("{where_}: provider_scopes[{i}]");
                    let sobj = as_object(scope, &sw)?;
                    check_keys(
                        sobj,
                        &[
                            "provider",
                            "any_endpoint_host",
                            "endpoint_host",
                            "any_model",
                            "models",
                        ],
                        &sw,
                    )?;
                    Ok(ProviderScopeV1 {
                        provider: string_field(sobj, "provider", &sw)?,
                        any_endpoint_host: bool_field(sobj, "any_endpoint_host", &sw)?,
                        endpoint_host: string_field(sobj, "endpoint_host", &sw)?,
                        any_model: bool_field(sobj, "any_model", &sw)?,
                        models: string_array(sobj, "models", &sw)?,
                    })
                })
                .collect::<anyhow::Result<Vec<_>>>()?;
            Binding::InferenceEgressV1(InferenceEgressBindingV1 {
                provider_scopes: scopes,
                any_request_class: bool_field(obj, "any_request_class", &where_)?,
                request_classes: string_array(obj, "request_classes", &where_)?,
            })
        }
        GrantClass::PrivilegedCommand => unreachable!("refused at class parse"),
    };

    // The endpoint_host lint — BEFORE canonicalization, against the values as
    // the operator wrote them, so the suggestion points at the offending text.
    if let Binding::InferenceEgressV1(b) = &built {
        for scope in &b.provider_scopes {
            if scope.any_endpoint_host {
                continue;
            }
            match canonical_endpoint_host(&scope.endpoint_host) {
                None => bail!(
                    "{where_}: endpoint_host {:?}: no host is derivable — compose the \
                     arming-runbook §2 canonical form (host only, lowercase, no port)",
                    scope.endpoint_host
                ),
                Some(canonical) if canonical != scope.endpoint_host => bail!(
                    "{where_}: endpoint_host {:?} is not the form the seat derives from its \
                     registered endpoint_url — use {canonical:?} (a one-character disagreement \
                     is a silent, total hosted-inference outage)",
                    scope.endpoint_host
                ),
                Some(_) => {}
            }
        }
    }

    // The production codec round trip: validates, and hands back the
    // canonical form (sorted sets, canonical scope order) that rendering and
    // signing both read.
    let profile = resolve_mint_current_grant_profile(class.discriminant())
        .map_err(|e| anyhow!("{where_}: {e}"))?;
    let bytes = encode_binding(&built).map_err(|e| anyhow!("{where_}: {e}"))?;
    decode_binding(profile, &bytes).map_err(|e| anyhow!("{where_}: {e}"))
}

// --- the installed artifact + the narrow-only edit rule --------------------

/// Structural decode of an installed `grant-set.bin` for COMPOSE:
/// `(seq, record payloads)` — the [`super::ceremony::installed_members`]
/// twin. Deliberately VERIFICATION-FREE: the composer is untrusted by design,
/// the phone's baseline diff and the seat's verifier are the gates; compose
/// only needs the floor (`seq`) and the parents for the narrow-only rule.
pub fn installed_grant_records(bytes: &[u8]) -> anyhow::Result<(u64, Vec<GrantRecordPayload>)> {
    let set =
        GrantSet::decode(bytes).map_err(|e| anyhow!("installed grant set does not decode: {e}"))?;
    let payload = GrantSetPayload::decode(set.payload.as_slice())
        .map_err(|e| anyhow!("installed grant-set payload does not decode: {e}"))?;
    let records = payload
        .records
        .iter()
        .map(|record| {
            GrantRecordPayload::decode(record.payload.as_slice())
                .map_err(|e| anyhow!("installed grant record does not decode: {e}"))
        })
        .collect::<anyhow::Result<Vec<_>>>()?;
    Ok((payload.seq, records))
}

/// The narrow-only in-place edit rule — `mint_compare`'s production seat.
///
/// An edited record whose `grant_id` exists in the installed set is legal iff
/// it is a pure narrowing of the installed record; ANY widening must be
/// expressed as omit-the-old-id + add-a-new-id, so a CHANGED row on the
/// phone's diff can never be a well-behaved composer's widening. (A hostile
/// composer's widened CHANGED row still renders field-level old → new — the
/// human sees it; this rule is about keeping the honest path unambiguous.)
pub fn enforce_narrow_only(
    rows: &[GrantRecordRow],
    installed: &[GrantRecordPayload],
) -> anyhow::Result<()> {
    let by_id: HashMap<&str, &GrantRecordPayload> = installed
        .iter()
        .map(|payload| (payload.grant_id.as_str(), payload))
        .collect();
    for row in rows {
        let Some(parent) = by_id.get(row.grant_id.as_str()) else {
            continue;
        };
        let child_profile = resolve_mint_current_grant_profile(row.class.discriminant())
            .map_err(|e| anyhow!("grant {:?}: {e}", row.grant_id))?;
        let parent_profile = resolve_grant_profile(parent.class, parent.format_version)
            .map_err(|e| anyhow!("installed grant {:?}: {e}", parent.grant_id))?;
        let child = row.to_payload()?;
        mint_compare(child_profile, &child, parent_profile, parent).map_err(|e| {
            anyhow!(
                "grant {:?}: an in-place edit of an installed grant must be a pure narrowing \
                 (mint_compare {e:?}: {e}); express a widening by omitting the old id and \
                 adding a NEW id, so the approver sees a revocation and an addition",
                row.grant_id
            )
        })?;
    }
    Ok(())
}

/// Compose-side mirror of the engine's membership rule: every grant names a
/// seat that is in this ceremony's `existing` set (a grant on a `new` member
/// is inexpressible — it has no uuid yet; a seat outside the ceremony would
/// refuse engine-side on the phone).
pub fn check_seats_in_existing(
    rows: &[GrantRecordRow],
    existing: &[(String, String, String)],
) -> anyhow::Result<()> {
    for row in rows {
        if !existing
            .iter()
            .any(|(uuid, _, _)| *uuid == row.seat_device_uuid)
        {
            bail!(
                "grant {:?}: seat {} is not among the ceremony's existing members — the \
                 phone's engine refuses a grant naming a seat outside the ceremony; carry the \
                 seat with --existing or drop the record",
                row.grant_id,
                row.seat_device_uuid
            );
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    const SEAT: &str = "00000000-0000-4000-8000-000000005ea7";
    const PEER: &str = "00000000-0000-4000-8000-00000000bee2";
    const USER: &str = "123e4567-e89b-12d3-a456-426614174000";
    const KEY_FP: &str = "SHA256:AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA";
    const NOW: u64 = 1_800_000_000;
    const DAY: u64 = 24 * 3600;

    fn egress_record(id: &str) -> serde_json::Value {
        json!({
            "grant_id": id,
            "subject_user": USER,
            "seat_device_uuid": SEAT,
            "class": "inference-egress",
            "binding": {
                "provider_scopes": [{
                    "provider": "openai_compatible",
                    "any_endpoint_host": false,
                    "endpoint_host": "api.groq.com",
                    "any_model": false,
                    // Deliberately operator-unsorted: the composer
                    // canonicalizes through the production codec.
                    "models": ["zeta", "alpha"],
                }],
                "any_request_class": false,
                "request_classes": ["mid", "small"],
            },
            "not_before_unix": NOW,
            "expires_at_unix": NOW + 30 * DAY,
            "human_in_loop": false,
        })
    }

    fn manifest_bytes(v: &serde_json::Value) -> Vec<u8> {
        serde_json::to_vec(v).expect("manifest json")
    }

    fn parse_err(v: &serde_json::Value) -> String {
        parse_grants_manifest(&manifest_bytes(v))
            .expect_err("must refuse")
            .to_string()
    }

    #[test]
    fn manifest_parses_and_canonicalizes_through_the_production_codec() {
        let manifest = parse_grants_manifest(&manifest_bytes(&json!({
            "records": [egress_record("egress-mac")],
            "refresh_interval_secs": 7 * DAY,
        })))
        .expect("a valid manifest parses");
        assert_eq!(manifest.refresh_interval_secs, Some(7 * DAY));
        assert_eq!(manifest.records.len(), 1);
        let row = &manifest.records[0];
        let Binding::InferenceEgressV1(b) = &row.binding else {
            panic!("wrong class")
        };
        // The operator wrote ["zeta", "alpha"]; the stored (and rendered)
        // form is canonical — the phone refuses unsorted input, so the
        // composer must never emit operator order.
        assert_eq!(b.provider_scopes[0].models, vec!["alpha", "zeta"]);
        let rendered = row.to_v5_json();
        assert_eq!(
            rendered["binding"]["provider_scopes"][0]["models"],
            json!(["alpha", "zeta"])
        );
        // use_count absent → the key is omitted (the proposed_petname
        // precedent), leaving exactly the eight record keys.
        assert_eq!(rendered.as_object().unwrap().len(), 8);
        assert!(rendered.get("use_count").is_none());
    }

    #[test]
    fn unknown_keys_refuse_by_name_at_every_level() {
        let top = parse_err(&json!({ "records": [], "extra": 1 }));
        assert!(top.contains("extra"), "{top}");

        let mut record = egress_record("g");
        record["note"] = json!("hi");
        let rec = parse_err(&json!({ "records": [record] }));
        assert!(rec.contains("note"), "{rec}");

        let mut record = egress_record("g");
        record["binding"]["modles"] = json!(["typo"]);
        let bind = parse_err(&json!({ "records": [record] }));
        assert!(bind.contains("modles"), "{bind}");
    }

    #[test]
    fn signer_owned_fields_refuse_by_presence_with_their_own_reasons() {
        let seq = parse_err(&json!({ "records": [], "seq": 9 }));
        assert!(seq.contains("signer owns the sequence"), "{seq}");

        let mut record = egress_record("g");
        record["issued_at"] = json!(NOW);
        let issued = parse_err(&json!({ "records": [record] }));
        assert!(issued.contains("stamps its own clock"), "{issued}");

        let mut record = egress_record("g");
        record["scope_device_uuid"] = json!(SEAT);
        let scope = parse_err(&json!({ "records": [record] }));
        assert!(scope.contains("one set per fleet"), "{scope}");

        let issued_unix = parse_err(&json!({ "records": [], "issued_at_unix": NOW }));
        assert!(
            issued_unix.contains("stamps its own clock"),
            "{issued_unix}"
        );
    }

    #[test]
    fn class_vocabulary_refusals() {
        let mut record = egress_record("g");
        record["class"] = json!("privileged-command");
        let no_codec = parse_err(&json!({ "records": [record] }));
        assert!(no_codec.contains("no binding codec"), "{no_codec}");

        let mut record = egress_record("g");
        record["class"] = json!("root-shell");
        let unknown = parse_err(&json!({ "records": [record] }));
        assert!(unknown.contains("unknown class"), "{unknown}");
    }

    #[test]
    fn duplicate_grant_id_refuses_the_whole_import() {
        let err = parse_err(&json!({
            "records": [egress_record("same-id"), egress_record("same-id")],
        }));
        assert!(err.contains("duplicate grant_id"), "{err}");
        assert!(err.contains("same-id"), "{err}");
    }

    #[test]
    fn window_budget_and_integer_rules() {
        let mut record = egress_record("g");
        record["expires_at_unix"] = json!(NOW);
        let inverted = parse_err(&json!({ "records": [record] }));
        assert!(inverted.contains("strictly after"), "{inverted}");

        let mut record = egress_record("g");
        record["expires_at_unix"] = json!(NOW + 91 * DAY);
        let ceiling = parse_err(&json!({ "records": [record] }));
        assert!(ceiling.contains("class ceiling"), "{ceiling}");

        let mut record = egress_record("g");
        record["use_count"] = json!(0);
        let zero = parse_err(&json!({ "records": [record] }));
        assert!(zero.contains("authorizes nothing"), "{zero}");

        let mut record = egress_record("g");
        record["use_count"] = json!(5_000_000_000u64);
        let big = parse_err(&json!({ "records": [record] }));
        assert!(big.contains("u32 budget range"), "{big}");

        let mut record = egress_record("g");
        record["not_before_unix"] = json!(9_007_199_254_740_992u64);
        let unsafe_int = parse_err(&json!({ "records": [record] }));
        assert!(unsafe_int.contains("not JSON-safe"), "{unsafe_int}");

        let zero_refresh = parse_err(&json!({ "records": [], "refresh_interval_secs": 0 }));
        assert!(zero_refresh.contains("stale at birth"), "{zero_refresh}");
    }

    #[test]
    fn human_in_loop_is_required_never_defaulted() {
        let mut record = egress_record("g");
        record.as_object_mut().unwrap().remove("human_in_loop");
        let err = parse_err(&json!({ "records": [record] }));
        assert!(err.contains("human_in_loop"), "{err}");
        assert!(err.contains("absent"), "{err}");
    }

    #[test]
    fn endpoint_host_lint_refuses_with_the_canonical_suggestion() {
        let mut record = egress_record("g");
        record["binding"]["provider_scopes"][0]["endpoint_host"] = json!("API.Groq.com");
        let cased = parse_err(&json!({ "records": [record] }));
        assert!(cased.contains("\"api.groq.com\""), "{cased}");
        assert!(
            cased.contains("silent, total hosted-inference outage"),
            "{cased}"
        );

        let mut record = egress_record("g");
        record["binding"]["provider_scopes"][0]["endpoint_host"] = json!("a b");
        let underivable = parse_err(&json!({ "records": [record] }));
        assert!(
            underivable.contains("no host is derivable"),
            "{underivable}"
        );

        // U+323B0 (CJK Ext J) is new in Unicode 17; the seat's UTS 46 table is
        // 16.0 and refuses it, so its canonical form exists only where the
        // IDNA backend carries newer data. A composer that accepts it signs a
        // host the seat can never derive. This arm and the `xn--031o` rows in
        // `endpoint_host_table` flip together if the backend pin ever moves.
        let mut record = egress_record("g");
        record["binding"]["provider_scopes"][0]["endpoint_host"] = json!("xn--031o.example");
        let newer_than_the_seat = parse_err(&json!({ "records": [record] }));
        assert!(
            newer_than_the_seat.contains("no host is derivable"),
            "{newer_than_the_seat}"
        );
    }

    fn egress_row(id: &str, expires_at: u64, use_count: Option<u32>) -> GrantRecordRow {
        GrantRecordRow {
            grant_id: id.into(),
            subject_user: USER.into(),
            seat_device_uuid: SEAT.into(),
            class: GrantClass::InferenceEgress,
            binding: Binding::InferenceEgressV1(InferenceEgressBindingV1 {
                provider_scopes: vec![ProviderScopeV1 {
                    provider: "openai_compatible".into(),
                    any_endpoint_host: false,
                    endpoint_host: "api.groq.com".into(),
                    any_model: false,
                    models: vec!["m1".into()],
                }],
                any_request_class: true,
                request_classes: vec![],
            }),
            not_before_unix: NOW,
            expires_at_unix: expires_at,
            use_count,
            human_in_loop: false,
        }
    }

    #[test]
    fn an_in_place_edit_must_be_a_pure_narrowing() {
        let parent = egress_row("standing", NOW + 10 * DAY, None)
            .to_payload()
            .expect("parent payload");

        // Shrinking the window and adding a budget is a pure narrowing.
        let narrowed = egress_row("standing", NOW + 5 * DAY, Some(100));
        enforce_narrow_only(&[narrowed], std::slice::from_ref(&parent))
            .expect("a narrowing edit is legal in place");

        // Extending the window is a widening: refused, naming the variant.
        let widened = egress_row("standing", NOW + 20 * DAY, None);
        let err = enforce_narrow_only(&[widened], std::slice::from_ref(&parent))
            .expect_err("a widening edit must refuse")
            .to_string();
        assert!(err.contains("WindowWiden"), "{err}");
        assert!(err.contains("adding a NEW id"), "{err}");

        // A fresh id is not an edit — no comparison applies.
        let fresh = egress_row("brand-new", NOW + 20 * DAY, None);
        enforce_narrow_only(&[fresh], std::slice::from_ref(&parent))
            .expect("a new id skips the narrow-only rule");
    }

    #[test]
    fn installed_grant_records_structurally_decodes_seq_and_payloads() {
        use prost::Message as _;
        let root = proxenos_mesh_cert::MeshRoot::generate();
        let records = [
            egress_row("first", NOW + DAY, None),
            egress_row("second", NOW + DAY, Some(5)),
        ]
        .iter()
        .map(|row| {
            root.mint_grant_record(
                proxenos_mesh_cert::GRANT_INFERENCE_EGRESS_PROFILE_V1,
                row.to_payload().expect("payload"),
            )
            .expect("mint")
        })
        .collect::<Vec<_>>();
        let set = root
            .sign_grant_set(
                proxenos_mesh_cert::GRANT_SET_PROFILE_V1,
                7,
                NOW,
                None,
                Some(3600),
                records,
            )
            .expect("sign set");
        let (seq, payloads) = installed_grant_records(&set.encode_to_vec()).expect("decode");
        assert_eq!(seq, 7);
        assert_eq!(
            payloads
                .iter()
                .map(|p| p.grant_id.as_str())
                .collect::<Vec<_>>(),
            vec!["first", "second"]
        );
        assert_eq!(payloads[1].use_count, Some(5));
    }

    #[test]
    fn grant_seats_must_be_in_the_ceremonys_existing_set() {
        let existing = vec![(SEAT.to_string(), "aa".repeat(32), "c1".repeat(32))];
        let on_seat = egress_row("ok", NOW + DAY, None);
        check_seats_in_existing(std::slice::from_ref(&on_seat), &existing)
            .expect("a grant on an existing member composes");

        let mut stray = egress_row("stray", NOW + DAY, None);
        stray.seat_device_uuid = PEER.into();
        let err = check_seats_in_existing(&[stray], &existing)
            .expect_err("a grant on an absent seat must refuse")
            .to_string();
        assert!(err.contains(PEER), "{err}");
        assert!(err.contains("existing members"), "{err}");
    }

    #[test]
    fn a_signing_manifest_record_round_trips_all_ten_binding_keys() {
        let manifest = parse_grants_manifest(&manifest_bytes(&json!({
            "records": [{
                "grant_id": "sign-mac",
                "subject_user": USER,
                "seat_device_uuid": SEAT,
                "class": "ssh-signing",
                "binding": {
                    "allow_self_requester": true,
                    "requester_device_uuids": [],
                    "key_fingerprints": [KEY_FP],
                    "kinds": ["userauth"],
                    "any_user": true,
                    "users": [],
                    "any_destination": true,
                    "dest_hostkey_fingerprints": [],
                    "allow_unbound_destination": false,
                    "sshsig_namespaces": [],
                },
                "not_before_unix": NOW,
                "expires_at_unix": NOW + 30 * DAY,
                "use_count": 500,
                "human_in_loop": true,
            }],
        })))
        .expect("a valid signing manifest parses");
        let rendered = manifest.records[0].to_v5_json();
        // All ten binding keys present (one JSON key per prost tag), plus the
        // present use_count → nine record keys.
        assert_eq!(rendered["binding"].as_object().unwrap().len(), 10);
        assert_eq!(rendered.as_object().unwrap().len(), 9);
        assert_eq!(rendered["use_count"], json!(500));
        assert_eq!(rendered["human_in_loop"], json!(true));
    }

    #[test]
    fn verified_readback_renders_the_closed_schema_for_all_three_bindings() {
        let rows = [
            GrantRecordRow {
                grant_id: "admit-peer".into(),
                subject_user: USER.into(),
                seat_device_uuid: SEAT.into(),
                class: GrantClass::SshAdmission,
                binding: Binding::SshAdmissionV1(SshAdmissionBindingV1 {
                    dialer_device_uuids: vec![PEER.into()],
                    target_services: vec!["ssh".into()],
                }),
                not_before_unix: NOW,
                expires_at_unix: NOW + DAY,
                use_count: None,
                human_in_loop: false,
            },
            GrantRecordRow {
                grant_id: "sign-for-peer".into(),
                subject_user: USER.into(),
                seat_device_uuid: SEAT.into(),
                class: GrantClass::SshSigning,
                binding: Binding::SshSigningV1(SshSigningBindingV1 {
                    allow_self_requester: true,
                    requester_device_uuids: vec![PEER.into()],
                    key_fingerprints: vec![KEY_FP.into()],
                    kinds: vec!["sshsig".into(), "userauth".into()],
                    any_user: false,
                    users: vec!["alice".into()],
                    any_destination: false,
                    dest_hostkey_fingerprints: vec![KEY_FP.into()],
                    allow_unbound_destination: true,
                    sshsig_namespaces: vec!["git".into()],
                }),
                not_before_unix: NOW,
                expires_at_unix: NOW + DAY,
                use_count: Some(23),
                human_in_loop: true,
            },
            GrantRecordRow {
                grant_id: "egress-model".into(),
                subject_user: USER.into(),
                seat_device_uuid: SEAT.into(),
                class: GrantClass::InferenceEgress,
                binding: Binding::InferenceEgressV1(InferenceEgressBindingV1 {
                    provider_scopes: vec![ProviderScopeV1 {
                        provider: "openai_compatible".into(),
                        any_endpoint_host: false,
                        endpoint_host: "api.groq.com".into(),
                        any_model: false,
                        models: vec!["alpha".into(), "zeta".into()],
                    }],
                    any_request_class: false,
                    request_classes: vec!["frontier".into(), "small".into()],
                }),
                not_before_unix: NOW,
                expires_at_unix: NOW + DAY,
                use_count: Some(7),
                human_in_loop: false,
            },
        ];

        let root = proxenos_mesh_cert::MeshRoot::generate();
        let records = rows
            .iter()
            .map(|row| {
                let profile = resolve_mint_current_grant_profile(row.class.discriminant())
                    .expect("class has a mint-current profile");
                root.mint_grant_record(profile, row.to_payload().expect("payload"))
                    .expect("mint record")
            })
            .collect();
        let set = root
            .sign_grant_set(
                proxenos_mesh_cert::GRANT_SET_PROFILE_V1,
                8,
                NOW,
                None,
                Some(3600),
                records,
            )
            .expect("sign set");
        let verified = proxenos_mesh_cert::verify_grant_set(&set, &root.root_public_sec1(), SEAT)
            .expect("verify set");
        let rendered = verified
            .records()
            .iter()
            .map(verified_record_to_json)
            .collect::<anyhow::Result<Vec<_>>>()
            .expect("render every verified record");

        assert_eq!(
            rendered,
            vec![
                json!({
                    "grant_id": "admit-peer",
                    "subject_user": USER,
                    "seat_device_uuid": SEAT,
                    "class": "ssh-admission",
                    "binding": {
                        "dialer_device_uuids": [PEER],
                        "target_services": ["ssh"],
                    },
                    "not_before_unix": NOW,
                    "expires_at_unix": NOW + DAY,
                    "use_count": null,
                    "human_in_loop": false,
                }),
                json!({
                    "grant_id": "sign-for-peer",
                    "subject_user": USER,
                    "seat_device_uuid": SEAT,
                    "class": "ssh-signing",
                    "binding": {
                        "allow_self_requester": true,
                        "requester_device_uuids": [PEER],
                        "key_fingerprints": [KEY_FP],
                        "kinds": ["sshsig", "userauth"],
                        "any_user": false,
                        "users": ["alice"],
                        "any_destination": false,
                        "dest_hostkey_fingerprints": [KEY_FP],
                        "allow_unbound_destination": true,
                        "sshsig_namespaces": ["git"],
                    },
                    "not_before_unix": NOW,
                    "expires_at_unix": NOW + DAY,
                    "use_count": 23,
                    "human_in_loop": true,
                }),
                json!({
                    "grant_id": "egress-model",
                    "subject_user": USER,
                    "seat_device_uuid": SEAT,
                    "class": "inference-egress",
                    "binding": {
                        "provider_scopes": [{
                            "provider": "openai_compatible",
                            "any_endpoint_host": false,
                            "endpoint_host": "api.groq.com",
                            "any_model": false,
                            "models": ["alpha", "zeta"],
                        }],
                        "any_request_class": false,
                        "request_classes": ["frontier", "small"],
                    },
                    "not_before_unix": NOW,
                    "expires_at_unix": NOW + DAY,
                    "use_count": 7,
                    "human_in_loop": false,
                }),
            ]
        );
        assert_eq!(rendered[0]["binding"].as_object().unwrap().len(), 2);
        assert_eq!(rendered[1]["binding"].as_object().unwrap().len(), 10);
        assert_eq!(rendered[2]["binding"].as_object().unwrap().len(), 3);
        assert_eq!(
            rendered[2]["binding"]["provider_scopes"][0]
                .as_object()
                .unwrap()
                .len(),
            5
        );
    }

    #[test]
    fn verified_readback_refuses_a_binding_rejected_by_the_production_codec() {
        let root = proxenos_mesh_cert::MeshRoot::generate();
        let profile = resolve_mint_current_grant_profile(GrantClass::SshAdmission.discriminant())
            .expect("mint-current admission profile");
        let record = root
            .mint_grant_record(
                profile,
                GrantRecordPayload {
                    format_version: profile.format_version(),
                    grant_id: "malformed-binding".into(),
                    subject_user: USER.into(),
                    seat_device_uuid: SEAT.into(),
                    class: GrantClass::SshAdmission.discriminant(),
                    // An incomplete length-delimited protobuf field: accepted
                    // as opaque bytes by mesh-cert, refused by the production
                    // class binding codec during semantic read-back.
                    binding: vec![0x0a],
                    not_before_unix: NOW,
                    expires_at_unix: NOW + DAY,
                    use_count: None,
                    human_in_loop: false,
                },
            )
            .expect("mesh-cert deliberately treats the binding as opaque");
        let set = root
            .sign_grant_set(
                proxenos_mesh_cert::GRANT_SET_PROFILE_V1,
                9,
                NOW,
                None,
                None,
                vec![record],
            )
            .expect("sign set");
        let verified = proxenos_mesh_cert::verify_grant_set(&set, &root.root_public_sec1(), SEAT)
            .expect("opaque binding does not invalidate the mesh-cert record");
        assert_eq!(verified.records().len(), 1);

        let err = verified_record_to_json(&verified.records()[0])
            .expect_err("production binding decode must refuse semantic read-back")
            .to_string();
        assert!(err.contains("malformed grant binding"), "{err}");
        assert!(err.contains("malformed-binding"), "{err}");
    }
}
