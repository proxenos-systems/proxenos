// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC
//! Canonical form ⇄ wire (milestone 3).
//!
//! Three jobs, all harness-side (the canon crate stays frozen — it defines
//! the canonical FORM; parsing/rendering around it is protocol plumbing):
//!
//! - `parse_canonical_msg` / `parse_canonical_transcript`: the inverse of
//!   `CanonMsg::to_canonical_value` — what the node uses to decode a suffix
//!   payload off the wire.
//! - `render_transcript`: canonical messages → OpenAI wire JSON, the form
//!   the node forwards to the backend. Rendering is deliberately lossy in
//!   wire trivia (ids are synthesized positionally, base64 re-framed) but
//!   NEVER in canonical content: `canonicalize(render(msgs)) == msgs` with
//!   identical chain heads is the load-bearing round-trip property (tested
//!   against every committed corpus body below). The backend sees the
//!   rendered canonical form even on full-body turns — deliberate, so the
//!   delta and full paths stay convergent.
//! - `collect_blobs` / `referenced_blobs`: blob bytes out of a raw client
//!   body (transient, per-turn — the initiator never stores bytes) and blob
//!   refs out of a canonical transcript.

use std::collections::HashMap;

use proxenos_context_canon::{
    CanonMsg, ContentPart, ToolCall, decode_base64_lenient, decode_data_url,
};
use serde_json::{Map, Value, json};

/// Decode exactly 32 hex-encoded bytes (evidence/wire hash representation).
pub fn hex_decode32(s: &str) -> Option<[u8; 32]> {
    if s.len() != 64 || !s.is_ascii() {
        return None;
    }
    let mut out = [0u8; 32];
    for (i, chunk) in s.as_bytes().chunks(2).enumerate() {
        out[i] = u8::from_str_radix(std::str::from_utf8(chunk).ok()?, 16).ok()?;
    }
    Some(out)
}

/// Parse one canonical-form message (the wire suffix element shape —
/// `CanonMsg::to_canonical_value`'s output). Strict: an unknown part tag or
/// malformed hash is a protocol error (`None`), not a lenient note — the
/// wire carries OUR canonical form, produced by this same code.
pub fn parse_canonical_msg(v: &Value) -> Option<CanonMsg> {
    let obj = v.as_object()?;
    let role = obj.get("role")?.as_str()?.to_string();
    let mut parts = Vec::new();
    if let Some(arr) = obj.get("parts") {
        for p in arr.as_array()? {
            let t = p.get("t")?.as_str()?;
            parts.push(match t {
                "text" => ContentPart::Text(p.get("text")?.as_str()?.to_string()),
                "blob" => ContentPart::Blob {
                    media_type: p.get("media_type")?.as_str()?.to_string(),
                    blob: hex_decode32(p.get("blob")?.as_str()?)?,
                },
                "url" => ContentPart::UrlRef {
                    url: p.get("url")?.as_str()?.to_string(),
                },
                "opaque" => ContentPart::Opaque {
                    raw: p.get("raw")?.clone(),
                },
                _ => return None,
            });
        }
    }
    let mut tool_calls = Vec::new();
    if let Some(arr) = obj.get("tool_calls") {
        for c in arr.as_array()? {
            tool_calls.push(ToolCall {
                name: c.get("name")?.as_str()?.to_string(),
                arguments: c.get("arguments")?.clone(),
            });
        }
    }
    let tool_ref = match obj.get("tool_ref") {
        Some(v) => Some(v.as_u64()?),
        None => None,
    };
    let name = match obj.get("name") {
        Some(v) => Some(v.as_str()?.to_string()),
        None => None,
    };
    Some(CanonMsg {
        role,
        parts,
        tool_calls,
        tool_ref,
        name,
    })
}

/// Parse a canonical transcript (JSON array of canonical messages).
pub fn parse_canonical_transcript(v: &Value) -> Option<Vec<CanonMsg>> {
    v.as_array()?.iter().map(parse_canonical_msg).collect()
}

/// The canonical transcript as a JSON array (the suffix/verify payload
/// shape before JCS encoding).
pub fn canonical_transcript_value(msgs: &[CanonMsg]) -> Value {
    Value::Array(msgs.iter().map(|m| m.to_canonical_value()).collect())
}

