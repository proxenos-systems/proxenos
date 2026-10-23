// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! The enrollment read (gortyn/phase-6, P6-3): which factors this seat has.
//!
//! `proxenos-approval enroll` writes one file per factor into
//! `<state_dir>/approval/factors/` — a DIRECTORY from day one, because a Mac
//! with Touch ID and a later YubiKey holds a set (review F11). The daemon reads
//! it, and on Linux creates it empty at startup when it is absent ([`ensure_factors_dir`],
//! owed/gortyn/phase-7/01). What it trusts, it checks on the file it actually
//! opened:
//!
//! - opened `O_NOFOLLOW | O_NONBLOCK` (a link is refused; a FIFO planted in the
//!   directory cannot hang the reader), then `fstat`: a regular file, owned by
//!   this uid, with no group or other permission bits;
//! - the directory itself: a real directory (not a link), owned by this uid,
//!   not writable by group or other — otherwise nobody else's file in it could
//!   be trusted either;
//! - the contents: strict JSON, a known format, a known kind with its one
//!   policy, an uncompressed on-curve key, lowercase hex, bounded sizes.
//!
//! **Two formats** (gortyn/phase-7, decision 4). Format 1 is the Touch ID
//! kind's: its Secure Enclave blob and domain-state hash exist for no other
//! kind. Format 2 carries every other kind, with exactly one object named
//! after its kind; today that is `yubikey_piv`, written to
//! `yubikey_piv-<serial>-<slot>.json`. A format-2 file's YubiKey fields are a
//! CLAIM: every read re-derives the public key, serial, slot, firmware and
//! policy from the file's attestation leaf (`proxenos_piv_attestation`,
//! decision 18), refuses a file whose fields or name disagree with it, then
//! applies the one refusal predicate (D1). The issuer certificate beside the
//! leaf is stored, not decoded; nothing verifies the chain yet
//! (`docs/future/0242`).
//!
//! Absent, unreadable or malformed is NO factor — never an error that stops the
//! daemon. At `on`, a seat with no usable factor answers `prompt_unavailable`
//! for an approval-only request (O6, Q06); a present file whose KEY is dead
//! (the enrolled finger set changed) is the helper's `key_invalidated` at the
//! ask, not a read failure here — the daemon cannot see the Secure Enclave.
//!
//! Unix-only: the checks are uid and mode checks, and only a seat with a
//! helper reads at all (macOS; Linux since gortyn/7.2a; Windows has none).

use std::io::Read as _;
use std::os::unix::fs::MetadataExt as _;
use std::path::{Path, PathBuf};

use proxenos_grants::approval::{EnrolledFactor, FactorKind, FactorPublicKey, FactorRegistration};
use proxenos_piv_attestation::AttestationError;
use rustix::fs::{Mode, OFlags};
use serde::Deserialize;
use time::OffsetDateTime;
use time::format_description::well_known::Rfc3339;

use super::decode_lower_hex;

/// The Touch ID kind's format (gortyn/phase-6).
pub(crate) const ENROLLMENT_FORMAT_V1: u32 = 1;

/// Every other kind's format (gortyn/phase-7, decision 4).
pub(crate) const ENROLLMENT_FORMAT_V2: u32 = 2;

/// A format-1 file is a few hundred bytes (the measured blob is 569); a
/// format-2 file about 3 KiB (two certificates of ~600 and ~760 bytes,
/// hex-encoded). Anything past this is not an enrollment, and reading it whole
/// would be the daemon's cost. The Linux helper's re-read admits the same
/// (one constant, in the attestation crate both link).
pub(crate) const MAX_ENROLLMENT_FILE_BYTES: u64 =
    proxenos_piv_attestation::MAX_ENROLLMENT_FILE_BYTES;

/// The Secure Enclave blob's cap, decoded. 569 bytes measured (6.0, G2).
const MAX_BLOB_BYTES: usize = 4096;

/// The biometric domain-state hash is a SHA-256 (32 bytes, measured).
const DOMAIN_STATE_HASH_BYTES: usize = 32;

