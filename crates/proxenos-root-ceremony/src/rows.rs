// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! The text a person approves from, exactly as the iOS app shows it.
//!
//! Ported strings, never re-typeset: `GrantDiff.swift`'s `GrantCard` and set
//! rows, `ApprovalRows.swift` and `MembershipRows.swift`'s screen,
//! `NewMemberCopy.swift`, and `ApprovalCopy.swift`'s baseline health copy.
//! A grant card's rows are `{label, value, emphasis}` with the render
//! fixture's closed emphasis set; the screen around them is
//! [`ScreenEntry`]s. Layout, colour, symbols and the typesetting rules
//! (iOS sets rows in a language with no hyphenation, `zxx`) are the view's.

use std::collections::{BTreeMap, BTreeSet};

use serde::Serialize;
use unicode_normalization::UnicodeNormalization;
use unicode_segmentation::UnicodeSegmentation;

use crate::baseline::{Baseline, GrantBaselineRecord, Member, StoredBinding};
use crate::diff::{GrantDiff, MembershipDiff, NewRow, SetChange};
use crate::engine::DEFAULT_VALIDITY_SECONDS;
use crate::request::{CeremonyRequest, GrantClass};
use crate::text;

/// How a grant-card row is drawn: the render fixture's closed vocabulary.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Emphasis {
    /// Plain text.
    Plain,
    /// A verbatim free-form value, monospaced.
    Monospace,
    /// A verbatim value carrying non-ASCII scalars; the view paints them in
    /// the alarm colour and the exact-scalars warning row follows.
    #[serde(rename = "monospaceNonASCII")]
    MonospaceNonAscii,
    /// A class badge.
    Badge,
    /// An affirmative wildcard bit, never an empty list.
    AnyBadge,
    /// The dynamic-pointer row, unlike any list row.
    DynamicPointer,
    /// A warning.
    Warning,
    /// An OpenSSH fingerprint, laid out by [`fingerprint_chunks`].
    Fingerprint,
}

/// One grant-card row.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Row {
    /// What the row is.
    pub label: String,
    /// What it says.
    pub value: String,
    /// How it is drawn.
    pub emphasis: Emphasis,
}

fn row(label: &str, value: impl Into<String>, emphasis: Emphasis) -> Row {
    Row {
        label: label.to_owned(),
        value: value.into(),
        emphasis,
    }
}

/// The seat line: the local petname (if any), the uuid's last twelve
/// characters, and its four confirmation words, all from the phone's own
/// side.
pub fn seat_line(petnames: &BTreeMap<String, String>, uuid: &str) -> String {
    let fragment = format!("…{}", suffix(uuid, 12));
    let words = proxenos_mesh_cert::confirmation_words(uuid)
        .map(|w| format!(" · {w}"))
        .unwrap_or_default();
    match petnames.get(uuid) {
        Some(petname) => format!("{petname} · {fragment}{words}"),
        None => format!("{fragment}{words}"),
    }
}

/// Swift's `value.suffix(n)`: the last `n` Characters.
fn suffix(value: &str, n: usize) -> &str {
    let count = value.graphemes(true).count();
    match value.grapheme_indices(true).nth(count.saturating_sub(n)) {
        Some((start, _)) if count > n => &value[start..],
        _ => value,
    }
}

/// One grant card: the exact rows the approver reads.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct GrantCard {
    /// The rows, in order.
    pub rows: Vec<Row>,
}

/// The long-lived badge's threshold: more than half the class's ceiling.
/// `None` for a class this build does not know (no badge).
pub fn long_lived_threshold_seconds(grant_class: &str) -> Option<u64> {
    GrantClass::from_wire(grant_class).map(|class| class.max_validity_secs() / 2)
}

impl GrantCard {
    /// The card for `record`, named from `petnames`.
    pub fn new(
        record: &GrantBaselineRecord,
        petnames: &BTreeMap<String, String>,
        is_new_user: bool,
        previously_revoked_at_seq: Option<u64>,
    ) -> Self {
        let mut rows = vec![
            row("grant", &record.grant_id, Emphasis::Monospace),
            row("class", &record.grant_class, Emphasis::Badge),
            row(
                "seat",
                seat_line(petnames, &record.seat_device_uuid),
                Emphasis::Monospace,
            ),
            row(
                "subject",
                format!(
                    "user {} — any principal, including agents",
                    record.subject_user
                ),
                Emphasis::Plain,
            ),
        ];
        if is_new_user {
            rows.push(row(
                "subject",
                "NEW user identifier — first appearance on this phone",
                Emphasis::Warning,
            ));
        }
        rows.push(row(
            "window",
            window_text(record.not_before_unix, record.expires_at_unix),
            Emphasis::Plain,
        ));
        let window = record
            .expires_at_unix
            .saturating_sub(record.not_before_unix);
        if let Some(threshold) = long_lived_threshold_seconds(&record.grant_class)
            .filter(|threshold| window > *threshold)
        {
            rows.push(row(
                "window",
                format!(
                    "LONG-LIVED — over half the {} ceiling ({})",
                    record.grant_class,
                    duration_text(threshold * 2)
                ),
                Emphasis::Warning,
            ));
        }
        // An allowance: an ssh-signing record marked human-in-loop, the one
        // class a human approval can satisfy.
        let is_allowance =
            record.human_in_loop && matches!(record.binding, StoredBinding::SshSigning { .. });
        let budget = match (record.use_count, is_allowance) {
            (Some(uses), _) => format!("{uses} uses — spent per ATTEMPT, not per request"),
            (None, true) => "Unbounded — asks are not capped; unanswered asks slow down".to_owned(),
            (None, false) => "Unbounded".to_owned(),
        };
        rows.push(row("budget", budget, Emphasis::Plain));
        if is_allowance {
            let spend = if record.use_count.is_some() {
                "; each ask spends a use, answered or not"
            } else {
                ""
            };
            rows.push(row(
                "human in loop",
                format!(
                    "An allowance: each use needs a user-verified human approval at this seat, by \
                     any factor enrolled there, asked only for sandboxes the owner allowed to \
                     ask{spend}. Unanswered or declined → refused. Other seats' requests → \
                     refused. At audit posture: proceeds without asking, logged."
                ),
                Emphasis::Warning,
            ));
        } else if record.human_in_loop {
            rows.push(row(
                "human in loop",
                "Requires a live human decision per use — no channel exists yet, so this grant \
                 DENIES until one does",
                Emphasis::Warning,
            ));
        } else {
            rows.push(row(
                "human in loop",
                "No per-use human decision required",
                Emphasis::Plain,
            ));
        }
        if let Some(seq) = previously_revoked_at_seq {
            rows.push(row(
                "history",
                format!("Previously revoked at set sequence {seq} — re-approving re-arms it"),
                Emphasis::Warning,
            ));
        }
        rows.extend(binding_rows(&record.binding, petnames));
        Self { rows }
    }
}

