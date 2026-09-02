// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC
//! The delta protocol's typed frames + the initiator-side state and retry
//! ladder (milestone 3). Pure logic — no I/O — so the ladder and split
//! computations unit-test without a mesh.
//!
//! Wire hygiene (resolved-decisions ledger entries 2, 3, 7): the anchor and
//! every candidate are content chain-hashes and NOTHING else — no session
//! ids, no app ids, no per-client anything. The initiator's entire delta
//! state is [`AckedState`]: chain-head and blob hashes with LRU order — a
//! droppable cache whose loss costs bandwidth, never correctness.

use std::collections::HashMap;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::render::hex_decode32;
use proxenos_context_canon::hex;

/// Tag-1 body. `request_head` rides every turn: the node recomputes the
/// chain over `reconstructed_prefix + suffix` and refuses on mismatch — a
/// 32-byte end-to-end integrity check on EVERY turn (verification turns
/// then only localize divergence).
#[derive(Serialize, Deserialize, Debug, Clone)]
pub struct ReqHeader {
    /// Chain head of the prefix the node is believed to hold. `None` =
    /// full-body stateless (always valid, forever).
    pub anchor: Option<String>,
    /// Chain head of the FULL request transcript.
    pub request_head: String,
    /// Fallback anchors (newest-first, exponentially spaced acked heads
    /// below the anchor) — the node names the newest one it holds in a
    /// NACK, which is what makes "the node's last known chain" computable
    /// at all (ancestry is not derivable from opaque digests).
    pub candidate_anchors: Vec<String>,
    /// Messages in the suffix payload (may be 0 — regenerate is an exact
    /// replay: anchor + empty suffix is a valid request, M2-bound).
    pub suffix_count: u64,
    /// Blob-push frames following the suffix payload.
    pub blob_pushes: u64,
    /// Suffix payload zstd-compressed (the ONLY compressed frame).
    pub zstd: bool,
    /// A verification turn: a full-transcript payload follows; the node
    /// byte-compares its reconstruction against it.
    pub verify: bool,
    /// The request body minus `messages`, verbatim — never chained.
    pub envelope: Value,
}

#[derive(Serialize, Deserialize, Debug, Clone)]
pub struct RespHeaderMsg {
    pub status: u16,
    pub content_type: String,
}

/// Tag-6 body. `ack == None` on a non-success backend outcome (ack ⇒
/// reconstructable is granted only on successful completion).
#[derive(Serialize, Deserialize, Debug, Clone)]
pub struct RespEndMsg {
    pub ack: Option<AckMsg>,
}

/// The ack NAMES its heads (M2-bound): a client whose echo canonicalizes
/// differently simply never matches `speculative_head` and degrades cleanly
/// to `request_head`.
#[derive(Serialize, Deserialize, Debug, Clone)]
pub struct AckMsg {
    /// Chain head over the request transcript as served.
    pub request_head: String,
    /// Chain head after the node speculatively extended with its own
    /// completed assistant response.
    pub speculative_head: Option<String>,
    /// Blob hashes the node now holds among those this request referenced
    /// or pushed — feeds the initiator's acked-blob set.
    pub stored_blobs: Vec<String>,
    /// Backend-reported stats where available (the H6 carrier — LM Studio
    /// native `stats`), observational only.
    pub backend_stats: Option<Value>,
}

#[derive(Serialize, Deserialize, Debug, Clone)]
pub struct NackMsg {
    /// The newest candidate anchor the node holds (its "last known chain"
    /// for this conversation), if any.
    pub known_anchor: Option<String>,
    /// Blob hashes the node needs pushed before it can render.
    pub missing_blobs: Vec<String>,
}

#[derive(Serialize, Deserialize, Debug, Clone)]
pub struct AlarmMsg {
    pub reason: String,
    pub detail: String,
}

// ---------------------------------------------------------------------------
// Initiator state: acked chain heads + acked blob hashes, LRU, capped.
// ---------------------------------------------------------------------------

/// An LRU set of 32-byte hashes (insertion/touch-ordered via a monotonic
/// sequence; O(n) eviction scan — spike-grade, the SEMANTICS are what G4
/// measures). Per-entry cost is the H4 accounting basis.
struct LruSet {
    map: HashMap<[u8; 32], u64>,
    seq: u64,
    cap: usize,
    pub evictions: u64,
}

/// Documented per-entry estimate for `state_bytes`: 32-byte hash + 8-byte
/// sequence + ~16 bytes of HashMap bucket overhead. Honest within the H4
/// gate's margin; the gate is ≤100 bytes/tracked message effective.
pub const STATE_BYTES_PER_ENTRY: u64 = 56;

