// SPDX-License-Identifier: LicenseRef-Proxenos-Commercial
// Copyright 2026 Proxenos Systems PBC

//! `/v1/basic/*`: a mesh registers for the free relays, renews, deletes its
//! registration, and fetches its BASIC vouchers (release-readiness T8.5,
//! ADR 0028 rules 1, 4, 6 and 10). Mounted only when a BASIC issuer key is
//! configured.
//!
//! The three actions carry the root's own proof ([`crate::pop`]). Each clears,
//! in this order: the body cap and the body's 30 seconds ([`InTime`]), the
//! per-network limit, the decode, a live nonce (spent here, whatever follows),
//! the proof for THIS route's action, then one at a time the store. So a limited
//! caller costs no work on the store, and no signature is checked without a
//! nonce that this service issued.
//!
//! A voucher fetch carries no proof, as on `/v1/voucher`: the full root key is
//! what it takes, so whoever holds that key can learn whether the mesh is
//! registered (ADR 0028 rule 12).
//!
//! **This code logs no line, at any level** ([`crate::basic`] says why).

use std::net::SocketAddr;
use std::sync::Arc;
use std::time::Duration;

use axum::body::Bytes;
use axum::extract::rejection::BytesRejection;
use axum::extract::{ConnectInfo, DefaultBodyLimit, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::post;
use axum::{Json, Router};
use proxenos_mesh_cert::RelayRegistrationAction;
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use tokio::sync::{Mutex, MutexGuard};

use crate::basic::{BasicLimiter, NONCE_TTL_SECS};
use crate::basic_store::BasicRegister;
use crate::basic_totals::DailyTotals;
use crate::in_time::InTime;
use crate::routes::{AppState, VOUCHER_VALIDITY_SECS, client_ip, refusal, refusal_retry_after};
use crate::signer::VoucherSigner;
use crate::store::{RedemptionPolicy, SqliteSubscriptionRepo, StoreError};
use crate::subscribe::NonceStore;

/// The largest body accepted here. An action is a root key, a nonce and a
/// signature, about 380 bytes on the wire.
pub const MAX_BODY_BYTES: usize = 1024;

/// How long an action waits for the one before it, and any request here for a
/// connection.
const TURN_WAIT: Duration = Duration::from_secs(5);

/// How many database connections these routes have. They are their own, so
/// whatever happens here leaves the paid routes theirs. More than one, so that
/// voucher fetches go on beside an action.
const CONNECTIONS: u32 = 4;

/// What the BASIC routes need beside [`AppState`]: the issuer key, connections
/// to the store, and all they keep in memory. None of it is shared with the paid
/// routes.
pub struct BasicRelays {
    signer: Arc<dyn VoucherSigner>,
    repo: SqliteSubscriptionRepo,
    limiter: BasicLimiter,
    nonces: NonceStore,
    /// One action at a time, taken before a database connection is: however
    /// many arrive, they hold one of [`CONNECTIONS`] and leave the others to the
    /// voucher fetches. Not so when callers hang up while the database is locked:
    /// the turn passes on at once, but a connection comes back only when its
    /// statement ends, after the busy timeout at the latest.
    turn: Mutex<()>,
    totals: DailyTotals,
}

impl BasicRelays {
    /// `signer` holds the BASIC issuer key, never the paid one (rule 13). `repo`
    /// is the service's store, of which this takes connections of its own.
    pub fn new(signer: Arc<dyn VoucherSigner>, repo: &SqliteSubscriptionRepo) -> Self {
        Self {
            signer,
            repo: repo.on_its_own_connections(CONNECTIONS, TURN_WAIT),
            limiter: BasicLimiter::new(),
            nonces: NonceStore::with_ttl(NONCE_TTL_SECS),
            turn: Mutex::new(()),
            totals: DailyTotals::new(crate::routes::now_unix()),
        }
    }

    /// Drop the address counts and nonces that have run out.
    pub(crate) fn forget_elapsed(&self, now_unix: u64) {
        self.limiter.forget_elapsed(now_unix);
        self.nonces.forget_elapsed(now_unix);
    }

    /// The last finished day's totals as of `now_unix`, in Prometheus' text form.
    pub fn daily_totals(&self, now_unix: u64) -> String {
        self.totals.render(now_unix)
    }

    /// A fault in here. The caller learns no more, and no line is logged: the
    /// daily total is what shows it.
    fn internal(&self, now: u64) -> Refusal {
        self.totals.count_failure(now);
        refuse(StatusCode::INTERNAL_SERVER_ERROR, "internal")
    }

    /// What the caller is told when the store gave `error`: `busy` when no
    /// connection came free, which is load and no fault.
    fn store_failed(&self, error: &StoreError, now: u64) -> Refusal {
        match error {
            StoreError::Db(sqlx::Error::PoolTimedOut) => busy(),
            _ => self.internal(now),
        }
    }

    /// The guard is the turn: dropping it, a dropped request included, passes
    /// it on.
    async fn take_turn(&self) -> Result<MutexGuard<'_, ()>, Refusal> {
        tokio::time::timeout(TURN_WAIT, self.turn.lock())
            .await
            .map_err(|_| busy())
    }
}

