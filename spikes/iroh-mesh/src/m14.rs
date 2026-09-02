// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC
//! m14 — byzantion/1.4 fleet validation: the offline aggregation library.
//!
//! The `m14` bin's `aggregate` subcommand parses the per-box proxd logs
//! (the stable `mesh`-target tracing events — the observability contract,
//! `path_report` included since byzantion/1.4), windows them by the phase
//! timestamps the Mac driver stamped, and computes every M1.4 criterion at
//! runtime. Everything here is pure and unit-tested; the bin owns IO and the
//! `Results` JSONL.
//!
//! Parsing facts (verified live against a mesh-built proxd, 2026-07-04, this
//! session — the spec's "verify the tracing timestamp format" step):
//!
//! ```text
//! 2026-07-04T04:28:06.182933Z DEBUG mesh: path_report peer=83b6… direction=we_dialed path_kind=relay rtt_ms=370.7 relay_url=https://fsn1.relay.proxenos.systems/
//! ```
//!
//! - Timestamps are RFC 3339 UTC with 6-digit fractional seconds and a `Z`
//!   suffix (tracing-subscriber's default `SystemTime` timer).
//! - Line shape: `<ts> <LEVEL> <target>: <message> <k>=<v>…` — the level
//!   column is right-aligned (` INFO` vs `DEBUG`), the target is bare `mesh:`
//!   for supervisor events (no span prefix), and piped output carries ANSI
//!   color sequences (no TTY detection in tracing-subscriber 0.3) — strip
//!   before matching, the m13 lesson.
//! - `relay_url` stays populated on `path_kind=direct` samples: iroh keeps
//!   the relay path in its path list as fallback after a hole-punch upgrade,
//!   and `IrohConn::path()` reports the first/selected relay path's URL
//!   whether or not it is selected. The attribution criterion therefore keys
//!   on `relay_url != "-"` (every named relay must be fsn1), not on
//!   `path_kind=relay` alone.
//! - `presence_changed`/`conn_closed` `reason` values may contain spaces AND
//!   inner `key=value` text (`reason=peer_closed(code=0, reason="shutdown")`)
//!   — the field parser appends a token to the previous field unless it
//!   introduces a NEW known key (see [`parse_fields`]).

use std::collections::HashMap;

/// The four fleet seats (the ratified 2026-07-04 composition — the spec's
/// five-seat draft named a stale inventory; see the PRD M1.4 deviation note).
/// `mac` is the CGNAT seat (cellular, WG down during its window); `hetz` is
/// the public dual-stack cloud seat; `odin` and `deck` (the Steam Deck, a
/// zero-residue guest seat) share ONE home NAT (the recorded
/// single-home-NAT limitation).
pub const NODES: [&str; 4] = ["mac", "odin", "deck", "hetz"];

/// Pair class, by the physics (the PRD M1.4 table).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PairClass {
    /// Same NAT (LAN↔LAN) — gating ≥ 0.95.
    LanLan,
    /// NAT↔public (LAN↔cloud) — gating ≥ 0.95.
    LanCloud,
    /// CGNAT↔public — recorded vs ≥ 0.90, non-gating.
    CgnatCloud,
    /// CGNAT↔NAT — the hard pair; recorded finding, no target.
    CgnatLan,
}

/// The one-dialer pair matrix: `(dialer, target, class)`. The CGNAT side
/// always dials; LAN boxes never dial mac (inbound-only peers are never
/// redialed — no black-hole when the Mac's window ends). H3b blocks hetz:
/// both LAN↔cloud pairs must fall back live; `deck` is the mid-block restart
/// seat (odin↔hetz stays continuous through the block).
pub const PAIRS: [(&str, &str, PairClass); 6] = [
    ("odin", "deck", PairClass::LanLan),
    ("odin", "hetz", PairClass::LanCloud),
    ("deck", "hetz", PairClass::LanCloud),
    ("mac", "hetz", PairClass::CgnatCloud),
    ("mac", "odin", PairClass::CgnatLan),
    ("mac", "deck", PairClass::CgnatLan),
];

