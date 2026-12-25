// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! The one key of the host listener (`future/0179`): a layer around the whole
//! router, so that a route added later asks for it too, and an unknown path.
//!
//! It runs behind the Origin/Host guard and only on the
//! [`crate::Attribution::HostLoopback`] path; a sandbox's channel never sees it.
//! It names no caller: the attribution stays `host-loopback`. The key itself
//! ends at the ingress strip (`serve::strip_ingress_headers`), as any client's
//! own auth does.

use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use axum::extract::Request;
use axum::http::{HeaderMap, HeaderValue, header};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};
use proxenos_routing::ApiFlavor;
use subtle::{Choice, ConstantTimeEq};

use crate::EndpointError;

/// The one route that answers without the key: it says "ok" and nothing else.
const OPEN_ROUTE: &str = "/healthz";
/// What a client without the key reads. It names no file: another account may
/// be the reader.
const REFUSAL: &str =
    "This endpoint needs its key. Copy it in Proxenos Settings, or run `proxd http-key`.";
/// The least time between two log lines about refusals.
const LOG_EVERY: Duration = Duration::from_secs(60);

/// Who may use the host listener. A state that was never told
/// ([`crate::EndpointState::with_host_access`]) refuses every request but
/// `/healthz`.
#[derive(Clone, Default)]
pub struct HostAccess(Rule);

#[derive(Clone, Default)]
enum Rule {
    #[default]
    Nobody,
    Key(Arc<Key>),
    Everybody,
}

struct Key {
    /// The whole `Authorization` value, `Bearer <key>`.
    bearer: String,
    refusals: Mutex<Refusals>,
}

#[derive(Default)]
struct Refusals {
    last_line: Option<Instant>,
    unlogged: u64,
}

impl HostAccess {
    /// Callers that send `key`, as `Authorization: Bearer <key>` or as
    /// `x-api-key: <key>`.
    pub fn with_key(key: &str) -> Self {
        Self(Rule::Key(Arc::new(Key {
            bearer: format!("{BEARER}{key}"),
            refusals: Mutex::default(),
        })))
    }

    /// Every caller that the Origin/Host guard lets through: the operator
    /// turned the key off.
    pub fn without_key() -> Self {
        Self(Rule::Everybody)
    }

    fn admits(&self, request: &Request) -> bool {
        let key = match &self.0 {
            Rule::Everybody => return true,
            _ if request.uri().path() == OPEN_ROUTE => return true,
            Rule::Nobody => return false,
            Rule::Key(key) => key,
        };
        key.is_in(request.headers()) || {
            key.log_refusal(Instant::now());
            false
        }
    }
}

const BEARER: &str = "Bearer ";

impl Key {
    /// Whether any of the two headers' values is the key. Each value is
    /// compared whole, in time that does not depend on where it differs.
    fn is_in(&self, headers: &HeaderMap) -> bool {
        let bearer = self.bearer.as_bytes();
        let bare = &bearer[BEARER.len()..];
        let mut found = Choice::from(0);
        for value in headers.get_all(header::AUTHORIZATION) {
            found |= value.as_bytes().ct_eq(bearer);
        }
        for value in headers.get_all("x-api-key") {
            found |= value.as_bytes().ct_eq(bare);
        }
        found.into()
    }

    /// One line at the first refusal, then at most one a minute with the
    /// number since the last: any local program can cause them.
    fn log_refusal(&self, now: Instant) {
        if let Some(count) = self.refusals_to_log(now) {
            tracing::warn!(
                count,
                "the local model port refused requests without its key: a client needs the key \
                 (Proxenos Settings, or `proxd http-key`)"
            );
        }
    }

    fn refusals_to_log(&self, now: Instant) -> Option<u64> {
        let mut refusals = self.refusals.lock().unwrap_or_else(|e| e.into_inner());
        refusals.unlogged += 1;
        let due = refusals
            .last_line
            .is_none_or(|last| now.saturating_duration_since(last) >= LOG_EVERY);
        due.then(|| {
            refusals.last_line = Some(now);
            std::mem::take(&mut refusals.unlogged)
        })
    }
}

/// The layer: a request that [`HostAccess`] does not admit is answered `401`
/// before any handler runs and before its body is read.
pub(crate) async fn guard(access: HostAccess, request: Request, next: Next) -> Response {
    if access.admits(&request) {
        return next.run(request).await;
    }
    let mut response =
        EndpointError::unauthorized(flavor(request.uri().path()), REFUSAL).into_response();
    response
        .headers_mut()
        .insert(header::WWW_AUTHENTICATE, HeaderValue::from_static("Bearer"));
    response
}

/// The error form of the API that `path` belongs to.
fn flavor(path: &str) -> ApiFlavor {
    if path == "/v1/messages" || path.starts_with("/v1/messages/") {
        ApiFlavor::Anthropic
    } else {
        ApiFlavor::OpenAiCompatible
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn refusals_are_logged_once_a_minute_with_their_number() {
        let HostAccess(Rule::Key(key)) = HostAccess::with_key("k") else {
            unreachable!()
        };
        let start = Instant::now();
        let at = |seconds| start + Duration::from_secs(seconds);
        assert_eq!(key.refusals_to_log(at(0)), Some(1));
        assert_eq!(key.refusals_to_log(at(1)), None);
        assert_eq!(key.refusals_to_log(at(59)), None);
        assert_eq!(key.refusals_to_log(at(60)), Some(3));
        assert_eq!(key.refusals_to_log(at(61)), None);
        assert_eq!(key.refusals_to_log(at(500)), Some(2));
    }
}
