// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC
//! Typed JSONL evidence records — the four schemas pinned in the PRD
//! (`docs/spikes/context-delta-transport.md` → "Instrumentation and evidence
//! discipline"). One record per line, append-only. The PRD's field sets are
//! the minimum; additions are append-only (extra fields never replace or
//! rename a pinned one).

use serde::{Deserialize, Serialize};

/// Envelope for reading mixed evidence files back (the M2 analysis reads
/// corpus files this way).
#[derive(Serialize, Deserialize, Debug)]
#[serde(tag = "record", rename_all = "snake_case")]
pub enum Evidence {
    Header(HeaderRecord),
    Turn(TurnRecord),
    Fault(FaultRecord),
    Corpus(CorpusRecord),
}

/// First line of every evidence file — the reproducibility header. Fields
/// that don't apply to a given file kind (e.g. relay/link for an
/// unconditioned corpus capture) are `null`, never omitted-by-meaning.
#[derive(Serialize, Deserialize, Debug)]
pub struct HeaderRecord {
    pub branch_commit: String,
    /// `None` before milestone 3 (no mesh hop in the corpus/canon milestones).
    pub iroh_version: Option<String>,
    pub quinn_windows: Option<QuinnWindows>,
    pub relay: Option<String>,
    /// The exact tc/netem invocation on conditioned runs.
    pub link_profile: Option<String>,
    pub backend: Option<BackendInfo>,
    pub corpus_clients: Vec<ClientInfo>,
    /// How the direct path was suppressed on relay-forced runs (the M1.1
    /// field precedent: "udp-firewall" | "path-selector"; `None` on
    /// unforced/local runs). Append-only schema addition at milestone 5.
    #[serde(default)]
    pub direct_block_mechanism: Option<String>,
}

#[derive(Serialize, Deserialize, Debug)]
pub struct QuinnWindows {
    pub stream_rx: u64,
    pub conn_rx: u64,
}

#[derive(Serialize, Deserialize, Debug)]
pub struct BackendInfo {
    pub kind: String, // "lmstudio" | "omlx"
    pub version: String,
}

#[derive(Serialize, Deserialize, Debug)]
pub struct ClientInfo {
    pub client: String,
    pub version: String,
}

/// One per inference turn (milestones 3+; schema pinned from birth).
/// `bytes_wire_*` are measured at the mesh stream layer, not estimated from
/// body sizes. `state_bytes`/`state_msgs_tracked` are the H4 carrier.
#[derive(Serialize, Deserialize, Debug)]
pub struct TurnRecord {
    pub ts: String,
    pub session: String,
    pub turn_idx: u64,
    pub client: String,
    pub path: String, // "direct" | "relay"
    pub link_profile: String,
    pub delta_enabled: bool,
    pub anchor_sent: bool,
    pub anchor_hit: bool,
    pub prefix_msgs: u64,
    pub suffix_msgs: u64,
    pub bytes_body_stateless_equiv: u64,
    pub bytes_wire_sent: u64,
    pub bytes_wire_recv: u64,
    pub blobs_sent: u64,
    pub blobs_reffed: u64,
    pub zstd: String, // "on" | "off"
    pub state_bytes: u64,
    pub state_msgs_tracked: u64,
    pub ttft_ms: u64,
    pub e2e_ms: u64,
    pub backend_prefill_ms: Option<u64>,
    pub canon_notes: Vec<String>,
}

/// One per fault-matrix trial (milestone 4).
#[derive(Serialize, Deserialize, Debug)]
pub struct FaultRecord {
    pub ts: String,
    pub scenario: String,
    pub injected_at_turn: u64,
    pub recovery_path: String,
    pub turns_to_converge: u64,
    pub divergence: bool,
    pub notes: String,
}

/// One per captured client request (milestone 2 corpus).
/// `mutation_classes` is empty at capture time — the offline analysis fills
/// its own copies; the capture record stays raw. `raw_ref`/`response_ref`
/// are paths relative to the evidence file's directory.
#[derive(Serialize, Deserialize, Debug)]
pub struct CorpusRecord {
    pub client: String,
    pub client_version: String,
    pub platform: String,
    pub turn_idx: u64,
    pub mutation_classes: Vec<String>,
    pub raw_ref: String,
    // Append-only additions beyond the PRD minimum:
    /// Which scripted case this turn belongs to (long-text | multimodal |
    /// edited-history | regenerate | system-prompt-edit).
    pub case: String,
    pub ts: String,
    /// The assembled assistant response for this turn (needed for the
    /// assistant-echo stability question, open question 4).
    pub response_ref: Option<String>,
    pub user_agent: Option<String>,
}

/// Serialize one evidence record as a JSONL line.
pub fn to_line(e: &Evidence) -> String {
    serde_json::to_string(e).unwrap_or_default()
}