/// Too many callers at once.
fn busy() -> Refusal {
    refuse(StatusCode::SERVICE_UNAVAILABLE, "busy").after(TURN_WAIT.as_secs())
}

/// A refusal on its way to the caller.
#[derive(Debug)]
struct Refusal {
    status: StatusCode,
    error: &'static str,
    retry_after_secs: Option<u64>,
}

fn refuse(status: StatusCode, error: &'static str) -> Refusal {
    Refusal {
        status,
        error,
        retry_after_secs: None,
    }
}

impl Refusal {
    fn after(self, secs: u64) -> Self {
        Self {
            retry_after_secs: Some(secs),
            ..self
        }
    }
}

impl IntoResponse for Refusal {
    fn into_response(self) -> Response {
        match self.retry_after_secs {
            Some(secs) => refusal_retry_after(self.status, self.error, secs),
            None => refusal(self.status, self.error),
        }
    }
}

/// The five routes.
pub(crate) fn routes() -> Router<Arc<AppState>> {
    Router::new()
        .route("/v1/basic/nonce", post(nonce))
        .route("/v1/basic/register", post(register))
        .route("/v1/basic/renew", post(renew))
        .route("/v1/basic/delete", post(delete))
        .route("/v1/basic/voucher", post(voucher))
        .layer(DefaultBodyLimit::max(MAX_BODY_BYTES))
}

/// The body of `register`, `renew` and `delete`.
#[derive(Deserialize)]
struct ActionRequest {
    /// 130 hex chars: the FULL 65-byte uncompressed SEC1 mesh root key.
    root_pub_sec1: String,
    /// 64 hex chars: the nonce `/v1/basic/nonce` issued.
    nonce: String,
    /// 128 hex chars: the root's 64-byte `r||s` over this route's action.
    pop_sig: String,
}

#[derive(Deserialize)]
struct VoucherRequest {
    /// 130 hex chars: the FULL 65-byte uncompressed SEC1 mesh root key.
    root_pub_sec1: String,
}

#[derive(Serialize)]
struct NonceResponse {
    /// 64 hex chars, sent back verbatim in the action.
    nonce: String,
    /// Unix seconds.
    expires_at: u64,
}

#[derive(Serialize)]
struct ActionResponse {
    /// `registered` | `already_paid` | `renewed` | `deleted`.
    outcome: &'static str,
    /// The registration's end in unix seconds, exclusive, when there is one.
    #[serde(skip_serializing_if = "Option::is_none")]
    expires_at: Option<i64>,
}

#[derive(Serialize)]
struct VoucherResponse {
    /// The base64url voucher token (mesh-cert `encode_token`).
    token: String,
}

fn done(outcome: &'static str, expires_at: Option<i64>) -> Response {
    let answer = ActionResponse {
        outcome,
        expires_at,
    };
    (StatusCode::OK, Json(answer)).into_response()
}

/// Mounted only when configured, so no request gets here; refusing beats
/// unwrapping.
fn configured(state: &AppState) -> Result<&BasicRelays, Refusal> {
    state
        .basic
        .as_deref()
        .ok_or_else(|| refuse(StatusCode::NOT_FOUND, "basic_relays_not_configured"))
}

