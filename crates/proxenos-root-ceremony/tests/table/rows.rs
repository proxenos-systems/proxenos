// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! The approval rows: `GrantRenderingTests` (duties, vocabulary, free-form
//! values, set-level rows, the Approve title, durations), the Approve-title
//! rows of `GrantReissueTests`, `NewMemberCopyTests`, `ApprovalCopyTests`'
//! baseline health and validity copy, and most of the strings
//! `MembershipRowSnapshots` draws (the rest are in `screen.rs`). The screen's
//! order is pinned by `the_screen_reads_in_order`, which no iOS test pins as
//! a whole.

use std::collections::BTreeMap;

use proxenos_root_ceremony::{
    Baseline, BaselineHealth, BlockKind, CardSection, Emphasis, ExistingMember,
    GrantBaselineRecord, GrantCard, GrantDiff, GrantPlaneBaseline, Grants, GrantsReplace, Member,
    MembershipDiff, NO_CAPABILITY_KEY, NewMember, REBUILT_BANNER, ReaddKeyChange, Relay, Row,
    SCOPE_ROW, ScreenEmphasis, ScreenEntry, ScreenInput, ScreenRow, StoredBinding,
    StoredProviderScope, StoredRelay, UNTOUCHED_ROW, added_header, approval_screen, approve_title,
    cadence_row, capability_line, changed_header, date_text, decode_request, duration_text,
    endpoint_change_line, endpoint_line, endpoint_readd, escaped_twin, fingerprint_chunks,
    identity_detail, member_cert_validity_line, new_machine_heading, readd_line, reissued_header,
    revoked_header, seq_row, window_text,
};

use crate::decode::fixture_uuid;

const T0: u64 = 1_800_000_000;
const DAY: u64 = 86_400;

fn seat() -> String {
    fixture_uuid("seat-a")
}

fn subject() -> String {
    fixture_uuid("user-z")
}

fn naming() -> BTreeMap<String, String> {
    BTreeMap::from([(seat(), "odin".to_owned())])
}

fn admission_binding() -> StoredBinding {
    StoredBinding::SshAdmission {
        dialer_device_uuids: vec![seat()],
        target_services: vec!["ssh".into()],
    }
}

fn record(
    id: &str,
    class: &str,
    binding: StoredBinding,
    expires: u64,
    uses: Option<u32>,
    human: bool,
) -> GrantBaselineRecord {
    GrantBaselineRecord {
        grant_id: id.into(),
        subject_user: subject(),
        seat_device_uuid: seat(),
        grant_class: class.into(),
        binding,
        not_before_unix: T0,
        expires_at_unix: expires,
        use_count: uses,
        human_in_loop: human,
    }
}

fn admission(expires: u64, uses: Option<u32>, human: bool) -> GrantBaselineRecord {
    record(
        "adm-mac",
        "ssh-admission",
        admission_binding(),
        expires,
        uses,
        human,
    )
}

fn egress(
    provider: &str,
    any_host: bool,
    host: &str,
    any_model: bool,
    models: &[&str],
    any_class: bool,
    classes: &[&str],
) -> GrantBaselineRecord {
    record(
        "egr-mac",
        "inference-egress",
        StoredBinding::InferenceEgress {
            provider_scopes: vec![StoredProviderScope {
                provider: provider.into(),
                any_endpoint_host: any_host,
                endpoint_host: if any_host { String::new() } else { host.into() },
                any_model,
                models: models.iter().map(|m| (*m).into()).collect(),
            }],
            any_request_class: any_class,
            request_classes: classes.iter().map(|c| (*c).into()).collect(),
        },
        T0 + 3_600,
        None,
        false,
    )
}

fn simple_egress(
    any_model: bool,
    models: &[&str],
    any_class: bool,
    classes: &[&str],
) -> GrantBaselineRecord {
    egress(
        "openai_compatible",
        false,
        "api.groq.com",
        any_model,
        models,
        any_class,
        classes,
    )
}

fn card(record: &GrantBaselineRecord) -> GrantCard {
    GrantCard::new(record, &naming(), false, None)
}

fn row(label: &str, value: &str, emphasis: Emphasis) -> Row {
    Row {
        label: label.into(),
        value: value.into(),
        emphasis,
    }
}

fn labelled<'a>(card: &'a GrantCard, label: &str) -> Vec<&'a Row> {
    card.rows.iter().filter(|r| r.label == label).collect()
}

fn signing_binding(
    keys: &[&str],
    any_user: bool,
    users: &[&str],
    any_dest: bool,
    hosts: &[&str],
) -> StoredBinding {
    StoredBinding::SshSigning {
        allow_self_requester: true,
        requester_device_uuids: vec![],
        key_fingerprints: keys.iter().map(|k| (*k).into()).collect(),
        kinds: vec!["userauth".into()],
        any_user,
        users: users.iter().map(|u| (*u).into()).collect(),
        any_destination: any_dest,
        dest_hostkey_fingerprints: hosts.iter().map(|h| (*h).into()).collect(),
        allow_unbound_destination: false,
        sshsig_namespaces: vec![],
    }
}

const KEY_A: &str = "SHA256:AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA";

// --- GrantRenderingDuties ------------------------------------------------------

