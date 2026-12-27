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

use axum::body::Body;
use axum::extract::Request;
use axum::http::{HeaderMap, HeaderValue, header};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};
use futures_util::StreamExt as _;
use proxenos_routing::ApiFlavor;
use proxenos_types::MAX_REQUEST_BODY_BYTES;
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
/// The longest that a refusal waits for the end of the request's body.
const DROP_BODY_WITHIN: Duration = Duration::from_secs(5);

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
    key: String,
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
            key: key.to_string(),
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

/// What stands after `Bearer ` and its one space. The scheme's name counts in
/// any letter case (RFC 9110, section 11.1); it is no secret.
fn after_bearer(value: &[u8]) -> Option<&[u8]> {
    let (scheme, key) = value.split_at_checked(BEARER.len())?;
    scheme
        .eq_ignore_ascii_case(BEARER.as_bytes())
        .then_some(key)
}

impl Key {
    /// Whether any of the two headers' values is the key. Each key is
    /// compared whole, in time that does not depend on where it differs.
    fn is_in(&self, headers: &HeaderMap) -> bool {
        let key = self.key.as_bytes();
        let mut found = Choice::from(0);
        for value in headers.get_all(header::AUTHORIZATION) {
            if let Some(sent) = after_bearer(value.as_bytes()) {
                found |= sent.ct_eq(key);
            }
        }
        for value in headers.get_all("x-api-key") {
            found |= value.as_bytes().ct_eq(key);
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
/// before any handler runs. Its body is read first and dropped: an answer to a
/// client that is still sending closes the connection on unread bytes, and many
/// clients then report a reset and not the answer. A client that sends `Expect`
/// waits for a word before it sends its body, and to read is to give it.
pub(crate) async fn guard(access: HostAccess, request: Request, next: Next) -> Response {
    if access.admits(&request) {
        return next.run(request).await;
    }
    let flavor = flavor(request.uri().path());
    if !request.headers().contains_key(header::EXPECT) {
        drop_body(request.into_body()).await;
    }
    let mut response = EndpointError::unauthorized(flavor, REFUSAL).into_response();
    response
        .headers_mut()
        .insert(header::WWW_AUTHENTICATE, HeaderValue::from_static("Bearer"));
    response
}

/// Read `body` and keep nothing of it, until it ends or fails (the client went
/// away), for at most [`MAX_REQUEST_BODY_BYTES`] and [`DROP_BODY_WITHIN`]: a
/// request that is refused may not hold the connection for longer. Past a limit
/// the answer goes out at once and the connection closes. Also for what a sandbox's
/// channel refuses (`admission.rs`).
pub(crate) async fn drop_body(body: Body) {
    let mut chunks = body.into_data_stream();
    let mut bytes = 0;
    let read = async {
        while let Some(Ok(chunk)) = chunks.next().await {
            bytes += chunk.len();
            if bytes > MAX_REQUEST_BODY_BYTES {
                break;
            }
        }
    };
    let _ = tokio::time::timeout(DROP_BODY_WITHIN, read).await;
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

    /// The body of a refused request is read to its end, and no further than
    /// either limit; a client that goes away ends it at once. The clock is the
    /// test's own.
    #[tokio::test(start_paused = true)]
    async fn a_refused_body_is_read_within_two_limits() {
        use futures_util::stream;
        use std::sync::atomic::{AtomicUsize, Ordering};
        const MIB: usize = 1024 * 1024;
        let chunk = || Ok::<_, std::io::Error>(vec![0u8; MIB]);
        let gone = || Err(std::io::ErrorKind::ConnectionReset.into());
        for (row, chunks, then_waits, reads, seconds) in [
            ("a whole body", vec![chunk(), chunk(), chunk()], false, 3, 0),
            ("no body", vec![], false, 0, 0),
            ("a client that waits", vec![chunk()], true, 1, 5),
            (
                "a client that goes",
                vec![chunk(), gone(), chunk()],
                true,
                2,
                0,
            ),
            (
                "a body past the limit",
                (0..200).map(|_| chunk()).collect(),
                true,
                MAX_REQUEST_BODY_BYTES / MIB + 1,
                0,
            ),
        ] {
            let read = Arc::new(AtomicUsize::new(0));
            let count = read.clone();
            let sent = stream::iter(chunks).inspect(move |_| {
                count.fetch_add(1, Ordering::Relaxed);
            });
            let body = if then_waits {
                Body::from_stream(sent.chain(stream::pending()))
            } else {
                Body::from_stream(sent)
            };
            let start = tokio::time::Instant::now();
            drop_body(body).await;
            assert_eq!(start.elapsed().as_secs(), seconds, "{row}");
            assert_eq!(read.load(Ordering::Relaxed), reads, "{row}");
        }
    }

    /// One refused request is one refusal in the log's count, with a body that
    /// comes in many pieces too.
    #[tokio::test]
    async fn a_refusal_with_a_large_body_counts_once() {
        let access = HostAccess::with_key("k");
        let layer = access.clone();
        let app = axum::Router::new()
            .fallback(async || "served")
            .layer(axum::middleware::from_fn(move |request, next| {
                guard(layer.clone(), request, next)
            }));
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}/v1/messages", listener.local_addr().unwrap());
        let server = tokio::spawn(axum::serve(listener, app).into_future());
        let HostAccess(Rule::Key(key)) = &access else {
            unreachable!()
        };
        for unlogged in [0, 1, 2] {
            let answer = reqwest::Client::new()
                .post(&url)
                .header("x-api-key", "another")
                .body(vec![b'x'; 3 * 1024 * 1024])
                .send()
                .await
                .unwrap();
            assert_eq!(answer.status(), 401);
            let refusals = key.refusals.lock().unwrap();
            assert!(refusals.last_line.is_some());
            assert_eq!(refusals.unlogged, unlogged);
        }
        server.abort();
    }
}