/// Guard band on every phase window edge (absorbs clock skew between the
/// Mac's phase stamps and the NTP-synced boxes).
pub const GUARD_SECS: f64 = 30.0;
/// Settle margin after a pair first reaches Up (the relay-first dial +
/// hole-punch upgrade window) — samples inside it never count toward ratios.
pub const SETTLE_SECS: f64 = 60.0;
/// A gating ratio criterion is unevaluable — and therefore FAILS — below
/// this sample count (deferred never masks pass).
pub const MIN_SAMPLES: usize = 30;

/// Drop `\x1b[...m`-style sequences so substring matching sees plain
/// `key=value` text (m13's helper — proxd's fmt subscriber colors piped
/// output).
pub fn strip_ansi(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut chars = s.chars();
    while let Some(c) = chars.next() {
        if c == '\x1b' {
            for c in chars.by_ref() {
                if c == 'm' {
                    break;
                }
            }
        } else {
            out.push(c);
        }
    }
    out
}

/// Days from civil date to 1970-01-01 (Howard Hinnant's algorithm) — the
/// spike carries no date dependency and the aggregator only needs UTC.
fn days_from_civil(y: i64, m: u32, d: u32) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = (y - era * 400) as u64; // [0, 399]
    let mp = if m > 2 { m - 3 } else { m + 9 } as u64; // [0, 11], Mar=0
    let doy = (153 * mp + 2) / 5 + d as u64 - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146097 + doe as i64 - 719468
}

/// Parse the verified tracing timestamp shape (`2026-07-04T04:28:06.182933Z`,
/// RFC 3339 UTC only — this is a parser for OUR daemons' logs, not a general
/// RFC 3339 implementation) into fractional unix seconds.
pub fn parse_ts(ts: &str) -> Option<f64> {
    let ts = ts.strip_suffix('Z')?;
    let (date, time) = ts.split_once('T')?;
    let mut dit = date.split('-');
    let (y, mo, d) = (
        dit.next()?.parse::<i64>().ok()?,
        dit.next()?.parse::<u32>().ok()?,
        dit.next()?.parse::<u32>().ok()?,
    );
    if dit.next().is_some() || !(1..=12).contains(&mo) || !(1..=31).contains(&d) {
        return None;
    }
    let (hms, frac) = match time.split_once('.') {
        Some((hms, frac)) => (hms, Some(frac)),
        None => (time, None),
    };
    let mut tit = hms.split(':');
    let (h, mi, s) = (
        tit.next()?.parse::<u64>().ok()?,
        tit.next()?.parse::<u64>().ok()?,
        tit.next()?.parse::<u64>().ok()?,
    );
    if tit.next().is_some() || h > 23 || mi > 59 || s > 60 {
        return None;
    }
    let frac: f64 = match frac {
        Some(f) if !f.is_empty() && f.chars().all(|c| c.is_ascii_digit()) => {
            f.parse::<u64>().ok()? as f64 / 10f64.powi(f.len() as i32)
        }
        Some(_) => return None,
        None => 0.0,
    };
    let days = days_from_civil(y, mo, d);
    Some(days as f64 * 86_400.0 + (h * 3600 + mi * 60 + s) as f64 + frac)
}

/// Civil date from days-since-epoch (the [`days_from_civil`] inverse).
fn civil_from_days(z: i64) -> (i64, u32, u32) {
    let z = z + 719468;
    let era = z.div_euclid(146097);
    let doe = (z - era * 146097) as u64; // [0, 146096]
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365; // [0, 399]
    let y = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100); // [0, 365]
    let mp = (5 * doy + 2) / 153; // [0, 11]
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32; // [1, 31]
    let m = (if mp < 10 { mp + 3 } else { mp - 9 }) as u32;
    (if m <= 2 { y + 1 } else { y }, m, d)
}

/// Whole-second UTC ISO form of fractional unix seconds (phase-stamp
/// readability; the machine value stays the float).
pub fn iso_utc(unix: f64) -> String {
    let secs = unix.floor() as i64;
    let days = secs.div_euclid(86_400);
    let sod = secs.rem_euclid(86_400);
    let (y, mo, d) = civil_from_days(days);
    format!(
        "{y:04}-{mo:02}-{d:02}T{:02}:{:02}:{:02}Z",
        sod / 3600,
        (sod % 3600) / 60,
        sod % 60
    )
}

