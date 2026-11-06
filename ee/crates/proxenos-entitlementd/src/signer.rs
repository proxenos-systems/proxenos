// SPDX-License-Identifier: LicenseRef-Proxenos-Commercial
// Copyright 2026 Proxenos Systems PBC

//! Issuer-key custody + the [`VoucherSigner`] seam (byzantion/10.3).
//!
//! Custody mirrors the seat's mesh key idiom (`proxenos-mesh`'s keyfile.rs —
//! the sshd posture): a 64-lowercase-hex seed file, mode 0600 set at
//! `open(2)` when created, HARD-REFUSED if readable beyond its owner,
//! `Zeroizing` in memory, never logged (the loggable half is the public
//! SEC1). The loader NEVER generates — a service that silently minted its
//! own issuer key on a fresh box would mint one no relay pins; keys enter
//! via the `keygen` subcommand at the (10.4-runbook'd) issuer ceremony.
//!
//! [`VoucherSigner`] is the custody seam: [`SoftwareVoucherSigner`] wraps the
//! 10.1 `mint_voucher` path; a future KMS/HSM implementer rides mesh-cert's
//! `voucher_signing_bytes` + `assemble_voucher` (byte-identical output,
//! pinned by a 10.1 test) — ADR 0028 decision 6 / `future/0038`.

use std::io::Write as _;
use std::path::Path;

use proxenos_mesh_cert::{
    RelayVoucher, RelayVoucherPayload, VoucherError, VoucherIssuerKey, mint_voucher,
};
use zeroize::Zeroizing;

/// Why an issuer key could not be loaded or generated.
#[derive(Debug, thiserror::Error)]
pub enum SignerError {
    /// Reading or creating the key file failed. Shared with the App Store
    /// Connect key loader (byzantion/10.4), so the wording names a secret file
    /// rather than the issuer key specifically.
    #[error("secret key file io at {path}: {source}")]
    Io {
        /// The offending path.
        path: String,
        /// The underlying error.
        source: std::io::Error,
    },
    /// The key file is readable beyond its owner — refused wholesale.
    #[error("secret key file at {path} is group/world-accessible (mode {mode:o}); refusing")]
    InsecurePermissions {
        /// The offending path.
        path: String,
        /// The observed permission bits.
        mode: u32,
    },
    /// The key file is not 64 hex chars encoding a valid P-256 scalar.
    #[error("issuer key at {path} is malformed (expected 64 hex chars encoding a P-256 scalar)")]
    Malformed {
        /// The offending path.
        path: String,
    },
}

impl SignerError {
    fn io(path: &Path, source: std::io::Error) -> Self {
        Self::Io {
            path: path.display().to_string(),
            source,
        }
    }
}

/// The mint seam the voucher endpoint consumes. Sync + object-safe by design:
/// the software signer signs in-process; when a KMS/HSM implementer arrives
/// (deferred — ADR 0028 decision 6), this surface grows with it.
pub trait VoucherSigner: Send + Sync {
    /// Mint a voucher entitling `root_pub_sec1`'s mesh. `format_version` and
    /// `issuer_key_id` are stamped by the mint path, never the caller.
    fn mint(
        &self,
        root_pub_sec1: &[u8],
        tier: u32,
        issued_at_unix: u64,
        expires_at_unix: u64,
    ) -> Result<RelayVoucher, VoucherError>;

    /// The issuer's 65-byte SEC1 public key — what relays pin, and the only
    /// half that may be logged.
    fn issuer_pub_sec1(&self) -> Vec<u8>;
}

/// The software P-256 signer (RFC 6979 via mesh-cert's [`VoucherIssuerKey`]).
pub struct SoftwareVoucherSigner {
    key: VoucherIssuerKey,
}

impl std::fmt::Debug for SoftwareVoucherSigner {
    /// Redacts to the public half — the inner key's own `Debug` discipline.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "SoftwareVoucherSigner(pub={})",
            crate::encode_hex(&self.key.public_sec1())
        )
    }
}

impl SoftwareVoucherSigner {
    /// Wrap an already-held key (tests; the service loads from file).
    pub fn new(key: VoucherIssuerKey) -> Self {
        Self { key }
    }

    /// The 8-byte selector this key stamps into minted vouchers — printed at
    /// `keygen` so the operator can eyeball a relay's pin against it.
    pub fn issuer_key_id(&self) -> [u8; 8] {
        self.key.issuer_key_id()
    }

