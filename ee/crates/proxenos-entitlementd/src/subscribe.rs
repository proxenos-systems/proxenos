// SPDX-License-Identifier: LicenseRef-Proxenos-Commercial
// Copyright 2026 Proxenos Systems PBC

//! `POST /v1/subscribe/nonce` + `POST /v1/subscribe` (byzantion/10.4) — the
//! endpoint that turns an Apple purchase into a subscription row.
//!
//! This is the only place in the system where the two identities meet: Apple's
//! `originalTransactionId` (which Apple owns, and which says nothing about a
//! mesh) and the mesh `root_pub_hash` (which Proxenos owns, and which says
//! nothing about a person). Binding them HERE rather than inside the purchase
//! is what keeps the phase's contract: Apple never receives a root-derived
//! value, and Proxenos never receives a customer identity.
//!
//! The request must clear four independent gates, in this order:
//!
//! 1. **A live nonce** — issued by this service, single-use, short-lived.
//! 2. **Proof-of-possession** ([`crate::pop`], H5(b)) — a signature by the mesh
//!    root being claimed, over the nonce AND the transaction's digest. Checked
//!    BEFORE anything else expensive, and before any row is written.
//! 3. **The Apple JWS predicate** ([`crate::appstore::jws`], H6).
//! 4. **Deployment policy** — bundle id, product, environment.
//!
//! Only then does the H5(a) bind run. The ordering is deliberate: steps 1–2 are
//! cheap and reject the un-authorized caller before step 3 spends four ECDSA
//! verifications on chain walking, and no store write is reachable until all
//! four pass.
//!
//! The nonce store is in-memory. Single-instance is the recorded posture for
//! this phase (`future/0043` §3 owns multi-region), and a restart simply makes
//! a client fetch another nonce — there is nothing here worth the write
//! amplification and cleanup job a table would cost.

use std::collections::HashMap;
use std::sync::Mutex;