impl LruSet {
    fn new(cap: usize) -> Self {
        Self {
            map: HashMap::new(),
            seq: 0,
            cap,
            evictions: 0,
        }
    }

    fn insert(&mut self, h: [u8; 32]) {
        self.seq += 1;
        self.map.insert(h, self.seq);
        while self.map.len() > self.cap {
            let Some(oldest) = self.map.iter().min_by_key(|(_, s)| **s).map(|(h, _)| *h)
            else {
                break;
            };
            self.map.remove(&oldest);
            self.evictions += 1;
        }
    }

    fn touch(&mut self, h: &[u8; 32]) -> bool {
        if let Some(s) = self.map.get_mut(h) {
            self.seq += 1;
            *s = self.seq;
            true
        } else {
            false
        }
    }

    fn contains(&self, h: &[u8; 32]) -> bool {
        self.map.contains_key(h)
    }

    fn len(&self) -> usize {
        self.map.len()
    }
}

/// Everything the initiator holds between turns. Hashes only.
pub struct AckedState {
    heads: LruSet,
    blobs: LruSet,
}

/// The split decision for one request.
#[derive(Debug, PartialEq)]
pub struct Split {
    /// Index into the request's chain heads of the chosen anchor (the
    /// suffix starts at `anchor_idx + 1`). `None` = full body.
    pub anchor_idx: Option<usize>,
    /// Fallback anchors for the header (newest-first).
    pub candidates: Vec<[u8; 32]>,
}

/// How many candidate anchors ride the header (~8 × 32 B ≈ 256 B).
const MAX_CANDIDATES: usize = 8;

impl AckedState {
    /// `cap_msgs` bounds the head set (the G4 eviction knob); the blob set
    /// shares the same cap (blob refs are per-attachment, far sparser).
    pub fn new(cap_msgs: usize) -> Self {
        Self {
            heads: LruSet::new(cap_msgs),
            blobs: LruSet::new(cap_msgs),
        }
    }

    /// Longest acked prefix of `heads` (touching the hit), plus the
    /// exponentially-spaced acked fallbacks below it.
    pub fn split(&mut self, heads: &[[u8; 32]]) -> Split {
        let mut anchor_idx = None;
        for (i, h) in heads.iter().enumerate().rev() {
            if self.heads.touch(h) {
                anchor_idx = Some(i);
                break;
            }
        }
        let candidates = match anchor_idx {
            None => Vec::new(),
            Some(idx) => {
                let mut out = Vec::new();
                let mut back = 1usize;
                while back <= idx && out.len() < MAX_CANDIDATES {
                    let i = idx - back;
                    if self.heads.contains(&heads[i]) {
                        out.push(heads[i]);
                    }
                    back *= 2;
                }
                out
            }
        };
        Split {
            anchor_idx,
            candidates,
        }
    }

    /// After an ack: mark EVERY prefix head of the served request (the node
    /// stored the whole transcript, so every prefix is reconstructable —
    /// and edited-history rewinds need the intermediate anchors), plus the
    /// speculative head.
    pub fn mark_request_acked(&mut self, heads: &[[u8; 32]], speculative: Option<[u8; 32]>) {
        for h in heads {
            self.heads.insert(*h);
        }
        if let Some(s) = speculative {
            self.heads.insert(s);
        }
    }

    pub fn mark_blobs(&mut self, blobs: &[[u8; 32]]) {
        for b in blobs {
            self.blobs.insert(*b);
        }
    }

    pub fn blob_acked(&self, b: &[u8; 32]) -> bool {
        self.blobs.contains(b)
    }

    pub fn head_acked(&self, h: &[u8; 32]) -> bool {
        self.heads.contains(h)
    }

    /// The H4 carriers.
    pub fn state_msgs_tracked(&self) -> u64 {
        self.heads.len() as u64
    }

    pub fn state_bytes(&self) -> u64 {
        (self.heads.len() as u64 + self.blobs.len() as u64) * STATE_BYTES_PER_ENTRY
    }

    pub fn head_evictions(&self) -> u64 {
        self.heads.evictions
    }

    /// Drop everything (the initiator-restart stand-in is a process kill;
    /// this is the flush-index debug injector).
    pub fn flush(&mut self) {
        self.heads = LruSet::new(self.heads.cap);
        self.blobs = LruSet::new(self.blobs.cap);
    }
}

