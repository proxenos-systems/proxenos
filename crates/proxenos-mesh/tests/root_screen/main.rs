// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! R4b (`docs/future/0215`): the cached-voucher verdict
//! (`proxenos_mesh::CachedVoucher::of`) — its table and its property twin,
//! over the public API only.
//!
//! ONE consolidated binary (the macOS test-binary budget): the twins live as
//! modules here rather than as separate `tests/*_table.rs` /
//! `tests/*_proptest.rs` binaries, the agora `coord` matrix's precedent. A
//! later per-crate consolidation folds this with `presence_*` and
//! `coord_serving`.

#![cfg(feature = "mesh")]

use prost::Message as _;

mod root_screen_proptest;
mod root_screen_table;

/// A voucher token whose payload names `root`, signed by nobody: the verdict
/// decodes and never verifies, so a signature would prove nothing here — the
/// relay is the verifier.
fn unsigned_token(root: &[u8]) -> String {
    let payload = proxenos_mesh_cert::RelayVoucherPayload {
        format_version: proxenos_mesh_cert::VOUCHER_FORMAT_VERSION,
        root_pub_sec1: root.to_vec(),
        tier: proxenos_mesh_cert::VOUCHER_TIER_PREMIUM,
        issued_at_unix: 1_000,
        expires_at_unix: 2_000,
        issuer_key_id: vec![0; 8],
    };
    proxenos_mesh_cert::encode_token(&proxenos_mesh_cert::RelayVoucher {
        payload: payload.encode_to_vec(),
        signature: vec![0; 64],
    })
}

/// The payload the public mesh-cert decoders read out of `token`, or `None`
/// when it does not decode — what the verdict's "does not decode" means.
fn decoded_payload(token: &str) -> Option<proxenos_mesh_cert::RelayVoucherPayload> {
    let voucher = proxenos_mesh_cert::decode_token(token).ok()?;
    proxenos_mesh_cert::RelayVoucherPayload::decode(voucher.payload.as_slice()).ok()
}