/// One parsed `mesh`-target event from a node's log.
#[derive(Debug, Clone)]
pub struct MeshEvent {
    /// Fractional unix seconds (the node's own clock; NTP-synced boxes, the
    /// ±30 s guard bands absorb the residue).
    pub ts: f64,
    /// Which node's log the event came from.
    pub node: String,
    /// The registry event name (`mesh_started`, `path_report`, …).
    pub event: String,
    /// The event's `key=value` fields.
    pub fields: HashMap<String, String>,
}

impl MeshEvent {
    /// Field accessor; absent → `""` (never matches a real value).
    pub fn f(&self, key: &str) -> &str {
        self.fields.get(key).map(String::as_str).unwrap_or("")
    }
}

/// The known keys per registry event — the field parser only starts a new
/// field on a known key it has not seen yet, so free-text values containing
/// spaces or inner `k=v` (close reasons) survive verbatim.
fn known_keys(event: &str) -> &'static [&'static str] {
    match event {
        "mesh_started" => &["policy", "epoch", "members", "endpoint_id"],
        "snapshot_installed" => &["epoch", "members"],
        "snapshot_rollback_refused" => &["current", "candidate"],
        "snapshot_rejected" => &["error"],
        "conn_registered" => &["peer", "direction"],
        "conn_closed" => &["peer", "direction", "reason"],
        "presence_changed" => &["peer", "from", "to", "reason", "rtt_ms"],
        "path_report" => &["peer", "direction", "path_kind", "rtt_ms", "relay_url"],
        _ => &[],
    }
}

/// Split a field region (`k=v k=v …`) on the known-key rule.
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
        // Tokens before the first known key (a multi-word message like
        // "mesh dial failed") are not fields — skipped.
    }
    fields
}

/// Parse one (ANSI-stripped) log line into a registry event; `None` for
/// non-`mesh`-target lines, span-prefixed iroh lines, and unregistered
/// messages.
pub fn parse_line(node: &str, line: &str) -> Option<MeshEvent> {
    let line = strip_ansi(line);
    let mut toks = line.split_whitespace();
    let ts = parse_ts(toks.next()?)?;
    let level = toks.next()?;
    if !matches!(level, "TRACE" | "DEBUG" | "INFO" | "WARN" | "ERROR") {
        return None;
    }
    // Supervisor events carry the bare target `mesh:`; iroh's own lines have
    // span prefixes (`endpoint{…}:…`) and other targets — skipped.
    if toks.next()? != "mesh:" {
        return None;
    }
    let event = toks.next()?.to_string();
    if known_keys(&event).is_empty() {
        return None;
    }
    let rest = line.split_once(" mesh: ")?.1;
    let rest = rest.split_once(&event).map(|(_, r)| r).unwrap_or("");
    let fields = parse_fields(rest, known_keys(&event));
    Some(MeshEvent {
        ts,
        node: node.to_string(),
        event,
        fields,
    })
}

/// Parse a whole log file's worth of lines.
pub fn parse_log(node: &str, content: &str) -> Vec<MeshEvent> {
    content
        .lines()
        .filter_map(|l| parse_line(node, l))
        .collect()
}

/// The phase marks the driver stamps (fractional unix seconds, Mac clock).
#[derive(Debug, Clone, Default)]
pub struct Marks(pub HashMap<String, f64>);

impl Marks {
    /// Required mark; the aggregator hard-fails on an absent one.
    pub fn get(&self, name: &str) -> anyhow::Result<f64> {
        self.0
            .get(name)
            .copied()
            .ok_or_else(|| anyhow::anyhow!("phases file is missing required mark {name:?}"))
    }
}

/// A half-open analysis window, guard bands already applied.
#[derive(Debug, Clone, Copy)]
pub struct Window {
    pub start: f64,
    pub end: f64,
}

impl Window {
    /// Shrink `[start, end]` by the guard band on both edges.
    pub fn guarded(start: f64, end: f64) -> Self {
        Self {
            start: start + GUARD_SECS,
            end: end - GUARD_SECS,
        }
    }
    pub fn contains(&self, ts: f64) -> bool {
        ts >= self.start && ts <= self.end
    }
}

/// Everything the criteria functions consume.
pub struct Run {
    /// Every log's registry events, merged (per-node parse order kept;
    /// criteria never rely on cross-node ordering, only on timestamps).
    pub events: Vec<MeshEvent>,
    /// node name → lowercase endpoint-id hex.
    pub ids: HashMap<String, String>,
}

