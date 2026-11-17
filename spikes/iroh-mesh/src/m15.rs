// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC
//! m15 verification core — the Mac-side check of the ACTUAL phone-exported
//! artifacts with the production crate under `Production` policy (this
//! replaces on-device self-verify: the consuming-side check is the claim
//! that matters), plus the live H6 payload-format-identity comparison.
//!
//! Pure functions over bytes so the checks unit-test without a phone: the
//! positive fixture is a software key driving the SAME external-mint path
//! the app uses (the RawRoot pattern), the negative is a `dev_software`
//! `MeshRoot` provision that must fail under `Production`.

use anyhow::Context;
use prost::Message as _;
use proxenos_mesh_cert::{
    AuthorizedSet, CERT_DOMAIN_LABEL_V3, CertError, CertPayload, ExternalKeyCustody,
    KEY_PROVENANCE_SE, SNAPSHOT_DOMAIN_LABEL_V3, SignedSnapshot, SnapshotPayload, VerifierPolicy,
    external_cert_signing_bytes, external_snapshot_signing_bytes, verify_cert,
};
use serde::Deserialize;

use crate::snapshot::hex_decode32;

/// The provisioning-request JSON `m15 prep` emits and the phone consumes —
/// public `{name, endpoint_id}` pairs only.
#[derive(Debug, Deserialize)]
pub struct ProvisionRequest {
    /// The members to provision (the stranger is deliberately absent).
    pub members: Vec<RequestMember>,
}

/// One requested member.
#[derive(Debug, Deserialize)]
pub struct RequestMember {
    /// Becomes the cert's `device_uuid`.
    pub name: String,
    /// The 32-byte Ed25519 iroh EndpointId, lowercase hex.
    pub endpoint_id: String,
}

/// The verify verdicts, one flag per claim (the runner maps them onto the
/// M1.5 gating criteria; `details` carries the honest per-cert notes).
#[derive(Debug)]
pub struct VerifyOutcome {
    /// Snapshot outer-verifies under `Production` at the EXPECTED epoch, and
    /// every requested member's EndpointId is admitted.
    pub admitted: bool,
    /// Every cert walks (`verify_cert`, `Production`) with provenance `se`.
    pub provenance_all_se: bool,
    /// Cert fields match the request + the app defaults (operator/member/
    /// depth 1/no routes/no capability key/not_before 0/sane not_after/
    /// issuer = the phone root).
    pub cert_fields_ok: bool,
    /// The H6 live comparison: expected payload bytes constructed Mac-side
    /// (`external_cert_signing_bytes`, `se`, the phone's issuer pub — the
    /// label stripped for the compare) are BYTE-EQUAL to the phone cert's
    /// embedded payload. The validity bounds are taken from the decoded
    /// payload (the phone's clock set them) and sanity-checked under
    /// `cert_fields_ok`; every other field is pinned from the
    /// request/defaults — byte-equality is the ENCODING-identity claim.
    pub payload_identity: bool,
    /// The snapshot payload byte-equals a Mac-side
    /// `external_snapshot_signing_bytes` rebuild (label stripped; the relay
    /// set rebuilt from the decoded payload — encode/decode identity).
    pub snapshot_payload_identity: bool,
    /// Honest per-check notes (matched lines, per-cert verdicts, failures).
    pub details: Vec<String>,
}

impl VerifyOutcome {
    /// Every gating flag true.
    pub fn all_ok(&self) -> bool {
        self.admitted
            && self.provenance_all_se
            && self.cert_fields_ok
            && self.payload_identity
            && self.snapshot_payload_identity
    }

    fn failed(detail: String) -> Self {
        Self {
            admitted: false,
            provenance_all_se: false,
            cert_fields_ok: false,
            payload_identity: false,
            snapshot_payload_identity: false,
            details: vec![detail],
        }
    }
}

/// The app's mint defaults (`ProvisionFlow` in ios/ProxenosRoot) — mirrored
/// here for the Mac-side rebuild.
const VALIDITY_CEILING_SECS: u64 = 31 * 24 * 3600;

