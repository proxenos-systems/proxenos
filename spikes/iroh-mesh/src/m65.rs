// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! m65 — byzantion/6.5 capstone: the operator drives the fleet from the app —
//! the composition constants, the tag-98 wire folds, and the schema check.
//!
//! The `m65` bin reuses m14's timestamp helpers, m24's phase/marks discipline,
//! and m55's v3 ceremony verify (`m55::verify_v3_parts` — the epoch-12/13
//! exports are ordinary v3 ceremonies over the SAME durable five). What is new
//! here versus m55:
//!
//! - **The tag-98 sample folds**: the runner's evidence is `proxenos-test-client
//!   fleet status` JSON captures (the 6.1 read — the same wire the Fleet pane
//!   polls), not seat-log parsing alone. `fold_offline` turns a timed sample
//!   series into the offline arm's falsifiable shape (first degraded, first
//!   gone + reason, advancing last-transition timestamps).
//! - **The selection config fold**: the 6.3 arm's byte-diff claim —
//!   `config.toml` differs ONLY in the `relay_selection` key across the whole
//!   arm — computed by splitting the selection lines out and byte-comparing
//!   the remainder.
//! - **The tag-98 schema check**: the zdr arm's "no fetcher-identifying field"
//!   claim, computed at run time by parsing the live `proto/ipc.proto` message
//!   blocks and asserting field-set equality with the reviewed pin below (an
//!   unreviewed field addition fails the arm, never slides through).
//!
//! 6.5 lands NO product code — this module is spike-workspace evidence
//! machinery over the shipped 6.1–6.4 wire. Every fold below is a pure
//! predicate so the aggregator decodes once and the criterion logic stays
//! unit-testable offline.

use std::collections::BTreeMap;

use serde_json::Value;

use crate::m14::parse_ts;

pub use crate::m34::M15_FINGERPRINT;
pub use crate::m55::{FSN1, HEL1, MEMBERS, NODES, PRESENTER, SECOND, SERVING, VEHICLE};

/// The m55 end state this run starts from: epoch 11, the durable five,
/// fsn1-only ceiling, phone `last_signed = 11`.
pub const BASELINE_EPOCH: u64 = 11;

/// The compose arm's epoch: the ceiling ADD, composed IN-APP (6.4) — the
/// paper second region authorized with member rows untouched.
pub const COMPOSE_EPOCH: u64 = 12;

/// The optional operator revert (the same in-app flow; ceiling back to
/// fsn1-only). Recorded when taken, never required.
pub const REVERT_EPOCH: u64 = 13;

/// The paper second region: hel1's name + URL REUSED as a pure ceiling
/// statement (the box is DELETED — m55 proved the live-dial half; a ceiling
/// authorization needs no provisioned relay). Reusing the standing name keeps
/// the URL shape real and avoids minting a DNS name that never existed.
pub const PAPER: (&str, &str, &str) = HEL1;

/// The authorized-relay ceiling per m65 epoch (`(name, url, region)` rows,
/// request order). `None` for a non-m65 epoch.
pub fn relays_for(epoch: u64) -> Option<&'static [(&'static str, &'static str, &'static str)]> {
    match epoch {
        11 | 13 => Some(&[FSN1]),
        12 => Some(&[FSN1, PAPER]),
        _ => None,
    }
}

// ------------------------------------------------- the selection fold ----

/// A config split into its `relay_selection` lines and everything else
/// (verbatim, newline-joined). The 6.3 write surface is key-scoped and
/// `toml_edit` emits the key on one line, so a line-level split is exact.
#[derive(Debug)]
pub struct SelectionSplit {
    /// The `relay_selection = …` lines, original bytes.
    pub selection_lines: Vec<String>,
    /// Every other line, verbatim, `\n`-joined.
    pub rest: String,
}

/// True iff the line is a `relay_selection` assignment (leading whitespace
/// allowed; `relay_selection_extra = …` is NOT a match).
fn is_selection_line(line: &str) -> bool {
    line.trim_start()
        .strip_prefix("relay_selection")
        .is_some_and(|after| after.trim_start().starts_with('='))
}

/// Split a config into the selection lines and the byte-faithful remainder.
pub fn split_relay_selection(config: &str) -> SelectionSplit {
    let (selection, rest): (Vec<&str>, Vec<&str>) =
        config.lines().partition(|l| is_selection_line(l));
    SelectionSplit {
        selection_lines: selection.into_iter().map(str::to_string).collect(),
        rest: rest.join("\n"),
    }
}

