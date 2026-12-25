// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! The single source of every endpoint error body.

use axum::Json;
use axum::http::{HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use proxenos_routing::ApiFlavor;
use serde_json::{Value, json};

/// A flavor-correct HTTP error.
///
/// Carries the wire [`ApiFlavor`] (which JSON shape to emit), the HTTP status, an
/// error-`type` discriminant, and a human message. [`IntoResponse`] renders the
/// OpenAI `{"error":{…}}` vs Anthropic `{"type":"error",…}` body — so every
/// failure path in the crate produces a body the matching client SDK parses.
///
/// The `type` discriminants are drawn from the vocabulary the two APIs share
/// (`api_error`, `not_found_error`, …), so one string is faithful in both shapes.
#[derive(Debug, Clone)]
pub struct EndpointError {
    flavor: ApiFlavor,
    status: StatusCode,
    error_type: &'static str,
    message: String,
    /// `Retry-After` in seconds, when the refusal knows when to come back.
    /// The endpoint's OWN header: a forwarded upstream response exposes only
    /// its `Content-Type` and never passes through here.
    retry_after: Option<u32>,
}

impl EndpointError {
    /// Construct an error with an explicit status and `type` discriminant.
    pub fn new(
        flavor: ApiFlavor,
        status: StatusCode,
        error_type: &'static str,
        message: impl Into<String>,
    ) -> Self {
        Self {
            flavor,
            status,
            error_type,
            message: message.into(),
            retry_after: None,
        }
    }

    /// Add a `Retry-After: <secs>` header to the rendered response.
    pub fn with_retry_after(mut self, secs: u32) -> Self {
        self.retry_after = Some(secs);
        self
    }

    /// `400` — a malformed request (bad JSON, a missing/invalid `model`).
    pub fn bad_request(flavor: ApiFlavor, message: impl Into<String>) -> Self {
        Self::new(
            flavor,
            StatusCode::BAD_REQUEST,
            "invalid_request_error",
            message,
        )
    }

    /// `401` — a request to the host listener without its key (`host_key.rs`).
    pub fn unauthorized(flavor: ApiFlavor, message: impl Into<String>) -> Self {
        Self::new(
            flavor,
            StatusCode::UNAUTHORIZED,
            "authentication_error",
            message,
        )
    }

    /// `404` — the requested model/alias is unknown, or resolved to no pool
    /// that could ever serve it here (a pool only on an unreachable peer, or on
    /// a known-but-down backend (future/0194), is [`Self::service_unavailable`]
    /// instead).
    pub fn not_found(flavor: ApiFlavor, message: impl Into<String>) -> Self {
        Self::new(flavor, StatusCode::NOT_FOUND, "not_found_error", message)
    }

    /// `404` typed not-supported — `/v1/embeddings` against the generative-only
    /// pool model (the phase-2 `{llm,vlm}` filter; no embedding pools exist).
    pub fn not_supported(flavor: ApiFlavor, message: impl Into<String>) -> Self {
        Self::new(flavor, StatusCode::NOT_FOUND, "not_found_error", message)
    }

    /// `403` — the seat's grant plane refused (gortyn/1.1, ADR 0029). Distinct
    /// from [`Self::bad_gateway`] on purpose: the chain was walked to
    /// exhaustion, but every candidate refused for POLICY, and reporting that
    /// as "all candidate backends were unreachable" would send an operator to
    /// debug a network their seat never touched.
    ///
    /// `permission_error` is faithful in both flavors (it is Anthropic's own
    /// 403 discriminant and inside the OpenAI vocabulary).
    pub fn forbidden(flavor: ApiFlavor, message: impl Into<String>) -> Self {
        Self::new(flavor, StatusCode::FORBIDDEN, "permission_error", message)
    }

    /// `413` — the request body exceeded
    /// [`proxenos_types::MAX_REQUEST_BODY_BYTES`]. Emitted in place of axum's
    /// plain-text `DefaultBodyLimit` rejection so an over-cap request still
    /// gets the flavor-shaped JSON body an SDK can parse.
    ///
    /// `invalid_request_error` is faithful in both flavors (it is the same
    /// discriminant [`Self::bad_request`] uses; neither API defines a distinct
    /// payload-size type).
    pub fn payload_too_large(flavor: ApiFlavor, message: impl Into<String>) -> Self {
        Self::new(
            flavor,
            StatusCode::PAYLOAD_TOO_LARGE,
            "invalid_request_error",
            message,
        )
    }

    /// `429` — the sandbox already holds as much as it may (`admission.rs`).
    /// Clients try a 429 again after a pause.
    pub fn too_many_requests(flavor: ApiFlavor, message: impl Into<String>) -> Self {
        Self::new(
            flavor,
            StatusCode::TOO_MANY_REQUESTS,
            "rate_limit_error",
            message,
        )
    }

    /// `502` — every candidate backend was unreachable (the failover chain was
    /// walked to exhaustion before the first response byte).
    pub fn bad_gateway(flavor: ApiFlavor, message: impl Into<String>) -> Self {
        Self::new(flavor, StatusCode::BAD_GATEWAY, "api_error", message)
    }

    /// `503` — a pool for the model exists but cannot serve right now: every
    /// one is on a mesh peer that is unreachable (asleep or offline), or on a
    /// backend that is known but down (future/0194). Distinct from a `404` on
    /// purpose — clients retry a 5xx and never a 404, and this clears on its
    /// own once the peer reconnects or the backend answers its probe again.
    pub fn service_unavailable(flavor: ApiFlavor, message: impl Into<String>) -> Self {
        Self::new(
            flavor,
            StatusCode::SERVICE_UNAVAILABLE,
            "api_error",
            message,
        )
    }

    /// `500` — an internal failure (e.g. a registry read error). The underlying
    /// cause is logged by the caller, never leaked into the body.
    pub fn internal(flavor: ApiFlavor, message: impl Into<String>) -> Self {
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
            ApiFlavor::OpenAiCompatible => json!({
                "error": {
                    "message": self.message,
                    "type": self.error_type,
                    "code": Value::Null,
                }
            }),
            ApiFlavor::Anthropic => json!({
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
        let mut resp = (self.status, Json(self.body())).into_response();
        if let Some(secs) = self.retry_after {
            resp.headers_mut()
                .insert(header::RETRY_AFTER, HeaderValue::from(secs));
        }
        resp
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn openai_shape_is_error_object() {
        let e = EndpointError::service_unavailable(ApiFlavor::OpenAiCompatible, "nope");
        let b = e.body();
        // OpenAI: top-level `error` object with message/type.
        assert_eq!(b["error"]["message"], "nope");
        assert_eq!(b["error"]["type"], "api_error");
        assert!(b.get("type").is_none());
        assert_eq!(e.status(), StatusCode::SERVICE_UNAVAILABLE);
    }

    #[test]
    fn anthropic_shape_is_typed_error() {
        let e = EndpointError::service_unavailable(ApiFlavor::Anthropic, "nope");
        let b = e.body();
        // Anthropic: top-level `"type":"error"` + nested error.
        assert_eq!(b["type"], "error");
        assert_eq!(b["error"]["type"], "api_error");
        assert_eq!(b["error"]["message"], "nope");
    }

    #[test]
    fn not_supported_is_404_in_both_flavors() {
        for flavor in [ApiFlavor::OpenAiCompatible, ApiFlavor::Anthropic] {
            let e = EndpointError::not_supported(flavor, "no embeddings");
            assert_eq!(e.status(), StatusCode::NOT_FOUND);
        }
    }

    #[test]
    fn status_codes_match_constructors() {
        assert_eq!(
            EndpointError::bad_request(ApiFlavor::Anthropic, "x").status(),
            StatusCode::BAD_REQUEST
        );
        assert_eq!(
            EndpointError::not_found(ApiFlavor::Anthropic, "x").status(),
            StatusCode::NOT_FOUND
        );
        assert_eq!(
            EndpointError::bad_gateway(ApiFlavor::Anthropic, "x").status(),
            StatusCode::BAD_GATEWAY
        );
    }
}