/// At most this many `*.json` files are READ (opened and parsed): a Touch ID
/// factor and a few tokens. The listing itself is not bounded — every entry is
/// listed and every candidate name sorted before the cut — so a directory
/// stuffed with thousands of names costs a full listing but at most this many
/// file reads. Names past the cut, in name order, are neither read nor logged.
const MAX_ENTRIES: usize = 16;

/// `<state_dir>/approval/factors`.
pub(crate) fn factors_dir(state_dir: &Path) -> PathBuf {
    state_dir.join("approval").join("factors")
}

/// On Linux nothing else makes the factors directory, so a fresh seat's first
/// `proxenos-factor enroll` refused it as missing (owed/gortyn/phase-7/01).
/// proxd makes it at startup, as its own euid, inside the state directory
/// `Store::open` has just made, at the one path it reads: `approval/` and
/// then `factors/`, each by ONE non-recursive `mkdir` at 0700 (less the
/// umask, so never wider). Anything already there is left as it is, for the
/// read and `enroll` to judge. Any other failure is a WARN naming the path,
/// never a refusal: a seat with no factor still starts. proxd calls it on
/// Linux only: a Mac's helper makes the directory itself, at write time.
#[cfg_attr(
    all(not(test), not(target_os = "linux")),
    expect(
        dead_code,
        reason = "called on Linux only; macOS's helper makes the directory"
    )
)]
pub(crate) fn ensure_factors_dir(state_dir: &Path) {
    use std::os::unix::fs::DirBuilderExt as _;

    let approval = state_dir.join("approval");
    let factors = approval.join("factors");
    let mut builder = std::fs::DirBuilder::new();
    builder.mode(0o700);
    for dir in [&approval, &factors] {
        match builder.create(dir) {
            Err(e) if e.kind() != std::io::ErrorKind::AlreadyExists => {
                tracing::warn!(
                    target: "approval",
                    path = %dir.display(),
                    error = %e,
                    "could not create the factors directory"
                );
                return;
            }
            _ => {}
        }
    }
}

/// The file shape `proxenos-approval enroll` writes. Every field required and
/// no other field accepted: the file is machine-written, so a surprise is a
/// fault, not an extension.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct EnrollmentFileV1 {
    /// Checked by the probe; declared so `deny_unknown_fields` admits it.
    #[serde(rename = "format")]
    _format: u32,
    factor_kind: String,
    policy: String,
    /// The uncompressed SEC1 point, lowercase hex.
    public_key_sec1_hex: String,
    /// The Secure Enclave-wrapped key handle, lowercase hex. The daemon never
    /// uses it — only the helper can — but a file whose blob is malformed is
    /// not an enrollment.
    blob_hex: String,
    /// The biometric domain-state hash at enroll, lowercase hex. The helper's
    /// readiness compares it to spot a changed finger set before any sheet.
    domain_state_hash_hex: String,
    /// RFC 3339.
    created_at: String,
}

/// What `parse` reads first, so each format is then read by its own strict
/// struct: a format-2 file is never squeezed through format 1's shape, nor the
/// reverse.
#[derive(Deserialize)]
struct FormatProbe {
    format: u32,
}

/// Format 2: the fields every kind shares, and exactly one object named after
/// the file's kind. Every field required and no other accepted, like format 1.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct EnrollmentFileV2 {
    /// Checked by the probe; declared so `deny_unknown_fields` admits it.
    #[serde(rename = "format")]
    _format: u32,
    factor_kind: String,
    policy: String,
    /// The uncompressed SEC1 point, lowercase hex: a claim, checked against
    /// the attestation's key.
    public_key_sec1_hex: String,
    /// RFC 3339.
    created_at: String,
    yubikey_piv: Option<YubikeyPivFields>,
}

