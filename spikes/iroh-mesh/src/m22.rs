// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC
//! m22 — byzantion/2.2 automated-distribution live run: the offline
//! aggregation library.
//!
//! The `m22` bin's `aggregate` subcommand parses the per-seat proxd logs
//! (the `mesh`-target observability contract, EXTENDED at byzantion/2.1:
//! `snapshot_installed{source}`, `coordinator_connected/_disconnected`) plus
//! the fsn1 agora journal (the `agora`-target store/coord events — same
//! `<ts> <LEVEL> <target>: <event> k=v…` fmt shape) and the relay's
//! `events.jsonl`, windows them by the driver's phase stamps, and computes
//! the nine §2.2 criteria at runtime. Everything here is pure and
//! unit-tested; the bin owns IO, rusqlite, and the `Results` JSONL.
//!
//! m14's parser is NOT reused verbatim: its `known_keys` table is the pinned
//! byzantion/1.4 contract (pre-`source`, no coordinator events) and stays
//! frozen with its milestone. This module carries the 2.1-era table; the
//! timestamp/ANSI helpers are shared (`m14::{parse_ts, strip_ansi}`).

use std::collections::HashMap;

use crate::m14::{parse_ts, strip_ansi};

/// The four proxd seats (composition FIXED at milestone start — the
/// stale-inventory lesson): `mac` (Apple Silicon, home LAN), `odin` + `deck`
/// (x86_64 Linux, same LAN), `hetz` (disposable Hetzner cx23, public).
/// Identities are the FRESH m22 provision (agora + the publisher `pub` are
/// members too — the join-packet rule).
pub const NODES: [&str; 4] = ["mac", "odin", "deck", "hetz"];

/// The member omitted from epoch 2 (the m12 "d revoked" staging precedent;
/// a LAN seat, so teardown evidence spans LAN-direct AND relay paths and
/// mDNS visibility proves admission-beats-discovery).
pub const OMITTED: &str = "deck";

/// The surviving proxd seats.
pub fn survivors() -> impl Iterator<Item = &'static str> {
    NODES.iter().copied().filter(|n| *n != OMITTED)
}

/// The consumer poll cadence (`snapshot_poll_secs`) — deliberately LONG so a
/// sub-[`PUSH_LATENCY_BOUND_SECS`] install is unambiguously PUSH-delivered
/// (the hermetic full-loop test's long-timer discipline, live).
pub const POLL_SECS: u64 = 60;

/// The push-latency gate: install within this bound of `publish_sent`
/// proves the Notify path beat the poll (< [`POLL_SECS`]; NTP boxes, the
/// residue is milliseconds against a 15 s bound).
pub const PUSH_LATENCY_BOUND_SECS: f64 = 15.0;

/// One parsed registry event from a seat log or the agora journal.
#[derive(Debug, Clone)]
pub struct Ev {
    /// Fractional unix seconds (the emitting box's own clock).
    pub ts: f64,
    /// Which log the event came from (`mac`/`odin`/`deck`/`hetz`/`fsn1`).
    pub node: String,
    /// The tracing target (`mesh` for seats, `agora` for the fsn1 journal).
    pub target: String,
    /// The registry event name.
    pub event: String,
    /// The event's `key=value` fields.
    pub fields: HashMap<String, String>,
}

impl Ev {
    /// Field accessor; absent → `""` (never matches a real value).
    pub fn f(&self, key: &str) -> &str {
        self.fields.get(key).map(String::as_str).unwrap_or("")
    }
}

/// The known keys per registry event — the byzantion/2.1 contract (the
/// `mesh`-target set from `crates/proxenos-mesh/src/lib.rs` "Observability
/// contract" + the `agora`-target set from `proxenos-agora`'s store/coord).
/// Shared names (`snapshot_installed` et al.) carry the UNION of both
/// targets' keys — the sets agree where they overlap.
fn known_keys(event: &str) -> &'static [&'static str] {
    match event {
        "mesh_started" => &["policy", "epoch", "members", "endpoint_id"],
        "snapshot_installed" => &["epoch", "members", "source"],
        "snapshot_rollback_refused" => &["current", "candidate", "source"],
        "snapshot_rejected" => &["error", "reason", "source"],
        "conn_registered" => &["peer", "direction"],
        "conn_closed" => &["peer", "direction", "reason"],
        "presence_changed" => &["peer", "from", "to", "reason", "rtt_ms"],
        "path_report" => &["peer", "direction", "path_kind", "rtt_ms", "relay_url"],
        "coordinator_connected" | "coordinator_disconnected" => &["coordinator"],
        // agora-target (fsn1 journal) events.
        "notify_pushed" => &["epoch", "peers"],
        "directory_pruned" => &["pruned", "epoch"],
        "coord_conn_opened" | "coord_conn_revoked" | "coord_conn_closed" => &["peer"],
        _ => &[],
    }
}