fn binding_rows(binding: &StoredBinding, petnames: &BTreeMap<String, String>) -> Vec<Row> {
    let mut rows = Vec::new();
    match binding {
        StoredBinding::SshAdmission {
            dialer_device_uuids,
            target_services,
        } => {
            for dialer in dialer_device_uuids {
                rows.push(row(
                    "dialer",
                    seat_line(petnames, dialer),
                    Emphasis::Monospace,
                ));
            }
            rows.extend(verbatim_list_rows("target service", target_services));
        }
        StoredBinding::SshSigning {
            allow_self_requester,
            requester_device_uuids,
            key_fingerprints,
            kinds,
            any_user,
            users,
            any_destination,
            dest_hostkey_fingerprints,
            allow_unbound_destination,
            sshsig_namespaces,
        } => {
            if *allow_self_requester {
                rows.push(row(
                    "requester",
                    "the seat itself (self-requester)",
                    Emphasis::Plain,
                ));
            }
            for requester in requester_device_uuids {
                rows.push(row(
                    "requester",
                    seat_line(petnames, requester),
                    Emphasis::Monospace,
                ));
            }
            for fingerprint in key_fingerprints {
                rows.push(row("key", fingerprint, Emphasis::Fingerprint));
            }
            rows.extend(verbatim_list_rows("kind", kinds));
            if *any_user {
                rows.push(row("users", "ANY user", Emphasis::AnyBadge));
            } else {
                rows.extend(verbatim_list_rows("user", users));
            }
            if *any_destination {
                rows.push(row("destination", "ANY destination", Emphasis::AnyBadge));
            }
            for fingerprint in dest_hostkey_fingerprints {
                rows.push(row("destination", fingerprint, Emphasis::Fingerprint));
            }
            if *allow_unbound_destination {
                rows.push(row(
                    "destination",
                    "UNBOUND destination allowed — no host-key binding",
                    Emphasis::AnyBadge,
                ));
            }
            rows.extend(verbatim_list_rows("sshsig namespace", sshsig_namespaces));
        }
        StoredBinding::InferenceEgress {
            provider_scopes,
            any_request_class,
            request_classes,
        } => {
            let providers: Vec<String> =
                provider_scopes.iter().map(|s| s.provider.clone()).collect();
            let hosts: Vec<String> = provider_scopes
                .iter()
                .filter(|s| !s.any_endpoint_host)
                .map(|s| s.endpoint_host.clone())
                .collect();
            for scope in provider_scopes {
                rows.extend(verbatim_value_rows("provider", &scope.provider, &providers));
                if scope.any_endpoint_host {
                    rows.push(row(
                        "endpoint host",
                        "ANY endpoint host",
                        Emphasis::AnyBadge,
                    ));
                } else {
                    rows.extend(verbatim_value_rows(
                        "endpoint host",
                        &scope.endpoint_host,
                        &hosts,
                    ));
                }
                if scope.any_model {
                    if *any_request_class {
                        rows.push(row("models", "ANY model", Emphasis::AnyBadge));
                    } else {
                        // The dynamic pointer: coverage rides whatever the
                        // seat's live table labels with these classes.
                        let classes = request_classes
                            .iter()
                            .map(|c| format!("*{c}*"))
                            .collect::<Vec<_>>()
                            .join(" or ");
                        rows.push(row(
                            "models",
                            format!(
                                "▶ MODELS: DYNAMIC — whatever models this seat now or later \
                                 labels {classes}"
                            ),
                            Emphasis::DynamicPointer,
                        ));
                    }
                } else {
                    rows.extend(verbatim_list_rows("model", &scope.models));
                }
            }
            if *any_request_class {
                rows.push(row(
                    "request classes",
                    "ANY request class",
                    Emphasis::AnyBadge,
                ));
            } else if !request_classes.is_empty() {
                rows.extend(verbatim_list_rows("request class", request_classes));
            }
        }
    }
    rows
}

fn verbatim_list_rows(label: &str, values: &[String]) -> Vec<Row> {
    values
        .iter()
        .flat_map(|value| verbatim_value_rows(label, value, values))
        .collect()
}

