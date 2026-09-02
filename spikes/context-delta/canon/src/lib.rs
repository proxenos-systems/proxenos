// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC
//! proxenos-context-canon — canonical semantic transcript form + BLAKE3
//! msg/chain hashing for the context-delta spike
//! (`docs/spikes/context-delta-transport.md`).
//!
//! Each transcript message is reduced to a canonical semantic form — role plus
//! ordered content parts plus tool-call structure — independent of the client's
//! wire serialization (field order, whitespace, base64 framing are all
//! non-semantic). Each canonical message is hashed with domain separation
//! (`pxn-msg-v0`), and a chain hash accumulates over the sequence
//! (`pxn-chain-v0`, fixed genesis constant). Request-level parameters (model,
//! temperature, max_tokens, stream flags, tool definitions) travel in a
//! per-request envelope and are never part of the chain — anchors are
//! model-agnostic and content-addressed.
//!
//! ## The v0 field-set posture (open question 2 — corpus evidence decides)
//!
//! These are documented STARTING choices the milestone-2 corpus analysis
//! evaluates (it computes the alternates offline); none is a conclusion:
//!
//! - **In the hash:** role; ordered content parts; tool-call structure
//!   (name + arguments, canonically encoded); tool-result linkage
//!   (positional); the `name` field verbatim when present.
//! - **Normalized out:** whitespace, field order (JCS), base64 framing
//!   (blobs hash DECODED bytes), client/tool-call IDs (positional mapping),
//!   `reasoning_content` and every other non-semantic field (clients never
//!   echo reasoning — recorded live at M0), empty-vs-null-vs-missing content
//!   (all collapse to "no parts").
//! - **Envelope-side, never chained:** everything in the request body except
//!   `messages`.
//!
//! The `-v0` domain suffix is the spike marker: a ratified canonical form
//! re-pins `-v0` → `-v1` in the drafted spec (free during the spike, one-way
//! after inference/1 binds).

use serde_json::{Map, Value, json};

/// Domain-separation prefix for a single canonical message hash:
/// `b3("pxn-msg-v0" || enc(msg))`.
pub const MSG_DOMAIN: &[u8] = b"pxn-msg-v0";

/// Domain-separation prefix for the chain accumulator:
/// `b3("pxn-chain-v0" || prev_chain || msg_hash)`.
pub const CHAIN_DOMAIN: &[u8] = b"pxn-chain-v0";

/// Derivation string for the fixed genesis constant (see [`genesis`]).
pub const GENESIS_DERIVATION: &[u8] = b"pxn-chain-v0:genesis";

/// The fixed genesis constant: `b3("pxn-chain-v0:genesis")`. Pinned by the
/// committed vectors (`tests/vectors/vectors.json`) so drift is caught; its
/// 20-byte derivation input cannot collide with a 76-byte chain-step input.
pub fn genesis() -> [u8; 32] {
    *blake3::hash(GENESIS_DERIVATION).as_bytes()
}

/// RFC 8785 (JCS) canonical encoding of any serializable value.
///
/// This is the one place the spike serializes anything that gets hashed;
/// every canonical form goes through here so the encoding choice stays a
/// single seam (open question 1: JCS-first, deterministic CBOR only on
/// evidence).
pub fn encode_jcs<T: serde::Serialize>(value: &T) -> Result<Vec<u8>, serde_json::Error> {
    serde_jcs::to_vec(value)
}

/// Lowercase hex of a 32-byte hash (evidence/vector representation).
pub fn hex(h: &[u8; 32]) -> String {
    let mut s = String::with_capacity(64);
    for b in h {
        use std::fmt::Write;
        let _ = write!(s, "{b:02x}");
    }
    s
}

#[derive(Debug)]
pub enum CanonError {
    /// The request body or a message is not a JSON object.
    NotAnObject,
    /// A message has no `role` string.
    MissingRole,
    /// The request body has no `messages` array.
    MissingMessages,
    /// JCS encoding failed (structurally impossible for parsed
    /// `serde_json::Value`s, but the seam stays fallible).
    Encode(serde_json::Error),
}

impl std::fmt::Display for CanonError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NotAnObject => write!(f, "not a JSON object"),
            Self::MissingRole => write!(f, "message has no role string"),
            Self::MissingMessages => write!(f, "request has no messages array"),
            Self::Encode(e) => write!(f, "JCS encode: {e}"),
        }
    }
}

