// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! The in-app ceremony-request composer (byzantion/6.4; v5 as of
//! gortyn/1.1 Chunk E — the grant block on ADR 0030's v4 rail) — the
//! SECOND composer, scoped to CEILING-ONLY ceremonies over the UNCHANGED
//! membership. Pure JSON emission + a save-file hand-off: the app never
//! signs and holds no key custody; the phone's diff + replay ledger stay
//! the gate. `spikes/iroh-mesh/src/ceremony.rs` is the reference
//! implementation — parity is FIXTURE-pinned in this module's tests (no
//! spike import, no shared crate; LLM Root, the third composer, shares none).
//!
//! Members go in VERBATIM from a fresh tag-98 read at compose time, as
//! `existing[]` rows (`uuid` = the tag-98 `device_uuid`, keys as rendered
//! by the projection), with the REQUIRED `installed_epoch` from the same
//! read — the v4 anti-rollback floor the phone folds into its replay
//! digest. The ceiling-only compose NEVER emits `new` members or petnames
//! (the array stays present-and-empty), and its v5 `grants` block is
//! pinned to the ONE value the app can express — `{"op":"none"}`, the
//! grant plane structurally untouched — which is why the app composes no
//! grant (the spike CLI is the ratified grant composer seat; operator
//! decision at Chunk E plan review). Known gap
//! until this chunk's phone increment (M5b) lands: the app emits v5 while
//! the on-device decode still accepts v4 — no ceremony runs in that
//! window, and a v5 file refuses LOUDLY on-device (`unsupportedVersion`),
//! never silently (the same gap v4 crossed at B-series).
//!
//! Relay validation CALLS mint's own set rule
//! (`proxenos_mesh_cert::relay_set_input_errors`, the one rule every door
//! shares): UX-loud pre-validation, never the enforcement — the cert crate re-validates authoritatively at mint
//! through the shim. The empty relay set needs
//! the explicit LAN-only confirmation (the composer-side XOR discipline:
//! `--relay …` XOR `--lan-only`; an accidental empty ceiling must be
//! impossible to emit silently).

use std::path::{Path, PathBuf};

use sha2::Digest;
use tauri_plugin_dialog::DialogExt;

use crate::daemon::DaemonState;
use crate::types::{
    AppError, CeremonyComposed, CeremonyDiffRow, CeremonyPreview, CeremonyRelayInput,
    MeshRelayAuthorizedView, MeshStatusView,
};

// --- emission -----------------------------------------------------------

/// The emitted v5 request (gortyn/1.1 Chunk E — the grant block on ADR
/// 0030's v4 rail). Field DECLARATION order is the serialization order,
/// deliberately pinned to the reference composer's bytes: the spike builds
/// a `serde_json::Value` (BTreeMap ⇒ keys sort alphabetically), so these
/// structs declare their fields alphabetically and the parity fixtures
/// compare BYTE-identical — independent of serde_json feature unification
/// (`preserve_order` would silently reorder a `Value`, never a struct).
#[derive(serde::Serialize)]
struct RequestV5 {
    ceremony_id: String,
    existing: Vec<ExistingV5>,
    grants: GrantsNoneV5,
    installed_epoch: u64,
    new: Vec<NewV5>,
    relays: Vec<RelayV5>,
    version: u32,
}

/// The v5 `grants` block, pinned to the ONLY value this composer can
/// express: `{"op":"none"}` — the grant plane structurally untouched. A
/// serializer, not an enum: the app has no grant knowledge by design (the
/// spike CLI is the ratified grant composer seat), so any other `op` is
/// INEXPRESSIBLE here rather than merely unused.
#[derive(serde::Serialize)]
struct GrantsNoneV5 {
    op: &'static str,
}

impl GrantsNoneV5 {
    fn none() -> Self {
        Self { op: "none" }
    }
}

/// One member already in the phone's baseline — the ONLY member shape the
/// ceiling-only compose emits (verbatim from tag 98).
#[derive(serde::Serialize)]
struct ExistingV5 {
    capability_pubkey: String,
    endpoint_id: String,
    uuid: String,
}

/// One enrolling member — keys plus an optional advisory petname, never a
/// uuid (the phone allocates; the split is structural). The ceiling-only
/// compose NEVER constructs one (`new` stays present-and-empty); the
/// struct exists so the full v5 contract — the transition shape B4's
/// spike compose emits — stays pinned byte-identical in this composer's
/// parity tests too.
#[derive(serde::Serialize)]
struct NewV5 {
    capability_pubkey: String,
    endpoint_id: String,
    /// `None` OMITS the key, matching the spike (the `region` precedent).
    #[serde(skip_serializing_if = "Option::is_none")]
    proposed_petname: Option<String>,
}

#[derive(serde::Serialize)]
struct RelayV5 {
    name: String,
    /// `None` OMITS the key, matching the spike (the phone treats absent
    /// and empty alike as unspecified).
    #[serde(skip_serializing_if = "Option::is_none")]
    region: Option<String>,
    url: String,
}