#[test]
fn the_dynamic_pointer_row_is_distinct_never_a_list() {
    let dynamic = card(&simple_egress(true, &[], false, &["small"]));
    let pointer: Vec<_> = dynamic
        .rows
        .iter()
        .filter(|r| r.emphasis == Emphasis::DynamicPointer)
        .map(|r| r.value.as_str())
        .collect();
    assert_eq!(
        pointer,
        ["▶ MODELS: DYNAMIC — whatever models this seat now or later labels *small*"]
    );
    assert!(labelled(&dynamic, "model").is_empty());
    let plain = card(&simple_egress(false, &["m1", "m2"], false, &["small"]));
    assert!(
        plain
            .rows
            .iter()
            .all(|r| r.emphasis != Emphasis::DynamicPointer)
    );
    let models: Vec<_> = labelled(&plain, "model")
        .iter()
        .map(|r| r.value.as_str())
        .collect();
    assert_eq!(models, ["m1", "m2"]);
    let unbounded = card(&simple_egress(true, &[], true, &[]));
    assert!(
        unbounded
            .rows
            .iter()
            .all(|r| r.emphasis != Emphasis::DynamicPointer)
    );
    assert!(
        unbounded
            .rows
            .contains(&row("models", "ANY model", Emphasis::AnyBadge))
    );
}

#[test]
fn the_cadence_row_states_declared_or_absent() {
    assert_eq!(
        cadence_row(Some(604_800)),
        "This set declares a refresh cadence of 7 days"
    );
    assert_eq!(
        cadence_row(Some(3_600)),
        "This set declares a refresh cadence of 1 hour"
    );
    assert_eq!(cadence_row(None), "No declared refresh cadence");
}

#[test]
fn the_subject_line_names_any_principal_including_agents() {
    let line = format!("user {} — any principal, including agents", subject());
    let rows = card(&admission(T0 + 3_600, None, false));
    let values: Vec<_> = labelled(&rows, "subject")
        .iter()
        .map(|r| r.value.clone())
        .collect();
    assert_eq!(values, std::slice::from_ref(&line));
    let flagged = GrantCard::new(&admission(T0 + 3_600, None, false), &naming(), true, None);
    let subject_rows = labelled(&flagged, "subject");
    assert_eq!(subject_rows[0].value, line);
    assert_eq!(
        subject_rows[1].value,
        "NEW user identifier — first appearance on this phone"
    );
    assert_eq!(subject_rows[1].emphasis, Emphasis::Warning);
}

// --- GrantCardVocabulary ------------------------------------------------------

fn budget_and_loop(record: &GrantBaselineRecord) -> (String, Row) {
    let card = card(record);
    (
        labelled(&card, "budget")[0].value.clone(),
        labelled(&card, "human in loop")[0].clone(),
    )
}

#[test]
fn the_budget_and_the_human_mark_read_as_ruled() {
    assert_eq!(
        budget_and_loop(&admission(T0 + 3_600, Some(500), false)).0,
        "500 uses — spent per ATTEMPT, not per request"
    );
    assert_eq!(
        budget_and_loop(&admission(T0 + 3_600, None, false)).0,
        "Unbounded"
    );
    let deny = "Requires a live human decision per use — no channel exists yet, so this grant \
                DENIES until one does";
    let (_, armed) = budget_and_loop(&admission(T0 + 3_600, None, true));
    assert_eq!(armed, row("human in loop", deny, Emphasis::Warning));
    let (_, off) = budget_and_loop(&admission(T0 + 3_600, None, false));
    assert_eq!(off.value, "No per-use human decision required");

    let signing = signing_binding(&[KEY_A], false, &["git"], true, &[]);
    let allowance = |uses| {
        record(
            "sign-allow",
            "ssh-signing",
            signing.clone(),
            T0 + 3_600,
            uses,
            true,
        )
    };
    let (budget, finite) = budget_and_loop(&allowance(Some(4)));
    assert_eq!(budget, "4 uses — spent per ATTEMPT, not per request");
    assert_eq!(
        finite,
        row(
            "human in loop",
            "An allowance: each use needs a user-verified human approval at this seat, by any \
             factor enrolled there, asked only for sandboxes the owner allowed to ask; each ask \
             spends a use, answered or not. Unanswered or declined → refused. Other seats' \
             requests → refused. At audit posture: proceeds without asking, logged.",
            Emphasis::Warning
        )
    );
    let (budget, unlimited) = budget_and_loop(&allowance(None));
    assert_eq!(
        budget,
        "Unbounded — asks are not capped; unanswered asks slow down"
    );
    assert_eq!(
        unlimited.value,
        "An allowance: each use needs a user-verified human approval at this seat, by any factor \
         enrolled there, asked only for sandboxes the owner allowed to ask. Unanswered or \
         declined → refused. Other seats' requests → refused. At audit posture: proceeds without \
         asking, logged."
    );
    let standing = record(
        "sign-standing",
        "ssh-signing",
        signing,
        T0 + 3_600,
        None,
        false,
    );
    let (budget, standing_loop) = budget_and_loop(&standing);
    assert_eq!(budget, "Unbounded");
    assert_eq!(standing_loop.value, "No per-use human decision required");
    let mut marked_egress = simple_egress(false, &["m"], false, &["small"]);
    marked_egress.human_in_loop = true;
    for (marked, expected) in [
        (admission(T0 + 3_600, None, true), "Unbounded"),
        (
            admission(T0 + 3_600, Some(4), true),
            "4 uses — spent per ATTEMPT, not per request",
        ),
        (marked_egress, "Unbounded"),
    ] {
        let (budget, mark) = budget_and_loop(&marked);
        assert_eq!(mark.value, deny, "{}", marked.grant_class);
        assert_eq!(budget, expected, "{}", marked.grant_class);
    }
}

