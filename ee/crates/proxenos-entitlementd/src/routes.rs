// SPDX-License-Identifier: LicenseRef-Proxenos-Commercial
// Copyright 2026 Proxenos Systems PBC

//! The HTTP surface (byzantion/10.3): `/healthz` + `POST /v1/voucher`.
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
//! residual in the PRD). Peer IP only: `X-Forwarded-For` is deliberately NOT
//! trusted here — behind the 10.4 reverse proxy every request shares the
//! proxy's IP, and the trusted-proxy knob is that deployable's concern.
//!
//! No TLS at this listener (the front proxy's job, 10.4 compose); no
//! entitlement decision is ever logged with the root key material (the hash
//! is the loggable identifier).

use std::collections::HashMap;
use std::net::{IpAddr, SocketAddr};
use std::sync::{Arc, Mutex};

use axum::extract::{ConnectInfo, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use serde::{Deserialize, Serialize};

use crate::signer::VoucherSigner;
use crate::store::{RootStatus, SqliteSubscriptionRepo, SubscriptionRepo as _};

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

struct RateLimiter {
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
    fn admit(&self, ip: IpAddr, now_unix: u64) -> bool {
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

/// Everything a request handler needs. Constructed once at serve (or per
/// test); handed to axum as `Arc<AppState>`.
pub struct AppState {
    repo: SqliteSubscriptionRepo,
    signer: Arc<dyn VoucherSigner>,
    rate: RateLimiter,
}

impl AppState {
    /// Assemble the service state.
    pub fn new(
        repo: SqliteSubscriptionRepo,
        signer: Arc<dyn VoucherSigner>,
        rate: RateLimitConfig,
    ) -> Self {
        Self {
            repo,
            signer,
            rate: RateLimiter::new(rate),
        }
    }
}

/// Build the service router. The caller serves it with
/// `into_make_service_with_connect_info::<SocketAddr>()` — the rate limiter
/// extracts [`ConnectInfo`] and axum refuses the request (500) if the wiring
/// ever drops it (fail closed, never rate-unlimited by accident).
pub fn router(state: AppState) -> Router {
    Router::new()
        .route("/healthz", get(healthz))
        .route("/v1/voucher", post(voucher))
        .with_state(Arc::new(state))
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

fn refusal(status: StatusCode, error: &'static str) -> Response {
    (status, Json(ErrorResponse { error })).into_response()
}

/// Wall-clock unix seconds. The service is deliberately clocked (unlike
/// mesh-cert, which stays clock-free for golden-vector stability).
fn now_unix() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .expect("system clock before the unix epoch")
        .as_secs()
}

async fn voucher(
    State(state): State<Arc<AppState>>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    Json(request): Json<VoucherRequest>,
) -> Response {
    let now = now_unix();
    if !state.rate.admit(peer.ip(), now) {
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
