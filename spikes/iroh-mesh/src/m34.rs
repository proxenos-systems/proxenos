// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC
//! m34 — byzantion/3.4 capstone: the recorded cross-node call — the
//! composition constants and the V2-AWARE ceremony-export verify.
//!
//! The `m34` bin reuses m22's log/relay parsers verbatim (the observability
//! contract is unchanged) and m24's phase/marks discipline. What is new
//! here: the six-member epoch-4 composition (the five durable seats + the
//! `stray` throwaway — omitted again at epoch 5, the revoked-issuer arm),
//! and a verify core that understands the byzantion/3.3 world: ceremony
//! request **v2** (`capability_pubkey` required per member) and exports
//! whose certs carry POPULATED tag-9 capability slots — `m15::verify_parts`
//! deliberately pins the pre-3.3 empty slot and would false-fail these.

use prost::Message as _;
use proxenos_mesh_cert::{
    AuthorizedSet, CERT_DOMAIN_LABEL_V3, CapabilityEnvelopePayload, CapabilityKey, CertError,
    CertPayload, ExternalKeyCustody, KEY_PROVENANCE_SE, SNAPSHOT_DOMAIN_LABEL_V3, SignedSnapshot,
    SnapshotPayload, VerifierPolicy, external_cert_signing_bytes, external_snapshot_signing_bytes,
    mint_envelope, verify_cert, verify_envelope,
};
use serde::Deserialize;

use crate::snapshot::hex_decode32;

/// The four proxd seats this run drives: the three durable ones (`mac`
/// Apple Silicon · `odin` + `frigg` x86_64 Linux, same LAN) plus `stray` —
/// the throwaway, a SECOND proxd co-located on the Mac (own state dir +
/// isolated `XDG_RUNTIME_DIR`, the m15-recorded socket gotcha).
pub const NODES: [&str; 4] = ["mac", "odin", "frigg", "stray"];

/// The epoch-4 membership: the five durable members + the throwaway.
pub const MEMBERS: [&str; 6] = ["mac", "odin", "frigg", "agora", "pub", "stray"];

/// The member OMITTED from the epoch-5 re-mint — the revoked-issuer arm's
/// subject (a re-mint without its cert; the durable five-member world is
/// untouched by the experiment).
pub const OMITTED: &str = "stray";

/// The durable proxd seats (the epoch-5 survivors).
pub fn survivors() -> impl Iterator<Item = &'static str> {
    NODES.iter().copied().filter(|n| *n != OMITTED)
}

/// The epoch-5 membership: everyone but the throwaway.
pub fn epoch5_members() -> impl Iterator<Item = &'static str> {
    MEMBERS.iter().copied().filter(|n| *n != OMITTED)
}

/// The M1.5 root's fingerprint under the runbook recipe
/// (`shasum -a 256 root-pub.sec1 | cut -c1-16`) — the durable-root constant
/// every ceremony's step 5 compares against.
pub const M15_FINGERPRINT: &str = "9ed016bec53df028";

/// The v2 ceremony request, read side — the CLOSED m34 run's artifact shape
/// (the compose side moved to v3 at byzantion/5.2:
/// [`crate::ceremony::ceremony_request_v3`]; a v3-aware reader is the m55
/// runner's business). Deny-unknown is the PHONE's job; this reader only
/// needs the member triples.
#[derive(Debug, Deserialize)]
pub struct V2Request {
    /// Must be 2 (the caller checks and refuses loudly otherwise).
    pub version: u64,
    /// Replay identity, nothing more.
    pub ceremony_id: String,
    /// The full desired membership.
    pub members: Vec<V2Member>,
}

/// One v2 request member.
#[derive(Debug, Deserialize)]
pub struct V2Member {
    /// Becomes the cert's `device_uuid`.
    pub name: String,
    /// The 32-byte Ed25519 iroh EndpointId, lowercase hex.
    pub endpoint_id: String,
    /// The 32-byte Ed25519 capability public key, lowercase hex — the
    /// cert's tag-9 slot (v2's required-per-member field).
    pub capability_pubkey: String,
}

