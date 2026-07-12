//! Regenerate the byzantion/6.4 composer-parity fixtures from the
//! REFERENCE implementation (`ceremony::ceremony_request_v3` — the
//! composer the phone provably accepts, m55). The app core's composer
//! (`app/src-tauri/src/ceremony.rs`) pins BYTE-identical output against
//! these files in its tests; the app never imports spike code, so this
//! example is the one bridge — run it whenever a fixture input changes:
//!
//!   cd spikes/iroh-mesh && cargo run --example gen_ceremony_fixtures
//!
//! Inputs are pinned in lockstep with the app tests' `fixture_status`
//! (five fleet-shaped members, synthetic hex keys, the spike test's
//! fixed ceremony id). Bytes are `serde_json::to_vec_pretty`, exactly
//! as the compose CLI (`mesh_root.rs`) writes a real request.

use iroh_mesh_spike::ceremony::ceremony_request_v3;

const FIXTURE_ID: &str = "f4b2e9c0-0000-4000-8000-000000000000";
const FSN1: &str = "https://fsn1.relay.proxenos.systems";
const HEL1: &str = "https://hel1.relay.proxenos.systems";

fn main() {
    let members: Vec<(String, String, String)> = [
        ("mac", "aa", "c1"),
        ("odin", "bb", "c2"),
        ("frigg", "cc", "c3"),
        ("agora", "dd", "c4"),
        ("pub", "ee", "c5"),
    ]
    .into_iter()
    .map(|(name, ep, cap)| (name.to_string(), ep.repeat(32), cap.repeat(32)))
    .collect();

    let relay = |name: &str, url: &str, region: Option<&str>| {
        (
            name.to_string(),
            url.to_string(),
            region.map(str::to_string),
        )
    };

    let cases: Vec<(&str, Vec<(String, String, Option<String>)>)> = vec![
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
    for (file, relays) in cases {
        let request = ceremony_request_v3(FIXTURE_ID, &members, &relays);
        let bytes = serde_json::to_vec_pretty(&request).expect("serialize");
        let path = format!("{out_dir}/{file}");
        std::fs::write(&path, bytes).expect("write fixture");
        println!("wrote {path}");
    }
}