/// The selection arm's byte-diff claim between two config captures: the
/// non-`relay_selection` remainder is byte-identical (the selection lines
/// themselves may differ, appear, or vanish).
pub fn only_selection_differs(a: &str, b: &str) -> bool {
    split_relay_selection(a).rest == split_relay_selection(b).rest
}

// ------------------------------------------------ the tag-98 JSON view ----

/// The `authorized`/`effective` relay names of a tag-98 status JSON, in wire
/// order.
pub fn status_relay_names(status: &Value, which: &str) -> Vec<String> {
    status["relays"][which]
        .as_array()
        .map(|rows| {
            rows.iter()
                .filter_map(|r| r["name"].as_str().map(str::to_string))
                .collect()
        })
        .unwrap_or_default()
}

/// The configured selection: `None` = key-absent (all-authorized, the
/// transparency default — the JSON renders `null`), `Some(vec)` = present
/// (empty = the explicit opt-out).
pub fn status_selection(status: &Value) -> Option<Vec<String>> {
    status["relays"]["selection"].as_array().map(|s| {
        s.iter()
            .filter_map(|v| v.as_str().map(str::to_string))
            .collect()
    })
}

/// One peer row by `device_uuid`.
pub fn status_peer<'a>(status: &'a Value, device_uuid: &str) -> Option<&'a Value> {
    status["peers"]
        .as_array()?
        .iter()
        .find(|p| p["device_uuid"].as_str() == Some(device_uuid))
}

/// The installed membership's device uuids, sorted.
pub fn status_member_uuids(status: &Value) -> Vec<String> {
    let mut uuids: Vec<String> = status["members"]
        .as_array()
        .map(|ms| {
            ms.iter()
                .filter_map(|m| m["device_uuid"].as_str().map(str::to_string))
                .collect()
        })
        .unwrap_or_default();
    uuids.sort();
    uuids
}

// ------------------------------------------------- the offline fold ----

/// One peer's state as seen in one timed tag-98 capture.
#[derive(Debug, Clone)]
pub struct PeerObs {
    /// Capture time (unix seconds, runner-stamped at the read).
    pub unix: f64,
    pub presence: String,
    pub gone_reason: Option<String>,
    pub last_transition_at: Option<String>,
}

/// Project a timed sample series onto one peer (samples where the peer row
/// is missing are skipped — a mesh-off blip mid-poll, never fatal).
pub fn peer_observations(samples: &[(f64, Value)], device_uuid: &str) -> Vec<PeerObs> {
    samples
        .iter()
        .filter_map(|(unix, status)| {
            let p = status_peer(status, device_uuid)?;
            Some(PeerObs {
                unix: *unix,
                presence: p["presence"].as_str().unwrap_or_default().to_string(),
                gone_reason: p["gone_reason"].as_str().map(str::to_string),
                last_transition_at: p["last_transition_at"].as_str().map(str::to_string),
            })
        })
        .collect()
}

/// The offline arm's falsifiable shape, folded from one peer's observation
/// series across a kill (or clean-stop) window.
#[derive(Debug, Default)]
pub struct OfflineFold {
    /// Capture time of the first `degraded` observation.
    pub first_degraded: Option<f64>,
    /// Capture time of the first `gone` observation.
    pub first_gone: Option<f64>,
    /// The `gone_reason` at that first `gone` observation.
    pub gone_reason: Option<String>,
    /// The DISTINCT `last_transition_at` values seen, observation order,
    /// parsed to unix seconds (unparseable values recorded as absent).
    pub transitions: Vec<f64>,
    /// The demo's "advancing last-transition time": ≥2 distinct transition
    /// timestamps, strictly increasing.
    pub transitions_advanced: bool,
}

/// Fold one peer's observations into the offline arm's shape.
pub fn fold_offline(obs: &[PeerObs]) -> OfflineFold {
    let mut out = OfflineFold::default();
    let mut seen: Vec<String> = Vec::new();
    for o in obs {
        if out.first_degraded.is_none() && o.presence == "degraded" {
            out.first_degraded = Some(o.unix);
        }
        if out.first_gone.is_none() && o.presence == "gone" {
            out.first_gone = Some(o.unix);
            out.gone_reason = o.gone_reason.clone();
        }
        if let Some(t) = &o.last_transition_at
            && !seen.contains(t)
        {
            seen.push(t.clone());
            if let Some(unix) = parse_ts(t) {
                out.transitions.push(unix);
            }
        }
    }
    out.transitions_advanced =
        out.transitions.len() >= 2 && out.transitions.windows(2).all(|w| w[0] < w[1]);
    out
}

