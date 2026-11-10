// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! The Firecracker VMM version rule: the pinned release line, its patch
//! floor (CVE-2026-122192 / GHSA-48ww-rqpp-2mgm) and the pure check of a
//! `--version` line against them (ADR 0023 decision 7).
//!
//! **One source, two binaries.** `proxenos-doctor` compiles THIS file via
//! `#[path]` (it is backend-crate-free by design, the `host_posture.rs`
//! precedent), so the doctor's verdict and the daemon's startup probe cannot
//! drift (rr-fc-version-floor-6). Keep the file free of `crate::`/`super::`
//! paths, of dependencies beyond `std`, and of tests (the doctor would
//! compile them too): its table and property tests live in `firecracker.rs`
//! and `tests/integration/fc_version_floor_proptest.rs`.

/// The pinned Firecracker release line the doctor and the startup
/// probe verify against (`--version`'s first line must carry this
/// substring, followed by a patch number at or above
/// [`FIRECRACKER_MIN_PATCH`]; ADR 0023 decision 7 — the spike validated
/// v1.16.1). Bumping it is a flagged external-dependency decision, not a
/// routine edit.
pub const FIRECRACKER_PINNED_VERSION_LINE: &str = "v1.16.";

/// The lowest patch of [`FIRECRACKER_PINNED_VERSION_LINE`] the probe
/// accepts: v1.16.0 and v1.16.1 carry CVE-2026-122192 /
/// GHSA-48ww-rqpp-2mgm, fixed in v1.16.2. That escape needs a VM restored
/// from a snapshot with the File memory backend AND a balloon or virtio-mem
/// device; this backend configures none of them (machine-config,
/// boot-source, drives, vsock and pmem only), so the floor is hardening
/// against a host-supplied VMM, not a fix. Any work that adds snapshot
/// restore, a balloon or virtio-mem re-opens that advisory before it lands.
/// A pre-release AT the floor (`v1.16.2-dev`) is refused: it sorts before
/// v1.16.2 and may predate the fix. The rows both binaries run:
/// `assets/firecracker-vmm/version-floor-cases.txt`.
pub const FIRECRACKER_MIN_PATCH: u32 = 2;

/// Pure half of the version check: `--version`'s first line must carry
/// the pinned line followed by a patch at or above the floor (e.g.
/// `Firecracker v1.16.2`). Returns the offending first line on refusal.
/// Public so the daemon's bundled-pin test and `proxenos-doctor` run it.
pub fn version_line_matches_pin(stdout: &str) -> Result<(), String> {
    let first = stdout.lines().next().unwrap_or_default();
    if version_meets_floor(first) {
        Ok(())
    } else {
        Err(first.to_string())
    }
}

/// A substring match cannot express a floor, so the patch is parsed: the
/// ASCII digits right after the first [`FIRECRACKER_PINNED_VERSION_LINE`],
/// ended by the line's end, whitespace, or a `-` pre-release suffix. A
/// suffix passes only above the floor (SemVer puts `v1.16.2-dev` before
/// `v1.16.2`). Anything else — no digits, an overflowing patch, `v1.16.2x`,
/// `v1.16.2.1` — refuses, and so do a leading zero (`v1.16.02`) and SemVer
/// build metadata (`v1.16.2+build`) (rr-fc-version-floor-4).
fn version_meets_floor(first: &str) -> bool {
    let Some(at) = first.find(FIRECRACKER_PINNED_VERSION_LINE) else {
        return false;
    };
    let rest = &first[at + FIRECRACKER_PINNED_VERSION_LINE.len()..];
    let digits = rest
        .find(|c: char| !c.is_ascii_digit())
        .unwrap_or(rest.len());
    if digits > 1 && rest.starts_with('0') {
        return false;
    }
    let Ok(patch) = rest[..digits].parse::<u32>() else {
        return false;
    };
    match rest[digits..].chars().next() {
        None => patch >= FIRECRACKER_MIN_PATCH,
        Some(c) if c.is_whitespace() => patch >= FIRECRACKER_MIN_PATCH,
        Some('-') => patch > FIRECRACKER_MIN_PATCH,
        Some(_) => false,
    }
}