#[test]
fn wildcard_bits_are_badges_never_empty_lists() {
    let signing = card(&record(
        "sign-mac",
        "ssh-signing",
        signing_binding(&[KEY_A], true, &[], true, &[]),
        T0 + 3_600,
        None,
        false,
    ));
    assert!(
        signing
            .rows
            .contains(&row("users", "ANY user", Emphasis::AnyBadge))
    );
    assert!(
        signing
            .rows
            .contains(&row("destination", "ANY destination", Emphasis::AnyBadge))
    );
    assert!(
        signing
            .rows
            .contains(&row("key", KEY_A, Emphasis::Fingerprint))
    );
    let any_host = card(&egress(
        "openai_compatible",
        true,
        "",
        false,
        &["m1"],
        false,
        &[],
    ));
    assert!(any_host.rows.contains(&row(
        "endpoint host",
        "ANY endpoint host",
        Emphasis::AnyBadge
    )));
}

#[test]
fn fingerprints_chunk_in_fours_with_nothing_outside_the_value() {
    let value = "SHA256:YfTPjsN25zqgpdL623yxFqe0kkpgnw7AFmAuY9M/KFk";
    let chunks = fingerprint_chunks(value);
    assert_eq!(
        chunks,
        [
            "SHA256:", "YfTP", "jsN2", "5zqg", "pdL6", "23yx", "Fqe0", "kkpg", "nw7A", "FmAu",
            "Y9M/", "KFk"
        ]
    );
    assert_eq!(chunks.concat(), value);
    assert_eq!(fingerprint_chunks("abcdefghij"), ["abcd", "efgh", "ij"]);
    assert_eq!(fingerprint_chunks("SHA256:"), ["SHA256:"]);
    assert!(fingerprint_chunks("").is_empty());
    for odd in [
        "MD5:ab:cd:ef",
        "a:",
        ":abcde",
        "SHA256:e\u{301}e\u{301}xyz🔑ab",
    ] {
        assert_eq!(fingerprint_chunks(odd).concat(), odd, "{odd}");
    }
    // Grapheme clusters stay whole: four Characters, not four scalars.
    assert_eq!(
        fingerprint_chunks("SHA256:e\u{301}e\u{301}xyz🔑ab"),
        ["SHA256:", "e\u{301}e\u{301}xy", "z🔑ab"]
    );
    let signing = card(&record(
        "sign-mac",
        "ssh-signing",
        signing_binding(
            &[value],
            false,
            &["git"],
            false,
            &["SHA256:BBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBA"],
        ),
        T0 + 3_600,
        None,
        false,
    ));
    let labels: Vec<_> = signing
        .rows
        .iter()
        .filter(|r| r.emphasis == Emphasis::Fingerprint)
        .map(|r| r.label.as_str())
        .collect();
    assert_eq!(labels, ["key", "destination"]);
}

#[test]
fn the_seat_line_resolves_approver_side_naming() {
    let words = proxenos_mesh_cert::confirmation_words(&seat()).unwrap();
    let card = card(&admission(T0 + 3_600, None, false));
    assert_eq!(
        labelled(&card, "seat")[0].value,
        format!("odin · …{} · {words}", &seat()[24..])
    );
}

#[test]
fn long_windows_are_badged_per_class_ceiling() {
    let long = |record: &GrantBaselineRecord| {
        card(record)
            .rows
            .iter()
            .filter(|r| r.value.starts_with("LONG-LIVED"))
            .map(|r| r.value.clone())
            .collect::<Vec<_>>()
    };
    assert_eq!(
        long(&admission(T0 + 91 * DAY, None, false)),
        ["LONG-LIVED — over half the ssh-admission ceiling (180 days)"]
    );
    assert!(long(&admission(T0 + 90 * DAY, None, false)).is_empty());
    let signing = record(
        "sign-mac",
        "ssh-signing",
        signing_binding(&[], true, &[], true, &[]),
        T0 + 46 * DAY,
        None,
        false,
    );
    assert_eq!(
        long(&signing),
        ["LONG-LIVED — over half the ssh-signing ceiling (90 days)"]
    );
    let unknown = record(
        "adm-mac",
        "some-future-class",
        admission_binding(),
        T0 + 400 * DAY,
        None,
        false,
    );
    assert!(long(&unknown).is_empty());
}

#[test]
fn the_window_renders_deterministic_utc() {
    assert_eq!(
        window_text(T0, T0 + 3_600),
        "2027-01-15 08:00 UTC → 2027-01-15 09:00 UTC (1 hour)"
    );
}

/// Measured with Swift 6.4.2's `DateFormatter` (en_US_POSIX, UTC,
/// `yyyy-MM-dd HH:mm 'UTC'`), 2026-12-16; past its last instant iOS prints
/// nothing.
#[test]
fn dates_read_as_foundation_prints_them() {
    for (unix, text) in [
        (0, "1970-01-01 00:00 UTC"),
        (1_800_000_000, "2027-01-15 08:00 UTC"),
        (951_782_400, "2000-02-29 00:00 UTC"),
        (4_102_444_800, "2100-01-01 00:00 UTC"),
        (253_402_300_799, "9999-12-31 23:59 UTC"),
        (253_402_300_800, "10000-01-01 00:00 UTC"),
        (183_882_168_921_540, "5828963-12-19 23:59 UTC"),
        (183_882_168_921_600, "5828963-12-20 00:00 UTC"),
        (183_882_168_921_601, ""),
        (9_007_199_254_740_991, ""),
    ] {
        assert_eq!(date_text(unix), text, "{unix}");
    }
}

