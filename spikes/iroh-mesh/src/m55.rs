// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! m55 — byzantion/5.5 capstone: the fleet discovers — the composition
//! constants, the V3-AWARE ceremony-export verify, and the 5.x-era log
//! parser.
//!
//! The `m55` bin reuses m14's timestamp/ANSI helpers and m24's phase/marks
//! discipline verbatim. What is new here versus m34/m44:
//!
//! - **The v3 request reader** (`verify_v3_parts` / `V3Request`): the
//!   byzantion/5.2 ceremony world — `relays` REQUIRED, may be empty (a
//!   missing key is a stale-composer hard error, never LAN-only by
//!   accident), the relay rows first-class verify claims, and the snapshot
//!   byte-identity rebuilt over the REQUEST's relay set. `m34::verify_v2_parts`
//!   stays frozen with its closed milestone (its own docs name this reader
//!   as the m55 runner's business).
//! - **The 5.x parser table**: m22's byzantion/2.1 contract table stays
//!   frozen with ITS milestone; this module carries the 5.3-extended set
//!   (`relay_dropped`, `relay_hint_stripped` — the ceiling WARNs with
//!   parsing-stable names, PRD observability rider).
//! - **The rollout composition**: the durable five members every epoch
//!   (no throwaway member this run — the LAN-only arm's pair is a separate
//!   software-root world), the fsn1/hel1 relay ceilings per pass, and the
//!   seat roles the operator ratified pre-run (odin serves the embedded
//!   coordinator, mac derives it, frigg is the laggard + relay vehicle).
//!
//! 5.5 lands NO product code — this module is spike-workspace evidence
//! machinery over the shipped 5.1–5.4 wire (mesh-cert v2, ceremony v3, the
//! seat-side ceiling, the embedded coordinator). Every fold below is a pure
//! predicate so the aggregator decodes once and the criterion logic stays
//! unit-testable offline.
//!
//! gortyn/1.1 later added the **v4 request reader** (`V4Request` /
//! `parse_v4_request`) beside its v3 twin — the read side of ADR 0030's
//! ceremony schema, hosted here because this module owns the reader-side
//! contract; everything above stays the closed capstone's record.

use std::collections::HashMap;

use prost::Message as _;
use proxenos_mesh_cert::{
    AuthorizedSet, CERT_DOMAIN_LABEL_V3, CertPayload, ExternalKeyCustody, KEY_PROVENANCE_SE,
    RELAY_ROLE_RELAY, RelayEntry, SNAPSHOT_DOMAIN_LABEL_V3, SignedSnapshot, SnapshotPayload,
    VerifierPolicy, external_cert_signing_bytes, external_snapshot_signing_bytes, verify_cert,
};
use serde::Deserialize;

use crate::m14::{parse_ts, strip_ansi};
use crate::snapshot::hex_decode32;

pub use crate::m34::M15_FINGERPRINT;

/// The three durable proxd seats this run drives: `mac` (Apple Silicon) ·
/// `odin` + `frigg` (x86_64 Linux, same LAN). No throwaway member this run —
/// the LAN-only arm's co-located pair is its own software-root world and
/// never enters the fleet composition.
pub const NODES: [&str; 3] = ["mac", "odin", "frigg"];

/// The membership of EVERY m55 epoch: the durable five. The capstone's
/// experiments are all relay-set experiments — member rows never churn.
pub const MEMBERS: [&str; 5] = ["mac", "odin", "frigg", "agora", "pub"];

/// The embedded-coordinator serving seat (`serve_coordinator = true` — the
/// ONE config edit of the transparency thesis; operator-ratified pre-run).
pub const SERVING: &str = "odin";

/// The derived second seat: NO static `[[mesh.coordinators]]` entry for
/// [`SERVING`] — it learns the coordinator from the directory `coord` flag.
pub const SECOND: &str = "mac";

/// The laggard (held on v1 for the refusal arm) and later the relay-homing
/// vehicle (UDP-blocked + `relay_selection = ["hel1"]`, restored after the
/// de-authorization arm).
pub const VEHICLE: &str = "frigg";

/// The raw arms' presenting identity (a member every epoch that never runs
/// a daemon; the m34/m44 convention).
pub const PRESENTER: &str = "pub";

/// The post-m44 phone baseline (`last_signed = 8`; epoch 7 is the
/// `future/0044` signed-but-unpublished phantom). The three capstone passes
/// sign baseline+1 each — the PHONE's baseline is authoritative; these
/// constants record the expected world and the run stops to reassess if the
/// device disagrees (the m44 7→8 precedent).
pub const BASELINE_EPOCH: u64 = 8;

/// The three capstone epochs: +1 the first v2 ceremony (fsn1-only ceiling),
/// +2 adds hel1 (the transparency arm), +3 removes it (the de-authorization
/// arm).
pub const ROLLOUT_EPOCHS: [u64; 3] = [9, 10, 11];