/// The app-default validity ceiling sanity bound (the m15 constant, kept).
const VALIDITY_CEILING_SECS: u64 = 31 * 24 * 3600;

/// The verify verdicts for a v2-era export, one flag per claim.
#[derive(Debug)]
pub struct VerifyV2Outcome {
    /// Snapshot outer-verifies under `Production` at the EXPECTED epoch and
    /// every requested member's EndpointId is admitted (set size exact).
    pub admitted: bool,
    /// Every cert walks (`verify_cert`, `Production`) with provenance `se`.
    pub provenance_all_se: bool,
    /// Cert fields match the request + the app defaults (operator/member/
    /// depth 1/no routes/not_before 0/sane not_after/issuer = the root).
    pub cert_fields_ok: bool,
    /// Every cert's tag-9 slot equals the REQUEST's `capability_pubkey` for
    /// that member, is 32 bytes, and differs from the endpoint id (the v2
    /// mint-enforced rule, re-checked on the consuming side).
    pub capability_slots_ok: bool,
    /// Mac-side external-assembly rebuild is byte-equal per cert (the H6
    /// discipline, slot included — tag 9 passes through verbatim).
    pub payload_identity: bool,
    /// The snapshot payload byte-equals a Mac-side rebuild.
    pub snapshot_payload_identity: bool,
    /// Honest per-cert notes.
    pub details: Vec<String>,
}

impl VerifyV2Outcome {
    pub fn all_ok(&self) -> bool {
        self.admitted
            && self.provenance_all_se
            && self.cert_fields_ok
            && self.capability_slots_ok
            && self.payload_identity
            && self.snapshot_payload_identity
    }

    fn failed(detail: String) -> Self {
        Self {
            admitted: false,
            provenance_all_se: false,
            cert_fields_ok: false,
            capability_slots_ok: false,
            payload_identity: false,
            snapshot_payload_identity: false,
            details: vec![detail],
        }
    }
}