/// The pure composer: the v5 request bytes, pretty-printed exactly as
/// the spike's compose CLI writes them (`serde_json::to_vec_pretty`, no
/// trailing newline). Members verbatim from the tag-98 view as
/// `existing[]` (`uuid` = `device_uuid`, hex keys as already rendered by
/// the projection); `installed_epoch` from the same read; `new` present
/// and EMPTY — the ceiling-only scope cannot express an enrollment — and
/// `grants` pinned to `{"op":"none"}` (it cannot express a grant either).
fn request_v5_bytes(
    ceremony_id: &str,
    status: &MeshStatusView,
    relays: &[CeremonyRelayInput],
) -> Vec<u8> {
    let req = RequestV5 {
        ceremony_id: ceremony_id.to_string(),
        existing: status
            .members
            .iter()
            .map(|m| ExistingV5 {
                capability_pubkey: m.capability_pubkey.clone(),
                endpoint_id: m.endpoint_id.clone(),
                uuid: m.device_uuid.clone(),
            })
            .collect(),
        grants: GrantsNoneV5::none(),
        installed_epoch: status.installed_epoch,
        new: Vec::new(),
        relays: relays
            .iter()
            .map(|r| RelayV5 {
                name: r.name.clone(),
                region: r.region.clone(),
                url: r.url.clone(),
            })
            .collect(),
        version: 5,
    };
    serde_json::to_vec_pretty(&req).expect("plain strings and integers always serialize")
}

// --- validation (the mint mirror) ---------------------------------------

/// Every mint refusal for the drafted relay set, collected (mint refuses
/// on the first; a preview wants them all), in mint's own words: each named by
/// its position, never by its text.
fn validate_relays(relays: &[CeremonyRelayInput]) -> Vec<String> {
    let entries: Vec<proxenos_mesh_cert::RelayEntry> = relays
        .iter()
        .map(|r| proxenos_mesh_cert::RelayEntry {
            name: r.name.clone(),
            url: r.url.clone(),
            region: r.region.clone().unwrap_or_default(),
            roles: 0,
        })
        .collect();
    proxenos_mesh_cert::relay_set_input_errors(&entries)
        .into_iter()
        .map(|(position, reason)| format!("relay entry {position}: {reason}"))
        .collect()
}

/// The composer-side XOR discipline (`--relay …` XOR `--lan-only`): an
/// unstated empty ceiling refuses at compose, and a stated LAN-only
/// confirmation with relays present refuses too — the confirmation is
/// exclusively the empty ceiling's.
fn check_lan_only(relays_empty: bool, lan_only_confirmed: bool) -> Result<(), &'static str> {
    match (relays_empty, lan_only_confirmed) {
        (true, false) => {
            Err("empty relay set without the explicit LAN-only confirmation — refusing to compose")
        }
        (false, true) => Err("LAN-only confirmed but relays are present — remove them or uncheck"),
        _ => Ok(()),
    }
}

/// Boundary normalization for operator-typed rows: only an empty region
/// collapses to `None` (the tag-98 seed already carries `None`; typed
/// input may carry `""`). Every other byte reaches the set rule as the
/// field holds it, so a stray space draws mint's own refusal, never a
/// silent repair here.
fn normalize(relays: Vec<CeremonyRelayInput>) -> Vec<CeremonyRelayInput> {
    relays
        .into_iter()
        .map(|r| CeremonyRelayInput {
            region: r.region.filter(|s| !s.is_empty()),
            ..r
        })
        .collect()
}

/// The preview's refusals and diff rows. A set with any refusal shows no
/// rows: a refused entry's text never renders, and dropping only the
/// refused rows would show an installed relay under a refused entry's
/// name as removed, which is false.
fn preview_rows(
    baseline: &[MeshRelayAuthorizedView],
    relays: &[CeremonyRelayInput],
) -> (Vec<String>, Vec<CeremonyDiffRow>) {
    let errors = validate_relays(relays);
    let rows = if errors.is_empty() {
        diff_rows(baseline, relays)
    } else {
        Vec::new()
    };
    (errors, rows)
}

// --- diff projection ------------------------------------------------------

/// Requested-vs-installed ceiling as relay rows, keyed by the stable
/// name (the phone's diff discipline): URL rotation or a region change
/// under a name is CHANGED, never remove+re-add. Rows render in ceiling
/// order first (unchanged/changed/removed as installed), then additions
/// in request order. Comparison is on RAW url strings — a byte-different
/// URL changes the signed artifact even when it parses equal.
fn diff_rows(
    baseline: &[MeshRelayAuthorizedView],
    requested: &[CeremonyRelayInput],
) -> Vec<CeremonyDiffRow> {
    let mut rows = Vec::with_capacity(baseline.len() + requested.len());
    for b in baseline {
        let Some(r) = requested.iter().find(|r| r.name == b.name) else {
            rows.push(CeremonyDiffRow {
                kind: "removed".to_string(),
                name: b.name.clone(),
                url: None,
                region: None,
                prior_url: Some(b.url.clone()),
                prior_region: b.region.clone(),
            });
            continue;
        };
        let kind = if r.url == b.url && r.region == b.region {
            "unchanged"
        } else {
            "changed"
        };
        rows.push(CeremonyDiffRow {
            kind: kind.to_string(),
            name: b.name.clone(),
            url: Some(r.url.clone()),
            region: r.region.clone(),
            prior_url: Some(b.url.clone()),
            prior_region: b.region.clone(),
        });
    }
    for r in requested {
        if !baseline.iter().any(|b| b.name == r.name) {
            rows.push(CeremonyDiffRow {
                kind: "added".to_string(),
                name: r.name.clone(),
                url: Some(r.url.clone()),
                region: r.region.clone(),
                prior_url: None,
                prior_region: None,
            });
        }
    }
    rows
}