/// Verify phone-exported artifacts against the request. Malformed request
/// entries are hard errors (the request is OUR artifact); everything about
/// the phone exports degrades to a false-flag outcome with a detail line —
/// the runner records, never panics. `expected_epoch` is 1 for the m15
/// provisioning run; the m24 ceremony exports verify at 2 and 3.
pub fn verify_parts(
    root_pub: &[u8],
    snapshot_bytes: &[u8],
    request: &ProvisionRequest,
    expected_epoch: u64,
    now: u64,
) -> anyhow::Result<VerifyOutcome> {
    let snap = match SignedSnapshot::decode(snapshot_bytes) {
        Ok(s) => s,
        Err(e) => {
            return Ok(VerifyOutcome::failed(format!(
                "snapshot does not decode: {e}"
            )));
        }
    };
    let set = match AuthorizedSet::from_snapshot(&snap, root_pub, now, VerifierPolicy::Production) {
        Ok(s) => s,
        Err(e) => {
            return Ok(VerifyOutcome::failed(format!(
                "snapshot rejected under Production: {e}"
            )));
        }
    };

    let mut details = Vec::new();
    let mut admitted = set.epoch() == expected_epoch && set.len() == request.members.len();
    for member in &request.members {
        let id = hex_decode32(&member.endpoint_id)
            .with_context(|| format!("request member {}: bad endpoint_id hex", member.name))?;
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
            return Ok(VerifyOutcome::failed(format!(
                "snapshot payload does not decode: {e}"
            )));
        }
    };
    let mut provenance_all_se = !payload.certs.is_empty();
    let mut cert_fields_ok =
        payload.certs.len() == request.members.len() && payload.revocation.is_none();
    let mut payload_identity = !payload.certs.is_empty();

    for cert in &payload.certs {
        let p = match verify_cert(cert, root_pub, now, VerifierPolicy::Production) {
            Ok(p) => p,
            Err(e) => {
                details.push(format!("cert verify failed under Production: {e}"));
                provenance_all_se = false;
                cert_fields_ok = false;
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
            payload_identity = false;
            continue;
        };
        cert_fields_ok &= p.device_uuid == member.name
            && p.user_id == "operator"
            && p.role == "member"
            && p.chain_depth == 1
            && p.allowed_routes.is_empty()
            && p.capability_pubkey.is_empty()
            && p.not_before_unix == 0
            && p.not_after_unix > now
            && p.not_after_unix <= now + VALIDITY_CEILING_SECS
            && p.issuer_key_sec1 == root_pub;

        // The H6 comparison, live: rebuild the expected signing bytes with
        // the production builder and byte-compare the payload underneath
        // (signing bytes are LABEL || payload; the label tracks the live
        // format — v3 since gortyn/1.1).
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
                capability_pubkey: vec![],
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

    Ok(VerifyOutcome {
        admitted,
        provenance_all_se,
        cert_fields_ok,
        payload_identity,
        snapshot_payload_identity,
        details,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use p256::ecdsa::signature::Signer;
    use p256::ecdsa::{Signature, SigningKey};
    use proxenos_mesh_cert::{
        MeshRoot, RELAY_ROLE_RELAY, RelayEntry, assemble_cert_from_signing_bytes,
        assemble_snapshot_from_signing_bytes,
    };

    const NOW: u64 = 1_800_000_000;

    // Canonical device UUIDs (the v3 grammar, ADR 0030) — synthetic
    // patterned literals, mnemonic ASCII tails (the pre-v3 fixtures were
    // the bare names "a"/"b"). Real allocation is the phone's CSPRNG.
    const DEV_A: &str = "00000000-0000-4000-8000-000000000061";
    const DEV_B: &str = "00000000-0000-4000-8000-000000000062";

    fn request(members: &[(&str, [u8; 32])]) -> ProvisionRequest {
        ProvisionRequest {
            members: members
                .iter()
                .map(|(name, id)| RequestMember {
                    name: name.to_string(),
                    endpoint_id: crate::snapshot::hex_encode(id),
                })
                .collect(),
        }
    }

    fn phone_like_fields(name: &str, id: [u8; 32], role: &str) -> CertPayload {
        CertPayload {
            endpoint_id: id.to_vec(),
            device_uuid: name.to_string(),
            user_id: "operator".to_string(),
            role: role.to_string(),
            chain_depth: 1,
            allowed_routes: vec![],
            not_after_unix: NOW + 30 * 24 * 3600,
            format_version: 0,
            capability_pubkey: vec![],
            transport_key_kind: 0,
            not_before_unix: 0,
            key_provenance: 0,
            issuer_key_sec1: vec![],
        }
    }

    /// Build artifacts the way the PHONE does: the external-mint path,
    /// signed by a key this crate never holds as a `MeshRoot` (here p256
    /// software — the RawRoot pattern; the phone's is the SE).
    fn phone_like_artifacts(
        signer: &SigningKey,
        members: &[(&str, [u8; 32])],
        role: &str,
        epoch: u64,
    ) -> (Vec<u8>, Vec<u8>) {
        let issuer = signer.verifying_key().to_sec1_bytes().to_vec();
        let certs: Vec<_> = members
            .iter()
            .map(|(name, id)| {
                let bytes = external_cert_signing_bytes(
                    phone_like_fields(name, *id, role),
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
    fn phone_like_external_artifacts_pass() {
        let signer = <SigningKey as p256::elliptic_curve::Generate>::generate();
        let members = [(DEV_A, [1u8; 32]), (DEV_B, [2u8; 32])];
        let (root_pub, snap) = phone_like_artifacts(&signer, &members, "member", 1);
        let out = verify_parts(&root_pub, &snap, &request(&members), 1, NOW).unwrap();
        assert!(out.all_ok(), "expected all-ok, got {out:?}");
    }

    #[test]
    fn epoch_parametric_verify_matches_the_ceremony_epoch() {
        // The m24 shape: an epoch-2 re-mint verifies at expected_epoch 2 and
        // FAILS admitted at 1 (the epoch is a claim the verifier pins).
        let signer = <SigningKey as p256::elliptic_curve::Generate>::generate();
        let members = [(DEV_A, [1u8; 32]), (DEV_B, [2u8; 32])];
        let (root_pub, snap) = phone_like_artifacts(&signer, &members, "member", 2);
        let out = verify_parts(&root_pub, &snap, &request(&members), 2, NOW).unwrap();
        assert!(out.all_ok(), "expected all-ok at epoch 2, got {out:?}");
        let out = verify_parts(&root_pub, &snap, &request(&members), 1, NOW).unwrap();
        assert!(!out.admitted && !out.all_ok());
    }

    #[test]
    fn dev_software_provision_fails_under_production() {
        // The negative-arm shape: a validly-signed MeshRoot (dev_software)
        // snapshot over the same members — admitted must be false (the
        // individually-invalid certs drop; empty membership).
        let root = MeshRoot::generate();
        let members = [(DEV_A, [1u8; 32]), (DEV_B, [2u8; 32])];
        let certs: Vec<_> = members
            .iter()
            .map(|(name, id)| root.mint(phone_like_fields(name, *id, "member")).unwrap())
            .collect();
        let snap = root
            .sign_snapshot(1, &certs, &[])
            .expect("sign snapshot")
            .encode_to_vec();
        let out =
            verify_parts(&root.root_public_sec1(), &snap, &request(&members), 1, NOW).unwrap();
        assert!(!out.admitted && !out.provenance_all_se && !out.all_ok());
    }

    #[test]
    fn field_drift_breaks_identity_and_fields() {
        // A validly-signed external cert whose role differs from the app
        // default: fields flag AND the byte-identity rebuild both catch it.
        let signer = <SigningKey as p256::elliptic_curve::Generate>::generate();
        let members = [(DEV_A, [1u8; 32])];
        let (root_pub, snap) = phone_like_artifacts(&signer, &members, "admin", 1);
        let out = verify_parts(&root_pub, &snap, &request(&members), 1, NOW).unwrap();
        assert!(out.admitted, "an se cert with an odd role still admits");
        assert!(!out.cert_fields_ok && !out.payload_identity && !out.all_ok());
    }

    #[test]
    fn a_relay_entry_signed_before_the_input_rule_fails_identity_by_position() {
        // `:443` passes the form rules verify keeps, not the input rule mint
        // now applies: the report says so instead of erroring.
        let signer = <SigningKey as p256::elliptic_curve::Generate>::generate();
        let members = [(DEV_A, [1u8; 32])];
        let (root_pub, snap) = phone_like_artifacts(&signer, &members, "member", 1);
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
        let out = verify_parts(&root_pub, &snap, &request(&members), 1, NOW).unwrap();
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