/// The `yubikey_piv` object. The first three are claims the read re-derives
/// from `attestation_der_hex`; the issuer is stored as given.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct YubikeyPivFields {
    serial: u32,
    /// Two lowercase hex digits (`9c`).
    slot: String,
    /// `5.7.1`.
    firmware: String,
    /// The slot's attestation leaf (`ykman piv keys attest 9c`; ATTEST),
    /// lowercase hex. Required: an imported key has none, so its presence is
    /// the on-token proof.
    attestation_der_hex: String,
    /// Slot f9's certificate, the leaf's issuer, lowercase hex. Not decoded.
    attestation_issuer_der_hex: String,
}

/// One usable enrollment: the factor as the verdict sees it, and the file the
/// helper is pointed at.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Enrollment {
    pub factor: EnrolledFactor,
    pub path: PathBuf,
}

/// Why an entry (or the directory) was not usable. Logged at startup, and at
/// the first ask that finds it newly refused; never an error: absent or
/// malformed is no factor.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Rejected {
    DirNotADirectory,
    DirWrongOwner,
    DirWritableByOthers,
    DirUnreadable,
    Symlink,
    NotARegularFile,
    WrongOwner,
    WrongMode,
    TooLarge,
    Unreadable,
    Malformed,
    UnknownFormat,
    UnknownKind,
    WrongPolicy,
    BadPublicKey,
    BadBlob,
    BadDomainStateHash,
    BadCreatedAt,
    /// The file's per-kind data is not its kind's (gortyn/7.1): a format-1
    /// file (the Secure Enclave blob and the Touch ID domain-state hash)
    /// naming another kind; a format-2 file whose kind-named object is for
    /// another kind or absent; or a format-2 file whose public key or
    /// firmware disagrees with its attestation.
    KindDataMismatch,
    /// A format-2 file whose serial or slot disagrees with its attestation —
    /// in the JSON or in the file name.
    BadToken,
    /// A format-2 file whose attestation itself is refused. Two places refuse
    /// it, in this order: the decode, for a slot policy other than PIN and
    /// touch both ALWAYS — before any agreement check, since the decode
    /// refuses that pair for every caller and returns no values to compare
    /// (decision 18, D1 as narrowed 2026-10-13); then the predicate, for
    /// firmware older than 5.3 or a slot other than 9c — only once the fields
    /// AGREE with the leaf.
    AttestationRefused,
}

impl Rejected {
    /// The log string.
    pub(crate) fn as_str(self) -> &'static str {
        match self {
            Self::DirNotADirectory => "factors_dir_not_a_directory",
            Self::DirWrongOwner => "factors_dir_wrong_owner",
            Self::DirWritableByOthers => "factors_dir_writable_by_others",
            Self::DirUnreadable => "factors_dir_unreadable",
            Self::Symlink => "symlink",
            Self::NotARegularFile => "not_a_regular_file",
            Self::WrongOwner => "wrong_owner",
            Self::WrongMode => "wrong_mode",
            Self::TooLarge => "too_large",
            Self::Unreadable => "unreadable",
            Self::Malformed => "malformed",
            Self::UnknownFormat => "unknown_format",
            Self::UnknownKind => "unknown_kind",
            Self::WrongPolicy => "wrong_policy",
            Self::BadPublicKey => "bad_public_key",
            Self::BadBlob => "bad_blob",
            Self::BadDomainStateHash => "bad_domain_state_hash",
            Self::BadCreatedAt => "bad_created_at",
            Self::KindDataMismatch => "kind_data_mismatch",
            Self::BadToken => "bad_token",
            Self::AttestationRefused => "attestation_refused",
        }
    }
}

/// What a read found: the usable factors, and each entry it refused.
#[derive(Debug, Default)]
pub(crate) struct EnrollmentRead {
    pub factors: Vec<Enrollment>,
    pub rejected: Vec<(PathBuf, Rejected)>,
}