/// The standing relay region (GRADUATED at byzantion/2.4).
pub const FSN1: (&str, &str, &str) = ("fsn1", "https://fsn1.relay.proxenos.systems", "eu-fsn1");

/// The run-provisioned second region (relay-ONLY — no agora, no member cert;
/// deleted after the run unless the operator amends).
pub const HEL1: (&str, &str, &str) = ("hel1", "https://hel1.relay.proxenos.systems", "eu-hel1");

/// The authorized-relay ceiling per capstone epoch (`(name, url, region)`
/// rows, request order). `None` for a non-capstone epoch.
pub fn relays_for(epoch: u64) -> Option<&'static [(&'static str, &'static str, &'static str)]> {
    match epoch {
        9 | 11 => Some(&[FSN1]),
        10 => Some(&[FSN1, HEL1]),
        _ => None,
    }
}

// ------------------------------------------------------ the v3 request ----

/// The v3 ceremony request, read side — the byzantion/5.2 contract
/// ([`crate::ceremony::ceremony_request_v3`] is the compose side). `relays`
/// carries NO `#[serde(default)]`: a request file without the key (a stale
/// v2 composer) fails to deserialize — the same loud-refusal posture the
/// phone enforces. Deny-unknown stays the PHONE's job; this reader needs the
/// member triples and the relay rows.
#[derive(Debug, Deserialize)]
pub struct V3Request {
    /// Must be 3 (check via [`parse_v3_request`], which names the version).
    pub version: u64,
    /// Replay identity, nothing more.
    pub ceremony_id: String,
    /// The full desired membership.
    pub members: Vec<V3Member>,
    /// The full authorized-relay ceiling. REQUIRED, may be empty (LAN-only
    /// is explicit, never an omission accident).
    pub relays: Vec<V3Relay>,
}

/// One v3 request member (unchanged from v2).
#[derive(Debug, Deserialize)]
pub struct V3Member {
    /// Becomes the cert's `device_uuid`.
    pub name: String,
    /// The 32-byte Ed25519 iroh EndpointId, lowercase hex.
    pub endpoint_id: String,
    /// The 32-byte Ed25519 capability public key, lowercase hex.
    pub capability_pubkey: String,
}

/// One v3 relay row. `region` is optional in the JSON (the composer omits
/// the key when unspecified; the mint stamps `""`).
#[derive(Debug, Deserialize)]
pub struct V3Relay {
    pub name: String,
    pub url: String,
    #[serde(default)]
    pub region: Option<String>,
}

/// Parse a request file as v3, refusing v1/v2 LOUDLY by version number
/// BEFORE the field-shape errors could obscure it (the reader-side mirror of
/// the phone's `unsupportedVersion` guard).
pub fn parse_v3_request(bytes: &[u8]) -> anyhow::Result<V3Request> {
    #[derive(Deserialize)]
    struct VersionOnly {
        version: u64,
    }
    let v: VersionOnly = serde_json::from_slice(bytes)?;
    anyhow::ensure!(
        v.version == 3,
        "request version {} is not the v3 contract (byzantion/5.2: v1/v2 refused by name)",
        v.version
    );
    Ok(serde_json::from_slice(bytes)?)
}

// ------------------------------------------------------ the v4 request ----

/// The v4 ceremony request, read side (gortyn/1.1, ADR 0030 decision 5 —
/// [`crate::ceremony::ceremony_request_v4`] is the compose side): the
/// structural `existing`/`new` member split plus the REQUIRED
/// `installed_epoch` anti-rollback floor. None of the three carries
/// `#[serde(default)]` — an absent key fails the decode loudly (the v3
/// `relays` lesson applied schema-wide). Deny-unknown stays the PHONE's
/// job; this reader feeds the compose round-trip test and the B4 evidence
/// machinery.
#[derive(Debug, Deserialize)]
pub struct V4Request {
    /// Must be 4 (check via [`parse_v4_request`], which names the version).
    pub version: u64,
    /// Replay identity, nothing more.
    pub ceremony_id: String,
    /// The fleet's currently-installed epoch — the anti-rollback floor the
    /// phone folds into its replay digest. REQUIRED.
    pub installed_epoch: u64,
    /// Members already in the phone's baseline (uuid + possibly-rotated
    /// keys). REQUIRED, may be empty.
    pub existing: Vec<V4Existing>,
    /// Members enrolling from zero — keys only, NO caller-selected uuid
    /// (the phone allocates at approval). REQUIRED, may be empty.
    pub new: Vec<V4New>,
    /// The full authorized-relay ceiling (shape unchanged from v3).
    pub relays: Vec<V3Relay>,
}

/// One v4 `existing` member.
#[derive(Debug, Deserialize)]
pub struct V4Existing {
    /// The canonical device UUID (phone-allocated at first enrollment;
    /// canonical-shape + baseline membership are the phone's checks).
    pub uuid: String,
    /// The 32-byte Ed25519 iroh EndpointId, lowercase hex.
    pub endpoint_id: String,
    /// The 32-byte Ed25519 capability public key, lowercase hex.
    pub capability_pubkey: String,
}

