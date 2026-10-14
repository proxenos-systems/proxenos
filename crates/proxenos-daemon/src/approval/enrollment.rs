// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! The enrollment read (gortyn/phase-6, P6-3): which factors this seat has.
//!
//! `proxenos-approval enroll` writes one file per factor into
//! `<state_dir>/approval/factors/` — a DIRECTORY from day one, because a Mac
//! with Touch ID and a later YubiKey holds a set (review F11). The daemon only
//! reads it. What it trusts, it checks on the file it actually opened:
//!
//! - opened `O_NOFOLLOW | O_NONBLOCK` (a link is refused; a FIFO planted in the
//!   directory cannot hang the reader), then `fstat`: a regular file, owned by
//!   this uid, with no group or other permission bits;
//! - the directory itself: a real directory (not a link), owned by this uid,
//!   not writable by group or other — otherwise nobody else's file in it could
//!   be trusted either;
//! - the contents: strict JSON, the one format, a known kind with its one
//!   policy, an uncompressed on-curve key, lowercase hex, bounded sizes.
//!
//! Absent, unreadable or malformed is NO factor — never an error that stops the
//! daemon. At `on`, a seat with no usable factor answers `prompt_unavailable`
//! for an approval-only request (O6, Q06); a present file whose KEY is dead
//! (the enrolled finger set changed) is the helper's `key_invalidated` at the
//! ask, not a read failure here — the daemon cannot see the Secure Enclave.
//!
//! Unix-only: the checks are uid and mode checks, and only macOS has a helper
//! to use what they find (the non-Mac stub reports no factor before reading).

use std::io::Read as _;
use std::os::unix::fs::MetadataExt as _;
use std::path::{Path, PathBuf};

use proxenos_grants::approval::{EnrolledFactor, FactorKind, FactorPublicKey, FactorRegistration};
use rustix::fs::{Mode, OFlags};
use serde::Deserialize;
use time::OffsetDateTime;
use time::format_description::well_known::Rfc3339;

use super::decode_lower_hex;

/// The enrollment file's one format.
pub(crate) const ENROLLMENT_FORMAT: u32 = 1;

/// A file is a few hundred bytes (the measured blob is 569); anything past this
/// is not an enrollment, and reading it whole would be the daemon's cost.
pub(crate) const MAX_ENROLLMENT_FILE_BYTES: u64 = 16 * 1024;

/// The Secure Enclave blob's cap, decoded. 569 bytes measured (6.0, G2).
const MAX_BLOB_BYTES: usize = 4096;

/// The biometric domain-state hash is a SHA-256 (32 bytes, measured).
const DOMAIN_STATE_HASH_BYTES: usize = 32;

/// At most this many directory entries are considered: one factor this phase,
/// a handful later. A directory stuffed with thousands of names costs a bounded
/// read.
const MAX_ENTRIES: usize = 16;

/// `<state_dir>/approval/factors`.
pub(crate) fn factors_dir(state_dir: &Path) -> PathBuf {
    state_dir.join("approval").join("factors")
}

/// The file shape `proxenos-approval enroll` writes. Every field required and
/// no other field accepted: the file is machine-written, so a surprise is a
/// fault, not an extension.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct EnrollmentFileV1 {
    format: u32,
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

/// One usable enrollment: the factor as the verdict sees it, and the file the
/// helper is pointed at.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Enrollment {
    pub factor: EnrolledFactor,
    pub path: PathBuf,
}

/// Why an entry (or the directory) was not usable. Logged at startup, never an
/// error: absent or malformed is no factor.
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
    /// The file's per-kind data is not its kind's: a format-1 file (the
    /// Secure Enclave blob and the Touch ID domain-state hash) naming another
    /// kind (gortyn/7.1).
    KindDataMismatch,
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
    parse(&text)
}

/// The pure half: the file's contents to a factor.
pub(crate) fn parse(text: &str) -> Result<EnrolledFactor, Rejected> {
    let file: EnrollmentFileV1 = serde_json::from_str(text).map_err(|_| Rejected::Malformed)?;
    if file.format != ENROLLMENT_FORMAT {
        return Err(Rejected::UnknownFormat);
    }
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

#[cfg(test)]
#[path = "enrollment_tests.rs"]
mod tests;