/// Read every enrollment in `dir`, trusting only files `uid` owns.
///
/// Entries are `*.json`, never dot-files (an interrupted `enroll --replace`
/// leaves a dot-prefixed temp name), read in name order so the result is
/// deterministic.
pub(crate) fn read_enrolled(dir: &Path, uid: u32) -> EnrollmentRead {
    let mut read = EnrollmentRead::default();
    let meta = match std::fs::symlink_metadata(dir) {
        Ok(m) => m,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return read,
        Err(_) => {
            read.rejected
                .push((dir.to_path_buf(), Rejected::DirUnreadable));
            return read;
        }
    };
    if !meta.file_type().is_dir() {
        read.rejected
            .push((dir.to_path_buf(), Rejected::DirNotADirectory));
        return read;
    }
    if meta.uid() != uid {
        read.rejected
            .push((dir.to_path_buf(), Rejected::DirWrongOwner));
        return read;
    }
    if meta.mode() & 0o022 != 0 {
        read.rejected
            .push((dir.to_path_buf(), Rejected::DirWritableByOthers));
        return read;
    }
    let Ok(entries) = std::fs::read_dir(dir) else {
        read.rejected
            .push((dir.to_path_buf(), Rejected::DirUnreadable));
        return read;
    };
    let mut names: Vec<PathBuf> = entries
        .filter_map(Result::ok)
        .map(|e| e.path())
        .filter(|p| {
            p.file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|n| !n.starts_with('.') && n.ends_with(".json"))
        })
        .collect();
    names.sort();
    names.truncate(MAX_ENTRIES);
    for path in names {
        match read_one(&path, uid) {
            Ok(factor) => read.factors.push(Enrollment { factor, path }),
            Err(why) => read.rejected.push((path, why)),
        }
    }
    read
}

fn read_one(path: &Path, uid: u32) -> Result<EnrolledFactor, Rejected> {
    // `read_enrolled` admits only UTF-8 names, so this is never empty there; an
    // empty name could only fail format 2's file-name check (`bad_token`).
    let name = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or_default();
    let fd = rustix::fs::open(
        path,
        OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::NONBLOCK | OFlags::CLOEXEC,
        Mode::empty(),
    )
    .map_err(|e| {
        // ELOOP is what O_NOFOLLOW answers for a link at the final component.
        if e == rustix::io::Errno::LOOP {
            Rejected::Symlink
        } else {
            Rejected::Unreadable
        }
    })?;
    let file = std::fs::File::from(fd);
    let meta = file.metadata().map_err(|_| Rejected::Unreadable)?;
    if !meta.file_type().is_file() {
        return Err(Rejected::NotARegularFile);
    }
    if meta.uid() != uid {
        return Err(Rejected::WrongOwner);
    }
    if meta.mode() & 0o077 != 0 {
        return Err(Rejected::WrongMode);
    }
    let mut text = String::new();
    file.take(MAX_ENROLLMENT_FILE_BYTES + 1)
        .read_to_string(&mut text)
        .map_err(|_| Rejected::Unreadable)?;
    if text.len() as u64 > MAX_ENROLLMENT_FILE_BYTES {
        return Err(Rejected::TooLarge);
    }
    parse(name, &text)
}

/// The pure half: the file's name and contents to a factor. The format is
/// read first; each format then has its own strict reader.
pub(crate) fn parse(file_name: &str, text: &str) -> Result<EnrolledFactor, Rejected> {
    let probe: FormatProbe = serde_json::from_str(text).map_err(|_| Rejected::Malformed)?;
    match probe.format {
        ENROLLMENT_FORMAT_V1 => parse_v1(text),
        ENROLLMENT_FORMAT_V2 => parse_v2(file_name, text),
        _ => Err(Rejected::UnknownFormat),
    }
}