// --- the root fingerprint (the RootQR recipe) -----------------------------

/// The daemon's root-pub path resolution mirrored (`config_from_file`):
/// `[mesh].root_pub_path` if configured, else
/// `<state_dir>/mesh/root-pub.sec1`. A RELATIVE configured path refuses
/// — the daemon resolves it against ITS OWN cwd, which the app cannot
/// know; a wrong-file fingerprint would be worse than none.
fn root_pub_path(state_dir: &Path) -> Result<PathBuf, String> {
    let config = state_dir.join("config.toml");
    let default = state_dir.join("mesh").join("root-pub.sec1");
    let text = match std::fs::read_to_string(&config) {
        Ok(t) => t,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(default),
        Err(e) => return Err(format!("read {}: {e}", config.display())),
    };
    let doc: toml_edit::DocumentMut = text.parse().map_err(|e: toml_edit::TomlError| {
        let why = proxenos_ipc::config_error(&text, e.span(), e.message());
        format!("{} didn't parse: {why}", config.display())
    })?;
    let configured = doc
        .get("mesh")
        .and_then(|m| m.as_table_like())
        .and_then(|m| m.get("root_pub_path"))
        .and_then(|v| v.as_str());
    match configured {
        None => Ok(default),
        Some(value) => {
            let p = PathBuf::from(value);
            if p.is_absolute() {
                Ok(p)
            } else {
                let shown = if proxenos_ipc::shows_a_key(value) {
                    "the value is left out, it would show a key"
                } else {
                    value
                };
                Err(format!(
                    "config.toml sets a RELATIVE root_pub_path ({shown}) — the daemon resolves \
                     it against its own working directory, which the app cannot know; \
                     compare the fingerprint from a terminal instead"
                ))
            }
        }
    }
}

/// SHA-256 of the root-pub FILE bytes (the 65-byte uncompressed SEC1
/// P-256 key, raw), first 8 digest bytes as four space-separated hex
/// groups — the standing RootQR runbook recipe
/// (`shasum -a 256 root-pub.sec1 | cut -c1-16`), so the operator's
/// phone-screen comparison needs no terminal.
fn fingerprint_of(bytes: &[u8]) -> String {
    let digest = sha2::Sha256::digest(bytes);
    digest[..8]
        .chunks(2)
        .map(|pair| format!("{:02x}{:02x}", pair[0], pair[1]))
        .collect::<Vec<_>>()
        .join(" ")
}

fn root_fingerprint(state_dir: &Path) -> Result<String, String> {
    let path = root_pub_path(state_dir)?;
    let bytes = std::fs::read(&path).map_err(|e| format!("read {}: {e}", path.display()))?;
    Ok(fingerprint_of(&bytes))
}

/// The fingerprint's line of the preview: the fingerprint, or why there is none. A
/// state dir that is refused is such a reason, as the rest of the preview comes from
/// the daemon itself; any other error ends the preview.
fn fingerprint_in(
    state_dir: Result<PathBuf, AppError>,
) -> Result<Result<String, String>, AppError> {
    match state_dir {
        Ok(dir) => Ok(root_fingerprint(&dir)),
        Err(e) if e.code == crate::daemon::NOT_ITS_STATE_DIR => Ok(Err(e.message)),
        Err(e) => Err(e),
    }
}

// --- commands -------------------------------------------------------------

/// A fresh tag-98 baseline, guarded: composing needs an installed
/// membership (epoch ≥ 1) — the bootstrap window has nothing to compose
/// over, and mesh-off has no baseline at all.
async fn compose_baseline(
    state: &tauri::State<'_, DaemonState>,
) -> Result<MeshStatusView, AppError> {
    let status = crate::fleet::fetch(state).await?;
    if !status.enabled {
        return Err(AppError::local(
            "bad_request",
            "mesh isn't enabled on this daemon — there is no baseline to compose over",
        ));
    }
    if status.installed_epoch == 0 || status.members.is_empty() {
        return Err(AppError::local(
            "bad_request",
            "no installed membership (bootstrap window) — a ceiling ceremony \
             composes over the installed set",
        ));
    }
    Ok(status)
}

/// The compose preview: mint-mirror validation, the diff-from-current,
/// the members the request will carry, and the seat's root fingerprint.
/// Baseline problems are refusals (the dialog's error line); drafted-row
/// problems come back in `errors` so the operator can fix them in place.
#[tauri::command]
pub async fn ceremony_preview(
    state: tauri::State<'_, DaemonState>,
    relays: Vec<CeremonyRelayInput>,
) -> Result<CeremonyPreview, AppError> {
    let relays = normalize(relays);
    let status = compose_baseline(&state).await?;
    let (fingerprint, fingerprint_error) =
        match fingerprint_in(crate::daemon::connected_state_dir(&state).await)? {
            Ok(fp) => (Some(fp), None),
            Err(e) => (None, Some(e)),
        };
    let (errors, rows) = preview_rows(&status.relays.authorized, &relays);
    Ok(CeremonyPreview {
        errors,
        rows,
        lan_only: relays.is_empty(),
        member_names: status
            .members
            .iter()
            .map(|m| m.device_uuid.clone())
            .collect(),
        baseline_epoch: status.installed_epoch,
        fingerprint,
        fingerprint_error,
    })
}