#[test]
fn a_re_add_renders_its_revocation_history() {
    let card = GrantCard::new(
        &admission(T0 + 3_600, None, false),
        &naming(),
        false,
        Some(4),
    );
    assert_eq!(
        labelled(&card, "history"),
        [&row(
            "history",
            "Previously revoked at set sequence 4 — re-approving re-arms it",
            Emphasis::Warning
        )]
    );
}

// --- GrantFreeFormRendering ---------------------------------------------------

#[test]
fn non_ascii_renders_verbatim_with_the_escape_twin() {
    let cjk = card(&simple_egress(false, &["claude-日本"], false, &["small"]));
    assert!(
        cjk.rows
            .contains(&row("model", "claude-日本", Emphasis::MonospaceNonAscii))
    );
    assert!(cjk.rows.contains(&row(
        "model",
        "contains non-ASCII characters — exact scalars: claude-\\u{65E5}\\u{672C}",
        Emphasis::Warning
    )));
    assert_eq!(escaped_twin("claude-3"), None);
    let ascii = card(&simple_egress(false, &["claude-3"], false, &["small"]));
    assert!(
        ascii
            .rows
            .contains(&row("model", "claude-3", Emphasis::Monospace))
    );
}

#[test]
fn same_set_confusable_pairs_are_flagged() {
    // The second `а` is U+0430 CYRILLIC SMALL LETTER A.
    let confusable = card(&simple_egress(
        false,
        &["claude", "clаude"],
        false,
        &["small"],
    ));
    let flags: Vec<_> = confusable
        .rows
        .iter()
        .filter(|r| r.value.contains("looks like:"))
        .collect();
    assert_eq!(flags.len(), 2);
    assert_eq!(flags[0].emphasis, Emphasis::Warning);
    assert_eq!(flags[0].value, "“claude” looks like: “clаude”");
    let distinct = card(&simple_egress(false, &["m1", "m2"], false, &["small"]));
    assert!(
        distinct
            .rows
            .iter()
            .all(|r| !r.value.contains("looks like:"))
    );
    // NFKC folds a fullwidth lookalike; a combining mark on a mapped letter
    // keeps the Character unmapped, as Swift's Character map does.
    let fullwidth = card(&simple_egress(false, &["m1", "ｍ1"], false, &["small"]));
    assert_eq!(
        fullwidth
            .rows
            .iter()
            .filter(|r| r.value.contains("looks like:"))
            .count(),
        2
    );
    let marked = card(&simple_egress(
        false,
        &["ao", "аo\u{301}"],
        false,
        &["small"],
    ));
    assert!(marked.rows.iter().all(|r| !r.value.contains("looks like:")));
}

#[test]
fn provider_and_endpoint_host_carry_the_escape_twin() {
    let rows = card(&egress(
        "аnthropic",
        false,
        "аpi.example.com",
        false,
        &["m"],
        false,
        &["small"],
    ))
    .rows;
    for (label, value, escaped) in [
        ("provider", "аnthropic", "\\u{430}nthropic"),
        ("endpoint host", "аpi.example.com", "\\u{430}pi.example.com"),
    ] {
        assert!(rows.contains(&row(label, value, Emphasis::MonospaceNonAscii)));
        assert!(rows.contains(&row(
            label,
            &format!("contains non-ASCII characters — exact scalars: {escaped}"),
            Emphasis::Warning
        )));
    }
}

// --- GrantSetLevelRows and the Approve title ------------------------------------

fn plane(records: Vec<GrantBaselineRecord>, rebuilt: bool) -> GrantPlaneBaseline {
    GrantPlaneBaseline {
        last_signed_seq: 7,
        records,
        refresh_interval_secs: None,
        last_issued_at_unix: None,
        rebuilt_from_anchor_at_seq: rebuilt.then_some(7),
        revoked_ids: None,
    }
}

fn admission_request(id: &str) -> Grants {
    let request = serde_json::json!({
        "version": 5, "ceremony_id": "t", "installed_epoch": 0,
        "existing": [], "new": [{"endpoint_id": "11".repeat(32)}], "relays": [],
        "grants": {"op": "replace", "installed_seq": 7, "records": [{
            "grant_id": id, "subject_user": subject(), "seat_device_uuid": seat(),
            "class": "ssh-admission",
            "binding": {"dialer_device_uuids": [seat()], "target_services": ["ssh"]},
            "not_before_unix": T0, "expires_at_unix": T0 + 3_600, "human_in_loop": false,
        }]},
    });
    decode_request(&serde_json::to_vec(&request).unwrap())
        .unwrap()
        .grants
}

#[test]
fn the_set_level_rows_and_headers_render_the_contract() {
    assert_eq!(seq_row(7, 8), "Grant set: sequence 7 → 8");
    assert_eq!(SCOPE_ROW, "Complete for: the whole fleet (every seat)");
    assert_eq!(UNTOUCHED_ROW, "Grant plane: not touched by this ceremony");
    assert_eq!(revoked_header(3), "Revoked by this ceremony (3)");
    assert_eq!(reissued_header(2), "Reissued by this ceremony (2)");
    assert_eq!(added_header(4), "Added by this ceremony (4)");
    assert_eq!(changed_header(1), "Changed by this ceremony (1)");
    assert_eq!(
        REBUILT_BANNER,
        "This phone's grant inventory was rebuilt — removals cannot be shown. Every requested \
         grant reads as an addition; compare against the fleet's installed set before approving."
    );
}

