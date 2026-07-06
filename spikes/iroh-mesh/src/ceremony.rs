//! The v2 ceremony-request composer (byzantion/3.3) — the Proxenos Root app
//! contract as of its v2-ONLY decode: `capability_pubkey` REQUIRED per
//! member. m24's v1 composer stays in `m24.rs` as the closed milestone's
//! record; a v1 file no longer imports on-device (`unsupportedVersion`,
//! naming version 2 — the version guard doing its designed job).

/// The v2 ceremony-request JSON: full desired membership — each member
/// carrying `name` + `endpoint_id` + `capability_pubkey` (32-byte hex,
/// distinct from the endpoint id; the phone pre-validates what mint
/// enforces) — plus a fresh `ceremony_id` (replay identity, nothing more).
/// Never an epoch, never prior-snapshot context: the signer owns epoch
/// monotonicity against its own baseline.
pub fn ceremony_request_v2(
    ceremony_id: &str,
    members: &[(String, String, String)],
) -> serde_json::Value {
    serde_json::json!({
        "version": 2,
        "ceremony_id": ceremony_id,
        "members": members
            .iter()
            .map(|(name, endpoint_id, capability_pubkey)| serde_json::json!({
                "name": name,
                "endpoint_id": endpoint_id,
                "capability_pubkey": capability_pubkey,
            }))
            .collect::<Vec<_>>(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ceremony_request_is_the_v2_app_contract() {
        let members = vec![
            ("mac".to_string(), "aa".repeat(32), "c1".repeat(32)),
            ("stray".to_string(), "bb".repeat(32), "c2".repeat(32)),
        ];
        let req = ceremony_request_v2("f4b2e9c0-0000-4000-8000-000000000000", &members);
        assert_eq!(req["version"], 2);
        assert_eq!(req["ceremony_id"], "f4b2e9c0-0000-4000-8000-000000000000");
        assert_eq!(req["members"].as_array().unwrap().len(), 2);
        assert_eq!(req["members"][0]["name"], "mac");
        assert_eq!(req["members"][0]["endpoint_id"], "aa".repeat(32));
        assert_eq!(req["members"][0]["capability_pubkey"], "c1".repeat(32));
        // Exactly the three top-level keys — no epoch, no prior context —
        // and exactly the three member keys.
        assert_eq!(req.as_object().unwrap().len(), 3);
        assert_eq!(req["members"][1].as_object().unwrap().len(), 3);
    }
}