/// Compose the v5 request and hand it off through the save-file dialog
/// (`path: None` = the operator canceled). Re-validates against a FRESH
/// tag-98 read, so members go in verbatim from the daemon at emission
/// time; a fresh UUIDv4 `ceremony_id` per compose (replay identity,
/// nothing more — never an epoch, never prior-snapshot context). The
/// AirDrop to the phone stays the operator's Finder gesture.
#[tauri::command]
pub async fn compose_ceiling_request(
    app: tauri::AppHandle,
    state: tauri::State<'_, DaemonState>,
    relays: Vec<CeremonyRelayInput>,
    lan_only_confirmed: bool,
) -> Result<CeremonyComposed, AppError> {
    let relays = normalize(relays);
    let status = compose_baseline(&state).await?;
    let errors = validate_relays(&relays);
    if !errors.is_empty() {
        return Err(AppError::local("bad_request", errors.join("; ")));
    }
    check_lan_only(relays.is_empty(), lan_only_confirmed)
        .map_err(|e| AppError::local("bad_request", e))?;
    let ceremony_id = uuid::Uuid::new_v4().to_string();
    let bytes = request_v5_bytes(&ceremony_id, &status, &relays);

    // The save dialog runs from the Rust core (a deliberate deviation
    // from the panes' JS-side `open()` pickers): compose→emit stays one
    // atomic surface, and the app grows no generic write-a-file command.
    let (tx, rx) = tokio::sync::oneshot::channel();
    app.dialog()
        .file()
        .set_file_name("ceremony-request.json")
        .add_filter("JSON", &["json"])
        .save_file(move |picked| {
            let _ = tx.send(picked);
        });
    let Some(picked) = rx
        .await
        .map_err(|_| AppError::local("io", "the save dialog closed without a reply"))?
    else {
        return Ok(CeremonyComposed { path: None });
    };
    let path = picked
        .into_path()
        .map_err(|e| AppError::local("io", format!("save path: {e}")))?;
    std::fs::write(&path, &bytes)
        .map_err(|e| AppError::local("io", format!("write {}: {e}", path.display())))?;
    Ok(CeremonyComposed {
        path: Some(path.display().to_string()),
    })
}