fn parse_v1(text: &str) -> Result<EnrolledFactor, Rejected> {
    let file: EnrollmentFileV1 = serde_json::from_str(text).map_err(|_| Rejected::Malformed)?;
    let kind = FactorKind::from_str_exact(&file.factor_kind).ok_or(Rejected::UnknownKind)?;
    // Format 1 is the Touch ID kind's format: its required blob and
    // domain-state hash exist only for a Secure Enclave key.
    if kind != FactorKind::MacosSecureEnclave {
        return Err(Rejected::KindDataMismatch);
    }
    if file.policy != kind.policy().as_str() {
        return Err(Rejected::WrongPolicy);
    }
    let public_key = decode_lower_hex(&file.public_key_sec1_hex)
        .and_then(|b| FactorPublicKey::from_sec1(&b).ok())
        .ok_or(Rejected::BadPublicKey)?;
    match decode_lower_hex(&file.blob_hex) {
        Some(blob) if !blob.is_empty() && blob.len() <= MAX_BLOB_BYTES => {}
        _ => return Err(Rejected::BadBlob),
    }
    match decode_lower_hex(&file.domain_state_hash_hex) {
        Some(hash) if hash.len() == DOMAIN_STATE_HASH_BYTES => {}
        _ => return Err(Rejected::BadDomainStateHash),
    }
    OffsetDateTime::parse(&file.created_at, &Rfc3339).map_err(|_| Rejected::BadCreatedAt)?;
    Ok(EnrolledFactor {
        kind,
        policy: kind.policy(),
        registration: FactorRegistration::SeatEnrolled,
        public_key,
    })
}

/// Format 2. The order is the rejection precedence the tables pin: the shape,
/// the kind and its object, the policy, the key, the timestamp, the hex, the
/// attestation's decode (whose policy refusal therefore precedes every
/// agreement check), then the JSON and the name against it, then the
/// predicate.
fn parse_v2(file_name: &str, text: &str) -> Result<EnrolledFactor, Rejected> {
    let file: EnrollmentFileV2 = serde_json::from_str(text).map_err(|_| Rejected::Malformed)?;
    let kind = FactorKind::from_str_exact(&file.factor_kind).ok_or(Rejected::UnknownKind)?;
    // Exactly the file's own kind's object. Format 2 has no Touch ID object:
    // that kind's format is format 1.
    let (FactorKind::YubikeyPiv, Some(piv)) = (kind, &file.yubikey_piv) else {
        return Err(Rejected::KindDataMismatch);
    };
    if file.policy != kind.policy().as_str() {
        return Err(Rejected::WrongPolicy);
    }
    let key_bytes = decode_lower_hex(&file.public_key_sec1_hex).ok_or(Rejected::BadPublicKey)?;
    let public_key = FactorPublicKey::from_sec1(&key_bytes).map_err(|_| Rejected::BadPublicKey)?;
    OffsetDateTime::parse(&file.created_at, &Rfc3339).map_err(|_| Rejected::BadCreatedAt)?;
    let leaf = decode_lower_hex(&piv.attestation_der_hex)
        .filter(|der| !der.is_empty())
        .ok_or(Rejected::Malformed)?;
    if decode_lower_hex(&piv.attestation_issuer_der_hex).is_none_or(|der| der.is_empty()) {
        return Err(Rejected::Malformed);
    }
    // The leaf is the truth; the JSON beside it is a claim checked against it.
    let attested = proxenos_piv_attestation::decode(&leaf).map_err(|e| match e {
        AttestationError::PolicyRefused { .. } => Rejected::AttestationRefused,
        AttestationError::TooLarge | AttestationError::Malformed(_) => Rejected::Malformed,
    })?;
    if attested.public_key_sec1[..] != key_bytes[..]
        || attested.firmware.to_string() != piv.firmware
    {
        return Err(Rejected::KindDataMismatch);
    }
    let slot = format!("{:02x}", attested.slot);
    let expected_name = format!("yubikey_piv-{}-{slot}.json", attested.serial);
    if piv.serial != attested.serial || piv.slot != slot || file_name != expected_name {
        return Err(Rejected::BadToken);
    }
    proxenos_piv_attestation::check(&attested).map_err(|_| Rejected::AttestationRefused)?;
    Ok(EnrolledFactor {
        kind,
        policy: kind.policy(),
        registration: FactorRegistration::SeatEnrolled,
        public_key,
    })
}

// `pub(crate)`: the ask's rigs enroll the recorded token from here (P7-5).
#[cfg(test)]
#[path = "enrollment_tests.rs"]
pub(crate) mod tests;

#[cfg(test)]
#[path = "enrollment_proptest.rs"]
mod proptests;
