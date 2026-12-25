// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! What the endpoint reads of a request body: its top level, and of that only
//! `model` and `stream`.
//!
//! A body is never parsed into a `serde_json::Value`: the tree costs many times
//! the bytes it is read from (`docs/architecture/endpoint.md`, "What a body costs
//! in memory"). Here the values stay the text they came as, so each one but
//! `model` also reaches the backend as it was sent. The top level itself is
//! written anew: its keys sorted, and of two alike the last.

use std::any::Any;
use std::collections::{BTreeMap, HashMap};
use std::fmt;
use std::sync::{Arc, Mutex, PoisonError};

use axum::body::Bytes;
use serde::de::{Deserialize, Deserializer, Error, MapAccess, SeqAccess, Visitor};
use serde_json::value::{RawValue, to_raw_value};
use tokio::sync::{OwnedSemaphorePermit, Semaphore};

/// The top level of a JSON object: each key, unescaped, and its value's text. Of
/// a key that stands twice the last value counts, as in a `Value`.
type TopLevel<'a> = BTreeMap<String, &'a RawValue>;

/// The key under which serde_json hands raw text around. As a client's key it
/// would be read as text to parse once more (RUSTSEC-2026-0650).
const RAW_TEXT_KEY: &str = "$serde_json::private::RawValue";

/// A JSON value that is read to its end and not kept. A `RawValue` skips over
/// what it holds: it checks no depth, no number and no escape. serde_json checks
/// all three here, as it does for a `Value`, because every level asks for
/// whatever comes (`deserialize_any`). `IgnoredAny` would skip them too.
struct Checked;

/// The same for an object's key, which must not be [`RAW_TEXT_KEY`].
struct CheckedKey;

struct CheckedVisitor;

impl<'de> Deserialize<'de> for Checked {
    fn deserialize<D: Deserializer<'de>>(from: D) -> Result<Self, D::Error> {
        from.deserialize_any(CheckedVisitor)
    }
}

impl<'de> Visitor<'de> for CheckedVisitor {
    type Value = Checked;

    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("a JSON value")
    }

    fn visit_unit<E>(self) -> Result<Checked, E> {
        Ok(Checked)
    }

    fn visit_bool<E>(self, _: bool) -> Result<Checked, E> {
        Ok(Checked)
    }

    fn visit_i64<E>(self, _: i64) -> Result<Checked, E> {
        Ok(Checked)
    }

    fn visit_u64<E>(self, _: u64) -> Result<Checked, E> {
        Ok(Checked)
    }

    fn visit_f64<E>(self, _: f64) -> Result<Checked, E> {
        Ok(Checked)
    }

    fn visit_str<E>(self, _: &str) -> Result<Checked, E> {
        Ok(Checked)
    }

    fn visit_seq<A: SeqAccess<'de>>(self, mut items: A) -> Result<Checked, A::Error> {
        while items.next_element::<Checked>()?.is_some() {}
        Ok(Checked)
    }

    fn visit_map<A: MapAccess<'de>>(self, mut entries: A) -> Result<Checked, A::Error> {
        while entries.next_entry::<CheckedKey, Checked>()?.is_some() {}
        Ok(Checked)
    }
}

impl<'de> Deserialize<'de> for CheckedKey {
    fn deserialize<D: Deserializer<'de>>(from: D) -> Result<Self, D::Error> {
        struct KeyVisitor;
        impl Visitor<'_> for KeyVisitor {
            type Value = CheckedKey;

            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str("a key")
            }

            fn visit_str<E: Error>(self, key: &str) -> Result<CheckedKey, E> {
                if key == RAW_TEXT_KEY {
                    return Err(E::custom("a key that serde_json keeps for itself"));
                }
                Ok(CheckedKey)
            }
        }
        from.deserialize_any(KeyVisitor)
    }
}

/// The two fields that dispatch reads.
#[derive(Debug, Default, PartialEq)]
pub(crate) struct Asked {
    /// `model`, if it is a string.
    pub(crate) model: Option<String>,
    /// `stream`; anything but `true` is `false`.
    pub(crate) stream: bool,
}

/// Lets one body at a time be read, for all the requests that share it: one gate
/// per sandbox, one for the host listener, one per mesh member. The others wait.
///
/// The top level's keys still cost more than their bytes, about seven times for
/// short ones, so a source that sends many such bodies at once pays for one.
#[derive(Clone, Debug)]
pub struct ParseGate {
    one: Arc<Semaphore>,
    /// The place of the request at hand in its source's limit on bodies: a
    /// sandbox's on its channel, or a mesh member's.
    share: Option<Arc<dyn Any + Send + Sync>>,
}

impl Default for ParseGate {
    fn default() -> Self {
        Self {
            one: Arc::new(Semaphore::new(1)),
            share: None,
        }
    }
}

/// A text that goes out to a backend. Its request's share lives as long.
struct Outgoing {
    text: Vec<u8>,
    _share: Arc<dyn Any + Send + Sync>,
}

impl AsRef<[u8]> for Outgoing {
    fn as_ref(&self) -> &[u8] {
        &self.text
    }
}

