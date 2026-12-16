// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! The request's JSON as a tree, read by serde_json.
//!
//! serde_json reads every byte; this module only shapes its events. It
//! exists for two reasons `serde_json::Value` cannot serve: an object keeps
//! every entry in document order, so a repeated key is seen and refused
//! (the operator's ruling, 2026-12-16) rather than silently overwritten;
//! and a number keeps whether it was written as an integer, so `5.0` can be
//! taken as 5 the way Swift's `JSONDecoder` takes it.
//!
//! The accessors mirror the Swift `KeyedDecodingContainer` calls the decode
//! ports: `decodeIfPresent` reads JSON `null` as absent, `decode` reads it as
//! missing, and a value of the wrong type is a format error.

use std::fmt;

use serde::de::{Deserialize, Deserializer, MapAccess, SeqAccess, Visitor};

/// The largest integer every JSON reader holds exactly (2^53).
const EXACT_F64_INTEGER_MAX: f64 = 9_007_199_254_740_992.0;

#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Json {
    Null,
    Bool(bool),
    Number(Number),
    String(String),
    Array(Vec<Json>),
    /// Entries in document order, repeats kept.
    Object(Vec<(String, Json)>),
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum Number {
    Unsigned(u64),
    Signed(i64),
    Float(f64),
}

impl Number {
    /// As Swift's `UInt64` decode: an integer literal in range, or a float
    /// literal holding an integer. A float above 2^53 is refused: serde_json
    /// has already rounded it, where Swift reads the text exactly.
    pub(crate) fn as_u64(self) -> Option<u64> {
        match self {
            Number::Unsigned(value) => Some(value),
            Number::Signed(value) => u64::try_from(value).ok(),
            Number::Float(value) => exact_integer(value)
                .filter(|integer| *integer >= 0.0)
                .map(|integer| integer as u64),
        }
    }

    /// As Swift's `Int` decode (64-bit).
    pub(crate) fn as_i64(self) -> Option<i64> {
        match self {
            Number::Unsigned(value) => i64::try_from(value).ok(),
            Number::Signed(value) => Some(value),
            Number::Float(value) => exact_integer(value).map(|integer| integer as i64),
        }
    }
}

fn exact_integer(value: f64) -> Option<f64> {
    (value.fract() == 0.0 && value.abs() <= EXACT_F64_INTEGER_MAX).then_some(value + 0.0)
}

impl<'de> Deserialize<'de> for Json {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        deserializer.deserialize_any(JsonVisitor)
    }
}

struct JsonVisitor;

impl<'de> Visitor<'de> for JsonVisitor {
    type Value = Json;

    fn expecting(&self, formatter: &mut fmt::Formatter) -> fmt::Result {
        formatter.write_str("a JSON value")
    }

    fn visit_unit<E>(self) -> Result<Json, E> {
        Ok(Json::Null)
    }

    fn visit_bool<E>(self, value: bool) -> Result<Json, E> {
        Ok(Json::Bool(value))
    }

    fn visit_u64<E>(self, value: u64) -> Result<Json, E> {
        Ok(Json::Number(Number::Unsigned(value)))
    }

    fn visit_i64<E>(self, value: i64) -> Result<Json, E> {
        Ok(Json::Number(Number::Signed(value)))
    }

    fn visit_f64<E>(self, value: f64) -> Result<Json, E> {
        Ok(Json::Number(Number::Float(value)))
    }

    fn visit_str<E>(self, value: &str) -> Result<Json, E> {
        Ok(Json::String(value.to_owned()))
    }

    fn visit_string<E>(self, value: String) -> Result<Json, E> {
        Ok(Json::String(value))
    }

    fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<Json, A::Error> {
        let mut items = Vec::new();
        while let Some(item) = seq.next_element()? {
            items.push(item);
        }
        Ok(Json::Array(items))
    }

    fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Json, A::Error> {
        let mut entries = Vec::new();
        while let Some(entry) = map.next_entry::<String, Json>()? {
            entries.push(entry);
        }
        Ok(Json::Object(entries))
    }
}

/// Parse a request file's bytes. A leading UTF-8 byte-order mark is skipped,
/// as Swift's decoder skips it.
pub(crate) fn parse(bytes: &[u8]) -> Result<Json, serde_json::Error> {
    let bytes = bytes.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(bytes);
    serde_json::from_slice(bytes)
}

/// The first key that appears twice in one object, depth first in document
/// order.
pub(crate) fn first_repeated_key(value: &Json) -> Option<&str> {
    match value {
        Json::Array(items) => items.iter().find_map(first_repeated_key),
        Json::Object(entries) => entries
            .iter()
            .enumerate()
            .find_map(|(index, (key, child))| {
                if entries[..index].iter().any(|(earlier, _)| earlier == key) {
                    Some(key.as_str())
                } else {
                    first_repeated_key(child)
                }
            }),
        _ => None,
    }
}