impl std::error::Error for CanonError {}

/// One canonical content part. Encoded (canonical JSON) as
/// `{"t":"text","text":..}` / `{"t":"blob","media_type":..,"blob":"<hex>"}` /
/// `{"t":"url","url":..}` / `{"t":"opaque","raw":<verbatim value>}`.
#[derive(Debug, Clone, PartialEq)]
pub enum ContentPart {
    Text(String),
    /// Bytes-bearing part, content-addressed: `blob` is BLAKE3 of the
    /// DECODED bytes (never the base64 text), so encoding variants collapse.
    Blob { media_type: String, blob: [u8; 32] },
    /// A remote reference the canonicalizer cannot (and must not) fetch —
    /// kept verbatim. A recorded v0 choice the corpus can revisit.
    UrlRef { url: String },
    /// An unrecognized part type, carried verbatim (JCS-normalized) so the
    /// chain stays computable and the corpus can catalog it.
    Opaque { raw: Value },
}

/// One canonical tool call: name + arguments with the wire's JSON-string
/// framing removed (arguments parse to a JSON value and re-encode via JCS).
/// The wire `id` is normalized out — linkage is positional (see
/// [`CanonMsg::tool_ref`]).
#[derive(Debug, Clone, PartialEq)]
pub struct ToolCall {
    pub name: String,
    pub arguments: Value,
}

/// One transcript message in canonical semantic form.
#[derive(Debug, Clone, PartialEq)]
pub struct CanonMsg {
    pub role: String,
    pub parts: Vec<ContentPart>,
    pub tool_calls: Vec<ToolCall>,
    /// For `role == "tool"` results: the global ordinal (transcript order,
    /// zero-based) of the tool call this message answers — the positional
    /// replacement for the wire's volatile `tool_call_id`.
    pub tool_ref: Option<u64>,
    pub name: Option<String>,
}

impl CanonMsg {
    /// The canonical JSON value. Field-omission rules are part of the form:
    /// empty parts / empty tool_calls / absent tool_ref / absent name are
    /// OMITTED (absent and empty are the same thing, canonically).
    pub fn to_canonical_value(&self) -> Value {
        let mut o = Map::new();
        o.insert("role".into(), Value::String(self.role.clone()));
        if !self.parts.is_empty() {
            let parts: Vec<Value> = self
                .parts
                .iter()
                .map(|p| match p {
                    ContentPart::Text(t) => json!({"t": "text", "text": t}),
                    ContentPart::Blob { media_type, blob } => {
                        json!({"t": "blob", "media_type": media_type, "blob": hex(blob)})
                    }
                    ContentPart::UrlRef { url } => json!({"t": "url", "url": url}),
                    ContentPart::Opaque { raw } => json!({"t": "opaque", "raw": raw}),
                })
                .collect();
            o.insert("parts".into(), Value::Array(parts));
        }
        if !self.tool_calls.is_empty() {
            let calls: Vec<Value> = self
                .tool_calls
                .iter()
                .map(|c| json!({"name": c.name, "arguments": c.arguments}))
                .collect();
            o.insert("tool_calls".into(), Value::Array(calls));
        }
        if let Some(r) = self.tool_ref {
            o.insert("tool_ref".into(), Value::from(r));
        }
        if let Some(n) = &self.name {
            o.insert("name".into(), Value::String(n.clone()));
        }
        Value::Object(o)
    }

    /// JCS bytes of the canonical value — the `enc(msg)` the hash commits to.
    pub fn canonical_bytes(&self) -> Result<Vec<u8>, CanonError> {
        encode_jcs(&self.to_canonical_value()).map_err(CanonError::Encode)
    }

    /// `b3("pxn-msg-v0" || enc(msg))`.
    pub fn hash(&self) -> Result<[u8; 32], CanonError> {
        let mut h = blake3::Hasher::new();
        h.update(MSG_DOMAIN);
        h.update(&self.canonical_bytes()?);
        Ok(*h.finalize().as_bytes())
    }
}

