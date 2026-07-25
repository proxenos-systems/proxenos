// SPDX-License-Identifier: LicenseRef-Proxenos-Commercial
// Copyright 2026 Proxenos Systems PBC

//! The HTTP surface: `/healthz` + `POST /v1/voucher` (byzantion/10.3), plus
//! the App Store rail's `/v1/subscribe*` (byzantion/10.4) when configured.
//!
//! The rail's routes are MOUNTED conditionally rather than refusing when
//! unconfigured, so a deployment without it exposes nothing about it at all.
//!
//! The voucher endpoint is deliberately UNAUTHENTICATED beyond possession of
//! the full 65-byte SEC1 root key — the hash preimage is the auth bar
//! (`future/0046` §11 Q3, deliberately deferred; a leaked bare hash alone
//! cannot fetch). The body carries the FULL key, never the hash, and the
//! server derives the store key via mesh-cert's `root_pub_hash` (the same
//! recipe as the 10.2 relay slot key and the phone's fingerprint).
//!
//! Refusals are two DISTINCT arms (PRD 10.3): `unknown_root` (404 — the
//! preimage matches no row) and `subscription_inactive` (403 — rows exist,
//! none entitles now). The caller already holds the preimage, so
//! lapsed-vs-never is not an oracle worth collapsing.
//!
//! H4 tail: a per-source-IP fixed-window rate limit guards the endpoint from
//! birth (vouchers are free to mint but relay-transit-shaped — see the H4
//! residual in the PRD). The subscribe endpoints get their OWN bucket: routine
//! seat refreshes must never be able to exhaust the allowance a rare, expensive
//! purchase needs. `X-Forwarded-For` is untrusted unless the deployment opts in
//! (byzantion/10.4's `--trust-forwarded-for`) — see [`client_ip`].
//!
//! No TLS at this listener (the front proxy's job, 10.4 compose); no
//! entitlement decision is ever logged with the root key material (the hash
//! is the loggable identifier).

use std::collections::HashMap;
use std::net::{IpAddr, SocketAddr};
use std::sync::{Arc, Mutex};