fn verbatim_value_rows(label: &str, value: &str, peers: &[String]) -> Vec<Row> {
    let mut rows = Vec::new();
    if let Some(twin) = escaped_twin(value) {
        rows.push(row(label, value, Emphasis::MonospaceNonAscii));
        rows.push(row(
            label,
            format!("contains non-ASCII characters — exact scalars: {twin}"),
            Emphasis::Warning,
        ));
    } else {
        rows.push(row(label, value, Emphasis::Monospace));
    }
    if let Some(lookalike) = confusable_peer(value, peers) {
        rows.push(row(
            label,
            format!("“{value}” looks like: “{lookalike}”"),
            Emphasis::Warning,
        ));
    }
    rows
}

/// Every scalar outside printable ASCII as `\u{…}` (uppercase hex, no
/// padding), or `None` when the value is printable ASCII.
pub fn escaped_twin(value: &str) -> Option<String> {
    let mut escaped = String::new();
    let mut non_ascii = false;
    for c in value.chars() {
        if (' '..='~').contains(&c) {
            escaped.push(c);
        } else {
            non_ascii = true;
            escaped.push_str(&format!("\\u{{{:X}}}", c as u32));
        }
    }
    non_ascii.then_some(escaped)
}

/// Swift's `String ==`: canonical equivalence.
fn swift_eq(a: &str, b: &str) -> bool {
    a == b || a.nfc().eq(b.nfc())
}

/// A different member of `set` whose confusability skeleton matches
/// `value`'s: a best-effort tripwire, not a completeness claim.
pub fn confusable_peer<'a>(value: &str, set: &'a [String]) -> Option<&'a str> {
    let skeleton = confusable_skeleton(value);
    set.iter()
        .find(|peer| !swift_eq(peer, value) && swift_eq(&confusable_skeleton(peer), &skeleton))
        .map(String::as_str)
}

/// NFKC, then each scalar lowercased on its own (Swift's `lowercased()`
/// has no final-sigma context), then each single-scalar Character mapped
/// through the homoglyph table (a Character of several scalars never
/// matches it, as in Swift).
fn confusable_skeleton(value: &str) -> String {
    let lowered: String = value.nfkc().flat_map(char::to_lowercase).collect();
    lowered
        .graphemes(true)
        .map(|grapheme| {
            let mut chars = grapheme.chars();
            match (chars.next(), chars.next()) {
                (Some(c), None) => homoglyph(c).map_or_else(|| grapheme.to_owned(), String::from),
                _ => grapheme.to_owned(),
            }
        })
        .collect()
}

fn homoglyph(c: char) -> Option<char> {
    Some(match c {
        // Cyrillic lowercase lookalikes.
        'а' => 'a',
        'е' => 'e',
        'о' => 'o',
        'р' => 'p',
        'с' => 'c',
        'х' => 'x',
        'у' => 'y',
        'і' => 'i',
        'ѕ' => 's',
        'ј' => 'j',
        'ԁ' => 'd',
        'ь' => 'b',
        // Greek lowercase lookalikes.
        'ο' => 'o',
        'α' => 'a',
        'ν' => 'v',
        'ι' => 'i',
        'κ' => 'k',
        'τ' => 't',
        'ρ' => 'p',
        'η' => 'n',
        // Same-script classics.
        '0' => 'o',
        '1' => 'l',
        _ => return None,
    })
}

/// A fingerprint's display segments: the prefix through the first `:`,
/// then chunks of four Characters. They concatenate to exactly `value`.
pub fn fingerprint_chunks(value: &str) -> Vec<String> {
    let graphemes: Vec<&str> = value.graphemes(true).collect();
    let mut segments = Vec::new();
    let rest = match graphemes.iter().position(|g| *g == ":") {
        Some(colon) => {
            segments.push(graphemes[..=colon].concat());
            &graphemes[colon + 1..]
        }
        None => &graphemes[..],
    };
    for chunk in rest.chunks(4) {
        segments.push(chunk.concat());
    }
    segments
}

/// `2027-01-15 12:00 UTC → 2027-01-15 13:00 UTC (1 hour)`.
pub fn window_text(not_before: u64, expires_at: u64) -> String {
    format!(
        "{} → {} ({})",
        date_text(not_before),
        date_text(expires_at),
        duration_text(expires_at.saturating_sub(not_before))
    )
}

/// The last instant Foundation's `DateFormatter` renders (measured with
/// Swift 6.4.2, 2026-12-16); past it the iOS text is empty.
const DATE_TEXT_MAX_UNIX: u64 = 183_882_168_921_600;

/// `yyyy-MM-dd HH:mm 'UTC'`, fixed UTC, proleptic Gregorian, no locale.
pub fn date_text(unix: u64) -> String {
    if unix > DATE_TEXT_MAX_UNIX {
        return String::new();
    }
    let (year, month, day) = civil_from_days(unix / 86_400);
    let seconds = unix % 86_400;
    format!(
        "{year:04}-{month:02}-{day:02} {:02}:{:02} UTC",
        seconds / 3600,
        seconds % 3600 / 60
    )
}

/// `yyyy-MM-dd`, as the member-certificate validity line prints it.
fn day_text(unix: u64) -> String {
    if unix > DATE_TEXT_MAX_UNIX {
        return String::new();
    }
    let (year, month, day) = civil_from_days(unix / 86_400);
    format!("{year:04}-{month:02}-{day:02}")
}

/// The proleptic Gregorian date of `days` after 1970-01-01 (Hinnant's
/// `civil_from_days`, for non-negative days).
fn civil_from_days(days: u64) -> (u64, u64, u64) {
    let z = days + 719_468;
    let era = z / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + u64::from(month <= 2);
    (year, month, day)
}