/// One v4 `new` member — keys plus an optional advisory petname; a uuid is
/// structurally inexpressible here (the decision-5 point).
#[derive(Debug, Deserialize)]
pub struct V4New {
    /// The 32-byte Ed25519 iroh EndpointId, lowercase hex.
    pub endpoint_id: String,
    /// The 32-byte Ed25519 capability public key, lowercase hex.
    pub capability_pubkey: String,
    /// Untrusted advisory display text (the composer omits the key when
    /// unproposed); bounded by [`crate::ceremony::petname_error`].
    #[serde(default)]
    pub proposed_petname: Option<String>,
}

/// Parse a request file as v4, refusing v1–v3 LOUDLY by version number
/// BEFORE the field-shape errors could obscure it (the reader-side mirror
/// of the phone's `unsupportedVersion` guard).
pub fn parse_v4_request(bytes: &[u8]) -> anyhow::Result<V4Request> {
    #[derive(Deserialize)]
    struct VersionOnly {
        version: u64,
    }
    let v: VersionOnly = serde_json::from_slice(bytes)?;
    anyhow::ensure!(
        v.version == 4,
        "request version {} is not the v4 contract (gortyn/1.1: v1-v3 refused by name)",
        v.version
    );
    Ok(serde_json::from_slice(bytes)?)
}

/// The app-default validity ceiling sanity bound (the m15 constant, kept).
const VALIDITY_CEILING_SECS: u64 = 31 * 24 * 3600;

/// The verify verdicts for a v3-era export, one flag per claim.
#[derive(Debug)]
pub struct VerifyV3Outcome {
    /// Snapshot outer-verifies under `Production` at the EXPECTED epoch and
    /// every requested member's EndpointId is admitted (set size exact).
    pub admitted: bool,
    /// Every cert walks (`verify_cert`, `Production`) with provenance `se`.
    pub provenance_all_se: bool,
    /// Cert fields match the request + the app defaults.
    pub cert_fields_ok: bool,
    /// Every cert's tag-9 slot equals the REQUEST's `capability_pubkey`.
    pub capability_slots_ok: bool,
    /// The export's relay rows equal the REQUEST's, in order: name equal,
    /// URL parsed-equal, region equal (absent ≡ ""), roles exactly
    /// `RELAY_ROLE_RELAY` (the v2 force-stamp).
    pub relay_rows_ok: bool,
    /// Mac-side external-assembly rebuild is byte-equal per cert.
    pub payload_identity: bool,
    /// The snapshot payload byte-equals a Mac-side rebuild over the
    /// REQUEST's relay rows (relay drift is a byte-identity failure too).
    pub snapshot_payload_identity: bool,
    /// Honest per-claim notes.
    pub details: Vec<String>,
}

impl VerifyV3Outcome {
    pub fn all_ok(&self) -> bool {
        self.admitted
            && self.provenance_all_se
            && self.cert_fields_ok
            && self.capability_slots_ok
            && self.relay_rows_ok
            && self.payload_identity
            && self.snapshot_payload_identity
    }

    fn failed(detail: String) -> Self {
        Self {
            admitted: false,
            provenance_all_se: false,
            cert_fields_ok: false,
            capability_slots_ok: false,
            relay_rows_ok: false,
            payload_identity: false,
            snapshot_payload_identity: false,
            details: vec![detail],
        }
    }
}

/// The request's relay rows as mint-shaped [`RelayEntry`]s (roles left 0 —
/// the production builder force-stamps `RELAY_ROLE_RELAY`).
fn request_relay_entries(request: &V3Request) -> Vec<RelayEntry> {
    request
        .relays
        .iter()
        .map(|r| RelayEntry {
            name: r.name.clone(),
            url: r.url.clone(),
            roles: 0,
            region: r.region.clone().unwrap_or_default(),
        })
        .collect()
}

