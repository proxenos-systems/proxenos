// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC
//! H9 — the untrusted signed-state cache (coord-cache stand-in).
//!
//! It holds NO signing key. It only stores and serves the phone-root-signed
//! blobs (DeviceCerts + the revocation list). All trust decisions are made by the
//! CONSUMER, which rebuilds an `AuthorizedSet` from a snapshot and pins the root
//! key — the cache can neither forge membership nor decrypt anything. `tamper_*`
//! models a compromised cache: a flipped byte fails the consumer's signature
//! check and the affected `EndpointId` simply never enters the set.

use crate::cert::{DeviceCert, RevocationList};

#[derive(Default)]
pub struct CoordCache {
    certs: Vec<DeviceCert>,
    revocation: Option<RevocationList>,
}

impl CoordCache {
    pub fn new() -> Self {
        Self::default()
    }

    /// Store a phone-root-signed cert (no validation here — that's the consumer's).
    pub fn ingest_cert(&mut self, cert: DeviceCert) {
        self.certs.push(cert);
    }

    /// Store the latest phone-root-signed revocation list. Monotonicity is
    /// enforced by the consumer (it refuses a lower-seq rollback), not here.
    pub fn set_revocation(&mut self, list: RevocationList) {
        self.revocation = Some(list);
    }

    pub fn certs(&self) -> &[DeviceCert] {
        &self.certs
    }

    pub fn revocation(&self) -> Option<&RevocationList> {
        self.revocation.as_ref()
    }

    /// Corrupt the most-recently ingested cert (flip a payload byte) — a
    /// compromised/tampering cache. The consumer's signature check must catch it.
    pub fn tamper_last_cert(&mut self) {
        if let Some(c) = self.certs.last_mut()
            && let Some(b) = c.payload.first_mut()
        {
            *b ^= 0xff;
        }
    }
}