// ----------------------------------------------- the tag-98 schema pin ----

/// The reviewed tag-98 response surface (byzantion/6.1, ADR 0021): message →
/// field names, wire order. The zdr arm's "no fetcher-identifying field"
/// claim is anchored HERE — this pin was reviewed to carry nothing about the
/// caller (`MeshMemberProto.user_id` is the MEMBER's cert binding, snapshot
/// data, not the fetcher; `MeshCoordinatorConnProto` is the seat-as-CLIENT
/// view — the served-clients roster is deliberately absent, the ADR 0020 ZDR
/// posture). The runner re-parses the live proto and asserts equality, so an
/// unreviewed field addition FAILS the arm rather than sliding through.
///
/// Re-pinned at gortyn/1.1 for the additions reviewed in their own phases
/// (the suite had a compile gap, so the drift test first fired late):
/// `MeshRelayEffectiveProto` gained `gated`/`gate_reason`/`tier`/
/// `tier_expiry` and `MeshRelaysProto` gained `bootstrap` with the new
/// `MeshRelayBootstrapProto` (byzantion/10 + 10.5a, ADR 0028 — entitlement
/// posture + bootstrap-window rows). Still nothing about the fetcher:
/// `gate_reason` is the relay's own UNTRUSTED refusal text about the SEAT,
/// bounded and classified at display.
///
/// Re-pinned again at gortyn/1.1 Chunk E: `QueryMeshStatusResponse` gained
/// `local_capability_pubkey` at 5d9979f (key-binding confirmation words —
/// the SEAT'S OWN capability key, so the app can render the seat-side words
/// for the rotation-approval comparison). Still nothing about the fetcher:
/// tag 98 is a local read and the field describes the answering seat itself.
///
/// Re-pinned at the gortyn/2.4 close: `QueryMeshStatusResponse` gained
/// `bound_addrs` at 90b58b1 (gortyn/2.2 C5 — the transport's bound sockets,
/// so the loopback-exposure scan can read where THIS seat listens). Again a
/// local read describing the answering seat; nothing about the fetcher. The
/// drift test had been red since that commit: the spike is outside the main
/// gate, and nothing built it until this close.
///
/// Re-pinned at gortyn/phase-6 (2026-10-05): `QueryMeshStatusResponse`
/// gained `last_host_resume` and its flat `HostResumeProto` at 491cb3bc
/// (#405 — when this seat's HOST last woke from sleep, and for how long, so
/// a burst of peers going `gone` right after it reads as the seat's own
/// sleep). A local, RAM-only read describing the answering seat; nothing
/// about the fetcher. Red since that commit for the same reason: CI only
/// `cargo check`s the spike (`docs/future/0204`).
///
/// Re-pinned for owed release-readiness/t9/99 (2026-12-30):
/// `MeshCoordinatorConnProto` gained `has_installed_list`, whether that
/// coordinator holds the member list installed here, by its own answer to this
/// seat's last poll. Still the seat-as-CLIENT view; nothing about the fetcher.
pub fn expected_mesh_status_fields() -> BTreeMap<&'static str, Vec<&'static str>> {
    BTreeMap::from([
        (
            "QueryMeshStatusResponse",
            vec![
                "enabled",
                "device_uuid",
                "endpoint_id",
                "installed_epoch",
                "members",
                "relays",
                "peers",
                "coordinator",
                "local_capability_pubkey",
                "bound_addrs",
                "last_host_resume",
            ],
        ),
        ("HostResumeProto", vec!["resumed_at", "slept_secs"]),
        (
            "MeshMemberProto",
            vec![
                "device_uuid",
                "endpoint_id",
                "capability_pubkey",
                "user_id",
                "not_after",
            ],
        ),
        (
            "MeshRelayAuthorizedProto",
            vec!["name", "url", "roles", "region"],
        ),
        (
            "MeshRelayEffectiveProto",
            vec!["name", "url", "gated", "gate_reason", "tier", "tier_expiry"],
        ),
        (
            "MeshRelayBootstrapProto",
            vec!["url", "gated", "gate_reason", "tier", "tier_expiry"],
        ),
        (
            "MeshRelaysProto",
            vec![
                "authorized",
                "selection_present",
                "selection",
                "effective",
                "bootstrap_active",
                "staged_rebind",
                "bootstrap",
            ],
        ),
        (
            "MeshPeerProto",
            vec![
                "device_uuid",
                "endpoint_id",
                "presence",
                "gone_reason",
                "last_transition_at",
                "rtt_ms",
                "path_kind",
                "relay_url",
                "advertises_inference",
            ],
        ),
        (
            "MeshCoordinatorConnProto",
            vec!["endpoint_id", "origin", "connected", "has_installed_list"],
        ),
        (
            "MeshCoordinatorProto",
            vec!["serving", "served_epoch", "connections"],
        ),
    ])
}