/// One chain step: `b3("pxn-chain-v0" || prev_chain || msg_hash)`.
pub fn chain_step(prev: &[u8; 32], msg_hash: &[u8; 32]) -> [u8; 32] {
    let mut h = blake3::Hasher::new();
    h.update(CHAIN_DOMAIN);
    h.update(prev);
    h.update(msg_hash);
    *h.finalize().as_bytes()
}

/// Cumulative chain heads over a message sequence (`heads.len() ==
/// msgs.len()`; `heads[i]` anchors the prefix `msgs[..=i]`). The heads over
/// a prefix are prefix-stable by construction — appending never changes an
/// earlier head.
pub fn chain_heads(msgs: &[CanonMsg]) -> Result<Vec<[u8; 32]>, CanonError> {
    let mut heads = Vec::with_capacity(msgs.len());
    let mut prev = genesis();
    for m in msgs {
        prev = chain_step(&prev, &m.hash()?);
        heads.push(prev);
    }
    Ok(heads)
}

/// A canonicalized request: the transcript (chained) split from the
/// envelope (everything else in the body — NEVER chained), plus
/// canonicalization notes (lenient-path markers the corpus catalogs).
#[derive(Debug)]
pub struct CanonRequest {
    pub messages: Vec<CanonMsg>,
    pub envelope: Value,
    pub notes: Vec<String>,
}

/// Canonicalize a full OpenAI-compatible chat-completions request body.
pub fn canonicalize_request(body: &Value) -> Result<CanonRequest, CanonError> {
    let obj = body.as_object().ok_or(CanonError::NotAnObject)?;
    let wire_msgs = obj
        .get("messages")
        .and_then(Value::as_array)
        .ok_or(CanonError::MissingMessages)?;
    let (messages, notes) = canonicalize_messages(wire_msgs)?;
    let mut envelope = obj.clone();
    envelope.remove("messages");
    Ok(CanonRequest {
        messages,
        envelope: Value::Object(envelope),
        notes,
    })
}

/// Canonicalize a wire message list. Lenient by design: unknown shapes go
/// through the `Opaque` path with a note rather than failing the transcript —
/// a failed canonicalization would hide exactly the corpus evidence the spike
/// exists to collect.
pub fn canonicalize_messages(
    wire_msgs: &[Value],
) -> Result<(Vec<CanonMsg>, Vec<String>), CanonError> {
    let mut out = Vec::with_capacity(wire_msgs.len());
    let mut notes = Vec::new();
    // Global ordinal per tool call, in transcript order — the positional
    // id replacement. Wire ids map to ordinals; a tool result looks its
    // ordinal up by wire id.
    let mut call_ordinals: std::collections::HashMap<String, u64> = std::collections::HashMap::new();
    let mut next_ordinal: u64 = 0;

    for (i, wm) in wire_msgs.iter().enumerate() {
        let obj = wm.as_object().ok_or(CanonError::NotAnObject)?;
        let role = obj
            .get("role")
            .and_then(Value::as_str)
            .ok_or(CanonError::MissingRole)?
            .to_string();

        let parts = canonicalize_content(obj.get("content"), i, &mut notes);

        let mut tool_calls = Vec::new();
        if let Some(calls) = obj.get("tool_calls").and_then(Value::as_array) {
            for c in calls {
                let ordinal = next_ordinal;
                next_ordinal += 1;
                if let Some(id) = c.get("id").and_then(Value::as_str) {
                    call_ordinals.insert(id.to_string(), ordinal);
                }
                let name = c
                    .pointer("/function/name")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_string();
                if name.is_empty() {
                    notes.push(format!("msg[{i}]: tool call without function.name"));
                }
                let arguments = match c.pointer("/function/arguments") {
                    Some(Value::String(s)) => serde_json::from_str::<Value>(s).unwrap_or_else(|_| {
                        notes.push(format!(
                            "msg[{i}]: tool-call arguments not valid JSON, kept as raw string"
                        ));
                        Value::String(s.clone())
                    }),
                    Some(v) => v.clone(),
                    None => Value::Null,
                };
                tool_calls.push(ToolCall { name, arguments });
            }
        }

        let tool_ref = if role == "tool" {
            match obj.get("tool_call_id").and_then(Value::as_str) {
                Some(id) => match call_ordinals.get(id) {
                    Some(ord) => Some(*ord),
                    None => {
                        notes.push(format!(
                            "msg[{i}]: tool_call_id does not match any prior tool call"
                        ));
                        None
                    }
                },
                None => {
                    notes.push(format!("msg[{i}]: tool message without tool_call_id"));
                    None
                }
            }
        } else {
            None
        };

        let name = obj.get("name").and_then(Value::as_str).map(str::to_string);

        out.push(CanonMsg {
            role,
            parts,
            tool_calls,
            tool_ref,
            name,
        });
    }
    Ok((out, notes))
}

