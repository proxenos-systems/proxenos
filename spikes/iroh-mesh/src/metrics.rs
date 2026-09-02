// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC
//! H4 plumbing: the metric fields every connectivity run emits. Values are
//! trivial locally (direct, sub-ms); the hardware milestone (M-fleet) flips the
//! measured values without touching this shape. "Plumbing present" = these fields
//! are emitted and typed on every run.

use serde::Serialize;

/// Per-connection path/observability metrics (what an honest relay/peer can see
/// is enumerated in `relay_metadata`, feeding the H4 zero-knowledge audit).
#[derive(Serialize, Default, Clone, Debug)]
pub struct PathMetrics {
    /// "direct" | "relay" | "mixed" | "unknown".
    pub path_kind: String,
    pub rtt_ms: Option<f64>,
    /// First application byte latency (includes a relay hop even for
    /// eventually-direct connections — measured separately from the upgrade).
    pub first_byte_ms: Option<f64>,
    /// Time from connect to a direct path being selected (relay -> direct upgrade).
    pub direct_upgrade_ms: Option<f64>,
    pub path_changes: u32,
    pub relay_url: Option<String>,
    pub throughput_mbps: Option<f64>,
}

/// The metadata an honest-but-curious relay / discovery / peer can observe —
/// the H4 audit surface, distinct from the (E2E-encrypted) data it cannot.
#[derive(Serialize, Default, Clone, Debug)]
pub struct MetadataExposure {
    /// Does every connection's setup touch a relay even when it ends up direct?
    pub setup_touches_relay: Option<bool>,
    /// Does a direct connection reveal peer IPs to each other?
    pub direct_reveals_peer_ip: Option<bool>,
    /// Discovery mechanism in use (e.g. "n0-dns", "mdns", "static", "custom").
    pub discovery_kind: String,
    /// Whether N0 default infrastructure was contacted at all (H3a: must be false).
    pub contacted_n0_defaults: Option<bool>,
}
