// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC
//! The committed domain-separation vectors — the cross-implementation
//! conformance contract (the `proxenos-mesh-cert` vectors precedent). The
//! wire inputs are defined HERE; `tests/vectors/vectors.json` commits the
//! expected canonical JCS bytes, message hashes, and chain heads, pinning
//! the `pxn-msg-v0`/`pxn-chain-v0` domains and the genesis constant against
//! drift.
//!
//! Regenerate (then REVIEW the diff — a vector change is a canonical-form
//! change and must be deliberate):
//!
//!   CANON_REGEN_VECTORS=1 cargo test -p proxenos-context-canon --test vectors

use proxenos_context_canon::{
    CHAIN_DOMAIN, GENESIS_DERIVATION, MSG_DOMAIN, canonicalize_messages, chain_heads, genesis, hex,
};
use serde_json::{Value, json};
use std::path::PathBuf;

fn vector_cases() -> Vec<(&'static str, Value)> {
    vec![
        (
            "simple_text_chat",
            json!([
                {"role": "system", "content": "You are a terse assistant."},
                {"role": "user", "content": "Say the word proxenos."},
                {"role": "assistant", "content": "proxenos"}
            ]),
        ),
        (
            "tool_roundtrip_ids_normalized",
            json!([
                {"role": "user", "content": "weather in athens and sparta"},
                {"role": "assistant", "content": null, "tool_calls": [
                    {"id": "call_wA1", "type": "function",
                     "function": {"name": "weather", "arguments": "{\"city\": \"athens\"}"}},
                    {"id": "call_wB2", "type": "function",
                     "function": {"name": "weather", "arguments": "{\"city\": \"sparta\"}"}}
                ]},
                {"role": "tool", "tool_call_id": "call_wA1", "content": "21C"},
                {"role": "tool", "tool_call_id": "call_wB2", "content": "18C"},
                {"role": "assistant", "content": "Athens 21C, Sparta 18C."}
            ]),
        ),
        (
            "multimodal_blob",
            json!([
                {"role": "user", "content": [
                    {"type": "text", "text": "what is this pixel"},
                    {"type": "image_url", "image_url": {"url":
                        "data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNkYPhfDwAChwGA60e6kgAAAABJRU5ErkJggg=="}}
                ]},
                {"role": "assistant", "content": "A single dark pixel."}
            ]),
        ),
        (
            "reasoning_and_ws_normalized",
            json!([
                {"role": "user", "content": "2+2?", "name": "examiner"},
                {"role": "assistant", "content": "4",
                 "reasoning_content": "trivial arithmetic", "tool_calls": []}
            ]),
        ),
    ]
}

#[derive(serde::Serialize, serde::Deserialize)]
struct VectorFile {
    domains: Domains,
    cases: Vec<Case>,
}

#[derive(serde::Serialize, serde::Deserialize)]
struct Domains {
    msg: String,
    chain: String,
    genesis_derivation: String,
    genesis_hex: String,
}

#[derive(serde::Serialize, serde::Deserialize)]
struct Case {
    name: String,
    wire: Value,
    canonical_jcs: Vec<String>,
    msg_hash_hex: Vec<String>,
    chain_head_hex: Vec<String>,
    notes: Vec<String>,
}

fn compute(name: &str, wire: &Value) -> Case {
    let wire_msgs = wire.as_array().expect("wire is an array").clone();
    let (msgs, notes) = canonicalize_messages(&wire_msgs).expect("canonicalize");
    let canonical_jcs = msgs
        .iter()
        .map(|m| String::from_utf8(m.canonical_bytes().unwrap()).unwrap())
        .collect();
    let msg_hash_hex = msgs.iter().map(|m| hex(&m.hash().unwrap())).collect();
    let chain_head_hex = chain_heads(&msgs).unwrap().iter().map(hex).collect();
    Case {
        name: name.to_string(),
        wire: wire.clone(),
        canonical_jcs,
        msg_hash_hex,
        chain_head_hex,
        notes,
    }
}

fn vectors_path() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests")
        .join("vectors")
        .join("vectors.json")
}

#[test]
fn committed_vectors_match() {
    let current = VectorFile {
        domains: Domains {
            msg: String::from_utf8(MSG_DOMAIN.to_vec()).unwrap(),
            chain: String::from_utf8(CHAIN_DOMAIN.to_vec()).unwrap(),
            genesis_derivation: String::from_utf8(GENESIS_DERIVATION.to_vec()).unwrap(),
            genesis_hex: hex(&genesis()),
        },
        cases: vector_cases()
            .iter()
            .map(|(n, w)| compute(n, w))
            .collect(),
    };

    if std::env::var("CANON_REGEN_VECTORS").as_deref() == Ok("1") {
        std::fs::create_dir_all(vectors_path().parent().unwrap()).unwrap();
        std::fs::write(
            vectors_path(),
            serde_json::to_string_pretty(&current).unwrap(),
        )
        .unwrap();
        println!("vectors regenerated at {:?} — review the diff", vectors_path());
        return;
    }

    let committed: VectorFile = serde_json::from_str(
        &std::fs::read_to_string(vectors_path())
            .expect("committed vectors missing — run with CANON_REGEN_VECTORS=1 once"),
    )
    .expect("committed vectors parse");

    assert_eq!(committed.domains.msg, current.domains.msg);
    assert_eq!(committed.domains.chain, current.domains.chain);
    assert_eq!(
        committed.domains.genesis_derivation,
        current.domains.genesis_derivation
    );
    assert_eq!(committed.domains.genesis_hex, current.domains.genesis_hex);
    assert_eq!(committed.cases.len(), current.cases.len());
    for (c, n) in committed.cases.iter().zip(current.cases.iter()) {
        assert_eq!(c.name, n.name);
        assert_eq!(c.wire, n.wire, "{}: wire input drifted", c.name);
        assert_eq!(
            c.canonical_jcs, n.canonical_jcs,
            "{}: canonical form drifted",
            c.name
        );
        assert_eq!(c.msg_hash_hex, n.msg_hash_hex, "{}: msg hash drifted", c.name);
        assert_eq!(
            c.chain_head_hex, n.chain_head_hex,
            "{}: chain head drifted",
            c.name
        );
    }
}

#[test]
fn msg_and_chain_domains_never_collide() {
    // Hashing identical payloads under the two domains must differ — the
    // domain separation is real, not decorative.
    let payload = b"identical payload";
    let mut m = blake3::Hasher::new();
    m.update(MSG_DOMAIN);
    m.update(payload);
    let mut c = blake3::Hasher::new();
    c.update(CHAIN_DOMAIN);
    c.update(payload);
    assert_ne!(m.finalize().as_bytes(), c.finalize().as_bytes());
}
