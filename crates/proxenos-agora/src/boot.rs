// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Dustin Douglas

//! Boot-state intake — the ZDR contract's channel (a): a read-only,
//! deployment/operator-authored snapshot file, loaded at startup and re-read
//! on SIGHUP. The service never authors it, and there is deliberately NO
//! persistence API anywhere in this crate — received membership state lives
//! in RAM only.
//!
//! Startup is a hard verification gate (never an open relay/coordinator): a
//! boot snapshot that fails outer-signature / authority / version validation
//! refuses startup — there is no installed set to fall back on yet. On SIGHUP
//! the same load runs and the caller applies the install-iff-greater door, so
//! a stale re-read can never roll back live state.

use std::path::Path;

use prost::Message;
use proxenos_mesh_cert::{AuthorizedSet, SignedSnapshot, VerifierPolicy};

/// Wall-clock seconds for validity-window checks.
pub fn now_unix() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

/// Read + decode + verify the boot snapshot against the pinned root under
/// `policy`, returning the rebuilt set and the raw bytes (the caller's
/// unchanged-bytes check on SIGHUP re-reads).
pub fn load_boot_set(
    root_pub: &[u8],
    snapshot_path: &Path,
    policy: VerifierPolicy,
) -> anyhow::Result<(AuthorizedSet, Vec<u8>)> {
    let bytes = std::fs::read(snapshot_path)
        .map_err(|e| anyhow::anyhow!("read boot snapshot {}: {e}", snapshot_path.display()))?;
    let set = verify_snapshot_bytes(root_pub, &bytes, policy)
        .map_err(|e| anyhow::anyhow!("boot snapshot {}: {e}", snapshot_path.display()))?;
    Ok((set, bytes))
}

/// Decode + verify snapshot bytes against the pinned root. The shared ingest
/// edge for every intake channel (boot file now; publish/reconciliation ride
/// the same function when the coordinator half lands).
pub fn verify_snapshot_bytes(
    root_pub: &[u8],
    bytes: &[u8],
    policy: VerifierPolicy,
) -> anyhow::Result<AuthorizedSet> {
    let snapshot = SignedSnapshot::decode(bytes).map_err(|e| anyhow::anyhow!("decode: {e}"))?;
    AuthorizedSet::from_snapshot(&snapshot, root_pub, now_unix(), policy)
        .map_err(|e| anyhow::anyhow!("verify: {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use prost::Message;
    use proxenos_mesh_cert::{CertPayload, MeshRoot};

    fn member(root: &MeshRoot, id: [u8; 32]) -> proxenos_mesh_cert::DeviceCert {
        root.mint(CertPayload {
            endpoint_id: id.to_vec(),
            device_uuid: "dev-a".to_string(),
            user_id: "u".to_string(),
            role: "member".to_string(),
            chain_depth: 1,
            allowed_routes: vec![],
            not_after_unix: u64::MAX,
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
    fn boot_load_verifies_and_returns_bytes() {
        let dir = tempfile::tempdir().unwrap();
        let root = MeshRoot::generate();
        let snapshot = root.sign_snapshot(1, &[member(&root, test_id())], &[]);
        let path = dir.path().join("snapshot.bin");
        std::fs::write(&path, snapshot.encode_to_vec()).unwrap();

        let (set, bytes) = load_boot_set(
            &root.root_public_sec1(),
            &path,
            VerifierPolicy::AllowDevSoftware,
        )
        .unwrap();
        assert_eq!(set.epoch(), 1);
        assert_eq!(set.len(), 1);
        assert_eq!(bytes, std::fs::read(&path).unwrap());
    }

    #[test]
    fn tampered_or_foreign_boot_snapshot_refuses() {
        let dir = tempfile::tempdir().unwrap();
        let root = MeshRoot::generate();
        let snapshot = root.sign_snapshot(1, &[member(&root, test_id())], &[]);
        let mut bytes = snapshot.encode_to_vec();
        let path = dir.path().join("snapshot.bin");

        // Outer tamper: flip a byte.
        let last = bytes.len() - 1;
        bytes[last] ^= 0xff;
        std::fs::write(&path, &bytes).unwrap();
        assert!(
            load_boot_set(
                &root.root_public_sec1(),
                &path,
                VerifierPolicy::AllowDevSoftware
            )
            .is_err()
        );

        // Foreign authority: verified against the WRONG pinned root.
        std::fs::write(&path, snapshot.encode_to_vec()).unwrap();
        let other = MeshRoot::generate();
        assert!(
            load_boot_set(
                &other.root_public_sec1(),
                &path,
                VerifierPolicy::AllowDevSoftware
            )
            .is_err()
        );

        // Absent file.
        assert!(
            load_boot_set(
                &root.root_public_sec1(),
                &dir.path().join("missing.bin"),
                VerifierPolicy::AllowDevSoftware
            )
            .is_err()
        );
    }

    #[test]
    fn production_policy_empties_a_software_root_boot_state() {
        // The policy plumb-through: under agora's default (absent) Production
        // posture, dev_software-provenance certs drop silently (the
        // from_snapshot contract — individually-invalid certs never enter the
        // set), so a software-root boot file yields the deny-all empty set,
        // not a decode error. Startup WARNs on the empty set.
        let dir = tempfile::tempdir().unwrap();
        let root = MeshRoot::generate();
        let snapshot = root.sign_snapshot(1, &[member(&root, test_id())], &[]);
        let path = dir.path().join("snapshot.bin");
        std::fs::write(&path, snapshot.encode_to_vec()).unwrap();

        // Same bytes: dev policy admits the member, Production drops it (⑥).
        let (dev_set, _) = load_boot_set(
            &root.root_public_sec1(),
            &path,
            VerifierPolicy::AllowDevSoftware,
        )
        .unwrap();
        assert_eq!(dev_set.len(), 1);
        let (prod_set, _) =
            load_boot_set(&root.root_public_sec1(), &path, VerifierPolicy::Production).unwrap();
        assert!(prod_set.is_empty(), "software-provenance certs must drop");
        assert_eq!(prod_set.epoch(), 1, "the epoch is the payload's, verified");
    }
}
