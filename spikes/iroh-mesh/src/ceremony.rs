// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC
//! The ceremony-request composers. [`ceremony_request_v5`] (gortyn/1.1
//! Chunk E, ADR 0029 decision 5's rail) is the LIVE contract: v4 plus the
//! REQUIRED `grants` block — a closed `op` discriminant (`none` /
//! `replace`), never null, never absence-as-meaning, so a stale v4
//! composer refuses loudly on-device rather than composing a ceremony
//! that silently cannot touch the grant plane. [`ceremony_request_v4`]
//! (ADR 0030 decision 5: the structural `existing`/`new` member split —
//! a caller-selected UUID on a new member is inexpressible, not merely
//! invalid — plus the REQUIRED `installed_epoch` anti-rollback floor)
//! stays frozen as the closed milestone's record, exactly as
//! [`ceremony_request_v3`] (byzantion/5.2) and m24's v1 composer before
//! it; a v1–v4 file no longer imports on-device (`unsupportedVersion` —
//! the version guard doing its designed job). Schema-wide posture carried
//! from v3's `relays` lesson: every collection key is REQUIRED, may be
//! empty — absence stays distinguishable from empty so a stale composer
//! refuses loudly.

/// The v3 ceremony-request JSON: full desired membership — each member
/// carrying `name` + `endpoint_id` + `capability_pubkey` (32-byte hex,
/// distinct from the endpoint id; the phone pre-validates what mint
/// enforces) — PLUS the full authorized-relay ceiling (`(name, url,
/// region)`; `region: None` omits the key — the phone treats absent and
/// empty alike as unspecified), plus a fresh `ceremony_id` (replay
/// identity, nothing more). Never an epoch, never prior-snapshot context:
/// the signer owns epoch monotonicity against its own baseline.
pub fn ceremony_request_v3(
    ceremony_id: &str,
    members: &[(String, String, String)],
    relays: &[(String, String, Option<String>)],
) -> serde_json::Value {
    serde_json::json!({
        "version": 3,
        "ceremony_id": ceremony_id,
        "members": members
            .iter()
            .map(|(name, endpoint_id, capability_pubkey)| serde_json::json!({
                "name": name,
                "endpoint_id": endpoint_id,
                "capability_pubkey": capability_pubkey,
            }))
            .collect::<Vec<_>>(),
        "relays": relays
            .iter()
            .map(|(name, url, region)| match region {
                Some(region) => serde_json::json!({
                    "name": name,
                    "url": url,
                    "region": region,
                }),
                None => serde_json::json!({
                    "name": name,
                    "url": url,
                }),
            })
            .collect::<Vec<_>>(),
    })
}

/// The v4 ceremony-request JSON (gortyn/1.1, ADR 0030 decision 5 as amended
/// at implementation). The structural member split:
///
/// - `existing` — `(uuid, endpoint_id, capability_pubkey)` per member: the
///   key-rotation / re-cert path for members already in the phone's
///   baseline. The uuid must be the canonical 36-byte form and baseline
///   membership is the PHONE's check; this generator stays marshaling-only.
/// - `new` — `(endpoint_id, capability_pubkey, proposed_petname)` per
///   member: enrollment from zero. It carries NO caller-selected uuid — the
///   phone allocates at approval, so a composer-chosen identity is
///   inexpressible rather than merely invalid. `proposed_petname: None`
///   OMITS the key (the `region` precedent); a present petname is untrusted
///   advisory display text, bounded by [`petname_error`] at the compose CLI
///   and again phone-side at accept.
///
/// `installed_epoch` is REQUIRED — the fleet's currently-installed epoch,
/// the anti-rollback floor the phone folds into its replay digest (the one
/// anchor a phone-side restore does not restore). Both member arrays are
/// REQUIRED, may be empty. `ceremony_id` stays replay identity, nothing
/// more; the signer still owns epoch monotonicity against its own baseline
/// — `installed_epoch` only FLOORS it.
pub fn ceremony_request_v4(
    ceremony_id: &str,
    existing: &[(String, String, String)],
    installed_epoch: u64,
    new: &[(String, String, Option<String>)],
    relays: &[(String, String, Option<String>)],
) -> serde_json::Value {
    serde_json::json!({
        "version": 4,
        "ceremony_id": ceremony_id,
        "installed_epoch": installed_epoch,
        "existing": existing
            .iter()
            .map(|(uuid, endpoint_id, capability_pubkey)| serde_json::json!({
                "uuid": uuid,
                "endpoint_id": endpoint_id,
                "capability_pubkey": capability_pubkey,
            }))
            .collect::<Vec<_>>(),
        "new": new
            .iter()
            .map(|(endpoint_id, capability_pubkey, proposed_petname)| match proposed_petname {
                Some(petname) => serde_json::json!({
                    "endpoint_id": endpoint_id,
                    "capability_pubkey": capability_pubkey,
                    "proposed_petname": petname,
                }),
                None => serde_json::json!({
                    "endpoint_id": endpoint_id,
                    "capability_pubkey": capability_pubkey,
                }),
            })
            .collect::<Vec<_>>(),
        "relays": relays
            .iter()
            .map(|(name, url, region)| match region {
                Some(region) => serde_json::json!({
                    "name": name,
                    "url": url,
                    "region": region,
                }),
                None => serde_json::json!({
                    "name": name,
                    "url": url,
                }),
            })
            .collect::<Vec<_>>(),
    })
}