fn canonicalize_content(
    content: Option<&Value>,
    msg_idx: usize,
    notes: &mut Vec<String>,
) -> Vec<ContentPart> {
    match content {
        None | Some(Value::Null) => Vec::new(),
        Some(Value::String(s)) => {
            if s.is_empty() {
                Vec::new()
            } else {
                vec![ContentPart::Text(s.clone())]
            }
        }
        Some(Value::Array(parts)) => {
            let mut out = Vec::new();
            for p in parts {
                match p.get("type").and_then(Value::as_str) {
                    Some("text") => {
                        let t = p.get("text").and_then(Value::as_str).unwrap_or_default();
                        if !t.is_empty() {
                            out.push(ContentPart::Text(t.to_string()));
                        }
                    }
                    Some("image_url") => {
                        let url = p
                            .pointer("/image_url/url")
                            .and_then(Value::as_str)
                            .unwrap_or_default();
                        match decode_data_url(url) {
                            Some((media_type, bytes)) => out.push(ContentPart::Blob {
                                media_type,
                                blob: *blake3::hash(&bytes).as_bytes(),
                            }),
                            None => {
                                if url.starts_with("data:") {
                                    notes.push(format!(
                                        "msg[{msg_idx}]: undecodable data: URL kept opaque"
                                    ));
                                    out.push(ContentPart::Opaque { raw: p.clone() });
                                } else {
                                    out.push(ContentPart::UrlRef {
                                        url: url.to_string(),
                                    });
                                }
                            }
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
                        match decode_base64_lenient(data) {
                            Some(bytes) => out.push(ContentPart::Blob {
                                media_type: format!("audio/{format}"),
                                blob: *blake3::hash(&bytes).as_bytes(),
                            }),
                            None => {
                                notes.push(format!(
                                    "msg[{msg_idx}]: undecodable input_audio kept opaque"
                                ));
                                out.push(ContentPart::Opaque { raw: p.clone() });
                            }
                        }
                    }
                    other => {
                        notes.push(format!(
                            "msg[{msg_idx}]: unrecognized part type {other:?} kept opaque"
                        ));
                        out.push(ContentPart::Opaque { raw: p.clone() });
                    }
                }
            }
            out
        }
        Some(v) => {
            notes.push(format!(
                "msg[{msg_idx}]: non-string non-array content kept opaque"
            ));
            vec![ContentPart::Opaque { raw: v.clone() }]
        }
    }
}

/// Parse a `data:<media>;base64,<payload>` URL to (media_type, decoded bytes).
/// Base64 is decoded leniently (padding optional, embedded whitespace/line
/// wraps stripped) so encoding variants collapse to one blob hash.
pub fn decode_data_url(url: &str) -> Option<(String, Vec<u8>)> {
    let rest = url.strip_prefix("data:")?;
    let (meta, payload) = rest.split_once(',')?;
    let meta_lc = meta.to_ascii_lowercase();
    if !meta_lc.ends_with(";base64") {
        return None; // percent-encoded data URLs are out of the v0 blob path
    }
    let media_type = meta[..meta.len() - ";base64".len()].to_string();
    let bytes = decode_base64_lenient(payload)?;
    let media_type = if media_type.is_empty() {
        "application/octet-stream".to_string()
    } else {
        media_type
    };
    Some((media_type, bytes))
}

/// Base64 decode accepting padded/unpadded standard alphabet with embedded
/// ASCII whitespace (some clients line-wrap).
pub fn decode_base64_lenient(s: &str) -> Option<Vec<u8>> {
    use base64::Engine;
    let compact: String = s.chars().filter(|c| !c.is_ascii_whitespace()).collect();
    let trimmed = compact.trim_end_matches('=');
    base64::engine::general_purpose::STANDARD_NO_PAD
        .decode(trimmed)
        .ok()
}
