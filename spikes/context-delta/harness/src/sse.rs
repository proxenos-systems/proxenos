// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC
//! SSE assembly, shared by the capture tap (milestone 1) and the delta
//! protocol's node/initiator (milestone 3): reconstruct the full assistant
//! message from a buffered `text/event-stream` body.
//!
//! Lifted verbatim from `bin/capture.rs` at milestone 3 (bins can't import
//! bins); behavior unchanged — wire ids and `reasoning_content` stay IN
//! (raw what-the-backend-sent evidence; canonicalization decides what's
//! semantic downstream).

use serde_json::{Map, Value, json};

/// Assemble the full assistant message from a buffered SSE stream.
pub fn assemble_sse(buf: &[u8]) -> Value {
    let text = String::from_utf8_lossy(buf);
    let mut content = String::new();
    let mut reasoning = String::new();
    let mut role = "assistant".to_string();
    let mut finish: Option<String> = None;
    let mut usage: Option<Value> = None;
    let mut calls: std::collections::BTreeMap<u64, (Option<String>, Option<String>, String)> =
        std::collections::BTreeMap::new();

    for line in text.lines() {
        let Some(data) = line.strip_prefix("data:").map(str::trim_start) else {
            continue;
        };
        if data == "[DONE]" {
            continue;
        }
        let Ok(v) = serde_json::from_str::<Value>(data) else {
            continue;
        };
        if let Some(u) = v.get("usage").filter(|u| !u.is_null()) {
            usage = Some(u.clone());
        }
        let Some(choice) = v.pointer("/choices/0") else {
            continue;
        };
        if let Some(f) = choice.get("finish_reason").and_then(Value::as_str) {
            finish = Some(f.to_string());
        }
        let Some(delta) = choice.get("delta") else {
            continue;
        };
        if let Some(r) = delta.get("role").and_then(Value::as_str) {
            role = r.to_string();
        }
        if let Some(c) = delta.get("content").and_then(Value::as_str) {
            content.push_str(c);
        }
        if let Some(r) = delta.get("reasoning_content").and_then(Value::as_str) {
            reasoning.push_str(r);
        }
        if let Some(tcs) = delta.get("tool_calls").and_then(Value::as_array) {
            for tc in tcs {
                let idx = tc.get("index").and_then(Value::as_u64).unwrap_or(0);
                let entry = calls.entry(idx).or_default();
                if let Some(id) = tc.get("id").and_then(Value::as_str) {
                    entry.0 = Some(id.to_string());
                }
                if let Some(n) = tc.pointer("/function/name").and_then(Value::as_str) {
                    entry.1 = Some(n.to_string());
                }
                if let Some(a) = tc.pointer("/function/arguments").and_then(Value::as_str) {
                    entry.2.push_str(a);
                }
            }
        }
    }

    let mut msg = Map::new();
    msg.insert("role".into(), Value::String(role));
    msg.insert("content".into(), Value::String(content));
    if !reasoning.is_empty() {
        msg.insert("reasoning_content".into(), Value::String(reasoning));
    }
    if !calls.is_empty() {
        let tcs: Vec<Value> = calls
            .into_values()
            .map(|(id, name, args)| {
                json!({
                    "id": id,
                    "type": "function",
                    "function": {"name": name, "arguments": args}
                })
            })
            .collect();
        msg.insert("tool_calls".into(), Value::Array(tcs));
    }

    json!({
        "stream": true,
        "message": Value::Object(msg),
        "finish_reason": finish,
        "usage": usage,
    })
}

/// Extract the assistant wire message from either response shape: the
/// streamed-assembled form (`{"stream":true,"message":{..}}` — what
/// [`assemble_sse`] emits) or a buffered non-streaming body
/// (`{"stream":false,"body":{"choices":[{"message":{..}}]}}` or the raw
/// backend body itself).
pub fn response_message(resp: &Value) -> Option<Value> {
    if let Some(m) = resp.get("message") {
        return Some(m.clone());
    }
    if let Some(m) = resp.pointer("/body/choices/0/message") {
        return Some(m.clone());
    }
    resp.pointer("/choices/0/message").cloned()
}
