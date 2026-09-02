// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC
//! Regenerate the composer-parity fixtures from the REFERENCE
//! implementation (`ceremony::ceremony_request_v5` — gortyn/1.1 Chunk E:
//! the grant block on ADR 0030's v4 rail). The app core's composer
//! (`app/src-tauri/src/ceremony.rs`) pins BYTE-identical output against
//! these files in its tests; the app never imports spike code, so this
//! example is the one bridge — run it whenever a fixture input changes:
//!
//!   cd spikes/iroh-mesh && cargo run --example gen_ceremony_fixtures
//!
//! Inputs are pinned in lockstep with the app tests' `fixture_status`
//! (five fleet-shaped members, synthetic hex keys, `installed_epoch` 11,
//! the spike test's fixed ceremony id). Bytes are
//! `serde_json::to_vec_pretty`, exactly as the compose CLI (`mesh_root.rs`)
//! writes a real request. Every fixture carries `grants: {"op":"none"}` —
//! the ONLY grant block the app can express (its composer stays
//! ceiling-only and grants-free; the spike CLI is the grant composer
//! seat). The four ceiling cases emit the app's ceiling-only shape (all
//! `existing`, empty `new`); `transition.json` pins the one-time flag-day
//! shape (all `new`, petnames = the retiring names — what
//! `compose-request --transition` emits, which also composes only with
//! `--grants-none`).
//!
//! Member UUIDs are SYNTHETIC patterned literals whose tails spell the old
//! mnemonic names in ASCII hex — committed test constants, never how real
//! allocation works (the phone's CSPRNG mints real identities; ADR 0030
//! decisions 2–3).

use iroh_mesh_spike::ceremony::ceremony_request_v5;
use iroh_mesh_spike::grants::GrantsBlock;

const FIXTURE_ID: &str = "f4b2e9c0-0000-4000-8000-000000000000";
const FIXTURE_EPOCH: u64 = 11;
const FSN1: &str = "https://fsn1.relay.proxenos.systems";
const HEL1: &str = "https://hel1.relay.proxenos.systems";

/// `(old mnemonic, canonical uuid, endpoint hex pair, capability hex pair)`
/// — the tail of each uuid is the mnemonic in ASCII hex.
const MEMBERS: [(&str, &str, &str, &str); 5] = [
    ("mac", "00000000-0000-4000-8000-0000006d6163", "aa", "c1"),
    ("odin", "00000000-0000-4000-8000-00006f64696e", "bb", "c2"),
    ("frigg", "00000000-0000-4000-8000-006672696767", "cc", "c3"),
    ("agora", "00000000-0000-4000-8000-0061676f7261", "dd", "c4"),
    ("pub", "00000000-0000-4000-8000-000000707562", "ee", "c5"),
];

fn main() {
    let existing: Vec<(String, String, String)> = MEMBERS
        .into_iter()
        .map(|(_, uuid, ep, cap)| (uuid.to_string(), ep.repeat(32), cap.repeat(32)))
        .collect();
    let transition_new: Vec<(String, String, Option<String>)> = MEMBERS
        .into_iter()
        .map(|(name, _, ep, cap)| (ep.repeat(32), cap.repeat(32), Some(name.to_string())))
        .collect();

    let relay = |name: &str, url: &str, region: Option<&str>| {
        (
            name.to_string(),
            url.to_string(),
            region.map(str::to_string),
        )
    };

    let ceiling_cases = vec![
        ("fsn1-only.json", vec![relay("fsn1", FSN1, Some("eu-fsn1"))]),
        (
            "fsn1-plus-hel1.json",
            vec![
                relay("fsn1", FSN1, Some("eu-fsn1")),
                relay("hel1", HEL1, Some("eu-hel1")),
            ],
        ),
        ("lan-only.json", vec![]),
        (
            "region-retag.json",
            vec![
                relay("fsn1", FSN1, Some("eu-central")),
                relay("hel1", HEL1, None),
            ],
        ),
    ];

    let out_dir = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../app/src-tauri/tests/fixtures/ceremony"
    );
    std::fs::create_dir_all(out_dir).expect("create fixture dir");
    for (file, relays) in ceiling_cases {
        let request = ceremony_request_v5(
            FIXTURE_ID,
            &existing,
            &GrantsBlock::None,
            FIXTURE_EPOCH,
            &[],
            &relays,
        );
        let bytes = serde_json::to_vec_pretty(&request).expect("serialize");
        let path = format!("{out_dir}/{file}");
        std::fs::write(&path, bytes).expect("write fixture");
        println!("wrote {path}");
    }

    let transition = ceremony_request_v5(
        FIXTURE_ID,
        &[],
        &GrantsBlock::None,
        FIXTURE_EPOCH,
        &transition_new,
        &[relay("fsn1", FSN1, Some("eu-fsn1"))],
    );
    let bytes = serde_json::to_vec_pretty(&transition).expect("serialize");
    let path = format!("{out_dir}/transition.json");
    std::fs::write(&path, bytes).expect("write fixture");
    println!("wrote {path}");
}