fn limited(basic: &BasicRelays, now: u64) -> Refusal {
    refuse(StatusCode::TOO_MANY_REQUESTS, "rate_limited").after(basic.limiter.retry_after_secs(now))
}

/// The handlers take the body as bytes, so that the limit stands before the
/// decode; the cap is the router's.
fn within_cap(body: Result<Bytes, BytesRejection>) -> Result<Bytes, Refusal> {
    body.map_err(|rejection| refuse(rejection.status(), "unreadable_body"))
}

fn decode<T: DeserializeOwned>(body: &Bytes) -> Result<T, Refusal> {
    serde_json::from_slice(body).map_err(|_| refuse(StatusCode::BAD_REQUEST, "malformed_request"))
}

/// 65 bytes, for the reason on `/v1/voucher`: a compressed key is a valid point
/// that hashes to another root.
fn decode_root(hex: &str) -> Result<Vec<u8>, Refusal> {
    hex::decode(hex)
        .ok()
        .filter(|root| root.len() == 65)
        .ok_or_else(|| refuse(StatusCode::BAD_REQUEST, "malformed_root_key"))
}

fn hash_of(root_pub_sec1: &[u8]) -> String {
    crate::encode_hex(&proxenos_mesh_cert::root_pub_hash(root_pub_sec1))
}

fn signed(unix: u64) -> i64 {
    i64::try_from(unix).expect("unix time fits i64 until 2262")
}

/// Everything before the store, for the action of the route being served.
/// Returns the hash of the root that proved it.
fn prove(
    basic: &BasicRelays,
    action: RelayRegistrationAction,
    ip: std::net::IpAddr,
    body: Result<Bytes, BytesRejection>,
    now: u64,
) -> Result<String, Refusal> {
    let body = within_cap(body)?;
    if !basic.limiter.admit_action(ip, now) {
        return Err(limited(basic, now));
    }
    let request: ActionRequest = decode(&body)?;
    let root_pub_sec1 = decode_root(&request.root_pub_sec1)?;
    let (Some(nonce), Some(pop_sig)) = (
        hex::decode(&request.nonce).ok(),
        hex::decode(&request.pop_sig).ok(),
    ) else {
        return Err(refuse(StatusCode::BAD_REQUEST, "malformed_request"));
    };
    if !basic.nonces.consume(&nonce, now) {
        return Err(refuse(StatusCode::UNAUTHORIZED, "bad_nonce"));
    }
    crate::pop::verify_relay_registration(action, &nonce, &root_pub_sec1, &pop_sig)
        .map_err(|e| refuse(StatusCode::UNAUTHORIZED, e.reason()))?;
    Ok(hash_of(&root_pub_sec1))
}

/// `POST /v1/basic/nonce`: no body is read.
async fn nonce(
    State(state): State<Arc<AppState>>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
) -> Result<Response, Refusal> {
    let basic = configured(&state)?;
    let now = crate::routes::now_unix();
    if !basic
        .limiter
        .admit_action(client_ip(&state, peer, &headers), now)
    {
        return Err(limited(basic, now));
    }
    let nonce = basic.nonces.issue_silently(now).ok_or_else(|| {
        refuse(StatusCode::SERVICE_UNAVAILABLE, "nonce_capacity").after(NONCE_TTL_SECS)
    })?;
    let answer = NonceResponse {
        nonce: crate::encode_hex(&nonce),
        expires_at: now + NONCE_TTL_SECS,
    };
    Ok((StatusCode::OK, Json(answer)).into_response())
}

/// `POST /v1/basic/register`: register the root, or extend what it holds.
async fn register(
    State(state): State<Arc<AppState>>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    InTime(body): InTime<Result<Bytes, BytesRejection>>,
) -> Result<Response, Refusal> {
    let basic = configured(&state)?;
    let now = crate::routes::now_unix();
    let ip = client_ip(&state, peer, &headers);
    let root = prove(basic, RelayRegistrationAction::Register, ip, body, now)?;
    // As `/v1/voucher` redeems, so that "already paid" and a paid voucher
    // always agree.
    let policy = RedemptionPolicy {
        app_store_environment: state.app_store.as_ref().map(|c| c.policy.environment),
    };
    let _turn = basic.take_turn().await?;
    match basic.repo.register_basic(&root, policy, signed(now)).await {
        Ok(BasicRegister::Registered { expires_at, new }) => {
            if new {
                basic.totals.count_registration(now);
            }
            Ok(done("registered", Some(expires_at)))
        }
        Ok(BasicRegister::AlreadyPaid) => Ok(done("already_paid", None)),
        // No `Retry-After`: room comes with other registrations' ends or with
        // an update, and no wait can be named for either.
        Ok(BasicRegister::Full) => {
            basic.totals.count_failure(now);
            Err(refuse(
                StatusCode::SERVICE_UNAVAILABLE,
                "registrations_full",
            ))
        }
        Err(error) => Err(basic.store_failed(&error, now)),
    }
}