#[cfg(test)]
#[path = "ceremony_proptest.rs"]
mod root_ceremony_proptest;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::{MeshCoordinatorView, MeshMemberView, MeshRelaysView};

    /// Canonical device UUIDs for the five fleet-shaped fixture members —
    /// SYNTHETIC patterned literals whose tails spell the old mnemonic
    /// names (mac/odin/frigg/agora/pub) in ASCII hex. Committed test
    /// constants in lockstep with the spike's `gen_ceremony_fixtures`;
    /// real allocation is the phone's CSPRNG (ADR 0030 decisions 2–3),
    /// never anything name-derived.
    const UUID_MAC: &str = "00000000-0000-4000-8000-0000006d6163";
    const UUID_ODIN: &str = "00000000-0000-4000-8000-00006f64696e";
    const UUID_FRIGG: &str = "00000000-0000-4000-8000-006672696767";
    const UUID_AGORA: &str = "00000000-0000-4000-8000-0061676f7261";
    const UUID_PUB: &str = "00000000-0000-4000-8000-000000707562";

    /// The five-member fleet-shaped baseline the parity fixtures pin
    /// (synthetic keys, the fixed UUIDs above, `installed_epoch` 11 — the
    /// epoch the fixtures carry).
    fn fixture_status(authorized: Vec<MeshRelayAuthorizedView>) -> MeshStatusView {
        let members = [
            (UUID_MAC, "aa", "c1"),
            (UUID_ODIN, "bb", "c2"),
            (UUID_FRIGG, "cc", "c3"),
            (UUID_AGORA, "dd", "c4"),
            (UUID_PUB, "ee", "c5"),
        ]
        .into_iter()
        .map(|(uuid, ep, cap)| MeshMemberView {
            device_uuid: uuid.to_string(),
            endpoint_id: ep.repeat(32),
            capability_pubkey: cap.repeat(32),
            user_id: "operator".to_string(),
            not_after: "2026-08-09T00:00:00Z".to_string(),
            words: None,
        })
        .collect();
        MeshStatusView {
            enabled: true,
            device_uuid: Some(UUID_MAC.to_string()),
            endpoint_id: "aa".repeat(32),
            local_capability_pubkey: "c1".repeat(32),
            seat_words: None,
            key_binding: None,
            installed_epoch: 11,
            members,
            relays: MeshRelaysView {
                authorized,
                selection: None,
                effective: Vec::new(),
                bootstrap_active: false,
                staged_rebind: false,
                // A ceiling is installed here (`installed_epoch: 11`), and the
                // bootstrap list is empty exactly then — the two are mutually
                // exclusive at the wire.
                bootstrap: Vec::new(),
            },
            peers: Vec::new(),
            coordinator: MeshCoordinatorView {
                serving: false,
                served_epoch: 0,
                connections: Vec::new(),
            },
            last_host_resume: None,
        }
    }

    fn relay(name: &str, url: &str, region: Option<&str>) -> CeremonyRelayInput {
        CeremonyRelayInput {
            name: name.to_string(),
            url: url.to_string(),
            region: region.map(str::to_string),
        }
    }

    fn authorized(name: &str, url: &str, region: Option<&str>) -> MeshRelayAuthorizedView {
        MeshRelayAuthorizedView {
            name: name.to_string(),
            url: url.to_string(),
            roles: 1,
            region: region.map(str::to_string),
        }
    }

    /// The fixed replay-identity id the fixtures pin (the spike test's
    /// id); the command mints a fresh UUIDv4 per compose.
    const FIXTURE_ID: &str = "f4b2e9c0-0000-4000-8000-000000000000";

    const FSN1: &str = "https://fsn1.relay.proxenos.systems";
    const HEL1: &str = "https://hel1.relay.proxenos.systems";

    /// PARITY IS BYTE-IDENTICAL (the executor's call the PRD leaves
    /// open, recorded here): both composers serialize with
    /// `serde_json::to_vec_pretty` and the fixtures are the SPIKE
    /// composer's exact output bytes — regenerate with
    /// `cd spikes/iroh-mesh && cargo run --example gen_ceremony_fixtures`
    /// (see tests/fixtures/ceremony/README.md).
    #[test]
    fn parity_fsn1_only() {
        let out = request_v5_bytes(
            FIXTURE_ID,
            &fixture_status(vec![]),
            &[relay("fsn1", FSN1, Some("eu-fsn1"))],
        );
        assert_eq!(
            String::from_utf8(out).unwrap(),
            include_str!("../tests/fixtures/ceremony/fsn1-only.json"),
        );
    }

    #[test]
    fn parity_fsn1_plus_second_region() {
        let out = request_v5_bytes(
            FIXTURE_ID,
            &fixture_status(vec![]),
            &[
                relay("fsn1", FSN1, Some("eu-fsn1")),
                relay("hel1", HEL1, Some("eu-hel1")),
            ],
        );
        assert_eq!(
            String::from_utf8(out).unwrap(),
            include_str!("../tests/fixtures/ceremony/fsn1-plus-hel1.json"),
        );
    }

    #[test]
    fn parity_lan_only_confirmed() {
        // The empty relay set is a PRESENT-and-empty key, never absent —
        // the on-device stale-composer refusal keys on the key's absence.
        let out = request_v5_bytes(FIXTURE_ID, &fixture_status(vec![]), &[]);
        assert_eq!(
            String::from_utf8(out).unwrap(),
            include_str!("../tests/fixtures/ceremony/lan-only.json"),
        );
    }

    #[test]
    fn parity_region_tag_change() {
        // A region retag under the same name/url + a region-less entry
        // (the OMITTED key, not an empty string).
        let out = request_v5_bytes(
            FIXTURE_ID,
            &fixture_status(vec![]),
            &[
                relay("fsn1", FSN1, Some("eu-central")),
                relay("hel1", HEL1, None),
            ],
        );
        assert_eq!(
            String::from_utf8(out).unwrap(),
            include_str!("../tests/fixtures/ceremony/region-retag.json"),
        );
    }

    #[test]
    fn emitted_member_uuids_are_verbatim() {
        let out = request_v5_bytes(FIXTURE_ID, &fixture_status(vec![]), &[]);
        let v: serde_json::Value = serde_json::from_slice(&out).unwrap();
        let uuids: Vec<&str> = v["existing"]
            .as_array()
            .unwrap()
            .iter()
            .map(|m| m["uuid"].as_str().unwrap())
            .collect();
        assert_eq!(
            uuids,
            [UUID_MAC, UUID_ODIN, UUID_FRIGG, UUID_AGORA, UUID_PUB],
        );
        // Exactly the SEVEN v5 top-level keys (v4's six plus `grants`) and
        // exactly the three existing-member keys; `installed_epoch` rides
        // from the tag-98 read, and the ceiling-only compose leaves `new`
        // PRESENT and empty — never absent (a stale composer must stay
        // distinguishable on-device).
        assert_eq!(v.as_object().unwrap().len(), 7);
        assert_eq!(v["existing"][0].as_object().unwrap().len(), 3);
        assert_eq!(v["installed_epoch"], 11);
        assert_eq!(v["new"], serde_json::json!([]));
        assert_eq!(v["version"], 5);
        // The ONE grant block the app can express: the plane untouched —
        // exactly one key, never null, never absent.
        assert_eq!(v["grants"], serde_json::json!({ "op": "none" }));
    }

    /// The transition fixture pins the OTHER half of the v5 contract —
    /// the all-`new` flag-day shape the spike compose emits (which also
    /// composes only with `--grants-none`). The app never composes it
    /// (the ceiling-only scope), so this parity test constructs the
    /// struct directly: the two composers stay byte-identical over the
    /// FULL schema, not just the half the app emits live.
    #[test]
    fn parity_transition_shape() {
        let req = RequestV5 {
            ceremony_id: FIXTURE_ID.to_string(),
            existing: Vec::new(),
            grants: GrantsNoneV5::none(),
            installed_epoch: 11,
            new: [
                ("mac", "aa", "c1"),
                ("odin", "bb", "c2"),
                ("frigg", "cc", "c3"),
                ("agora", "dd", "c4"),
                ("pub", "ee", "c5"),
            ]
            .into_iter()
            .map(|(petname, ep, cap)| NewV5 {
                capability_pubkey: cap.repeat(32),
                endpoint_id: ep.repeat(32),
                proposed_petname: Some(petname.to_string()),
            })
            .collect(),
            relays: vec![RelayV5 {
                name: "fsn1".to_string(),
                region: Some("eu-fsn1".to_string()),
                url: FSN1.to_string(),
            }],
            version: 5,
        };
        let out = serde_json::to_vec_pretty(&req).unwrap();
        assert_eq!(
            String::from_utf8(out).unwrap(),
            include_str!("../tests/fixtures/ceremony/transition.json"),
        );
    }

    #[test]
    fn unproposed_petname_omits_the_key() {
        // The `region` precedent applied to `new` rows: `None` must OMIT
        // `proposed_petname`, so absent-vs-empty stays meaningful on the
        // phone.
        let v = serde_json::to_value(NewV5 {
            capability_pubkey: "c1".repeat(32),
            endpoint_id: "aa".repeat(32),
            proposed_petname: None,
        })
        .unwrap();
        assert_eq!(v.as_object().unwrap().len(), 2);
        assert!(v.get("proposed_petname").is_none());
    }

    // --- validation refusal arms (the mint mirror) ---

    #[test]
    fn validation_accepts_the_canonical_set() {
        let errors = validate_relays(&[
            relay("fsn1", FSN1, Some("eu-fsn1")),
            relay("hel1", HEL1, None),
        ]);
        assert!(errors.is_empty(), "{errors:?}");
        // Every relay installed in a snapshot today, one compose each.
        for installed in [
            relay("fsn1", FSN1, Some("eu-fsn1")),
            relay("fsn1", FSN1, Some("eu-central")),
            relay("hel1", HEL1, Some("eu-hel1")),
            relay(
                "usw1-1",
                "https://usw1-1.relay.beta.proxenos.systems",
                Some("us-west"),
            ),
        ] {
            let errors = validate_relays(std::slice::from_ref(&installed));
            assert!(errors.is_empty(), "{installed:?}: {errors:?}");
        }
    }

    #[test]
    fn validation_refusal_arms() {
        // (input set, the expected refusal substring) — each arm is one
        // of mint's `InvalidRelayEntry` reasons.
        let arms: Vec<(Vec<CeremonyRelayInput>, &str)> = vec![
            (
                vec![relay("a", "https://host.example.", None)],
                "trailing dot in host",
            ),
            (
                vec![relay("a", "https://user@host.example", None)],
                "userinfo not allowed",
            ),
            (
                vec![relay("a", "https://host.example?x=1", None)],
                "query not allowed",
            ),
            (
                vec![relay("a", "https://host.example#frag", None)],
                "fragment not allowed",
            ),
            (
                vec![relay("a", "http://host.example", None)],
                "scheme must be https",
            ),
            (vec![relay("a", "not a url", None)], "unparseable URL"),
            (
                vec![relay("", FSN1, None)],
                "relay entry 1: name is not in the grant-id grammar",
            ),
            (
                vec![relay("a", FSN1, None), relay("a", HEL1, None)],
                "relay entry 2: name repeats relay entry 1",
            ),
            // Parsed equality is the uniqueness key: the two canonical
            // spellings of one bare host.
            (
                vec![
                    relay("a", "https://host.example", None),
                    relay("b", "https://host.example/", None),
                ],
                "relay entry 2: url repeats relay entry 1 after parse",
            ),
            // The input rule, shared with mint: a non-canonical spelling
            // refuses naming the fix...
            (
                vec![relay("a", "https://Host.Example:443", None)],
                "relay entry 1: url is not in its canonical spelling; use \"https://host.example\"",
            ),
            (
                vec![relay(
                    "a",
                    "https://fsn1.relay.pr\u{43e}xenos.systems",
                    None,
                )],
                "use \"https://fsn1.relay.xn--prxenos-bjg.systems\"",
            ),
            // ...and a name or region outside the grant-id grammar refuses.
            (
                vec![relay("f\u{455}n1", FSN1, None)],
                "relay entry 1: name is not in the grant-id grammar",
            ),
            (
                vec![relay("fsn1", FSN1, Some("EU fsn1"))],
                "relay entry 1: region is not in the grant-id grammar",
            ),
        ];
        for (input, want) in arms {
            let errors = validate_relays(&input);
            assert!(
                errors.iter().any(|e| e.contains(want)),
                "expected {want:?} in {errors:?}",
            );
        }
    }

    /// A refused entry is reported by position, never echoed: a look-alike
    /// or invisible character must not reach the screen that reports it.
    #[test]
    fn validation_never_echoes_a_refused_value() {
        for (name, url, region) in [
            ("fsn1", "https://fsn1.relay.prox\u{200b}enos.systems", None),
            ("fsn1", "https://fsn1.relay.pr\u{43e}xenos.systems", None),
            ("f\u{455}n1", FSN1, None),
            ("fsn1", FSN1, Some("eu\u{2011}fsn1")),
        ] {
            let errors = validate_relays(&[relay(name, url, region)]);
            assert_eq!(errors.len(), 1, "{errors:?}");
            assert!(errors[0].is_ascii(), "{errors:?}");
            for raw in [name, url, region.unwrap_or("")] {
                if !raw.is_ascii() {
                    assert!(!errors[0].contains(raw), "echoed {raw:?}: {errors:?}");
                }
            }
        }
    }

    /// A row the input rule refused never reaches the uniqueness checks: a
    /// second look-alike row would otherwise be reported as a duplicate BY
    /// VALUE, echoing it. Two refused rows, two positional errors, nothing
    /// else.
    #[test]
    fn validation_never_dedups_a_refused_row() {
        let lookalike = "https://fsn1.relay.pr\u{43e}xenos.systems";
        for rows in [
            vec![
                relay("f\u{455}n1", FSN1, None),
                relay("f\u{455}n1", HEL1, None),
            ],
            vec![relay("a", lookalike, None), relay("b", lookalike, None)],
        ] {
            let errors = validate_relays(&rows);
            assert_eq!(errors.len(), 2, "{errors:?}");
            assert!(errors[0].starts_with("relay entry 1: "), "{errors:?}");
            assert!(errors[1].starts_with("relay entry 2: "), "{errors:?}");
            assert!(errors.iter().all(|e| e.is_ascii()), "{errors:?}");
        }
    }

    /// A refused row is named by its own position, not the last one: the
    /// refused row comes FIRST, ahead of an installed relay.
    #[test]
    fn validation_names_a_refused_row_by_its_own_position() {
        let rows = [
            relay("fsn1", "https://fsn1.relay.pr\u{43e}xenos.systems", None),
            relay("hel1", HEL1, Some("eu-hel1")),
        ];
        assert_eq!(
            validate_relays(&rows),
            ["relay entry 1: url is not in its canonical spelling; \
                 use \"https://fsn1.relay.xn--prxenos-bjg.systems\""]
        );
    }

    #[test]
    fn lan_only_is_an_xor() {
        // Empty without the confirmation refuses (the accidental empty
        // ceiling must be impossible to emit silently)...
        assert!(check_lan_only(true, false).is_err());
        // ...and the confirmation with relays present refuses too.
        assert!(check_lan_only(false, true).is_err());
        assert!(check_lan_only(true, true).is_ok());
        assert!(check_lan_only(false, false).is_ok());
    }

    #[test]
    fn normalize_keeps_bytes_and_collapses_only_an_empty_region() {
        let out = normalize(vec![
            relay(" fsn1 ", &format!(" {FSN1} "), Some("  ")),
            relay("hel1", HEL1, Some("")),
        ]);
        assert_eq!(out[0].name, " fsn1 ");
        assert_eq!(out[0].url, format!(" {FSN1} "));
        assert_eq!(out[0].region.as_deref(), Some("  "));
        assert_eq!(out[1].region, None);
    }

    /// A typed stray space is mint's refusal, by position, at both doors'
    /// shared path (normalize, then the set rule), never a silent repair.
    #[test]
    fn a_stray_space_is_refused_not_trimmed() {
        for (row, want) in [
            (
                relay("fsn1", FSN1, Some(" ")),
                "relay entry 1: region is not in the grant-id grammar",
            ),
            (
                relay("fsn1", &format!(" {FSN1}"), None),
                "relay entry 1: url",
            ),
            (
                relay("fsn1", &format!("{FSN1} "), None),
                "relay entry 1: url",
            ),
            (
                relay("fsn1 ", FSN1, None),
                "relay entry 1: name is not in the grant-id grammar",
            ),
        ] {
            let errors = validate_relays(&normalize(vec![row]));
            assert_eq!(errors.len(), 1, "{errors:?}");
            assert!(errors[0].starts_with(want), "expected {want:?}: {errors:?}");
        }
    }

    /// A set with any refusal previews no rows, so a refused entry's text
    /// (a directional control in its name, say) never renders; a clean set
    /// previews exactly its diff.
    #[test]
    fn a_refused_set_previews_no_rows() {
        let baseline = vec![authorized("fsn1", FSN1, None)];
        let refused = vec![relay("fsn1", FSN1, None), relay("hel1\u{202e}", HEL1, None)];
        let (errors, rows) = preview_rows(&baseline, &refused);
        assert_eq!(errors.len(), 1, "{errors:?}");
        assert!(
            errors[0].starts_with("relay entry 2: name is not in the grant-id grammar"),
            "{errors:?}"
        );
        assert!(rows.is_empty(), "{rows:?}");

        let clean = vec![relay("fsn1", FSN1, None), relay("hel1", HEL1, None)];
        let (errors, rows) = preview_rows(&baseline, &clean);
        assert!(errors.is_empty(), "{errors:?}");
        assert_eq!(
            format!("{rows:?}"),
            format!("{:?}", diff_rows(&baseline, &clean))
        );
        assert_eq!(rows.len(), 2);
    }

    // --- the diff-row projection table ---

    #[test]
    fn diff_row_projection_table() {
        let baseline = vec![
            authorized("fsn1", FSN1, Some("eu-fsn1")),
            authorized("hel1", HEL1, Some("eu-hel1")),
            authorized("nbg1", "https://nbg1.relay.proxenos.systems", None),
        ];
        let requested = vec![
            // unchanged
            relay("fsn1", FSN1, Some("eu-fsn1")),
            // region retag under the same name = changed, never
            // remove+re-add
            relay("hel1", HEL1, Some("eu-helsinki")),
            // nbg1 absent = removed; a new name = added
            relay(
                "ash1",
                "https://ash1.relay.proxenos.systems",
                Some("us-ash"),
            ),
        ];
        let rows = diff_rows(&baseline, &requested);
        let kinds: Vec<(&str, &str)> = rows
            .iter()
            .map(|r| (r.name.as_str(), r.kind.as_str()))
            .collect();
        // Ceiling order first, then additions in request order.
        assert_eq!(
            kinds,
            [
                ("fsn1", "unchanged"),
                ("hel1", "changed"),
                ("nbg1", "removed"),
                ("ash1", "added"),
            ],
        );
        // The changed row carries both sides; removed keeps prior only;
        // added keeps requested only.
        assert_eq!(rows[1].prior_region.as_deref(), Some("eu-hel1"));
        assert_eq!(rows[1].region.as_deref(), Some("eu-helsinki"));
        assert_eq!(rows[2].url, None);
        assert_eq!(
            rows[2].prior_url.as_deref(),
            Some("https://nbg1.relay.proxenos.systems"),
        );
        assert_eq!(rows[3].prior_url, None);
    }

    #[test]
    fn url_rotation_under_a_name_is_changed() {
        let baseline = vec![authorized("fsn1", FSN1, Some("eu-fsn1"))];
        let rows = diff_rows(
            &baseline,
            &[relay(
                "fsn1",
                "https://fsn2.relay.proxenos.systems",
                Some("eu-fsn1"),
            )],
        );
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].kind, "changed");
    }

    #[test]
    fn empty_request_is_all_removed() {
        let baseline = vec![authorized("fsn1", FSN1, Some("eu-fsn1"))];
        let rows = diff_rows(&baseline, &[]);
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].kind, "removed");
    }

    // --- the fingerprint recipe ---

    #[test]
    fn fingerprint_is_first_eight_digest_bytes_in_four_hex_groups() {
        // printf 'proxenos' | shasum -a 256 | cut -c1-16 → 1a8af09d5bb311d9
        // (the runbook command, groups of four — the RootQR display form).
        assert_eq!(fingerprint_of(b"proxenos"), "1a8a f09d 5bb3 11d9");
    }

    /// A refused state dir takes only the fingerprint from the preview; a lost
    /// connection ends it.
    #[test]
    fn a_refused_state_dir_stands_in_the_fingerprints_line() {
        let refused = AppError::local(crate::daemon::NOT_ITS_STATE_DIR, "not its directory");
        let line = fingerprint_in(Err(refused)).unwrap();
        assert_eq!(line.unwrap_err(), "not its directory");

        let lost = fingerprint_in(Err(AppError::local("io", "gone"))).unwrap_err();
        assert_eq!((lost.code.as_str(), lost.message.as_str()), ("io", "gone"));

        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir(dir.path().join("mesh")).unwrap();
        std::fs::write(dir.path().join("mesh").join("root-pub.sec1"), b"root").unwrap();
        let line = fingerprint_in(Ok(dir.path().to_path_buf())).unwrap();
        assert_eq!(line.unwrap(), fingerprint_of(b"root"));
    }

    #[test]
    fn root_pub_path_mirrors_the_daemon_resolution() {
        let dir = tempfile::tempdir().unwrap();
        // No config.toml: the default path.
        assert_eq!(
            root_pub_path(dir.path()).unwrap(),
            dir.path().join("mesh").join("root-pub.sec1"),
        );
        // [mesh] with no key: the default path.
        std::fs::write(dir.path().join("config.toml"), "[mesh]\n").unwrap();
        assert_eq!(
            root_pub_path(dir.path()).unwrap(),
            dir.path().join("mesh").join("root-pub.sec1"),
        );
        // Absolute override: honored verbatim. On Windows that takes a drive.
        let absolute = if cfg!(windows) {
            "C:/keys/root-pub.sec1"
        } else {
            "/keys/root-pub.sec1"
        };
        std::fs::write(
            dir.path().join("config.toml"),
            format!("[mesh]\nroot_pub_path = \"{absolute}\"\n"),
        )
        .unwrap();
        assert_eq!(root_pub_path(dir.path()).unwrap(), PathBuf::from(absolute),);
        // Relative override: refused (daemon-cwd-relative — unknowable).
        std::fs::write(
            dir.path().join("config.toml"),
            "[mesh]\nroot_pub_path = \"mesh/root.pub\"\n",
        )
        .unwrap();
        let refused = root_pub_path(dir.path()).unwrap_err();
        assert!(refused.contains("RELATIVE") && refused.contains("(mesh/root.pub)"));
        // A key of the local model port, pasted here, is not shown.
        std::fs::write(
            dir.path().join("config.toml"),
            "[mesh]\nroot_pub_path = \"pxk_0a0a\"\n",
        )
        .unwrap();
        let refused = root_pub_path(dir.path()).unwrap_err();
        assert!(refused.contains("RELATIVE") && !refused.contains("pxk_"));
    }
}