use axum::extract::{ConnectInfo, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::{Json, http::HeaderMap};
use serde::{Deserialize, Serialize};
use std::net::SocketAddr;
use std::sync::Arc;

use crate::appstore::jws::verify_apple_jws;
use crate::appstore::model::TransactionPayload;
use crate::routes::{AppState, client_ip, refusal, refusal_retry_after};
use crate::store::{BindError, BindOutcome};

/// How long an issued nonce stays usable. Long enough for a StoreKit purchase
/// sheet plus a Secure-Enclave presence tap, short enough that a captured
/// nonce is worthless by the time it could be replayed.
pub const SUBSCRIBE_NONCE_TTL_SECS: u64 = 120;

/// Entries beyond this trigger an expired-entry sweep on the next issue — a
/// stale-accumulation bound, mirroring the rate limiter's shape.
const NONCE_MAP_SWEEP_LEN: usize = 4096;

/// Server-issued, single-use nonces for [`crate::pop`].
pub struct NonceStore {
    ttl_secs: u64,
    /// nonce -> expiry (unix seconds).
    issued: Mutex<HashMap<[u8; 32], u64>>,
}

impl NonceStore {
    /// A store with the standard TTL.
    pub fn new() -> Self {
        Self::with_ttl(SUBSCRIBE_NONCE_TTL_SECS)
    }

    /// A store with an explicit TTL (tests drive expiry deterministically).
    pub fn with_ttl(ttl_secs: u64) -> Self {
        Self {
            ttl_secs,
            issued: Mutex::new(HashMap::new()),
        }
    }

    /// Mint a fresh nonce valid until `now + ttl`.
    pub fn issue(&self, now_unix: u64) -> [u8; 32] {
        use rand_core::RngCore as _;
        let mut nonce = [0u8; 32];
        rand_core::OsRng.fill_bytes(&mut nonce);
        let mut issued = self.issued.lock().expect("nonce store mutex poisoned");
        if issued.len() >= NONCE_MAP_SWEEP_LEN {
            issued.retain(|_, expiry| *expiry > now_unix);
        }
        issued.insert(nonce, now_unix + self.ttl_secs);
        nonce
    }

    /// Spend a nonce. Returns whether it was live.
    ///
    /// **Consumed whether or not the rest of the request succeeds** — the
    /// caller removes it here, up front. A nonce that survived a failed
    /// attempt would let a client grind signature or JWS variants against one
    /// challenge, which is exactly what single-use is for. The cost is that a
    /// client retrying after a transient failure fetches a new nonce, which is
    /// one extra round trip on a path that already involves a purchase.
    pub fn consume(&self, nonce: &[u8], now_unix: u64) -> bool {
        let Ok(key) = <[u8; 32]>::try_from(nonce) else {
            return false;
        };
        let mut issued = self.issued.lock().expect("nonce store mutex poisoned");
        match issued.remove(&key) {
            Some(expiry) => expiry > now_unix,
            None => false,
        }
    }
}

impl Default for NonceStore {
    fn default() -> Self {
        Self::new()
    }
}

#[derive(Serialize)]
struct NonceResponse {
    /// 64 hex chars — echoed verbatim in the subscribe request.
    pub nonce: String,
    /// Unix seconds; advisory, so a client can avoid a doomed round trip.
    expires_at: u64,
}

/// `POST /v1/subscribe/nonce`
pub async fn subscribe_nonce(
    State(state): State<Arc<AppState>>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
) -> Response {
    let now = crate::routes::now_unix();
    let ip = client_ip(&state, peer, &headers);
    if !state.subscribe_rate.admit(ip, now) {
        return refusal_retry_after(
            StatusCode::TOO_MANY_REQUESTS,
            "rate_limited",
            state.subscribe_rate.retry_after_secs(now),
        );
    }
    let nonce = state.nonces.issue(now);
    (
        StatusCode::OK,
        Json(NonceResponse {
            nonce: crate::encode_hex(&nonce),
            expires_at: now + SUBSCRIBE_NONCE_TTL_SECS,
        }),
    )
        .into_response()
}

/// The subscribe request body. Public because it names the phone↔service
/// wire contract; fields are documented as the client must send them.
#[derive(Deserialize)]
pub struct SubscribeRequest {
    /// StoreKit 2's `jwsRepresentation`, verbatim.
    pub jws_representation: String,
    /// 130 hex chars — the FULL 65-byte uncompressed SEC1 mesh root key.
    pub root_pub_sec1: String,
    /// 64 hex chars — the nonce this service issued.
    nonce: String,
    /// 128 hex chars — the root's 64-byte `r||s` proof-of-possession.
    pub pop_sig: String,
}

#[derive(Serialize)]
struct SubscribeResponse {
    /// `created` | `updated` | `unchanged` | `rebound`.
    outcome: &'static str,
    /// Unix seconds, exclusive; the client may show it. The period the ROW
    /// holds after the bind, never the submitted artifact's — see
    /// [`BindOutcome`].
    current_period_end: Option<i64>,
}

/// `POST /v1/subscribe`
pub async fn subscribe(
    State(state): State<Arc<AppState>>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    Json(request): Json<SubscribeRequest>,
) -> Response {
    let now = crate::routes::now_unix();
    let ip = client_ip(&state, peer, &headers);
    if !state.subscribe_rate.admit(ip, now) {
        return refusal_retry_after(
            StatusCode::TOO_MANY_REQUESTS,
            "rate_limited",
            state.subscribe_rate.retry_after_secs(now),
        );
    }

    // The route is only mounted when configured, so this is unreachable in
    // practice; refusing beats unwrapping.
    let Some(app_store) = state.app_store.as_ref() else {
        return refusal(StatusCode::NOT_FOUND, "app_store_rail_not_configured");
    };

    // --- decode the wire fields --------------------------------------------
    let root_pub_sec1 = match crate::decode_hex(&request.root_pub_sec1) {
        Some(bytes) if bytes.len() == 65 => bytes,
        _ => return refusal(StatusCode::BAD_REQUEST, "malformed_root_key"),
    };
    let (Some(nonce), Some(pop_sig)) = (
        crate::decode_hex(&request.nonce),
        crate::decode_hex(&request.pop_sig),
    ) else {
        return refusal(StatusCode::BAD_REQUEST, "malformed_request");
    };

    // --- gate 1: a live, single-use nonce ----------------------------------
    if !state.nonces.consume(&nonce, now) {
        return refusal(StatusCode::UNAUTHORIZED, "bad_nonce");
    }

    // --- gate 2: proof-of-possession, BEFORE any expensive work -------------
    if let Err(e) = crate::pop::verify_subscribe_bind(
        &nonce,
        &request.jws_representation,
        &root_pub_sec1,
        &pop_sig,
    ) {
        return refusal(StatusCode::UNAUTHORIZED, e.reason());
    }

    // --- gate 3: the Apple JWS predicate (H6) -------------------------------
    let verified = match verify_apple_jws(&request.jws_representation, &app_store.anchors) {
        Ok(verified) => verified,
        Err(e) => return refusal(StatusCode::UNAUTHORIZED, e.reason()),
    };
    let transaction: TransactionPayload = match verified.decode() {
        Ok(payload) => payload,
        Err(_) => return refusal(StatusCode::BAD_REQUEST, "malformed_transaction"),
    };

    // --- gate 4: this deployment's own claims -------------------------------
    if let Err(e) = app_store.policy.admits(&transaction) {
        return refusal(StatusCode::FORBIDDEN, e.reason());
    }

    // An auto-renewable subscription always carries an expiry. Its absence is
    // refused rather than read as "never expires" — the fail-closed direction,
    // since the generous reading would grant unbounded entitlement.
    let Some(expires_ms) = transaction.expires_date else {
        return refusal(StatusCode::BAD_REQUEST, "missing_expires_date");
    };

    // A refunded/revoked transaction must not create an entitlement, even on
    // its first presentation.
    if transaction.revocation_date.is_some() {
        return refusal(StatusCode::FORBIDDEN, "transaction_revoked");
    }

    let hash_hex = crate::encode_hex(&proxenos_mesh_cert::root_pub_hash(&root_pub_sec1));
    let now_i64 = i64::try_from(now).expect("unix time fits i64 until 2262");

    let outcome = state
        .repo
        .bind_app_store_transaction(
            &hash_hex,
            &transaction.original_transaction_id,
            &transaction.product_id,
            &transaction.environment,
            Some(expires_ms.div_euclid(1000)),
            verified.signed_date_ms(),
            now_i64,
        )
        .await;

    match outcome {
        Ok(outcome) => {
            // The period reported is the one the ROW holds, which the store
            // decided — not `expires_ms`, which is only what this artifact
            // claimed. A replay and a non-advancing renewal both deliberately
            // keep the prior period, so echoing the submission would name an
            // expiry the store does not hold. Advisory either way (the phone
            // acts on StoreKit, not on this field), so it is an accuracy fix.
            let (label, current_period_end) = match outcome {
                BindOutcome::Created {
                    current_period_end, ..
                } => ("created", current_period_end),
                BindOutcome::Updated {
                    current_period_end, ..
                } => ("updated", current_period_end),
                BindOutcome::Unchanged {
                    current_period_end, ..
                } => ("unchanged", current_period_end),
                BindOutcome::Rebound {
                    current_period_end, ..
                } => ("rebound", current_period_end),
            };
            // The rebind case is the one worth noticing in operations; the
            // root hash is the loggable identifier, never the key itself.
            match outcome {
                BindOutcome::Rebound {
                    previous_id,
                    rebind_count,
                    ..
                } => tracing::warn!(
                    root = %hash_hex,
                    previous_id,
                    rebind_count,
                    "app store transaction rebound to a different mesh root"
                ),
                _ => tracing::info!(root = %hash_hex, outcome = label, "subscription bound"),
            }
            (
                StatusCode::OK,
                Json(SubscribeResponse {
                    outcome: label,
                    current_period_end,
                }),
            )
                .into_response()
        }
        Err(BindError::RebindRateExceeded { rebind_count }) => {
            tracing::warn!(
                root = %hash_hex,
                rebind_count,
                "refusing rebind: rate exceeded for this period"
            );
            refusal(StatusCode::CONFLICT, "rebind_rate_exceeded")
        }
        // 409, the sibling of `rebind_rate_exceeded`: the store's current state
        // conflicts with what was asked, and presenting a fresher artifact
        // resolves it. Read the transaction from StoreKit again and retry — do
        // NOT back off as the rate refusal asks.
        Err(BindError::RebindStaleArtifact {
            signed_date_ms,
            row_signed_date_ms,
        }) => {
            tracing::warn!(
                root = %hash_hex,
                signed_date_ms,
                row_signed_date_ms,
                "refusing rebind: the artifact is not newer than the binding it would move"
            );
            refusal(StatusCode::CONFLICT, "rebind_stale_artifact")
        }
        // 403, this service's "this artifact does not entitle" code (beside
        // `transaction_revoked` and `unknown_product`). Named `rebind_`-first so
        // it can never be confused with `/v1/voucher`'s `subscription_inactive`,
        // which answers a different question.
        Err(BindError::RebindSubscriptionInactive { row_id }) => {
            tracing::warn!(
                root = %hash_hex,
                row_id,
                "refusing rebind: the holding subscription is inactive and the artifact adds no period"
            );
            refusal(StatusCode::FORBIDDEN, "rebind_subscription_inactive")
        }
        Err(BindError::Store(e)) => {
            tracing::error!(root = %hash_hex, error = %e, "subscription bind failed");
            refusal(StatusCode::INTERNAL_SERVER_ERROR, "internal")
        }
    }
}
