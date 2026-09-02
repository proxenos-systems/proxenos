// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC
//! M2 offline corpus analysis (the analysis half of the PRD's replay bin —
//! the driver/fault-injector half is milestones 3–4).
//!
//! Reads the capture tap's corpus (per-client JSONL + raw request/response
//! files), recomputes canonical chains per turn under three VARIANTS, and
//! evaluates the G1-root kill criterion on the scripted reference client:
//!
//! - `v0` — the canon crate's posture (system in-chain, ids positional,
//!   reasoning excluded).
//! - `verbatim` — the counterfactual: every wire field hashed (JCS of the
//!   whole message). What naive hashing would have done — the H1 "raw
//!   hashing fails / canonical holds" comparison.
//! - `sysout` — v0 with system messages excluded from the chain (open
//!   question 3's design option, measured not tasted).
//!
//! Anchor semantics (offline mirror of the protocol): the node is assumed to
//! have acked the previous request's chain plus its own completed response
//! (the speculative extension, open question 4). A turn "anchor-hits" iff
//! everything except its new tail message is covered by that known prefix.
//!
//! Usage: cargo run --bin analyze [-- --corpus <dir>] [--no-m2-record]

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use context_delta_harness::evidence::{CorpusRecord, Evidence};
use context_delta_harness::results::{Results, results_dir};
use proxenos_context_canon::{CanonMsg, ContentPart, canonicalize_messages, encode_jcs, hex};
use serde_json::{Value, json};

const REFERENCE_CLIENT: &str = "openai-python-sdk";
const KNOWN_MSG_FIELDS: &[&str] = &["role", "content", "tool_calls", "tool_call_id", "name"];

fn flag(args: &[String], name: &str) -> Option<String> {
    args.iter()
        .position(|a| a == name)
        .and_then(|i| args.get(i + 1).cloned())
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let corpus = flag(&args, "--corpus")
        .map(PathBuf::from)
        .unwrap_or_else(|| results_dir().join("corpus"));
    let write_m2 = !args.iter().any(|a| a == "--no-m2-record");

    let mut clients: Vec<String> = std::fs::read_dir(&corpus)
        .expect("corpus dir")
        .filter_map(|e| e.ok())
        .filter_map(|e| {
            let n = e.file_name().to_string_lossy().to_string();
            n.strip_suffix(".jsonl").map(str::to_string)
        })
        .collect();
    clients.sort();
    assert!(!clients.is_empty(), "no <client>.jsonl files under {corpus:?}");

    let analysis_path = results_dir().join("M2-analysis.jsonl");
    let mut analysis_lines: Vec<String> = vec![
        json!({
            "record": "analysis_run",
            "ts": context_delta_harness::now_rfc3339(),
            "corpus": corpus.display().to_string(),
            "clients": clients,
        })
        .to_string(),
    ];

    let mut summaries: BTreeMap<String, BTreeMap<String, CaseSummary>> = BTreeMap::new();
    for client in &clients {
        let cases = analyze_client(&corpus, client, &mut analysis_lines);
        print_client_summary(client, &cases);
        summaries.insert(client.clone(), cases);
    }

    std::fs::create_dir_all(results_dir()).expect("results dir");
    use std::io::Write;
    let mut f = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(&analysis_path)
        .expect("open analysis jsonl");
    for l in &analysis_lines {
        let _ = writeln!(f, "{l}");
    }
    println!("-> {} ({} lines)", analysis_path.display(), analysis_lines.len());

    if write_m2 {
        let ok = m2_record(&summaries);
        std::process::exit(if ok { 0 } else { 1 });
    }
}

