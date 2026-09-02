// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC
//! Spike harness library: the evidence discipline (results), the typed
//! JSONL evidence records (evidence), and — from milestone 3 — the delta
//! protocol's frame layer (frame), canonical⇄wire plumbing (render), SSE
//! assembly (sse), the node stores (store), the protocol types + initiator
//! ladder (protocol), and the mesh bind/dial plumbing (mesh).

pub mod evidence;
pub mod frame;
pub mod mesh;
pub mod protocol;
pub mod render;
pub mod results;
pub mod sse;
pub mod store;

/// RFC 3339 `Z`-suffixed timestamp for evidence records (the house format).
pub fn now_rfc3339() -> String {
    time::OffsetDateTime::now_utc()
        .format(&time::format_description::well_known::Rfc3339)
        .unwrap_or_else(|_| "1970-01-01T00:00:00Z".into())
}