impl Run {
    /// The dialer-side `path_report` series for a pair, time-ascending:
    /// `(ts, path_kind, rtt_ms, relay_url)`. Dialer-side is the canonical
    /// series (one dialer per pair); the accept side is corroboration only.
    pub fn samples(&self, dialer: &str, target: &str) -> Vec<(f64, String, String, String)> {
        let target_id = self.ids.get(target).map(String::as_str).unwrap_or("");
        let mut v: Vec<_> = self
            .events
            .iter()
            .filter(|e| e.node == dialer && e.event == "path_report" && e.f("peer") == target_id)
            .map(|e| {
                (
                    e.ts,
                    e.f("path_kind").to_string(),
                    e.f("rtt_ms").to_string(),
                    e.f("relay_url").to_string(),
                )
            })
            .collect();
        v.sort_by(|a, b| a.0.total_cmp(&b.0));
        v
    }

    /// First `presence_changed to=up` on `node` for `peer`, at/after `from`.
    pub fn first_up(&self, node: &str, peer: &str, from: f64) -> Option<f64> {
        let peer_id = self.ids.get(peer).map(String::as_str).unwrap_or("");
        self.events
            .iter()
            .filter(|e| {
                e.node == node
                    && e.event == "presence_changed"
                    && e.f("peer") == peer_id
                    && e.f("to") == "up"
                    && e.ts >= from
            })
            .map(|e| e.ts)
            .min_by(f64::total_cmp)
    }

    /// All `mesh_started` timestamps for a node (a restarted daemon has two).
    pub fn mesh_starts(&self, node: &str) -> Vec<f64> {
        let mut v: Vec<f64> = self
            .events
            .iter()
            .filter(|e| e.node == node && e.event == "mesh_started")
            .map(|e| e.ts)
            .collect();
        v.sort_by(f64::total_cmp);
        v
    }
}

/// A computed ratio over a sample window.
#[derive(Debug, Clone, PartialEq)]
pub struct Ratio {
    pub samples: usize,
    pub matching: usize,
    /// `matching / samples`; 0.0 when empty (pair with `evaluable`).
    pub ratio: f64,
    /// `samples >= MIN_SAMPLES` — an unevaluable gating criterion FAILS.
    pub evaluable: bool,
}

/// Ratio of samples with `path_kind == kind` inside `win`, excluding
/// everything before `settle_end` (the 60 s post-Up settle).
pub fn kind_ratio(
    samples: &[(f64, String, String, String)],
    win: Window,
    settle_end: f64,
    kind: &str,
) -> Ratio {
    let eligible: Vec<_> = samples
        .iter()
        .filter(|(ts, ..)| win.contains(*ts) && *ts >= settle_end)
        .collect();
    let matching = eligible.iter().filter(|(_, k, ..)| k == kind).count();
    let n = eligible.len();
    Ratio {
        samples: n,
        matching,
        ratio: if n == 0 {
            0.0
        } else {
            matching as f64 / n as f64
        },
        evaluable: n >= MIN_SAMPLES,
    }
}

/// First sample of `kind` at/after `from` (`None` = never).
pub fn first_kind_after(
    samples: &[(f64, String, String, String)],
    from: f64,
    kind: &str,
) -> Option<f64> {
    samples
        .iter()
        .find(|(ts, k, ..)| *ts >= from && k == kind)
        .map(|(ts, ..)| *ts)
}

/// Does a consecutive-sample `from_kind`→`to_kind` transition exist with the
/// arriving sample inside `[lo, hi]`?
pub fn has_transition(
    samples: &[(f64, String, String, String)],
    from_kind: &str,
    to_kind: &str,
    lo: f64,
    hi: f64,
) -> bool {
    samples
        .windows(2)
        .any(|w| w[0].1 == from_kind && w[1].1 == to_kind && w[1].0 >= lo && w[1].0 <= hi)
}

/// Count of consecutive-sample path-kind changes (the harness-derived
/// migration count — `PathMetrics.path_changes` stays a stateless 0).
pub fn migration_count(samples: &[(f64, String, String, String)]) -> usize {
    samples.windows(2).filter(|w| w[0].1 != w[1].1).count()
}