/// Parse one FLAT `message <name> { … }` block's field names out of proto
/// source (the tag-98 messages nest nothing, so the first `}` closes).
pub fn proto_message_fields(src: &str, message: &str) -> Option<Vec<String>> {
    let start = src.find(&format!("message {message} {{"))?;
    let body = &src[start..];
    let open = body.find('{')?;
    let close = open + body[open..].find('}')?;
    let mut fields = Vec::new();
    for line in body[open + 1..close].lines() {
        let line = line.split("//").next().unwrap_or("").trim();
        let Some((decl, _)) = line.split_once('=') else {
            continue;
        };
        if let Some(name) = decl.split_whitespace().next_back() {
            fields.push(name.to_string());
        }
    }
    Some(fields)
}

/// The schema check: parse every pinned message out of the live proto and
/// report the mismatches (empty = the wire surface is exactly the reviewed
/// pin).
pub fn mesh_status_schema_mismatches(proto_src: &str) -> Vec<String> {
    let mut mismatches = Vec::new();
    for (message, expected) in expected_mesh_status_fields() {
        match proto_message_fields(proto_src, message) {
            None => mismatches.push(format!("{message}: message block not found")),
            Some(actual) => {
                if actual != expected {
                    mismatches.push(format!(
                        "{message}: fields {actual:?} != pinned {expected:?}"
                    ));
                }
            }
        }
    }
    mismatches
}