use axum::extract::{ConnectInfo, DefaultBodyLimit, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use serde::{Deserialize, Serialize};

use crate::appstore::AppStorePolicy;
use crate::appstore::anchors::TrustAnchors;
use crate::signer::VoucherSigner;
use crate::store::{RootStatus, SqliteSubscriptionRepo, SubscriptionRepo as _};
use crate::subscribe::NonceStore;

/// Operational voucher validity: 7 days — ADR 0028 decision 7's
/// {7 d voucher / daily seat refresh / 24 h relay slack} triple, well inside
/// mesh-cert's 30-day format ceiling. FLAT from `now`, deliberately not
/// clamped to `current_period_end`: flat validity rides through Apple
/// billing-retry gaps, and the ≤7 d post-cancellation transit residual is the
/// recorded accepted tail.
pub const VOUCHER_VALIDITY_SECS: u64 = 7 * 24 * 3600;

/// `POST /v1/voucher` rate-limit shape (H4 tail). `max_per_window == 0`
/// disables the limiter (tests, trusted dev loops).
#[derive(Debug, Clone, Copy)]
pub struct RateLimitConfig {
    /// Admitted requests per source IP per window.
    pub max_per_window: u32,
    /// Window length, seconds (floored to 1).
    pub window_secs: u64,
}

/// Entries beyond this trigger an expired-window sweep on the next insert —
/// a stale-accumulation bound, not a hard ceiling (live entries still insert).
const RATE_MAP_SWEEP_LEN: usize = 4096;

/// How much more generous the notification bucket is than the voucher one.
///
/// Apple delivers from a small set of its own addresses and retries hard, so
/// the voucher endpoint's per-source shape would throttle *Apple* — the one
/// caller whose deliveries we most want to accept. This bucket therefore exists
/// only to bound CPU under a flood of unverifiable bodies, not to ration a
/// legitimate caller. It shares the disable-at-zero convention.
const NOTIFICATION_RATE_FACTOR: u32 = 20;

pub(crate) struct RateLimiter {
    max: u32,
    window_secs: u64,
    seen: Mutex<HashMap<IpAddr, (u64, u32)>>,
}

impl RateLimiter {
    fn new(config: RateLimitConfig) -> Self {
        Self {
            max: config.max_per_window,
            window_secs: config.window_secs.max(1),
            seen: Mutex::new(HashMap::new()),
        }
    }

    /// Admit-and-count: `true` = proceed, `false` = 429. Fixed window keyed
    /// by `now / window_secs`.
    pub(crate) fn admit(&self, ip: IpAddr, now_unix: u64) -> bool {
        if self.max == 0 {
            return true;
        }
        let window = now_unix / self.window_secs;
        let mut seen = self.seen.lock().expect("rate limiter mutex poisoned");
        if seen.len() >= RATE_MAP_SWEEP_LEN && !seen.contains_key(&ip) {
            seen.retain(|_, (w, _)| *w == window);
        }
        let entry = seen.entry(ip).or_insert((window, 0));
        if entry.0 != window {
            *entry = (window, 0);
        }
        if entry.1 >= self.max {
            return false;
        }
        entry.1 += 1;
        true
    }
}

/// The App Store rail's deployment configuration (byzantion/10.4). Its
/// presence is what mounts `/v1/subscribe*` at all — an unconfigured
/// deployment does not merely refuse those routes, it does not have them.
pub struct AppStoreConfig {
    /// What a verified transaction must claim (bundle id, products, environment).
    pub policy: AppStorePolicy,
    /// Which certificate chain to trust — from
    /// [`crate::appstore::anchors::configured`] in a real deployment.
    pub anchors: TrustAnchors,
}

/// Everything a request handler needs. Constructed once at serve (or per
/// test); handed to axum as `Arc<AppState>`.
pub struct AppState {
    pub(crate) repo: SqliteSubscriptionRepo,
    signer: Arc<dyn VoucherSigner>,
    rate: RateLimiter,
    /// A SEPARATE bucket for the subscribe endpoints. Same shape as the
    /// voucher limiter, but its own counter: seat voucher refreshes are
    /// routine and frequent, purchases are rare and expensive, and one must
    /// never be able to exhaust the other's allowance.
    pub(crate) subscribe_rate: RateLimiter,
    /// A THIRD bucket for Apple's notification deliveries — see
    /// [`NOTIFICATION_RATE_FACTOR`] for why it is not shaped like the others.
    pub(crate) notification_rate: RateLimiter,
    pub(crate) nonces: NonceStore,
    pub(crate) app_store: Option<AppStoreConfig>,
    /// Whether to believe `X-Forwarded-For`. OFF by default; see [`client_ip`].
    pub(crate) trust_forwarded_for: bool,
}

impl AppState {
    /// Assemble the service state. The App Store rail is absent until
    /// [`AppState::with_app_store`] adds it.
    pub fn new(
        repo: SqliteSubscriptionRepo,
        signer: Arc<dyn VoucherSigner>,
        rate: RateLimitConfig,
    ) -> Self {
        Self {
            repo,
            signer,
            rate: RateLimiter::new(rate),
            subscribe_rate: RateLimiter::new(rate),
            notification_rate: RateLimiter::new(RateLimitConfig {
                max_per_window: rate.max_per_window.saturating_mul(NOTIFICATION_RATE_FACTOR),
                window_secs: rate.window_secs,
            }),
            nonces: NonceStore::new(),
            app_store: None,
            trust_forwarded_for: false,
        }
    }

    /// Enable the App Store rail, mounting `/v1/subscribe*`.
    pub fn with_app_store(mut self, config: AppStoreConfig) -> Self {
        self.app_store = Some(config);
        self
    }

    /// Trust `X-Forwarded-For` for client-IP attribution.
    ///
    /// Only correct behind a reverse proxy that OVERWRITES the header — a
    /// proxy that merely appends lets a client prepend whatever it likes, and
    /// trusting that would hand every caller a fresh rate-limit bucket per
    /// request. Off unless the deployment says otherwise.
    pub fn trusting_forwarded_for(mut self, trust: bool) -> Self {
        self.trust_forwarded_for = trust;
        self
    }

    /// Override the nonce TTL (tests drive expiry deterministically).
    pub fn with_nonce_ttl(mut self, ttl_secs: u64) -> Self {
        self.nonces = NonceStore::with_ttl(ttl_secs);
        self
    }
}

/// Build the service router. The caller serves it with
/// `into_make_service_with_connect_info::<SocketAddr>()` — the rate limiter
/// needs [`ConnectInfo`], and a request without it is refused (500) rather
/// than admitted unlimited (fail closed).
pub fn router(state: AppState) -> Router {
    let app_store_configured = state.app_store.is_some();
    let mut router = Router::new()
        .route("/healthz", get(healthz))
        .route("/v1/voucher", post(voucher));
    if app_store_configured {
        // Both JWS-bearing routes carry a hard body cap: the work they do is
        // ECDSA over attacker-supplied bytes, so the bound belongs before the
        // parse, not after it.
        let body_limit = DefaultBodyLimit::max(crate::notifications::MAX_JWS_BODY_BYTES);
        router = router
            .route(
                "/v1/subscribe/nonce",
                post(crate::subscribe::subscribe_nonce),
            )
            .route(
                "/v1/subscribe",
                post(crate::subscribe::subscribe).layer(body_limit),
            )
            .route(
                "/v1/appstore/notifications",
                post(crate::notifications::appstore_notification).layer(body_limit),
            );
    }
    router.with_state(Arc::new(state))
}

/// The client address to attribute a request to.
///
/// The socket peer is always available: the router is served with
/// `into_make_service_with_connect_info`, and axum refuses a request missing
/// `ConnectInfo` outright rather than admitting it rate-unlimited.
///
/// When `trust_forwarded_for` is set, the RIGHTMOST `X-Forwarded-For` entry is
/// used: with one trusted hop that is the address the proxy itself observed,
/// whether the proxy overwrites the header or appends to it. Entries to the
/// left are client-supplied and are never read.
pub(crate) fn client_ip(
    state: &AppState,
    peer: SocketAddr,
    headers: &axum::http::HeaderMap,
) -> IpAddr {
    if state.trust_forwarded_for
        && let Some(value) = headers.get("x-forwarded-for")
        && let Ok(text) = value.to_str()
        && let Some(ip) = text.rsplit(',').next().and_then(|s| s.trim().parse().ok())
    {
        return ip;
    }
    peer.ip()
}

async fn healthz() -> &'static str {
    "ok"
}