/// Median and p95 of the parseable `rtt_ms` values among samples of `kind`
/// (nearest-rank p95; `None` when no sample parses).
pub fn rtt_stats(samples: &[(f64, String, String, String)], kind: &str) -> Option<(f64, f64)> {
    let mut vals: Vec<f64> = samples
        .iter()
        .filter(|(_, k, ..)| k == kind)
        .filter_map(|(_, _, rtt, _)| rtt.parse::<f64>().ok())
        .collect();
    if vals.is_empty() {
        return None;
    }
    vals.sort_by(f64::total_cmp);
    let median = vals[(vals.len() - 1) / 2];
    let p95_idx = ((vals.len() as f64) * 0.95).ceil() as usize - 1;
    let p95 = vals[p95_idx.min(vals.len() - 1)];
    Some((median, p95))
}

/// `presence_changed` events on `node` that left Up (`to` ∈ degraded|gone)
/// for `peer`, inside `win`, as `(ts, to, reason)`.
pub fn non_up_transitions(
    run: &Run,
    node: &str,
    peer: &str,
    win: Window,
) -> Vec<(f64, String, String)> {
    let peer_id = run.ids.get(peer).map(String::as_str).unwrap_or("");
    run.events
        .iter()
        .filter(|e| {
            e.node == node
                && e.event == "presence_changed"
                && e.f("peer") == peer_id
                && (e.f("to") == "degraded" || e.f("to") == "gone")
                && win.contains(e.ts)
        })
        .map(|e| (e.ts, e.f("to").to_string(), e.f("reason").to_string()))
        .collect()
}

/// Is a Gone attributable to the DELIBERATE mid-block restart rather than a
/// connectivity loss? Exempt: the restarted node's own graceful shutdown
/// (`local_shutdown`) and the peer-observed code-0 close
/// (`peer_closed(code=0, …)`). A `keepalive_timeout`/`transport_error`/
/// non-zero-code Gone is NEVER exempt — that is exactly the failure H3b
/// exists to rule out.
pub fn restart_exempt(reason: &str) -> bool {
    reason == "local_shutdown" || reason.starts_with("peer_closed(code=0")
}

#[cfg(test)]
mod tests {
    use super::*;

    // REAL lines captured from a mesh-built proxd through the standing fsn1
    // relay (2026-07-04, this session's live check) — the fixture set that
    // pinned the timestamp format and the relay_url-persists-on-direct fact.
    const LIVE_RELAY: &str = "2026-07-04T04:28:06.182933Z DEBUG mesh: path_report peer=83b629c282288d9b0a861b469c8fb7be3ac8de44c4b5c77409104b6f1c8691bd direction=we_dialed path_kind=relay rtt_ms=370.7 relay_url=https://fsn1.relay.proxenos.systems/";
    const LIVE_DIRECT: &str = "2026-07-04T04:28:08.184682Z DEBUG mesh: path_report peer=83b629c282288d9b0a861b469c8fb7be3ac8de44c4b5c77409104b6f1c8691bd direction=we_dialed path_kind=direct rtt_ms=0.7 relay_url=https://fsn1.relay.proxenos.systems/";
    const LIVE_STARTED: &str = "2026-07-04T04:25:38.085238Z  INFO mesh: mesh_started policy=AllowDevSoftware epoch=1 members=4 endpoint_id=7e94445af7bee89029bef9724c0d8bf9a0ce94eebab10b8d5eb8af3922a0d1fd";
    // The same relay line as raw captured bytes, ANSI included.
    const LIVE_ANSI: &str = "\u{1b}[2m2026-07-04T04:28:06.182933Z\u{1b}[0m \u{1b}[34mDEBUG\u{1b}[0m \u{1b}[2mmesh\u{1b}[0m\u{1b}[2m:\u{1b}[0m path_report \u{1b}[3mpeer\u{1b}[0m\u{1b}[2m=\u{1b}[0m83b629c282288d9b0a861b469c8fb7be3ac8de44c4b5c77409104b6f1c8691bd \u{1b}[3mdirection\u{1b}[0m\u{1b}[2m=\u{1b}[0mwe_dialed \u{1b}[3mpath_kind\u{1b}[0m\u{1b}[2m=\u{1b}[0mrelay \u{1b}[3mrtt_ms\u{1b}[0m\u{1b}[2m=\u{1b}[0m370.7 \u{1b}[3mrelay_url\u{1b}[0m\u{1b}[2m=\u{1b}[0mhttps://fsn1.relay.proxenos.systems/";

