// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! The non-dispatch route handlers (embeddings, health).
//!
//! `/v1/messages` and `/v1/chat/completions` dispatch lives in [`crate::dispatch`];
//! `/v1/models` in [`crate::models`].

use proxenos_routing::ApiFlavor;

use crate::error::EndpointError;

/// `POST /v1/embeddings` — typed not-supported. Proxenos routes generative
/// (text/vision) pools only (the phase-2 `{llm,vlm}` filter); no embedding pools
/// exist. OpenAI-flavored (an OpenAI-only endpoint). Embedding routing would
/// arrive, if ever, with a `pool_kind` (the phase-2 deferral).
pub async fn embeddings() -> EndpointError {
    EndpointError::not_supported(
        ApiFlavor::OpenAiCompatible,
        "embeddings are not supported: Proxenos routes generative (text/vision) pools only",
    )
}

/// `GET /healthz` — liveness. No flavor, no auth, always `200 ok`. The operator's
/// is-it-up probe; needs no sandbox and no pools.
pub async fn health() -> &'static str {
    "ok"
}