/// Render a canonical transcript to OpenAI wire messages. `blob_bytes`
/// resolves a blob hash to its raw bytes (the node's blob store); every
/// unresolvable hash is collected and returned as `Err` (the NACK
/// `missing_blobs` list) — an anchor hit can still miss an evicted prefix
/// blob, so the caller scans the WHOLE transcript through here.
pub fn render_transcript(
    msgs: &[CanonMsg],
    mut blob_bytes: impl FnMut(&[u8; 32]) -> Option<Vec<u8>>,
) -> Result<Vec<Value>, Vec<[u8; 32]>> {
    let mut out = Vec::with_capacity(msgs.len());
    let mut missing: Vec<[u8; 32]> = Vec::new();
    // Tool-call ids are synthesized from the GLOBAL transcript ordinal (the
    // same numbering canonicalization assigns positionally), so a rendered
    // tool result's tool_call_id resolves back to the same tool_ref.
    let mut next_ordinal: u64 = 0;

    for m in msgs {
        let mut o = Map::new();
        o.insert("role".into(), Value::String(m.role.clone()));

        if !m.parts.is_empty() {
            let single_text = m.parts.len() == 1 && matches!(m.parts[0], ContentPart::Text(_));
            if single_text {
                if let ContentPart::Text(t) = &m.parts[0] {
                    o.insert("content".into(), Value::String(t.clone()));
                }
            } else {
                let mut arr = Vec::with_capacity(m.parts.len());
                for p in &m.parts {
                    match p {
                        ContentPart::Text(t) => arr.push(json!({"type": "text", "text": t})),
                        ContentPart::Blob { media_type, blob } => {
                            let Some(bytes) = blob_bytes(blob) else {
                                missing.push(*blob);
                                continue;
                            };
                            arr.push(render_blob_part(media_type, &bytes));
                        }
                        ContentPart::UrlRef { url } => {
                            arr.push(json!({"type": "image_url", "image_url": {"url": url}}));
                        }
                        ContentPart::Opaque { raw } => arr.push(raw.clone()),
                    }
                }
                o.insert("content".into(), Value::Array(arr));
            }
        }

        if !m.tool_calls.is_empty() {
            let calls: Vec<Value> = m
                .tool_calls
                .iter()
                .map(|c| {
                    let id = format!("call_{next_ordinal}");
                    next_ordinal += 1;
                    json!({
                        "id": id,
                        "type": "function",
                        "function": {
                            "name": c.name,
                            "arguments": serde_json::to_string(&c.arguments)
                                .unwrap_or_default(),
                        }
                    })
                })
                .collect();
            o.insert("tool_calls".into(), Value::Array(calls));
        }

        if let Some(r) = m.tool_ref {
            o.insert("tool_call_id".into(), Value::String(format!("call_{r}")));
        }
        if let Some(n) = &m.name {
            o.insert("name".into(), Value::String(n.clone()));
        }
        out.push(Value::Object(o));
    }

    if missing.is_empty() {
        Ok(out)
    } else {
        missing.dedup();
        Err(missing)
    }
}

/// One bytes-bearing part back to wire form: audio blobs to `input_audio`
/// (the shape they canonicalized from), everything else to a base64 data
/// URL under `image_url`.
fn render_blob_part(media_type: &str, bytes: &[u8]) -> Value {
    use base64::Engine;
    let b64 = base64::engine::general_purpose::STANDARD.encode(bytes);
    if let Some(format) = media_type.strip_prefix("audio/") {
        json!({"type": "input_audio", "input_audio": {"data": b64, "format": format}})
    } else {
        json!({
            "type": "image_url",
            "image_url": {"url": format!("data:{media_type};base64,{b64}")}
        })
    }
}

/// Collect blob bytes out of a raw wire message list: every decodable
/// data-URL / input_audio part, keyed by BLAKE3 of the decoded bytes (the
/// same hashing canonicalization applies). The initiator holds this map for
/// exactly one turn — the stateless client re-sends the bytes every turn,
/// so dropping it costs nothing (ledger entry 2).
pub fn collect_blobs(wire_msgs: &[Value]) -> HashMap<[u8; 32], (String, Vec<u8>)> {
    let mut out = HashMap::new();
    for m in wire_msgs {
        let Some(parts) = m.get("content").and_then(Value::as_array) else {
            continue;
        };
        for p in parts {
            match p.get("type").and_then(Value::as_str) {
                Some("image_url") => {
                    let url = p
                        .pointer("/image_url/url")
                        .and_then(Value::as_str)
                        .unwrap_or_default();
                    if let Some((media_type, bytes)) = decode_data_url(url) {
                        let hash = *blake3::hash(&bytes).as_bytes();
                        out.insert(hash, (media_type, bytes));
                    }
                }
                Some("input_audio") => {
                    let data = p
                        .pointer("/input_audio/data")
                        .and_then(Value::as_str)
                        .unwrap_or_default();
                    let format = p
                        .pointer("/input_audio/format")
                        .and_then(Value::as_str)
                        .unwrap_or("unknown");
                    if let Some(bytes) = decode_base64_lenient(data) {
                        let hash = *blake3::hash(&bytes).as_bytes();
                        out.insert(hash, (format!("audio/{format}"), bytes));
                    }
                }
                _ => {}
            }
        }
    }
    out
}

