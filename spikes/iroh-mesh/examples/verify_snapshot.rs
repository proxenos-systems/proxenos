// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC
//! Verify a `SignedSnapshot` artifact OFFLINE against a pinned root — the
//! strict-verifier view (v3-only; v1/v2 refuse loudly by name), the same
//! edge every seat's install gate and the agora boot path run. The
//! gortyn/1.1 B4 runbook's artifact check: run it on the phone-signed
//! transition snapshot BEFORE any live install. Prints the ADMITTED member
//! set (revocation-filtered, invalid certs dropped) — the counterpart to
//! `dump_members`' unfiltered structural view. JSON on stdout; a refusal
//! prints `verified: false` with the error and exits 1.
//!
//!   cargo run --example verify_snapshot -- \
//!       <snapshot.bin> <root-pub.sec1> [production|allow-dev-software]

use prost::Message as _;
use proxenos_mesh_cert::{AuthorizedSet, SignedSnapshot, VerifierPolicy};

fn main() -> anyhow::Result<()> {
    let mut args = std::env::args().skip(1);
    let (Some(snapshot_path), Some(root_path)) = (args.next(), args.next()) else {
        anyhow::bail!(
            "usage: verify_snapshot <snapshot.bin> <root-pub.sec1> \
             [production|allow-dev-software]  (default: production)"
        );
    };
    let (policy, policy_name) = match args.next().as_deref() {
        None | Some("production") => (VerifierPolicy::Production, "production"),
        Some("allow-dev-software") => (VerifierPolicy::AllowDevSoftware, "allow-dev-software"),
        Some(other) => anyhow::bail!("unknown policy {other:?}"),
    };
    let bytes = std::fs::read(&snapshot_path)?;
    let root_pub = std::fs::read(&root_path)?;
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let snapshot = SignedSnapshot::decode(bytes.as_slice())
        .map_err(|e| anyhow::anyhow!("snapshot does not decode: {e}"))?;
    match AuthorizedSet::from_snapshot(&snapshot, &root_pub, now, policy) {
        Ok(set) => {
            let mut admitted: Vec<&str> = set
                .member_ids()
                .filter_map(|id| set.device_uuid_of(id))
                .collect();
            admitted.sort_unstable();
            // Confirmation words beside each admitted uuid (ADR 0030 d4):
            // the seat-side half of the human cross-surface match — compare
            // against the words the phone renders on the same member.
            let rows: Vec<_> = admitted
                .iter()
                .map(|uuid| {
                    serde_json::json!({
                        "device_uuid": uuid,
                        "confirmation_words": proxenos_mesh_cert::confirmation_words(uuid),
                    })
                })
                .collect();
            let out = serde_json::json!({
                "verified": true,
                "policy": policy_name,
                "epoch": set.epoch(),
                "member_count": set.len(),
                "admitted": rows,
            });
            println!("{}", serde_json::to_string_pretty(&out)?);
            Ok(())
        }
        Err(e) => {
            let out = serde_json::json!({
                "verified": false,
                "policy": policy_name,
                "error": e.to_string(),
            });
            println!("{}", serde_json::to_string_pretty(&out)?);
            std::process::exit(1);
        }
    }
}