/// Verify a phone-exported v3-era snapshot against its v3 request: the m34
/// core with the relay rows as first-class claims. Malformed request entries
/// are hard errors (the request is OUR artifact); everything about the phone
/// export degrades to a false flag with a detail line.
pub fn verify_v3_parts(
    root_pub: &[u8],
    snapshot_bytes: &[u8],
    request: &V3Request,
    expected_epoch: u64,
    now: u64,
) -> anyhow::Result<VerifyV3Outcome> {
    anyhow::ensure!(
        request.version == 3,
        "request version {} is not the v3 contract",
        request.version
    );
    let snap = match SignedSnapshot::decode(snapshot_bytes) {
        Ok(s) => s,
        Err(e) => {
            return Ok(VerifyV3Outcome::failed(format!(
                "snapshot does not decode: {e}"
            )));
        }
    };
    let set = match AuthorizedSet::from_snapshot(&snap, root_pub, now, VerifierPolicy::Production) {
        Ok(s) => s,
        Err(e) => {
            return Ok(VerifyV3Outcome::failed(format!(
                "snapshot rejected under Production: {e}"
            )));
        }
    };

    let mut details = Vec::new();
    let mut admitted = set.epoch() == expected_epoch && set.len() == request.members.len();
    for member in &request.members {
        let id = hex_decode32(&member.endpoint_id).ok_or_else(|| {
            anyhow::anyhow!("request member {}: bad endpoint_id hex", member.name)
        })?;
        let contained = set.contains(&id);
        admitted &= contained;
        details.push(format!(
            "member {}: admitted_under_production={contained}",
            member.name
        ));
    }

    let payload = match SnapshotPayload::decode(snap.payload.as_slice()) {
        Ok(p) => p,
        Err(e) => {
            return Ok(VerifyV3Outcome::failed(format!(
                "snapshot payload does not decode: {e}"
            )));
        }
    };

    // The v3 claim: the export's relay rows are exactly the request's, in
    // order, roles force-stamped to the one v2 bit.
    let mut relay_rows_ok = payload.relays.len() == request.relays.len();
    for (i, (got, want)) in payload.relays.iter().zip(request.relays.iter()).enumerate() {
        let row_ok = got.name == want.name
            && urls_equal(&got.url, &want.url)
            && got.region == want.region.clone().unwrap_or_default()
            && got.roles == RELAY_ROLE_RELAY;
        relay_rows_ok &= row_ok;
        details.push(format!(
            "relay[{i}] {}: row_matches_request={row_ok}",
            want.name
        ));
    }

    let mut provenance_all_se = !payload.certs.is_empty();
    let mut cert_fields_ok =
        payload.certs.len() == request.members.len() && payload.revocation.is_none();
    let mut capability_slots_ok = !payload.certs.is_empty();
    let mut payload_identity = !payload.certs.is_empty();

    for cert in &payload.certs {
        let p = match verify_cert(cert, root_pub, now, VerifierPolicy::Production) {
            Ok(p) => p,
            Err(e) => {
                details.push(format!("cert verify failed under Production: {e}"));
                provenance_all_se = false;
                cert_fields_ok = false;
                capability_slots_ok = false;
                payload_identity = false;
                continue;
            }
        };
        provenance_all_se &= p.key_provenance == KEY_PROVENANCE_SE;
        let member = request.members.iter().find(|m| {
            hex_decode32(&m.endpoint_id).map(|i| i.to_vec()) == Some(p.endpoint_id.clone())
        });
        let Some(member) = member else {
            details.push(format!(
                "cert for device {:?}: EndpointId not in the request",
                p.device_uuid
            ));
            cert_fields_ok = false;
            capability_slots_ok = false;
            payload_identity = false;
            continue;
        };
        cert_fields_ok &= p.device_uuid == member.name
            && p.user_id == "operator"
            && p.role == "member"
            && p.chain_depth == 1
            && p.allowed_routes.is_empty()
            && p.not_before_unix == 0
            && p.not_after_unix > now
            && p.not_after_unix <= now + VALIDITY_CEILING_SECS
            && p.issuer_key_sec1 == root_pub;

        let requested_cap = hex_decode32(&member.capability_pubkey).ok_or_else(|| {
            anyhow::anyhow!("request member {}: bad capability_pubkey hex", member.name)
        })?;
        let slot_ok = p.capability_pubkey == requested_cap.to_vec()
            && p.capability_pubkey.len() == 32
            && p.capability_pubkey != p.endpoint_id;
        capability_slots_ok &= slot_ok;
        details.push(format!(
            "member {}: capability_slot_matches_request={slot_ok}",
            member.name
        ));

        // The H6 comparison: rebuild the expected signing bytes with the
        // production external builder and byte-compare the payload
        // underneath (v2 signing bytes are LABEL || payload).
        let rebuilt = external_cert_signing_bytes(
            CertPayload {
                endpoint_id: p.endpoint_id.clone(),
                device_uuid: member.name.clone(),
                user_id: "operator".to_string(),
                role: "member".to_string(),
                chain_depth: 1,
                allowed_routes: vec![],
                not_after_unix: p.not_after_unix,
                format_version: 0,
                capability_pubkey: requested_cap.to_vec(),
                transport_key_kind: 0,
                not_before_unix: p.not_before_unix,
                key_provenance: 0,
                issuer_key_sec1: vec![],
            },
            ExternalKeyCustody::SecureEnclave,
            root_pub,
        )?;
        let identical = rebuilt.strip_prefix(CERT_DOMAIN_LABEL_V3) == Some(cert.payload.as_slice());
        payload_identity &= identical;
        details.push(format!(
            "member {}: payload_format_identity={identical} not_after={}",
            member.name, p.not_after_unix
        ));
    }

    // The snapshot rebuild runs over the REQUEST's relay rows — a relay the
    // phone minted differently than asked is a byte-identity failure here,
    // exactly like a drifted capability slot.
    let snapshot_payload_identity = external_snapshot_signing_bytes(
        expected_epoch,
        &payload.certs,
        None,
        &request_relay_entries(request),
        root_pub,
    )?
    .strip_prefix(SNAPSHOT_DOMAIN_LABEL_V3)
        == Some(snap.payload.as_slice());

    Ok(VerifyV3Outcome {
        admitted,
        provenance_all_se,
        cert_fields_ok,
        capability_slots_ok,
        relay_rows_ok,
        payload_identity,
        snapshot_payload_identity,
        details,
    })
}