    /// Load the issuer seed file at `path` — permission-checked, zeroizing,
    /// never generating (an absent file is an error naming `keygen`).
    pub fn load(path: &Path) -> Result<Self, SignerError> {
        let meta = match std::fs::metadata(path) {
            Ok(meta) => meta,
            Err(e) => {
                return Err(SignerError::Io {
                    path: path.display().to_string(),
                    source: std::io::Error::new(
                        e.kind(),
                        format!(
                            "{e} (this loader never generates a key; provision one with \
                             `proxenos-entitlementd keygen` — 64 hex chars, mode 0600)"
                        ),
                    ),
                });
            }
        };
        check_permissions(path, &meta)?;
        let text =
            Zeroizing::new(std::fs::read_to_string(path).map_err(|e| SignerError::io(path, e))?);
        let seed = decode_hex32(text.trim()).ok_or_else(|| SignerError::Malformed {
            path: path.display().to_string(),
        })?;
        let key = VoucherIssuerKey::from_seed(&seed).ok_or_else(|| SignerError::Malformed {
            path: path.display().to_string(),
        })?;
        Ok(Self { key })
    }
}

impl VoucherSigner for SoftwareVoucherSigner {
    fn mint(
        &self,
        root_pub_sec1: &[u8],
        tier: u32,
        issued_at_unix: u64,
        expires_at_unix: u64,
    ) -> Result<RelayVoucher, VoucherError> {
        mint_voucher(
            &self.key,
            RelayVoucherPayload {
                // Stamped by the mint path; zeros here are placeholders.
                format_version: 0,
                issuer_key_id: Vec::new(),
                root_pub_sec1: root_pub_sec1.to_vec(),
                tier,
                issued_at_unix,
                expires_at_unix,
            },
        )
    }

    fn issuer_pub_sec1(&self) -> Vec<u8> {
        self.key.public_sec1()
    }
}

/// Write the RAW 65-byte SEC1 public key at `path` — the artifact a relay
/// pins (byzantion/10.4a).
///
/// Agora's `[relay.entitlement] issuer_pubs` is a list of FILE PATHS it reads
/// as raw key bytes (`std::fs::read` → `verify_voucher`), never inline hex, so
/// the hex `keygen` prints is for eyeballing and THIS is what a deployment
/// actually consumes. Left world-readable deliberately: a public key is not a
/// secret and the relay usually runs as a different user. `create_new`,
/// because silently replacing a pinned public key is how a relay ends up
/// trusting an issuer nobody meant to deploy.
pub fn write_public_key_file(path: &Path, pub_sec1: &[u8]) -> Result<(), SignerError> {
    let mut opts = std::fs::OpenOptions::new();
    opts.write(true).create_new(true);
    let mut file = opts.open(path).map_err(|e| SignerError::io(path, e))?;
    file.write_all(pub_sec1)
        .and_then(|()| file.sync_all())
        .map_err(|e| SignerError::io(path, e))
}

/// Generate a fresh issuer seed and write it at `path` with custody in force
/// at creation (0600 at `open(2)`, `create_new` — an existing file refuses,
/// this tool never overwrites an issuer key). Returns the signer so the
/// caller can print the public half.
pub fn generate_key_file(path: &Path) -> Result<SoftwareVoucherSigner, SignerError> {
    // A random 32-byte string is a valid P-256 scalar except with negligible
    // probability (~2^-32 of the space is zero-or-over-order); loop to cover it.
    let (seed, key) = loop {
        let mut seed = Zeroizing::new([0u8; 32]);
        rand_core::RngCore::fill_bytes(&mut rand_core::OsRng, seed.as_mut());
        if let Some(key) = VoucherIssuerKey::from_seed(&seed) {
            break (seed, key);
        }
    };
    let hex = Zeroizing::new(crate::encode_hex(seed.as_ref()));

    if let Some(parent) = path.parent().filter(|p| !p.as_os_str().is_empty()) {
        let mut builder = std::fs::DirBuilder::new();
        builder.recursive(true);
        std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
        builder
            .create(parent)
            .map_err(|e| SignerError::io(parent, e))?;
    }

    let mut opts = std::fs::OpenOptions::new();
    opts.write(true).create_new(true);
    std::os::unix::fs::OpenOptionsExt::mode(&mut opts, 0o600);
    let mut file = opts.open(path).map_err(|e| SignerError::io(path, e))?;
    file.write_all(hex.as_bytes())
        .and_then(|()| file.sync_all())
        .map_err(|e| SignerError::io(path, e))?;

    Ok(SoftwareVoucherSigner { key })
}

/// Read a secret file with the custody check in force — metadata, the
/// [`check_permissions`] refusal, then the bytes.
///
/// Shared by the issuer key and the App Store Connect API key
/// (byzantion/10.4): both are secrets whose leak compromises the billing
/// system, so the custody rule lives in ONE place rather than being restated
/// per loader and allowed to drift.
pub(crate) fn read_private_file(path: &Path) -> Result<String, SignerError> {
    let meta = std::fs::metadata(path).map_err(|e| SignerError::io(path, e))?;
    check_permissions(path, &meta)?;
    std::fs::read_to_string(path).map_err(|e| SignerError::io(path, e))
}

/// The sshd-posture refusal (unix; the crate is unix-only — see lib.rs).
fn check_permissions(path: &Path, meta: &std::fs::Metadata) -> Result<(), SignerError> {
    use std::os::unix::fs::MetadataExt as _;
    let mode = meta.mode();
    if mode & 0o077 != 0 {
        return Err(SignerError::InsecurePermissions {
            path: path.display().to_string(),
            mode: mode & 0o777,
        });
    }
    Ok(())
}