#[test]
fn the_approve_title_carries_the_counts() {
    let prior = |id: &str| {
        let mut r = admission(T0 + 3_600, None, false);
        r.grant_id = id.into();
        r
    };
    let baseline = plane(
        vec![prior("adm-keep"), prior("adm-gone"), prior("adm-move")],
        false,
    );
    let diff = GrantDiff::compute(Some(&baseline), None, &admission_request("adm-new"));
    assert_eq!(
        approve_title(12, Some(&diff)),
        "Approve & sign epoch 12 · grant set sequence 8 — 1 added, 3 REVOKED"
    );
    let untouched = GrantDiff::compute(Some(&baseline), None, &Grants::None);
    assert_eq!(
        approve_title(12, Some(&untouched)),
        "Approve & sign epoch 12"
    );
    assert_eq!(approve_title(12, None), "Approve & sign epoch 12");
    let rebuilt_revoke = GrantDiff::compute(
        Some(&plane(vec![], true)),
        None,
        &Grants::Replace(GrantsReplace {
            installed_seq: 7,
            refresh_interval_secs: None,
            records: vec![],
        }),
    );
    assert_eq!(
        approve_title(12, Some(&rebuilt_revoke)),
        "Approve & sign epoch 12 · grant set sequence 8 — ALL grants REVOKED (prior count unknown)"
    );
    // GrantReissueTests: a reissue counts once, beside the rest.
    let carried = prior("adm-1");
    let unchanged = GrantDiff::compute(
        Some(&plane(vec![carried], false)),
        None,
        &admission_request("adm-1"),
    );
    assert_eq!(
        approve_title(12, Some(&unchanged)),
        "Approve & sign epoch 12 · grant set sequence 8 — inventory unchanged"
    );
}

#[test]
fn the_reissue_titles_read_as_ios_writes_them() {
    let old = admission(T0 + 30 * DAY, None, false);
    let mut old = old;
    old.grant_id = "adm-1".into();
    let mut renewed = old.clone();
    renewed.grant_id = "adm-2".into();
    renewed.not_before_unix += 30 * DAY;
    renewed.expires_at_unix += 30 * DAY;
    let reissue = crate::grant_diff::diff_of(vec![old.clone()], &[renewed.clone()], None);
    assert_eq!(
        approve_title(12, Some(&reissue)),
        "Approve & sign epoch 12 · grant set sequence 8 — 1 reissued"
    );
    let mut other = old.clone();
    other.grant_id = "adm-gone".into();
    other.seat_device_uuid = fixture_uuid("rs-c");
    let mut added = old.clone();
    added.grant_id = "adm-new".into();
    added.subject_user = fixture_uuid("user-2");
    let mixed = crate::grant_diff::diff_of(vec![old, other], &[renewed, added], None);
    assert_eq!(
        approve_title(12, Some(&mixed)),
        "Approve & sign epoch 12 · grant set sequence 8 — 1 added, 1 REVOKED, 1 reissued"
    );
}

// --- GrantDurationText -------------------------------------------------------------

#[test]
fn durations_read_as_ios_writes_them() {
    for (seconds, text) in [
        (90 * DAY, "90 days"),
        (DAY, "1 day"),
        (3_600, "1 hour"),
        (45, "45 s"),
        (0, "0 s"),
        (7_596_786, "about 87 days 22 hours"),
        (7_159_986, "about 82 days 20 hours"),
        (17_428, "about 4 hours 50 min"),
        (6_480_293, "about 75 days"),
        (26 * 3_600, "1 day 2 hours"),
        (90, "1 min 30 s"),
    ] {
        assert_eq!(duration_text(seconds), text, "{seconds}");
    }
}

// --- NewMemberCopyTests and the membership strings -------------------------------

const ENDPOINT_HEAD: &str = "0123456789abcdef";
const KEY_HEAD: &str = "1a2b3c4d5e6f7a8b";

fn endpoint() -> String {
    format!("{ENDPOINT_HEAD}{}", "22".repeat(24))
}

fn key() -> String {
    format!("{KEY_HEAD}{}", "c1".repeat(24))
}

#[test]
fn the_new_member_lines_read_as_ruled() {
    assert_eq!(
        capability_line(Some(&key())),
        "Capability key 1a2b3c4d5e6f7a8b…"
    );
    assert_eq!(
        capability_line(None),
        "No capability key. Other machines will refuse requests issued in this member's name \
         for their audit logs, model lists or inference. It can still connect as a member and \
         use granted access."
    );
    assert_eq!(capability_line(Some("")), NO_CAPABILITY_KEY);
    let upper = format!("ABCDEF0123456789{}", "C1".repeat(24));
    assert_eq!(
        capability_line(Some(&upper)),
        "Capability key ABCDEF0123456789…"
    );
    assert_eq!(endpoint_line(&endpoint()), "endpoint 0123456789abcdef…");
    let new = format!("fedcba9876543210{}", "44".repeat(24));
    assert_eq!(
        endpoint_change_line(&endpoint(), &new),
        "0123456789abcdef… → fedcba9876543210…"
    );
    assert_eq!(
        new_machine_heading(false),
        "New machine — keys match no current member"
    );
    assert_eq!(
        new_machine_heading(true),
        "Re-added machine — endpoint matches a removed member"
    );
    assert_eq!(
        readd_line("odin", ReaddKeyChange::Dropped),
        "Same endpoint as odin, which this request removes. That member held a capability key; \
         this one holds none, so the key is dropped."
    );
    assert_eq!(
        readd_line("odin", ReaddKeyChange::Replaced),
        "Same endpoint as odin, which this request removes. That member held a different \
         capability key, so the key is replaced."
    );
    assert_eq!(
        readd_line("odin", ReaddKeyChange::Added),
        "Same endpoint as odin, which this request removes. That member held no capability key; \
         this one holds one, so a key is added."
    );
}

