// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Dustin Douglas

//! The wire flavor of an endpoint surface.

/// Which inference API flavor an HTTP surface speaks.
///
/// In v1.0/7.1 this is derived **purely from the request path** — never read
/// from the request body — and is used only to select the error-body shape
/// ([`crate::EndpointError`]). The routing-level flavor hard-filter (a
/// `RouteRequest` field with its own `FilterStage` discriminant) is a separate,
/// later concern (milestone 7.2); this enum stays HTTP-surface-local.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Flavor {
    /// `/v1/messages` — the Anthropic Messages shape
    /// (`{"type":"error","error":{…}}` on failure).
    Anthropic,
    /// `/v1/chat/completions`, `/v1/models`, `/v1/embeddings` — the
    /// OpenAI-compatible shape (`{"error":{…}}` on failure).
    OpenAi,
}
