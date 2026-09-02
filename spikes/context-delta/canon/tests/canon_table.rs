// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC
//! Deterministic table-driven cases for the canonical form's normalization
//! rules (the proptest siblings live in `canon_proptest.rs` — both kinds per
//! the house convention for non-trivial invariants).

use proxenos_context_canon::{
    CanonError, canonicalize_messages, canonicalize_request, chain_heads, decode_data_url, genesis,
    hex,
};
use serde_json::{Value, json};

fn msgs(v: Value) -> Vec<Value> {
    v.as_array().expect("array").clone()
}

fn heads_hex(wire: Value) -> Vec<String> {
    let (m, _) = canonicalize_messages(&msgs(wire)).expect("canonicalize");
    chain_heads(&m)
        .expect("chain")
        .iter()
        .map(hex)
        .collect::<Vec<_>>()
}

#[test]
fn genesis_matches_derivation() {
    // The lockstep rule (the GENESIS_HASH precedent): the constant and its
    // derivation string can never drift apart.
    assert_eq!(
        genesis(),
        *blake3::hash(proxenos_context_canon::GENESIS_DERIVATION).as_bytes()
    );
}

#[test]
fn empty_null_missing_content_collapse() {
    let a = heads_hex(json!([{"role": "assistant", "content": ""}]));
    let b = heads_hex(json!([{"role": "assistant", "content": null}]));
    let c = heads_hex(json!([{"role": "assistant"}]));
    assert_eq!(a, b);
    assert_eq!(b, c);
}

#[test]
fn empty_text_parts_drop() {
    let a = heads_hex(json!([{"role": "user", "content": [{"type": "text", "text": ""}]}]));
    let b = heads_hex(json!([{"role": "user", "content": []}]));
    assert_eq!(a, b);
}

#[test]
fn tool_call_ids_normalize_out_positionally() {
    let with_ids = |a: &str, b: &str| {
        json!([
            {"role": "user", "content": "weather in athens and sparta"},
            {"role": "assistant", "content": null, "tool_calls": [
                {"id": a, "type": "function",
                 "function": {"name": "weather", "arguments": "{\"city\":\"athens\"}"}},
                {"id": b, "type": "function",
                 "function": {"name": "weather", "arguments": "{\"city\":\"sparta\"}"}}
            ]},
            {"role": "tool", "tool_call_id": b, "content": "18C"},
            {"role": "tool", "tool_call_id": a, "content": "21C"},
            {"role": "assistant", "content": "Athens 21C, Sparta 18C."}
        ])
    };
    // Different id spellings, identical structure — identical chains.
    assert_eq!(
        heads_hex(with_ids("call_abc123", "call_def456")),
        heads_hex(with_ids("toolu_01XYZ", "toolu_02QRS")),
    );
    // The linkage is positional and ORDER-SENSITIVE: swapping which call a
    // result answers changes the canonical form.
    let (m, _) = canonicalize_messages(&msgs(with_ids("x", "y"))).unwrap();
    assert_eq!(m[2].tool_ref, Some(1)); // answers the SECOND call
    assert_eq!(m[3].tool_ref, Some(0));
    // And no id text survives into the canonical bytes.
    let bytes = String::from_utf8(m[1].canonical_bytes().unwrap()).unwrap();
    assert!(!bytes.contains('x') || !bytes.contains("\"id\""));
    assert!(!bytes.contains("tool_call_id"));
}

#[test]
fn tool_arguments_unwrap_their_string_framing() {
    // Whitespace inside the wire's JSON-string arguments is non-semantic.
    let with_args = |args: &str| {
        json!([{"role": "assistant", "tool_calls": [
            {"id": "c1", "type": "function", "function": {"name": "f", "arguments": args}}
        ]}])
    };
    assert_eq!(
        heads_hex(with_args("{\"a\": 1, \"b\": [2, 3]}")),
        heads_hex(with_args("{\"b\":[2,3],\"a\":1}")),
    );
}