#[test]
fn an_imported_member_reaches_its_lines_through_decode_and_diff() {
    let request = format!(
        r#"{{"version": 5, "ceremony_id": "c-row", "installed_epoch": 0, "grants": {{"op": "none"}}, "existing": [], "relays": [], "new": [{{"endpoint_id": "{}", "capability_pubkey": "{}", "proposed_petname": "relay"}}, {{"endpoint_id": "{}"}}]}}"#,
        endpoint(),
        key(),
        "33".repeat(32)
    );
    let request = decode_request(request.as_bytes()).unwrap();
    let diff = MembershipDiff::compute(None, &[], &request.new, &[]);
    let lines: Vec<_> = diff
        .new_members
        .iter()
        .map(|row| capability_line(row.capability_pubkey_hex.as_deref()))
        .collect();
    assert_eq!(
        lines,
        ["Capability key 1a2b3c4d5e6f7a8b…", NO_CAPABILITY_KEY]
    );
    assert_eq!(
        endpoint_line(&diff.new_members[0].endpoint_id_hex),
        "endpoint 0123456789abcdef…"
    );
}

#[test]
fn a_member_detail_is_its_fragment_and_four_words() {
    let uuid = fixture_uuid("relay");
    let detail = identity_detail(&uuid);
    let words = detail.split(" · ").last().unwrap();
    assert!(detail.starts_with('…'));
    assert_eq!(words.split('-').count(), 4);
    assert_eq!(
        detail,
        format!(
            "…{} · {}",
            &uuid[24..],
            proxenos_mesh_cert::confirmation_words(&uuid).unwrap()
        )
    );
    // A name that is not a canonical uuid has no words.
    assert_eq!(identity_detail("mac"), "…mac");
}

#[test]
fn the_readd_follows_the_key_on_the_removed_endpoint() {
    let removed = |key: Option<&str>| vec![Member::new(&fixture_uuid("gone"), &endpoint(), key)];
    let row = |key: Option<&str>| {
        MembershipDiff::compute(None, &[], &[NewMember::new(&endpoint(), key, None)], &[])
            .new_members
            .remove(0)
    };
    let other = "d1".repeat(32);
    let cases = [
        (Some(key()), None, Some(ReaddKeyChange::Dropped)),
        (
            Some(key()),
            Some(other.clone()),
            Some(ReaddKeyChange::Replaced),
        ),
        (None, Some(other), Some(ReaddKeyChange::Added)),
        (Some(key()), Some(key().to_uppercase()), None),
        (None, None, None),
    ];
    for (prior, new, expected) in cases {
        let removed = removed(prior.as_deref());
        let found = endpoint_readd(&row(new.as_deref()), &removed).map(|(_, change)| change);
        assert_eq!(found, expected, "{prior:?} → {new:?}");
    }
    // An empty key on the row reads as none.
    let removed = removed(Some(&key()));
    let mut keyless = row(None);
    keyless.capability_pubkey_hex = Some(String::new());
    assert_eq!(
        endpoint_readd(&keyless, &removed).map(|(_, c)| c),
        Some(ReaddKeyChange::Dropped)
    );
}

// --- ApprovalCopyTests -------------------------------------------------------------

#[test]
fn each_baseline_state_reads_as_ruled() {
    let all_new = "Only an all-new request (an identity reset) can sign.";
    let intact = BaselineHealth::Intact {
        last_signed_epoch: 11,
        member_count: 5,
    };
    assert_eq!(intact.title(), "Baseline intact");
    assert_eq!(intact.line(), "Epoch 11, 5 members — will sign epoch 12.");
    let recovered = BaselineHealth::Recovered {
        last_signed_epoch: 11,
    };
    assert_eq!(recovered.title(), "Baseline recovered");
    assert_eq!(
        recovered.line(),
        format!("Epoch 11 was recovered from its anchor; the member list was not. {all_new}")
    );
    assert_eq!(BaselineHealth::Lost.title(), "Baseline lost");
    assert_eq!(
        BaselineHealth::Lost.line(),
        format!("This phone has no record of what it last signed. {all_new}")
    );
    assert_eq!(BaselineHealth::Unreadable.title(), "Baseline unreadable");
    assert_eq!(
        BaselineHealth::Unreadable.line(),
        format!("This phone can't read what it last signed. {all_new}")
    );
    assert_eq!(
        proxenos_root_ceremony::RESTORE_BADGE_TITLE,
        "Restored from a backup?"
    );
    assert_eq!(
        proxenos_root_ceremony::RESTORE_BADGE_LINE,
        "Enter the fleet's installed epoch and grant-set sequence, read from a seat you trust. \
         The app never guesses."
    );
    let details = proxenos_root_ceremony::RESTORE_BADGE_DETAILS;
    assert!(details.contains("the app never guesses"));
    assert!(details.contains("stale tombstones and a stale grant record"));
}