    #[test]
    fn parse_ts_matches_the_live_format() {
        // Anchor cross-checked against `date -u -j` on the dev machine:
        // 2026-07-04T04:28:06Z = 1783139286.
        let ts = parse_ts("2026-07-04T04:28:06.182933Z").unwrap();
        assert!((ts - 1_783_139_286.182933).abs() < 1e-6, "got {ts}");
        assert_eq!(parse_ts("1970-01-01T00:00:00Z"), Some(0.0));
        assert_eq!(parse_ts("1970-01-02T00:00:00.5Z"), Some(86_400.5));
        // Leap-year sanity: 2000-03-01 = 951868800.
        assert_eq!(parse_ts("2000-03-01T00:00:00Z"), Some(951_868_800.0));
        for bad in [
            "2026-07-04 04:28:06Z", // no T
            "2026-07-04T04:28:06",  // no Z
            "not-a-ts",
            "2026-13-01T00:00:00Z", // month 13
        ] {
            assert_eq!(parse_ts(bad), None, "{bad:?} must not parse");
        }
    }

    #[test]
    fn iso_utc_round_trips_through_parse_ts() {
        for unix in [0.0, 86_400.5, 951_868_800.0, 1_783_139_286.182933] {
            let iso = iso_utc(unix);
            assert_eq!(parse_ts(&iso), Some(unix.floor()), "{iso}");
        }
        assert_eq!(iso_utc(1_783_139_286.182933), "2026-07-04T04:28:06Z");
    }

    #[test]
    fn parse_line_reads_the_live_fixtures() {
        let ev = parse_line("odin", LIVE_RELAY).unwrap();
        assert_eq!(ev.event, "path_report");
        assert_eq!(ev.node, "odin");
        assert_eq!(
            ev.f("peer"),
            "83b629c282288d9b0a861b469c8fb7be3ac8de44c4b5c77409104b6f1c8691bd"
        );
        assert_eq!(ev.f("direction"), "we_dialed");
        assert_eq!(ev.f("path_kind"), "relay");
        assert_eq!(ev.f("rtt_ms"), "370.7");
        assert_eq!(ev.f("relay_url"), "https://fsn1.relay.proxenos.systems/");

        // The hole-punch upgrade sample: direct, relay_url STILL populated.
        let ev = parse_line("odin", LIVE_DIRECT).unwrap();
        assert_eq!(ev.f("path_kind"), "direct");
        assert_eq!(ev.f("relay_url"), "https://fsn1.relay.proxenos.systems/");

        // INFO lifecycle line (right-aligned level column).
        let ev = parse_line("mac", LIVE_STARTED).unwrap();
        assert_eq!(ev.event, "mesh_started");
        assert_eq!(ev.f("policy"), "AllowDevSoftware");
        assert_eq!(ev.f("epoch"), "1");

        // ANSI-colored raw bytes parse identically to the stripped line.
        let raw = parse_line("odin", LIVE_ANSI).unwrap();
        assert_eq!(raw.fields, parse_line("odin", LIVE_RELAY).unwrap().fields);
    }

    #[test]
    fn parse_line_skips_foreign_and_span_prefixed_lines() {
        for line in [
            // iroh's own span-prefixed WARN (real shape from the live check).
            "2026-07-04T04:25:48.088768Z  WARN endpoint{id=7e94445af7}:relay-actor:active-relay{url=https://fsn1.relay.proxenos.systems/}: iroh::socket::transports::relay::actor: Failed to connect to relay server: timeout",
            // Non-mesh daemon line.
            "2026-07-04T04:25:37.848252Z  WARN proxd: starting daemon with --backend memory: secrets will not persist across restart",
            // mesh-target but unregistered message (debug dial failure).
            "2026-07-04T04:26:00.000000Z DEBUG mesh: mesh dial failed peer=7e94 error=mesh dial: timeout",
            // Garbage.
            "not a log line",
        ] {
            assert!(parse_line("odin", line).is_none(), "must skip: {line}");
        }
    }