// ------------------------------------------------------------- tests ----

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn status_fixture() -> Value {
        json!({
            "enabled": true,
            "device_uuid": "mac",
            "installed_epoch": 11,
            "members": [
                {"device_uuid": "odin"}, {"device_uuid": "mac"}, {"device_uuid": "pub"},
                {"device_uuid": "frigg"}, {"device_uuid": "agora"},
            ],
            "relays": {
                "authorized": [{"name": "fsn1", "url": "https://fsn1.relay.proxenos.systems"}],
                "selection": null,
                "effective": [{"name": "fsn1", "url": "https://fsn1.relay.proxenos.systems"}],
                "bootstrap_active": false,
                "staged_rebind": false,
            },
            "peers": [
                {"device_uuid": "odin", "presence": "up", "gone_reason": null,
                 "last_transition_at": "2026-07-11T10:00:00Z", "path_kind": "direct", "relay_url": null},
                {"device_uuid": "frigg", "presence": "up", "gone_reason": null,
                 "last_transition_at": "2026-07-11T10:00:05Z", "path_kind": "relay",
                 "relay_url": "https://fsn1.relay.proxenos.systems"},
            ],
        })
    }

    #[test]
    fn relays_for_maps_the_three_epochs() {
        assert_eq!(relays_for(11), Some(&[FSN1][..]));
        assert_eq!(relays_for(12), Some(&[FSN1, PAPER][..]));
        assert_eq!(relays_for(13), Some(&[FSN1][..]));
        assert_eq!(relays_for(10), None);
    }

    #[test]
    fn selection_lines_split_exactly() {
        let cfg = "[mesh]\nrelay_selection = [\"fsn1\"]\nkeepalive_interval_secs = 2\n";
        let split = split_relay_selection(cfg);
        assert_eq!(split.selection_lines, vec!["relay_selection = [\"fsn1\"]"]);
        assert_eq!(split.rest, "[mesh]\nkeepalive_interval_secs = 2");
        // Indented + no-space forms match; a prefixed OTHER key does not.
        assert!(is_selection_line("  relay_selection=[]"));
        assert!(!is_selection_line("relay_selection_extra = 1"));
        assert!(!is_selection_line("# relay_selection = []"));
    }

    #[test]
    fn only_selection_differs_is_the_byte_diff_claim() {
        let base = "[mesh]\nsnapshot_poll_secs = 60\n";
        let narrowed = "[mesh]\nsnapshot_poll_secs = 60\nrelay_selection = []\n";
        let other_key = "[mesh]\nsnapshot_poll_secs = 5\n";
        assert!(only_selection_differs(base, base));
        assert!(only_selection_differs(base, narrowed));
        assert!(only_selection_differs(narrowed, base));
        assert!(!only_selection_differs(base, other_key));
    }

    #[test]
    fn status_extractors_read_the_wire_shape() {
        let s = status_fixture();
        assert_eq!(status_relay_names(&s, "authorized"), vec!["fsn1"]);
        assert_eq!(status_relay_names(&s, "effective"), vec!["fsn1"]);
        assert_eq!(status_selection(&s), None);
        assert_eq!(
            status_member_uuids(&s),
            vec!["agora", "frigg", "mac", "odin", "pub"]
        );
        let frigg = status_peer(&s, "frigg").expect("frigg row");
        assert_eq!(frigg["path_kind"], "relay");
        assert!(status_peer(&s, "loki").is_none());

        let mut opted = status_fixture();
        opted["relays"]["selection"] = json!([]);
        assert_eq!(status_selection(&opted), Some(vec![]));
    }

    #[test]
    fn offline_fold_finds_the_demo_shape() {
        let mk = |presence: &str, reason: Option<&str>, transition: &str| {
            json!({"peers": [{"device_uuid": "frigg", "presence": presence,
                "gone_reason": reason, "last_transition_at": transition}]})
        };
        let samples = vec![
            (100.0, mk("up", None, "2026-07-11T10:00:00Z")),
            (102.0, mk("degraded", None, "2026-07-11T10:01:40Z")),
            (104.0, mk("degraded", None, "2026-07-11T10:01:40Z")),
            (
                106.0,
                mk("gone", Some("keepalive_timeout"), "2026-07-11T10:01:44Z"),
            ),
        ];
        let fold = fold_offline(&peer_observations(&samples, "frigg"));
        assert_eq!(fold.first_degraded, Some(102.0));
        assert_eq!(fold.first_gone, Some(106.0));
        assert_eq!(fold.gone_reason.as_deref(), Some("keepalive_timeout"));
        assert_eq!(fold.transitions.len(), 3);
        assert!(fold.transitions_advanced);

        // A frozen last-transition is NOT the advancing demo.
        let frozen = vec![
            (100.0, mk("degraded", None, "2026-07-11T10:01:40Z")),
            (
                102.0,
                mk("gone", Some("keepalive_timeout"), "2026-07-11T10:01:40Z"),
            ),
        ];
        let fold = fold_offline(&peer_observations(&frozen, "frigg"));
        assert!(!fold.transitions_advanced);

        // The clean-stop leg's immediate variant.
        let clean = vec![
            (200.0, mk("up", None, "2026-07-11T10:05:00Z")),
            (
                202.0,
                mk(
                    "gone",
                    Some("peer_closed(code=0, reason=\"bye\")"),
                    "2026-07-11T10:05:01Z",
                ),
            ),
        ];
        let fold = fold_offline(&peer_observations(&clean, "frigg"));
        assert!(
            fold.gone_reason
                .as_deref()
                .unwrap()
                .starts_with("peer_closed")
        );
    }

    #[test]
    fn proto_field_parse_reads_flat_messages() {
        let src = "\
// a comment\n\
message Empty {}\n\
message Two {\n  string a = 1; // trailing\n  repeated bytes b_x = 2;\n}\n";
        assert_eq!(proto_message_fields(src, "Empty"), Some(vec![]));
        assert_eq!(
            proto_message_fields(src, "Two"),
            Some(vec!["a".to_string(), "b_x".to_string()])
        );
        assert_eq!(proto_message_fields(src, "Missing"), None);
    }

    #[test]
    fn live_proto_matches_the_reviewed_pin() {
        let src = std::fs::read_to_string(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../proto/ipc.proto"
        ))
        .expect("read the platform proto");
        let mismatches = mesh_status_schema_mismatches(&src);
        assert!(
            mismatches.is_empty(),
            "tag-98 schema drifted: {mismatches:?}"
        );
    }
}