#[test]
fn base64_variants_collapse() {
    // 1x1 PNG, standard padded base64.
    let padded = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNkYPhfDwAChwGA60e6kgAAAABJRU5ErkJggg==";
    let unpadded = padded.trim_end_matches('=');
    let wrapped: String = padded
        .as_bytes()
        .chunks(16)
        .map(|c| std::str::from_utf8(c).unwrap())
        .collect::<Vec<_>>()
        .join("\n");
    let h = |payload: &str| {
        let (media, bytes) = decode_data_url(&format!("data:image/png;base64,{payload}"))
            .expect("decodable data url");
        (media, blake3::hash(&bytes))
    };
    assert_eq!(h(padded), h(unpadded));
    assert_eq!(h(padded), h(&wrapped));
}

#[test]
fn reasoning_content_is_not_semantic() {
    let a = heads_hex(json!([{"role": "assistant", "content": "the answer"}]));
    let b = heads_hex(json!([{
        "role": "assistant", "content": "the answer",
        "reasoning_content": "Let me think about this at great length..."
    }]));
    assert_eq!(a, b);
}

#[test]
fn name_field_is_semantic_in_v0() {
    // The v0 posture (open question 2): `name` hashes when present. The M2
    // analysis computes the alternate; this pin makes the choice visible.
    let a = heads_hex(json!([{"role": "user", "content": "hi"}]));
    let b = heads_hex(json!([{"role": "user", "content": "hi", "name": "alice"}]));
    assert_ne!(a, b);
}

#[test]
fn envelope_never_chains() {
    let req = |model: &str, temp: f64| {
        json!({
            "model": model, "temperature": temp, "stream": true,
            "tools": [{"type": "function", "function": {"name": "f", "parameters": {}}}],
            "messages": [{"role": "user", "content": "hello"}]
        })
    };
    let a = canonicalize_request(&req("qwen/qwen3.6-35b-a3b", 0.2)).unwrap();
    let b = canonicalize_request(&req("gpt-oss-120b", 1.0)).unwrap();
    assert_eq!(
        chain_heads(&a.messages).unwrap(),
        chain_heads(&b.messages).unwrap(),
        "anchors are model-agnostic: switching models reuses the transcript anchor"
    );
    assert_ne!(a.envelope, b.envelope);
    assert!(a.envelope.get("messages").is_none());
}

#[test]
fn unknown_part_type_stays_opaque_and_chainable() {
    let wire = msgs(json!([{"role": "user", "content": [
        {"type": "file", "file": {"file_id": "f-123"}},
        {"type": "text", "text": "see attached"}
    ]}]));
    let (m, notes) = canonicalize_messages(&wire).unwrap();
    assert_eq!(m[0].parts.len(), 2);
    assert!(notes.iter().any(|n| n.contains("unrecognized part type")));
    // Still hashes deterministically.
    assert_eq!(m[0].hash().unwrap(), m[0].hash().unwrap());
}

#[test]
fn unmatched_tool_call_id_is_a_note_not_an_error() {
    let wire = msgs(json!([{"role": "tool", "tool_call_id": "call_ghost", "content": "42"}]));
    let (m, notes) = canonicalize_messages(&wire).unwrap();
    assert_eq!(m[0].tool_ref, None);
    assert!(notes.iter().any(|n| n.contains("does not match")));
}

#[test]
fn missing_role_is_an_error() {
    let wire = msgs(json!([{"content": "no role"}]));
    assert!(matches!(
        canonicalize_messages(&wire),
        Err(CanonError::MissingRole)
    ));
}

#[test]
fn remote_urls_stay_verbatim_refs() {
    let a = heads_hex(json!([{"role": "user", "content": [
        {"type": "image_url", "image_url": {"url": "https://example.test/cat.png"}}
    ]}]));
    let b = heads_hex(json!([{"role": "user", "content": [
        {"type": "image_url", "image_url": {"url": "https://example.test/dog.png"}}
    ]}]));
    assert_ne!(a, b);
}
