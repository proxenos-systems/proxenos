// SPDX-License-Identifier: LicenseRef-Proxenos-Commercial
// Copyright 2026 Proxenos Systems PBC

//! The HTTP surface: `/healthz` + `POST /v1/voucher` (byzantion/10.3), plus
//! the App Store rail's `/v1/subscribe*` (byzantion/10.4) when configured.
//!
//! The rail's routes are MOUNTED conditionally rather than refusing when
//! unconfigured, so a deployment without it exposes nothing about it at all.
//! The BASIC relay registration's `/v1/basic/*` ([`crate::basic_routes`]) are
//! mounted the same way, on a configured BASIC issuer key.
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
use crate::appstore::liveness::LivenessCheck;
use crate::basic_routes::BasicRelays;
use crate::in_time::InTime;
use crate::signer::VoucherSigner;
use crate::store::{RedemptionPolicy, RootStatus, SqliteSubscriptionRepo, SubscriptionRepo as _};
use crate::subscribe::NonceStore;

/// Operational voucher validity: 7 days — ADR 0028 decision 7's
/// {7 d voucher / daily seat refresh / 24 h relay slack} triple, well inside
/// mesh-cert's 30-day format ceiling. The CEILING, not the answer: see
/// [`voucher_expiry`].
pub const VOUCHER_VALIDITY_SECS: u64 = 7 * 24 * 3600;

/// How far past a row's period end a voucher may run: 48 hours (N15, the
/// operator's number, ruled 2026-10-15 for release-readiness T8.1).
///
/// The floor is the seat's cadence. A seat refreshes daily, and a refusal
/// (`subscription_inactive`, which is what an un-renewed row answers) waits
/// the full day before asking again. A seat that fetched just before its
/// period ended fetches next about 23 hours after it; under a 24-hour grace
/// one late renewal notice would leave the mesh without a valid voucher until
/// the fetch after that. 48 hours absorbs one such miss.
pub const VOUCHER_PERIOD_GRACE_SECS: u64 = 48 * 3600;

/// A voucher's expiry: [`VOUCHER_VALIDITY_SECS`] from `now`, clamped to the
/// selected row's period end plus [`VOUCHER_PERIOD_GRACE_SECS`] (RT2-03).
///
/// Before the clamp the validity was flat, so a lapse at period end bought up
/// to seven more days of relay, eight with the relay's slack. The clamp bounds
/// what a voucher can outlive its PERIOD by. It does not bound a refund that
/// lands mid-period: the row goes inactive, but a voucher already issued
/// admits new connections to its 7-day ceiling (no relay can revoke a voucher
/// it verified offline), and live ones last a day more on the relay's sweep
/// slack: ~8 days worst case, the residual byzantion/phase-10 decision 7
/// recorded and accepted (`docs/prds/byzantion/phase-10-billing-and-subscription.md`). A row
/// with no period end (an open-ended comp grant) is not clamped. The selected
/// row is active, so its period end is in the future and the result is too.
pub fn voucher_expiry(now: u64, current_period_end: Option<i64>) -> u64 {
    let ceiling = now + VOUCHER_VALIDITY_SECS;
    match current_period_end.and_then(|end| u64::try_from(end).ok()) {
        Some(end) => ceiling.min(end.saturating_add(VOUCHER_PERIOD_GRACE_SECS)),
        None => ceiling,
    }
}

/// The largest `/v1/voucher` body accepted (byzantion/10 audit P11).
///
/// The only legitimate body is one 130-hex-char field —
/// `{"root_pub_sec1":"…"}` is 150 bytes on the wire — so a kilobyte is ample
/// room for whitespace, pretty-printing and an additive field, and is three
/// orders of magnitude tighter than axum's 2 MiB default. The bound belongs
/// here for the same reason it does on the JWS routes: `Json` runs BEFORE the
/// handler, so without it the rate-limit refusal is only reached after the
/// body has already been buffered.
///
/// Deliberately generous rather than tight-fitted: the seat classifies an
/// unrecognized status as a TRANSPORT fault and retries hourly forever
/// (`proxenos-daemon`'s `fetch_once`), so a 413 on a legitimate request would
/// be a silent retry loop rather than a settled answer. Revisit this if
/// `VoucherRequest` ever gains a field.
pub const MAX_VOUCHER_BODY_BYTES: usize = 1024;