/// The two largest units, rounded down, prefixed `about` when a remainder
/// was dropped: `87 days 22 hours`, `about 75 days`.
pub fn duration_text(seconds: u64) -> String {
    const UNITS: [(u64, &str, &str); 4] = [
        (86_400, "day", "days"),
        (3_600, "hour", "hours"),
        (60, "min", "min"),
        (1, "s", "s"),
    ];
    let Some(first) = UNITS.iter().position(|(size, ..)| seconds >= *size) else {
        return "0 s".to_owned();
    };
    let mut parts = Vec::new();
    let mut rest = seconds;
    for (size, one, many) in &UNITS[first..(first + 2).min(UNITS.len())] {
        let count = rest / size;
        rest %= size;
        if count > 0 {
            parts.push(format!("{count} {}", if count == 1 { one } else { many }));
        }
    }
    format!(
        "{}{}",
        if rest > 0 { "about " } else { "" },
        parts.join(" ")
    )
}

// --- The set-level rows and the Approve title -------------------------------

/// `Grant set: sequence 7 → 8`.
pub fn seq_row(old_seq: u64, new_seq: u64) -> String {
    format!("Grant set: sequence {old_seq} → {new_seq}")
}

/// The declared cadence, or its absence stated.
pub fn cadence_row(refresh_interval_secs: Option<u64>) -> String {
    match refresh_interval_secs {
        None => "No declared refresh cadence".to_owned(),
        Some(secs) => format!(
            "This set declares a refresh cadence of {}",
            duration_text(secs)
        ),
    }
}

/// The scope, stated affirmatively.
pub const SCOPE_ROW: &str = "Complete for: the whole fleet (every seat)";

/// Op `none`.
pub const UNTOUCHED_ROW: &str = "Grant plane: not touched by this ceremony";

/// The banner while the inventory was rebuilt from the anchor.
pub const REBUILT_BANNER: &str = "This phone's grant inventory was rebuilt — removals cannot be \
                                  shown. Every requested grant reads as an addition; compare \
                                  against the fleet's installed set before approving.";

/// `Revoked by this ceremony (N)`.
pub fn revoked_header(count: usize) -> String {
    format!("Revoked by this ceremony ({count})")
}

/// `Reissued by this ceremony (N)`.
pub fn reissued_header(count: usize) -> String {
    format!("Reissued by this ceremony ({count})")
}

/// `Added by this ceremony (N)`.
pub fn added_header(count: usize) -> String {
    format!("Added by this ceremony ({count})")
}

/// `Changed by this ceremony (N)`.
pub fn changed_header(count: usize) -> String {
    format!("Changed by this ceremony ({count})")
}

/// The Approve button's title, carrying the grant counts. A reissue counts
/// once, as reissued.
pub fn approve_title(epoch: u64, diff: Option<&GrantDiff>) -> String {
    let base = format!("Approve & sign epoch {epoch}");
    let Some(change) = diff.and_then(|d| d.change.as_ref()) else {
        return base;
    };
    let mut counts = Vec::new();
    if !change.added.is_empty() {
        counts.push(format!("{} added", change.added.len()));
    }
    if !change.revoked.is_empty() {
        counts.push(format!("{} REVOKED", change.revoked.len()));
    }
    if change.revokes_everything && change.revoked.is_empty() {
        counts.push("ALL grants REVOKED (prior count unknown)".to_owned());
    }
    if !change.reissued.is_empty() {
        counts.push(format!("{} reissued", change.reissued.len()));
    }
    if !change.changed.is_empty() {
        counts.push(format!("{} changed", change.changed.len()));
    }
    let summary = if counts.is_empty() {
        "inventory unchanged".to_owned()
    } else {
        counts.join(", ")
    };
    format!("{base} · grant set sequence {} — {summary}", change.new_seq)
}

/// The revoke-everything acknowledgment's text.
pub fn revoke_all_toggle(change: &SetChange, inventory_rebuilt: bool) -> String {
    if inventory_rebuilt {
        "I understand this ceremony revokes EVERY standing grant (the rebuilt inventory cannot \
         show the prior count) — fleet-wide revocation by omission"
            .to_owned()
    } else {
        format!(
            "I understand this ceremony revokes EVERY standing grant ({}) — fleet-wide \
             revocation by omission",
            change.revoked.len()
        )
    }
}

// --- New-member and membership copy ----------------------------------------------

/// The keyless member's line.
pub const NO_CAPABILITY_KEY: &str = "No capability key. Other machines will refuse requests \
                                     issued in this member's name for their audit logs, model \
                                     lists or inference. It can still connect as a member and \
                                     use granted access.";

/// How a re-added endpoint's capability key changes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum ReaddKeyChange {
    /// The removed member held a key; the new one holds none.
    Dropped,
    /// It held a different key.
    Replaced,
    /// It held none; the new one holds one.
    Added,
}

/// The new member's heading.
pub fn new_machine_heading(is_readd: bool) -> &'static str {
    if is_readd {
        "Re-added machine — endpoint matches a removed member"
    } else {
        "New machine — keys match no current member"
    }
}

/// The re-add warning, naming the removed member.
pub fn readd_line(removed_member: &str, change: ReaddKeyChange) -> String {
    let opening = format!("Same endpoint as {removed_member}, which this request removes. ");
    let rest = match change {
        ReaddKeyChange::Dropped => {
            "That member held a capability key; this one holds none, so the key is dropped."
        }
        ReaddKeyChange::Replaced => {
            "That member held a different capability key, so the key is replaced."
        }
        ReaddKeyChange::Added => {
            "That member held no capability key; this one holds one, so a key is added."
        }
    };
    opening + rest
}