/// Split a field region (`k=v k=v …`) on the known-key rule (free-text
/// values with spaces / inner `k=v` survive verbatim — the m14 rule).
fn parse_fields(rest: &str, known: &[&str]) -> HashMap<String, String> {
    let mut fields: HashMap<String, String> = HashMap::new();
    let mut last_key: Option<String> = None;
    for tok in rest.split_whitespace() {
        let starts_new = tok
            .split_once('=')
            .is_some_and(|(k, _)| known.contains(&k) && !fields.contains_key(k));
        if starts_new {
            let (k, v) = tok.split_once('=').expect("checked above");
            fields.insert(k.to_string(), v.to_string());
            last_key = Some(k.to_string());
        } else if let Some(k) = &last_key {
            let v = fields.get_mut(k).expect("last_key always inserted");
            v.push(' ');
            v.push_str(tok);
        }
    }
    fields
}

/// Parse one (possibly ANSI-colored) log line into a registry event; `None`
/// for foreign targets, span-prefixed iroh lines, and unregistered messages.
/// Accepts the `mesh:` target (seat logs) AND the `agora:` target (the fsn1
/// journal collected with `journalctl -o cat` — the tracing line, verbatim).
pub fn parse_line(node: &str, line: &str) -> Option<Ev> {
    let line = strip_ansi(line);
    let mut toks = line.split_whitespace();
    let ts = parse_ts(toks.next()?)?;
    let level = toks.next()?;
    if !matches!(level, "TRACE" | "DEBUG" | "INFO" | "WARN" | "ERROR") {
        return None;
    }
    let target = match toks.next()? {
        "mesh:" => "mesh",
        "agora:" => "agora",
        _ => return None,
    };
    let event = toks.next()?.to_string();
    if known_keys(&event).is_empty() {
        return None;
    }
    let sep = format!(" {target}: ");
    let rest = line.split_once(&sep)?.1;
    let rest = rest.split_once(&event).map(|(_, r)| r).unwrap_or("");
    let fields = parse_fields(rest, known_keys(&event));
    Some(Ev {
        ts,
        node: node.to_string(),
        target: target.to_string(),
        event,
        fields,
    })
}

/// Parse a whole log's worth of lines.
pub fn parse_log(node: &str, content: &str) -> Vec<Ev> {
    content
        .lines()
        .filter_map(|l| parse_line(node, l))
        .collect()
}

/// The agora boot journal line (`run` loop free text, not a registry event):
/// `membership boot state loaded members=N epoch=E policy=P`. Returns
/// `(ts, epoch)` for each occurrence, in file order.
pub fn boot_loads(journal: &str) -> Vec<(f64, u64)> {
    journal
        .lines()
        .filter_map(|l| {
            let l = strip_ansi(l);
            if !l.contains("membership boot state loaded") {
                return None;
            }
            let ts = parse_ts(l.split_whitespace().next()?)?;
            let epoch = l
                .split_whitespace()
                .find_map(|t| t.strip_prefix("epoch=")?.parse::<u64>().ok())?;
            Some((ts, epoch))
        })
        .collect()
}

/// One relay access event from agora's `events.jsonl`
/// (`{"ts_unix_ms":…,"event":"…","endpoint_id":"…",…}` — the
/// `proxenos-agora` `access.rs` line shape).
#[derive(Debug, Clone)]
pub struct RelayEvent {
    /// Fractional unix seconds (fsn1's clock).
    pub ts: f64,
    pub event: String,
    /// Lowercase endpoint-id hex; `""` when the line carries none.
    pub endpoint_id: String,
}

