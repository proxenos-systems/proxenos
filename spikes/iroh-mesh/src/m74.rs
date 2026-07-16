// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! m74 — byzantion/7.4 capstone: **Mjolnir joins the fleet** — the composition
//! constants and the pure folds the aggregator computes criteria from.
//!
//! The `m74` bin reuses m14's timestamp helpers, m24's phase/marks discipline,
//! m55's v3 ceremony verify (the epoch-14 export is an ordinary v3 ceremony —
//! the durable five plus the ONE member-add row), m65's tag-98 status folds,
//! and m44's chain readers (`route.decided` + the `mesh.*` payloads). What is
//! new here versus m65:
//!
//! - **The join composition**: `MEMBERS` grows to six (`mjolnir` — the first
//!   Windows seat); the ceiling stays fsn1-only (no relay change this run).
//! - **The Windows-collection folds**: evidence collected off Mjolnir crosses
//!   PowerShell/ssh transports that can CRLF-mangle text — `normalize_crlf`
//!   runs before any parse (the daemon's own log file is LF; the transport is
//!   the risk).
//! - **The custody folds**: the 7.3 keyfile enforcement is proven IN the load
//!   path — `doctor_ok`/`mesh_started_production` gate the clean rehearsal
//!   boot, `custody_refusal` matches the exact `InsecurePermissions` display
//!   text (`keyfile.rs` — the Windows arm names the offending principal) in
//!   the refused boot's log.
//! - **The a2a read fold**: the m34 tag-96 shape (origin-tagged, every entry
//!   tagged) as a reusable predicate — m74 reads it in BOTH directions.
//!
//! 7.4 lands NO product code — this module is spike-workspace evidence
//! machinery over the shipped byzantion wire (a2a/1, inference/1, tags
//! 96/97/98) plus the 7.1–7.3 Windows substrate. Every fold below is a pure
//! predicate so the aggregator decodes once and the criterion logic stays
//! unit-testable offline.

use serde_json::Value;

use crate::m14::strip_ansi;

pub use crate::m34::M15_FINGERPRINT;
pub use crate::m55::{FSN1, PRESENTER, SECOND, SERVING};
pub use crate::m65::{status_member_uuids, status_peer, status_relay_names};

/// The m65 end state this run starts from: epoch 13, the durable five,
/// fsn1-only ceiling, phone `last_signed = 13`. RE-VERIFIED live at prep —
/// the constant is the expectation, the run's reads are the evidence.
pub const BASELINE_EPOCH: u64 = 13;

/// The ONE ceremony this run signs: the mjolnir member-add, baseline + 1.
pub const JOIN_EPOCH: u64 = 14;

/// The joining seat — the native-Windows box (v1.0/phase-12 substrate +
/// the byzantion/7.1–7.3 mesh/custody work). Cert `device_uuid` = the member
/// name, the standing convention.
pub const JOINER: &str = "mjolnir";

/// Membership AFTER the join: the durable five plus mjolnir, in the standing
/// compose order (the app order, joiner appended).
pub const MEMBERS: [&str; 6] = ["mac", "odin", "frigg", "agora", "pub", "mjolnir"];

/// Seats running a daemon THIS run: mac (the orchestrating consumer seat),
/// odin (the arm-(a) serving seat), mjolnir (the seat under proof — BOTH
/// directions). frigg stays offline (a member, not needed by any arm);
/// agora/pub never run a daemon.
pub const NODES: [&str; 3] = ["mac", "odin", "mjolnir"];

/// The authorized-relay ceiling per m74 epoch (`(name, url, region)` rows,
/// request order). The ceiling is UNCHANGED this run — fsn1-only at both the
/// baseline and the join epoch. `None` for a non-m74 epoch.
pub fn relays_for(epoch: u64) -> Option<&'static [(&'static str, &'static str, &'static str)]> {
    match epoch {
        BASELINE_EPOCH | JOIN_EPOCH => Some(&[FSN1]),
        _ => None,
    }
}

