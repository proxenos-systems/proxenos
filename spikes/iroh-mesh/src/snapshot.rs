// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC
//! Membership-snapshot file I/O — how `AuthorizedSet` updates reach the
//! relay (and the probe peers) before the coordinator exists.
//!
//! Since byzantion/1.2 the on-disk artifact IS the cert crate's
//! [`SignedSnapshot`] (freeze item ⑤): epoch, cert set, and revocation as ONE
//! root-signed blob. The spike's earlier unsigned `Snapshot` container (which
//! named byzantion/1.2 as its successor) is gone — consumers rebuild via
//! `AuthorizedSet::from_snapshot`, which hard-errors on outer-signature /
//! authority / version failure (keep the installed set) and enforces the
//! caller-owned install-iff-greater epoch check.
//!
//! The mid-run revocation event in the M1.1-style evidence runs stays a file
//! swap: the `mesh-root` tool emits BOTH stages up front (stage 1 = epoch 1,
//! everyone provisioned; stage 2 = epoch 2, one device revoked), so the P-256
//! root key never touches disk — the same never-persisted property the H9
//! scenario had in-process.

use std::path::{Path, PathBuf};

use prost::Message;
use proxenos_mesh_cert::SignedSnapshot;

/// Decode a [`SignedSnapshot`] file. Decoding proves nothing — trust
/// decisions happen in `AuthorizedSet::from_snapshot` against the pinned
/// root.
pub fn load_signed_snapshot(path: &Path) -> anyhow::Result<SignedSnapshot> {
    let bytes = std::fs::read(path)
        .map_err(|e| anyhow::anyhow!("read snapshot {}: {e}", path.display()))?;
    SignedSnapshot::decode(bytes.as_slice())
        .map_err(|e| anyhow::anyhow!("decode snapshot {}: {e}", path.display()))
}

/// Encode a [`SignedSnapshot`] to a file.
pub fn save_signed_snapshot(snapshot: &SignedSnapshot, path: &Path) -> anyhow::Result<()> {
    std::fs::write(path, snapshot.encode_to_vec())
        .map_err(|e| anyhow::anyhow!("write snapshot {}: {e}", path.display()))
}

/// The on-disk layout `mesh-root provision` emits and the relay/probe consume:
/// `root-pub.sec1`, `<device>.secret` (hex Ed25519 seed), `<device>.endpoint-id`
/// (hex, convenience), `<device>.capability.key` / `<device>.capability.pub`
/// (byzantion/3.1 — the capability keypair, hex; the `.key` file copies
/// straight to a seat's `<state_dir>/mesh/capability.key`, the `.pub` feeds
/// the ceremony-request composer), `snapshot-1.bin` (epoch 1 — everyone
/// provisioned), and — when a staged revocation was requested —
/// `snapshot-2.bin` (epoch 2 — one device revoked). Device secrets are
/// spike-grade key handling; the root key has no file here by design.
#[derive(Clone, Debug)]
pub struct ArtifactsDir(pub PathBuf);

impl ArtifactsDir {
    /// `root-pub.sec1` — the pinned SEC1 P-256 root public key.
    pub fn root_pub_path(&self) -> PathBuf {
        self.0.join("root-pub.sec1")
    }

    /// Read the pinned root public key.
    pub fn root_pub(&self) -> anyhow::Result<Vec<u8>> {
        std::fs::read(self.root_pub_path())
            .map_err(|e| anyhow::anyhow!("read {}: {e}", self.root_pub_path().display()))
    }

    /// `<device>.secret` — the device's iroh Ed25519 secret seed, hex.
    pub fn secret_path(&self, device: &str) -> PathBuf {
        self.0.join(format!("{device}.secret"))
    }

    /// Load a device's iroh secret key.
    pub fn secret(&self, device: &str) -> anyhow::Result<iroh::SecretKey> {
        let path = self.secret_path(device);
        let hex = std::fs::read_to_string(&path)
            .map_err(|e| anyhow::anyhow!("read {}: {e}", path.display()))?;
        let bytes = hex_decode32(hex.trim())
            .ok_or_else(|| anyhow::anyhow!("{}: not 32 hex-encoded bytes", path.display()))?;
        Ok(iroh::SecretKey::from_bytes(&bytes))
    }

    /// `<device>.endpoint-id` — the device's EndpointId, hex (convenience for
    /// operators wiring dials across machines).
    pub fn endpoint_id_path(&self, device: &str) -> PathBuf {
        self.0.join(format!("{device}.endpoint-id"))
    }

    /// `<device>.capability.key` — the device's capability signing seed, hex
    /// (byzantion/3.1). Named after its destination: an operator copies it to
    /// `<state_dir>/mesh/capability.key` (then `chmod 600`).
    pub fn capability_secret_path(&self, device: &str) -> PathBuf {
        self.0.join(format!("{device}.capability.key"))
    }

    /// `<device>.capability.pub` — the capability public key, hex (what the
    /// ceremony request v2 carries into the cert's tag-9 slot).
    pub fn capability_pub_path(&self, device: &str) -> PathBuf {
        self.0.join(format!("{device}.capability.pub"))
    }

    /// `snapshot-<stage>.bin` (stage N is published at epoch N).
    pub fn snapshot_path(&self, stage: u32) -> PathBuf {
        self.0.join(format!("snapshot-{stage}.bin"))
    }
}

/// Hex-encode bytes (lowercase).
pub fn hex_encode(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// Decode exactly 32 hex-encoded bytes.
pub fn hex_decode32(s: &str) -> Option<[u8; 32]> {
    if s.len() != 64 || !s.is_ascii() {
        return None;
    }
    let mut out = [0u8; 32];
    for (i, chunk) in s.as_bytes().chunks(2).enumerate() {
        out[i] = u8::from_str_radix(std::str::from_utf8(chunk).ok()?, 16).ok()?;
    }
    Some(out)
}
