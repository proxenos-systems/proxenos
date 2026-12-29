// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! The shared ingest verification edge: decode + verify snapshot bytes
//! against the PINNED anchor under the configured policy. Every intake
//! channel — the read-only boot file (startup + SIGHUP; the ZDR deploy
//! channel), member publish, and reconciliation pulls — routes its bytes
//! through here on the way into the ONE install gate
//! (`store::AgoraState::install`). Hygiene, not trust: consumers always
//! re-verify under their own pinned root and policy (H9).

use prost::Message;
use proxenos_mesh_cert::{
    AuthorizedSet, SignedSnapshot, SnapshotHashes, SnapshotPayload, VerifierPolicy,
};

/// Wall-clock seconds for validity-window checks.
pub fn now_unix() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

/// Decode + verify snapshot bytes against the pinned root, with every
/// cert-validity check read at `now`. A hard `Err` (undecodable, outer
/// signature, authority mismatch, alien version, unverifiable revocation)
/// means the caller keeps its installed state — fail closed.
pub fn verify_snapshot_bytes(
    root_pub: &[u8],
    bytes: &[u8],
    policy: VerifierPolicy,
    now: u64,
) -> anyhow::Result<AuthorizedSet> {
    let snapshot = SignedSnapshot::decode(bytes).map_err(|e| anyhow::anyhow!("decode: {e}"))?;
    AuthorizedSet::from_snapshot(&snapshot, root_pub, now, policy)
        .map_err(|e| anyhow::anyhow!("verify: {e}"))
}

/// Decode snapshot bytes and check the root's signature alone: no certificate, no
/// revocation list, no clock. The payload comes with its hash. The words of a
/// refusal are [`verify_snapshot_bytes`]'s.
pub(crate) fn root_signed_payload(
    root_pub: &[u8],
    bytes: &[u8],
) -> anyhow::Result<(SnapshotPayload, [u8; 32])> {
    let snapshot = SignedSnapshot::decode(bytes).map_err(|e| anyhow::anyhow!("decode: {e}"))?;
    let payload = proxenos_mesh_cert::verify_snapshot_root_signature(&snapshot, root_pub)
        .map_err(|e| anyhow::anyhow!("verify: {e}"))?;
    Ok((payload, SnapshotHashes::payload_of(&snapshot)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use prost::Message;
    use proxenos_mesh_cert::{CertPayload, MeshRoot};

    fn member(root: &MeshRoot, id: [u8; 32]) -> proxenos_mesh_cert::DeviceCert {
        root.mint(CertPayload {
            endpoint_id: id.to_vec(),
            device_uuid: "00000000-0000-4000-8000-0000000000da".to_string(),
            user_id: "u".to_string(),
            role: "member".to_string(),
            chain_depth: 1,
            allowed_routes: vec![],
            not_after_unix: crate::boot::now_unix() + 30 * 86_400,
            format_version: 0,
            capability_pubkey: vec![],
            transport_key_kind: 0,
            not_before_unix: 0,
            key_provenance: 0,
            issuer_key_sec1: vec![],
        })
        .unwrap()
    }

    fn test_id() -> [u8; 32] {
        *iroh::SecretKey::from_bytes(&[9u8; 32]).public().as_bytes()
    }

    #[test]
    fn verifies_against_the_pinned_root_and_fails_closed() {
        let root = MeshRoot::generate();
        let snapshot = root
            .sign_snapshot(1, &[member(&root, test_id())], &[])
            .expect("sign snapshot");
        let bytes = snapshot.encode_to_vec();

        let set = verify_snapshot_bytes(
            &root.root_public_sec1(),
            &bytes,
            VerifierPolicy::AllowDevSoftware,
            now_unix(),
        )
        .unwrap();
        assert_eq!((set.epoch(), set.len()), (1, 1));

        // Outer tamper → hard Err.
        let mut tampered = bytes.clone();
        let last = tampered.len() - 1;
        tampered[last] ^= 0xff;
        assert!(
            verify_snapshot_bytes(
                &root.root_public_sec1(),
                &tampered,
                VerifierPolicy::AllowDevSoftware,
                now_unix()
            )
            .is_err()
        );

        // Foreign authority (wrong pinned root) → hard Err.
        let other = MeshRoot::generate();
        assert!(
            verify_snapshot_bytes(
                &other.root_public_sec1(),
                &bytes,
                VerifierPolicy::AllowDevSoftware,
                now_unix()
            )
            .is_err()
        );
    }

    #[test]
    fn production_policy_empties_a_software_root_snapshot() {
        // Under agora's default (absent) Production posture,
        // dev_software-provenance certs drop silently (the from_snapshot
        // contract — individually-invalid certs never enter the set), so a
        // software-root snapshot yields the deny-all empty set, not a decode
        // error. Startup WARNs on the empty set.
        let root = MeshRoot::generate();
        let bytes = root
            .sign_snapshot(1, &[member(&root, test_id())], &[])
            .expect("sign snapshot")
            .encode_to_vec();

        let dev = verify_snapshot_bytes(
            &root.root_public_sec1(),
            &bytes,
            VerifierPolicy::AllowDevSoftware,
            now_unix(),
        )
        .unwrap();
        assert_eq!(dev.len(), 1);
        let prod = verify_snapshot_bytes(
            &root.root_public_sec1(),
            &bytes,
            VerifierPolicy::Production,
            now_unix(),
        )
        .unwrap();
        assert!(prod.is_empty(), "software-provenance certs must drop");
        assert_eq!(prod.epoch(), 1, "the epoch is the payload's, verified");
    }
}