/// The v5 ceremony-request JSON (gortyn/1.1 Chunk E): **v4 plus the grant
/// block, every v4 key and validation verbatim** — built by mutating v4's own
/// output so the two composers structurally cannot drift. The new REQUIRED
/// `grants` key carries [`crate::grants::GrantsBlock`]'s rendering (`op`
/// discriminant, closed: `none` / `replace`); its absence on-device means a
/// stale composer and refuses (the relays lesson, applied again).
///
/// serde_json's default map is a BTreeMap, so serialization is alphabetical
/// and `grants` lands between `existing` and `installed_epoch` — pinned by
/// test because the phone-side reader documentation cites that position.
///
/// The signer-owned fields stay signer-owned: `installed_seq` inside a
/// `replace` block is the anti-rollback FLOOR read from the installed
/// artifact (the `installed_epoch` twin — refuse-never-skip-ahead on the
/// phone), while the sequence actually signed is the phone's
/// `last_signed_seq + 1`, which no request field can carry.
pub fn ceremony_request_v5(
    ceremony_id: &str,
    existing: &[(String, String, String)],
    grants: &crate::grants::GrantsBlock,
    installed_epoch: u64,
    new: &[(String, String, Option<String>)],
    relays: &[(String, String, Option<String>)],
) -> serde_json::Value {
    let mut request = ceremony_request_v4(ceremony_id, existing, installed_epoch, new, relays);
    request["version"] = 5.into();
    request
        .as_object_mut()
        .expect("a ceremony request is an object")
        .insert("grants".into(), grants.to_v5_json());
    request
}

/// The proposed-petname bound (ADR 0030 decision 6's frozen-scalar duty,
/// concretized by the session-B plan): non-empty after trim, at most 64
/// UTF-8 bytes, every scalar passing the frozen grant-v1 renderability rule.
/// Returns the refusal reason; `None` = acceptable. The value is validated
/// AS GIVEN and emitted verbatim (no normalization — the phone renders it as
/// an editable untrusted proposal and re-checks this same bound at accept).
pub fn petname_error(petname: &str) -> Option<&'static str> {
    if petname.trim().is_empty() {
        return Some("empty after trim");
    }
    if petname.len() > 64 {
        return Some("longer than 64 UTF-8 bytes");
    }
    if !proxenos_mesh_cert::grant_v1_string_has_allowed_scalars(petname) {
        return Some("carries a scalar the frozen grant-v1 renderability rule refuses");
    }
    None
}

/// One member row of an installed snapshot — `(device_uuid, endpoint_hex,
/// capability_hex)`; the same triple an `existing` compose row carries.
pub type MemberRow = (String, String, String);

/// Structural decode of an installed `SignedSnapshot` artifact for COMPOSE:
/// `(epoch, members)`, members as [`MemberRow`]s in snapshot order.
/// Deliberately VERIFICATION-FREE — the composer is untrusted by design
/// (the phone's baseline diff is the gate; ADR 0030 approval surface), and
/// a structural read handles both the v2 artifact the transition starts
/// from (the strict v3 verifiers refuse it by name, correctly) and v3
/// artifacts for every ceremony after.
pub fn installed_members(snapshot_bytes: &[u8]) -> anyhow::Result<(u64, Vec<MemberRow>)> {
    use prost::Message as _;
    let snap = proxenos_mesh_cert::SignedSnapshot::decode(snapshot_bytes)
        .map_err(|e| anyhow::anyhow!("installed snapshot does not decode: {e}"))?;
    let payload = proxenos_mesh_cert::SnapshotPayload::decode(snap.payload.as_slice())
        .map_err(|e| anyhow::anyhow!("installed snapshot payload does not decode: {e}"))?;
    let members = payload
        .certs
        .iter()
        .map(|cert| {
            let p = proxenos_mesh_cert::CertPayload::decode(cert.payload.as_slice())
                .map_err(|e| anyhow::anyhow!("installed member cert does not decode: {e}"))?;
            Ok((
                p.device_uuid,
                crate::snapshot::hex_encode(&p.endpoint_id),
                crate::snapshot::hex_encode(&p.capability_pubkey),
            ))
        })
        .collect::<anyhow::Result<Vec<_>>>()?;
    Ok((payload.epoch, members))
}

