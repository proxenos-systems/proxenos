//! The M1.1 membership snapshot file — how `AuthorizedSet` updates reach the
//! relay (and the probe peers) before the coordinator exists.
//!
//! The file itself is UNTRUSTED, exactly like the H9 coord-cache: every
//! artifact inside is individually root-signed (`DeviceCert`,
//! `RevocationList`), so tampering drops certs out of the rebuilt set rather
//! than admitting anyone, and a rollback is refused by the consumer's
//! monotonic revocation-seq check. Because the file grants nothing by itself,
//! it needs no outer signature. (byzantion/1.2's snapshot-scoped epoch — one
//! monotonic counter over {certs, revocation} delivered atomically — will
//! supersede this shape; this is deliberately the spike's proven mechanism,
//! not a new format.)
//!
//! The mid-run revocation event in the M1.1 evidence runs is a file swap: the
//! `mesh-root` tool emits BOTH stages up front (stage 1 = everyone provisioned,
//! stage 2 = one device revoked at seq+1), so the P-256 root key never touches
//! disk — the same never-persisted property the H9 scenario had in-process.

use std::path::{Path, PathBuf};

use prost::Message;
use proxenos_mesh_cert::{AuthorizedSet, DeviceCert, RevocationList};

/// Root-signed membership state as distributed on disk. Field tags are
/// append-only (spike-local format; superseded at byzantion/1.2).
#[derive(Clone, PartialEq, Message)]
pub struct Snapshot {
    /// Every provisioned device's cert (invalid/foreign certs are dropped at
    /// rebuild, never admitted).
    #[prost(message, repeated, tag = "1")]
    pub certs: Vec<DeviceCert>,
    /// The latest root-signed revocation list, if any revocation has happened.
    #[prost(message, optional, tag = "2")]
    pub revocation: Option<RevocationList>,
}

impl Snapshot {
    /// Decode a snapshot file.
    pub fn load(path: &Path) -> anyhow::Result<Self> {
        let bytes = std::fs::read(path)
            .map_err(|e| anyhow::anyhow!("read snapshot {}: {e}", path.display()))?;
        Snapshot::decode(bytes.as_slice())
            .map_err(|e| anyhow::anyhow!("decode snapshot {}: {e}", path.display()))
    }

    /// Encode to a snapshot file.
    pub fn save(&self, path: &Path) -> anyhow::Result<()> {
        std::fs::write(path, self.encode_to_vec())
            .map_err(|e| anyhow::anyhow!("write snapshot {}: {e}", path.display()))
    }

    /// Rebuild the membership set this snapshot describes, validated against
    /// the pinned root. The caller owns the cross-snapshot monotonicity check
    /// (refuse a candidate whose `revocation_seq` regresses).
    pub fn authorized_set(&self, root_public_sec1: &[u8], now_unix: u64) -> AuthorizedSet {
        AuthorizedSet::from_state(
            &self.certs,
            self.revocation.as_ref(),
            root_public_sec1,
            now_unix,
        )
    }
}

/// The on-disk layout `mesh-root provision` emits and the relay/probe consume:
/// `root-pub.sec1`, `<device>.secret` (hex Ed25519 seed), `<device>.endpoint-id`
/// (hex, convenience), `snapshot-1.bin` (everyone provisioned), and — when a
/// staged revocation was requested — `snapshot-2.bin` (one device revoked at
/// seq 1). Device iroh secrets are spike-grade key handling; the root key has
/// no file here by design.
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

    /// `snapshot-<stage>.bin`.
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