impl ParseGate {
    /// The same gate, for one request that holds `share`: what goes out to a backend
    /// holds it too, for as long as there is a copy of the text.
    pub fn with_share(&self, share: Arc<dyn Any + Send + Sync>) -> Self {
        Self {
            one: self.one.clone(),
            share: Some(share),
        }
    }

    /// Hold the gate as a body that is being read does, until the permit is
    /// dropped. For tests.
    #[doc(hidden)]
    pub async fn hold(&self) -> OwnedSemaphorePermit {
        let one = self.one.clone().acquire_owned().await;
        one.expect("a gate is never closed")
    }

    /// Refuse what parsing into a `Value` refuses, without the tree: no JSON, more
    /// than 127 levels, half a surrogate pair, a number out of range. It also
    /// refuses every body with [`RAW_TEXT_KEY`] as a key; a `Value` took some of
    /// those. The first thing that happens to a body, on either path.
    pub(crate) async fn check(&self, body: &[u8]) -> Result<(), serde_json::Error> {
        let _one = self.one.acquire().await;
        serde_json::from_slice::<Checked>(body).map(|Checked| ())
    }

    /// Read `model` and `stream` of a checked body. One that is JSON but no
    /// object has neither.
    pub(crate) async fn read_asked(&self, body: &[u8]) -> Result<Asked, serde_json::Error> {
        let _one = self.one.acquire().await;
        let top: TopLevel<'_> = match serde_json::from_slice(body) {
            Ok(top) => top,
            Err(e) if e.is_data() => return Ok(Asked::default()),
            Err(e) => return Err(e),
        };
        Ok(Asked {
            model: top
                .get("model")
                .and_then(|v| serde_json::from_str(v.get()).ok()),
            stream: top.get("stream").is_some_and(|v| v.get() == "true"),
        })
    }

    /// A checked body with `model` set, and every other value as it was sent. An
    /// error if it is not a JSON object.
    pub(crate) async fn rewrite_model(
        &self,
        body: &[u8],
        model: &str,
    ) -> Result<Bytes, serde_json::Error> {
        let _one = self.one.acquire().await;
        let mut top: TopLevel<'_> = serde_json::from_slice(body)?;
        let model = to_raw_value(model)?;
        top.insert("model".to_string(), &model);
        // All the room at once: a `Vec` that grows holds up to three times it.
        let mut out = Vec::with_capacity(body.len() + model.get().len() + 16);
        serde_json::to_writer(&mut out, &top)?;
        Ok(match self.share.clone() {
            None => Bytes::from(out),
            Some(_share) => Bytes::from_owner(Outgoing { text: out, _share }),
        })
    }
}

/// One [`ParseGate`] per mesh member. It grows by one for each member that ever
/// sent a request which passed the checks before the body.
#[derive(Debug, Default)]
pub struct MemberGates(Mutex<HashMap<[u8; 32], ParseGate>>);

impl MemberGates {
    /// The gate that all of this member's bodies are read through.
    pub fn of(&self, endpoint_id: [u8; 32]) -> ParseGate {
        let mut gates = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        gates.entry(endpoint_id).or_default().clone()
    }
}

#[cfg(test)]
mod tests {
    use futures_util::FutureExt;

    use super::*;

    async fn rewritten(body: &str) -> String {
        let out = ParseGate::default()
            .rewrite_model(body.as_bytes(), "real")
            .await
            .unwrap();
        String::from_utf8(out.to_vec()).unwrap()
    }