/// Resolve `--existing` selections against the installed set: every uuid
/// must be the canonical form AND present in the installed snapshot —
/// compose-side convenience mirrors of the phone's authoritative checks
/// (canonical shape + membership in ITS baseline). Keys come verbatim from
/// the installed cert; key rotation would supply fresh material here when
/// that path is actually needed.
pub fn resolve_existing(
    installed: &[(String, String, String)],
    uuids: &[String],
) -> anyhow::Result<Vec<(String, String, String)>> {
    uuids
        .iter()
        .map(|uuid| {
            anyhow::ensure!(
                proxenos_mesh_cert::is_canonical_device_uuid(uuid),
                "--existing {uuid:?} is not the canonical device-UUID form"
            );
            installed
                .iter()
                .find(|(installed_uuid, _, _)| installed_uuid == uuid)
                .cloned()
                .ok_or_else(|| {
                    anyhow::anyhow!("--existing {uuid} is not in the installed snapshot")
                })
        })
        .collect()
}

/// The flag-day transition roster (ADR 0030 decision 12's step c, composed):
/// EVERY installed member becomes a `new` entry — keys verbatim from its
/// installed cert (seats keep transport + capability keys across the
/// re-enrollment; the phone's key-continuity rendering depends on exactly
/// this), `proposed_petname` prefilled with its retiring `device_uuid` (the
/// operator's muscle-memory name), bounded by [`petname_error`].
pub fn transition_new_entries(
    installed: &[(String, String, String)],
) -> anyhow::Result<Vec<(String, String, Option<String>)>> {
    installed
        .iter()
        .map(|(uuid, endpoint_hex, capability_hex)| {
            if let Some(reason) = petname_error(uuid) {
                anyhow::bail!("retiring name {uuid:?} fails the petname bound: {reason}");
            }
            Ok((
                endpoint_hex.clone(),
                capability_hex.clone(),
                Some(uuid.clone()),
            ))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ceremony_request_is_the_v3_app_contract() {
        let members = vec![
            ("mac".to_string(), "aa".repeat(32), "c1".repeat(32)),
            ("stray".to_string(), "bb".repeat(32), "c2".repeat(32)),
        ];
        let relays = vec![
            (
                "fsn1".to_string(),
                "https://fsn1.relay.proxenos.systems".to_string(),
                Some("eu-fsn1".to_string()),
            ),
            (
                "hel1".to_string(),
                "https://hel1.relay.proxenos.systems".to_string(),
                None,
            ),
        ];
        let req = ceremony_request_v3("f4b2e9c0-0000-4000-8000-000000000000", &members, &relays);
        assert_eq!(req["version"], 3);
        assert_eq!(req["ceremony_id"], "f4b2e9c0-0000-4000-8000-000000000000");
        assert_eq!(req["members"].as_array().unwrap().len(), 2);
        assert_eq!(req["members"][0]["name"], "mac");
        assert_eq!(req["members"][0]["endpoint_id"], "aa".repeat(32));
        assert_eq!(req["members"][0]["capability_pubkey"], "c1".repeat(32));
        assert_eq!(req["relays"].as_array().unwrap().len(), 2);
        assert_eq!(req["relays"][0]["name"], "fsn1");
        assert_eq!(
            req["relays"][0]["url"],
            "https://fsn1.relay.proxenos.systems"
        );
        assert_eq!(req["relays"][0]["region"], "eu-fsn1");
        // The region key is OMITTED when unspecified, and the relay object
        // carries exactly its present keys.
        assert_eq!(req["relays"][1].as_object().unwrap().len(), 2);
        // Exactly the four top-level keys — no epoch, no prior context —
        // and exactly the three member keys.
        assert_eq!(req.as_object().unwrap().len(), 4);
        assert_eq!(req["members"][1].as_object().unwrap().len(), 3);
    }

    #[test]
    fn the_empty_relay_set_is_emitted_explicitly() {
        // LAN-only is a PRESENT-and-empty key, never an absent one — the
        // stale-composer refusal on-device keys on the key's absence.
        let members = vec![("mac".to_string(), "aa".repeat(32), "c1".repeat(32))];
        let req = ceremony_request_v3("id-1", &members, &[]);
        assert_eq!(req["version"], 3);
        assert!(req["relays"].as_array().unwrap().is_empty());
        assert_eq!(req.as_object().unwrap().len(), 4);
    }

    // --- the v4 contract (gortyn/1.1, ADR 0030 d5) ---

    /// A synthetic canonical UUID (the fixture convention: patterned
    /// literal, mnemonic ASCII tail — never how real allocation works).
    const UUID_MAC: &str = "00000000-0000-4000-8000-0000006d6163";

    #[test]
    fn ceremony_request_v4_round_trips_through_the_reader() {
        let existing = vec![(UUID_MAC.to_string(), "aa".repeat(32), "c1".repeat(32))];
        let new = vec![
            ("bb".repeat(32), "c2".repeat(32), Some("odin".to_string())),
            ("cc".repeat(32), "c3".repeat(32), None),
        ];
        let relays = vec![(
            "fsn1".to_string(),
            "https://fsn1.relay.proxenos.systems".to_string(),
            Some("eu-fsn1".to_string()),
        )];
        let req = ceremony_request_v4("id-1", &existing, 11, &new, &relays);
        // Exactly the six top-level keys; an existing member carries exactly
        // its three; the petname key is OMITTED when unproposed (2 keys) and
        // present when proposed (3).
        assert_eq!(req.as_object().unwrap().len(), 6);
        assert_eq!(req["existing"][0].as_object().unwrap().len(), 3);
        assert_eq!(req["new"][0].as_object().unwrap().len(), 3);
        assert_eq!(req["new"][1].as_object().unwrap().len(), 2);

        let bytes = serde_json::to_vec_pretty(&req).unwrap();
        let parsed = crate::m55::parse_v4_request(&bytes).unwrap();
        assert_eq!(parsed.version, 4);
        assert_eq!(parsed.ceremony_id, "id-1");
        assert_eq!(parsed.installed_epoch, 11);
        assert_eq!(parsed.existing.len(), 1);
        assert_eq!(parsed.existing[0].uuid, UUID_MAC);
        assert_eq!(parsed.existing[0].endpoint_id, "aa".repeat(32));
        assert_eq!(parsed.existing[0].capability_pubkey, "c1".repeat(32));
        assert_eq!(parsed.new.len(), 2);
        assert_eq!(parsed.new[0].proposed_petname.as_deref(), Some("odin"));
        assert_eq!(parsed.new[1].proposed_petname, None);
        assert_eq!(parsed.relays.len(), 1);
        assert_eq!(parsed.relays[0].region.as_deref(), Some("eu-fsn1"));
    }

    #[test]
    fn v4_empty_member_arms_are_present_and_empty() {
        // Both all-existing (the app's ceiling-only compose) and all-new
        // (the transition) leave the OTHER array present-and-empty — the
        // relays lesson applied schema-wide.
        let req = ceremony_request_v4("id-1", &[], 3, &[], &[]);
        assert!(req["existing"].as_array().unwrap().is_empty());
        assert!(req["new"].as_array().unwrap().is_empty());
        assert_eq!(req["installed_epoch"], 3);
        assert_eq!(req.as_object().unwrap().len(), 6);
        let parsed =
            crate::m55::parse_v4_request(&serde_json::to_vec_pretty(&req).unwrap()).unwrap();
        assert!(parsed.existing.is_empty() && parsed.new.is_empty());
        assert_eq!(parsed.installed_epoch, 3);
    }

    #[test]
    fn v4_reader_refuses_other_versions_by_name() {
        // A v3 file refuses BY VERSION NUMBER before any field-shape error
        // could obscure it (the phone's `unsupportedVersion` mirror).
        let v3 = ceremony_request_v3("id-1", &[], &[]);
        let err = crate::m55::parse_v4_request(&serde_json::to_vec_pretty(&v3).unwrap())
            .unwrap_err()
            .to_string();
        assert!(err.contains("version 3"), "{err}");
        assert!(err.contains("v4"), "{err}");
    }

    #[test]
    fn v4_reader_requires_the_new_keys() {
        // installed_epoch / existing / new: absent = loud decode failure,
        // never a default.
        for key in ["installed_epoch", "existing", "new"] {
            let mut req = ceremony_request_v4("id-1", &[], 3, &[], &[]);
            req.as_object_mut().unwrap().remove(key);
            assert!(
                crate::m55::parse_v4_request(&serde_json::to_vec_pretty(&req).unwrap()).is_err(),
                "absent {key} must refuse",
            );
        }
    }

    // --- the v5 contract (gortyn/1.1 Chunk E — the grant block) ---

    #[test]
    fn ceremony_request_v5_stacks_the_grants_block_on_v4() {
        let existing = vec![(UUID_MAC.to_string(), "aa".repeat(32), "c1".repeat(32))];
        let req = ceremony_request_v5(
            "id-1",
            &existing,
            &crate::grants::GrantsBlock::None,
            11,
            &[],
            &[],
        );
        // Exactly the v4 keys plus `grants` — seven — with every v4 key
        // carried verbatim (v5 is BUILT from v4's own output).
        assert_eq!(req["version"], 5);
        assert_eq!(req.as_object().unwrap().len(), 7);
        assert_eq!(req["ceremony_id"], "id-1");
        assert_eq!(req["installed_epoch"], 11);
        assert_eq!(req["existing"][0]["uuid"], UUID_MAC);
        assert!(req["new"].as_array().unwrap().is_empty());
        assert!(req["relays"].as_array().unwrap().is_empty());
        // `op: none` is exactly one key — never null, never absent.
        assert_eq!(req["grants"], serde_json::json!({ "op": "none" }));

        // The documented alphabetical position: between `existing` and
        // `installed_epoch` in the serialized bytes (serde_json's BTreeMap).
        let bytes = serde_json::to_string_pretty(&req).unwrap();
        let pos = |needle: &str| bytes.find(needle).expect(needle);
        assert!(pos("\"existing\"") < pos("\"grants\""));
        assert!(pos("\"grants\"") < pos("\"installed_epoch\""));
    }

    #[test]
    fn v5_replace_block_renders_the_full_shape() {
        use proxenos_grants::{Binding, SshAdmissionBindingV1};
        let record = crate::grants::GrantRecordRow {
            grant_id: "adm-odin".into(),
            subject_user: "123e4567-e89b-12d3-a456-426614174000".into(),
            seat_device_uuid: UUID_MAC.into(),
            class: proxenos_grants::GrantClass::SshAdmission,
            binding: Binding::SshAdmissionV1(SshAdmissionBindingV1 {
                dialer_device_uuids: vec!["00000000-0000-4000-8000-00000000bee2".into()],
                target_services: vec!["ssh".into()],
            }),
            not_before_unix: 1_800_000_000,
            expires_at_unix: 1_800_000_000 + 86_400,
            use_count: None,
            human_in_loop: false,
        };
        let block = crate::grants::GrantsBlock::Replace {
            installed_seq: 7,
            refresh_interval_secs: Some(604_800),
            records: vec![record],
        };
        let req = ceremony_request_v5("id-2", &[], &block, 12, &[], &[]);
        let grants = req["grants"].as_object().unwrap();
        assert_eq!(grants.len(), 4);
        assert_eq!(grants["op"], "replace");
        assert_eq!(grants["installed_seq"], 7);
        assert_eq!(grants["refresh_interval_secs"], 604_800);
        let record = &grants["records"][0];
        // Exactly the eight record keys (use_count omitted when absent),
        // each named for its GrantRecordPayload / binding-struct field.
        assert_eq!(record.as_object().unwrap().len(), 8);
        assert_eq!(record["class"], "ssh-admission");
        assert_eq!(record["binding"].as_object().unwrap().len(), 2);
        assert_eq!(
            record["binding"]["dialer_device_uuids"][0],
            "00000000-0000-4000-8000-00000000bee2"
        );

        // Without a declared cadence the key is OMITTED (absence ≠ zero).
        let no_cadence = crate::grants::GrantsBlock::Replace {
            installed_seq: 0,
            refresh_interval_secs: None,
            records: vec![],
        };
        let req = ceremony_request_v5("id-3", &[], &no_cadence, 12, &[], &[]);
        assert_eq!(req["grants"].as_object().unwrap().len(), 3);
        assert!(req["grants"]["records"].as_array().unwrap().is_empty());
    }

    // --- the compose-side installed-set machinery ---

    #[test]
    fn installed_members_structurally_decodes_epoch_and_member_material() {
        use prost::Message as _;
        let root = proxenos_mesh_cert::MeshRoot::generate();
        // A REAL prime-order capability key: mint refuses a weak/non-canonical
        // tag-9 slot since 0e53326, so a raw byte pattern no longer mints.
        let capability = proxenos_mesh_cert::CapabilityKey::from_seed(&[2u8; 32]);
        let capability_hex = crate::snapshot::hex_encode(&capability.public_bytes());
        let cert = root
            .mint(proxenos_mesh_cert::CertPayload {
                endpoint_id: [1u8; 32].to_vec(),
                device_uuid: UUID_MAC.to_string(),
                user_id: "operator".to_string(),
                role: "member".to_string(),
                chain_depth: 1,
                allowed_routes: vec![],
                not_after_unix: 2_000_000_000,
                format_version: 0,
                capability_pubkey: capability.public_bytes().to_vec(),
                transport_key_kind: 0,
                not_before_unix: 0,
                key_provenance: 0,
                issuer_key_sec1: vec![],
            })
            .expect("mint");
        let snap = root.sign_snapshot(7, &[cert], &[]).expect("sign snapshot");
        let (epoch, members) = installed_members(&snap.encode_to_vec()).unwrap();
        assert_eq!(epoch, 7);
        assert_eq!(
            members,
            vec![(UUID_MAC.to_string(), "01".repeat(32), capability_hex)],
        );
    }

    #[test]
    fn resolve_existing_requires_canonical_shape_and_installed_membership() {
        let installed = vec![(UUID_MAC.to_string(), "aa".repeat(32), "c1".repeat(32))];
        // Present resolves with the installed cert's keys, verbatim.
        let resolved = resolve_existing(&installed, &[UUID_MAC.to_string()]).unwrap();
        assert_eq!(resolved, installed);
        // A scalar-legal but non-canonical value refuses on SHAPE…
        let err = resolve_existing(&installed, &["odin-dev".to_string()])
            .unwrap_err()
            .to_string();
        assert!(err.contains("canonical"), "{err}");
        // …and a canonical uuid absent from the installed set refuses on
        // membership.
        let absent = "00000000-0000-4000-8000-0000000000ff".to_string();
        let err = resolve_existing(&installed, &[absent])
            .unwrap_err()
            .to_string();
        assert!(err.contains("not in the installed snapshot"), "{err}");
    }

    #[test]
    fn transition_prefills_petnames_with_the_retiring_names() {
        let installed = vec![
            ("mac".to_string(), "aa".repeat(32), "c1".repeat(32)),
            ("odin".to_string(), "bb".repeat(32), "c2".repeat(32)),
        ];
        let new = transition_new_entries(&installed).unwrap();
        assert_eq!(
            new,
            vec![
                ("aa".repeat(32), "c1".repeat(32), Some("mac".to_string())),
                ("bb".repeat(32), "c2".repeat(32), Some("odin".to_string())),
            ],
        );
        // A retiring name that fails the petname bound refuses the compose.
        let bad = vec![("od\u{200b}in".to_string(), "aa".repeat(32), "c1".repeat(32))];
        assert!(transition_new_entries(&bad).is_err());
    }

    // --- the petname bound (each arm its own test — splice targets) ---

    #[test]
    fn petname_accepts_ordinary_names() {
        assert_eq!(petname_error("odin"), None);
        assert_eq!(petname_error("odin-old"), None);
        assert_eq!(petname_error("mac"), None);
    }

    #[test]
    fn petname_refuses_empty_after_trim() {
        assert!(petname_error("").is_some());
        assert!(petname_error("   ").is_some());
        assert!(petname_error("\t\n").is_some());
    }

    #[test]
    fn petname_refuses_beyond_64_utf8_bytes() {
        // The bound is BYTES: 64 passes, 65 refuses, and 22 three-byte
        // scalars (66 bytes) refuse despite being 22 characters.
        assert_eq!(petname_error(&"x".repeat(64)), None);
        assert!(petname_error(&"x".repeat(65)).is_some());
        assert!(petname_error(&"\u{2603}".repeat(22)).is_some());
    }

    #[test]
    fn petname_refuses_the_frozen_scalar_class() {
        // One representative per refused family: a C0 control and a
        // default-ignorable (ZWSP) — the frozen rule's business, delegated.
        assert!(petname_error("odin\u{0007}").is_some());
        assert!(petname_error("od\u{200b}in").is_some());
    }
}
