// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! The Firecracker VMM version rule: the pinned release line, its patch
//! floor and the pure check of a `--version` line against them (ADR 0023
//! decision 7).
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
/// [`FIRECRACKER_MIN_PATCH`]; ADR 0023 decision 7). Bumping it is a flagged
/// external-dependency decision, not a routine edit. Upstream supports a line
/// for six months at least: v1.19 until 2027-06-16 or later.
pub const FIRECRACKER_PINNED_VERSION_LINE: &str = "v1.19.";

/// The lowest patch of [`FIRECRACKER_PINNED_VERSION_LINE`] the probe
/// accepts: 0, the whole line, until a fault fixed in a later patch gives a
/// reason to raise it. The refusals of the daemon and the doctor then say
/// which. A pre-release AT the floor (`v1.19.0-dev`) is refused: it sorts
/// before v1.19.0. The rows both binaries run:
/// `assets/firecracker-vmm/version-floor-cases.txt`.
pub const FIRECRACKER_MIN_PATCH: u32 = 0;

/// Pure half of the version check: `--version`'s first line must carry
/// the pinned line followed by a patch at or above the floor (e.g.
/// `Firecracker v1.19.0`). Returns the offending first line on refusal.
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
/// suffix passes only above the floor (SemVer puts `v1.19.0-dev` before
/// `v1.19.0`). Anything else — no digits, an overflowing patch, `v1.19.0x`,
/// `v1.19.0.1` — refuses, and so do a leading zero (`v1.19.00`) and SemVer
/// build metadata (`v1.19.0+build`) (rr-fc-version-floor-4).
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
    // `>=` against a floor of 0 is always true for a u32, and clippy denies it.
    let at_floor = patch.cmp(&FIRECRACKER_MIN_PATCH).is_ge();
    match rest[digits..].chars().next() {
        None => at_floor,
        Some(c) if c.is_whitespace() => at_floor,
        Some('-') => patch > FIRECRACKER_MIN_PATCH,
        Some(_) => false,
    }
}