/// `Capability key <16 characters>…`, or the keyless line.
pub fn capability_line(capability_pubkey_hex: Option<&str>) -> String {
    match capability_pubkey_hex.filter(|hex| !hex.is_empty()) {
        Some(hex) => format!("Capability key {}…", text::prefix(hex, 16)),
        None => NO_CAPABILITY_KEY.to_owned(),
    }
}

/// `endpoint <16 characters>…`.
pub fn endpoint_line(endpoint_id_hex: &str) -> String {
    format!("endpoint {}…", text::prefix(endpoint_id_hex, 16))
}

/// `<16>… → <16>…`.
pub fn endpoint_change_line(old: &str, new: &str) -> String {
    format!("{}… → {}…", text::prefix(old, 16), text::prefix(new, 16))
}

/// A member's identity detail: the uuid's last twelve characters and its
/// confirmation words.
pub fn identity_detail(uuid: &str) -> String {
    let words = proxenos_mesh_cert::confirmation_words(uuid)
        .map(|w| format!(" · {w}"))
        .unwrap_or_default();
    format!("…{}{words}", suffix(uuid, 12))
}

/// The removed member whose endpoint a new entry re-adds with a different
/// capability key, and how the key changes; the same key, or none on both
/// sides, is a re-enrollment and returns `None`.
pub fn endpoint_readd<'a>(
    row: &NewRow,
    removed: &'a [Member],
) -> Option<(&'a Member, ReaddKeyChange)> {
    let endpoint = row.endpoint_id_hex.to_lowercase();
    let prior = removed
        .iter()
        .find(|m| m.endpoint_id_hex.to_lowercase() == endpoint)?;
    let row_key = row
        .capability_pubkey_hex
        .as_deref()
        .filter(|k| !k.is_empty())
        .map(str::to_lowercase);
    match (
        prior
            .capability_pubkey_hex
            .as_deref()
            .map(str::to_lowercase),
        row_key,
    ) {
        (Some(old), Some(new)) if old != new => Some((prior, ReaddKeyChange::Replaced)),
        (Some(_), None) => Some((prior, ReaddKeyChange::Dropped)),
        (None, Some(_)) => Some((prior, ReaddKeyChange::Added)),
        _ => None,
    }
}

/// The member-certificate validity line, with `now` from the caller.
pub fn member_cert_validity_line(validity_seconds: u64, now_unix: u64) -> String {
    format!(
        "Member certificates: valid {}, until {} (UTC).",
        duration_text(validity_seconds),
        day_text(now_unix.saturating_add(validity_seconds))
    )
}

// --- Baseline health ----------------------------------------------------------------

/// The baseline's state, as the main screen's status row shows it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BaselineHealth {
    /// A readable record.
    Intact {
        /// Its epoch.
        last_signed_epoch: u64,
        /// Its member count.
        member_count: usize,
    },
    /// Rebuilt from the anchor.
    Recovered {
        /// The anchor's epoch.
        last_signed_epoch: u64,
    },
    /// No record.
    Lost,
    /// A record that does not read.
    Unreadable,
}

const ALL_NEW_ONLY: &str = "Only an all-new request (an identity reset) can sign.";

impl BaselineHealth {
    /// The status title.
    pub fn title(&self) -> &'static str {
        match self {
            Self::Intact { .. } => "Baseline intact",
            Self::Recovered { .. } => "Baseline recovered",
            Self::Lost => "Baseline lost",
            Self::Unreadable => "Baseline unreadable",
        }
    }

    /// The status line.
    pub fn line(&self) -> String {
        match self {
            Self::Intact {
                last_signed_epoch,
                member_count,
            } => format!(
                "Epoch {last_signed_epoch}, {member_count} members — will sign epoch {}.",
                last_signed_epoch + 1
            ),
            Self::Recovered { last_signed_epoch } => format!(
                "Epoch {last_signed_epoch} was recovered from its anchor; the member list was \
                 not. {ALL_NEW_ONLY}"
            ),
            Self::Lost => {
                format!("This phone has no record of what it last signed. {ALL_NEW_ONLY}")
            }
            Self::Unreadable => {
                format!("This phone can't read what it last signed. {ALL_NEW_ONLY}")
            }
        }
    }
}

/// The restore badge's title.
pub const RESTORE_BADGE_TITLE: &str = "Restored from a backup?";
/// The restore badge's line.
pub const RESTORE_BADGE_LINE: &str = "Enter the fleet's installed epoch and grant-set sequence, \
                                      read from a seat you trust. The app never guesses.";
/// The restore badge's details.
pub const RESTORE_BADGE_DETAILS: &str = "This phone's ceremony records exist, but their restore \
     witness is missing — the phone was likely RESTORED from a backup (or its passcode was \
     removed). Restored records can be stale, and a stale baseline also means stale tombstones \
     and a stale grant record. Read the fleet's currently-installed epoch from the Fleet pane of \
     a seat you trust — and its installed grant-set sequence from the Grants pane (0 if no set \
     is installed) — and enter both below — the app never guesses.";

// --- The approval screen ----------------------------------------------------------

