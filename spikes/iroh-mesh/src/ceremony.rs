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

/// An installed snapshot, structurally decoded ([`installed_members`]).
pub struct Installed {
    pub epoch: u64,
    /// Every cert, in snapshot order — revoked members INCLUDED (the
    /// unfiltered view `dump_members` prints).
    pub members: Vec<MemberRow>,
    /// The snapshot's revocation list (empty when it carries none).
    pub revoked: Vec<String>,
    /// The root the snapshot CLAIMS to be signed by (`authority_key_sec1`) —
    /// a claim for display, never a key source: `compose-request --new-root`
    /// prints it as the root being LEFT.
    pub authority_sec1: Vec<u8>,
    pub format_version: u32,
}

/// Structural decode of an installed `SignedSnapshot` artifact for COMPOSE,
/// members as [`MemberRow`]s in snapshot order.
/// Deliberately VERIFICATION-FREE — the composer is untrusted by design
/// (the phone's baseline diff is the gate; ADR 0030 approval surface), and
/// a structural read handles both the v2 artifact the transition starts
/// from (the strict v3 verifiers refuse it by name, correctly) and v3
/// artifacts for every ceremony after.
pub fn installed_members(snapshot_bytes: &[u8]) -> anyhow::Result<Installed> {
    use prost::Message as _;
    let snap = proxenos_mesh_cert::SignedSnapshot::decode(snapshot_bytes)
        .map_err(|e| anyhow::anyhow!("installed snapshot does not decode: {e}"))?;
    let payload = proxenos_mesh_cert::SnapshotPayload::decode(snap.payload.as_slice())
        .map_err(|e| anyhow::anyhow!("installed snapshot payload does not decode: {e}"))?;
    let revoked = match &payload.revocation {
        Some(list) => {
            proxenos_mesh_cert::RevocationPayload::decode(list.payload.as_slice())
                .map_err(|e| anyhow::anyhow!("revocation payload does not decode: {e}"))?
                .revoked_device_uuids
        }
        None => Vec::new(),
    };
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
    Ok(Installed {
        epoch: payload.epoch,
        members,
        revoked,
        authority_sec1: payload.authority_key_sec1,
        format_version: payload.format_version,
    })
}

