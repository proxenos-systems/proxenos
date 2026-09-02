// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC
//! Evidence discipline: every run writes machine-checkable pass/fail-vs-criteria
//! to append-only JSONL under `results/`. `pass` is computed at runtime from the
//! observed value — a criterion cannot be green without the run producing it.
//! A deferred criterion is recorded with its gate and never masks as pass, so a
//! run with any deferral is `PARTIAL`, not `PASS`.
//!
//! Mirrors `spikes/iroh-mesh/src/results.rs` (the recorded template); the one
//! shape change is `milestone` in place of `hypothesis`/`iroh_version` — this
//! spike's H1–H6 map onto gates inside milestone analysis records instead.

use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

use serde::Serialize;
use serde_json::Value;

#[derive(Serialize)]
pub struct Criterion {
    pub id: String,
    pub expected: Value,
    pub actual: Value,
    /// `Some(true|false)` for an evaluated criterion; `None` for a deferred one.
    pub pass: Option<bool>,
    pub status: &'static str, // "evaluated" | "deferred"
    #[serde(skip_serializing_if = "Option::is_none")]
    pub gate: Option<String>,
}

#[derive(Serialize)]
pub struct RunRecord {
    pub milestone: String,
    pub run_id: String,
    pub host: String,
    pub criteria: Vec<Criterion>,
    pub verdict: String, // "PASS" | "FAIL" | "PARTIAL"
    pub notes: Vec<String>,
}

pub struct Results {
    milestone: String,
    criteria: Vec<Criterion>,
    notes: Vec<String>,
}

impl Results {
    pub fn new(milestone: &str) -> Self {
        Self {
            milestone: milestone.to_string(),
            criteria: Vec::new(),
            notes: Vec::new(),
        }
    }

    /// Record an evaluated criterion; `pass = (expected == actual)`.
    pub fn assert(&mut self, id: &str, expected: impl Into<Value>, actual: impl Into<Value>) {
        let expected = expected.into();
        let actual = actual.into();
        let pass = expected == actual;
        self.criteria.push(Criterion {
            id: id.to_string(),
            expected,
            actual,
            pass: Some(pass),
            status: "evaluated",
            gate: None,
        });
    }

    /// Convenience: assert an observed boolean is `true`.
    pub fn assert_true(&mut self, id: &str, actual: bool) {
        self.assert(id, true, actual);
    }

    /// Record a metric with no pass/fail (informational; always "passes" so it
    /// doesn't fail the verdict, but the observed value is captured).
    pub fn record(&mut self, id: &str, actual: impl Into<Value>) {
        let actual = actual.into();
        self.criteria.push(Criterion {
            id: id.to_string(),
            expected: Value::String("(recorded)".into()),
            actual,
            pass: Some(true),
            status: "evaluated",
            gate: None,
        });
    }

    /// Record a deferred criterion (gated on a later milestone or hardware).
    /// Never masks as pass; forces the verdict to `PARTIAL`.
    pub fn defer(&mut self, id: &str, gate: &str) {
        self.criteria.push(Criterion {
            id: id.to_string(),
            expected: Value::Null,
            actual: Value::Null,
            pass: None,
            status: "deferred",
            gate: Some(gate.to_string()),
        });
    }

    pub fn note(&mut self, s: impl Into<String>) {
        self.notes.push(s.into());
    }

    fn verdict(&self) -> &'static str {
        let any_deferred = self.criteria.iter().any(|c| c.status == "deferred");
        let any_fail = self.criteria.iter().any(|c| c.pass == Some(false));
        if any_fail {
            "FAIL"
        } else if any_deferred {
            "PARTIAL"
        } else {
            "PASS"
        }
    }

    /// Write the JSONL record and print a human summary. Returns `true` iff no
    /// criterion actually FAILED (a PARTIAL — deferrals only — is a clean
    /// milestone result; the deferred ids are later milestones' entry gates).
    pub fn finish(self) -> bool {
        let verdict = self.verdict().to_string();
        let run_id = run_id();
        let host = std::env::var("PROXENOS_SPIKE_HOST").unwrap_or_else(|_| "dev-mac".to_string());
        let record = RunRecord {
            milestone: self.milestone.clone(),
            run_id,
            host,
            criteria: self.criteria,
            verdict: verdict.clone(),
            notes: self.notes,
        };

        // Human summary to stdout.
        println!("\n=== {} : {} ===", record.milestone, record.verdict);
        for c in &record.criteria {
            let mark = match (c.status, c.pass) {
                ("deferred", _) => "DEFER",
                (_, Some(true)) => " ok  ",
                (_, Some(false)) => "FAIL ",
                _ => "  ?  ",
            };
            if c.status == "deferred" {
                println!(
                    "  [{}] {}  (gate: {})",
                    mark,
                    c.id,
                    c.gate.as_deref().unwrap_or("?")
                );
            } else {
                println!(
                    "  [{}] {}  expected={} actual={}",
                    mark, c.id, c.expected, c.actual
                );
            }
        }
        for n in &record.notes {
            println!("  note: {n}");
        }

        // Append JSONL.
        let dir = results_dir();
        let _ = fs::create_dir_all(&dir);
        let path = dir.join(format!("{}.jsonl", record.milestone));
        match OpenOptions::new().create(true).append(true).open(&path) {
            Ok(mut f) => {
                let line = serde_json::to_string(&record).unwrap_or_default();
                let _ = writeln!(f, "{line}");
                println!("  -> {}", path.display());
            }
            Err(e) => eprintln!("  !! could not write results: {e}"),
        }

        verdict != "FAIL"
    }
}

/// `PROXENOS_SPIKE_RESULTS` overrides the compile-time default — required for
/// runs on another box (the baked-in Mac path doesn't exist there) and for
/// scratch runs that must not touch the recorded evidence.
pub fn results_dir() -> PathBuf {
    std::env::var("PROXENOS_SPIKE_RESULTS")
        .map(PathBuf::from)
        .unwrap_or_else(|_| {
            PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                .join("..")
                .join("results")
        })
}

fn run_id() -> String {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    format!("{nanos}-{}", std::process::id())
}
