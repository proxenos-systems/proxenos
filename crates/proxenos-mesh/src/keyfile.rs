// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! Transport-secret custody (byzantion/1.3, pre-coordinator bootstrap): the
//! Ed25519 iroh `SecretKey` — the stable `EndpointId` is load-bearing, certs
//! bind it — is generated on first mesh startup and persisted PLAINTEXT at
//! `<state_dir>/mesh/transport.key` with the sshd posture:
//!
//! - created atomically with mode 0600 (mode set AT CREATION, never
//!   chmod-after-write);
//! - startup HARD-REFUSES a group/world-accessible key file;
//! - `Zeroizing` in memory; never logged (the `EndpointId` is what's logged).
//!
//! No at-rest wrap (decision 2026-07-03): the daemon reads the key unattended
//! (launchd/systemd), so a passphrase is out and a wrap key needs custody of
//! its own; the recorded trigger is `future/0036` platform key custody. The
//! NAMED residual gap is backup exfiltration — bounded by the three-keys rule
//! (impersonate ONE device's `EndpointId`; never grants, never the root), and
//! recovery is the frozen retirement mechanism (re-mint + snapshot omission).
//!
//! File format: 64 lowercase hex chars encoding the 32-byte Ed25519 seed —
//! the same shape as the spike provisioner's `<device>.secret` artifacts, so
//! an operator can seed a daemon's identity by copying a provisioned secret
//! into place (the live-run mechanism).
//!
//! Since byzantion/3.1 the same custody discipline covers the seat's
//! **capability signing key** (`<state_dir>/mesh/capability.key` — the
//! private half of the cert's tag-9 slot, [`load_capability_key`]): same
//! file format, same 0600 refusal, same never-logged rule. Two deliberate
//! differences from the transport key: it is OPTIONAL (absent = the
//! outbound-refusal posture of the phase-3 rider — inbound serving and
//! envelope verification need only cert slots), and it is NEVER generated
//! here (a self-minted key no cert attests can sign nothing anyone accepts;
//! keys are provisioned and enter certs at a ceremony).

use std::io::Write;
use std::path::Path;

use zeroize::Zeroizing;

/// The daemon's mesh transport identity. Deliberately opaque: no `Display`,
/// no secret accessor outside the crate, and `Debug` redacts to the loggable
/// half ([`endpoint_id`](Self::endpoint_id)) — the `Secret` discipline.
pub struct TransportKey {
    secret: iroh::SecretKey,
}

impl std::fmt::Debug for TransportKey {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let id = self.endpoint_id();
        write!(
            f,
            "TransportKey(endpoint_id={})",
            id.iter().fold(String::with_capacity(64), |mut s, b| {
                use std::fmt::Write as _;
                let _ = write!(s, "{b:02x}");
                s
            })
        )
    }
}

impl TransportKey {
    /// The public `EndpointId` — the mesh address, and the only half that may
    /// be logged.
    pub fn endpoint_id(&self) -> [u8; 32] {
        *self.secret.public().as_bytes()
    }

    pub(crate) fn secret(&self) -> iroh::SecretKey {
        self.secret.clone()
    }
}

/// Why a mesh key (transport or capability — the message names the path)
/// could not be loaded or created.
#[derive(Debug, thiserror::Error)]
pub enum KeyfileError {
    /// Reading, creating, or renaming the key file failed.
    #[error("mesh key io at {path}: {source}")]
    Io {
        /// The offending path.
        path: String,
        /// The underlying error.
        source: std::io::Error,
    },
    /// The key file is group- or world-accessible — refused wholesale (the
    /// sshd posture); fix the mode (0600) or re-provision.
    #[error("mesh key at {path} is group/world-accessible (mode {mode:o}); refusing")]
    InsecurePermissions {
        /// The offending path.
        path: String,
        /// The observed permission bits.
        mode: u32,
    },
    /// The key file is not 64 hex chars encoding 32 bytes.
    #[error("mesh key at {path} is malformed (expected 64 hex chars)")]
    Malformed {
        /// The offending path.
        path: String,
    },
}

impl KeyfileError {
    fn io(path: &Path, source: std::io::Error) -> Self {
        Self::Io {
            path: path.display().to_string(),
            source,
        }
    }
}

/// Load the transport key at `path`, refusing to generate one — the
/// injected-key custody posture (byzantion/2.1: agora's transport identity is
/// deployment-provisioned; a service that silently minted its own key on a
/// fresh box would mint a NEW identity nobody certified). Same permission and
/// format checks as [`load_or_create_transport_key`]; an absent file is an
/// error naming the provisioning requirement.
pub fn load_transport_key(path: &Path) -> Result<TransportKey, KeyfileError> {
    match std::fs::metadata(path) {
        Ok(meta) => {
            check_permissions(path, &meta)?;
            load(path)
        }
        Err(e) => Err(KeyfileError::Io {
            path: path.display().to_string(),
            source: std::io::Error::new(
                e.kind(),
                format!(
                    "{e} (this loader never generates a key; provision one — 64 hex chars encoding the Ed25519 seed, mode 0600)"
                ),
            ),
        }),
    }
}