/// Resolve `--existing` selections against the installed set: every uuid
/// must be the canonical form, NOT on the snapshot's revocation list, AND
/// present in the installed snapshot. All three are compose-side
/// convenience. Shape and presence mirror the phone's authoritative checks
/// (canonical shape and membership in ITS baseline); the revocation check
/// has no such twin, as the phone reads no revocation list and refuses by
/// its own baseline and tombstones. A revoked member's cert can still be in
/// `installed`, so its presence there says nothing about revocation. Keys
/// come verbatim from the installed cert; key rotation would supply fresh
/// material here when that path is actually needed.
pub fn resolve_existing(
    installed: &[(String, String, String)],
    revoked: &[String],
    uuids: &[String],
) -> anyhow::Result<Vec<(String, String, String)>> {
    uuids
        .iter()
        .map(|uuid| {
            anyhow::ensure!(
                proxenos_mesh_cert::is_canonical_device_uuid(uuid),
                "--existing {uuid:?} is not the canonical device-UUID form"
            );
            anyhow::ensure!(
                !revoked.contains(uuid),
                "--existing {uuid} is REVOKED in the installed snapshot: leave it out, \
                 and the new list does not name it"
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
///
/// Members named in `revoked` are left OUT. The new-root genesis passes the
/// snapshot's revocation list, so a revoked device is never re-enrolled
/// under a new root by construction; `--transition` passes none (B4 §3's
/// recorded disposition: its operator strips revoked rows by hand).
pub fn transition_new_entries(
    installed: &[(String, String, String)],
    revoked: &[String],
) -> anyhow::Result<Vec<(String, String, Option<String>)>> {
    installed
        .iter()
        .filter(|(uuid, _, _)| !revoked.contains(uuid))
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

/// The phone's 16-hex root fingerprint: the first 8 bytes of SHA-256 over
/// the SEC1 root public key (B4 runbook §2; the `shasum -a 256
/// root-pub.sec1 | cut -c1-16` seat-side value). The full digest is the
/// `root_pub_hash` a voucher slot and `comp add` key on.
pub fn root_fingerprint(root_pub_sec1: &[u8]) -> String {
    crate::snapshot::hex_encode(&proxenos_mesh_cert::root_pub_hash(root_pub_sec1)[..8])
}

/// One genesis member the rig signer allocated: `(endpoint_hex, new
/// device_uuid, proposed_petname)` — the old→new join the re-root runbook
/// builds from verified snapshots, keyed by endpoint id, never by petname.
/// The endpoint is in lower case, as a verified snapshot prints it, however
/// the request spelled it.
pub type Allocation = (String, String, Option<String>);

/// The re-root rehearsal's stand-in for a FRESH phone signing a genesis
/// request (`tools/reroot/rehearse-loopback.sh`): every `new` row becomes a
/// member cert under `root` with a freshly allocated uuid, signed as epoch 1.
/// It mirrors only the fresh-baseline refusals that decide the re-root's
/// shape — `existing` must be empty (a fresh phone has no baseline) and
/// `installed_epoch` must be below 1 (the `epochBehindFleet` floor, which is
/// why `--transition` cannot start a new root) — plus `grants: none` (a
/// grant names an existing seat). It also refuses a request in which two
/// rows hold one endpoint or one capability key: the verifier refuses such
/// a list whole. It is NOT the phone: no diff, no
/// petname map, no replay ledger; the simulator suite proves the phone half.
/// A `new` row with no capability key is minted with an empty slot, as the
/// phone mints it; a key that is present must be 32 hex bytes.
/// Dev-software custody only — the root key dies with the caller's process.
pub fn rig_sign_genesis(
    root: &proxenos_mesh_cert::MeshRoot,
    request_bytes: &[u8],
    now_unix: u64,
    validity_secs: u64,
) -> anyhow::Result<(proxenos_mesh_cert::SignedSnapshot, Vec<Allocation>)> {
    // `m55::V4New` requires the key, which the v4 contract did; a v5 row
    // may leave it out.
    #[derive(serde::Deserialize)]
    struct NewRow {
        endpoint_id: String,
        #[serde(default)]
        capability_pubkey: Option<String>,
        #[serde(default)]
        proposed_petname: Option<String>,
    }
    #[derive(serde::Deserialize)]
    struct Request {
        version: u64,
        installed_epoch: u64,
        existing: Vec<crate::m55::V4Existing>,
        new: Vec<NewRow>,
        relays: Vec<crate::m55::V3Relay>,
        grants: serde_json::Value,
    }
    let request: Request = serde_json::from_slice(request_bytes)?;
    anyhow::ensure!(
        request.version == 5,
        "request version {} is not v5",
        request.version
    );
    anyhow::ensure!(
        request.existing.is_empty(),
        "a fresh root has no baseline: {} existing member(s) cannot be carried",
        request.existing.len()
    );
    anyhow::ensure!(
        request.installed_epoch < 1,
        "a fresh root signs epoch 1, which is not above installed_epoch {} \
         (the phone's epochBehindFleet floor: compose with --new-root, not --transition)",
        request.installed_epoch
    );
    anyhow::ensure!(
        request.grants == serde_json::json!({"op": "none"}),
        "a genesis carries no grants (a grant names an existing seat)"
    );
    anyhow::ensure!(
        !request.new.is_empty(),
        "a genesis needs at least one member"
    );

    let not_after_unix = now_unix.checked_add(validity_secs).ok_or_else(|| {
        anyhow::anyhow!("now + validity ({now_unix} + {validity_secs}) overflows")
    })?;
    let mut certs = Vec::new();
    let mut allocations: Vec<Allocation> = Vec::new();
    let mut capabilities: Vec<Vec<u8>> = Vec::new();
    for row in &request.new {
        let endpoint = crate::snapshot::hex_decode32(&row.endpoint_id).ok_or_else(|| {
            anyhow::anyhow!("endpoint_id {:?} is not 32 hex bytes", row.endpoint_id)
        })?;
        // From the bytes, which the signed list holds: a request may spell an
        // endpoint in capitals, and one endpoint in two letter cases.
        let endpoint_hex = crate::snapshot::hex_encode(&endpoint);
        anyhow::ensure!(
            !allocations.iter().any(|(seen, _, _)| *seen == endpoint_hex),
            "endpoint {} appears twice in the request",
            row.endpoint_id
        );
        // The phone reads an absent key, `null` and "" as one spelling of
        // "no key" (`CeremonyRequest`'s decode); anything else must be a key.
        let capability = match row.capability_pubkey.as_deref() {
            None | Some("") => Vec::new(),
            Some(hex) => crate::snapshot::hex_decode32(hex)
                .ok_or_else(|| anyhow::anyhow!("capability_pubkey {hex:?} is not 32 hex bytes"))?
                .to_vec(),
        };
        // The verifier refuses a list whole when two members hold one
        // capability key. Rows with no key are not compared.
        anyhow::ensure!(
            capability.is_empty() || !capabilities.contains(&capability),
            "endpoint {}: an earlier row already has its capability key",
            row.endpoint_id
        );
        capabilities.push(capability.clone());
        let mut uuid_bytes = [0u8; 16];
        rand_core::RngCore::fill_bytes(&mut rand_core::OsRng, &mut uuid_bytes);
        let uuid = crate::m24::uuid_v4(uuid_bytes);
        certs.push(root.mint(proxenos_mesh_cert::CertPayload {
            endpoint_id: endpoint.to_vec(),
            device_uuid: uuid.clone(),
            user_id: "operator".to_string(),
            role: "member".to_string(),
            chain_depth: 1,
            allowed_routes: vec![],
            not_after_unix,
            format_version: 0,
            capability_pubkey: capability,
            transport_key_kind: 0,
            not_before_unix: 0,
            key_provenance: 0,
            issuer_key_sec1: vec![],
        })?);
        allocations.push((endpoint_hex, uuid, row.proposed_petname.clone()));
    }
    let relays = request
        .relays
        .iter()
        .map(|r| proxenos_mesh_cert::RelayEntry {
            name: r.name.clone(),
            url: r.url.clone(),
            roles: 0, // force-stamped by the builder
            region: r.region.clone().unwrap_or_default(),
        })
        .collect::<Vec<_>>();
    let snapshot = root.sign_snapshot_with_relays(1, &certs, &[], &relays)?;
    Ok((snapshot, allocations))
}

/// What `mesh-root provision --from-request` prints for each member that
/// [`rig_sign_genesis`] minted, in request order. A member minted with no
/// capability key is named as such: a hand-written row whose key line is
/// missing or misspelled reads as a row with no key, and no other line of the
/// tool's output says so.
pub fn genesis_report(
    snapshot: &proxenos_mesh_cert::SignedSnapshot,
    allocations: &[Allocation],
) -> anyhow::Result<Vec<String>> {
    let members = installed_members(&prost::Message::encode_to_vec(snapshot))?.members;
    allocations
        .iter()
        .map(|(endpoint, uuid, petname)| {
            // By the uuid minted for the row.
            let (_, _, slot) = members
                .iter()
                .find(|(member, _, _)| member == uuid)
                .ok_or_else(|| anyhow::anyhow!("member {uuid} is not in the signed list"))?;
            let keys = if slot.is_empty() {
                "NO capability key (the request gives none for this row)"
            } else {
                "keys unchanged"
            };
            Ok(format!(
                "{uuid}: endpoint {}… (was {:?}) — {keys}, uuid fresh",
                &endpoint[..8],
                petname.as_deref().unwrap_or(""),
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
        let installed = installed_members(&snap.encode_to_vec()).unwrap();
        assert_eq!(installed.epoch, 7);
        assert!(installed.revoked.is_empty());
        assert_eq!(installed.authority_sec1, root.root_public_sec1());
        assert_eq!(
            installed.members,
            vec![(UUID_MAC.to_string(), "01".repeat(32), capability_hex)],
        );
    }

    #[test]
    fn resolve_existing_requires_canonical_shape_and_installed_membership() {
        let installed = vec![(UUID_MAC.to_string(), "aa".repeat(32), "c1".repeat(32))];
        // Present resolves with the installed cert's keys, verbatim.
        let resolved = resolve_existing(&installed, &[], &[UUID_MAC.to_string()]).unwrap();
        assert_eq!(resolved, installed);
        // A scalar-legal but non-canonical value refuses on SHAPE…
        let err = resolve_existing(&installed, &[], &["odin-dev".to_string()])
            .unwrap_err()
            .to_string();
        assert!(err.contains("canonical"), "{err}");
        // …and a canonical uuid absent from the installed set refuses on
        // membership.
        let absent = "00000000-0000-4000-8000-0000000000ff".to_string();
        let err = resolve_existing(&installed, &[], &[absent])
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
        let new = transition_new_entries(&installed, &[]).unwrap();
        assert_eq!(
            new,
            vec![
                ("aa".repeat(32), "c1".repeat(32), Some("mac".to_string())),
                ("bb".repeat(32), "c2".repeat(32), Some("odin".to_string())),
            ],
        );
        // A retiring name that fails the petname bound refuses the compose.
        let bad = vec![("od\u{200b}in".to_string(), "aa".repeat(32), "c1".repeat(32))];
        assert!(transition_new_entries(&bad, &[]).is_err());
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

    // --- the re-root genesis (release-readiness R4) ---

    /// A real installed snapshot of `n` members under `root` (prime-order
    /// capability keys; distinct endpoints), at `epoch`.
    fn installed_under(
        root: &proxenos_mesh_cert::MeshRoot,
        epoch: u64,
        n: u8,
        revoked: Option<&str>,
    ) -> Vec<u8> {
        use prost::Message as _;
        let certs = (1..=n)
            .map(|i| {
                let capability = proxenos_mesh_cert::CapabilityKey::from_seed(&[i + 100; 32]);
                root.mint(proxenos_mesh_cert::CertPayload {
                    endpoint_id: [i; 32].to_vec(),
                    device_uuid: format!("00000000-0000-4000-8000-0000000000{i:02x}"),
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
                .expect("mint")
            })
            .collect::<Vec<_>>();
        root.sign_snapshot(epoch, &certs, revoked.as_slice())
            .expect("sign snapshot")
            .encode_to_vec()
    }

    #[test]
    fn root_fingerprint_is_the_first_eight_sha256_bytes() {
        // SHA-256("abc") = ba7816bf8f01cfea414140de5dae2223… — the
        // `shasum -a 256 root-pub.sec1 | cut -c1-16` value, pinned.
        assert_eq!(root_fingerprint(b"abc"), "ba7816bf8f01cfea");
    }

    #[test]
    fn installed_snapshot_names_the_signing_root() {
        let old = proxenos_mesh_cert::MeshRoot::generate();
        let bytes = installed_under(&old, 29, 2, None);
        assert_eq!(
            installed_members(&bytes).unwrap().authority_sec1,
            old.root_public_sec1()
        );
        assert!(installed_members(b"not a snapshot").is_err());
    }

    /// A revoked member is in the snapshot's certs (the unfiltered view) and
    /// on its revocation list; the new-root roster leaves it out, so a
    /// revoked device is never re-enrolled under a new root.
    #[test]
    fn the_new_root_roster_leaves_revoked_members_out() {
        let old = proxenos_mesh_cert::MeshRoot::generate();
        let revoked = "00000000-0000-4000-8000-000000000002".to_string();
        let bytes = installed_under(&old, 29, 3, Some(revoked.as_str()));
        let installed = installed_members(&bytes).unwrap();
        assert_eq!(installed.members.len(), 3, "the certs still carry it");
        assert_eq!(installed.revoked, vec![revoked.clone()]);
        let roster = transition_new_entries(&installed.members, &installed.revoked).unwrap();
        assert_eq!(roster.len(), 2);
        assert!(
            roster
                .iter()
                .all(|(_, _, petname)| petname.as_deref() != Some(revoked.as_str()))
        );
        // --transition keeps B4's recorded disposition: nothing filtered.
        assert_eq!(
            transition_new_entries(&installed.members, &[])
                .unwrap()
                .len(),
            3
        );
    }

    /// A revoked member's cert is still among the snapshot's certs, so only
    /// the revocation list tells it from its neighbours: named as
    /// `--existing` it is refused, and they still resolve.
    #[test]
    fn resolve_existing_refuses_a_revoked_member() {
        let root = proxenos_mesh_cert::MeshRoot::generate();
        let uuid = |i: u8| format!("00000000-0000-4000-8000-0000000000{i:02x}");
        let bytes = installed_under(&root, 29, 3, Some(uuid(2).as_str()));
        let installed = installed_members(&bytes).unwrap();
        assert!(
            installed.members.iter().any(|(id, _, _)| *id == uuid(2)),
            "the certs still carry it"
        );

        // One revoked uuid among good ones refuses the whole request.
        let err = resolve_existing(
            &installed.members,
            &installed.revoked,
            &[uuid(1), uuid(2), uuid(3)],
        )
        .unwrap_err()
        .to_string();
        assert!(err.contains(&uuid(2)) && err.contains("REVOKED"), "{err}");

        let kept =
            resolve_existing(&installed.members, &installed.revoked, &[uuid(1), uuid(3)]).unwrap();
        assert_eq!(
            kept,
            [installed.members[0].clone(), installed.members[2].clone()]
        );
    }

    /// The re-root's two halves on the software side: the `--new-root`
    /// shape (the transition roster at installed_epoch 0) signs as a fresh
    /// root's epoch 1 that the production verifier admits under the NEW
    /// root only, with every key verbatim and every uuid fresh; the
    /// `--transition` shape (installed_epoch 29) refuses at the floor.
    #[test]
    fn rig_genesis_re_roots_the_same_keys_under_fresh_uuids() {
        use proxenos_mesh_cert::{AuthorizedSet, VerifierPolicy};
        let old = proxenos_mesh_cert::MeshRoot::generate();
        let installed_bytes = installed_under(&old, 29, 3, None);
        let installed = installed_members(&installed_bytes).unwrap().members;
        let roster = transition_new_entries(&installed, &[]).unwrap();
        let none = crate::grants::GrantsBlock::None;
        let genesis = ceremony_request_v5("id-g", &[], &none, 0, &roster, &[]);

        let new = proxenos_mesh_cert::MeshRoot::generate();
        let now = 1_900_000_000;
        let (snapshot, allocations) =
            rig_sign_genesis(&new, &serde_json::to_vec(&genesis).unwrap(), now, 86_400).unwrap();
        let set = AuthorizedSet::from_snapshot(
            &snapshot,
            &new.root_public_sec1(),
            now,
            VerifierPolicy::AllowDevSoftware,
        )
        .unwrap();
        assert_eq!(set.epoch(), 1);
        assert_eq!(set.len(), 3);
        assert!(
            AuthorizedSet::from_snapshot(
                &snapshot,
                &old.root_public_sec1(),
                now,
                VerifierPolicy::AllowDevSoftware
            )
            .is_err(),
            "the genesis must not verify under the root being left"
        );
        let members = installed_members(&prost::Message::encode_to_vec(&snapshot))
            .unwrap()
            .members;
        for (old_uuid, endpoint, capability) in &installed {
            let (new_uuid, _, new_cap) = members
                .iter()
                .find(|(_, e, _)| e == endpoint)
                .expect("every endpoint carried");
            assert_eq!(new_cap, capability, "capability key verbatim");
            assert_ne!(new_uuid, old_uuid, "a fresh root allocates a fresh uuid");
            assert!(allocations.iter().any(|(e, u, p)| e == endpoint
                && u == new_uuid
                && p.as_deref() == Some(old_uuid.as_str())));
        }

        let transition = ceremony_request_v5("id-t", &[], &none, 29, &roster, &[]);
        let err = rig_sign_genesis(&new, &serde_json::to_vec(&transition).unwrap(), now, 86_400)
            .unwrap_err()
            .to_string();
        assert!(err.contains("installed_epoch 29"), "{err}");
    }

    #[test]
    fn rig_genesis_refuses_existing_members_and_grants() {
        let root = proxenos_mesh_cert::MeshRoot::generate();
        let roster = vec![(
            "01".repeat(32),
            crate::snapshot::hex_encode(
                &proxenos_mesh_cert::CapabilityKey::from_seed(&[7; 32]).public_bytes(),
            ),
            None,
        )];
        let carried = vec![(UUID_MAC.to_string(), "02".repeat(32), "c2".repeat(32))];
        let none = crate::grants::GrantsBlock::None;
        let with_existing = ceremony_request_v5("id-e", &carried, &none, 0, &roster, &[]);
        let err = rig_sign_genesis(&root, &serde_json::to_vec(&with_existing).unwrap(), 0, 60)
            .unwrap_err()
            .to_string();
        assert!(err.contains("no baseline"), "{err}");

        let replace = crate::grants::GrantsBlock::Replace {
            installed_seq: 0,
            refresh_interval_secs: None,
            records: vec![],
        };
        let with_grants = ceremony_request_v5("id-r", &[], &replace, 0, &roster, &[]);
        let err = rig_sign_genesis(&root, &serde_json::to_vec(&with_grants).unwrap(), 0, 60)
            .unwrap_err()
            .to_string();
        assert!(err.contains("no grants"), "{err}");

        // The validity arithmetic is checked: an overflow refuses, never wraps.
        let genesis = ceremony_request_v5("id-o", &[], &none, 0, &roster, &[]);
        let err = rig_sign_genesis(&root, &serde_json::to_vec(&genesis).unwrap(), u64::MAX, 60)
            .unwrap_err()
            .to_string();
        assert!(err.contains("overflows"), "{err}");

        // One endpoint twice is one seat enrolled twice: refused.
        let twice = vec![roster[0].clone(), roster[0].clone()];
        let doubled = ceremony_request_v5("id-d", &[], &none, 0, &twice, &[]);
        let err = rig_sign_genesis(&root, &serde_json::to_vec(&doubled).unwrap(), 0, 60)
            .unwrap_err()
            .to_string();
        assert!(err.contains("appears twice"), "{err}");
    }

    const KEYED_ENDPOINT: &str = "0101010101010101010101010101010101010101010101010101010101010101";
    const KEYLESS_ENDPOINT: &str =
        "0202020202020202020202020202020202020202020202020202020202020202";

    fn keyed_capability() -> String {
        crate::snapshot::hex_encode(
            &proxenos_mesh_cert::CapabilityKey::from_seed(&[7; 32]).public_bytes(),
        )
    }

    /// A genesis request of one keyed row and one row whose capability key
    /// is spelled by `capability`: JSON text placed after its endpoint id.
    fn genesis_with_a_second_row(capability: &str) -> Vec<u8> {
        format!(
            r#"{{"version": 5, "ceremony_id": "id-k", "installed_epoch": 0, "existing": [],
                "new": [{{"endpoint_id": "{KEYED_ENDPOINT}", "capability_pubkey": "{}"}},
                        {{"endpoint_id": "{KEYLESS_ENDPOINT}"{capability}}}],
                "relays": [], "grants": {{"op": "none"}}}}"#,
            keyed_capability()
        )
        .into_bytes()
    }

    /// The second row is signed with an empty slot, and the keyed row
    /// beside it keeps its key: the control that the slot is read per row.
    fn assert_the_second_row_is_keyless(capability: &str) {
        use proxenos_mesh_cert::{AuthorizedSet, VerifierPolicy};
        let root = proxenos_mesh_cert::MeshRoot::generate();
        let now = 1_900_000_000;
        let (snapshot, _) =
            rig_sign_genesis(&root, &genesis_with_a_second_row(capability), now, 86_400).unwrap();
        let set = AuthorizedSet::from_snapshot(
            &snapshot,
            &root.root_public_sec1(),
            now,
            VerifierPolicy::AllowDevSoftware,
        )
        .unwrap();
        assert_eq!(set.len(), 2);
        let members = installed_members(&prost::Message::encode_to_vec(&snapshot))
            .unwrap()
            .members;
        let slot_of = |endpoint: &str| {
            let (_, _, slot) = members
                .iter()
                .find(|(_, e, _)| e == endpoint)
                .expect("the endpoint is a member");
            slot.clone()
        };
        assert_eq!(slot_of(KEYLESS_ENDPOINT), "", "the slot is not empty");
        assert_eq!(slot_of(KEYED_ENDPOINT), keyed_capability());
    }

    #[test]
    fn rig_genesis_mints_an_empty_slot_for_an_absent_capability_key() {
        assert_the_second_row_is_keyless("");
    }

    #[test]
    fn rig_genesis_reads_a_null_capability_key_as_absent() {
        assert_the_second_row_is_keyless(r#", "capability_pubkey": null"#);
    }

    #[test]
    fn rig_genesis_reads_an_empty_capability_key_as_absent() {
        assert_the_second_row_is_keyless(r#", "capability_pubkey": """#);
    }

    #[test]
    fn rig_genesis_refuses_a_present_capability_key_that_is_not_32_hex_bytes() {
        let root = proxenos_mesh_cert::MeshRoot::generate();
        for bad in ["zz".to_string(), "c1".repeat(31), " ".to_string()] {
            let request = genesis_with_a_second_row(&format!(r#", "capability_pubkey": "{bad}""#));
            let err = rig_sign_genesis(&root, &request, 0, 60)
                .unwrap_err()
                .to_string();
            assert!(err.contains("is not 32 hex bytes"), "{bad:?}: {err}");
        }
    }

    /// The signed list holds an endpoint's bytes, so one endpoint spelled in
    /// two letter cases is one seat enrolled twice. The verifier refuses such
    /// a list whole (`DuplicateEndpointBinding`); the rig refuses to sign it.
    #[test]
    fn rig_genesis_refuses_one_endpoint_in_two_letter_cases() {
        let root = proxenos_mesh_cert::MeshRoot::generate();
        let request = String::from_utf8(genesis_with_a_second_row(""))
            .unwrap()
            .replace(KEYED_ENDPOINT, &"ab".repeat(32))
            .replace(KEYLESS_ENDPOINT, &"AB".repeat(32));
        let err = rig_sign_genesis(&root, request.as_bytes(), 1_900_000_000, 86_400)
            .unwrap_err()
            .to_string();
        assert!(err.contains("appears twice"), "{err}");
    }

    /// `uuid-map.tsv` is written from the allocations and is joined with the
    /// signed list by endpoint id, so an allocation holds its endpoint as the
    /// list does, in lower case, however the request spells it.
    #[test]
    fn rig_genesis_allocates_each_endpoint_as_the_signed_list_holds_it() {
        let root = proxenos_mesh_cert::MeshRoot::generate();
        let request = String::from_utf8(genesis_with_a_second_row(""))
            .unwrap()
            .replace(KEYLESS_ENDPOINT, &"AB".repeat(32));
        let (snapshot, allocations) =
            rig_sign_genesis(&root, request.as_bytes(), 1_900_000_000, 86_400).unwrap();
        let members = installed_members(&prost::Message::encode_to_vec(&snapshot))
            .unwrap()
            .members;
        assert_eq!(allocations.len(), 2);
        for (endpoint, uuid, _) in &allocations {
            let (_, listed, _) = members
                .iter()
                .find(|(member, _, _)| member == uuid)
                .expect("the row is a member");
            assert_eq!(endpoint, listed, "the map would not join with the list");
        }
        assert_eq!(allocations[1].0, "ab".repeat(32));
    }

    /// One capability key in two rows is one key bound to two seats. The
    /// verifier refuses such a list whole (`DuplicateCapabilityBinding`); the
    /// rig refuses to sign it, in either letter case. Rows with no key are
    /// not such a pair: as many as there are sign.
    #[test]
    fn rig_genesis_refuses_one_capability_key_in_two_rows() {
        let root = proxenos_mesh_cert::MeshRoot::generate();
        for spelling in [keyed_capability(), keyed_capability().to_uppercase()] {
            let request =
                genesis_with_a_second_row(&format!(r#", "capability_pubkey": "{spelling}""#));
            let err = rig_sign_genesis(&root, &request, 1_900_000_000, 86_400)
                .expect_err("one capability key in two rows was signed")
                .to_string();
            assert!(err.contains("capability key"), "{err}");
            assert!(err.contains("already has"), "{err}");
        }
        let keyless = String::from_utf8(genesis_with_a_second_row(""))
            .unwrap()
            .replace(
                &format!(r#", "capability_pubkey": "{}""#, keyed_capability()),
                "",
            );
        let (_, allocations) =
            rig_sign_genesis(&root, keyless.as_bytes(), 1_900_000_000, 86_400).unwrap();
        assert_eq!(allocations.len(), 2, "two rows with no key sign");
    }

    /// A misspelled key line is an unknown field, which the request's reader
    /// passes over, so that row has no key: the report is where the tool
    /// says so.
    #[test]
    fn the_genesis_report_names_each_member_minted_with_no_capability_key() {
        let root = proxenos_mesh_cert::MeshRoot::generate();
        let misspelled = format!(r#", "capability_pubky": "{}""#, keyed_capability());
        for second_row in ["", misspelled.as_str()] {
            let (snapshot, allocations) = rig_sign_genesis(
                &root,
                &genesis_with_a_second_row(second_row),
                1_900_000_000,
                86_400,
            )
            .unwrap();
            let report = genesis_report(&snapshot, &allocations).unwrap();
            assert_eq!(report.len(), 2, "{report:?}");
            assert!(report[0].contains(&KEYED_ENDPOINT[..8]), "{}", report[0]);
            assert!(report[0].contains("keys unchanged"), "{}", report[0]);
            assert!(!report[0].contains("NO capability key"), "{}", report[0]);
            assert!(report[1].contains(&KEYLESS_ENDPOINT[..8]), "{}", report[1]);
            assert!(report[1].contains("NO capability key"), "{}", report[1]);
            assert!(!report[1].contains("keys unchanged"), "{}", report[1]);
        }
        // A request may spell an endpoint in capitals; the signed list holds
        // it in lower case, and the report names it as the list does.
        let request = String::from_utf8(genesis_with_a_second_row(""))
            .unwrap()
            .replace(KEYLESS_ENDPOINT, &"AB".repeat(32));
        let (snapshot, allocations) =
            rig_sign_genesis(&root, request.as_bytes(), 1_900_000_000, 86_400).unwrap();
        let report = genesis_report(&snapshot, &allocations).unwrap();
        assert!(report[1].contains("abababab"), "{}", report[1]);
        assert!(report[1].contains("NO capability key"), "{}", report[1]);
    }
}
