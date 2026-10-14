// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! The enrollment file `sign` is handed: format 2, kind `yubikey_piv`
//! (decision 4). The daemon's read (`approval/enrollment.rs::parse_v2`) is the
//! check that matters — it re-derives every field from the attestation on
//! every read before it spawns this helper. The helper reads the shape again,
//! strictly, for the two values it uses: the serial it pins, and the public
//! key readiness step 5 compares with the slot's. It decodes no attestation
//! at `sign` (decision 18: the helper's decode is `enroll`'s).

use std::io::Read as _;
use std::path::Path;

use serde::Deserialize;

use crate::apdu::SEC1_P256_LEN;
use crate::protocol::unhex;

/// The largest file read: the daemon's own cap (`approval/enrollment.rs`,
/// `MAX_ENROLLMENT_FILE_BYTES`), so the two readers admit the same files.
const MAX_FILE_BYTES: u64 = 16 * 1024;

/// What `sign` needs from the file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Enrolled {
    pub(crate) serial: u32,
    pub(crate) public_key: [u8; SEC1_P256_LEN],
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct FileV2 {
    format: u32,
    factor_kind: String,
    policy: String,
    public_key_sec1_hex: String,
    // Read by the daemon; declared so `deny_unknown_fields` admits them.
    #[allow(dead_code)]
    created_at: String,
    yubikey_piv: YubikeyPiv,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct YubikeyPiv {
    serial: u32,
    slot: String,
    #[allow(dead_code)]
    firmware: String,
    #[allow(dead_code)]
    attestation_der_hex: String,
    #[allow(dead_code)]
    attestation_issuer_der_hex: String,
}

/// Read and check the file, or `None` (the caller's `helper_unavailable`,
/// before `ready`). Opened exactly as the daemon opens it (#643 review,
/// operator ruling 2026-10-14: defense in depth, so the helper is safe on its
/// own and both readers admit the same files): `O_NOFOLLOW` (a link is
/// refused), `O_NONBLOCK` (a planted FIFO cannot hang the open), then a
/// regular file, owned by this euid, with no group or other bits, at most the
/// daemon's 16 KiB.
#[cfg(unix)]
pub(crate) fn read(path: &Path) -> Option<Enrolled> {
    use std::os::unix::fs::MetadataExt as _;

    use rustix::fs::{Mode, OFlags};

    let fd = rustix::fs::open(
        path,
        OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::NONBLOCK | OFlags::CLOEXEC,
        Mode::empty(),
    )
    .ok()?;
    let file = std::fs::File::from(fd);
    let meta = file.metadata().ok()?;
    let owned = meta.uid() == rustix::process::geteuid().as_raw();
    if !meta.file_type().is_file() || !owned || meta.mode() & 0o077 != 0 {
        return None;
    }
    read_bounded(file)
}

/// Off unix no helper ever runs (the binary refuses in `main`); the tests
/// still read their fixtures.
#[cfg(not(unix))]
pub(crate) fn read(path: &Path) -> Option<Enrolled> {
    read_bounded(std::fs::File::open(path).ok()?)
}

fn read_bounded(file: std::fs::File) -> Option<Enrolled> {
    let mut text = String::new();
    file.take(MAX_FILE_BYTES + 1)
        .read_to_string(&mut text)
        .ok()?;
    if text.len() as u64 > MAX_FILE_BYTES {
        return None;
    }
    parse(&text)
}

pub(crate) fn parse(text: &str) -> Option<Enrolled> {
    let file: FileV2 = serde_json::from_str(text).ok()?;
    let ok = file.format == 2
        && file.factor_kind == "yubikey_piv"
        && file.policy == "pin_touch"
        && file.yubikey_piv.slot == "9c";
    if !ok {
        return None;
    }
    let public_key = <[u8; SEC1_P256_LEN]>::try_from(unhex(&file.public_key_sec1_hex)?).ok()?;
    (public_key[0] == 0x04).then_some(Enrolled {
        serial: file.yubikey_piv.serial,
        public_key,
    })
}