// -------------------------------------------------------- the 5.x folds ----

/// Parsed-URL relay equality (the ADR 0019 rule: `RelayUrl` normalization —
/// lowercased host, trailing slash — means raw string compare is wrong;
/// `host.` ≠ `host`). Unparseable input never matches.
pub fn urls_equal(a: &str, b: &str) -> bool {
    match (a.parse::<iroh::RelayUrl>(), b.parse::<iroh::RelayUrl>()) {
        (Ok(a), Ok(b)) => a == b,
        _ => false,
    }
}

/// A `conn_closed` reason is the de-authorization teardown, seen from either
/// side: the sweeping side's `GoneReason` Display (`relay_deauthorized`,
/// underscore) or the receiving side's peer-close with the wire code **5** +
/// reason bytes `relay-deauthorized` (hyphen) — the two spellings are the
/// 5.3 as-built contract.
pub fn close_reason_is_deauth(reason: &str) -> bool {
    reason == "relay_deauthorized"
        || (reason.starts_with("peer_closed(code=5") && reason.contains("relay-deauthorized"))
}

/// A `path_report` names a relay-homed path through the expected relay.
pub fn relay_homed(path_kind: &str, relay_url: &str, expect_url: &str) -> bool {
    matches!(path_kind, "Relay" | "Mixed" | "relay" | "mixed") && urls_equal(relay_url, expect_url)
}

/// The 0→n posture-flip floor WARN (free text, substring-matched after
/// ANSI-stripping — supervisor.rs's "stage until rebind" arm).
pub const REBIND_FLOOR_WARN: &str = "relays authorized but this endpoint is bound relay-less";

/// The n→0 live-removal remnant WARN (the relay transport left behind when a
/// ceiling empties — frigg's `{hel1} → {}` moment in the de-auth arm).
pub const CEILING_EMPTIED_WARN: &str = "relay ceiling emptied";

// ------------------------------------------------------ the 5.x parser ----

/// One parsed registry event from a seat log or an agora journal (the m22
/// shape, re-declared so the closed m22 module stays byte-untouched).
#[derive(Debug, Clone)]
pub struct Ev {
    /// Fractional unix seconds (the emitting box's own clock).
    pub ts: f64,
    /// Which log the event came from.
    pub node: String,
    /// The tracing target (`mesh` for seats, `agora` for coordinator
    /// serving — BOTH personas since byzantion/5.4, so seat logs carry
    /// `agora`-target events too).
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

/// The known keys per registry event — the byzantion/5.3-era contract
/// (m22's 2.1 table + the ceiling WARNs `relay_dropped` /
/// `relay_hint_stripped`, the PRD observability rider's parsing-stable
/// names). m22's table stays frozen with its milestone.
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
        // The byzantion/5.3 ceiling WARNs.
        "relay_dropped" => &["url"],
        "relay_hint_stripped" => &["peer", "url"],
        // agora-target events (the fsn1/hel1 journals AND, since 5.4, the
        // serving seat's own log).
        "notify_pushed" => &["epoch", "peers", "peer"],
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

#[cfg(test)]
mod tests {
    use super::*;
    use p256::ecdsa::signature::Signer;
    use p256::ecdsa::{Signature, SigningKey};
    use proxenos_mesh_cert::{
        CapabilityKey, assemble_cert_from_signing_bytes, assemble_snapshot_from_signing_bytes,
    };

    const NOW: u64 = 1_800_000_000;

    #[test]
    fn composition_constants_are_the_spec() {
        assert_eq!(NODES.len(), 3);
        assert_eq!(MEMBERS.len(), 5);
        assert!(NODES.iter().all(|n| MEMBERS.contains(n)));
        assert!(MEMBERS.contains(&"agora") && MEMBERS.contains(&"pub"));
        // The ratified roles are distinct durable seats.
        assert!(NODES.contains(&SERVING) && NODES.contains(&SECOND) && NODES.contains(&VEHICLE));
        assert!(SERVING != SECOND && SERVING != VEHICLE && SECOND != VEHICLE);
        assert!(MEMBERS.contains(&PRESENTER) && !NODES.contains(&PRESENTER));
        // Three passes, baseline-relative, monotonic.
        assert_eq!(ROLLOUT_EPOCHS, [9, 10, 11]);
        assert!(
            ROLLOUT_EPOCHS
                .iter()
                .enumerate()
                .all(|(i, e)| *e == BASELINE_EPOCH + 1 + i as u64)
        );
    }

