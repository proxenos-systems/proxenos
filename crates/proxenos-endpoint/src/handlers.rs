// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Dustin Douglas

//! The flavor-surface handlers (the dispatch stubs, embeddings, health).
//!
//! `/v1/messages` and `/v1/chat/completions` are **stubs** in 7.1: the surfaces
//! exist and answer with flavor-correct errors, but live dispatch (route → model
//! rewrite → forward → stream) lands in milestones 7.2/7.3. `/v1/models` lives in
//! the `models` module because it already has real behavior.

use crate::error::EndpointError;
use crate::flavor::Flavor;

/// `POST /v1/messages` (Anthropic flavor). 7.1 stub — returns a flavor-correct
/// `503`; milestone 7.2 fills in the dispatch path.
pub async fn messages() -> EndpointError {
    EndpointError::not_yet_available(
        Flavor::Anthropic,
        "inference dispatch is not yet available (milestone 7.2)",
    )
}

/// `POST /v1/chat/completions` (OpenAI flavor). 7.1 stub — see [`messages`].
pub async fn chat_completions() -> EndpointError {
    EndpointError::not_yet_available(
        Flavor::OpenAi,
        "inference dispatch is not yet available (milestone 7.2)",
    )
}

/// `POST /v1/embeddings` — typed not-supported. Proxenos routes generative
/// (text/vision) pools only (the phase-2 `{llm,vlm}` filter); no embedding pools
/// exist. OpenAI-flavored (an OpenAI-only endpoint). Embedding routing would
/// arrive, if ever, with a `pool_kind` (the phase-2 deferral).
pub async fn embeddings() -> EndpointError {
    EndpointError::not_supported(
        Flavor::OpenAi,
        "embeddings are not supported: Proxenos routes generative (text/vision) pools only",
    )
}

/// `GET /healthz` — liveness. No flavor, no auth, always `200 ok`. The operator's
/// is-it-up probe; needs no sandbox and no pools.
pub async fn health() -> &'static str {
    "ok"
}