/// Why a value could not be read, in Foundation's two classes: the
/// `DecodingError` cases `keyNotFound`/`valueNotFound` ("missing") and
/// `typeMismatch`/`dataCorrupted` ("format").
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MalformedKind {
    /// A required value is absent or `null`.
    Missing,
    /// A value has the wrong type, or the bytes are not JSON.
    Format,
}

/// A read failure at a path such as `existing[2].endpoint_id`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Malformed {
    pub(crate) kind: MalformedKind,
    pub(crate) path: String,
}

pub(crate) type Read<T> = Result<T, Malformed>;

fn missing(path: &str) -> Malformed {
    Malformed {
        kind: MalformedKind::Missing,
        path: path.to_owned(),
    }
}

fn format(path: &str) -> Malformed {
    Malformed {
        kind: MalformedKind::Format,
        path: path.to_owned(),
    }
}

/// A keyed container, as Swift's `container(keyedBy:)`.
pub(crate) struct Object<'a> {
    entries: &'a [(String, Json)],
    path: String,
}

/// `container(keyedBy:)` over `value`: `null` is missing, any other
/// non-object a format error.
pub(crate) fn object<'a>(value: &'a Json, path: &str) -> Read<Object<'a>> {
    match value {
        Json::Object(entries) => Ok(Object {
            entries,
            path: path.to_owned(),
        }),
        Json::Null => Err(missing(path)),
        _ => Err(format(path)),
    }
}

/// `[T]` decode over `value`: `null` is missing, any other non-array a
/// format error.
pub(crate) fn array<'a>(value: &'a Json, path: &str) -> Read<&'a [Json]> {
    match value {
        Json::Array(items) => Ok(items),
        Json::Null => Err(missing(path)),
        _ => Err(format(path)),
    }
}

pub(crate) fn string(value: &Json, path: &str) -> Read<String> {
    match value {
        Json::String(text) => Ok(text.clone()),
        Json::Null => Err(missing(path)),
        _ => Err(format(path)),
    }
}

pub(crate) fn boolean(value: &Json, path: &str) -> Read<bool> {
    match value {
        Json::Bool(flag) => Ok(*flag),
        Json::Null => Err(missing(path)),
        _ => Err(format(path)),
    }
}

pub(crate) fn unsigned(value: &Json, path: &str) -> Read<u64> {
    match value {
        Json::Number(number) => number.as_u64().ok_or_else(|| format(path)),
        Json::Null => Err(missing(path)),
        _ => Err(format(path)),
    }
}

pub(crate) fn signed(value: &Json, path: &str) -> Read<i64> {
    match value {
        Json::Number(number) => number.as_i64().ok_or_else(|| format(path)),
        Json::Null => Err(missing(path)),
        _ => Err(format(path)),
    }
}

/// `[String]` decode: each element as `string`.
pub(crate) fn strings(value: &Json, path: &str) -> Read<Vec<String>> {
    array(value, path)?
        .iter()
        .enumerate()
        .map(|(index, item)| string(item, &format!("{path}[{index}]")))
        .collect()
}

impl<'a> Object<'a> {
    pub(crate) fn path_of(&self, key: &str) -> String {
        if self.path.is_empty() {
            key.to_owned()
        } else {
            format!("{}.{key}", self.path)
        }
    }

    /// The value under `key`; repeats are refused before any read, so the
    /// first entry is the only one.
    pub(crate) fn get(&self, key: &str) -> Option<&'a Json> {
        self.entries
            .iter()
            .find(|(name, _)| name == key)
            .map(|(_, value)| value)
    }

    /// `contains(_:)`: present, `null` included.
    pub(crate) fn contains(&self, key: &str) -> bool {
        self.get(key).is_some()
    }

    /// The keys in document order (Swift's `allKeys` order is its
    /// dictionary's hash order, which varies between launches).
    pub(crate) fn keys(&self) -> impl Iterator<Item = &'a str> {
        self.entries.iter().map(|(name, _)| name.as_str())
    }

    /// `decodeIfPresent`: absent or `null` is `None`.
    pub(crate) fn if_present<T>(
        &self,
        key: &str,
        read: impl FnOnce(&Json, &str) -> Read<T>,
    ) -> Read<Option<T>> {
        match self.get(key) {
            None | Some(Json::Null) => Ok(None),
            Some(value) => read(value, &self.path_of(key)).map(Some),
        }
    }

    /// `decode`: absent or `null` is missing.
    pub(crate) fn required<T>(
        &self,
        key: &str,
        read: impl FnOnce(&Json, &str) -> Read<T>,
    ) -> Read<T> {
        let path = self.path_of(key);
        match self.get(key) {
            None => Err(missing(&path)),
            Some(value) => read(value, &path),
        }
    }
}
