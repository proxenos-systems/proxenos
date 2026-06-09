// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Dustin Douglas

//! The oMLX backend adapter (v1.0/phase-2).
//!
//! oMLX is a demand-paged, continuously-batching MLX inference server for Apple
//! Silicon with an OpenAI-compatible API. This adapter probes three endpoints —
//! `/health` (liveness), `/openapi.json` (version), and `/v1/models/status`
//! (per-model load state) — and maps the result onto the pool registry per the
//! locked mapping in `docs/prds/v1.0/phase-2-design-notes.md`.
//!
//! Milestone 2.1 ships the trait wiring + the `/health` liveness probe;
//! milestone 2.3 adds the `/openapi.json` + `/v1/models/status` mapping.

use crate::{AdapterError, BackendAdapter, ProbeResult};
use async_trait::async_trait;
use proxenos_pools::BackendKind;
use std::time::Duration;

/// The per-probe HTTP timeout. Generous enough for a cold `/v1/models/status`
/// (oMLX's admin snapshot is lock-free under load), short enough that a hung
/// backend never stalls the reconcile interval.
const PROBE_TIMEOUT: Duration = Duration::from_secs(10);

/// Adapter for an oMLX backend.
pub struct MlxAdapter {
    http: reqwest::Client,
}

impl MlxAdapter {
    /// Construct an adapter with a timeout-bounded HTTP client. Fails only if the
    /// HTTP/TLS backend cannot be initialized (a catastrophic environment fault,
    /// surfaced at daemon startup rather than panicking).
    pub fn new() -> Result<Self, AdapterError> {
        let http = reqwest::Client::builder()
            .timeout(PROBE_TIMEOUT)
            .build()
            .map_err(|e| AdapterError::ClientInit(e.to_string()))?;
        Ok(Self { http })
    }

    /// The oMLX server origin (`scheme://host[:port]`) derived from the
    /// registered `/v1` endpoint URL. oMLX serves `/health` and `/openapi.json`
    /// at the server root and `/v1/…` under it, so the adapter builds absolute
    /// paths from the origin rather than joining onto the `/v1` base (where a
    /// missing trailing slash would silently drop the `/v1` segment).
    fn origin(endpoint_url: &str) -> Result<String, AdapterError> {
        let parsed = url::Url::parse(endpoint_url).map_err(|e| AdapterError::InvalidEndpoint {
            url: endpoint_url.to_string(),
            detail: e.to_string(),
        })?;
        let origin = parsed.origin();
        if !origin.is_tuple() {
            return Err(AdapterError::InvalidEndpoint {
                url: endpoint_url.to_string(),
                detail: "endpoint has no usable scheme/host origin".to_string(),
            });
        }
        Ok(origin.ascii_serialization())
    }

    /// `GET {origin}/health` → reachable. A connection failure (the backend is
    /// down) is a clean `false`, not an error.
    async fn check_health(&self, origin: &str) -> bool {
        let url = format!("{origin}/health");
        match self.http.get(&url).send().await {
            Ok(resp) => resp.status().is_success(),
            Err(_) => false,
        }
    }
}

#[async_trait]
impl BackendAdapter for MlxAdapter {
    fn kind(&self) -> BackendKind {
        BackendKind::Mlx
    }

    async fn probe(&self, endpoint_url: &str) -> Result<ProbeResult, AdapterError> {
        let origin = Self::origin(endpoint_url)?;
        let reachable = self.check_health(&origin).await;
        // Milestone 2.3 fills in `backend_version` (/openapi.json) and `pools`
        // (/v1/models/status) on the reachable path; 2.1 reports liveness only.
        Ok(ProbeResult {
            reachable,
            backend_version: None,
            observed_memory_ceiling_bytes: None,
            pools: Vec::new(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kind_is_mlx() {
        let adapter = MlxAdapter::new().expect("client init");
        assert_eq!(adapter.kind(), BackendKind::Mlx);
    }

    #[test]
    fn usable_as_boxed_trait_object() {
        // The reconcile routine (2.4) dispatches over `&[Box<dyn BackendAdapter>]`,
        // so the adapter must be object-safe.
        let adapter: Box<dyn BackendAdapter> = Box::new(MlxAdapter::new().expect("client init"));
        assert_eq!(adapter.kind(), BackendKind::Mlx);
    }

    #[test]
    fn origin_drops_the_v1_path() {
        let o = MlxAdapter::origin("http://127.0.0.1:8000/v1").expect("origin");
        assert_eq!(o, "http://127.0.0.1:8000");
    }

    #[test]
    fn origin_rejects_non_http_scheme() {
        assert!(matches!(
            MlxAdapter::origin("file:///etc/passwd"),
            Err(AdapterError::InvalidEndpoint { .. })
        ));
    }
}
