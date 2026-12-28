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
//! A FIRST bind clears a fifth gate the other four cannot stand in for: the
//! rail's own account of whether the subscription is live right now
//! ([`crate::appstore::liveness`]). Gates 3 and 4 read the artifact in hand, and
//! an artifact signed before a refund says nothing about the refund. The store
//! decides when that gate applies, because only it knows whether a row exists —
//! see [`FirstBindLiveness`].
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
use crate::appstore::liveness::{LivenessCheck, NotLive, confirm_live};
use crate::appstore::model::TransactionPayload;
use crate::in_time::InTime;
use crate::routes::{
    AppState, AppStoreConfig, RETRY_AFTER_MAX_SECS, client_ip, is_over, refusal,
    refusal_retry_after,
};
use crate::store::{BindError, BindOutcome, FirstBindLiveness};

/// How long an issued nonce stays usable. Long enough for a StoreKit purchase
/// sheet plus a Secure-Enclave presence tap, short enough that a captured
/// nonce is worthless by the time it could be replayed.
pub const SUBSCRIBE_NONCE_TTL_SECS: u64 = 120;

/// Hard ceiling on nonces held in ONE generation (byzantion/10 audit P10) —
/// the twin of [`crate::routes::RATE_MAP_MAX_SOURCES`], refused the same way.
///
/// A nonce is minted for anyone who asks, so this map grows with request RATE,
/// not with subscriber count. The shape this replaces swept expired entries
/// whenever the map was large — and under sustained load nothing is expired, so
/// the scan ran on every call while holding the mutex `/v1/subscribe` shares.
/// Beyond this ceiling issuance is REFUSED, which leaves every already-issued
/// nonce spendable: a caller mid-purchase still binds, and only a new attempt
/// is turned away. Evicting the oldest instead would strand the one caller who
/// has already paid Apple, and would hand an attacker a targeted lever.
///
/// The bound is PER GENERATION, not across both, precisely so a filled
/// generation cannot deny the next one: a burst that fills the current epoch
/// holds entries that are all dead one TTL later, and counting them would keep
/// refusing for a whole further TTL — turning a memory bound into an outage on
/// the one path where money moves. Total residency stays hard at twice this.
///
/// The VALUE is [`crate::routes::RATE_MAP_MAX_SOURCES`], not a number picked
/// for feel: that is the most distinct sources the limiter in front of this
/// endpoint will track at once, so the ceiling says "one nonce per trackable
/// source per generation before we start refusing", and the two ceilings read
/// as one decision. ~7 MB resident at both generations full.
///
/// **RECORDED RESIDUAL, and it is the honest part.** A per-SOURCE limiter
/// cannot bound a GLOBAL resource, so no value here makes the ceiling
/// unreachable: an attacker holding an IPv6 /64 spends addresses freely, and
/// filling one generation costs ~550 requests/second for one TTL. Reaching it
/// answers `/v1/subscribe/nonce` with 503 + `Retry-After` for the rest of that
/// generation — new purchase binds only; already-issued nonces still spend,
/// `/v1/voucher` is untouched, and it self-heals at the next rotation. That is
/// accepted rather than eliminated because the shape it REPLACES was worse in
/// every direction: the same traffic previously ran an O(n) `retain` on every
/// call while holding this mutex inside an async handler, starving the tokio
/// workers `/v1/voucher` shares — an unbounded, non-self-healing denial of the
/// fleet's transit renewal, not just of new purchases. Per-source nonce
/// accounting would move the bound, not close it, since it is per-source too.
const NONCE_MAP_MAX_PER_GENERATION: usize = crate::routes::RATE_MAP_MAX_SOURCES;

/// Server-issued, single-use nonces for [`crate::pop`].
pub struct NonceStore {
    ttl_secs: u64,
    live: Mutex<Generations>,
}

/// Issued nonces with their expiry (unix seconds), in the two generations that
/// can hold a live one.
///
/// Holding the generation ONCE rather than an expiry per entry to sweep is the
/// rate limiter's trick ([`crate::routes::RateLimiter`]) with one map more: a
/// nonce issued at `t` is valid until `t + ttl`, which always lands in the NEXT
/// generation, so exactly two are ever reachable and the older one can be
/// dropped whole. Everything in it expired before the current generation began,
/// so reclaim is a deallocation rather than a scan — and it happens at most
/// once per TTL, never per call.
struct Generations {
    /// `now / ttl` of `current`.
    epoch: u64,
    current: HashMap<[u8; 32], u64>,
    previous: HashMap<[u8; 32], u64>,
}