/// `POST /v1/basic/renew`: extend a live registration. A root that never had
/// one and one whose registration has expired get the same answer.
async fn renew(
    State(state): State<Arc<AppState>>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    InTime(body): InTime<Result<Bytes, BytesRejection>>,
) -> Result<Response, Refusal> {
    let basic = configured(&state)?;
    let now = crate::routes::now_unix();
    let ip = client_ip(&state, peer, &headers);
    let root = prove(basic, RelayRegistrationAction::Renew, ip, body, now)?;
    let _turn = basic.take_turn().await?;
    match basic.repo.renew_basic(&root, signed(now)).await {
        Ok(Some(expires_at)) => Ok(done("renewed", Some(expires_at))),
        Ok(None) => Err(refuse(StatusCode::NOT_FOUND, "not_registered")),
        Err(error) => Err(basic.store_failed(&error, now)),
    }
}

/// `POST /v1/basic/delete`: the same answer whether or not there was one.
async fn delete(
    State(state): State<Arc<AppState>>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    InTime(body): InTime<Result<Bytes, BytesRejection>>,
) -> Result<Response, Refusal> {
    let basic = configured(&state)?;
    let now = crate::routes::now_unix();
    let ip = client_ip(&state, peer, &headers);
    let root = prove(basic, RelayRegistrationAction::Delete, ip, body, now)?;
    let _turn = basic.take_turn().await?;
    match basic.repo.delete_basic(&root).await {
        Ok(()) => Ok(done("deleted", None)),
        Err(error) => Err(basic.store_failed(&error, now)),
    }
}

