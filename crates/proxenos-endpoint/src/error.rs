// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Dustin Douglas

//! The single source of every endpoint error body.

use axum::Json;
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use serde_json::{Value, json};

use crate::flavor::Flavor;

/// A flavor-correct HTTP error.
///
/// Carries the wire [`Flavor`] (which JSON shape to emit), the HTTP status, an
/// error-`type` discriminant, and a human message. [`IntoResponse`] renders the
/// OpenAI `{"error":{…}}` vs Anthropic `{"type":"error",…}` body — so every
/// failure path in the crate produces a body the matching client SDK parses.
///
/// The `type` discriminants are drawn from the vocabulary the two APIs share
/// (`api_error`, `not_found_error`, …), so one string is faithful in both shapes.
#[derive(Debug, Clone)]
pub struct EndpointError {
    flavor: Flavor,
    status: StatusCode,
    error_type: &'static str,
    message: String,
}

impl EndpointError {
    /// Construct an error with an explicit status and `type` discriminant.
    pub fn new(
        flavor: Flavor,
        status: StatusCode,
        error_type: &'static str,
        message: impl Into<String>,
    ) -> Self {
        Self {
            flavor,
            status,
            error_type,
            message: message.into(),
        }
    }

    /// `503` — a surface that exists but is not yet wired. The 7.1 dispatch
    /// stubs (`/v1/messages`, `/v1/chat/completions`) return this; milestone 7.2
    /// replaces them with real dispatch.
    pub fn not_yet_available(flavor: Flavor, message: impl Into<String>) -> Self {
        Self::new(
            flavor,
            StatusCode::SERVICE_UNAVAILABLE,
            "api_error",
            message,
        )
    }

    /// `404` typed not-supported — `/v1/embeddings` against the generative-only
    /// pool model (the phase-2 `{llm,vlm}` filter; no embedding pools exist).
    pub fn not_supported(flavor: Flavor, message: impl Into<String>) -> Self {
        Self::new(flavor, StatusCode::NOT_FOUND, "not_found_error", message)
    }

    /// `500` — an internal failure (e.g. a registry read error). The underlying
    /// cause is logged by the caller, never leaked into the body.
    pub fn internal(flavor: Flavor, message: impl Into<String>) -> Self {
        Self::new(
            flavor,
            StatusCode::INTERNAL_SERVER_ERROR,
            "api_error",
            message,
        )
    }

    /// The flavor-correct JSON body (sans status). Pure — unit-tested directly.
    pub fn body(&self) -> Value {
        match self.flavor {
            Flavor::OpenAi => json!({
                "error": {
                    "message": self.message,
                    "type": self.error_type,
                    "code": Value::Null,
                }
            }),
            Flavor::Anthropic => json!({
                "type": "error",
                "error": {
                    "type": self.error_type,
                    "message": self.message,
                }
            }),
        }
    }

    /// The HTTP status this error renders with.
    pub fn status(&self) -> StatusCode {
        self.status
    }
}

impl IntoResponse for EndpointError {
    fn into_response(self) -> Response {
        (self.status, Json(self.body())).into_response()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn openai_shape_is_error_object() {
        let e = EndpointError::not_yet_available(Flavor::OpenAi, "nope");
        let b = e.body();
        // OpenAI: top-level `error` object with message/type.
        assert_eq!(b["error"]["message"], "nope");
        assert_eq!(b["error"]["type"], "api_error");
        assert!(b.get("type").is_none());
        assert_eq!(e.status(), StatusCode::SERVICE_UNAVAILABLE);
    }

    #[test]
    fn anthropic_shape_is_typed_error() {
        let e = EndpointError::not_yet_available(Flavor::Anthropic, "nope");
        let b = e.body();
        // Anthropic: top-level `"type":"error"` + nested error.
        assert_eq!(b["type"], "error");
        assert_eq!(b["error"]["type"], "api_error");
        assert_eq!(b["error"]["message"], "nope");
    }

    #[test]
    fn not_supported_is_404_in_both_flavors() {
        for flavor in [Flavor::OpenAi, Flavor::Anthropic] {
            let e = EndpointError::not_supported(flavor, "no embeddings");
            assert_eq!(e.status(), StatusCode::NOT_FOUND);
        }
    }
}