/// Load the transport key at `path`, generating and persisting a fresh one on
/// first startup. See the module docs for the custody discipline.
pub fn load_or_create_transport_key(path: &Path) -> Result<TransportKey, KeyfileError> {
    match std::fs::metadata(path) {
        Ok(meta) => {
            check_permissions(path, &meta)?;
            load(path)
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => create(path),
        Err(e) => Err(KeyfileError::io(path, e)),
    }
}

/// Load the seat's OPTIONAL capability signing key at `path`
/// (byzantion/3.1): `Ok(None)` when the file is absent — the outbound-refusal
/// startup posture (a keyless seat serves a2a and verifies envelopes fine;
/// the byzantion/3.2 outbound arm refuses loudly naming this file). This
/// loader NEVER generates — see the module docs. A present file gets exactly
/// the transport key's permission and format checks.
pub fn load_capability_key(
    path: &Path,
) -> Result<Option<proxenos_mesh_cert::CapabilityKey>, KeyfileError> {
    match std::fs::metadata(path) {
        Ok(meta) => {
            check_permissions(path, &meta)?;
            let seed = read_seed(path)?;
            Ok(Some(proxenos_mesh_cert::CapabilityKey::from_seed(&seed)))
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(KeyfileError::io(path, e)),
    }
}

/// The sshd-posture refusal: a group- or world-accessible key file is never
/// read. (On Windows, ACL custody rides `future/0036`.)
fn check_permissions(path: &Path, meta: &std::fs::Metadata) -> Result<(), KeyfileError> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        let mode = meta.mode();
        if mode & 0o077 != 0 {
            return Err(KeyfileError::InsecurePermissions {
                path: path.display().to_string(),
                mode: mode & 0o777,
            });
        }
    }
    #[cfg(not(unix))]
    let _ = (path, meta);
    Ok(())
}

/// Read + decode the 64-hex seed file (permission check is the caller's).
fn read_seed(path: &Path) -> Result<Zeroizing<[u8; 32]>, KeyfileError> {
    let text =
        Zeroizing::new(std::fs::read_to_string(path).map_err(|e| KeyfileError::io(path, e))?);
    decode_hex32(text.trim()).ok_or_else(|| KeyfileError::Malformed {
        path: path.display().to_string(),
    })
}

fn load(path: &Path) -> Result<TransportKey, KeyfileError> {
    let seed = read_seed(path)?;
    Ok(TransportKey {
        secret: iroh::SecretKey::from_bytes(&seed),
    })
}

fn create(path: &Path) -> Result<TransportKey, KeyfileError> {
    let mut seed = Zeroizing::new([0u8; 32]);
    rand_core::RngCore::fill_bytes(&mut rand_core::OsRng, seed.as_mut());
    let hex = Zeroizing::new(encode_hex(seed.as_ref()));

    if let Some(parent) = path.parent() {
        let mut builder = std::fs::DirBuilder::new();
        builder.recursive(true);
        #[cfg(unix)]
        std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
        builder
            .create(parent)
            .map_err(|e| KeyfileError::io(parent, e))?;
    }

    // Atomic + mode-at-creation: write `<path>.tmp` opened with 0600 (the
    // mode applies at open(2) — never chmod-after-write), sync, then rename
    // into place. `create_new` refuses to follow a pre-existing tmp file.
    let tmp = path.with_extension("key.tmp");
    let mut opts = std::fs::OpenOptions::new();
    opts.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut opts, 0o600);
    let mut file = opts.open(&tmp).map_err(|e| KeyfileError::io(&tmp, e))?;
    file.write_all(hex.as_bytes())
        .and_then(|()| file.sync_all())
        .map_err(|e| KeyfileError::io(&tmp, e))?;
    drop(file);
    std::fs::rename(&tmp, path).map_err(|e| KeyfileError::io(path, e))?;

    Ok(TransportKey {
        secret: iroh::SecretKey::from_bytes(&seed),
    })
}

fn encode_hex(bytes: &[u8]) -> String {
    use std::fmt::Write as _;
    bytes.iter().fold(String::with_capacity(64), |mut s, b| {
        let _ = write!(s, "{b:02x}");
        s
    })
}