#[test]
fn the_validity_line_names_the_window_and_its_end() {
    let now = 1_791_763_200;
    assert_eq!(
        member_cert_validity_line(30 * DAY, now),
        "Member certificates: valid 30 days, until 2026-11-11 (UTC)."
    );
    assert_eq!(
        member_cert_validity_line(90 * DAY, now),
        "Member certificates: valid 90 days, until 2027-01-10 (UTC)."
    );
}

// --- The screen -----------------------------------------------------------------------

fn values(rows: &[ScreenRow]) -> Vec<&str> {
    rows.iter().map(|r| r.value.as_str()).collect()
}

/// Every entry kind in the iOS screen's order: refusals, validity,
/// new members (with the petname field and collision), removed, endpoint
/// change with key-binding words, capability-key rows, the unchanged count,
/// relays, then the grant plane and the Approve title.
#[test]
fn the_screen_reads_in_order() {
    let keep = fixture_uuid("keep");
    let gone = fixture_uuid("gone");
    let moved = fixture_uuid("moved");
    let keyed = fixture_uuid("keyed");
    let fill = |f: &str| f.repeat(32);
    let baseline = Baseline {
        last_signed_epoch: 4,
        members: vec![
            Member::new(&keep, &fill("11"), Some(&fill("c1"))),
            Member::new(&gone, &fill("22"), Some(&fill("c2"))),
            Member::new(&moved, &fill("33"), Some(&fill("c3"))),
            Member::new(&keyed, &fill("44"), None),
        ],
        signed_request_digests: BTreeMap::new(),
        relays: Some(vec![StoredRelay {
            name: "old".into(),
            url: "https://old.example.com".into(),
            region: None,
        }]),
        petnames: Some(BTreeMap::from([(gone.clone(), "frigg".to_owned())])),
        tombstones: None,
        grants: None,
        known_user_ids: None,
    };
    let existing = [
        ExistingMember::new(&keep, &fill("11"), Some(&fill("c1"))),
        ExistingMember::new(&moved, &fill("55"), Some(&fill("c3"))),
        ExistingMember::new(&keyed, &fill("44"), Some(&fill("c4"))),
    ];
    let new = [NewMember::new(&fill("22"), None, Some("frigg"))];
    let relays = [Relay {
        name: "fsn1".into(),
        url: "https://fsn1.example.com".into(),
        region: Some("eu".into()),
    }];
    let request = proxenos_root_ceremony::CeremonyRequest {
        version: 5,
        ceremony_id: "s".into(),
        installed_epoch: 4,
        existing: existing.to_vec(),
        new: new.to_vec(),
        relays: relays.to_vec(),
        grants: Grants::None,
    };
    let membership = MembershipDiff::compute(Some(&baseline), &existing, &new, &relays);
    let grants = GrantDiff::compute(None, None, &Grants::None);
    let allocated = [fixture_uuid("fresh")];
    let refusals = ["a refusal".to_owned()];
    let screen = approval_screen(&ScreenInput {
        request: &request,
        baseline: Some(&baseline),
        recovered_baseline: None,
        preflight_refusals: &refusals,
        membership: Some(&membership),
        grants: Some(&grants),
        allocated_new_uuids: &allocated,
        now_unix: 1_791_763_200,
        pending_epoch: Some(5),
    });
    let words = |e: &str, c: &str| {
        let e: [u8; 32] = hex(e);
        let c: [u8; 32] = hex(c);
        proxenos_mesh_cert::key_binding_confirmation_words(&e, &c)
    };
    let row = |label, value: &str, emphasis| {
        ScreenEntry::Row(ScreenRow {
            label,
            value: value.into(),
            emphasis,
        })
    };
    let srow = |label, value: String, emphasis| ScreenRow {
        label,
        value,
        emphasis,
    };
    let expected = vec![
        row("refusal", "a refusal", ScreenEmphasis::Refusal),
        row(
            "validity",
            "Member certificates: valid 90 days, until 2027-01-10 (UTC).",
            ScreenEmphasis::Footnote,
        ),
        ScreenEntry::Block {
            kind: BlockKind::NewMember,
            rows: vec![
                srow(
                    "heading",
                    new_machine_heading(true).into(),
                    ScreenEmphasis::Heading,
                ),
                srow(
                    "enrolls as",
                    format!("Will enroll as {}", identity_detail(&allocated[0])),
                    ScreenEmphasis::Mono,
                ),
                srow("endpoint", endpoint_line(&fill("22")), ScreenEmphasis::Mono),
                srow(
                    "capability key",
                    NO_CAPABILITY_KEY.into(),
                    ScreenEmphasis::NoKey,
                ),
                srow(
                    "re-add",
                    readd_line("frigg", ReaddKeyChange::Dropped),
                    ScreenEmphasis::Warning,
                ),
            ],
        },
        ScreenEntry::PetnameField {
            index: 0,
            initial: "frigg".into(),
            placeholder: "Petname (your local name — optional)",
        },
        row(
            "petname collision",
            &format!(
                "Proposed name “frigg” is already borne by current member {} — legitimate if \
                 intended (e.g. odin-old beside odin); edit above otherwise.",
                identity_detail(&gone)
            ),
            ScreenEmphasis::Footnote,
        ),
        ScreenEntry::Block {
            kind: BlockKind::Removed,
            rows: vec![
                srow("name", "frigg".into(), ScreenEmphasis::Heading),
                srow("identity", identity_detail(&gone), ScreenEmphasis::Mono),
            ],
        },
        ScreenEntry::Block {
            kind: BlockKind::EndpointChanged,
            rows: vec![
                srow(
                    "name",
                    format!("…{}", &moved[24..]),
                    ScreenEmphasis::Heading,
                ),
                srow(
                    "endpoint change",
                    endpoint_change_line(&fill("33"), &fill("55")),
                    ScreenEmphasis::Mono,
                ),
                srow(
                    "was",
                    format!("was: {}", words(&fill("33"), &fill("c3"))),
                    ScreenEmphasis::Mono,
                ),
                srow(
                    "now",
                    format!("now: {}", words(&fill("55"), &fill("c3"))),
                    ScreenEmphasis::Mono,
                ),
            ],
        },
        ScreenEntry::Block {
            kind: BlockKind::CapabilityKeyAdded,
            rows: vec![
                srow(
                    "name",
                    format!("…{} — capability key added", &keyed[24..]),
                    ScreenEmphasis::Heading,
                ),
                srow(
                    "capability key",
                    format!("{}…", &fill("c4")[..16]),
                    ScreenEmphasis::Mono,
                ),
                srow(
                    "now",
                    format!("now: {}", words(&fill("44"), &fill("c4"))),
                    ScreenEmphasis::Mono,
                ),
            ],
        },
        row("unchanged", "1 unchanged", ScreenEmphasis::Secondary),
        ScreenEntry::Block {
            kind: BlockKind::RelayAuthorized,
            rows: vec![
                srow(
                    "relay",
                    "Relay authorized — fsn1".into(),
                    ScreenEmphasis::Heading,
                ),
                srow(
                    "url",
                    "https://fsn1.example.com  (eu)".into(),
                    ScreenEmphasis::Mono,
                ),
            ],
        },
        ScreenEntry::Block {
            kind: BlockKind::RelayDeauthorized,
            rows: vec![
                srow(
                    "relay",
                    "Relay de-authorized — old".into(),
                    ScreenEmphasis::Heading,
                ),
                srow(
                    "url",
                    "https://old.example.com".into(),
                    ScreenEmphasis::Mono,
                ),
            ],
        },
        row("grant plane", UNTOUCHED_ROW, ScreenEmphasis::Secondary),
        row("approve", "Approve & sign epoch 5", ScreenEmphasis::Action),
    ];
    assert_eq!(screen, expected);
}