/// `POST /v1/voucher` rate-limit shape (H4 tail). `max_per_window == 0`
/// disables the limiter (tests, trusted dev loops).
#[derive(Debug, Clone, Copy)]
pub struct RateLimitConfig {
    /// Admitted requests per source IP per window.
    pub max_per_window: u32,
    /// Window length, seconds (floored to 1).
    pub window_secs: u64,
}

/// Hard ceiling on sources tracked within one window (byzantion/10.4a).
///
/// The map is keyed by a caller-influenced value — a peer address, and an IPv6
/// client holds a whole /64 of them — so without a ceiling it grows for as
/// long as fresh sources keep arriving. The previous shape swept entries from
/// ELAPSED windows, which evicts nothing during a flood inside a single
/// window: exactly when the bound is needed. Beyond this the limiter refuses
/// NEW sources and keeps serving established ones, which is fail-closed and
/// bounds the map at roughly a few MB.
///
/// **What "keeps serving established ones" is worth at THIS endpoint, stated
/// rather than implied** (byzantion/10 audit P8): very little. Seats refresh
/// vouchers DAILY — once per ~24 hourly windows — so an arriving seat is
/// essentially never already in the map, whatever the rollover timing. Under a
/// flood it takes the collateral 429 with everyone else. The clause protects a
/// chatty caller, and at this endpoint the only chatty caller is the flood.
///
/// That is a defence-in-depth gap in an optional abuse bound, not an
/// availability defect, for two reasons worth keeping written down. Reaching
/// the ceiling at all is volumetric: filling 65,536 fresh sources inside one
/// 3600 s window needs >18 new-source req/s sustained, and refilling it after
/// each rollover needs ~1,100/s — ~65k fresh TLS handshakes a minute through
/// the front proxy, a DDoS whose harm exists with or without this map. And the
/// entitlement design already absorbs a long outage: 7-day vouchers, daily
/// refresh, 24 h relay slack, so a seat has days of headroom to land one 200.
///
/// Address aggregation (counting an IPv6 /64 as one source) would divide the
/// key space by a constant but still not bound it, so it is defense in depth
/// on top of this ceiling rather than a substitute for it.
pub(crate) const RATE_MAP_MAX_SOURCES: usize = 65_536;

/// Ceiling on the `Retry-After` a refusal advertises. The honest value is the
/// time to the window boundary, which a long window makes absurd; a client
/// told to wait five minutes retries, gets a cheap second refusal and a
/// smaller hint, and recovers promptly when the window does turn over or the
/// operator raises the limit. Bounded hints beat long sleeps.
pub(crate) const RETRY_AFTER_MAX_SECS: u64 = 300;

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
    /// `(the window these counts belong to, per-source counts)`. Holding the
    /// window ONCE rather than per entry is what makes rollover one fresh
    /// map: in a fixed window every count from an elapsed window is
    /// already dead, so there is nothing to scan and nothing to keep.
    seen: Mutex<(u64, HashMap<IpAddr, u32>)>,
}

/// Whether what is held for `held` is over once a request says it is `now`, both
/// counted in the same steps of time.
///
/// Not when `now` is the step just before: the request read its clock, and
/// another began the next step before it took the lock. A clock set back by less
/// than one step looks the same, and what is held then lasts until the clock has
/// caught up. Any earlier `now` is from a clock that was ahead and has been set
/// right.
pub(crate) fn is_over(held: u64, now: u64) -> bool {
    now > held || now + 1 < held
}

/// What [`RateLimiter::try_admit`] decided.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Admission {
    /// Counted; proceed.
    Admitted,
    /// This source has spent its allowance for the window.
    OverBudget,
    /// A new source, and the map holds [`RATE_MAP_MAX_SOURCES`] already.
    SourcesFull,
}