#[derive(Default, Clone)]
struct CaseSummary {
    turns: usize,
    /// (hits, total) over turns idx>=2 — the PRD's steady-state window.
    steady: (usize, usize),
    steady_verbatim: (usize, usize),
    /// (matches, total) where an echo comparison existed.
    echo: (usize, usize),
    /// blob hash -> occurrences across the case.
    blobs: BTreeMap<String, usize>,
    /// turns (idx>=1) that did NOT anchor-hit under v0: (idx, lcp, msgs, sysout_hit).
    breaks: Vec<(u64, usize, usize, bool)>,
    /// turns whose request got SHORTER than the previous one — history
    /// rewinds (edits). A rewind is not a break: the anchor covers the
    /// surviving prefix natively. (idx, lcp, msgs).
    rewinds: Vec<(u64, usize, usize)>,
    /// turns whose request is hash-identical to the previous request —
    /// exact replays (regenerate): full anchor coverage, empty suffix.
    replays: Vec<u64>,
    mutation_classes: Vec<String>,
}

struct VariantState {
    prev_request: Vec<[u8; 32]>,
    prev_assembled: Option<[u8; 32]>,
}

impl VariantState {
    fn new() -> Self {
        Self {
            prev_request: Vec::new(),
            prev_assembled: None,
        }
    }

    fn known(&self) -> Vec<[u8; 32]> {
        let mut k = self.prev_request.clone();
        if let Some(a) = self.prev_assembled {
            k.push(a);
        }
        k
    }
}

fn lcp(a: &[[u8; 32]], b: &[[u8; 32]]) -> usize {
    a.iter().zip(b.iter()).take_while(|(x, y)| x == y).count()
}

/// JCS-of-the-whole-wire-message hashing — the naive counterfactual.
fn verbatim_hashes(wire: &[Value]) -> Vec<[u8; 32]> {
    wire.iter()
        .map(|m| {
            let mut h = blake3::Hasher::new();
            h.update(proxenos_context_canon::MSG_DOMAIN);
            h.update(&encode_jcs(m).expect("jcs"));
            *h.finalize().as_bytes()
        })
        .collect()
}

fn v0_hashes(msgs: &[CanonMsg]) -> Vec<[u8; 32]> {
    msgs.iter().map(|m| m.hash().expect("hash")).collect()
}

fn read_json(path: &Path) -> Option<Value> {
    serde_json::from_slice(&std::fs::read(path).ok()?).ok()
}

/// Extract the response's assistant message in wire shape, whichever way the
/// tap stored it (streamed-assembled or buffered body).
fn response_message(v: &Value) -> Option<Value> {
    v.get("message")
        .cloned()
        .or_else(|| v.pointer("/body/choices/0/message").cloned())
}