    #[test]
    fn relay_ceilings_per_epoch() {
        // +1 = fsn1-only; +2 adds hel1; +3 removes it (never the members).
        assert_eq!(relays_for(9), Some(&[FSN1][..]));
        assert_eq!(relays_for(10), Some(&[FSN1, HEL1][..]));
        assert_eq!(relays_for(11), Some(&[FSN1][..]));
        assert_eq!(relays_for(8), None);
        assert_eq!(relays_for(12), None);
        // The fsn1 row is the runbook's composed entry, verbatim.
        assert_eq!(
            FSN1,
            ("fsn1", "https://fsn1.relay.proxenos.systems", "eu-fsn1")
        );
    }

    fn v3_json(relays_key: bool) -> String {
        let members = r#"[{"name":"mac","endpoint_id":""#.to_string()
            + &"aa".repeat(32)
            + r#"","capability_pubkey":""#
            + &"c1".repeat(32)
            + r#""}]"#;
        if relays_key {
            format!(
                r#"{{"version":3,"ceremony_id":"x","members":{members},"relays":[{{"name":"fsn1","url":"https://fsn1.relay.proxenos.systems","region":"eu-fsn1"}}]}}"#
            )
        } else {
            format!(r#"{{"version":3,"ceremony_id":"x","members":{members}}}"#)
        }
    }

    #[test]
    fn v3_reader_contract() {
        // A well-formed v3 request parses; the relay row round-trips.
        let req = parse_v3_request(v3_json(true).as_bytes()).unwrap();
        assert_eq!(req.version, 3);
        assert_eq!(req.relays.len(), 1);
        assert_eq!(req.relays[0].name, "fsn1");
        assert_eq!(req.relays[0].region.as_deref(), Some("eu-fsn1"));

        // The relays key is REQUIRED: its absence (a stale composer) is a
        // hard parse error even at version 3.
        assert!(parse_v3_request(v3_json(false).as_bytes()).is_err());

        // v2 is refused loudly BY VERSION, before any shape error.
        let v2 = r#"{"version":2,"ceremony_id":"x","members":[]}"#;
        let err = parse_v3_request(v2.as_bytes()).unwrap_err().to_string();
        assert!(err.contains('2') && err.contains("v3"), "{err}");

        // An explicitly empty relay set (LAN-only) parses.
        let lan = r#"{"version":3,"ceremony_id":"x","members":[],"relays":[]}"#;
        assert!(parse_v3_request(lan.as_bytes()).unwrap().relays.is_empty());
    }

    fn cap_seed(i: u8) -> [u8; 32] {
        [i; 32]
    }

    // Canonical device UUIDs (the v3 grammar, ADR 0030) — synthetic
    // patterned literals, mnemonic ASCII tails (the pre-v3 fixtures were
    // the bare names "a"/"b"). Real allocation is the phone's CSPRNG.
    const DEV_A: &str = "00000000-0000-4000-8000-000000000061";
    const DEV_B: &str = "00000000-0000-4000-8000-000000000062";

    fn request(
        members: &[(&str, [u8; 32], [u8; 32])],
        relays: &[(&str, &str, Option<&str>)],
    ) -> V3Request {
        V3Request {
            version: 3,
            ceremony_id: "f4b2e9c0-0000-4000-8000-000000000000".to_string(),
            members: members
                .iter()
                .map(|(name, id, seed)| V3Member {
                    name: name.to_string(),
                    endpoint_id: crate::snapshot::hex_encode(id),
                    capability_pubkey: crate::snapshot::hex_encode(
                        &CapabilityKey::from_seed(seed).public_bytes(),
                    ),
                })
                .collect(),
            relays: relays
                .iter()
                .map(|(name, url, region)| V3Relay {
                    name: name.to_string(),
                    url: url.to_string(),
                    region: region.map(str::to_string),
                })
                .collect(),
        }
    }

    fn phone_like_fields(name: &str, id: [u8; 32], cap: Vec<u8>) -> CertPayload {
        CertPayload {
            endpoint_id: id.to_vec(),
            device_uuid: name.to_string(),
            user_id: "operator".to_string(),
            role: "member".to_string(),
            chain_depth: 1,
            allowed_routes: vec![],
            not_after_unix: NOW + 30 * 24 * 3600,
            format_version: 0,
            capability_pubkey: cap,
            transport_key_kind: 0,
            not_before_unix: 0,
            key_provenance: 0,
            issuer_key_sec1: vec![],
        }
    }

    /// Build artifacts the way the PHONE does post-5.2: the external-mint
    /// signing-bytes path with a RELAY-BEARING snapshot (software p256; the
    /// phone's key is the SE).
    fn phone_like_artifacts(
        signer: &SigningKey,
        members: &[(&str, [u8; 32], [u8; 32])],
        relays: &[RelayEntry],
        epoch: u64,
    ) -> (Vec<u8>, Vec<u8>) {
        let issuer = signer.verifying_key().to_sec1_bytes().to_vec();
        let certs: Vec<_> = members
            .iter()
            .map(|(name, id, seed)| {
                let cap = CapabilityKey::from_seed(seed).public_bytes().to_vec();
                let bytes = external_cert_signing_bytes(
                    phone_like_fields(name, *id, cap),
                    ExternalKeyCustody::SecureEnclave,
                    &issuer,
                )
                .unwrap();
                let sig: Signature = signer.sign(&bytes);
                assemble_cert_from_signing_bytes(bytes, sig.to_bytes().to_vec()).unwrap()
            })
            .collect();
        let signing_bytes =
            external_snapshot_signing_bytes(epoch, &certs, None, relays, &issuer).unwrap();
        let sig: Signature = signer.sign(&signing_bytes);
        let snap =
            assemble_snapshot_from_signing_bytes(signing_bytes, sig.to_bytes().to_vec()).unwrap();
        (issuer, snap.encode_to_vec())
    }

    fn fsn1_entry() -> RelayEntry {
        RelayEntry {
            name: "fsn1".into(),
            url: "https://fsn1.relay.proxenos.systems".into(),
            roles: 0, // force-stamped by the builder
            region: "eu-fsn1".into(),
        }
    }

    #[test]
    fn v3_phone_like_artifacts_pass_at_the_ceremony_epoch() {
        let signer = <SigningKey as p256::elliptic_curve::Generate>::generate();
        let members = [
            (DEV_A, [1u8; 32], cap_seed(0x11)),
            (DEV_B, [2u8; 32], cap_seed(0x22)),
        ];
        let relays = [(
            "fsn1",
            "https://fsn1.relay.proxenos.systems",
            Some("eu-fsn1"),
        )];
        let (root_pub, snap) = phone_like_artifacts(&signer, &members, &[fsn1_entry()], 9);
        let req = request(&members, &relays);
        let out = verify_v3_parts(&root_pub, &snap, &req, 9, NOW).unwrap();
        assert!(out.all_ok(), "expected all-ok, got {out:?}");
        // Epoch-parametric: the same export FAILS admitted at another epoch.
        let out = verify_v3_parts(&root_pub, &snap, &req, 10, NOW).unwrap();
        assert!(!out.admitted && !out.all_ok());
    }

    #[test]
    fn relay_drift_fails_the_row_claim_and_byte_identity() {
        // The export carries a DIFFERENT relay URL than the request asked
        // for: the row claim AND the snapshot byte-identity both catch it.
        let signer = <SigningKey as p256::elliptic_curve::Generate>::generate();
        let members = [(DEV_A, [1u8; 32], cap_seed(0x11))];
        let minted = RelayEntry {
            url: "https://rogue.relay.example".into(),
            ..fsn1_entry()
        };
        let (root_pub, snap) = phone_like_artifacts(&signer, &members, &[minted], 9);
        let req = request(
            &members,
            &[(
                "fsn1",
                "https://fsn1.relay.proxenos.systems",
                Some("eu-fsn1"),
            )],
        );
        let out = verify_v3_parts(&root_pub, &snap, &req, 9, NOW).unwrap();
        assert!(out.admitted, "membership still admits");
        assert!(!out.relay_rows_ok && !out.snapshot_payload_identity && !out.all_ok());
    }

    #[test]
    fn empty_relay_export_fails_a_relay_bearing_request() {
        // A LAN-only export against a request that asked for fsn1: the row
        // count mismatch fails the claim (and byte identity with it).
        let signer = <SigningKey as p256::elliptic_curve::Generate>::generate();
        let members = [(DEV_A, [1u8; 32], cap_seed(0x11))];
        let (root_pub, snap) = phone_like_artifacts(&signer, &members, &[], 9);
        let req = request(
            &members,
            &[(
                "fsn1",
                "https://fsn1.relay.proxenos.systems",
                Some("eu-fsn1"),
            )],
        );
        let out = verify_v3_parts(&root_pub, &snap, &req, 9, NOW).unwrap();
        assert!(!out.relay_rows_ok && !out.snapshot_payload_identity && !out.all_ok());
        // And the inverse: a LAN-only request verifies a LAN-only export.
        let req = request(&members, &[]);
        let out = verify_v3_parts(&root_pub, &snap, &req, 9, NOW).unwrap();
        assert!(out.all_ok(), "LAN-only round-trip: {out:?}");
    }

    #[test]
    fn v2_request_is_refused_loudly() {
        let req = V3Request {
            version: 2,
            ceremony_id: "x".into(),
            members: vec![],
            relays: vec![],
        };
        assert!(verify_v3_parts(&[], &[], &req, 9, NOW).is_err());
    }

    #[test]
    fn urls_parsed_equality() {
        // RelayUrl normalization: trailing slash and host case are identity…
        assert!(urls_equal(
            "https://fsn1.relay.proxenos.systems",
            "https://fsn1.relay.proxenos.systems/"
        ));
        assert!(urls_equal(
            "https://FSN1.relay.proxenos.systems",
            "https://fsn1.relay.proxenos.systems"
        ));
        // …different hosts are not, and garbage never matches.
        assert!(!urls_equal(
            "https://fsn1.relay.proxenos.systems",
            "https://hel1.relay.proxenos.systems"
        ));
        assert!(!urls_equal("not a url", "not a url"));
    }

    #[test]
    fn deauth_close_reason_both_spellings() {
        // The sweeping side (GoneReason Display, underscore)…
        assert!(close_reason_is_deauth("relay_deauthorized"));
        // …and the receiving side (wire close code 5, hyphen bytes).
        assert!(close_reason_is_deauth(
            "peer_closed(code=5, reason=relay-deauthorized)"
        ));
        // Other closes never match.
        assert!(!close_reason_is_deauth("revoked"));
        assert!(!close_reason_is_deauth(
            "peer_closed(code=1, reason=admission)"
        ));
        assert!(!close_reason_is_deauth("peer_closed(code=5, reason=other)"));
    }

    #[test]
    fn relay_homed_fold() {
        let hel1 = "https://hel1.relay.proxenos.systems";
        assert!(relay_homed(
            "Relay",
            "https://hel1.relay.proxenos.systems/",
            hel1
        ));
        assert!(relay_homed("Mixed", hel1, hel1));
        assert!(!relay_homed("Direct", hel1, hel1));
        assert!(!relay_homed(
            "Relay",
            "https://fsn1.relay.proxenos.systems",
            hel1
        ));
        assert!(!relay_homed("Relay", "", hel1));
    }

    // Contract-derived fixture lines (the 5.3 WARN shapes over the
    // m14-verified fmt shape; the live run is itself the live validation).
    const SEAT_DROPPED: &str =
        "2026-07-10T10:00:01.000001Z  WARN mesh: relay_dropped url=https://bogus.relay.example/";
    const SEAT_STRIPPED: &str = "2026-07-10T10:00:02.000001Z  WARN mesh: relay_hint_stripped peer=aaaa url=https://bogus.relay.example/";
    const SEAT_DEAUTH: &str = "2026-07-10T10:00:03.000001Z  INFO mesh: conn_closed peer=bbbb direction=we_dialed reason=relay_deauthorized";
    const SEAT_PEER_CLOSED: &str = "2026-07-10T10:00:04.000001Z  INFO mesh: conn_closed peer=cccc direction=they_dialed reason=peer_closed(code=5, reason=relay-deauthorized)";
    const SEAT_PATH: &str = "2026-07-10T10:00:05.000001Z DEBUG mesh: path_report peer=dddd direction=we_dialed path_kind=Relay rtt_ms=38 relay_url=https://hel1.relay.proxenos.systems/";
    const SEAT_AGORA_PUBLISH: &str = "2026-07-10T10:00:06.000001Z  INFO agora: snapshot_installed source=publish epoch=10 members=5";

    #[test]
    fn parses_the_5x_events() {
        let ev = parse_line("odin", SEAT_DROPPED).unwrap();
        assert_eq!(ev.event, "relay_dropped");
        assert_eq!(ev.f("url"), "https://bogus.relay.example/");

        let ev = parse_line("odin", SEAT_STRIPPED).unwrap();
        assert_eq!(ev.event, "relay_hint_stripped");
        assert_eq!(
            (ev.f("peer"), ev.f("url")),
            ("aaaa", "https://bogus.relay.example/")
        );

        // The de-auth teardown, both spellings, through the free-text rule.
        let ev = parse_line("mac", SEAT_DEAUTH).unwrap();
        assert!(close_reason_is_deauth(ev.f("reason")));
        let ev = parse_line("frigg", SEAT_PEER_CLOSED).unwrap();
        assert!(close_reason_is_deauth(ev.f("reason")));

        // path_report carries the relay attribution the relay-homed arm reads.
        let ev = parse_line("mac", SEAT_PATH).unwrap();
        assert!(relay_homed(
            ev.f("path_kind"),
            ev.f("relay_url"),
            "https://hel1.relay.proxenos.systems"
        ));

        // A SEAT log's agora-target line (the 5.4 embedded serving persona).
        let ev = parse_line("odin", SEAT_AGORA_PUBLISH).unwrap();
        assert_eq!((ev.target.as_str(), ev.f("source")), ("agora", "publish"));
        assert_eq!(ev.f("epoch"), "10");
    }
}