/// How a screen row is drawn. Closed; the view maps it to style.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum ScreenEmphasis {
    /// A refusal signing will enforce: bold, red octagon.
    Refusal,
    /// A footnote.
    Footnote,
    /// A secondary footnote.
    Secondary,
    /// A bold callout.
    Callout,
    /// A warning banner (orange), bold.
    Banner,
    /// A toggle the person must set.
    Toggle,
    /// A block's heading.
    Heading,
    /// A block's monospaced secondary line.
    Mono,
    /// The keyless line: prominent, not a warning.
    NoKey,
    /// A bold warning line inside a block.
    Warning,
    /// A text field's placeholder.
    Placeholder,
    /// A section header.
    Section,
    /// A grant field change, `field: old → new`, monospaced.
    FieldChange,
    /// The Approve button's title.
    Action,
}

/// One screen row: a label naming its role, its text, its emphasis.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ScreenRow {
    /// The row's role, stable for the view.
    pub label: &'static str,
    /// The text.
    pub value: String,
    /// How it is drawn.
    pub emphasis: ScreenEmphasis,
}

fn screen(label: &'static str, value: impl Into<String>, emphasis: ScreenEmphasis) -> ScreenRow {
    ScreenRow {
        label,
        value: value.into(),
        emphasis,
    }
}

/// A group of rows drawn together, with its marker.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum BlockKind {
    /// `+` green: a new machine.
    NewMember,
    /// `+` blue: a re-enrollment.
    Reenrollment,
    /// `−` red: a removed member.
    Removed,
    /// `~` orange: an endpoint change.
    EndpointChanged,
    /// `+` blue: a capability key added.
    CapabilityKeyAdded,
    /// `~` orange: a capability key changed.
    CapabilityKeyChanged,
    /// Green: a relay authorized.
    RelayAuthorized,
    /// Red: a relay de-authorized.
    RelayDeauthorized,
    /// Orange: a relay changed.
    RelayChanged,
}

/// A grant card's place: its section and marker.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum CardSection {
    /// `−` red.
    Revoked,
    /// `↻` blue.
    Reissued,
    /// `+` green.
    Added,
    /// `~` orange.
    Changed,
}

/// One thing on the approval screen, in order.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum ScreenEntry {
    /// A single row.
    Row(ScreenRow),
    /// Rows drawn as one block.
    Block {
        /// What the block is.
        kind: BlockKind,
        /// Its rows.
        rows: Vec<ScreenRow>,
    },
    /// The editable petname of the new member at `index`.
    PetnameField {
        /// The new member's index.
        index: usize,
        /// The text it opens with: the request's proposal, or empty.
        initial: String,
        /// The placeholder.
        placeholder: &'static str,
    },
    /// A grant card.
    Card {
        /// Its section.
        section: CardSection,
        /// Its rows.
        card: GrantCard,
        /// Field changes (reissued and changed cards).
        field_changes: Vec<ScreenRow>,
    },
}

/// What the approval screen is computed from.
pub struct ScreenInput<'a> {
    /// The decoded request.
    pub request: &'a CeremonyRequest,
    /// The stored record, if it reads.
    pub baseline: Option<&'a Baseline>,
    /// The recovery rebuild standing in for it, if any (naming only).
    pub recovered_baseline: Option<&'a Baseline>,
    /// [`crate::preflight`]'s refusals.
    pub preflight_refusals: &'a [String],
    /// The membership and relay diff.
    pub membership: Option<&'a MembershipDiff>,
    /// The grant diff.
    pub grants: Option<&'a GrantDiff>,
    /// The uuids allocated at import, aligned with `request.new`.
    pub allocated_new_uuids: &'a [String],
    /// Unix seconds, for the validity line.
    pub now_unix: u64,
    /// The epoch Approve signs, if signing is possible.
    pub pending_epoch: Option<u64>,
}

const PETNAME_PLACEHOLDER: &str = "Petname (your local name — optional)";