fn analyze_client(
    corpus: &Path,
    client: &str,
    out: &mut Vec<String>,
) -> BTreeMap<String, CaseSummary> {
    let jsonl = std::fs::read_to_string(corpus.join(format!("{client}.jsonl"))).expect("jsonl");
    let mut by_case: BTreeMap<String, Vec<CorpusRecord>> = BTreeMap::new();
    let mut case_order: Vec<String> = Vec::new();
    for line in jsonl.lines() {
        if let Ok(Evidence::Corpus(r)) = serde_json::from_str::<Evidence>(line) {
            if !case_order.contains(&r.case) {
                case_order.push(r.case.clone());
            }
            by_case.entry(r.case.clone()).or_default().push(r);
        }
    }

    let mut summaries = BTreeMap::new();
    for case in case_order {
        let mut records = by_case.remove(&case).unwrap_or_default();
        records.sort_by_key(|r| r.turn_idx);
        let mut sum = CaseSummary {
            turns: records.len(),
            ..Default::default()
        };
        let mut st_v0 = VariantState::new();
        let mut st_verb = VariantState::new();
        let mut st_sys = VariantState::new();

        for rec in &records {
            let Some(req) = read_json(&corpus.join(&rec.raw_ref)) else {
                sum.mutation_classes.push("unreadable_raw_request".into());
                continue;
            };
            let wire: Vec<Value> = req
                .get("messages")
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_default();

            let (canon_msgs, canon_notes) =
                canonicalize_messages(&wire).expect("canonicalize corpus turn");
            let h_v0 = v0_hashes(&canon_msgs);
            let h_verb = verbatim_hashes(&wire);
            let sys_filtered: Vec<Value> = wire
                .iter()
                .filter(|m| m.get("role").and_then(Value::as_str) != Some("system"))
                .cloned()
                .collect();
            let (canon_sys, _) = canonicalize_messages(&sys_filtered).expect("canonicalize sysout");
            let h_sys = v0_hashes(&canon_sys);

            // Anchor evaluation per variant.
            let eval = |h: &[[u8; 32]], st: &VariantState| -> (usize, bool) {
                let l = lcp(h, &st.known());
                (l, !h.is_empty() && l >= h.len() - 1)
            };
            let (lcp_v0, hit_v0) = eval(&h_v0, &st_v0);
            let (lcp_verb, hit_verb) = eval(&h_verb, &st_verb);
            let (lcp_sys, hit_sys) = eval(&h_sys, &st_sys);

            // Echo: does the client's copy of the previous assistant reply
            // canonicalize to what the node actually sent?
            let echo_match = if !st_v0.prev_request.is_empty()
                && lcp(&h_v0, &st_v0.prev_request) == st_v0.prev_request.len()
                && h_v0.len() > st_v0.prev_request.len()
            {
                st_v0
                    .prev_assembled
                    .map(|a| h_v0[st_v0.prev_request.len()] == a)
            } else {
                None
            };

            // Mutation-class observations for this turn.
            let mut classes: Vec<String> = Vec::new();
            let mut extra_fields: Vec<String> = Vec::new();
            for m in &wire {
                if let Some(o) = m.as_object() {
                    for k in o.keys() {
                        if !KNOWN_MSG_FIELDS.contains(&k.as_str())
                            && !extra_fields.contains(k)
                        {
                            extra_fields.push(k.clone());
                        }
                    }
                }
            }
            for k in &extra_fields {
                classes.push(format!("extra_field:{k}"));
            }
            if rec.turn_idx >= 1 && !hit_v0 {
                classes.push("prefix_break".into());
            }
            if rec.turn_idx >= 1 && hit_v0 && !hit_verb {
                classes.push("verbatim_instability".into());
            }
            if echo_match == Some(false) {
                classes.push("echo_divergence".into());
            }
            for n in &canon_notes {
                classes.push(format!("canon_note:{n}"));
            }

            // Blobs seen this turn.
            let mut blob_hex: Vec<String> = Vec::new();
            for m in &canon_msgs {
                for p in &m.parts {
                    if let ContentPart::Blob { blob, .. } = p {
                        let hx = hex(blob);
                        *sum.blobs.entry(hx.clone()).or_default() += 1;
                        blob_hex.push(hx);
                    }
                }
            }

            // Steady-state windows + break catalog.
            if rec.turn_idx >= 2 {
                sum.steady.1 += 1;
                sum.steady.0 += hit_v0 as usize;
                sum.steady_verbatim.1 += 1;
                sum.steady_verbatim.0 += hit_verb as usize;
            }
            if let Some(e) = echo_match {
                sum.echo.1 += 1;
                sum.echo.0 += e as usize;
            }
            if rec.turn_idx >= 1 && !hit_v0 {
                sum.breaks.push((rec.turn_idx, lcp_v0, h_v0.len(), hit_sys));
            }
            if rec.turn_idx >= 1 && h_v0.len() < st_v0.prev_request.len() {
                sum.rewinds.push((rec.turn_idx, lcp_v0, h_v0.len()));
            }
            if rec.turn_idx >= 1 && h_v0 == st_v0.prev_request {
                sum.replays.push(rec.turn_idx);
            }
            for c in &classes {
                if !sum.mutation_classes.contains(c) {
                    sum.mutation_classes.push(c.clone());
                }
            }

            out.push(
                json!({
                    "record": "analysis",
                    "client": client,
                    "case": case,
                    "turn_idx": rec.turn_idx,
                    "msgs": h_v0.len(),
                    "lcp_v0": lcp_v0, "anchor_hit_v0": hit_v0,
                    "lcp_verbatim": lcp_verb, "anchor_hit_verbatim": hit_verb,
                    "lcp_sysout": lcp_sys, "anchor_hit_sysout": hit_sys,
                    "echo_match": echo_match,
                    "mutation_classes": classes,
                    "blobs": blob_hex,
                })
                .to_string(),
            );

            // Advance the per-variant known state with this turn's request +
            // the node's completed response (the speculative extension).
            let assembled = rec
                .response_ref
                .as_ref()
                .and_then(|r| read_json(&corpus.join(r)))
                .and_then(|v| response_message(&v));
            st_v0.prev_request = h_v0;
            st_verb.prev_request = h_verb;
            st_sys.prev_request = h_sys;
            (st_v0.prev_assembled, st_verb.prev_assembled, st_sys.prev_assembled) = match &assembled
            {
                Some(msg) => {
                    let (cm, _) =
                        canonicalize_messages(std::slice::from_ref(msg)).expect("canon response");
                    let v0 = cm[0].hash().expect("hash");
                    let verb = verbatim_hashes(std::slice::from_ref(msg))[0];
                    (Some(v0), Some(verb), Some(v0))
                }
                None => (None, None, None),
            };
        }
        summaries.insert(case, sum);
    }
    summaries
}