/// `POST /v1/basic/voucher`: a BASIC voucher for a live registration, valid as
/// long as a paid one and never past the registration's end. There is no grace
/// as on `/v1/voucher`: that one covers Apple's late notices.
async fn voucher(
    State(state): State<Arc<AppState>>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    InTime(body): InTime<Result<Bytes, BytesRejection>>,
) -> Result<Response, Refusal> {
    let basic = configured(&state)?;
    let now = crate::routes::now_unix();
    let body = within_cap(body)?;
    if !basic
        .limiter
        .admit_voucher(client_ip(&state, peer, &headers), now)
    {
        return Err(limited(basic, now));
    }
    let request: VoucherRequest = decode(&body)?;
    let root_pub_sec1 = decode_root(&request.root_pub_sec1)?;
    let end = basic
        .repo
        .basic_registration(&hash_of(&root_pub_sec1))
        .await
        .map_err(|error| basic.store_failed(&error, now))?
        .and_then(|end| u64::try_from(end).ok())
        .filter(|end| *end > now)
        .ok_or_else(|| refuse(StatusCode::NOT_FOUND, "unknown_root"))?;
    let voucher = basic
        .signer
        .mint(
            &root_pub_sec1,
            proxenos_mesh_cert::VOUCHER_TIER_BASIC,
            now,
            end.min(now + VOUCHER_VALIDITY_SECS),
        )
        .map_err(|_| basic.internal(now))?;
    let token = proxenos_mesh_cert::encode_token(&voucher);
    Ok((StatusCode::OK, Json(VoucherResponse { token })).into_response())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::signer::SoftwareVoucherSigner;
    use crate::store::SqliteSubscriptionRepo;

    fn signer() -> Arc<dyn VoucherSigner> {
        let key = proxenos_mesh_cert::VoucherIssuerKey::from_seed(&[0x42; 32]).unwrap();
        Arc::new(SoftwareVoucherSigner::new(key))
    }

    async fn relays() -> (tempfile::TempDir, BasicRelays) {
        let (dir, repo) = repo().await;
        let relays = BasicRelays::new(signer(), &repo);
        (dir, relays)
    }

    /// Paused time: the wait is passed by the clock, not by waiting.
    #[tokio::test]
    async fn a_second_action_waits_its_turn_then_is_refused() {
        let (_dir, basic) = relays().await;
        tokio::time::pause();
        let first = basic.take_turn().await.expect("the turn is free");
        let refused = basic.take_turn().await.expect_err("it is taken");
        assert_eq!((refused.error, refused.retry_after_secs), ("busy", Some(5)));
        drop(first);
        assert!(basic.take_turn().await.is_ok(), "and is passed on");
    }

    #[tokio::test]
    async fn a_dropped_request_passes_its_turn_on() {
        let (_dir, basic) = relays().await;
        let basic = Arc::new(basic);
        let (holding, held) = tokio::sync::oneshot::channel();
        let request = tokio::spawn({
            let basic = basic.clone();
            async move {
                let _turn = basic.take_turn().await.expect("free");
                holding.send(()).expect("the test listens");
                std::future::pending::<()>().await;
            }
        });
        held.await.expect("it holds the turn");
        assert!(basic.turn.try_lock().is_err());
        request.abort();
        assert!(request.await.expect_err("aborted").is_cancelled());
        assert!(basic.turn.try_lock().is_ok());
    }

    #[tokio::test]
    async fn nonces_are_dropped_without_a_request() {
        let (_dir, basic) = relays().await;
        basic.nonces.issue_silently(0).expect("room");
        basic.forget_elapsed(NONCE_TTL_SECS);
        assert_eq!(basic.nonces.held(), 1, "it was live a moment ago");
        basic.forget_elapsed(2 * NONCE_TTL_SECS);
        assert_eq!(basic.nonces.held(), 0);

        // Issued by a clock that was far ahead and has been set right.
        basic
            .nonces
            .issue_silently(9 * NONCE_TTL_SECS)
            .expect("room");
        basic.forget_elapsed(3 * NONCE_TTL_SECS);
        assert_eq!(basic.nonces.held(), 0);
    }

    /// The clean-up read the time, and a request then began the next generation.
    #[tokio::test]
    async fn a_late_clean_up_drops_no_live_nonce() {
        let (_dir, basic) = relays().await;
        let nonce = basic.nonces.issue_silently(NONCE_TTL_SECS).expect("room");
        basic.forget_elapsed(NONCE_TTL_SECS - 1);
        assert!(basic.nonces.consume(&nonce, NONCE_TTL_SECS));
    }

    /// An action that its root has signed, over a nonce of `basic`.
    fn signed_action(
        basic: &BasicRelays,
        path: &str,
        action: RelayRegistrationAction,
    ) -> axum::http::Request<axum::body::Body> {
        use p256::ecdsa::signature::Signer as _;

        let key = p256::ecdsa::SigningKey::from_slice(&[0x21; 32]).unwrap();
        let root = key.verifying_key().to_sec1_bytes().to_vec();
        let nonce = basic
            .nonces
            .issue_silently(crate::routes::now_unix())
            .unwrap();
        let message =
            proxenos_mesh_cert::relay_registration_signing_bytes(action, &nonce, &root).unwrap();
        let signature: p256::ecdsa::Signature = key.sign(&message);
        request(
            path,
            serde_json::json!({
                "root_pub_sec1": crate::encode_hex(&root),
                "nonce": crate::encode_hex(&nonce),
                "pop_sig": crate::encode_hex(&signature.to_bytes()),
            }),
        )
    }

    fn request(path: &str, body: serde_json::Value) -> axum::http::Request<axum::body::Body> {
        axum::http::Request::post(path)
            .header("content-type", "application/json")
            .extension(ConnectInfo(SocketAddr::from(([192, 0, 2, 1], 40_000))))
            .body(axum::body::Body::from(body.to_string()))
            .unwrap()
    }

    /// The answer's status and its `error`, empty when it has none.
    async fn ask(
        router: &Router,
        request: axum::http::Request<axum::body::Body>,
    ) -> (StatusCode, String) {
        use tower::ServiceExt as _;

        let answer = router.clone().oneshot(request).await.unwrap();
        let status = answer.status();
        let body = axum::body::to_bytes(answer.into_body(), 4096)
            .await
            .unwrap();
        let body: serde_json::Value = serde_json::from_slice(&body).unwrap();
        let error = body["error"].as_str().unwrap_or_default().to_owned();
        (status, error)
    }

    const ACTIONS: [(&str, RelayRegistrationAction); 3] = [
        ("/v1/basic/register", RelayRegistrationAction::Register),
        ("/v1/basic/renew", RelayRegistrationAction::Renew),
        ("/v1/basic/delete", RelayRegistrationAction::Delete),
    ];

    fn unlimited(repo: SqliteSubscriptionRepo, basic: &Arc<BasicRelays>) -> Router {
        let rate = crate::routes::RateLimitConfig {
            max_per_window: 0,
            window_secs: 3_600,
        };
        crate::routes::router(
            AppState::new(repo, basic.signer.clone(), rate).with_basic_relays(basic.clone()),
        )
    }

    /// With every connection of these routes in use, each of them says `busy`,
    /// which is no fault and in no total, and the paid routes go on.
    #[tokio::test]
    async fn without_a_free_connection_these_routes_are_busy_and_the_paid_ones_are_not() {
        let (_dir, repo) = repo().await;
        let basic = Arc::new(BasicRelays::new(signer(), &repo));
        let router = unlimited(repo.clone(), &basic);
        let key = p256::ecdsa::SigningKey::from_slice(&[0x31; 32]).unwrap();
        let paying = key.verifying_key().to_sec1_bytes().to_vec();
        let now = signed(crate::routes::now_unix());
        let comp = repo.insert_comp(&hash_of(&paying), None, now).await;
        comp.expect("a paid row");
        let fetch = serde_json::json!({ "root_pub_sec1": crate::encode_hex(&paying) });

        let mut in_use = Vec::new();
        for _ in 0..CONNECTIONS {
            in_use.push(basic.repo.pool().acquire().await.expect("a connection"));
        }
        tokio::time::pause();
        let busy = (StatusCode::SERVICE_UNAVAILABLE, "busy".to_owned());
        for (path, action) in ACTIONS {
            let answer = ask(&router, signed_action(&basic, path, action)).await;
            assert_eq!(answer, busy, "{path}");
        }
        let voucher = request("/v1/basic/voucher", fetch.clone());
        assert_eq!(ask(&router, voucher).await, busy);
        tokio::time::resume();

        let paid = ask(&router, request("/v1/voucher", fetch)).await;
        assert_eq!(paid.0, StatusCode::OK, "{paid:?}");
        let tomorrow = basic.daily_totals(crate::routes::now_unix() + 86_400);
        assert!(
            tomorrow.contains("\nproxenos_basic_failures_last_day 0\n"),
            "{tomorrow}"
        );
    }

    async fn repo() -> (tempfile::TempDir, SqliteSubscriptionRepo) {
        let dir = tempfile::TempDir::new().unwrap();
        let pool = crate::store::open(&dir.path().join("test.db"))
            .await
            .unwrap();
        (dir, SqliteSubscriptionRepo::new(pool))
    }

    /// Whoever holds the turn, no action gets to the store: they reach it one at
    /// a time and so hold one connection. Nor does the refusal reach a log (ADR
    /// 0028 rule 10): `tests/basic_no_log.rs` cannot make a route wait. The first
    /// round is on the real clock: on a paused one the wait for a connection ends
    /// at once too, and its answer is the same.
    #[tokio::test]
    async fn every_action_waits_for_the_turn() {
        let (dir, repo) = repo().await;
        let basic = Arc::new(BasicRelays::new(signer(), &repo));
        let router = unlimited(repo, &basic);
        drop(basic.repo.pool().acquire().await.expect("a connection"));
        let log = dir.path().join("log");
        let _logging = tracing::subscriber::set_default(
            tracing_subscriber::fmt()
                .with_max_level(tracing::Level::TRACE)
                .with_writer(std::fs::File::create(&log).unwrap())
                .finish(),
        );
        tracing::trace!("instrument");
        let logged = || std::fs::read_to_string(&log).unwrap().lines().count();
        assert_eq!(logged(), 1);
        let _turn = basic.take_turn().await.expect("free");
        for (path, action) in ACTIONS {
            let asked = ask(&router, signed_action(&basic, path, action));
            let answer = tokio::time::timeout(Duration::from_millis(250), asked).await;
            assert!(answer.is_err(), "{path} did not wait: {answer:?}");
        }
        tokio::time::pause();
        for (path, action) in ACTIONS {
            let answer = ask(&router, signed_action(&basic, path, action)).await;
            let busy = (StatusCode::SERVICE_UNAVAILABLE, "busy".to_owned());
            assert_eq!(answer, busy, "{path}");
        }
        assert_eq!(logged(), 1, "a refusal logged a line");
    }

    /// The cheap checks come before the turn (future/0190 §11): whoever holds it,
    /// a bad proof and a caller over the limit are refused without a wait. On the
    /// paused clock a route that waited would answer `busy` five seconds later.
    #[tokio::test]
    async fn a_held_turn_delays_no_refusal() {
        let (_dir, repo) = repo().await;
        let basic = Arc::new(BasicRelays::new(signer(), &repo));
        let router = unlimited(repo, &basic);
        let _turn = basic.take_turn().await.expect("free");
        tokio::time::pause();
        let started = tokio::time::Instant::now();

        for (n, (path, _)) in ACTIONS.into_iter().enumerate() {
            let (_, another) = ACTIONS[(n + 1) % ACTIONS.len()];
            let answer = ask(&router, signed_action(&basic, path, another)).await;
            let bad_proof = (StatusCode::UNAUTHORIZED, "bad_pop_signature".to_owned());
            assert_eq!(answer, bad_proof, "{path}");
        }

        // Spent in the window to come, in which a request of now is counted
        // too: the turn of an hour gives nothing back.
        let next_window = crate::routes::now_unix() + crate::basic::RATE_WINDOW_SECS;
        let caller = std::net::IpAddr::from([192, 0, 2, 1]);
        while basic.limiter.admit_action(caller, next_window) {}
        for (path, action) in ACTIONS {
            let answer = ask(&router, signed_action(&basic, path, action)).await;
            let limited = (StatusCode::TOO_MANY_REQUESTS, "rate_limited".to_owned());
            assert_eq!(answer, limited, "{path}");
        }
        assert_eq!(started.elapsed(), Duration::ZERO, "a refusal waited");
    }

    /// The memory is cleaned within a minute, long before the table's turn: no
    /// nonce and no caller's address stays because nobody asked again.
    #[tokio::test]
    async fn the_memory_is_emptied_within_a_minute() {
        let (_dir, repo) = repo().await;
        let every = crate::basic_store::HOUSEKEEPING_INTERVAL;
        let (basic, cleaning) =
            crate::basic_store::start_basic_relays(repo, Some(signer()), every).await;
        let basic = basic.expect("configured");
        tokio::time::pause();
        basic.nonces.issue_silently(0).expect("room");
        let caller = std::net::IpAddr::from([192, 0, 2, 1]);
        assert!(basic.limiter.admit_action(caller, 0));
        assert!(basic.limiter.admit_voucher(caller, 0));
        let held = || basic.nonces.held() + basic.limiter.tracked_sources();
        assert_eq!(held(), 3);
        tokio::time::sleep(Duration::from_secs(61)).await;
        cleaning.abort();
        assert_eq!(held(), 0);
    }

    /// The two nonce stores are apart: a flood on one side cannot fill the
    /// other, and a purchase's nonce is none here.
    #[tokio::test]
    async fn a_purchase_nonce_is_unknown_here() {
        let (_dir, repo) = repo().await;
        let basic = Arc::new(BasicRelays::new(signer(), &repo));
        let state = AppState::new(
            repo,
            basic.signer.clone(),
            crate::routes::RateLimitConfig {
                max_per_window: 0,
                window_secs: 3_600,
            },
        )
        .with_basic_relays(basic.clone());
        let purchase = state.nonces.issue(1_000).expect("room");
        assert!(!basic.nonces.consume(&purchase, 1_000));
        assert!(state.nonces.consume(&purchase, 1_000), "it was live");
    }
}