/// Distinct blob hashes referenced by a canonical transcript, in order.
pub fn referenced_blobs(msgs: &[CanonMsg]) -> Vec<[u8; 32]> {
    let mut seen = std::collections::HashSet::new();
    let mut out = Vec::new();
    for m in msgs {
        for p in &m.parts {
            if let ContentPart::Blob { blob, .. } = p {
                if seen.insert(*blob) {
                    out.push(*blob);
                }
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use proxenos_context_canon::{canonicalize_messages, chain_heads};

    fn roundtrip(wire: Value) {
        let wire_msgs = wire.as_array().unwrap().clone();
        let (msgs, _) = canonicalize_messages(&wire_msgs).unwrap();
        let blobs = collect_blobs(&wire_msgs);
        let rendered =
            render_transcript(&msgs, |h| blobs.get(h).map(|(_, b)| b.clone())).unwrap();
        let (msgs2, _) = canonicalize_messages(&rendered).unwrap();
        assert_eq!(msgs, msgs2, "canonical form must survive render");
        assert_eq!(
            chain_heads(&msgs).unwrap(),
            chain_heads(&msgs2).unwrap(),
            "chain heads must survive render"
        );
    }

    #[test]
    fn parse_inverts_to_canonical_value() {
        let m = CanonMsg {
            role: "assistant".into(),
            parts: vec![
                ContentPart::Text("hi".into()),
                ContentPart::Blob {
                    media_type: "image/png".into(),
                    blob: [9u8; 32],
                },
                ContentPart::UrlRef {
                    url: "https://example.test/x.png".into(),
                },
                ContentPart::Opaque { raw: json!({"z": 1}) },
            ],
            tool_calls: vec![ToolCall {
                name: "f".into(),
                arguments: json!({"a": [1, 2]}),
            }],
            tool_ref: None,
            name: Some("bot".into()),
        };
        assert_eq!(parse_canonical_msg(&m.to_canonical_value()).unwrap(), m);

        let tool = CanonMsg {
            role: "tool".into(),
            parts: vec![ContentPart::Text("42".into())],
            tool_calls: vec![],
            tool_ref: Some(3),
            name: None,
        };
        assert_eq!(parse_canonical_msg(&tool.to_canonical_value()).unwrap(), tool);
    }

    #[test]
    fn render_roundtrip_tool_linkage() {
        roundtrip(json!([
            {"role": "system", "content": "be terse"},
            {"role": "user", "content": "weather?"},
            {"role": "assistant", "content": null, "tool_calls": [
                {"id": "wire-id-A", "type": "function",
                 "function": {"name": "get_weather", "arguments": "{\"city\":\"x\"}"}},
                {"id": "wire-id-B", "type": "function",
                 "function": {"name": "get_time", "arguments": "{}"}}
            ]},
            {"role": "tool", "tool_call_id": "wire-id-B", "content": "12:00"},
            {"role": "tool", "tool_call_id": "wire-id-A", "content": "sunny"},
            {"role": "assistant", "content": "Sunny at noon."}
        ]));
    }

    #[test]
    fn render_roundtrip_multimodal_and_opaque() {
        use base64::Engine;
        let b64 = base64::engine::general_purpose::STANDARD.encode(b"fakepngbytes");
        roundtrip(json!([
            {"role": "user", "content": [
                {"type": "text", "text": "look"},
                {"type": "image_url", "image_url": {"url": format!("data:image/png;base64,{b64}")}},
                {"type": "image_url", "image_url": {"url": "https://remote.test/i.png"}},
                {"type": "mystery_part", "payload": {"deep": true}}
            ]},
            {"role": "assistant", "content": "an image"}
        ]));
    }

    #[test]
    fn render_reports_missing_blobs() {
        let (msgs, _) = canonicalize_messages(
            json!([
                {"role": "user", "content": [
                    {"type": "text", "text": "x"},
                    {"type": "image_url", "image_url":
                        {"url": "data:image/png;base64,AAAA"}}
                ]}
            ])
            .as_array()
            .unwrap(),
        )
        .unwrap();
        let err = render_transcript(&msgs, |_| None).unwrap_err();
        assert_eq!(err.len(), 1);
    }

    /// The load-bearing round-trip: EVERY committed corpus body survives
    /// canonicalize → render → canonicalize with identical messages and
    /// chain heads. This is what makes "the backend sees the rendered
    /// canonical form" safe on full-body and delta paths alike.
    #[test]
    fn corpus_roundtrip() {
        let corpus = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("..")
            .join("results")
            .join("corpus");
        let mut bodies = 0usize;
        let mut stack = vec![corpus];
        while let Some(dir) = stack.pop() {
            let Ok(entries) = std::fs::read_dir(&dir) else {
                continue;
            };
            for e in entries.flatten() {
                let p = e.path();
                if p.is_dir() {
                    stack.push(p);
                } else if p
                    .file_name()
                    .and_then(|n| n.to_str())
                    .is_some_and(|n| n.ends_with(".req.json"))
                {
                    let body: Value =
                        serde_json::from_slice(&std::fs::read(&p).unwrap()).unwrap();
                    let wire_msgs = body
                        .get("messages")
                        .and_then(Value::as_array)
                        .unwrap_or_else(|| panic!("{}: no messages", p.display()))
                        .clone();
                    roundtrip(Value::Array(wire_msgs));
                    bodies += 1;
                }
            }
        }
        assert!(
            bodies >= 100,
            "expected the committed corpus (found {bodies} bodies) — wrong path?"
        );
    }
}