/// Verify a phone-exported v2-era snapshot against its v2 request: the m15
/// core with the capability slot as a first-class claim. Malformed request
/// entries are hard errors (the request is OUR artifact); everything about
/// the phone export degrades to a false flag with a detail line.
pub fn verify_v2_parts(
    root_pub: &[u8],
    snapshot_bytes: &[u8],
    request: &V2Request,
    expected_epoch: u64,
    now: u64,
) -> anyhow::Result<VerifyV2Outcome> {
    anyhow::ensure!(
        request.version == 2,
        "request version {} is not the v2 contract",
        request.version
    );
    let snap = match SignedSnapshot::decode(snapshot_bytes) {
        Ok(s) => s,
        Err(e) => {
            return Ok(VerifyV2Outcome::failed(format!(
                "snapshot does not decode: {e}"
            )));
        }
    };
    let set = match AuthorizedSet::from_snapshot(&snap, root_pub, now, VerifierPolicy::Production) {
        Ok(s) => s,
        Err(e) => {
            return Ok(VerifyV2Outcome::failed(format!(
                "snapshot rejected under Production: {e}"
            )));
        }
    };

    let mut details = Vec::new();
    let mut admitted = set.epoch() == expected_epoch && set.len() == request.members.len();
    for member in &request.members {
        let id = hex_decode32(&member.endpoint_id).ok_or_else(|| {
            anyhow::anyhow!("request member {}: bad endpoint_id hex", member.name)
        })?;
        let contained = set.contains(&id);
        admitted &= contained;
        details.push(format!(
            "member {}: admitted_under_production={contained}",
            member.name
        ));
    }

    let payload = match SnapshotPayload::decode(snap.payload.as_slice()) {
        Ok(p) => p,
        Err(e) => {
            return Ok(VerifyV2Outcome::failed(format!(
                "snapshot payload does not decode: {e}"
            )));
        }
    };
    let mut provenance_all_se = !payload.certs.is_empty();
    let mut cert_fields_ok =
        payload.certs.len() == request.members.len() && payload.revocation.is_none();
    let mut capability_slots_ok = !payload.certs.is_empty();
    let mut payload_identity = !payload.certs.is_empty();

    for cert in &payload.certs {
        let p = match verify_cert(cert, root_pub, now, VerifierPolicy::Production) {
            Ok(p) => p,
            Err(e) => {
                details.push(format!("cert verify failed under Production: {e}"));
                provenance_all_se = false;
                cert_fields_ok = false;
                capability_slots_ok = false;
                payload_identity = false;
                continue;
            }
        };
        provenance_all_se &= p.key_provenance == KEY_PROVENANCE_SE;
        let member = request.members.iter().find(|m| {
            hex_decode32(&m.endpoint_id).map(|i| i.to_vec()) == Some(p.endpoint_id.clone())
        });
        let Some(member) = member else {
            details.push(format!(
                "cert for device {:?}: EndpointId not in the request",
                p.device_uuid
            ));
            cert_fields_ok = false;
            capability_slots_ok = false;
            payload_identity = false;
            continue;
        };
        cert_fields_ok &= p.device_uuid == member.name
            && p.user_id == "operator"
            && p.role == "member"
            && p.chain_depth == 1
            && p.allowed_routes.is_empty()
            && p.not_before_unix == 0
            && p.not_after_unix > now
            && p.not_after_unix <= now + VALIDITY_CEILING_SECS
            && p.issuer_key_sec1 == root_pub;

        // The v2 claim: the tag-9 slot is exactly the requested capability
        // key, 32 bytes, and never the endpoint id (mint-enforced on-phone;
        // re-checked here on the consuming side).
        let requested_cap = hex_decode32(&member.capability_pubkey).ok_or_else(|| {
            anyhow::anyhow!("request member {}: bad capability_pubkey hex", member.name)
        })?;
        let slot_ok = p.capability_pubkey == requested_cap.to_vec()
            && p.capability_pubkey.len() == 32
            && p.capability_pubkey != p.endpoint_id;
        capability_slots_ok &= slot_ok;
        details.push(format!(
            "member {}: capability_slot_matches_request={slot_ok}",
            member.name
        ));

        // The H6 comparison: rebuild the expected signing bytes with the
        // production external builder — tag 9 rides through verbatim — and
        // byte-compare the payload underneath (signing bytes are
        // LABEL || payload; the label tracks the live format — v3 since
        // gortyn/1.1).
        let rebuilt = external_cert_signing_bytes(
            CertPayload {
                endpoint_id: p.endpoint_id.clone(),
                device_uuid: member.name.clone(),
                user_id: "operator".to_string(),
                role: "member".to_string(),
                chain_depth: 1,
                allowed_routes: vec![],
                not_after_unix: p.not_after_unix,
                format_version: 0,
                capability_pubkey: requested_cap.to_vec(),
                transport_key_kind: 0,
                not_before_unix: p.not_before_unix,
                key_provenance: 0,
                issuer_key_sec1: vec![],
            },
            ExternalKeyCustody::SecureEnclave,
            root_pub,
        )?;
        let identical = rebuilt.strip_prefix(CERT_DOMAIN_LABEL_V3) == Some(cert.payload.as_slice());
        payload_identity &= identical;
        details.push(format!(
            "member {}: payload_format_identity={identical} not_after={}",
            member.name, p.not_after_unix
        ));
    }

    // An entry signed before the relay input rule still verifies, but mint
    // no longer builds it: that is a byte-identity failure, not an abort.
    let snapshot_payload_identity = match external_snapshot_signing_bytes(
        expected_epoch,
        &payload.certs,
        None,
        &payload.relays,
        root_pub,
    ) {
        Ok(rebuilt) => {
            rebuilt.strip_prefix(SNAPSHOT_DOMAIN_LABEL_V3) == Some(snap.payload.as_slice())
        }
        Err(CertError::InvalidRelayEntry(reason)) => {
            details.push(format!("snapshot rebuild: mint refuses {reason}"));
            false
        }
        Err(e) => return Err(e.into()),
    };

    Ok(VerifyV2Outcome {
        admitted,
        provenance_all_se,
        cert_fields_ok,
        capability_slots_ok,
        payload_identity,
        snapshot_payload_identity,
        details,
    })
}

