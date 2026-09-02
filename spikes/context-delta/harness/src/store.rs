// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC
//! The node's RAM stores (milestone 3): transcript entries keyed by chain
//! head, and blob bytes keyed by content hash. Both LRU + TTL.
//!
//! The transcript store holds ONE entry per message — `head → (msg,
//! parent_head)` — and reconstructs any prefix by walking parent pointers
//! to genesis. That shape gives the two M2-bound behaviors for free:
//! any acked-prefix anchor is servable (a GUI edit rewinds to an
//! intermediate head), and regenerate's second child of the same parent
//! coexists with the first.
//!
//! Eviction semantics: a reconstruct TOUCHES every ancestor entry (and the
//! caller touches every referenced blob), because evicting a cold interior
//! ancestor would silently break every hot descendant. A missing or
//! TTL-expired hop is an anchor miss — the protocol degrades to a fuller
//! suffix / full body, never to an error (droppable-cache law, mirrored
//! node-side).
//!
//! This is the spike stand-in for the PRD's named NEW at-rest surface
//! (plaintext user content on a node). Synthetic conversations ONLY ever
//! enter it; the production posture is deferred ledger 4.

use std::collections::HashMap;
use std::time::{Duration, Instant};

use proxenos_context_canon::CanonMsg;

struct MsgEntry {
    msg: CanonMsg,
    parent: Option<[u8; 32]>,
    touched: Instant,
}

/// Hit/miss/eviction counters (exposed at the node's debug endpoint and
/// folded into the open-question-5 store-policy evidence).
#[derive(Debug, Default, Clone, serde::Serialize)]
pub struct StoreCounters {
    pub hits: u64,
    pub misses: u64,
    pub evictions: u64,
    pub inserts: u64,
}

pub struct TranscriptStore {
    entries: HashMap<[u8; 32], MsgEntry>,
    cap: usize,
    ttl: Duration,
    pub counters: StoreCounters,
}