impl Generations {
    /// Make `epoch` the current generation, if the one held is over.
    fn rotate(&mut self, epoch: u64) {
        if !is_over(self.epoch, epoch) {
            return;
        }
        let carried = std::mem::take(&mut self.current);
        // One generation back is still spendable; two back cannot be. A
        // clock set back past the generation before lands here too and drops
        // both, which costs the holders one extra round trip.
        self.previous = if epoch == self.epoch + 1 {
            carried
        } else {
            HashMap::new()
        };
        self.epoch = epoch;
    }
}

impl NonceStore {
    /// A store with the standard TTL.
    pub fn new() -> Self {
        Self::with_ttl(SUBSCRIBE_NONCE_TTL_SECS)
    }

    /// A store with an explicit TTL (the BASIC routes have their own, and tests
    /// drive expiry deterministically).
    pub fn with_ttl(ttl_secs: u64) -> Self {
        Self {
            // Also the generation length, so it is a divisor: a zero TTL would
            // panic in `issue`. Floored rather than refused because only a test
            // seam passes anything but a constant.
            ttl_secs: ttl_secs.max(1),
            live: Mutex::new(Generations {
                epoch: 0,
                current: HashMap::new(),
                previous: HashMap::new(),
            }),
        }
    }

    /// Mint a fresh nonce valid until `now + ttl`, or `None` when this
    /// generation is at [`NONCE_MAP_MAX_PER_GENERATION`].
    ///
    /// The bytes are drawn BEFORE the lock even though a refusal wastes them:
    /// entropy is cheap and unshared, the mutex is neither, and `/v1/subscribe`
    /// waits behind it.
    pub fn issue(&self, now_unix: u64) -> Option<[u8; 32]> {
        let nonce = self.issue_silently(now_unix);
        if nonce.is_none() {
            // Visible by design — a purchase rail's honest rate is orders of
            // magnitude below this, so reaching it means a flood. Warned per
            // refusal, exactly as `RateLimiter::admit` does, so the two read as
            // one decision.
            tracing::warn!(
                live = NONCE_MAP_MAX_PER_GENERATION,
                "nonce store generation at capacity; refusing to issue"
            );
        }
        nonce
    }

    /// [`NonceStore::issue`] without its log line, for the BASIC routes: they
    /// write none at any level (ADR 0028 rule 10, [`crate::basic`]).
    pub fn issue_silently(&self, now_unix: u64) -> Option<[u8; 32]> {
        use rand_core::RngCore as _;
        let mut nonce = [0u8; 32];
        rand_core::OsRng.fill_bytes(&mut nonce);

        let mut live = self.live.lock().expect("nonce store mutex poisoned");
        live.rotate(now_unix / self.ttl_secs);
        if live.current.len() >= NONCE_MAP_MAX_PER_GENERATION {
            // Saturated: refuse rather than grow or evict.
            return None;
        }
        live.current.insert(nonce, now_unix + self.ttl_secs);
        Some(nonce)
    }

    /// Drop the generations in which every nonce is dead. An [`issue`] does it
    /// too; this is for the time in which none comes.
    ///
    /// [`issue`]: NonceStore::issue
    pub(crate) fn forget_elapsed(&self, now_unix: u64) {
        let mut live = self.live.lock().expect("nonce store mutex poisoned");
        live.rotate(now_unix / self.ttl_secs);
    }

    #[cfg(test)]
    pub(crate) fn held(&self) -> usize {
        let live = self.live.lock().expect("nonce store mutex poisoned");
        live.current.len() + live.previous.len()
    }