#[derive(Deserialize)]
struct VoucherRequest {
    /// 130 hex chars — the FULL 65-byte uncompressed SEC1 root public key.
    root_pub_sec1: String,
}

#[derive(Serialize)]
struct VoucherResponse {
    /// The base64url voucher token (mesh-cert `encode_token`).
    token: String,
}

#[derive(Serialize)]
struct ErrorResponse {
    error: &'static str,
}

pub(crate) fn refusal(status: StatusCode, error: &'static str) -> Response {
    (status, Json(ErrorResponse { error })).into_response()
}

/// Wall-clock unix seconds. The service is deliberately clocked (unlike
/// mesh-cert, which stays clock-free for golden-vector stability).
pub(crate) fn now_unix() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .expect("system clock before the unix epoch")
        .as_secs()
}

async fn voucher(
    State(state): State<Arc<AppState>>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    Json(request): Json<VoucherRequest>,
) -> Response {
    let now = now_unix();
    // Attribute to the real client, not the socket peer: the documented
    // deployment puts a reverse proxy in front, where every seat's fetch
    // arrives from the proxy's address and a peer-keyed bucket would collapse
    // the whole fleet into one allowance. The sibling routes have always used
    // this helper; the voucher route is the one that did not.
    let ip = client_ip(&state, peer, &headers);
    if !state.rate.admit(ip, now) {
        return refusal(StatusCode::TOO_MANY_REQUESTS, "rate_limited");
    }

    // 65 bytes is the load-bearing gate (a 33-byte compressed key parses as a
    // point but hashes to a DIFFERENT root_pub_hash — mesh-cert's rule);
    // point validity is re-checked by the mint path.
    let root_pub_sec1 = match crate::decode_hex(&request.root_pub_sec1) {
        Some(bytes) if bytes.len() == 65 => bytes,
        _ => return refusal(StatusCode::BAD_REQUEST, "malformed_root_key"),
    };
    let hash_hex = crate::encode_hex(&proxenos_mesh_cert::root_pub_hash(&root_pub_sec1));

    let now_i64 = i64::try_from(now).expect("unix time fits i64 until 2262");
    let status = match state.repo.root_status(&hash_hex, now_i64).await {
        Ok(status) => status,
        Err(e) => {
            tracing::error!(root = %hash_hex, error = %e, "subscription lookup failed");
            return refusal(StatusCode::INTERNAL_SERVER_ERROR, "internal");
        }
    };

    match status {
        RootStatus::Unknown => refusal(StatusCode::NOT_FOUND, "unknown_root"),
        RootStatus::Inactive => refusal(StatusCode::FORBIDDEN, "subscription_inactive"),
        RootStatus::Active(row) => {
            // The mint never sees which rail paid — a comp voucher is
            // byte-indistinguishable from an app_store one by construction
            // (the signer surface takes no rail input).
            let minted = state.signer.mint(
                &root_pub_sec1,
                proxenos_mesh_cert::VOUCHER_TIER_PAID,
                now,
                now + VOUCHER_VALIDITY_SECS,
            );
            match minted {
                Ok(voucher) => {
                    tracing::info!(root = %hash_hex, row = row.id, "voucher minted");
                    let token = proxenos_mesh_cert::encode_token(&voucher);
                    (StatusCode::OK, Json(VoucherResponse { token })).into_response()
                }
                Err(e) => {
                    // Mint refusals on an ACTIVE row mean issuer-side breakage
                    // (bad stored state, a non-point key someone comp'd) —
                    // internal, never a caller-shaped refusal.
                    tracing::error!(root = %hash_hex, reason = e.reason(), "voucher mint failed");
                    refusal(StatusCode::INTERNAL_SERVER_ERROR, "internal")
                }
            }
        }
    }
}