    /// What a client sends, and what the backend gets. Only the top level's
    /// spacing, its keys' escapes and their order are not the client's.
    #[tokio::test]
    async fn only_the_model_changes_and_the_top_level_is_sorted() {
        // "e" written as an escape: the same key, so no second one goes out.
        let escaped = format!(r#"{{"mod{}u0065l":"x"}}"#, 0x5c as char);
        for (sent, wanted) in [
            (
                r#"{"z":1,"model":"x","a":2}"#,
                r#"{"a":2,"model":"real","z":1}"#,
            ),
            // No model: it is added.
            ("{}", r#"{"model":"real"}"#),
            (escaped.as_str(), r#"{"model":"real"}"#),
            // Of two the last counts.
            (r#"{"model":"x","model":"y"}"#, r#"{"model":"real"}"#),
            (
                r#"{"stream":true,"stream":false}"#,
                r#"{"model":"real","stream":false}"#,
            ),
            // A number keeps every digit, and its spelling.
            (
                r#"{"n":0.12345678901234567890123,"e":1E2}"#,
                r#"{"e":1E2,"model":"real","n":0.12345678901234567890123}"#,
            ),
            // Below the top level nothing changes: spacing, order, a key twice.
            (
                r#"{"m":[ {"b":1, "a":2, "a":3} ]}"#,
                r#"{"m":[ {"b":1, "a":2, "a":3} ],"model":"real"}"#,
            ),
        ] {
            assert_eq!(rewritten(sent).await, wanted, "{sent}");
        }
    }

    /// The check answers as a parse into a `Value` does, at the depth limit too.
    #[tokio::test]
    async fn the_check_refuses_what_a_value_refuses() {
        let nested = |depth: usize| {
            let (open, close) = ("[".repeat(depth - 1), "]".repeat(depth - 1));
            format!(r#"{{"model":"m","x":{open}{close}}}"#)
        };
        let half_a_pair = format!(r#"{{"x":["{}ud800"]}}"#, 0x5c as char);
        let (at_126, at_127, at_128, at_129) = (nested(126), nested(127), nested(128), nested(129));
        for (body, passes) in [
            (at_126.as_str(), true),
            (at_127.as_str(), true),
            (at_128.as_str(), false),
            (at_129.as_str(), false),
            (half_a_pair.as_str(), false),
            (r#"{"x":[1e999]}"#, false),
            (r#"{"x":[-1,1,1.5,null,true,"a",{"b":[]}]}"#, true),
            (r#"{"x":[1,]}"#, false),
            (r#"{"x":1}x"#, false),
            ("[1]", true),
            ("", false),
        ] {
            let checked = ParseGate::default().check(body.as_bytes()).await;
            assert_eq!(checked.is_ok(), passes, "{body}");
            let value = serde_json::from_str::<serde_json::Value>(body);
            assert_eq!(value.is_ok(), passes, "a Value: {body}");
        }
        let not_utf8 = b"{\"a\":\"\xff\"}";
        assert!(ParseGate::default().check(not_utf8).await.is_err());
    }

    /// As a key, at any level; as a string it is one like any other.
    #[tokio::test]
    async fn serde_json_s_own_key_is_refused() {
        let gate = ParseGate::default();
        for body in [
            format!(r#"{{"{RAW_TEXT_KEY}":"1"}}"#),
            format!(r#"{{"x":[{{"{RAW_TEXT_KEY}":"1"}}]}}"#),
        ] {
            assert!(gate.check(body.as_bytes()).await.is_err(), "{body}");
        }
        let as_text = format!(r#"{{"x":"{RAW_TEXT_KEY}"}}"#);
        gate.check(as_text.as_bytes()).await.unwrap();
    }

    #[tokio::test]
    async fn a_body_that_is_no_object_is_not_rewritten() {
        let gate = ParseGate::default();
        for body in [
            "", "x", "[]", "1", "true", "null", r#""x""#, "{}x", r#"{"a"}"#,
        ] {
            let got = gate.rewrite_model(body.as_bytes(), "real").await;
            assert!(got.is_err(), "{body}");
        }
        let not_utf8 = b"{\"a\":\"\xff\"}";
        assert!(gate.rewrite_model(not_utf8, "real").await.is_err());
    }

    #[tokio::test]
    async fn the_two_fields_are_read_as_a_value_reads_them() {
        let gate = ParseGate::default();
        for (body, model, stream) in [
            (r#"{"model":"a","stream":true}"#, Some("a"), true),
            (r#"{"model":"a\n","stream":"true"}"#, Some("a\n"), false),
            (r#"{"model":"a","model":"b"}"#, Some("b"), false),
            (r#"{"stream":false,"stream":true}"#, None, true),
            (r#"{"stream":true,"stream":false}"#, None, false),
            (r#"{"model":7,"stream":1}"#, None, false),
            (r#"{"x":{"model":"a","stream":true}}"#, None, false),
            ("[1]", None, false),
        ] {
            let wanted = Asked {
                model: model.map(str::to_string),
                stream,
            };
            assert_eq!(gate.read_asked(body.as_bytes()).await.unwrap(), wanted);
            let value: serde_json::Value = serde_json::from_str(body).unwrap();
            assert_eq!(value.get("model").and_then(|v| v.as_str()), model, "{body}");
            let as_before = value.get("stream").and_then(|v| v.as_bool());
            assert_eq!(as_before.unwrap_or(false), stream, "{body}");
        }
        assert!(gate.read_asked(b"not json").await.is_err());
    }

    /// While one body is read, a second one from the same source waits, and one
    /// from another source does not.
    #[tokio::test]
    async fn one_source_reads_one_body_at_a_time() {
        let (one, other) = (ParseGate::default(), ParseGate::default());
        let held = one.one.acquire().await.unwrap();
        let same = one.clone();
        assert!(same.check(b"{}").now_or_never().is_none());
        assert!(same.read_asked(b"{}").now_or_never().is_none());
        assert!(same.rewrite_model(b"{}", "m").now_or_never().is_none());
        other.read_asked(b"{}").await.unwrap();
        drop(held);
        same.read_asked(b"{}").await.unwrap();
    }

    #[tokio::test]
    async fn a_member_has_one_gate_and_not_another_members() {
        let gates = MemberGates::default();
        let (first, again, other) = (gates.of([1; 32]), gates.of([1; 32]), gates.of([2; 32]));
        let _held = first.one.acquire().await.unwrap();
        assert!(again.check(b"{}").now_or_never().is_none());
        assert!(other.check(b"{}").now_or_never().is_some());
    }
}