/// The approval screen's entries in the iOS app's order: refusals, the
/// membership and relay rows, the grant plane, the Approve title.
pub fn approval_screen(input: &ScreenInput<'_>) -> Vec<ScreenEntry> {
    let mut entries: Vec<ScreenEntry> = input
        .preflight_refusals
        .iter()
        .map(|r| ScreenEntry::Row(screen("refusal", r.clone(), ScreenEmphasis::Refusal)))
        .collect();
    let empty = BTreeMap::new();
    let petnames = input
        .baseline
        .and_then(|b| b.petnames.as_ref())
        .unwrap_or(&empty);
    let display_name = |uuid: &str| {
        petnames
            .get(uuid)
            .cloned()
            .unwrap_or_else(|| format!("…{}", suffix(uuid, 12)))
    };
    if let Some(diff) = input.membership {
        entries.push(ScreenEntry::Row(screen(
            "validity",
            member_cert_validity_line(DEFAULT_VALIDITY_SECONDS, input.now_unix),
            ScreenEmphasis::Footnote,
        )));
        if !diff.has_changes() {
            entries.push(ScreenEntry::Row(screen(
                "no changes",
                "Membership and relay ceiling unchanged — a re-mint refreshing validity windows.",
                ScreenEmphasis::Secondary,
            )));
        }
        for row in &diff.new_members {
            entries.extend(new_member_entries(input, row, &diff.removed, &display_name));
        }
        for member in &diff.removed {
            entries.push(ScreenEntry::Block {
                kind: BlockKind::Removed,
                rows: vec![
                    screen("name", display_name(&member.name), ScreenEmphasis::Heading),
                    screen(
                        "identity",
                        identity_detail(&member.name),
                        ScreenEmphasis::Mono,
                    ),
                ],
            });
        }
        for change in &diff.key_changed {
            let mut rows = vec![
                screen("name", display_name(&change.uuid), ScreenEmphasis::Heading),
                screen(
                    "endpoint change",
                    endpoint_change_line(&change.old_endpoint_id_hex, &change.new_endpoint_id_hex),
                    ScreenEmphasis::Mono,
                ),
            ];
            rows.extend(key_binding_rows(input, &change.uuid));
            entries.push(ScreenEntry::Block {
                kind: BlockKind::EndpointChanged,
                rows,
            });
        }
        for change in &diff.capability_key_changed {
            let name = display_name(&change.uuid);
            let (kind, title, detail) = if change.is_addition() {
                (
                    BlockKind::CapabilityKeyAdded,
                    format!("{name} — capability key added"),
                    format!("{}…", text::prefix(&change.new_capability_pubkey_hex, 16)),
                )
            } else {
                (
                    BlockKind::CapabilityKeyChanged,
                    format!("{name} — capability key changed"),
                    format!(
                        "{}… → {}…",
                        text::prefix(change.old_capability_pubkey_hex.as_deref().unwrap_or(""), 8),
                        text::prefix(&change.new_capability_pubkey_hex, 8)
                    ),
                )
            };
            let mut rows = vec![
                screen("name", title, ScreenEmphasis::Heading),
                screen("capability key", detail, ScreenEmphasis::Mono),
            ];
            rows.extend(key_binding_rows(input, &change.uuid));
            entries.push(ScreenEntry::Block { kind, rows });
        }
        if !diff.unchanged.is_empty() {
            entries.push(ScreenEntry::Row(screen(
                "unchanged",
                format!("{} unchanged", diff.unchanged.len()),
                ScreenEmphasis::Secondary,
            )));
        }
        for relay in &diff.relays_added {
            let region = relay
                .region
                .as_ref()
                .map(|r| format!("  ({r})"))
                .unwrap_or_default();
            entries.push(relay_block(
                BlockKind::RelayAuthorized,
                format!("Relay authorized — {}", relay.name),
                format!("{}{region}", relay.url),
            ));
        }
        for relay in &diff.relays_removed {
            entries.push(relay_block(
                BlockKind::RelayDeauthorized,
                format!("Relay de-authorized — {}", relay.name),
                relay.url.clone(),
            ));
        }
        for change in &diff.relay_changed {
            entries.push(relay_block(
                BlockKind::RelayChanged,
                format!("Relay changed — {}", change.name),
                format!("{} → {}", change.old.url, change.new.url),
            ));
        }
        if input.request.relays.is_empty() {
            entries.push(ScreenEntry::Row(screen(
                "lan only",
                "LAN-only — no relays authorized by this ceremony",
                ScreenEmphasis::Banner,
            )));
        }
    }
    if let Some(grants) = input.grants {
        entries.extend(grant_plane_entries(input, grants));
    }
    if let Some(epoch) = input.pending_epoch {
        entries.push(ScreenEntry::Row(screen(
            "approve",
            approve_title(epoch, input.grants),
            ScreenEmphasis::Action,
        )));
    }
    entries
}

fn relay_block(kind: BlockKind, title: String, detail: String) -> ScreenEntry {
    ScreenEntry::Block {
        kind,
        rows: vec![
            screen("relay", title, ScreenEmphasis::Heading),
            screen("url", detail, ScreenEmphasis::Mono),
        ],
    }
}

/// The 8-word key-binding words on a key-change block: the recorded pair
/// above the requested one.
fn key_binding_rows(input: &ScreenInput<'_>, uuid: &str) -> Vec<ScreenRow> {
    let words = |endpoint: &str, capability: Option<&String>| {
        let endpoint: [u8; 32] = text::hex_decode(endpoint)?.try_into().ok()?;
        let capability: [u8; 32] = text::hex_decode(capability?)?.try_into().ok()?;
        Some(proxenos_mesh_cert::key_binding_confirmation_words(
            &endpoint,
            &capability,
        ))
    };
    let old = input
        .baseline
        .and_then(|b| b.members.iter().find(|m| m.name == uuid))
        .and_then(|m| words(&m.endpoint_id_hex, m.capability_pubkey_hex.as_ref()));
    let new = input
        .request
        .existing
        .iter()
        .find(|m| m.uuid == uuid)
        .and_then(|m| words(&m.endpoint_id_hex, m.capability_pubkey_hex.as_ref()));
    let mut rows = Vec::new();
    if let Some(old) = old {
        rows.push(screen("was", format!("was: {old}"), ScreenEmphasis::Mono));
    }
    if let Some(new) = new {
        rows.push(screen("now", format!("now: {new}"), ScreenEmphasis::Mono));
    }
    rows
}