impl TranscriptStore {
    pub fn new(cap: usize, ttl: Duration) -> Self {
        Self {
            entries: HashMap::new(),
            cap,
            ttl,
            counters: StoreCounters::default(),
        }
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Insert one message entry (idempotent — content addressing makes a
    /// re-insert byte-identical by construction).
    pub fn insert(&mut self, head: [u8; 32], msg: CanonMsg, parent: Option<[u8; 32]>) {
        self.counters.inserts += 1;
        self.entries.insert(
            head,
            MsgEntry {
                msg,
                parent,
                touched: Instant::now(),
            },
        );
        self.evict_over_cap();
    }

    /// Reconstruct the transcript anchored at `head` (inclusive), walking
    /// parent pointers to genesis. Touches every ancestor on success. Any
    /// missing or TTL-expired hop ⇒ `None` (anchor miss).
    pub fn reconstruct(&mut self, head: &[u8; 32]) -> Option<Vec<CanonMsg>> {
        let now = Instant::now();
        // Walk first (immutable), then touch — a partial walk must not
        // refresh entries on a path that turns out broken.
        let mut chain: Vec<[u8; 32]> = Vec::new();
        let mut cursor = *head;
        loop {
            let Some(e) = self.entries.get(&cursor) else {
                self.counters.misses += 1;
                return None;
            };
            if now.duration_since(e.touched) > self.ttl {
                self.counters.misses += 1;
                return None;
            }
            chain.push(cursor);
            match e.parent {
                Some(p) => cursor = p,
                None => break,
            }
        }
        chain.reverse();
        let mut msgs = Vec::with_capacity(chain.len());
        for h in &chain {
            let e = self.entries.get_mut(h).expect("walked entry");
            e.touched = now;
            msgs.push(e.msg.clone());
        }
        self.counters.hits += 1;
        Some(msgs)
    }

    /// Does the store hold this head, un-expired? (No touch, no counter —
    /// the candidate-anchor probe.)
    pub fn contains_live(&self, head: &[u8; 32]) -> bool {
        self.entries
            .get(head)
            .is_some_and(|e| e.touched.elapsed() <= self.ttl)
    }

    /// Drop everything (the M4 store-flush fault injector).
    pub fn flush(&mut self) {
        self.entries.clear();
    }

    fn evict_over_cap(&mut self) {
        while self.entries.len() > self.cap {
            // O(n) oldest-entry scan — spike-grade LRU; the policy evidence
            // cares about WHAT eviction breaks, not eviction throughput.
            let Some(oldest) = self
                .entries
                .iter()
                .min_by_key(|(_, e)| e.touched)
                .map(|(h, _)| *h)
            else {
                return;
            };
            self.entries.remove(&oldest);
            self.counters.evictions += 1;
        }
    }
}

pub struct BlobStore {
    map: HashMap<[u8; 32], (String, Vec<u8>, Instant)>,
    cap_bytes: usize,
    ttl: Duration,
    bytes_held: usize,
    pub counters: StoreCounters,
}

impl BlobStore {
    pub fn new(cap_bytes: usize, ttl: Duration) -> Self {
        Self {
            map: HashMap::new(),
            cap_bytes,
            ttl,
            bytes_held: 0,
            counters: StoreCounters::default(),
        }
    }

    pub fn len(&self) -> usize {
        self.map.len()
    }

    pub fn bytes_held(&self) -> usize {
        self.bytes_held
    }

    pub fn insert(&mut self, hash: [u8; 32], media_type: String, bytes: Vec<u8>) {
        self.counters.inserts += 1;
        if let Some((_, old, _)) = self.map.insert(hash, (media_type, bytes, Instant::now())) {
            self.bytes_held -= old.len();
        }
        self.bytes_held += self.map.get(&hash).map(|(_, b, _)| b.len()).unwrap_or(0);
        while self.bytes_held > self.cap_bytes && self.map.len() > 1 {
            let Some(oldest) = self
                .map
                .iter()
                .min_by_key(|(_, (_, _, t))| *t)
                .map(|(h, _)| *h)
            else {
                break;
            };
            if let Some((_, b, _)) = self.map.remove(&oldest) {
                self.bytes_held -= b.len();
                self.counters.evictions += 1;
            }
        }
    }

    /// Fetch (and touch) a blob's bytes.
    pub fn get(&mut self, hash: &[u8; 32]) -> Option<Vec<u8>> {
        let now = Instant::now();
        match self.map.get_mut(hash) {
            Some((_, bytes, touched)) if now.duration_since(*touched) <= self.ttl => {
                *touched = now;
                self.counters.hits += 1;
                Some(bytes.clone())
            }
            _ => {
                self.counters.misses += 1;
                None
            }
        }
    }

    /// Which of `hashes` are absent or expired? (No touch.)
    pub fn missing_of(&self, hashes: &[[u8; 32]]) -> Vec<[u8; 32]> {
        hashes
            .iter()
            .filter(|h| {
                !self
                    .map
                    .get(*h)
                    .is_some_and(|(_, _, t)| t.elapsed() <= self.ttl)
            })
            .copied()
            .collect()
    }

    pub fn flush(&mut self) {
        self.map.clear();
        self.bytes_held = 0;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use proxenos_context_canon::{ContentPart, chain_heads};

    fn msg(text: &str) -> CanonMsg {
        CanonMsg {
            role: "user".into(),
            parts: vec![ContentPart::Text(text.into())],
            tool_calls: vec![],
            tool_ref: None,
            name: None,
        }
    }

    fn insert_transcript(store: &mut TranscriptStore, msgs: &[CanonMsg]) -> Vec<[u8; 32]> {
        let heads = chain_heads(msgs).unwrap();
        for (i, m) in msgs.iter().enumerate() {
            let parent = if i == 0 { None } else { Some(heads[i - 1]) };
            store.insert(heads[i], m.clone(), parent);
        }
        heads
    }

    #[test]
    fn reconstruct_any_prefix_and_branches() {
        let mut store = TranscriptStore::new(1000, Duration::from_secs(60));
        let msgs: Vec<CanonMsg> = (0..4).map(|i| msg(&format!("m{i}"))).collect();
        let heads = insert_transcript(&mut store, &msgs);

        // Any prefix head is servable (the GUI-edit rewind binding).
        assert_eq!(store.reconstruct(&heads[1]).unwrap(), msgs[..2].to_vec());
        assert_eq!(store.reconstruct(&heads[3]).unwrap(), msgs);

        // Regenerate: a second child of the same parent coexists.
        let alt = msg("alternative");
        let alt_head =
            proxenos_context_canon::chain_step(&heads[2], &alt.hash().unwrap());
        store.insert(alt_head, alt.clone(), Some(heads[2]));
        let branch = store.reconstruct(&alt_head).unwrap();
        assert_eq!(branch[..3], msgs[..3]);
        assert_eq!(branch[3], alt);
        assert_eq!(store.reconstruct(&heads[3]).unwrap(), msgs);
    }

    #[test]
    fn interior_eviction_breaks_descendants_only() {
        let mut store = TranscriptStore::new(1000, Duration::from_secs(60));
        let msgs: Vec<CanonMsg> = (0..3).map(|i| msg(&format!("m{i}"))).collect();
        let heads = insert_transcript(&mut store, &msgs);
        store.entries.remove(&heads[1]); // simulate an interior eviction
        assert!(store.reconstruct(&heads[2]).is_none()); // descendant broken
        assert!(store.reconstruct(&heads[0]).is_some()); // ancestor intact
    }

    #[test]
    fn reconstruct_touches_ancestors_so_lru_keeps_live_chains() {
        let mut store = TranscriptStore::new(5, Duration::from_secs(60));
        let msgs: Vec<CanonMsg> = (0..4).map(|i| msg(&format!("m{i}"))).collect();
        let heads = insert_transcript(&mut store, &msgs);
        std::thread::sleep(Duration::from_millis(5));
        // A decoy arrives NEWER than the chain entries (at cap, no eviction
        // yet)…
        let decoy = msg("decoy");
        let decoy_head =
            proxenos_context_canon::chain_step(&proxenos_context_canon::genesis(), &decoy.hash().unwrap());
        store.insert(decoy_head, decoy, None);
        std::thread::sleep(Duration::from_millis(5));
        // …then a reconstruct touches every chain ancestor, making the
        // decoy the LRU entry despite its later insertion.
        assert!(store.reconstruct(&heads[3]).is_some());
        // Going over cap must evict the decoy, never a touched ancestor.
        let extra = msg("extra");
        let extra_head = proxenos_context_canon::chain_step(&heads[3], &extra.hash().unwrap());
        store.insert(extra_head, extra, Some(heads[3]));
        assert!(store.reconstruct(&heads[3]).is_some(), "chain survived");
        assert!(!store.contains_live(&decoy_head), "decoy evicted");
    }

    #[test]
    fn ttl_expiry_is_a_miss() {
        let mut store = TranscriptStore::new(10, Duration::from_millis(1));
        let m = msg("x");
        let heads = insert_transcript(&mut store, std::slice::from_ref(&m));
        std::thread::sleep(Duration::from_millis(10));
        assert!(store.reconstruct(&heads[0]).is_none());
    }

    #[test]
    fn blob_store_caps_by_bytes_and_reports_missing() {
        let mut blobs = BlobStore::new(100, Duration::from_secs(60));
        blobs.insert([1; 32], "image/png".into(), vec![0; 60]);
        std::thread::sleep(Duration::from_millis(2));
        blobs.insert([2; 32], "image/png".into(), vec![0; 60]);
        // 120 bytes > 100 cap → the older blob evicted.
        assert_eq!(blobs.len(), 1);
        assert!(blobs.get(&[2; 32]).is_some());
        assert_eq!(blobs.missing_of(&[[1; 32], [2; 32]]), vec![[1; 32]]);
    }
}