// -------------------------------------------- the Windows-collection fold ----

/// Strip carriage returns (the CRLF trap): Mjolnir evidence crosses
/// PowerShell/ssh transports that can rewrite line endings even though the
/// daemon writes LF. Run before ANY parse of Windows-collected text.
pub fn normalize_crlf(s: &str) -> String {
    s.replace('\r', "")
}

// ----------------------------------------------------- the custody folds ----

/// The 7.2 doctor's success line — the doctor-enabled boot's evidence
/// (`run_backend_doctor` logs per-backend probe results; `keyring` is the
/// real Credential Manager store on Windows). ANSI-stripped per line: the
/// seat log carries color codes BETWEEN key and value even under cmd-style
/// redirection (the run-surfaced find — the m22 parser strips too).
pub fn doctor_ok(log: &str) -> bool {
    log.lines()
        .any(|l| strip_ansi(l).contains("backend doctor probe ok"))
}

/// A `mesh_started` line naming `Production` — the seat's mesh supervisor is
/// up under the fail-closed default policy. ANSI-stripped per line.
pub fn mesh_started_production(log: &str) -> bool {
    log.lines().any(|l| {
        let s = strip_ansi(l);
        s.contains("mesh_started") && s.contains("policy=Production")
    })
}

/// The 7.3 Windows custody refusal, verbatim from `KeyfileError::
/// InsecurePermissions`'s windows `#[error]` text — a loosened key file must
/// abort the boot with this line (the enforcement is IN the load path). The
/// caller additionally pins the offending principal's SID in the detail.
/// ANSI-stripped per line.
pub fn custody_refusal(log: &str) -> bool {
    log.lines()
        .any(|l| strip_ansi(l).contains("beyond owner/SYSTEM/Administrators; refusing"))
}

// ---------------------------------------------------- the a2a read fold ----

/// The tag-96 read shape (the m34 criterion, reusable): the response is
/// origin-tagged with the expected serving peer, carries at least one entry,
/// and EVERY entry repeats the origin tag. Returns the entry count for the
/// detail record.
pub fn a2a_read_ok(read: &Value, origin: &str) -> (bool, usize) {
    let origin_ok = read["origin_device_uuid"].as_str() == Some(origin);
    let entries = read["entries"].as_array().cloned().unwrap_or_default();
    let tagged = !entries.is_empty()
        && entries
            .iter()
            .all(|e| e["origin_device_uuid"].as_str() == Some(origin));
    (origin_ok && tagged, entries.len())
}

// ------------------------------------------------- the fleet-view folds ----