/// The functional half of the ceremony gate: an envelope minted under a
/// member's PROVISIONED capability secret verifies against the installed
/// set (audience = the verifier member). Returns the denial reason on
/// failure so the caller's detail line names it.
pub fn envelope_round_trip(
    set: &AuthorizedSet,
    issuer_device: &str,
    issuer_capability_seed: &[u8; 32],
    audience_device: &str,
    verifier_endpoint: &[u8; 32],
    grant_payload: Vec<u8>,
    now: u64,
) -> Result<(), String> {
    let key = CapabilityKey::from_seed(issuer_capability_seed);
    let envelope = mint_envelope(
        &key,
        CapabilityEnvelopePayload {
            format_version: 0, // stamped by mint
            grant_payload,
            issuer_device_uuid: issuer_device.to_string(),
            audience_device_uuid: audience_device.to_string(),
            issued_at_unix: now,
            expires_at_unix: now + 3600,
            on_behalf_of_session: "00000000-0000-4000-8000-000000000000".to_string(),
        },
    )
    .map_err(|e| e.reason().to_string())?;
    verify_envelope(&envelope, verifier_endpoint, set, now)
        .map(|_| ())
        .map_err(|e| e.reason().to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use p256::ecdsa::signature::Signer;
    use p256::ecdsa::{Signature, SigningKey};
    use proxenos_mesh_cert::{
        RELAY_ROLE_RELAY, RelayEntry, assemble_cert_from_signing_bytes,
        assemble_snapshot_from_signing_bytes,
    };

    const NOW: u64 = 1_800_000_000;

    // Canonical device UUIDs (the v3 grammar, ADR 0030) — synthetic
    // patterned literals, mnemonic ASCII tails (the pre-v3 fixtures were
    // the bare names "a"/"b"). Real allocation is the phone's CSPRNG.
    const DEV_A: &str = "00000000-0000-4000-8000-000000000061";
    const DEV_B: &str = "00000000-0000-4000-8000-000000000062";

    #[test]
    fn composition_constants_are_the_spec() {
        assert_eq!(NODES.len(), 4);
        assert_eq!(MEMBERS.len(), 6);
        assert!(NODES.iter().all(|n| MEMBERS.contains(n)));
        assert!(MEMBERS.contains(&"agora") && MEMBERS.contains(&"pub"));
        assert!(NODES.contains(&OMITTED));
        assert_eq!(survivors().count(), 3);
        assert!(survivors().all(|n| n != OMITTED));
        assert_eq!(epoch5_members().count(), 5);
        assert!(epoch5_members().all(|n| n != OMITTED));
        // The durable five survive the omission; the throwaway is a NODE
        // (it runs a proxd) but never a durable member.
        assert!(epoch5_members().any(|n| n == "agora"));
        assert!(epoch5_members().any(|n| n == "pub"));
        assert!(!epoch5_members().any(|n| n == "stray"));
    }

    fn cap_seed(i: u8) -> [u8; 32] {
        [i; 32]
    }

    fn request(members: &[(&str, [u8; 32], [u8; 32])]) -> V2Request {
        V2Request {
            version: 2,
            ceremony_id: "f4b2e9c0-0000-4000-8000-000000000000".to_string(),
            members: members
                .iter()
                .map(|(name, id, seed)| V2Member {
                    name: name.to_string(),
                    endpoint_id: crate::snapshot::hex_encode(id),
                    capability_pubkey: crate::snapshot::hex_encode(
                        &CapabilityKey::from_seed(seed).public_bytes(),
                    ),
                })
                .collect(),
        }
    }

    fn phone_like_fields(name: &str, id: [u8; 32], cap: Vec<u8>) -> CertPayload {
        CertPayload {
            endpoint_id: id.to_vec(),
            device_uuid: name.to_string(),
            user_id: "operator".to_string(),
            role: "member".to_string(),
            chain_depth: 1,
            allowed_routes: vec![],
            not_after_unix: NOW + 30 * 24 * 3600,
            format_version: 0,
            capability_pubkey: cap,
            transport_key_kind: 0,
            not_before_unix: 0,
            key_provenance: 0,
            issuer_key_sec1: vec![],
        }
    }

    /// Build artifacts the way the PHONE does post-3.3: the external-mint
    /// path with POPULATED tag-9 slots (software p256 — the RawRoot
    /// pattern; the phone's key is the SE).
    fn phone_like_artifacts(
        signer: &SigningKey,
        members: &[(&str, [u8; 32], [u8; 32])],
        epoch: u64,
    ) -> (Vec<u8>, Vec<u8>) {
        let issuer = signer.verifying_key().to_sec1_bytes().to_vec();
        let certs: Vec<_> = members
            .iter()
            .map(|(name, id, seed)| {
                let cap = CapabilityKey::from_seed(seed).public_bytes().to_vec();
                let bytes = external_cert_signing_bytes(
                    phone_like_fields(name, *id, cap),
                    ExternalKeyCustody::SecureEnclave,
                    &issuer,
                )
                .unwrap();
                let sig: Signature = signer.sign(&bytes);
                assemble_cert_from_signing_bytes(bytes, sig.to_bytes().to_vec()).unwrap()
            })
            .collect();
        let signing_bytes =
            external_snapshot_signing_bytes(epoch, &certs, None, &[], &issuer).unwrap();
        let sig: Signature = signer.sign(&signing_bytes);
        let snap =
            assemble_snapshot_from_signing_bytes(signing_bytes, sig.to_bytes().to_vec()).unwrap();
        (issuer, snap.encode_to_vec())
    }

    #[test]
    fn v2_phone_like_artifacts_pass_at_the_ceremony_epoch() {
        let signer = <SigningKey as p256::elliptic_curve::Generate>::generate();
        let members = [
            (DEV_A, [1u8; 32], cap_seed(0x11)),
            (DEV_B, [2u8; 32], cap_seed(0x22)),
        ];
        let (root_pub, snap) = phone_like_artifacts(&signer, &members, 4);
        let req = request(&members);
        let out = verify_v2_parts(&root_pub, &snap, &req, 4, NOW).unwrap();
        assert!(out.all_ok(), "expected all-ok, got {out:?}");
        // Epoch-parametric: the same export FAILS admitted at another epoch.
        let out = verify_v2_parts(&root_pub, &snap, &req, 5, NOW).unwrap();
        assert!(!out.admitted && !out.all_ok());
    }

    #[test]
    fn capability_slot_drift_fails_the_slot_claim() {
        // The export carries a DIFFERENT key in b's slot than the request
        // asked for: slots flag AND byte-identity both catch it.
        let signer = <SigningKey as p256::elliptic_curve::Generate>::generate();
        let minted = [
            (DEV_A, [1u8; 32], cap_seed(0x11)),
            (DEV_B, [2u8; 32], cap_seed(0x99)),
        ];
        let requested = [
            (DEV_A, [1u8; 32], cap_seed(0x11)),
            (DEV_B, [2u8; 32], cap_seed(0x22)),
        ];
        let (root_pub, snap) = phone_like_artifacts(&signer, &minted, 4);
        let out = verify_v2_parts(&root_pub, &snap, &request(&requested), 4, NOW).unwrap();
        assert!(out.admitted, "membership still admits");
        assert!(!out.capability_slots_ok && !out.payload_identity && !out.all_ok());
    }

    #[test]
    fn empty_slot_fails_the_v2_claims() {
        // A pre-3.3-shaped export (empty tag 9) against a v2 request: the
        // slot claim and byte-identity fail; this is exactly the case
        // m15::verify_parts would wrongly bless.
        let signer = <SigningKey as p256::elliptic_curve::Generate>::generate();
        let issuer = signer.verifying_key().to_sec1_bytes().to_vec();
        let members = [(DEV_A, [1u8; 32], cap_seed(0x11))];
        let certs: Vec<_> = members
            .iter()
            .map(|(name, id, _)| {
                let bytes = external_cert_signing_bytes(
                    phone_like_fields(name, *id, vec![]),
                    ExternalKeyCustody::SecureEnclave,
                    &issuer,
                )
                .unwrap();
                let sig: Signature = signer.sign(&bytes);
                assemble_cert_from_signing_bytes(bytes, sig.to_bytes().to_vec()).unwrap()
            })
            .collect();
        let signing_bytes = external_snapshot_signing_bytes(4, &certs, None, &[], &issuer).unwrap();
        let sig: Signature = signer.sign(&signing_bytes);
        let snap = assemble_snapshot_from_signing_bytes(signing_bytes, sig.to_bytes().to_vec())
            .unwrap()
            .encode_to_vec();
        let out = verify_v2_parts(&issuer, &snap, &request(&members), 4, NOW).unwrap();
        assert!(!out.capability_slots_ok && !out.payload_identity && !out.all_ok());
    }

    #[test]
    fn v1_request_is_refused_loudly() {
        let req = V2Request {
            version: 1,
            ceremony_id: "x".into(),
            members: vec![],
        };
        assert!(verify_v2_parts(&[], &[], &req, 4, NOW).is_err());
    }

    #[test]
    fn envelope_round_trip_against_the_installed_set() {
        let signer = <SigningKey as p256::elliptic_curve::Generate>::generate();
        let members = [
            (DEV_A, [1u8; 32], cap_seed(0x11)),
            (DEV_B, [2u8; 32], cap_seed(0x22)),
        ];
        let (root_pub, snap_bytes) = phone_like_artifacts(&signer, &members, 4);
        let snap = SignedSnapshot::decode(snap_bytes.as_slice()).unwrap();
        let set = AuthorizedSet::from_snapshot(&snap, &root_pub, NOW, VerifierPolicy::Production)
            .unwrap();

        // a → b verifies with b's endpoint as the verifier…
        assert_eq!(
            envelope_round_trip(
                &set,
                DEV_A,
                &cap_seed(0x11),
                DEV_B,
                &[2u8; 32],
                vec![7],
                NOW
            ),
            Ok(())
        );
        // …and the audience-mismatch shape refuses when the verifier is not
        // the audience (the clause-4 semantics the live arm drives).
        assert_eq!(
            envelope_round_trip(
                &set,
                DEV_A,
                &cap_seed(0x11),
                DEV_B,
                &[1u8; 32],
                vec![7],
                NOW
            ),
            Err("audience_mismatch".to_string())
        );
        // A non-provisioned issuer seed fails the signature clause.
        assert_eq!(
            envelope_round_trip(
                &set,
                DEV_A,
                &cap_seed(0x33),
                DEV_B,
                &[2u8; 32],
                vec![7],
                NOW
            ),
            Err("bad_signature".to_string())
        );
    }

    #[test]
    fn a_relay_entry_signed_before_the_input_rule_fails_identity_by_position() {
        // `:443` passes the form rules verify keeps, not the input rule mint
        // now applies: the report says so instead of erroring.
        let signer = <SigningKey as p256::elliptic_curve::Generate>::generate();
        let members = [(DEV_A, [1u8; 32], cap_seed(0x11))];
        let (root_pub, snap) = phone_like_artifacts(&signer, &members, 4);
        let mut payload = SnapshotPayload::decode(
            SignedSnapshot::decode(snap.as_slice())
                .unwrap()
                .payload
                .as_slice(),
        )
        .unwrap();
        payload.relays.push(RelayEntry {
            name: "fsn1".into(),
            url: "https://fsn1.relay.example.com:443".into(),
            region: String::new(),
            roles: RELAY_ROLE_RELAY,
        });
        let mut signing_bytes = SNAPSHOT_DOMAIN_LABEL_V3.to_vec();
        signing_bytes.extend_from_slice(&payload.encode_to_vec());
        let sig: Signature = signer.sign(&signing_bytes);
        let snap = assemble_snapshot_from_signing_bytes(signing_bytes, sig.to_bytes().to_vec())
            .unwrap()
            .encode_to_vec();
        let out = verify_v2_parts(&root_pub, &snap, &request(&members), 4, NOW).unwrap();
        assert!(out.admitted && out.payload_identity, "{out:?}");
        assert!(!out.snapshot_payload_identity && !out.all_ok(), "{out:?}");
        assert!(
            out.details
                .iter()
                .any(|d| d.starts_with("snapshot rebuild: mint refuses relay entry 1: ")),
            "{:?}",
            out.details
        );
    }
}
