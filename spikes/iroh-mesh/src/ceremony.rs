//! The v3 ceremony-request composer (byzantion/5.2) — the Proxenos Root app
//! contract as of its v3-ONLY decode: `capability_pubkey` REQUIRED per
//! member (the v2 rule, kept) and the `relays` key REQUIRED, may be empty
//! (LAN-only is explicit, never an omission accident — the v2
//! capability-key lesson applied again). m24's v1 composer stays in
//! `m24.rs` as the closed milestone's record; the v2 shape lives only in
//! this module's version test now — a v1/v2 file no longer imports
//! on-device (`unsupportedVersion`, naming version 3 — the version guard
//! doing its designed job).

/// The v3 ceremony-request JSON: full desired membership — each member
/// carrying `name` + `endpoint_id` + `capability_pubkey` (32-byte hex,
/// distinct from the endpoint id; the phone pre-validates what mint
/// enforces) — PLUS the full authorized-relay ceiling (`(name, url,
/// region)`; `region: None` omits the key — the phone treats absent and
/// empty alike as unspecified), plus a fresh `ceremony_id` (replay
/// identity, nothing more). Never an epoch, never prior-snapshot context:
/// the signer owns epoch monotonicity against its own baseline.
pub fn ceremony_request_v3(
    ceremony_id: &str,
    members: &[(String, String, String)],
    relays: &[(String, String, Option<String>)],
) -> serde_json::Value {
    serde_json::json!({
        "version": 3,
        "ceremony_id": ceremony_id,
        "members": members
            .iter()
            .map(|(name, endpoint_id, capability_pubkey)| serde_json::json!({
                "name": name,
                "endpoint_id": endpoint_id,
                "capability_pubkey": capability_pubkey,
            }))
            .collect::<Vec<_>>(),
        "relays": relays
            .iter()
            .map(|(name, url, region)| match region {
                Some(region) => serde_json::json!({
                    "name": name,
                    "url": url,
                    "region": region,
                }),
                None => serde_json::json!({
                    "name": name,
                    "url": url,
                }),
            })
            .collect::<Vec<_>>(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ceremony_request_is_the_v3_app_contract() {
        let members = vec![
            ("mac".to_string(), "aa".repeat(32), "c1".repeat(32)),
            ("stray".to_string(), "bb".repeat(32), "c2".repeat(32)),
        ];
        let relays = vec![
            (
                "fsn1".to_string(),
                "https://fsn1.relay.proxenos.systems".to_string(),
                Some("eu-fsn1".to_string()),
            ),
            (
                "hel1".to_string(),
                "https://hel1.relay.proxenos.systems".to_string(),
                None,
            ),
        ];
        let req = ceremony_request_v3("f4b2e9c0-0000-4000-8000-000000000000", &members, &relays);
        assert_eq!(req["version"], 3);
        assert_eq!(req["ceremony_id"], "f4b2e9c0-0000-4000-8000-000000000000");
        assert_eq!(req["members"].as_array().unwrap().len(), 2);
        assert_eq!(req["members"][0]["name"], "mac");
        assert_eq!(req["members"][0]["endpoint_id"], "aa".repeat(32));
        assert_eq!(req["members"][0]["capability_pubkey"], "c1".repeat(32));
        assert_eq!(req["relays"].as_array().unwrap().len(), 2);
        assert_eq!(req["relays"][0]["name"], "fsn1");
        assert_eq!(
            req["relays"][0]["url"],
            "https://fsn1.relay.proxenos.systems"
        );
        assert_eq!(req["relays"][0]["region"], "eu-fsn1");
        // The region key is OMITTED when unspecified, and the relay object
        // carries exactly its present keys.
        assert_eq!(req["relays"][1].as_object().unwrap().len(), 2);
        // Exactly the four top-level keys — no epoch, no prior context —
        // and exactly the three member keys.
        assert_eq!(req.as_object().unwrap().len(), 4);
        assert_eq!(req["members"][1].as_object().unwrap().len(), 3);
    }

    #[test]
    fn the_empty_relay_set_is_emitted_explicitly() {
        // LAN-only is a PRESENT-and-empty key, never an absent one — the
        // stale-composer refusal on-device keys on the key's absence.
        let members = vec![("mac".to_string(), "aa".repeat(32), "c1".repeat(32))];
        let req = ceremony_request_v3("id-1", &members, &[]);
        assert_eq!(req["version"], 3);
        assert!(req["relays"].as_array().unwrap().is_empty());
        assert_eq!(req.as_object().unwrap().len(), 4);
    }
}