/// One peer's pools are present (non-empty) in a tag-97 fleet view — the
/// m44 `peer_present` shape.
pub fn fleet_view_peer_pools(view: &Value, device_uuid: &str) -> bool {
    view["peers"].as_array().into_iter().flatten().any(|p| {
        p["device_uuid"].as_str() == Some(device_uuid)
            && p["pools"].as_array().is_some_and(|a| !a.is_empty())
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn relays_for_maps_both_epochs_fsn1_only() {
        assert_eq!(relays_for(13), Some(&[FSN1][..]));
        assert_eq!(relays_for(14), Some(&[FSN1][..]));
        assert_eq!(relays_for(12), None);
        assert_eq!(relays_for(15), None);
    }

    #[test]
    fn members_are_the_durable_five_plus_mjolnir() {
        assert_eq!(MEMBERS.len(), 6);
        assert_eq!(MEMBERS[5], JOINER);
        let five: std::collections::BTreeSet<&str> = crate::m55::MEMBERS.into_iter().collect();
        let six: std::collections::BTreeSet<&str> = MEMBERS.into_iter().collect();
        assert!(six.is_superset(&five));
        assert_eq!(JOIN_EPOCH, BASELINE_EPOCH + 1);
    }

    #[test]
    fn normalize_crlf_strips_only_carriage_returns() {
        assert_eq!(normalize_crlf("a\r\nb\r\n"), "a\nb\n");
        assert_eq!(normalize_crlf("a\nb"), "a\nb");
        assert_eq!(normalize_crlf("{\"k\":\"v\"}\r"), "{\"k\":\"v\"}");
    }

    #[test]
    fn custody_folds_match_the_real_lines() {
        // The doctor line as the daemon logs it (7.2).
        let clean = "2026-07-15T00:00:00Z  INFO proxd: backend doctor probe ok backend_kind=\"keyring\"\n\
                     2026-07-15T00:00:01Z  INFO mesh: mesh_started policy=Production members=6\n";
        assert!(doctor_ok(clean));
        assert!(mesh_started_production(clean));
        assert!(!custody_refusal(clean));

        // The keyfile.rs windows #[error] text, principal rendered NAME (SID).
        let refused = "Error: mesh key at C:\\Users\\dustin\\m74\\state\\mesh\\transport.key \
                       is accessible to Everyone (S-1-1-0) beyond owner/SYSTEM/Administrators; refusing\r\n";
        assert!(custody_refusal(refused));
        assert!(custody_refusal(&normalize_crlf(refused)));
        assert!(!doctor_ok(refused));
        assert!(!mesh_started_production(refused));
    }

    #[test]
    fn mesh_started_requires_production() {
        let dev = "ts INFO mesh: mesh_started policy=AllowDevSoftware members=6\n";
        assert!(!mesh_started_production(dev));
    }

    #[test]
    fn custody_folds_see_through_ansi_colored_logs() {
        // The seat log colors keys/values SEPARATELY, breaking contiguous
        // `key=value` matching — the exact live-run find. Codes between
        // "policy" and "=Production" and inside the doctor line.
        let colored = "\x1b[2m2026-07-16T06:52:06Z\x1b[0m \x1b[32m INFO\x1b[0m \x1b[2mmesh\x1b[0m\x1b[2m:\x1b[0m \
                       mesh_started \x1b[3mpolicy\x1b[0m\x1b[2m=\x1b[0mProduction \x1b[3mepoch\x1b[0m\x1b[2m=\x1b[0m13\n\
                       \x1b[2mts\x1b[0m \x1b[32m INFO\x1b[0m \x1b[2mproxd\x1b[0m\x1b[2m:\x1b[0m backend doctor probe ok \x1b[3mbackend_kind\x1b[0m\x1b[2m=\x1b[0m\"keyring\"\n";
        assert!(mesh_started_production(colored));
        assert!(doctor_ok(colored));
    }

    #[test]
    fn a2a_read_fold_requires_every_entry_tagged() {
        let good = json!({
            "origin_device_uuid": "mjolnir",
            "entries": [
                {"id": "a", "origin_device_uuid": "mjolnir"},
                {"id": "b", "origin_device_uuid": "mjolnir"},
            ],
        });
        assert_eq!(a2a_read_ok(&good, "mjolnir"), (true, 2));
        assert!(!a2a_read_ok(&good, "mac").0);

        let mixed = json!({
            "origin_device_uuid": "mjolnir",
            "entries": [
                {"id": "a", "origin_device_uuid": "mjolnir"},
                {"id": "b", "origin_device_uuid": "odin"},
            ],
        });
        assert!(!a2a_read_ok(&mixed, "mjolnir").0);

        let empty = json!({"origin_device_uuid": "mjolnir", "entries": []});
        assert!(!a2a_read_ok(&empty, "mjolnir").0);
    }

    #[test]
    fn fleet_view_fold_requires_nonempty_pools() {
        let view = json!({
            "peers": [
                {"device_uuid": "mjolnir", "pools": [{"model_variant_id": "qwen/qwen3.5-9b"}]},
                {"device_uuid": "odin", "pools": []},
            ],
        });
        assert!(fleet_view_peer_pools(&view, "mjolnir"));
        assert!(!fleet_view_peer_pools(&view, "odin"));
        assert!(!fleet_view_peer_pools(&view, "mac"));
    }
}