fn hex(value: &str) -> [u8; 32] {
    let bytes: Vec<u8> = (0..value.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&value[i..i + 2], 16).unwrap())
        .collect();
    bytes.try_into().unwrap()
}

/// The grant plane's entries: set rows, the rebuilt banner, the
/// revoke-everything toggle, each section header and its cards.
#[test]
fn the_grant_plane_reads_in_order() {
    let prior = |id: &str| {
        let mut r = admission(T0 + 3_600, None, false);
        r.grant_id = id.into();
        r
    };
    let request = proxenos_root_ceremony::CeremonyRequest {
        version: 5,
        ceremony_id: "g".into(),
        installed_epoch: 0,
        existing: vec![],
        new: vec![],
        relays: vec![],
        grants: Grants::None,
    };
    let revoke_all = GrantDiff::compute(
        Some(&plane(vec![prior("adm-1"), prior("adm-2")], false)),
        None,
        &Grants::Replace(GrantsReplace {
            installed_seq: 7,
            refresh_interval_secs: Some(604_800),
            records: vec![],
        }),
    );
    let screen = approval_screen(&ScreenInput {
        request: &request,
        baseline: None,
        recovered_baseline: None,
        preflight_refusals: &[],
        membership: None,
        grants: Some(&revoke_all),
        allocated_new_uuids: &[],
        now_unix: 0,
        pending_epoch: None,
    });
    let rows: Vec<_> = screen
        .iter()
        .filter_map(|e| match e {
            ScreenEntry::Row(r) => Some(r.clone()),
            _ => None,
        })
        .collect();
    assert_eq!(
        values(&rows),
        [
            "Grant set: sequence 7 → 8",
            "This set declares a refresh cadence of 7 days",
            "Complete for: the whole fleet (every seat)",
            "I understand this ceremony revokes EVERY standing grant (2) — fleet-wide revocation \
             by omission",
            "Revoked by this ceremony (2)",
        ]
    );
    let sections: Vec<_> = screen
        .iter()
        .filter_map(|e| match e {
            ScreenEntry::Card { section, .. } => Some(*section),
            _ => None,
        })
        .collect();
    assert_eq!(sections, [CardSection::Revoked, CardSection::Revoked]);
    let rebuilt = GrantDiff::compute(
        Some(&plane(vec![], true)),
        None,
        &Grants::Replace(GrantsReplace {
            installed_seq: 7,
            refresh_interval_secs: None,
            records: vec![],
        }),
    );
    let screen = approval_screen(&ScreenInput {
        request: &request,
        baseline: None,
        recovered_baseline: None,
        preflight_refusals: &[],
        membership: None,
        grants: Some(&rebuilt),
        allocated_new_uuids: &[],
        now_unix: 0,
        pending_epoch: None,
    });
    let texts: Vec<String> = screen
        .iter()
        .filter_map(|e| match e {
            ScreenEntry::Row(r) => Some(r.value.clone()),
            _ => None,
        })
        .collect();
    assert_eq!(texts[3], REBUILT_BANNER);
    assert_eq!(
        texts[4],
        "I understand this ceremony revokes EVERY standing grant (the rebuilt inventory cannot \
         show the prior count) — fleet-wide revocation by omission"
    );
}