/// Parse the relay `events.jsonl` (unknown fields ignored; a malformed line
/// is skipped — evidence parsing must not invent events).
pub fn parse_relay_events(content: &str) -> Vec<RelayEvent> {
    content
        .lines()
        .filter(|l| !l.trim().is_empty())
        .filter_map(|l| {
            let v: serde_json::Value = serde_json::from_str(l).ok()?;
            Some(RelayEvent {
                ts: v["ts_unix_ms"].as_u64()? as f64 / 1000.0,
                event: v["event"].as_str()?.to_string(),
                endpoint_id: v["endpoint_id"].as_str().unwrap_or("").to_lowercase(),
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    // Contract-derived fixture lines (the byzantion/2.1 field sets over the
    // m14-verified fmt shape; the live run is itself the live validation).
    const SEAT_INSTALL: &str = "2026-07-05T10:00:01.000001Z  INFO mesh: snapshot_installed epoch=2 members=5 source=coordinator";
    const SEAT_REVOKED: &str = "2026-07-05T10:00:01.100000Z  INFO mesh: conn_closed peer=aaaa direction=we_dialed reason=revoked";
    const SEAT_COORD: &str =
        "2026-07-05T09:59:00.000000Z  INFO mesh: coordinator_connected coordinator=bbbb";
    const SEAT_REJECTED: &str = "2026-07-05T10:20:00.000000Z  WARN mesh: snapshot_rejected error=decode: buffer underflow source=file";
    const AGORA_INSTALL: &str = "2026-07-05T10:10:00.000000Z  INFO agora: snapshot_installed source=publish epoch=2 members=5";
    const AGORA_NOTIFY: &str =
        "2026-07-05T10:00:00.500000Z  INFO agora: notify_pushed epoch=2 peers=3";
    const AGORA_BOOT: &str = "2026-07-05T10:09:00.000000Z  INFO proxenos_agora::run_loop: membership boot state loaded members=6 epoch=1 policy=AllowDevSoftware";

    #[test]
    fn parses_the_2_1_seat_events() {
        let ev = parse_line("odin", SEAT_INSTALL).unwrap();
        assert_eq!(
            (ev.target.as_str(), ev.event.as_str()),
            ("mesh", "snapshot_installed")
        );
        assert_eq!(ev.f("epoch"), "2");
        assert_eq!(ev.f("source"), "coordinator");

        let ev = parse_line("odin", SEAT_REVOKED).unwrap();
        assert_eq!(ev.f("reason"), "revoked");

        let ev = parse_line("odin", SEAT_COORD).unwrap();
        assert_eq!(ev.event, "coordinator_connected");
        assert_eq!(ev.f("coordinator"), "bbbb");

        // Free-text error value with an inner space survives.
        let ev = parse_line("mac", SEAT_REJECTED).unwrap();
        assert_eq!(ev.f("error"), "decode: buffer underflow");
        assert_eq!(ev.f("source"), "file");
    }

    #[test]
    fn parses_the_agora_journal_events() {
        let ev = parse_line("fsn1", AGORA_INSTALL).unwrap();
        assert_eq!(ev.target, "agora");
        assert_eq!(ev.f("source"), "publish");
        assert_eq!(ev.f("epoch"), "2");

        let ev = parse_line("fsn1", AGORA_NOTIFY).unwrap();
        assert_eq!((ev.f("epoch"), ev.f("peers")), ("2", "3"));

        // The boot line is free text under a module target — NOT a registry
        // event for the line parser…
        assert!(parse_line("fsn1", AGORA_BOOT).is_none());
        // …but the dedicated matcher reads it.
        let boots = boot_loads(AGORA_BOOT);
        assert_eq!(boots.len(), 1);
        assert_eq!(boots[0].1, 1);
    }

    #[test]
    fn parses_relay_events_jsonl() {
        let content = r#"{"ts_unix_ms":1783159290123,"event":"revocation_disconnect","endpoint_id":"AABB","connection_id":"c1","detail":"found_live_conn=true"}
{"ts_unix_ms":1783159291000,"event":"deny","endpoint_id":"aabb"}
not json
{"ts_unix_ms":1783159292000,"event":"allow","endpoint_id":"ccdd"}"#;
        let evs = parse_relay_events(content);
        assert_eq!(evs.len(), 3);
        assert_eq!(evs[0].event, "revocation_disconnect");
        assert_eq!(evs[0].endpoint_id, "aabb"); // lowercased
        assert!((evs[0].ts - 1_783_159_290.123).abs() < 1e-6);
    }

    #[test]
    fn composition_constants_are_the_spec() {
        assert_eq!(NODES.len(), 4);
        assert!(NODES.contains(&OMITTED));
        assert_eq!(survivors().count(), 3);
        assert!(survivors().all(|n| n != OMITTED));
        assert!(PUSH_LATENCY_BOUND_SECS < POLL_SECS as f64);
    }
}
