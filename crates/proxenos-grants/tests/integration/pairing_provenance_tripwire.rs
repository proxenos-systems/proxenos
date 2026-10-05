// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! The pairing-provenance tripwire (`docs/future/0203`, ruled 2026-10-05). The
//! phone pairs a revoked and an added grant into one REISSUED card by
//! re-deriving each record's signing bytes through the v1 FFI builders
//! (`GrantDiff.reissueKey`), and its baseline stores no record's format
//! version or original payload. That is faithful only while every grant
//! profile is format v1. A profile of another version appended to
//! [`ALL_GRANT_PROFILES`] fails here, so the stored provenance lands before a
//! second format can enter pairing. `format_freeze_table` also reddens on any
//! registry change, but its remedy is updating the pinned list; this one names
//! the pairing work.

use proxenos_mesh_cert::{ALL_GRANT_PROFILES, GRANT_FORMAT_VERSION_V1};

#[test]
fn every_grant_profile_is_v1_until_pairing_stores_provenance() {
    let other_formats: Vec<(u32, u32)> = ALL_GRANT_PROFILES
        .iter()
        .filter(|profile| profile.format_version() != GRANT_FORMAT_VERSION_V1)
        .map(|profile| (profile.class(), profile.format_version()))
        .collect();
    assert!(
        other_formats.is_empty(),
        "grant profile(s) (class, format_version) {other_formats:?} are not format v1: the \
         phone pairs REISSUED records by re-deriving v1 signing bytes and stores no record's \
         format version or original payload, so store both and refuse to pair unrepresentable \
         history first (docs/future/0203), then widen this check"
    );
}
