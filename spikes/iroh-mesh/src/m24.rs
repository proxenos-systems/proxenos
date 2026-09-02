// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC
//! m24 — byzantion/2.4 capstone: the durable-root graduation run — the
//! composition constants and the ceremony-request composer.
//!
//! The `m24` bin's log/journal/relay-event parsing reuses `m22`'s parsers
//! verbatim: the byzantion/2.1 observability contract is unchanged at 2.4
//! (2.3 was Swift/vectors only), so the 2.1-era `known_keys` table IS the
//! current contract — no re-pin needed. What is new here: the six-member
//! composition (frigg replaces deck — operator input 2026-07-05), the
//! epoch-3 omission, and the v1 ceremony-request JSON the 2.3 app consumes
//! (`{"version": 1, "ceremony_id": "<uuid>", "members": [...]}` — the
//! m15-era unversioned shape is REJECTED on-device).

/// The four proxd seats: `mac` (Apple Silicon, home LAN), `odin` + `frigg`
/// (x86_64 Linux, same LAN), `hetz` (Hetzner cx23, public — the m22 box,
/// left up for this run). Composition FIXED at milestone start.
pub const NODES: [&str; 4] = ["mac", "odin", "frigg", "hetz"];

/// Every ceremony-request member: the seats + `agora` (an ORDINARY member —
/// symmetric admission, the join-packet rule) + the publisher `pub` (its own
/// seat identity, never mac's key).
pub const MEMBERS: [&str; 6] = ["mac", "odin", "frigg", "hetz", "agora", "pub"];

/// The member OMITTED from the epoch-3 re-mint (a re-mint without its cert —
/// NOT a revocation list; the revocation ceremony stays a phase non-goal).
/// The disposable cloud seat: omission exercises teardown attribution
/// fleet-wide AND leaves the standing posture LAN-seats + agora.
pub const OMITTED: &str = "hetz";

/// The surviving proxd seats (epoch 3).
pub fn survivors() -> impl Iterator<Item = &'static str> {
    NODES.iter().copied().filter(|n| *n != OMITTED)
}

/// The epoch-3 membership: everyone but the omitted seat.
pub fn epoch3_members() -> impl Iterator<Item = &'static str> {
    MEMBERS.iter().copied().filter(|n| *n != OMITTED)
}

/// An RFC 4122 version-4 UUID over caller-supplied random bytes (the fresh
/// `ceremony_id`; rand_core is already a spike dep — no uuid crate).
pub fn uuid_v4(mut bytes: [u8; 16]) -> String {
    bytes[6] = (bytes[6] & 0x0f) | 0x40;
    bytes[8] = (bytes[8] & 0x3f) | 0x80;
    let h = crate::snapshot::hex_encode(&bytes);
    format!(
        "{}-{}-{}-{}-{}",
        &h[0..8],
        &h[8..12],
        &h[12..16],
        &h[16..20],
        &h[20..32]
    )
}

/// The v1 ceremony-request JSON (the 2.3 app contract): full desired
/// membership + a fresh `ceremony_id` (replay identity, nothing more) —
/// never an epoch, never prior-snapshot context (the signer owns epoch
/// monotonicity against its own baseline).
pub fn ceremony_request(ceremony_id: &str, members: &[(String, String)]) -> serde_json::Value {
    serde_json::json!({
        "version": 1,
        "ceremony_id": ceremony_id,
        "members": members
            .iter()
            .map(|(name, endpoint_id)| serde_json::json!({
                "name": name,
                "endpoint_id": endpoint_id,
            }))
            .collect::<Vec<_>>(),
    })
}

/// Parse a `k=v`-styled mark note (`phone=9ed0… mac=9ed0…`) — the operator-leg
/// fingerprint evidence format. Absent key → `""`.
pub fn note_field<'a>(note: &'a str, key: &str) -> &'a str {
    note.split_whitespace()
        .find_map(|tok| {
            let (k, v) = tok.split_once('=')?;
            (k == key).then_some(v)
        })
        .unwrap_or("")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn composition_constants_are_the_spec() {
        assert_eq!(NODES.len(), 4);
        assert_eq!(MEMBERS.len(), 6);
        assert!(NODES.iter().all(|n| MEMBERS.contains(n)));
        assert!(MEMBERS.contains(&"agora") && MEMBERS.contains(&"pub"));
        assert!(NODES.contains(&OMITTED));
        assert_eq!(survivors().count(), 3);
        assert!(survivors().all(|n| n != OMITTED));
        assert_eq!(epoch3_members().count(), 5);
        assert!(epoch3_members().all(|n| n != OMITTED));
        // agora + pub survive the omission (agora must admit the fleet;
        // pub must publish epoch 3).
        assert!(epoch3_members().any(|n| n == "agora"));
        assert!(epoch3_members().any(|n| n == "pub"));
    }

    #[test]
    fn uuid_v4_sets_version_and_variant() {
        let id = uuid_v4([0u8; 16]);
        assert_eq!(id.len(), 36);
        assert_eq!(
            id.split('-').map(str::len).collect::<Vec<_>>(),
            [8, 4, 4, 4, 12]
        );
        // Version nibble = 4, variant high bits = 10.
        assert_eq!(&id[14..15], "4");
        assert!(matches!(&id[19..20], "8" | "9" | "a" | "b"));

        let id = uuid_v4([0xff; 16]);
        assert_eq!(&id[14..15], "4");
        assert!(matches!(&id[19..20], "8" | "9" | "a" | "b"));
    }

    #[test]
    fn ceremony_request_is_the_v1_app_contract() {
        let members = vec![
            ("mac".to_string(), "aa".repeat(32)),
            ("agora".to_string(), "bb".repeat(32)),
        ];
        let req = ceremony_request("f4b2e9c0-0000-4000-8000-000000000000", &members);
        assert_eq!(req["version"], 1);
        assert_eq!(req["ceremony_id"], "f4b2e9c0-0000-4000-8000-000000000000");
        assert_eq!(req["members"].as_array().unwrap().len(), 2);
        assert_eq!(req["members"][0]["name"], "mac");
        assert_eq!(req["members"][0]["endpoint_id"], "aa".repeat(32));
        // Exactly the three top-level keys — no epoch, no prior context.
        assert_eq!(req.as_object().unwrap().len(), 3);
    }

    #[test]
    fn note_field_reads_kv_notes() {
        let note = "phone=9ed016bec53df028 mac=9ed016bec53df028";
        assert_eq!(note_field(note, "phone"), "9ed016bec53df028");
        assert_eq!(note_field(note, "mac"), "9ed016bec53df028");
        assert_eq!(note_field(note, "absent"), "");
    }
}