    /// Spend a nonce. Returns whether it was live.
    ///
    /// **Consumed whether or not the rest of the request succeeds** — the
    /// caller removes it here, up front. A nonce that survived a failed
    /// attempt would let a client grind signature or JWS variants against one
    /// challenge, which is exactly what single-use is for. The cost is that a
    /// client retrying after a transient failure fetches a new nonce, which is
    /// one extra round trip on a path that already involves a purchase.
    ///
    /// Deliberately does NOT rotate: nothing grows without an [`issue`], so
    /// reclaiming on the write path alone is enough and the spend path keeps
    /// the shortest critical section there is.
    ///
    /// [`issue`]: NonceStore::issue
    pub fn consume(&self, nonce: &[u8], now_unix: u64) -> bool {
        let Ok(key) = <[u8; 32]>::try_from(nonce) else {
            return false;
        };
        let mut guard = self.live.lock().expect("nonce store mutex poisoned");
        let live = &mut *guard;
        // Both generations, and the entry's own expiry still decides: the
        // generational reclaim bounds MEMORY and never widens the TTL.
        let found = live
            .current
            .remove(&key)
            .or_else(|| live.previous.remove(&key));
        match found {
            // An end further ahead than a lifetime was set by a clock that has
            // been set back since: how old the nonce is, nobody knows.
            Some(expiry) => expiry > now_unix && expiry - now_unix <= self.ttl_secs,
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
    let Some(nonce) = state.nonces.issue(now) else {
        // Transient and caller-blameless, so it is a 503 rather than one of
        // the request-shaped 4xx refusals: the honest wait is one TTL, the
        // longest a generation can take to age out.
        return refusal_retry_after(
            StatusCode::SERVICE_UNAVAILABLE,
            "nonce_capacity",
            state.nonces.ttl_secs.min(RETRY_AFTER_MAX_SECS),
        );
    };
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
    InTime(Json(request)): InTime<Json<SubscribeRequest>>,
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
    let root_pub_sec1 = match hex::decode(&request.root_pub_sec1).ok() {
        Some(bytes) if bytes.len() == 65 => bytes,
        _ => return refusal(StatusCode::BAD_REQUEST, "malformed_root_key"),
    };
    let (Some(nonce), Some(pop_sig)) = (
        hex::decode(&request.nonce).ok(),
        hex::decode(&request.pop_sig).ok(),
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

    let bind = async |liveness| {
        state
            .repo
            .bind_app_store_transaction(
                &hash_hex,
                &transaction.original_transaction_id,
                &transaction.product_id,
                &transaction.environment,
                Some(expires_ms.div_euclid(1000)),
                verified.signed_date_ms(),
                now_i64,
                liveness,
            )
            .await
    };

    let mut outcome = bind(FirstBindLiveness::NotConsulted).await;
    if matches!(outcome, Err(BindError::FirstBindNeedsRailConfirmation)) {
        // The store found no row, so this would CREATE — and a create is the
        // one arm with no prior event to check the artifact against. Ask the
        // rail.
        //
        // Deliberately OUTSIDE the store transaction. `bind_app_store_transaction`
        // opens BEGIN IMMEDIATE (the audit's P29 fix), so a lookup threaded
        // into it would hold SQLite's write lock across a call to Apple and
        // serialize every other writer behind Apple's latency. Two short
        // transactions beat one long one holding a network round trip.
        match confirm_with_rail(app_store, &transaction, now, now_i64).await {
            Ok(()) => outcome = bind(FirstBindLiveness::Confirmed).await,
            Err(refusal) => return refusal,
        }
    }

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
            // The rebind case is the one worth noticing in operations. No line
            // here names the root, its key, a row or the transaction: no
            // per-root identifier at info or above (future/0189).
            match outcome {
                BindOutcome::Rebound { rebind_count, .. } => tracing::warn!(
                    rebind_count,
                    "app store transaction rebound to a different mesh root"
                ),
                _ => tracing::info!(outcome = label, "subscription bound"),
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
                signed_date_ms,
                row_signed_date_ms,
                "refusing rebind: the artifact is not newer than the binding it would move, \
                 or names an earlier purchase"
            );
            refusal(StatusCode::CONFLICT, "rebind_stale_artifact")
        }
        // 403, this service's "this artifact does not entitle" code (beside
        // `transaction_revoked` and `unknown_product`). Named `rebind_`-first so
        // it can never be confused with `/v1/voucher`'s `subscription_inactive`,
        // which answers a different question.
        Err(BindError::RebindSubscriptionInactive { .. }) => {
            tracing::warn!(
                "refusing rebind: the holding subscription is inactive and the artifact adds no period"
            );
            refusal(StatusCode::FORBIDDEN, "rebind_subscription_inactive")
        }
        // Unreachable: the retry above passes `Confirmed`, which is the only
        // thing this refusal asks for. Reaching it means the store's create
        // precondition changed without this handler learning — a bug, and a
        // loud one, never a silent create.
        Err(BindError::FirstBindNeedsRailConfirmation) => {
            tracing::error!("the store asked for rail confirmation twice; refusing the bind");
            refusal(StatusCode::INTERNAL_SERVER_ERROR, "internal")
        }
        Err(BindError::Store(e)) => {
            tracing::error!(error = %e, "subscription bind failed");
            refusal(StatusCode::INTERNAL_SERVER_ERROR, "internal")
        }
    }
}

/// How long a client should wait before re-presenting after the rail could not
/// be consulted. Bounded and short: the transaction is durable on the phone and
/// Apple re-delivers it anyway, so this is a hint, not a schedule.
const RAIL_RETRY_AFTER_SECS: u64 = 60;

/// Ask the rail whether this subscription is live, before a FIRST binding is
/// created. `Err` carries the response to send.
///
/// Both refusals fail CLOSED, and the asymmetry is the argument: an unreachable
/// rail costs one customer one retry on the rarest call in the system, while
/// admitting the bind writes a row that mints paid vouchers with no server
/// signal that ever corrects it — the dropped `REFUND` is not re-sent.
// `Err(Response)` is the axum early-return idiom: the "error" IS the rendered
// reply, moved once into this function's own caller and never propagated up a
// stack. Boxing a 128-byte `Response` to satisfy `result_large_err` would be
// pure ceremony on the rarest call in the system. `allow`, not `expect`: the
// lint's size threshold only trips on newer toolchains, and an unfulfilled
// `expect` would break the build on the older ones.
#[allow(
    clippy::result_large_err,
    reason = "Err(Response) is the axum early-return idiom; boxing buys nothing"
)]
async fn confirm_with_rail(
    app_store: &AppStoreConfig,
    transaction: &TransactionPayload,
    now: u64,
    now_unix: i64,
) -> Result<(), Response> {
    #[cfg_attr(
        not(feature = "storekit-dev"),
        expect(
            clippy::infallible_destructuring_match,
            reason = "LivenessCheck's second variant is storekit-dev-only, by design"
        )
    )]
    let source = match &app_store.liveness {
        LivenessCheck::Rail(source) => source,
        // Local StoreKit testing is entirely on-device; there is no Apple to
        // ask. Only a `storekit-dev` build can express this.
        #[cfg(feature = "storekit-dev")]
        LivenessCheck::NoRailXcodeOnly => {
            tracing::warn!("storekit-dev build: creating a binding with no rail confirmation");
            return Ok(());
        }
    };

    let reported = match source
        .current_transactions(&transaction.original_transaction_id, now)
        .await
    {
        Ok(reported) => reported,
        Err(e) => {
            // ERROR, not WARN: sustained occurrences mean no new customer can
            // subscribe, which is the failure this posture trades for. It is
            // the event an operator alerts on.
            tracing::error!(
                detail = %e.detail,
                "refusing a first bind: the billing rail could not be consulted"
            );
            return Err(refusal_retry_after(
                StatusCode::SERVICE_UNAVAILABLE,
                "rail_unavailable",
                RAIL_RETRY_AFTER_SECS.min(RETRY_AFTER_MAX_SECS),
            ));
        }
    };

    confirm_live(
        &reported,
        &transaction.original_transaction_id,
        &app_store.policy,
        now_unix,
    )
    .map_err(|not_live: NotLive| {
        tracing::warn!(
            reason = not_live.reason(),
            "refusing a first bind: the rail reports no live subscription"
        );
        // 403, beside `transaction_revoked` — the same "this does not entitle"
        // answer, reached because the RAIL said so rather than the artifact.
        // Which of the six conditions it was stays in the log: the client's
        // remedy is identical for all of them.
        refusal(StatusCode::FORBIDDEN, "subscription_not_live")
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A nonce whose end is further ahead than a lifetime is from a clock that
    /// has been set back since. It is refused without a request in between that
    /// would have dropped it.
    #[test]
    fn a_nonce_from_a_clock_that_was_ahead_is_refused() {
        let store = NonceStore::with_ttl(120);
        for (issued, spent, live) in [
            (1_000, 1_000, true),
            (1_000, 1_119, true),
            (1_000, 1_120, false),
            (1_001, 1_000, false),
            (4_600, 1_000, false),
        ] {
            let nonce = store.issue(issued).expect("room");
            assert_eq!(
                store.consume(&nonce, spent),
                live,
                "issued at {issued}, spent at {spent}"
            );
        }
    }

    /// A request that read its clock just before the generation turned, and came
    /// second, drops no live nonce. A clock set back past the one before does.
    #[test]
    fn a_late_request_does_not_turn_the_generation_back() {
        let store = NonceStore::with_ttl(120);
        let before = store.issue(239).expect("room");
        let after = store.issue(240).expect("room");
        let late = store.issue(239).expect("room");
        assert_eq!(store.held(), 3);
        for nonce in [&before, &after, &late] {
            assert!(store.consume(nonce, 240));
        }
        store.issue(1_200).expect("room");
        store.issue(1_000).expect("room");
        assert_eq!(store.held(), 1, "two generations back starts again");
    }

    fn live_len(store: &NonceStore) -> usize {
        let live = store.live.lock().expect("mutex");
        live.current.len() + live.previous.len()
    }

    /// byzantion/10 audit P10: the map has a hard ceiling, and reaching it
    /// refuses NEW nonces rather than evicting live ones. A caller holding a
    /// nonce has a purchase in flight, and evicting it would strand a
    /// transaction Apple has already taken money for.
    #[test]
    fn a_nonce_flood_is_bounded_and_cannot_evict_a_live_nonce() {
        let store = NonceStore::with_ttl(120);
        let in_flight = store.issue(0).expect("the first nonce is issued");

        let mut refused = 0usize;
        for _ in 0..(NONCE_MAP_MAX_PER_GENERATION + 1_000) {
            if store.issue(0).is_none() {
                refused += 1;
            }
        }
        assert!(
            refused >= 1_000,
            "the ceiling must refuse new nonces, refused {refused}"
        );
        assert_eq!(
            live_len(&store),
            NONCE_MAP_MAX_PER_GENERATION,
            "the generation stops at the ceiling"
        );

        assert!(
            store.consume(&in_flight, 1),
            "a flood must not evict a live nonce"
        );
    }

    /// The ceiling is PER GENERATION, so a burst that fills one cannot deny
    /// the next. Counting both generations instead would hold a whole TTL of
    /// provably-dead entries against every arriving caller — a memory bound
    /// turned into an outage on the one path where money moves.
    #[test]
    fn a_filled_generation_does_not_deny_the_next_one() {
        let store = NonceStore::with_ttl(120);
        for _ in 0..(NONCE_MAP_MAX_PER_GENERATION + 10) {
            let _ = store.issue(0);
        }
        assert!(
            store.issue(120).is_some(),
            "the first caller of the next generation is admitted"
        );
        assert!(store.issue(239).is_some(), "and so is the last");
        // The tight bound, not `2 * MAX`: the first generation is full and the
        // second holds exactly the two issues above. Asserting the loose bound
        // would pass under the summed ceiling this rejects, and under every
        // other reachable shape — i.e. it would assert nothing.
        assert_eq!(live_len(&store), NONCE_MAP_MAX_PER_GENERATION + 2);
    }

    /// Reclaim is generational, not a per-call scan. Crossing ONE boundary
    /// keeps everything, and 99 further calls inside that epoch reclaim
    /// nothing; crossing a SECOND drops the older generation whole.
    ///
    /// The counts discriminate: a sweep running on the t=120 call would also
    /// have dropped generation 1, whose entries expire exactly then.
    #[test]
    fn reclaim_is_generational_not_a_per_call_sweep() {
        let store = NonceStore::with_ttl(60);
        for _ in 0..100 {
            store.issue(0).expect("issued"); // generation 0
        }
        for _ in 0..100 {
            store.issue(60).expect("issued"); // generation 1 — one rotation, not 100
        }
        assert_eq!(live_len(&store), 200, "one boundary keeps both generations");

        store.issue(120).expect("issued"); // generation 2
        assert_eq!(
            live_len(&store),
            101,
            "generation 0 goes as one drop; generation 1 stays, expired entries and all"
        );
    }

    /// The reclaim bounds MEMORY only: a nonce stays spendable across the
    /// rotation that moves it, and its own expiry still decides.
    #[test]
    fn a_nonce_survives_a_rotation_and_expires_exactly() {
        let store = NonceStore::with_ttl(60);
        let nonce = store.issue(30).expect("issued"); // expires at 90, generation 0
        store.issue(61).expect("issued"); // rotates `nonce` into the previous generation
        assert!(
            store.consume(&nonce, 89),
            "still spendable one generation back"
        );
        assert!(!store.consume(&nonce, 89), "single use");

        let store = NonceStore::with_ttl(60);
        let stale = store.issue(30).expect("issued");
        store.issue(61).expect("issued");
        assert!(
            !store.consume(&stale, 90),
            "expiry is exclusive, and the rotation did not widen it"
        );

        assert!(
            !store.consume(&[0u8; 31], 0),
            "a wrong-length nonce is refused"
        );
    }
}