/// The retry ladder, as a pure decision: given a NACK, pick the next
/// attempt's anchor index. `None` = the guaranteed-terminal rung (full
/// suffix + proactive push of every transcript blob).
pub fn plan_after_nack(nack: &NackMsg, heads: &[[u8; 32]]) -> Option<usize> {
    let known = nack.known_anchor.as_deref().and_then(hex_decode32)?;
    heads.iter().position(|h| *h == known)
}

/// Hex forms for the header.
pub fn hex_vec(hashes: &[[u8; 32]]) -> Vec<String> {
    hashes.iter().map(hex).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn h(n: u8) -> [u8; 32] {
        [n; 32]
    }

    #[test]
    fn split_finds_longest_acked_prefix_and_spaced_candidates() {
        let mut st = AckedState::new(1000);
        let heads: Vec<[u8; 32]> = (0..10).map(h).collect();
        st.mark_request_acked(&heads[..8], None);

        let split = st.split(&heads);
        assert_eq!(split.anchor_idx, Some(7));
        // Exponential spacing below 7: 6, 5, 3 — all acked.
        assert_eq!(split.candidates, vec![h(6), h(5), h(3)]);
    }

    #[test]
    fn split_none_when_nothing_acked() {
        let mut st = AckedState::new(1000);
        let heads: Vec<[u8; 32]> = (0..3).map(h).collect();
        let split = st.split(&heads);
        assert_eq!(split.anchor_idx, None);
        assert!(split.candidates.is_empty());
    }

    #[test]
    fn regenerate_exact_replay_splits_to_empty_suffix() {
        // M2 binding: the previous request's FULL head is acked (it was
        // served), so an exact replay anchors at the last message — an
        // empty suffix.
        let mut st = AckedState::new(1000);
        let heads: Vec<[u8; 32]> = (0..5).map(h).collect();
        st.mark_request_acked(&heads, None);
        let split = st.split(&heads);
        assert_eq!(split.anchor_idx, Some(4));
    }

    #[test]
    fn speculative_head_hits_when_client_echoes() {
        let mut st = AckedState::new(1000);
        let turn1: Vec<[u8; 32]> = (0..2).map(h).collect();
        st.mark_request_acked(&turn1, Some(h(2)));
        // Next turn: request = turn1 + echoed assistant (head h(2)) + new
        // user msg (h(3)) — the speculative head is the anchor.
        let turn2 = vec![h(0), h(1), h(2), h(3)];
        let split = st.split(&turn2);
        assert_eq!(split.anchor_idx, Some(2));
    }

    #[test]
    fn edited_history_rewind_hits_intermediate_head() {
        // M2 binding: a GUI edit truncates + replays — the anchor is an
        // INTERMEDIATE acked head, which mark_request_acked recorded.
        let mut st = AckedState::new(1000);
        let heads: Vec<[u8; 32]> = (0..8).map(h).collect();
        st.mark_request_acked(&heads, None);
        let rewound = vec![h(0), h(1), h(2), h(99)]; // edit at index 3
        let split = st.split(&rewound);
        assert_eq!(split.anchor_idx, Some(2));
    }

    #[test]
    fn ladder_resplits_at_known_anchor_else_full() {
        let heads: Vec<[u8; 32]> = (0..6).map(h).collect();
        let nack = NackMsg {
            known_anchor: Some(hex(&h(3))),
            missing_blobs: vec![],
        };
        assert_eq!(plan_after_nack(&nack, &heads), Some(3));

        let unknown = NackMsg {
            known_anchor: Some(hex(&h(42))),
            missing_blobs: vec![],
        };
        assert_eq!(plan_after_nack(&unknown, &heads), None);

        let none = NackMsg {
            known_anchor: None,
            missing_blobs: vec![],
        };
        assert_eq!(plan_after_nack(&none, &heads), None);
    }

    #[test]
    fn cap_evicts_lru_and_degrades_split_never_errors() {
        // The G4 mechanism: a tiny cap over a long conversation evicts old
        // heads; split still succeeds (later anchor or full body).
        let mut st = AckedState::new(4);
        let heads: Vec<[u8; 32]> = (0..20).map(h).collect();
        st.mark_request_acked(&heads, None);
        assert_eq!(st.state_msgs_tracked(), 4);
        assert!(st.head_evictions() > 0);
        let split = st.split(&heads);
        assert_eq!(split.anchor_idx, Some(19)); // newest survived
        // A rewind to a long-evicted prefix degrades to full body.
        let old = vec![h(0), h(1)];
        assert_eq!(st.split(&old).anchor_idx, None);
        // H4: per-entry accounting stays under the 100-byte gate.
        assert!(st.state_bytes() / st.state_msgs_tracked().max(1) <= 100);
    }
}