/// Zeroizing 64-hex decode (the keyfile.rs shape).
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
    use proxenos_mesh_cert::{VOUCHER_TIER_PREMIUM, verify_voucher};

    #[test]
    fn keygen_load_mint_verify_round_trip() {
        let dir = tempfile::TempDir::new().expect("tempdir");
        let path = dir.path().join("issuer.key");
        let generated = generate_key_file(&path).expect("keygen");
        let loaded = SoftwareVoucherSigner::load(&path).expect("load");
        assert_eq!(generated.issuer_pub_sec1(), loaded.issuer_pub_sec1());

        // The subject root key just needs to be a valid P-256 point; a fresh
        // issuer key's public half serves.
        let root = VoucherIssuerKey::generate().public_sec1();
        let voucher = loaded
            .mint(&root, VOUCHER_TIER_PREMIUM, 1_000, 1_000 + 7 * 24 * 3600)
            .expect("mint");
        let verified = verify_voucher(&voucher, &[&loaded.issuer_pub_sec1()], 1_000)
            .expect("verify against the loaded issuer");
        assert_eq!(verified.root_pub_sec1(), &root[..]);
    }

    /// byzantion/10.4a: the `--pub-out` artifact is what a relay pins, so it
    /// must be exactly the bytes agora's `issuer_pubs` reader consumes — a raw
    /// 65-byte SEC1 point, verifying a real voucher. Runbook 2 previously
    /// printed inline hex against a `Vec<PathBuf>` config, so following it
    /// verbatim failed at relay startup.
    #[test]
    fn the_pinned_public_file_is_what_a_relay_verifies_against() {
        let dir = tempfile::TempDir::new().expect("tempdir");
        let signer = generate_key_file(&dir.path().join("issuer.key")).expect("keygen");
        let pub_path = dir.path().join("issuer.pub");
        write_public_key_file(&pub_path, &signer.issuer_pub_sec1()).expect("pub_out");

        // Exactly what agora does: std::fs::read, then verify against it.
        let pinned = std::fs::read(&pub_path).expect("read pinned key");
        assert_eq!(pinned.len(), 65, "raw uncompressed SEC1, not hex");
        assert_eq!(pinned[0], 0x04, "uncompressed point prefix");

        let root = VoucherIssuerKey::generate().public_sec1();
        let voucher = signer
            .mint(&root, VOUCHER_TIER_PREMIUM, 1_000, 1_000 + 7 * 24 * 3600)
            .expect("mint");
        verify_voucher(&voucher, &[&pinned], 1_000).expect("the pinned file verifies the voucher");

        // Pinned config is never silently replaced.
        assert!(
            write_public_key_file(&pub_path, &signer.issuer_pub_sec1()).is_err(),
            "an existing pinned key must not be overwritten"
        );
    }

    #[test]
    fn keygen_refuses_overwrite() {
        let dir = tempfile::TempDir::new().expect("tempdir");
        let path = dir.path().join("issuer.key");
        generate_key_file(&path).expect("first keygen");
        generate_key_file(&path).expect_err("overwriting an issuer key must refuse");
    }

    #[test]
    fn loader_refuses_broad_permissions() {
        use std::os::unix::fs::PermissionsExt as _;
        let dir = tempfile::TempDir::new().expect("tempdir");
        let path = dir.path().join("issuer.key");
        generate_key_file(&path).expect("keygen");
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o644)).expect("chmod");
        let err = SoftwareVoucherSigner::load(&path).expect_err("0644 must refuse");
        assert!(matches!(err, SignerError::InsecurePermissions { .. }));
    }

    #[test]
    fn loader_refuses_malformed_and_absent() {
        use std::os::unix::fs::PermissionsExt as _;
        let dir = tempfile::TempDir::new().expect("tempdir");

        let absent = dir.path().join("absent.key");
        let err = SoftwareVoucherSigner::load(&absent).expect_err("absent must refuse");
        assert!(
            matches!(err, SignerError::Io { .. }),
            "never generates: {err}"
        );

        let bad = dir.path().join("bad.key");
        std::fs::write(&bad, "not hex at all").expect("write");
        std::fs::set_permissions(&bad, std::fs::Permissions::from_mode(0o600)).expect("chmod");
        let err = SoftwareVoucherSigner::load(&bad).expect_err("malformed must refuse");
        assert!(matches!(err, SignerError::Malformed { .. }));

        // Right length, invalid scalar (all-zero seed).
        let zero = dir.path().join("zero.key");
        std::fs::write(&zero, "0".repeat(64)).expect("write");
        std::fs::set_permissions(&zero, std::fs::Permissions::from_mode(0o600)).expect("chmod");
        let err = SoftwareVoucherSigner::load(&zero).expect_err("zero scalar must refuse");
        assert!(matches!(err, SignerError::Malformed { .. }));
    }
}