fn new_member_entries(
    input: &ScreenInput<'_>,
    row: &NewRow,
    removed: &[Member],
    display_name: &dyn Fn(&str) -> String,
) -> Vec<ScreenEntry> {
    let readd = endpoint_readd(row, removed);
    let mut rows = Vec::new();
    let kind = match &row.continuity_of_uuid {
        Some(prior) => {
            rows.push(screen(
                "heading",
                format!(
                    "Re-enrollment of {} — same keys, fresh identity",
                    display_name(prior)
                ),
                ScreenEmphasis::Heading,
            ));
            BlockKind::Reenrollment
        }
        None => {
            rows.push(screen(
                "heading",
                new_machine_heading(readd.is_some()),
                ScreenEmphasis::Heading,
            ));
            BlockKind::NewMember
        }
    };
    if let Some(uuid) = input.allocated_new_uuids.get(row.index) {
        rows.push(screen(
            "enrolls as",
            format!("Will enroll as {}", identity_detail(uuid)),
            ScreenEmphasis::Mono,
        ));
    }
    rows.push(screen(
        "endpoint",
        endpoint_line(&row.endpoint_id_hex),
        ScreenEmphasis::Mono,
    ));
    match row
        .capability_pubkey_hex
        .as_deref()
        .filter(|k| !k.is_empty())
    {
        Some(key) => rows.push(screen(
            "capability key",
            capability_line(Some(key)),
            ScreenEmphasis::Mono,
        )),
        None => rows.push(screen(
            "capability key",
            capability_line(None),
            ScreenEmphasis::NoKey,
        )),
    }
    if let Some((member, change)) = readd {
        rows.push(screen(
            "re-add",
            readd_line(&display_name(&member.name), change),
            ScreenEmphasis::Warning,
        ));
    }
    let mut entries = vec![
        ScreenEntry::Block { kind, rows },
        ScreenEntry::PetnameField {
            index: row.index,
            initial: row.proposed_petname.clone().unwrap_or_default(),
            placeholder: PETNAME_PLACEHOLDER,
        },
    ];
    if let Some(collision) = &row.petname_collision {
        entries.push(ScreenEntry::Row(screen(
            "petname collision",
            format!(
                "Proposed name “{}” is already borne by {}{} — legitimate if intended (e.g. \
                 odin-old beside odin); edit above otherwise.",
                collision.petname,
                if collision.is_tombstone {
                    "RETIRED member "
                } else {
                    "current member "
                },
                identity_detail(&collision.uuid)
            ),
            ScreenEmphasis::Footnote,
        )));
    }
    entries
}

fn grant_plane_entries(input: &ScreenInput<'_>, diff: &GrantDiff) -> Vec<ScreenEntry> {
    let Some(change) = &diff.change else {
        return vec![ScreenEntry::Row(screen(
            "grant plane",
            UNTOUCHED_ROW,
            ScreenEmphasis::Secondary,
        ))];
    };
    let mut entries = vec![
        ScreenEntry::Row(screen(
            "grant set",
            seq_row(change.old_seq, change.new_seq),
            ScreenEmphasis::Callout,
        )),
        ScreenEntry::Row(screen(
            "cadence",
            cadence_row(change.refresh_interval_secs),
            ScreenEmphasis::Secondary,
        )),
        ScreenEntry::Row(screen("scope", SCOPE_ROW, ScreenEmphasis::Secondary)),
    ];
    if diff.inventory_rebuilt {
        entries.push(ScreenEntry::Row(screen(
            "rebuilt",
            REBUILT_BANNER,
            ScreenEmphasis::Banner,
        )));
    }
    if change.revokes_everything {
        entries.push(ScreenEntry::Row(screen(
            "revoke all",
            revoke_all_toggle(change, diff.inventory_rebuilt),
            ScreenEmphasis::Toggle,
        )));
    }
    let empty = BTreeMap::new();
    let petnames = input
        .baseline
        .or(input.recovered_baseline)
        .and_then(|b| b.petnames.as_ref())
        .unwrap_or(&empty);
    let no_users = BTreeSet::new();
    let card = |record: &GrantBaselineRecord, new_users: &BTreeSet<String>, revoked_at| {
        GrantCard::new(
            record,
            petnames,
            new_users.contains(&record.subject_user),
            revoked_at,
        )
    };
    let field_rows = |changes: &[crate::diff::FieldChange]| {
        changes
            .iter()
            .map(|c| {
                screen(
                    "field change",
                    format!("{}: {} → {}", c.field, c.old, c.new),
                    ScreenEmphasis::FieldChange,
                )
            })
            .collect::<Vec<_>>()
    };
    let section = |label: &'static str, text: String| {
        ScreenEntry::Row(screen(label, text, ScreenEmphasis::Section))
    };
    if !change.revoked.is_empty() {
        entries.push(section("revoked", revoked_header(change.revoked.len())));
        for record in &change.revoked {
            entries.push(ScreenEntry::Card {
                section: CardSection::Revoked,
                card: card(record, &no_users, None),
                field_changes: Vec::new(),
            });
        }
    }
    if !change.reissued.is_empty() {
        entries.push(section("reissued", reissued_header(change.reissued.len())));
        for row in &change.reissued {
            entries.push(ScreenEntry::Card {
                section: CardSection::Reissued,
                card: card(
                    &row.new,
                    &change.new_user_identifiers,
                    row.previously_revoked_at_seq,
                ),
                field_changes: field_rows(&row.field_changes),
            });
        }
    }
    if !change.added.is_empty() {
        entries.push(section("added", added_header(change.added.len())));
        for row in &change.added {
            entries.push(ScreenEntry::Card {
                section: CardSection::Added,
                card: card(
                    &row.record,
                    &change.new_user_identifiers,
                    row.previously_revoked_at_seq,
                ),
                field_changes: Vec::new(),
            });
        }
    }
    if !change.changed.is_empty() {
        entries.push(section("changed", changed_header(change.changed.len())));
        for row in &change.changed {
            entries.push(ScreenEntry::Card {
                section: CardSection::Changed,
                card: card(&row.new, &change.new_user_identifiers, None),
                field_changes: field_rows(&row.field_changes),
            });
        }
    }
    if !change.unchanged.is_empty() {
        entries.push(ScreenEntry::Row(screen(
            "grants unchanged",
            format!("{} grants unchanged", change.unchanged.len()),
            ScreenEmphasis::Secondary,
        )));
    }
    entries
}
