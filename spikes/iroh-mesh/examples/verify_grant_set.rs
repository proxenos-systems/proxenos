// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! Verify a `GrantSet` artifact OFFLINE against a pinned root — the same
//! `verify_grant_set` edge every seat's install poller runs. The
//! grant-ceremony runbook's artifact check: run it on the phone-signed set
//! BEFORE any install, and read every record's semantics back — seq,
//! cadence, scope, and the full field set per grant — so the installed
//! authorization is confirmed from the artifact, never from memory of the
//! approval screen. JSON on stdout; a refusal prints `verified: false`
//! with the error and exits 1.
//!
//! The seat argument is any current member's device_uuid: a fleet-scoped
//! set (the phone's only expressible shape) verifies identically for
//! every member, and a scoped set names its seat.
//!
//!   cargo run --example verify_grant_set -- \
//!       <grant-set.bin> <root-pub.sec1> <seat-device-uuid>

use prost::Message as _;
use proxenos_mesh_cert::{
    GRANT_CLASS_INFERENCE_EGRESS, GRANT_CLASS_SSH_ADMISSION, GRANT_CLASS_SSH_SIGNING, GrantSet,
    verify_grant_set,
};

/// The wire discriminant's human name — the runbook's read-back is a
/// semantic confirmation, so the operator compares strings, not tags.
fn class_name(class: u32) -> String {
    match class {
        GRANT_CLASS_SSH_ADMISSION => "ssh-admission".to_owned(),
        GRANT_CLASS_SSH_SIGNING => "ssh-signing".to_owned(),
        GRANT_CLASS_INFERENCE_EGRESS => "inference-egress".to_owned(),
        other => format!("unknown-class-{other}"),
    }
}

fn main() -> anyhow::Result<()> {
    let mut args = std::env::args().skip(1);
    let (Some(set_path), Some(root_path), Some(seat)) = (args.next(), args.next(), args.next())
    else {
        anyhow::bail!("usage: verify_grant_set <grant-set.bin> <root-pub.sec1> <seat-device-uuid>");
    };
    let bytes = std::fs::read(&set_path)?;
    let root_pub = std::fs::read(&root_path)?;
    let set = GrantSet::decode(bytes.as_slice())
        .map_err(|e| anyhow::anyhow!("grant set does not decode: {e}"))?;
    match verify_grant_set(&set, &root_pub, &seat) {
        Ok(verified) => {
            let records: Vec<serde_json::Value> = verified
                .records()
                .iter()
                .map(|record| {
                    serde_json::json!({
                        "grant_id": record.grant_id(),
                        "subject_user": record.subject_user(),
                        "seat_device_uuid": record.seat_device_uuid(),
                        "class": class_name(record.class()),
                        "not_before_unix": record.not_before_unix(),
                        "expires_at_unix": record.expires_at_unix(),
                        "use_count": record.use_count(),
                        "human_in_loop": record.human_in_loop(),
                    })
                })
                .collect();
            println!(
                "{}",
                serde_json::to_string_pretty(&serde_json::json!({
                    "verified": true,
                    "seq": verified.seq(),
                    "issued_at_unix": verified.issued_at_unix(),
                    "refresh_interval_secs": verified.refresh_interval_secs(),
                    "scope_device_uuid": verified.scope_device_uuid(),
                    "record_count": records.len(),
                    "dropped_unverifiable": verified.dropped_unverifiable(),
                    "dropped_duplicate_ids": verified.dropped_duplicate_ids(),
                    "records": records,
                }))?
            );
            Ok(())
        }
        Err(e) => {
            println!(
                "{}",
                serde_json::to_string_pretty(&serde_json::json!({
                    "verified": false,
                    "error": format!("{e:?}"),
                }))?
            );
            std::process::exit(1);
        }
    }
}
