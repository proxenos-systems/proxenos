// SPDX-License-Identifier: LicenseRef-Proxenos-Commercial
// Copyright 2026 Proxenos Systems PBC

//! proxenos-entitlementd — the entitlement service core (byzantion/10.3,
//! ADR 0028): mints relay-entitlement vouchers for subscribed mesh roots.
//!
//! The ee/ (commercial-tier) workspace's first crate. Three pieces:
//!
//! - the rail-agnostic subscription store ([`store`]) — SQLite, this
//!   workspace's OWN append-only migration set, both rail discriminants
//!   (`app_store` | `comp`) from birth;
//! - the issuer signer ([`signer`]) — the [`signer::VoucherSigner`] seam +
//!   the software P-256 signer over `proxenos-mesh-cert`'s 10.1 mint path
//!   (the future KMS/HSM signer rides `voucher_signing_bytes` +
//!   `assemble_voucher` instead);
//! - the HTTP surface ([`routes`]) — `/healthz` + `POST /v1/voucher` (the
//!   body carries the FULL 65-byte SEC1 root key, never the bare hash), with
//!   a per-source rate limit; and, once a BASIC issuer key is configured, the
//!   free relay registration's five routes ([`basic_routes`]).
//!
//! Operator grants are the on-box `comp` CLI ([`comp`]) — direct store
//! writes, deliberately NO admin HTTP endpoint. No rail is wired at 10.3
//! (the App Store rail is 10.4); no activation gate exists (`future/0039`
//! stays Open, deliberately).
//!
//! Data posture (ADR 0028): the ONE conceded metadatum — "root X is paid" —
//! lives here and only here, keyed by the root-key hash. No customer name,
//! email, or payment instrument exists in this service; Apple holds all
//! customer identity once the 10.4 rail lands.

#[cfg(not(unix))]
compile_error!(
    "proxenos-entitlementd targets unix (Linux deploy, macOS dev loop): issuer-key \
     custody enforces mode 0600 via std::os::unix. A Windows deployment must first \
     add the owner-only-DACL arm (the proxenos-mesh keyfile.rs custody-equivalence \
     pattern) — never fall through without a permission check."
);

pub mod appstore;
pub mod basic;
pub mod basic_routes;
pub mod basic_store;
pub mod basic_totals;
pub mod comp;
pub mod in_time;
pub mod notifications;
pub mod pop;
pub mod routes;
pub mod signer;
pub mod store;
pub mod subscribe;

/// Lowercase hex, two digits a byte. Reading goes through `hex::decode`, which
/// takes upper case too; for SECRET material use the zeroizing decoder in
/// [`signer`].
pub fn encode_hex(bytes: &[u8]) -> String {
    hex::encode(bytes)
}