impl RateLimiter {
    pub(crate) fn new(config: RateLimitConfig) -> Self {
        Self {
            max: config.max_per_window,
            window_secs: config.window_secs.max(1),
            seen: Mutex::new((0, HashMap::new())),
        }
    }

    /// Admit-and-count: `true` = proceed, `false` = 429. Fixed window keyed
    /// by `now / window_secs`.
    ///
    /// A source already being counted is always looked up, so a flood of new
    /// sources cannot evict an established one — it can only be refused
    /// admission itself once [`RATE_MAP_MAX_SOURCES`] is reached.
    pub(crate) fn admit(&self, ip: IpAddr, now_unix: u64) -> bool {
        let admission = self.try_admit(ip, now_unix);
        if admission == Admission::SourcesFull {
            // Visible by design — reaching this means either a flood or a
            // limiter sized for the wrong deployment.
            tracing::warn!(
                sources = RATE_MAP_MAX_SOURCES,
                "rate limiter at source capacity; refusing new sources this window"
            );
        }
        admission == Admission::Admitted
    }

    /// [`RateLimiter::admit`] without its log line, for the BASIC routes: they
    /// write none at any level (ADR 0028 rule 10, [`crate::basic`]).
    pub(crate) fn try_admit(&self, ip: IpAddr, now_unix: u64) -> Admission {
        if self.max == 0 {
            return Admission::Admitted;
        }
        let window = now_unix / self.window_secs;
        let mut guard = self.seen.lock().expect("rate limiter mutex poisoned");
        if is_over(guard.0, window) {
            *guard = (window, HashMap::new());
        }
        let (_, counts) = &mut *guard;
        match counts.get_mut(&ip) {
            Some(count) => {
                if *count >= self.max {
                    return Admission::OverBudget;
                }
                *count += 1;
                Admission::Admitted
            }
            None => {
                if counts.len() >= RATE_MAP_MAX_SOURCES {
                    // Saturated: refuse rather than grow.
                    return Admission::SourcesFull;
                }
                counts.insert(ip, 1);
                Admission::Admitted
            }
        }
    }

    /// Drop the counts of a window that is over ([`is_over`]). A request does it
    /// too; this is for the time in which none comes.
    pub(crate) fn forget_elapsed(&self, now_unix: u64) {
        let window = now_unix / self.window_secs;
        let mut guard = self.seen.lock().expect("rate limiter mutex poisoned");
        if is_over(guard.0, window) {
            *guard = (window, HashMap::new());
        }
    }

    /// Whether [`RateLimiter::try_admit`] would admit `ip` now, counting
    /// nothing.
    pub(crate) fn has_room(&self, ip: IpAddr, now_unix: u64) -> bool {
        if self.max == 0 {
            return true;
        }
        let guard = self.seen.lock().expect("rate limiter mutex poisoned");
        let (tracked_window, counts) = &*guard;
        if is_over(*tracked_window, now_unix / self.window_secs) {
            return true;
        }
        match counts.get(&ip) {
            Some(count) => *count < self.max,
            None => counts.len() < RATE_MAP_MAX_SOURCES,
        }
    }

    #[cfg(test)]
    pub(crate) fn tracked_sources(&self) -> usize {
        self.seen
            .lock()
            .expect("rate limiter mutex poisoned")
            .1
            .len()
    }