fn decode_hex32(s: &str) -> Option<Zeroizing<[u8; 32]>> {
    if s.len() != 64 || !s.is_ascii() {
        return None;
    }
    let mut out = Zeroizing::new([0u8; 32]);
    for (i, chunk) in s.as_bytes().chunks(2).enumerate() {
        out[i] = u8::from_str_radix(std::str::from_utf8(chunk).ok()?, 16).ok()?;
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn first_startup_creates_0600_and_reload_is_stable() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("mesh").join("transport.key");
        let key = load_or_create_transport_key(&path).unwrap();
        let id = key.endpoint_id();

        #[cfg(unix)]
        {
            use std::os::unix::fs::MetadataExt;
            let mode = std::fs::metadata(&path).unwrap().mode();
            assert_eq!(mode & 0o777, 0o600, "mode set at creation");
            let dir_mode = std::fs::metadata(path.parent().unwrap()).unwrap().mode();
            assert_eq!(dir_mode & 0o777, 0o700, "key dir created private");
        }

        // The stable EndpointId is load-bearing: a reload yields the same key.
        let again = load_or_create_transport_key(&path).unwrap();
        assert_eq!(again.endpoint_id(), id);

        // On-disk format matches the provisioner artifacts: 64 hex chars.
        let text = std::fs::read_to_string(&path).unwrap();
        assert_eq!(text.len(), 64);
        assert!(text.chars().all(|c| c.is_ascii_hexdigit()));
    }

    #[cfg(unix)]
    #[test]
    fn group_or_world_accessible_key_is_refused() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("transport.key");
        load_or_create_transport_key(&path).unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o640)).unwrap();
        let err = load_or_create_transport_key(&path).unwrap_err();
        assert!(matches!(
            err,
            KeyfileError::InsecurePermissions { mode: 0o640, .. }
        ));
    }

    #[test]
    fn malformed_key_file_is_refused() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("transport.key");
        std::fs::write(&path, "not hex").unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600)).unwrap();
        }
        assert!(matches!(
            load_or_create_transport_key(&path).unwrap_err(),
            KeyfileError::Malformed { .. }
        ));
    }

    #[test]
    fn load_only_variant_never_generates_and_adopts_a_provisioned_key() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("transport.key");

        // Absent: refused with an error naming the provisioning requirement —
        // the injected-key posture (a fresh box must not mint an identity).
        let err = load_transport_key(&path).unwrap_err();
        assert!(matches!(err, KeyfileError::Io { .. }));
        assert!(err.to_string().contains("never generates"));
        assert!(!path.exists(), "load-only must not create the file");

        // Provisioned: adopts the identity, same checks as the create path.
        let seed = [7u8; 32];
        let expected = *iroh::SecretKey::from_bytes(&seed).public().as_bytes();
        std::fs::write(&path, encode_hex(&seed)).unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600)).unwrap();
        }
        assert_eq!(load_transport_key(&path).unwrap().endpoint_id(), expected);

        // Loose permissions refused, exactly like the create path's loader.
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o640)).unwrap();
            assert!(matches!(
                load_transport_key(&path).unwrap_err(),
                KeyfileError::InsecurePermissions { mode: 0o640, .. }
            ));
        }
    }

    #[test]
    fn capability_key_is_optional_never_generated_and_provision_seeded() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("capability.key");

        // Absent: Ok(None) — the outbound-refusal posture, NOT an error and
        // NOT a generation (the file must not appear).
        assert!(load_capability_key(&path).unwrap().is_none());
        assert!(!path.exists(), "the capability loader must never create");

        // Provisioned: adopts the key; the public half is a pure function of
        // the seed (what the ceremony request will carry).
        let seed = [9u8; 32];
        let expected = proxenos_mesh_cert::CapabilityKey::from_seed(&seed).public_bytes();
        std::fs::write(&path, encode_hex(&seed)).unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600)).unwrap();
        }
        let key = load_capability_key(&path).unwrap().expect("provisioned");
        assert_eq!(key.public_bytes(), expected);

        // Loose permissions refused, exactly like the transport loaders.
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o640)).unwrap();
            assert!(matches!(
                load_capability_key(&path).unwrap_err(),
                KeyfileError::InsecurePermissions { mode: 0o640, .. }
            ));
            std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600)).unwrap();
        }

        // Malformed content refused.
        std::fs::write(&path, "not hex").unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600)).unwrap();
        }
        assert!(matches!(
            load_capability_key(&path).unwrap_err(),
            KeyfileError::Malformed { .. }
        ));
    }

    #[test]
    fn provisioned_secret_seeds_the_identity() {
        // The live-run mechanism: an operator copies a provisioner-emitted
        // hex secret into place; the daemon adopts that EndpointId.
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("transport.key");
        let seed = [7u8; 32];
        let expected = *iroh::SecretKey::from_bytes(&seed).public().as_bytes();
        std::fs::write(&path, encode_hex(&seed)).unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600)).unwrap();
        }
        let key = load_or_create_transport_key(&path).unwrap();
        assert_eq!(key.endpoint_id(), expected);
    }
}