    #[test]
    fn close_reason_with_inner_kv_survives_field_parsing() {
        let line = r#"2026-07-04T05:00:00.000000Z  INFO mesh: conn_closed peer=aaaa direction=we_dialed reason=peer_closed(code=0, reason="shutdown")"#;
        let ev = parse_line("odin", line).unwrap();
        assert_eq!(ev.f("peer"), "aaaa");
        assert_eq!(ev.f("direction"), "we_dialed");
        assert_eq!(ev.f("reason"), r#"peer_closed(code=0, reason="shutdown")"#);
    }

    fn s(ts: f64, kind: &str) -> (f64, String, String, String) {
        (ts, kind.into(), "1.0".into(), "-".into())
    }

    #[test]
    fn kind_ratio_applies_window_settle_and_min_samples() {
        // 40 samples at 10 s cadence from t=0; direct except two relay at the
        // start (inside settle) and one relay at t=200.
        let mut samples: Vec<_> = (0..40).map(|i| s(i as f64 * 10.0, "direct")).collect();
        samples[0].1 = "relay".into();
        samples[1].1 = "relay".into();
        samples[20].1 = "relay".into(); // t=200
        let win = Window {
            start: 0.0,
            end: 400.0,
        };
        // Settle ends at 60 → samples 0..6 excluded (incl. both early relays).
        let r = kind_ratio(&samples, win, 60.0, "direct");
        assert_eq!(r.samples, 34);
        assert_eq!(r.matching, 33); // only the t=200 relay counts against
        assert!(r.evaluable);
        assert!((r.ratio - 33.0 / 34.0).abs() < 1e-9);
        // A narrow window is unevaluable.
        let narrow = kind_ratio(
            &samples,
            Window {
                start: 0.0,
                end: 100.0,
            },
            60.0,
            "direct",
        );
        assert!(!narrow.evaluable);
    }

    #[test]
    fn transitions_first_kind_and_migrations() {
        let samples = vec![
            s(0.0, "direct"),
            s(10.0, "direct"),
            s(20.0, "relay"), // fallback at t=20
            s(30.0, "relay"),
            s(40.0, "direct"), // recovery at t=40
        ];
        assert!(has_transition(&samples, "direct", "relay", 15.0, 25.0));
        assert!(!has_transition(&samples, "direct", "relay", 25.0, 35.0));
        assert!(has_transition(&samples, "relay", "direct", 35.0, 45.0));
        assert_eq!(first_kind_after(&samples, 15.0, "relay"), Some(20.0));
        assert_eq!(first_kind_after(&samples, 35.0, "relay"), None);
        assert_eq!(migration_count(&samples), 2);
    }

    #[test]
    fn rtt_stats_median_p95() {
        let samples: Vec<_> = (1..=20)
            .map(|i| {
                (
                    i as f64,
                    "direct".to_string(),
                    format!("{i}.0"),
                    "-".to_string(),
                )
            })
            .collect();
        let (median, p95) = rtt_stats(&samples, "direct").unwrap();
        assert_eq!(median, 10.0);
        assert_eq!(p95, 19.0);
        assert!(rtt_stats(&samples, "relay").is_none());
    }

    #[test]
    fn restart_exemption_is_narrow() {
        assert!(restart_exempt("local_shutdown"));
        assert!(restart_exempt(r#"peer_closed(code=0, reason="shutdown")"#));
        assert!(!restart_exempt("keepalive_timeout"));
        assert!(!restart_exempt("transport_error: timed out"));
        assert!(!restart_exempt(r#"peer_closed(code=2, reason="revoked")"#));
    }

    #[test]
    fn pair_matrix_is_the_spec() {
        assert_eq!(PAIRS.len(), 6);
        // One dialer per pair; LAN boxes never dial mac.
        for (dialer, target, _) in PAIRS {
            assert_ne!(target, "mac", "nothing dials mac");
            assert!(
                !PAIRS
                    .iter()
                    .any(|(d2, t2, _)| *d2 == target && *t2 == dialer),
                "{dialer}<->{target} has two dialers"
            );
        }
        assert_eq!(
            PAIRS.iter().filter(|(d, ..)| *d == "mac").count(),
            3,
            "the CGNAT side dials every other seat"
        );
        // H3b needs both LAN↔cloud pairs plus a restartable one that is not
        // the only LAN↔hetz connection.
        assert_eq!(
            PAIRS
                .iter()
                .filter(|(.., c)| *c == PairClass::LanCloud)
                .count(),
            2
        );
    }
}