    /// Seconds a refused caller should wait, bounded by
    /// [`RETRY_AFTER_MAX_SECS`]. Pure arithmetic — deliberately takes no lock,
    /// so the refusal path adds nothing to contention under the flood that
    /// produced it.
    pub(crate) fn retry_after_secs(&self, now_unix: u64) -> u64 {
        let elapsed = now_unix % self.window_secs;
        let to_boundary = self.window_secs - elapsed;
        to_boundary.clamp(1, RETRY_AFTER_MAX_SECS)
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
    /// How a FIRST binding confirms the subscription is live right now.
    ///
    /// Built from the SAME [`crate::appstore::model::Environment`] as
    /// [`AppStoreConfig::policy`], which is what keeps the host it reaches and
    /// the environment admission enforces from ever diverging — Apple's sandbox
    /// and production are different hosts, and a fixed one would make every
    /// sandbox rehearsal bind fail closed against production.
    pub liveness: LivenessCheck,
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
    /// The BASIC relay registration, when an issuer key is configured for it.
    pub(crate) basic: Option<Arc<BasicRelays>>,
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
            basic: None,
            trust_forwarded_for: false,
        }
    }

    /// Enable the App Store rail, mounting `/v1/subscribe*`.
    pub fn with_app_store(mut self, config: AppStoreConfig) -> Self {
        self.app_store = Some(config);
        self
    }

    /// Enable the BASIC relay registration, mounting `/v1/basic/*`. Shared, so
    /// the clean-up can reach what it keeps in memory.
    pub fn with_basic_relays(mut self, basic: Arc<BasicRelays>) -> Self {
        self.basic = Some(basic);
        self
    }

    /// Trust `X-Forwarded-For` for client-IP attribution.
    ///
    /// Correct behind exactly ONE trusted hop, appending or overwriting alike:
    /// [`client_ip`] reads the RIGHTMOST entry, which is the address that hop
    /// itself observed, and entries to its left are client-supplied and never
    /// read. Off by default — but every supported deployment has a proxy in
    /// front, so leaving it off there attributes every request to the proxy
    /// and collapses the whole fleet into one rate-limit bucket
    /// (byzantion/10.4a; `serve` warns at startup).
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
/// than admitted unlimited (fail closed). A handler that reads content takes it
/// through [`InTime`].
pub fn router(state: AppState) -> Router {
    let app_store_configured = state.app_store.is_some();
    let basic_configured = state.basic.is_some();
    let mut router = Router::new().route("/healthz", get(healthz)).route(
        "/v1/voucher",
        // Per-route, NOT router-wide: a shared layer would silently cap the
        // JWS routes at a kilobyte and refuse every real Apple delivery.
        post(voucher).layer(DefaultBodyLimit::max(MAX_VOUCHER_BODY_BYTES)),
    );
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
    if basic_configured {
        router = router.merge(crate::basic_routes::routes());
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
///
/// "Rightmost" is computed over ALL field lines — the rightmost entry of the
/// LAST one, not of the first. RFC 9110 §5.3 makes repeated field lines
/// equivalent to one comma-joined line, and a hop that appends its value as a
/// SECOND line (HAProxy's `option forwardfor` does exactly this) would otherwise
/// leave the CLIENT's own line the one read: a fresh rate-limit bucket per
/// request, i.e. no limit at all. So the `get_all(…).next_back()` is
/// load-bearing and not a verbose `get`.
pub(crate) fn client_ip(
    state: &AppState,
    peer: SocketAddr,
    headers: &axum::http::HeaderMap,
) -> IpAddr {
    if state.trust_forwarded_for
        && let Some(value) = headers.get_all("x-forwarded-for").iter().next_back()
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

/// A refusal carrying `Retry-After` (byzantion/10.4a). Only the rate-limit
/// arms use it: every other refusal is a decision about the request itself,
/// where retrying later changes nothing.
pub(crate) fn refusal_retry_after(
    status: StatusCode,
    error: &'static str,
    retry_after_secs: u64,
) -> Response {
    (
        status,
        [(
            axum::http::header::RETRY_AFTER,
            retry_after_secs.to_string(),
        )],
        Json(ErrorResponse { error }),
    )
        .into_response()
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
    InTime(Json(request)): InTime<Json<VoucherRequest>>,
) -> Response {
    let now = now_unix();
    // Attribute to the real client, not the socket peer: the documented
    // deployment puts a reverse proxy in front, where every seat's fetch
    // arrives from the proxy's address and a peer-keyed bucket would collapse
    // the whole fleet into one allowance. The sibling routes have always used
    // this helper; the voucher route is the one that did not.
    let ip = client_ip(&state, peer, &headers);
    if !state.rate.admit(ip, now) {
        return refusal_retry_after(
            StatusCode::TOO_MANY_REQUESTS,
            "rate_limited",
            state.rate.retry_after_secs(now),
        );
    }

    // 65 bytes is the load-bearing gate (a 33-byte compressed key parses as a
    // point but hashes to a DIFFERENT root_pub_hash — mesh-cert's rule);
    // point validity is re-checked by the mint path.
    let root_pub_sec1 = match hex::decode(&request.root_pub_sec1).ok() {
        Some(bytes) if bytes.len() == 65 => bytes,
        _ => return refusal(StatusCode::BAD_REQUEST, "malformed_root_key"),
    };
    let hash_hex = crate::encode_hex(&proxenos_mesh_cert::root_pub_hash(&root_pub_sec1));

    let now_i64 = i64::try_from(now).expect("unix time fits i64 until 2262");
    // The deployment's Apple environment is enforced at REDEMPTION, not only at
    // admission (`AppStorePolicy::admits`). A store file outlives a deployment's
    // configuration — which is why migration 0002 records the environment PER
    // ROW — and sandbox purchases are free and renew every ~5 minutes, so a
    // sandbox->production flip on an un-wiped volume would otherwise mint full
    // paid-tier vouchers from rows Apple never charged for. Comp rows are exempt
    // by construction; a deployment with no rail configured redeems only those.
    let policy = RedemptionPolicy {
        app_store_environment: state.app_store.as_ref().map(|c| c.policy.environment),
    };
    // This route serves PREMIUM vouchers only. A root whose rows buy another tier,
    // or none (RT2-03's table), is answered as unknown here.
    let tier = proxenos_mesh_cert::VOUCHER_TIER_PREMIUM;
    let status = match state
        .repo
        .root_status(&hash_hex, tier, now_i64, policy)
        .await
    {
        Ok(status) => status,
        Err(e) => {
            tracing::error!(error = %e, "subscription lookup failed");
            return refusal(StatusCode::INTERNAL_SERVER_ERROR, "internal");
        }
    };

    match status {
        RootStatus::Unknown { unredeemable } => {
            warn_unredeemable(unredeemable);
            refusal(StatusCode::NOT_FOUND, "unknown_root")
        }
        RootStatus::Inactive { unredeemable } => {
            warn_unredeemable(unredeemable);
            refusal(StatusCode::FORBIDDEN, "subscription_inactive")
        }
        RootStatus::Active(row) => {
            // The mint never sees which rail paid — a comp voucher is
            // byte-indistinguishable from an app_store one by construction
            // (the signer surface takes no rail input). The row was selected
            // FOR `tier` (it passed the table), so the tier and the expiry
            // both come from that one row.
            let minted = state.signer.mint(
                &root_pub_sec1,
                tier,
                now,
                voucher_expiry(now, row.current_period_end),
            );
            match minted {
                Ok(voucher) => {
                    tracing::info!("voucher minted");
                    let token = proxenos_mesh_cert::encode_token(&voucher);
                    (StatusCode::OK, Json(VoucherResponse { token })).into_response()
                }
                Err(e) => {
                    // Mint refusals on an ACTIVE row mean issuer-side breakage
                    // (bad stored state, a non-point key someone comp'd) —
                    // internal, never a caller-shaped refusal.
                    tracing::error!(reason = e.reason(), "voucher mint failed");
                    refusal(StatusCode::INTERNAL_SERVER_ERROR, "internal")
                }
            }
        }
    }
}

/// The operator's one signal for a paying customer whose plan the redemption
/// table does not list, on either refusal. Counts nothing, names nothing
/// (future/0189); one line per request, bounded like every line on this route
/// by the per-source rate limiter.
fn warn_unredeemable(unredeemable: bool) {
    if unredeemable {
        tracing::warn!("an active row's plan buys no voucher tier (RT2-03's table)");
    }
}

#[cfg(test)]
mod tests {
    use std::net::Ipv6Addr;

    use super::*;

    fn limiter(max: u32, window_secs: u64) -> RateLimiter {
        RateLimiter::new(RateLimitConfig {
            max_per_window: max,
            window_secs,
        })
    }

    /// byzantion/10.4a: the source map has a hard ceiling, and reaching it
    /// refuses NEW sources rather than evicting established ones. The prior
    /// shape swept only elapsed windows, so a flood inside one window grew the
    /// map without bound — the case the sweep was supposed to cover.
    #[test]
    fn a_source_flood_is_bounded_and_cannot_evict_an_established_source() {
        let limiter = limiter(5, 3600);
        let established = IpAddr::V6(Ipv6Addr::from(1u128));
        assert!(limiter.admit(established, 0), "first request admitted");

        // Distinct sources well past the ceiling — an IPv6 client's /64.
        let mut refused = 0u32;
        for i in 0..(RATE_MAP_MAX_SOURCES as u128 + 1_000) {
            // Offset past the established key so it is never re-counted.
            if !limiter.admit(IpAddr::V6(Ipv6Addr::from(i + 2)), 0) {
                refused += 1;
            }
        }
        assert!(refused >= 1_000, "the ceiling must refuse new sources");

        let tracked = limiter.seen.lock().expect("mutex").1.len();
        assert!(
            tracked <= RATE_MAP_MAX_SOURCES,
            "map must stay bounded, tracked {tracked}"
        );

        // The established source keeps its own budget (it used 1 of 5).
        assert!(
            limiter.admit(established, 0),
            "a flood must not evict an established source"
        );

        // …and the honest limit on that, pinned rather than left implied
        // (byzantion/10 audit P8). "Established" is a WITHIN-window property,
        // and this endpoint's real clients refresh daily — a whole generation
        // of windows apart. Across a rollover the established source is an
        // ordinary new arrival again, so a flood that fills the fresh window
        // refuses it exactly like any other. Nothing here changed to make this
        // pass; it states what [`RATE_MAP_MAX_SOURCES`] now documents.
        let next_window = 3_600;
        for i in 0..(RATE_MAP_MAX_SOURCES as u128) {
            let _ = limiter.admit(IpAddr::V6(Ipv6Addr::from(i + 2)), next_window);
        }
        assert!(
            !limiter.admit(established, next_window),
            "a daily-refresh client is never established when it arrives"
        );
    }

    /// Rollover drops the whole generation: in a fixed window every count from
    /// an elapsed window is already dead, so memory returns without a scan.
    #[test]
    fn a_window_rollover_clears_the_generation() {
        let limiter = limiter(1, 60);
        let ip = IpAddr::V6(Ipv6Addr::from(7u128));
        assert!(limiter.admit(ip, 0));
        assert!(!limiter.admit(ip, 30), "same window, over budget");
        assert!(limiter.admit(ip, 60), "next window, fresh budget");
        assert_eq!(
            limiter.seen.lock().expect("mutex").1.len(),
            1,
            "the elapsed generation is gone, not accumulated"
        );
    }

    /// A request that read its clock just before the window turned, and came
    /// second, takes no count of the new window back. A clock set back past the
    /// window before starts again.
    #[test]
    fn a_late_request_does_not_turn_the_window_back() {
        let limiter = limiter(1, 60);
        let [a, b] = [1u128, 2].map(|n| IpAddr::V6(Ipv6Addr::from(n)));
        assert!(limiter.admit(a, 600));
        assert!(!limiter.has_room(a, 599), "the look agrees with the count");
        assert!(limiter.admit(b, 599), "late, and counted in the new window");
        assert!(!limiter.admit(a, 600), "its count is still there");
        assert!(!limiter.admit(b, 600));
        assert!(limiter.has_room(a, 539));
        assert!(limiter.admit(a, 539), "two windows back starts again");
    }

    /// The advertised wait is the time to the boundary, capped — never a
    /// whole long window.
    #[test]
    fn the_retry_after_hint_is_bounded_at_both_ends() {
        // Short window: the true time to the boundary, and never zero.
        let short = limiter(1, 60);
        assert_eq!(short.retry_after_secs(0), 60);
        assert_eq!(short.retry_after_secs(59), 1);

        // Long window: capped, not the 24 h the boundary would imply.
        let long = limiter(1, 86_400);
        assert_eq!(long.retry_after_secs(0), RETRY_AFTER_MAX_SECS);
    }
}
