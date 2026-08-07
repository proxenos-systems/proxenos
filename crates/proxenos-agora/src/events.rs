// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! The relay's operational event stream (JSONL) — one line per admission /
//! sweep / slot-lifecycle decision. Deployment-configurable (a strict-ZDR
//! deployment ships it off-box or leaves it unset); it is NEVER the seat's
//! tamper-evident chain and carries NO audit kind (kinds stay 51). Shared by
//! the relay gate ([`crate::access`]) and the hosted slot registry
//! ([`crate::slots`]).
//!
//! Every event ALSO goes to `tracing`, unconditionally and regardless of the
//! sink — so "leave `events_jsonl` unset" is only half a mitigation. A
//! slot-attributed line carries a paying tenant's `root_pub_hash`, so those
//! emit at `debug`, below the `info` default filter; the slot-less
//! (single-mesh) lines stay at `info`. A strict-ZDR HOSTED deployment
//! therefore has to hold both halves: leave the sink unset (or ship it
//! off-box) AND not widen the filter to `debug` on a persistent journal.
//!
//! The `slot` attribution field (byzantion/10.2) is `skip_serializing_if =
//! Option::is_none`, so the four single-mesh kinds (`allow`, `deny`,
//! `disconnect`, `revocation_disconnect`) emit lines byte-identical to
//! pre-10.2; the six hosted kinds (`entitlement_deny`, `entitlement_disconnect`,
//! `slot_created`, `slot_filled`, `warming_expired`, `slot_pruned`) carry it.

use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

use iroh_relay::server::ConnectionId;
use proxenos_types::hex;
use serde::Serialize;

/// One relay-side event, one JSONL line.
#[derive(Serialize)]
struct RelayEvent<'a> {
    ts_unix_ms: u128,
    event: &'a str,
    #[serde(skip_serializing_if = "Option::is_none")]
    endpoint_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    connection_id: Option<String>,
    /// The owning slot's `root_pub_hash` (hex) — hosted-mode kinds only
    /// (byzantion/10.2). Absent on the single-mesh kinds, so those lines never
    /// grow a key.
    #[serde(skip_serializing_if = "Option::is_none")]
    slot: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    detail: Option<String>,
}

/// Append-only JSONL sink for relay events. Failure to write is logged, never
/// fatal (evidence loss must not take the relay down mid-run).
#[derive(Debug)]
pub struct EventLog {
    path: Option<PathBuf>,
}

impl EventLog {
    pub fn new(path: Option<PathBuf>) -> Self {
        Self { path }
    }

    /// Emit a single-mesh (slot-less) event — the four pre-10.2 kinds. Lines are
    /// byte-identical to before the `slot` field existed.
    pub fn emit(
        &self,
        event: &str,
        endpoint_id: Option<[u8; 32]>,
        conn: Option<ConnectionId>,
        detail: Option<String>,
    ) {
        self.emit_slot(event, endpoint_id, conn, None, detail);
    }

    /// Emit an event, optionally attributed to a hosted slot by its
    /// `root_pub_hash`.
    pub fn emit_slot(
        &self,
        event: &str,
        endpoint_id: Option<[u8; 32]>,
        conn: Option<ConnectionId>,
        slot: Option<[u8; 32]>,
        detail: Option<String>,
    ) {
        let id_hex = endpoint_id.map(|id| hex(&id));
        let slot_hex = slot.map(|s| hex(&s));
        // The tracing level follows the ATTRIBUTION, not the event kind. A
        // slot-attributed line carries a paying tenant's `root_pub_hash`, and
        // the documented ZDR mitigation is "leave `events_jsonl` unset" — which
        // did not hold, because this line fired unconditionally at `info` BEFORE
        // the JSONL bail below and `main.rs` defaults the filter to `info`. Under
        // systemd with persistent journald that put the hosted roster on disk
        // with the sink switched off. So slot-attributed lines are `debug` (off
        // by default, one `RUST_LOG` away when an operator wants them) and the
        // slot-less lines keep `info` verbatim: one mesh, no roster, the
        // operator's own traffic. Attribution, not kind, because `disconnect`
        // and `entitlement_deny` are emitted on BOTH personas and only
        // sometimes carry a slot. The JSONL record below is unchanged either
        // way — that sink is opt-in, which is the concession ADR 0012 §2 grants.
        if slot_hex.is_some() {
            tracing::debug!(
                event,
                endpoint_id = id_hex.as_deref().unwrap_or("-"),
                connection_id = %conn.map(|c| c.to_string()).unwrap_or_else(|| "-".into()),
                slot = slot_hex.as_deref().unwrap_or("-"),
                detail = detail.as_deref().unwrap_or(""),
                "relay access event"
            );
        } else {
            tracing::info!(
                event,
                endpoint_id = id_hex.as_deref().unwrap_or("-"),
                connection_id = %conn.map(|c| c.to_string()).unwrap_or_else(|| "-".into()),
                slot = slot_hex.as_deref().unwrap_or("-"),
                detail = detail.as_deref().unwrap_or(""),
                "relay access event"
            );
        }
        let Some(path) = &self.path else { return };
        let record = RelayEvent {
            ts_unix_ms: SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map(|d| d.as_millis())
                .unwrap_or(0),
            event,
            endpoint_id: id_hex,
            connection_id: conn.map(|c| c.to_string()),
            slot: slot_hex,
            detail,
        };
        let line = match serde_json::to_string(&record) {
            Ok(l) => l,
            Err(e) => {
                tracing::warn!(error = %e, "relay event serialize failed");
                return;
            }
        };
        let appended = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(path)
            .and_then(|mut f| std::io::Write::write_all(&mut f, format!("{line}\n").as_bytes()));
        if let Err(e) = appended {
            tracing::warn!(error = %e, path = %path.display(), "relay event append failed");
        }
    }
}