fn print_client_summary(client: &str, cases: &BTreeMap<String, CaseSummary>) {
    println!("\n### {client}");
    for (case, s) in cases {
        println!(
            "  {case}: {} turns | steady-state v0 {}/{} | verbatim {}/{} | echo {}/{} | blobs {:?} | breaks {:?} | rewinds {:?} | classes {:?}",
            s.turns,
            s.steady.0,
            s.steady.1,
            s.steady_verbatim.0,
            s.steady_verbatim.1,
            s.echo.0,
            s.echo.1,
            s.blobs.values().collect::<Vec<_>>(),
            s.breaks,
            s.rewinds,
            s.mutation_classes,
        );
    }
}

/// The M2 RunRecord — the G1-root kill criterion on the scripted reference,
/// plus the recorded evidence closing open questions 3 and 4's sub-parts.
fn m2_record(all: &BTreeMap<String, BTreeMap<String, CaseSummary>>) -> bool {
    let mut r = Results::new("M2");

    let Some(reference) = all.get(REFERENCE_CLIENT) else {
        r.note(format!("reference client '{REFERENCE_CLIENT}' not in corpus"));
        r.assert_true("reference_corpus_present", false);
        return r.finish();
    };
    r.assert(
        "reference_all_five_cases_present",
        5,
        reference.len() as i64,
    );

    if let Some(lt) = reference.get("long-text") {
        let rate = lt.steady.0 as f64 / lt.steady.1.max(1) as f64;
        r.record("reference_steady_state_window", format!("{}/{}", lt.steady.0, lt.steady.1));
        // THE ROOT KILL CRITERION (G1): the scripted reference must hold
        // ≥99% steady-state anchor hits or canonicalization is unsound.
        r.assert("g1_root_reference_steady_state_ge_99", true, rate >= 0.99);
        let echo_rate = lt.echo.0 as f64 / lt.echo.1.max(1) as f64;
        r.record("reference_echo_match_rate", format!("{:.3}", echo_rate));
        r.record(
            "reference_verbatim_counterfactual",
            format!("{}/{}", lt.steady_verbatim.0, lt.steady_verbatim.1),
        );
    } else {
        r.assert_true("g1_root_reference_steady_state_ge_99", false);
    }

    if let Some(mm) = reference.get("multimodal") {
        // The repeated attachment collapses to ONE content hash seen twice.
        r.assert("multimodal_distinct_blobs", 1, mm.blobs.len() as i64);
        r.assert(
            "multimodal_repeat_blob_occurrences_ge_2",
            true,
            mm.blobs.values().next().map(|c| *c >= 2).unwrap_or(false),
        );
    } else {
        r.assert_true("multimodal_case_present", false);
    }

    if let Some(eh) = reference.get("edited-history") {
        // A GUI-style edit truncates history and replays with the edited
        // message as the request's new TAIL — the anchor covers the
        // surviving prefix natively, so the correct expectation is a REWIND
        // and ZERO breaks. (The first M2 run recorded a FAIL here: the
        // harness criterion wrongly expected a break — the recast is the
        // finding, kept per the as-built rule.)
        r.assert("edited_history_breaks", 0, eh.breaks.len() as i64);
        r.assert("edited_history_rewinds_once", 1, eh.rewinds.len() as i64);
        if let Some((idx, l, msgs)) = eh.rewinds.first() {
            r.record(
                "edited_history_rewind",
                format!("turn {idx}: lcp {l}/{msgs} — the edit is the new suffix"),
            );
            r.assert_true("edited_history_prefix_survives_edit", *l == msgs - 1);
        }
    }

    if let Some(rg) = reference.get("regenerate") {
        // Regeneration is INVISIBLE at the request layer: dropping the last
        // assistant reply and re-asking reproduces the previous request
        // byte-for-byte — an exact replay (full anchor coverage, empty
        // suffix), not a rewind and not a break. (The first recast run
        // recorded a FAIL expecting a rewind — the replay observation is
        // the finding.)
        r.assert("regenerate_breaks", 0, rg.breaks.len() as i64);
        r.assert(
            "regenerate_is_exact_replay",
            true,
            !rg.replays.is_empty(),
        );
        r.record("regenerate_replay_turns", format!("{:?}", rg.replays));
    }

    if let Some(se) = reference.get("system-prompt-edit") {
        // v0 (system in-chain): the mid-conversation system edit invalidates
        // the ENTIRE chain (lcp 0)…
        r.assert("system_edit_breaks_v0", 1, se.breaks.len() as i64);
        if let Some((idx, l, _, sysout_hit)) = se.breaks.first() {
            r.assert("system_edit_v0_lcp_is_zero", 0, *l as i64);
            // …while the sysout variant sails through — open question 3's
            // envelope-side design option, measured.
            r.assert_true("system_edit_sysout_variant_holds", *sysout_hit);
            r.record("system_edit_break_turn", *idx as i64);
        }
        // The verbatim counterfactual on this case: the backend emitted
        // reasoning_content here, and hashing it kills every turn — the
        // live H1 "naive hashing fails / canonical holds" datum.
        r.record(
            "system_edit_verbatim_counterfactual",
            format!("{}/{}", se.steady_verbatim.0, se.steady_verbatim.1),
        );
    }

    // GUI-tier coverage (G1: ≥2 of the ≥3 GUI clients at ≥90% steady state).
    // The steady-state metric is the LONG-TEXT window (turns 3+ over a long
    // conversation) — the SAME metric the reference root uses (`lt.steady`
    // above), computed per GUI client on its long-text case. It is NOT a fold
    // over all cases: edited-history / regenerate / system-prompt-edit are
    // DESIGNED to break the chain and are scored by their own criteria, so
    // folding them into "steady state" mismeasures canonical stability (a
    // client with rich mutation captures would score worse than one with only
    // long-text). Below-threshold clients stay cataloged + non-blocking.
    let gui_clients: Vec<&String> = all.keys().filter(|c| c != &REFERENCE_CLIENT).collect();
    let long_text_rate = |c: &String| -> f64 {
        let steady = all[c].get("long-text").map(|s| s.steady).unwrap_or((0, 0));
        steady.0 as f64 / steady.1.max(1) as f64
    };
    for c in &gui_clients {
        r.record(
            format!("gui_{c}_steady_state_rate").as_str(),
            format!("{:.3}", long_text_rate(c)),
        );
    }
    if gui_clients.len() < 3 {
        r.defer(
            "g1_gui_tier_ge_90_for_2_of_3",
            &format!("GUI roster below minimum ({}/3 captured)", gui_clients.len()),
        );
    } else {
        let passing = gui_clients
            .iter()
            .filter(|c| long_text_rate(c) >= 0.90)
            .count();
        r.assert("g1_gui_tier_ge_90_for_2_of_3", true, passing >= 2);
    }

    let ok = r.finish();
    if !ok {
        eprintln!("\n!!! G1 ROOT KILL SIGNAL — canonicalization failed on the scripted reference.");
        eprintln!("!!! Per the PRD: record and STOP. No milestone-3 work.");
    }
    ok
}
