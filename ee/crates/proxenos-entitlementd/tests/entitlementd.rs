// SPDX-License-Identifier: LicenseRef-Proxenos-Commercial
// Copyright 2026 Proxenos Systems PBC

//! The entitlementd integration matrix — ONE binary (the house consolidation
//! norm), covering both milestones that have landed:
//!
//! - **10.3:** the cross-workspace round-trip (seeded row → minted token → the
//!   10.1 verifier accepts), the refusal arms, the rate limit, and the comp
//!   arms (byte-indistinguishability, dated lapse, the CLI round-trip).
//! - **10.4:** the H6 Apple JWS predicate matrix, driven by an in-process
//!   Apple-shaped certificate chain (`tests/common/mod.rs`); the `/v1/subscribe`
//!   rail (H5(a) bind rules + the H5(b) proof-of-possession); and the
//!   notification rail, whose headline arm is `a_cancellation_stops_the_mint`.

use std::net::SocketAddr;
use std::sync::Arc;
use std::time::Duration;

use base64::Engine as _;
use base64::engine::general_purpose::{STANDARD, URL_SAFE_NO_PAD};
use p256::ecdsa::signature::Signer as _;
use p256::ecdsa::{Signature, SigningKey};
use proxenos_entitlementd::appstore::anchors::TrustAnchors;
use proxenos_entitlementd::appstore::jws::{JwsError, verify_apple_jws};
use proxenos_entitlementd::appstore::model::TransactionPayload;

mod common;
mod support;

use axum::Router;
use axum::body::Body;
use axum::extract::ConnectInfo;
use axum::http::{Request, StatusCode};
use prost::Message as _;
use proxenos_entitlementd::routes::{
    AppState, RateLimitConfig, VOUCHER_PERIOD_GRACE_SECS, VOUCHER_VALIDITY_SECS, router,
};
use proxenos_entitlementd::signer::SoftwareVoucherSigner;
use proxenos_entitlementd::store::{SqliteSubscriptionRepo, open};
use proxenos_entitlementd::{comp, encode_hex};
use proxenos_mesh_cert::{
    RelayVoucherPayload, VOUCHER_TIER_PREMIUM, VoucherIssuerKey, decode_token, root_pub_hash,
    verify_voucher,
};
use tower::ServiceExt as _;

/// A router + shared-pool repo + the issuer's public key, on a temp store.
struct Harness {
    _dir: tempfile::TempDir,
    router: Router,
    repo: SqliteSubscriptionRepo,
    issuer_pub: Vec<u8>,
}

async fn harness(rate: RateLimitConfig) -> Harness {
    harness_with(rate, false).await
}

async fn harness_with(rate: RateLimitConfig, trust_forwarded_for: bool) -> Harness {
    let dir = tempfile::TempDir::new().expect("tempdir");
    let pool = open(&dir.path().join("test.db")).await.expect("open store");
    let repo = SqliteSubscriptionRepo::new(pool);
    let key = VoucherIssuerKey::generate();
    let signer = SoftwareVoucherSigner::new(key);
    let issuer_pub = {
        use proxenos_entitlementd::signer::VoucherSigner as _;
        signer.issuer_pub_sec1()
    };
    let router = router(
        AppState::new(repo.clone(), Arc::new(signer), rate)
            .trusting_forwarded_for(trust_forwarded_for),
    );
    Harness {
        _dir: dir,
        router,
        repo,
        issuer_pub,
    }
}

const NO_LIMIT: RateLimitConfig = RateLimitConfig {
    max_per_window: 0,
    window_secs: 3600,
};

/// A valid 65-byte SEC1 P-256 point to play the mesh root (the issuer type's
/// public half is bytewise just a point).
fn fresh_root() -> Vec<u8> {
    VoucherIssuerKey::generate().public_sec1()
}

fn now_unix() -> i64 {
    i64::try_from(
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .expect("clock")
            .as_secs(),
    )
    .expect("fits")
}

fn voucher_request(root_hex: &str, peer: SocketAddr) -> Request<Body> {
    Request::builder()
        .method("POST")
        .uri("/v1/voucher")
        .header("content-type", "application/json")
        .extension(ConnectInfo(peer))
        .body(Body::from(format!(r#"{{"root_pub_sec1":"{root_hex}"}}"#)))
        .expect("request")
}

/// A voucher request arriving through a proxy, carrying `X-Forwarded-For`.
fn voucher_request_forwarded(
    root_hex: &str,
    peer: SocketAddr,
    forwarded_for: &str,
) -> Request<Body> {
    Request::builder()
        .method("POST")
        .uri("/v1/voucher")
        .header("content-type", "application/json")
        .header("x-forwarded-for", forwarded_for)
        .extension(ConnectInfo(peer))
        .body(Body::from(format!(r#"{{"root_pub_sec1":"{root_hex}"}}"#)))
        .expect("request")
}

async fn post_request(router: &Router, request: Request<Body>) -> StatusCode {
    router
        .clone()
        .oneshot(request)
        .await
        .expect("oneshot")
        .status()
}

const PEER: ([u8; 4], u16) = ([127, 0, 0, 1], 40000);

async fn post_voucher(router: &Router, root_hex: &str) -> (StatusCode, serde_json::Value) {
    let response = router
        .clone()
        .oneshot(voucher_request(root_hex, SocketAddr::from(PEER)))
        .await
        .expect("oneshot");
    let status = response.status();
    let bytes = axum::body::to_bytes(response.into_body(), usize::MAX)
        .await
        .expect("body");
    let json = serde_json::from_slice(&bytes).expect("json body");
    (status, json)
}

#[tokio::test]
async fn healthz_answers() {
    let h = harness(NO_LIMIT).await;
    let response = h
        .router
        .clone()
        .oneshot(
            Request::builder()
                .uri("/healthz")
                .body(Body::empty())
                .expect("request"),
        )
        .await
        .expect("oneshot");
    assert_eq!(response.status(), StatusCode::OK);
}

/// The milestone's headline: a seeded active row yields a token the 10.1
/// verifier accepts, carrying the seeded root and the {7 d} validity.
#[tokio::test]
async fn cross_workspace_round_trip() {
    let h = harness(NO_LIMIT).await;
    let root = fresh_root();
    let hash_hex = encode_hex(&root_pub_hash(&root));
    let before = now_unix();
    comp::add(&h.repo, &hash_hex, comp::CompUntil::Never, before)
        .await
        .expect("seed");

    let (status, body) = post_voucher(&h.router, &encode_hex(&root)).await;
    assert_eq!(status, StatusCode::OK, "body: {body}");
    let token = body["token"].as_str().expect("token field");

    let voucher = decode_token(token).expect("decode");
    let verified = verify_voucher(
        &voucher,
        &[&h.issuer_pub],
        u64::try_from(now_unix()).expect("fits"),
    )
    .expect("the 10.1 verifier accepts");
    assert_eq!(verified.root_pub_sec1(), &root[..]);
    assert_eq!(verified.root_pub_hash(), root_pub_hash(&root));
    assert_eq!(verified.tier(), VOUCHER_TIER_PREMIUM);
    // expires = handler's now + 7 d; the handler's now is within a few
    // seconds of ours.
    let after = now_unix();
    let expires = i64::try_from(verified.expires_at_unix()).expect("fits");
    let validity = i64::try_from(VOUCHER_VALIDITY_SECS).expect("fits");
    assert!((before + validity..=after + validity + 5).contains(&expires));
}

#[tokio::test]
async fn refusal_arms_are_distinct_and_typed() {
    let h = harness(NO_LIMIT).await;

    // Unknown root: valid key, no row.
    let (status, body) = post_voucher(&h.router, &encode_hex(&fresh_root())).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    assert_eq!(body["error"], "unknown_root");

    // Inactive: a row exists but is deactivated.
    let root = fresh_root();
    let hash_hex = encode_hex(&root_pub_hash(&root));
    comp::add(&h.repo, &hash_hex, comp::CompUntil::Never, now_unix())
        .await
        .expect("seed");
    sqlx::query("UPDATE subscriptions SET status = 'inactive' WHERE root_pub_hash = ?")
        .bind(&hash_hex)
        .execute(h.repo.pool())
        .await
        .expect("deactivate");
    let (status, body) = post_voucher(&h.router, &encode_hex(&root)).await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    assert_eq!(body["error"], "subscription_inactive");

    // Malformed: not hex / wrong length / a 33-byte compressed key.
    for bad in ["zz", &"ab".repeat(64), &"02".repeat(33)] {
        let (status, body) = post_voucher(&h.router, bad).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "input: {bad}");
        assert_eq!(body["error"], "malformed_root_key");
    }
}

/// A dated comp mints inside its window and stops past `current_period_end`.
#[tokio::test]
async fn dated_comp_stops_minting_at_period_end() {
    let h = harness(NO_LIMIT).await;
    let root = fresh_root();
    let hash_hex = encode_hex(&root_pub_hash(&root));
    let now = now_unix();
    comp::add(&h.repo, &hash_hex, comp::CompUntil::At(now + 3600), now)
        .await
        .expect("seed dated");

    let (status, _) = post_voucher(&h.router, &encode_hex(&root)).await;
    assert_eq!(status, StatusCode::OK, "inside the window");

    sqlx::query("UPDATE subscriptions SET current_period_end = ? WHERE root_pub_hash = ?")
        .bind(now - 1)
        .bind(&hash_hex)
        .execute(h.repo.pool())
        .await
        .expect("lapse the row");
    let (status, body) = post_voucher(&h.router, &encode_hex(&root)).await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    assert_eq!(body["error"], "subscription_inactive");
}

/// A comp row's voucher is byte-indistinguishable from an app_store row's:
/// the signer surface takes no rail input (structural), the HTTP payloads
/// match on every non-clock field, and the mint is RFC-6979-deterministic
/// (identical inputs ⇒ identical bytes).
#[tokio::test]
async fn comp_voucher_indistinguishable_from_app_store() {
    // The App-Store-mounted harness, because leg 2 seeds an app_store row and
    // redemption now scopes those to the deployment's environment: on a
    // rail-less deployment an app_store row is out of scope by construction.
    let h = rail_harness().await;
    let root = fresh_root();
    let root_hex = encode_hex(&root);
    let hash_hex = encode_hex(&root_pub_hash(&root));

    // Leg 1: backed by a comp row.
    comp::add(&h.repo, &hash_hex, comp::CompUntil::Never, now_unix())
        .await
        .expect("comp row");
    let (status, body) = post_voucher(&h.router, &root_hex).await;
    assert_eq!(status, StatusCode::OK);
    let comp_token = body["token"].as_str().expect("token").to_string();

    // Leg 2: same root, now backed ONLY by an app_store row.
    comp::remove(&h.repo, &hash_hex).await.expect("drop comp");
    sqlx::query(
        "INSERT INTO subscriptions \
         (root_pub_hash, rail, rail_subscription_id, status, current_period_end, \
          plan, environment, created_at, updated_at) \
         VALUES (?, 'app_store', 'txn-indist', 'active', NULL, \
          'systems.proxenos.relay.yearly', 'Sandbox', 1, 1)",
    )
    .bind(&hash_hex)
    .execute(h.repo.pool())
    .await
    .expect("app_store row");
    let (status, body) = post_voucher(&h.router, &root_hex).await;
    assert_eq!(status, StatusCode::OK);
    let store_token = body["token"].as_str().expect("token").to_string();

    // Same shape on every non-clock field; both verify under the one issuer.
    let comp_payload =
        RelayVoucherPayload::decode(&decode_token(&comp_token).expect("decode").payload[..])
            .expect("payload");
    let store_payload =
        RelayVoucherPayload::decode(&decode_token(&store_token).expect("decode").payload[..])
            .expect("payload");
    assert_eq!(comp_payload.format_version, store_payload.format_version);
    assert_eq!(comp_payload.root_pub_sec1, store_payload.root_pub_sec1);
    assert_eq!(comp_payload.tier, store_payload.tier);
    assert_eq!(comp_payload.issuer_key_id, store_payload.issuer_key_id);
    let clock_skew = (i64::try_from(comp_payload.issued_at_unix).expect("fits")
        - i64::try_from(store_payload.issued_at_unix).expect("fits"))
    .abs();
    assert!(
        clock_skew <= 5,
        "the two mints differ only by the wall clock"
    );

    // The determinism arm: identical inputs ⇒ identical BYTES (RFC 6979), so
    // with the clock fields equal nothing else could differ — and the signer
    // surface has no rail parameter to differ BY.
    use proxenos_entitlementd::signer::VoucherSigner as _;
    let key = VoucherIssuerKey::generate();
    let signer = SoftwareVoucherSigner::new(key);
    let a = signer
        .mint(
            &root,
            VOUCHER_TIER_PREMIUM,
            1_000,
            1_000 + VOUCHER_VALIDITY_SECS,
        )
        .expect("mint a");
    let b = signer
        .mint(
            &root,
            VOUCHER_TIER_PREMIUM,
            1_000,
            1_000 + VOUCHER_VALIDITY_SECS,
        )
        .expect("mint b");
    assert_eq!(
        proxenos_mesh_cert::encode_token(&a),
        proxenos_mesh_cert::encode_token(&b)
    );
}

/// The comp CLI round-trip at the lib level (main.rs only parses and prints):
/// add ⇒ mints, remove ⇒ unknown again.
#[tokio::test]
async fn comp_cli_round_trip() {
    let h = harness(NO_LIMIT).await;
    let root = fresh_root();
    let root_hex = encode_hex(&root);
    let hash_hex = encode_hex(&root_pub_hash(&root));

    let (status, _) = post_voucher(&h.router, &root_hex).await;
    assert_eq!(status, StatusCode::NOT_FOUND, "before any grant");

    comp::add(
        &h.repo,
        &hash_hex,
        comp::parse_until("never").expect("until"),
        now_unix(),
    )
    .await
    .expect("add");
    let listed = comp::list(&h.repo).await.expect("list");
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0].root_pub_hash, hash_hex);

    let (status, _) = post_voucher(&h.router, &root_hex).await;
    assert_eq!(status, StatusCode::OK, "granted");

    assert_eq!(
        comp::remove(&h.repo, &hash_hex).await.expect("remove").rows,
        1
    );
    let (status, body) = post_voucher(&h.router, &root_hex).await;
    assert_eq!(status, StatusCode::NOT_FOUND, "revoked: {body}");
}

/// H4 tail: the per-source fixed window admits N then 429s, per IP.
#[tokio::test]
async fn rate_limit_trips_per_source() {
    let h = harness(RateLimitConfig {
        max_per_window: 3,
        window_secs: 3600,
    })
    .await;
    let root_hex = encode_hex(&fresh_root());

    for i in 0..3 {
        let (status, _) = post_voucher(&h.router, &root_hex).await;
        assert_eq!(status, StatusCode::NOT_FOUND, "admitted request {i}");
    }
    let (status, body) = post_voucher(&h.router, &root_hex).await;
    assert_eq!(status, StatusCode::TOO_MANY_REQUESTS);
    assert_eq!(body["error"], "rate_limited");

    // A different source is unaffected.
    let other = SocketAddr::from(([10, 0, 0, 7], 40001)); // private-address: fixture
    let response = h
        .router
        .clone()
        .oneshot(voucher_request(&root_hex, other))
        .await
        .expect("oneshot");
    assert_eq!(response.status(), StatusCode::NOT_FOUND);
}

/// byzantion/10.4a: behind the documented reverse proxy every seat's fetch
/// arrives from the SAME socket peer, so a peer-keyed bucket would collapse
/// the whole fleet into one allowance. With `--trust-forwarded-for` the
/// voucher route keys on the forwarded client — and on the RIGHTMOST entry,
/// which is the only one the trusted hop wrote.
#[tokio::test]
async fn voucher_rate_limit_keys_on_the_forwarded_client() {
    let h = harness_with(
        RateLimitConfig {
            max_per_window: 2,
            window_secs: 3600,
        },
        true,
    )
    .await;
    let root_hex = encode_hex(&fresh_root());
    let proxy = SocketAddr::from(([10, 0, 0, 1], 9999)); // private-address: fixture

    // Seat A, behind one more hop: the leftmost entry is client-supplied and
    // must not be read.
    for i in 0..2 {
        let status = post_request(
            &h.router,
            voucher_request_forwarded(&root_hex, proxy, "198.51.100.9, 203.0.113.5"),
        )
        .await;
        assert_eq!(status, StatusCode::NOT_FOUND, "seat A request {i}");
    }
    let status = post_request(
        &h.router,
        voucher_request_forwarded(&root_hex, proxy, "198.51.100.9, 203.0.113.5"),
    )
    .await;
    assert_eq!(
        status,
        StatusCode::TOO_MANY_REQUESTS,
        "seat A should exhaust its own bucket"
    );

    // Seat B — same proxy peer, different forwarded client. Before the fix
    // this 429'd on seat A's exhausted peer bucket.
    let status = post_request(
        &h.router,
        voucher_request_forwarded(&root_hex, proxy, "203.0.113.6"),
    )
    .await;
    assert_eq!(
        status,
        StatusCode::NOT_FOUND,
        "seat B must have its own bucket"
    );

    // Same rightmost entry as seat A, reached without the extra hop: it is
    // the SAME bucket, so it is still exhausted. This is what pins
    // "rightmost", not merely "some entry".
    let status = post_request(
        &h.router,
        voucher_request_forwarded(&root_hex, proxy, "203.0.113.5"),
    )
    .await;
    assert_eq!(
        status,
        StatusCode::TOO_MANY_REQUESTS,
        "rightmost is the key"
    );
}

/// byzantion/10.4a: a refusal advertises a bounded `Retry-After`, so a seat
/// backs off on the service's arithmetic instead of guessing — and never
/// sleeps for a whole long window.
#[tokio::test]
async fn a_rate_limited_refusal_advertises_a_bounded_retry_after() {
    let h = harness(RateLimitConfig {
        max_per_window: 1,
        // A window far longer than the advertised ceiling: the hint must be
        // the ceiling, not the (much larger) time to the boundary.
        window_secs: 86_400,
    })
    .await;
    let root_hex = encode_hex(&fresh_root());

    let (status, _) = post_voucher(&h.router, &root_hex).await;
    assert_eq!(
        status,
        StatusCode::NOT_FOUND,
        "the first request is admitted"
    );

    let response = h
        .router
        .clone()
        .oneshot(voucher_request(&root_hex, SocketAddr::from(PEER)))
        .await
        .expect("oneshot");
    assert_eq!(response.status(), StatusCode::TOO_MANY_REQUESTS);
    let retry_after = response
        .headers()
        .get(axum::http::header::RETRY_AFTER)
        .expect("Retry-After on a rate-limited refusal")
        .to_str()
        .expect("ascii")
        .parse::<u64>()
        .expect("seconds");
    assert!(
        (1..=300).contains(&retry_after),
        "bounded hint, got {retry_after}"
    );
}

/// The other half: with the flag OFF, `X-Forwarded-For` is attacker-supplied
/// and must not let a single source mint itself unlimited buckets.
#[tokio::test]
async fn voucher_rate_limit_ignores_untrusted_forwarded_for() {
    let h = harness(RateLimitConfig {
        max_per_window: 2,
        window_secs: 3600,
    })
    .await;
    let root_hex = encode_hex(&fresh_root());
    let peer = SocketAddr::from(([10, 0, 0, 1], 9999)); // private-address: fixture

    for i in 0..2 {
        let status = post_request(
            &h.router,
            voucher_request_forwarded(&root_hex, peer, &format!("203.0.113.{i}")),
        )
        .await;
        assert_eq!(status, StatusCode::NOT_FOUND, "admitted request {i}");
    }
    // A fresh spoofed header must not buy a fresh allowance.
    let status = post_request(
        &h.router,
        voucher_request_forwarded(&root_hex, peer, "203.0.113.200"),
    )
    .await;
    assert_eq!(status, StatusCode::TOO_MANY_REQUESTS);
}

/// byzantion/10 audit P9: `HeaderMap::get` returns only the FIRST field line,
/// and RFC 9110 §5.3 makes repeated field lines equivalent to one comma-joined
/// line. A hop that appends its value as a SECOND line (HAProxy's `option
/// forwardfor`) therefore leaves the client's own line first — reading it hands
/// every request a fresh bucket and the per-source limit never binds.
#[tokio::test]
async fn voucher_rate_limit_reads_the_last_forwarded_for_field_line() {
    let h = harness_with(
        RateLimitConfig {
            max_per_window: 2,
            window_secs: 3600,
        },
        true,
    )
    .await;
    let root_hex = encode_hex(&fresh_root());
    let proxy = SocketAddr::from(([10, 0, 0, 1], 9999)); // private-address: fixture

    // The client writes its own line; the trusted hop appends a second one.
    // Only the hop's line is an address anyone actually observed. Built inline
    // rather than by widening `voucher_request_forwarded` to a slice, which
    // would churn its five existing call sites for one new user.
    let request = |spoofed: &str| {
        Request::builder()
            .method("POST")
            .uri("/v1/voucher")
            .header("content-type", "application/json")
            .header("x-forwarded-for", spoofed)
            .header("x-forwarded-for", "198.51.100.7")
            .extension(ConnectInfo(proxy))
            .body(Body::from(format!(r#"{{"root_pub_sec1":"{root_hex}"}}"#)))
            .expect("request")
    };

    for i in 0..2 {
        let status = post_request(&h.router, request(&format!("203.0.113.{i}"))).await;
        assert_eq!(status, StatusCode::NOT_FOUND, "admitted request {i}");
    }
    // A third spoofed line must not buy a third allowance.
    let status = post_request(&h.router, request("203.0.113.9")).await;
    assert_eq!(
        status,
        StatusCode::TOO_MANY_REQUESTS,
        "every request keys on the hop's line, not the client's"
    );
}

/// byzantion/10 audit P11: the voucher route inherited axum's 2 MiB default for
/// a request whose only legitimate body is 150 bytes, and `Json` runs before
/// the handler — so the rate-limit refusal was only reached after the cost was
/// paid. The bound belongs before the parse here too.
///
/// `NO_LIMIT` on purpose: the limiter must not be the thing that answers.
#[tokio::test]
async fn an_oversized_voucher_body_is_refused() {
    let h = harness(NO_LIMIT).await;
    let request = Request::builder()
        .method("POST")
        .uri("/v1/voucher")
        .header("content-type", "application/json")
        .extension(ConnectInfo(SocketAddr::from(PEER)))
        .body(Body::from(vec![
            b'x';
            proxenos_entitlementd::routes::MAX_VOUCHER_BODY_BYTES
                + 1
        ]))
        .expect("request");
    assert_eq!(
        post_request(&h.router, request).await,
        StatusCode::PAYLOAD_TOO_LARGE
    );
}

// =============================================================================
// The H6 Apple JWS predicate matrix (byzantion/10.4).
//
// Every case is a forgery a *chain-only* verifier would accept. Written
// negative-first on purpose: the happy path proves the code runs, only the
// refusals prove the predicate is the one H6 specifies. The chain is minted
// in-process (see tests/common/mod.rs) — no committed fixtures, no committed
// key, no Apple contact.
// =============================================================================

/// Inside the in-process chain's validity window (2020-09 .. 2046-01).
const SIGNED_DATE_MS: i64 = 1_800_000_000_000;

/// 2017-07 — before the chain's `notBefore`. The "not valid at signedDate" arm
/// moves the DATE rather than minting an expired certificate, so the negative
/// stays a one-line constant instead of a second fixture.
const SIGNED_DATE_BEFORE_CHAIN_MS: i64 = 1_500_000_000_000;

/// Drive the predicate and take the refusal. `VerifiedJws` deliberately has no
/// `PartialEq` — it is evidence that verification happened, not a value to
/// compare — so the negatives assert on the error, never on the Result.
fn refusal(jws: &str) -> JwsError {
    verify_apple_jws(jws, &anchors()).expect_err("this artifact must be refused")
}

fn anchors() -> TrustAnchors {
    common::chain().anchors()
}

fn transaction_payload(signed_date_ms: i64) -> serde_json::Value {
    serde_json::json!({
        "bundleId": "systems.proxenos.Example",
        "productId": "relay.monthly",
        "originalTransactionId": "2000000000000001",
        "transactionId": "2000000000000002",
        "environment": "Sandbox",
        "signedDate": signed_date_ms,
    })
}

/// The standard header a genuine artifact carries.
fn good_header() -> serde_json::Value {
    serde_json::json!({
        "alg": "ES256",
        "x5c": [
            STANDARD.encode(&common::chain().leaf_der),
            STANDARD.encode(&common::chain().intermediate_der),
            STANDARD.encode(&common::chain().root_der),
        ],
    })
}

/// Assemble a compact JWS, signing with the fixture leaf key.
fn sign_jws(header: &serde_json::Value, payload: &serde_json::Value) -> String {
    let h = URL_SAFE_NO_PAD.encode(serde_json::to_vec(header).unwrap());
    let p = URL_SAFE_NO_PAD.encode(serde_json::to_vec(payload).unwrap());
    let signing_input = format!("{h}.{p}");
    let sig: Signature = common::chain().leaf_key.sign(signing_input.as_bytes());
    let s = URL_SAFE_NO_PAD.encode(sig.to_bytes());
    format!("{h}.{p}.{s}")
}

/// A well-formed artifact verifies, and the payload survives intact.
#[test]
fn a_genuine_artifact_verifies_and_yields_its_payload() {
    let jws = sign_jws(&good_header(), &transaction_payload(SIGNED_DATE_MS));
    let verified = verify_apple_jws(&jws, &anchors()).expect("the fixture artifact must verify");

    assert_eq!(verified.signed_date_ms(), SIGNED_DATE_MS);
    let payload: TransactionPayload = verified.decode().expect("payload decodes");
    assert_eq!(payload.original_transaction_id, "2000000000000001");
    assert_eq!(payload.product_id, "relay.monthly");
    assert_eq!(payload.environment, "Sandbox");
}

// =============================================================================
// H6 clause: `alg` is compared to a literal, never read as a choice.
// =============================================================================

#[test]
fn alg_none_is_refused() {
    // The classic: strip the signature and claim no algorithm. A verifier that
    // dispatched on `alg` would take the "nothing to check" branch.
    let mut header = good_header();
    header["alg"] = serde_json::json!("none");
    let h = URL_SAFE_NO_PAD.encode(serde_json::to_vec(&header).unwrap());
    let p =
        URL_SAFE_NO_PAD.encode(serde_json::to_vec(&transaction_payload(SIGNED_DATE_MS)).unwrap());
    let jws = format!("{h}.{p}.");
    assert_eq!(refusal(&jws), JwsError::UnsupportedAlg);
}

#[test]
fn other_algorithms_are_refused_even_with_a_valid_signature() {
    // Signed correctly with ES256 but DECLARING RS256: algorithm confusion
    // starts with the verifier believing the header.
    for alg in ["RS256", "ES384", "HS256", "ES256K", "es256", ""] {
        let mut header = good_header();
        header["alg"] = serde_json::json!(alg);
        let jws = sign_jws(&header, &transaction_payload(SIGNED_DATE_MS));
        assert_eq!(
            refusal(&jws),
            JwsError::UnsupportedAlg,
            "alg {alg:?} must be refused"
        );
    }
}

// =============================================================================
// H6 clause: reject any header that nominates its own key.
// =============================================================================

#[test]
fn key_nominating_header_fields_are_refused() {
    // Each of these lets the presenter choose the verifying key. Note the
    // signature is otherwise VALID and the chain pins — the refusal is on the
    // field's presence alone, which is the only safe rule.
    for field in ["jwk", "jku", "x5u"] {
        let mut header = good_header();
        header[field] = serde_json::json!("https://attacker.example/keys.json");
        let jws = sign_jws(&header, &transaction_payload(SIGNED_DATE_MS));
        assert_eq!(
            refusal(&jws),
            JwsError::ForbiddenHeaderField(field),
            "header field {field} must be refused"
        );
    }
}

// =============================================================================
// H6 clause: pin root AND intermediate.
// =============================================================================

#[test]
fn an_unpinned_root_is_refused() {
    // A complete, internally-consistent chain that simply is not ours.
    let mut header = good_header();
    header["x5c"][2] = serde_json::json!(STANDARD.encode(&common::chain().leaf_no_oid_der));
    let jws = sign_jws(&header, &transaction_payload(SIGNED_DATE_MS));
    assert_eq!(refusal(&jws), JwsError::UnpinnedRoot);
}

#[test]
fn an_unpinned_intermediate_is_refused() {
    let mut header = good_header();
    header["x5c"][1] = serde_json::json!(STANDARD.encode(&common::chain().leaf_no_oid_der));
    let jws = sign_jws(&header, &transaction_payload(SIGNED_DATE_MS));
    assert_eq!(refusal(&jws), JwsError::UnpinnedIntermediate);
}

#[test]
fn a_chain_that_is_not_three_certificates_is_refused() {
    for count in [0usize, 1, 2, 4] {
        let full = [
            STANDARD.encode(&common::chain().leaf_der),
            STANDARD.encode(&common::chain().intermediate_der),
            STANDARD.encode(&common::chain().root_der),
            STANDARD.encode(&common::chain().leaf_no_oid_der),
        ];
        let mut header = good_header();
        header["x5c"] = serde_json::json!(full[..count.min(full.len())].to_vec());
        let jws = sign_jws(&header, &transaction_payload(SIGNED_DATE_MS));
        assert_eq!(
            refusal(&jws),
            JwsError::BadChainShape,
            "chain of {count} must be refused"
        );
    }
}

// =============================================================================
// H6 clause: the leaf must carry the App-Store-server signing OID.
// =============================================================================

#[test]
fn a_leaf_without_the_app_store_oid_is_refused() {
    // The sharpest case in the suite: this leaf is issued by the SAME pinned
    // intermediate and its signature verifies. Only the OID distinguishes a
    // receipt-signing certificate from any other the CA issued — so without
    // this check, any certificate Apple ever signed could sign transactions.
    let mut header = good_header();
    header["x5c"][0] = serde_json::json!(STANDARD.encode(&common::chain().leaf_no_oid_der));
    let jws = sign_jws(&header, &transaction_payload(SIGNED_DATE_MS));
    assert_eq!(refusal(&jws), JwsError::MissingAppStoreOid);
}

// =============================================================================
// H6 clause: validity is checked against the artifact's own signedDate.
// =============================================================================

#[test]
fn a_chain_not_valid_at_the_signed_date_is_refused() {
    let jws = sign_jws(
        &good_header(),
        &transaction_payload(SIGNED_DATE_BEFORE_CHAIN_MS),
    );
    assert_eq!(refusal(&jws), JwsError::ChainNotValidAtSignedDate);
}

#[test]
fn a_payload_without_a_signed_date_is_refused() {
    // signedDate is not optional: without it there is no instant to check the
    // chain against, and "just use now" is the weaker predicate H6 rejects.
    let mut payload = transaction_payload(SIGNED_DATE_MS);
    payload.as_object_mut().unwrap().remove("signedDate");
    let jws = sign_jws(&good_header(), &payload);
    assert_eq!(refusal(&jws), JwsError::MissingSignedDate);
}

// =============================================================================
// Signature integrity.
// =============================================================================

#[test]
fn a_tampered_payload_is_refused() {
    // Substituting a payload after signing — the check the whole chain walk
    // exists to reach.
    let jws = sign_jws(&good_header(), &transaction_payload(SIGNED_DATE_MS));
    let mut parts: Vec<&str> = jws.split('.').collect();
    let forged = URL_SAFE_NO_PAD.encode(
        serde_json::to_vec(&serde_json::json!({
            "bundleId": "systems.proxenos.Example",
            "productId": "relay.yearly",
            "originalTransactionId": "9999999999999999",
            "transactionId": "9999999999999998",
            "environment": "Production",
            "signedDate": SIGNED_DATE_MS,
        }))
        .unwrap(),
    );
    parts[1] = &forged;
    assert_eq!(refusal(&parts.join(".")), JwsError::BadSignature);
}

#[test]
fn a_signature_of_the_wrong_shape_is_refused() {
    let jws = sign_jws(&good_header(), &transaction_payload(SIGNED_DATE_MS));
    let parts: Vec<&str> = jws.split('.').collect();
    // DER-encoded rather than raw r||s: the encoding certificate signatures
    // use, presented where the JWS spec requires the raw form.
    let der = URL_SAFE_NO_PAD.encode([0x30, 0x06, 0x02, 0x01, 0x01, 0x02, 0x01, 0x01]);
    assert_eq!(
        refusal(&format!("{}.{}.{}", parts[0], parts[1], der)),
        JwsError::BadSignatureEncoding
    );
}

#[test]
fn a_signature_by_the_wrong_key_is_refused() {
    let jws = sign_jws(&good_header(), &transaction_payload(SIGNED_DATE_MS));
    let parts: Vec<&str> = jws.split('.').collect();
    let impostor = SigningKey::from_slice(&[0x7au8; 32]).unwrap();
    let sig: Signature = impostor.sign(format!("{}.{}", parts[0], parts[1]).as_bytes());
    assert_eq!(
        refusal(&format!(
            "{}.{}.{}",
            parts[0],
            parts[1],
            URL_SAFE_NO_PAD.encode(sig.to_bytes())
        )),
        JwsError::BadSignature
    );
}

// =============================================================================
// Malformed input — refused, never panicking.
// =============================================================================

#[test]
fn malformed_input_is_refused_without_panicking() {
    let cases = [
        ("", JwsError::Malformed),
        ("only-one-part", JwsError::Malformed),
        ("two.parts", JwsError::Malformed),
        ("a.b.c.d", JwsError::Malformed),
        ("!!!.bbb.ccc", JwsError::Malformed),
    ];
    for (input, expected) in cases {
        assert_eq!(refusal(input), expected, "input {input:?}");
    }
    // A well-formed envelope whose header is not JSON.
    let jws = format!(
        "{}.{}.{}",
        URL_SAFE_NO_PAD.encode(b"not json"),
        URL_SAFE_NO_PAD.encode(b"{}"),
        URL_SAFE_NO_PAD.encode([0u8; 64])
    );
    assert_eq!(refusal(&jws), JwsError::MalformedHeader);
}

/// The refusal vocabulary is append-only and stable — logs and typed HTTP
/// refusals key off these strings.
#[test]
fn refusal_reasons_are_stable_and_distinct() {
    let all = [
        JwsError::Malformed,
        JwsError::MalformedHeader,
        JwsError::ForbiddenHeaderField("jwk"),
        JwsError::UnsupportedAlg,
        JwsError::BadChainShape,
        JwsError::BadCertificateEncoding,
        JwsError::UnpinnedRoot,
        JwsError::UnpinnedIntermediate,
        JwsError::UnsupportedCertAlgorithm,
        JwsError::ChainNameMismatch,
        JwsError::BadChainSignature,
        JwsError::MissingAppStoreOid,
        JwsError::BadLeafKey,
        JwsError::BadSignatureEncoding,
        JwsError::BadSignature,
        JwsError::MissingSignedDate,
        JwsError::ChainNotValidAtSignedDate,
    ];
    let reasons: Vec<&str> = all.iter().map(JwsError::reason).collect();
    let unique: std::collections::BTreeSet<&&str> = reasons.iter().collect();
    assert_eq!(
        unique.len(),
        reasons.len(),
        "reason strings must be distinct"
    );
    assert!(reasons.iter().all(|r| !r.is_empty()));
}

// =============================================================================
// The /v1/subscribe rail (byzantion/10.4): the H5(b) proof-of-possession gate
// and the H5(a) bind rules.
//
// The bind rules carry the milestone's revenue-relevant invariant — ONE Apple
// transaction entitles at most ONE mesh — so the rebind arms are the ones to
// read first.
// =============================================================================

use std::sync::atomic::{AtomicUsize, Ordering};

use proxenos_entitlementd::appstore::AppStorePolicy;
use proxenos_entitlementd::appstore::liveness::{LivenessCheck, RailStatusSource, RailUnavailable};
use proxenos_entitlementd::appstore::model::Environment;
use proxenos_entitlementd::routes::AppStoreConfig;
use proxenos_entitlementd::store::MAX_REBINDS_PER_PERIOD;

const BUNDLE_ID: &str = "systems.proxenos.Example";
const PRODUCT_ID: &str = "systems.proxenos.relay.yearly";
/// Inside the in-process chain's validity window, and after SIGNED_DATE_MS so
/// renewals can be ordered against the first bind.
const EXPIRES_MS: i64 = 1_900_000_000_000;

/// A scripted stand-in for the App Store Server API — the second implementer
/// [`RailStatusSource`] exists for.
///
/// It counts calls as well as answering them, because "which binds consult the
/// rail" is itself an invariant: the fail-closed posture is only defensible
/// while first binds are the ONLY path that waits on Apple.
struct FakeRail {
    answer: RailAnswer,
    calls: Arc<AtomicUsize>,
}

/// What the fake reports.
#[derive(Clone)]
enum RailAnswer {
    /// A live subscription for the id asked about.
    Live,
    /// The same subscription, refunded — the artifact could not have said so.
    Revoked,
    /// Apple knows nothing about it.
    Unknown,
    /// A genuine answer, for somebody else's app.
    ForeignApp,
    /// Apple could not be reached.
    Unavailable,
    /// A live subscription, after five minutes on a clock that does not wait.
    LiveAfterFiveMinutes,
}

impl FakeRail {
    fn new(answer: RailAnswer) -> (Arc<Self>, Arc<AtomicUsize>) {
        let calls = Arc::new(AtomicUsize::new(0));
        (
            Arc::new(Self {
                answer,
                calls: calls.clone(),
            }),
            calls,
        )
    }
}

#[async_trait::async_trait]
impl RailStatusSource for FakeRail {
    async fn current_transactions(
        &self,
        original_transaction_id: &str,
        _now_unix: u64,
    ) -> Result<Vec<TransactionPayload>, RailUnavailable> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        let reported = |bundle_id: &str, revocation_date: Option<i64>| TransactionPayload {
            bundle_id: bundle_id.to_string(),
            product_id: PRODUCT_ID.to_string(),
            original_transaction_id: original_transaction_id.to_string(),
            transaction_id: format!("{original_transaction_id}-1"),
            environment: "Sandbox".to_string(),
            signed_date: SIGNED_DATE_MS,
            expires_date: Some(EXPIRES_MS),
            revocation_date,
        };
        match self.answer {
            RailAnswer::Live => Ok(vec![reported(BUNDLE_ID, None)]),
            RailAnswer::LiveAfterFiveMinutes => {
                // Paused only here: the store's own waits need the real clock.
                tokio::time::pause();
                tokio::time::sleep(Duration::from_secs(300)).await;
                tokio::time::resume();
                Ok(vec![reported(BUNDLE_ID, None)])
            }
            RailAnswer::Revoked => Ok(vec![reported(BUNDLE_ID, Some(SIGNED_DATE_MS + 1))]),
            RailAnswer::Unknown => Ok(Vec::new()),
            RailAnswer::ForeignApp => Ok(vec![reported("systems.proxenos.Other", None)]),
            RailAnswer::Unavailable => Err(RailUnavailable::new("the fake rail is down")),
        }
    }
}

/// A harness whose router has every route: the App Store rail mounted, with a
/// rail that reports every subscription live — the shape every pre-existing arm
/// assumes — and the free relay registration.
async fn rail_harness() -> Harness {
    rail_harness_with(RailAnswer::Live).await.0
}

/// The same, with the rail's answer scripted; also hands back the call counter.
async fn rail_harness_with(answer: RailAnswer) -> (Harness, Arc<AtomicUsize>) {
    let dir = tempfile::TempDir::new().expect("tempdir");
    let pool = open(&dir.path().join("test.db")).await.expect("open store");
    let repo = SqliteSubscriptionRepo::new(pool);
    let signer = SoftwareVoucherSigner::new(VoucherIssuerKey::generate());
    let issuer_pub = {
        use proxenos_entitlementd::signer::VoucherSigner as _;
        signer.issuer_pub_sec1()
    };
    let (rail, calls) = FakeRail::new(answer);
    let basic = SoftwareVoucherSigner::new(VoucherIssuerKey::generate());
    let state = AppState::new(repo.clone(), Arc::new(signer), NO_LIMIT)
        .with_app_store(AppStoreConfig {
            policy: AppStorePolicy {
                bundle_id: BUNDLE_ID.to_string(),
                product_ids: vec![PRODUCT_ID.to_string()],
                environment: Environment::Sandbox,
            },
            anchors: common::chain().anchors(),
            liveness: LivenessCheck::Rail(rail),
        })
        .with_basic_relays(Arc::new(BasicRelays::new(Arc::new(basic), &repo)));
    (
        Harness {
            _dir: dir,
            router: router(state),
            repo,
            issuer_pub,
        },
        calls,
    )
}

/// A transaction JWS for the given identity, signed by the fixture leaf.
fn transaction_jws(original_transaction_id: &str, signed_date_ms: i64, expires_ms: i64) -> String {
    sign_jws(
        &good_header(),
        &serde_json::json!({
            "bundleId": BUNDLE_ID,
            "productId": PRODUCT_ID,
            "originalTransactionId": original_transaction_id,
            "transactionId": format!("{original_transaction_id}-1"),
            "environment": "Sandbox",
            "signedDate": signed_date_ms,
            "expiresDate": expires_ms,
        }),
    )
}

/// Fetch a nonce from the running router.
async fn fetch_nonce(router: &Router) -> String {
    let response = router
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/v1/subscribe/nonce")
                .extension(ConnectInfo(SocketAddr::from(PEER)))
                .body(Body::empty())
                .expect("request"),
        )
        .await
        .expect("oneshot");
    assert_eq!(response.status(), StatusCode::OK);
    let bytes = axum::body::to_bytes(response.into_body(), usize::MAX)
        .await
        .expect("body");
    let json: serde_json::Value = serde_json::from_slice(&bytes).expect("json");
    json["nonce"].as_str().expect("nonce field").to_string()
}

/// POST /v1/subscribe with a correctly-formed proof-of-possession.
async fn post_subscribe(
    router: &Router,
    root_key: &SigningKey,
    jws: &str,
) -> (StatusCode, serde_json::Value) {
    let nonce_hex = fetch_nonce(router).await;
    post_subscribe_with_nonce(router, root_key, jws, &nonce_hex).await
}

async fn post_subscribe_with_nonce(
    router: &Router,
    root_key: &SigningKey,
    jws: &str,
    nonce_hex: &str,
) -> (StatusCode, serde_json::Value) {
    let root_pub = root_key.verifying_key().to_sec1_bytes().to_vec();
    let nonce = decode_hex_test(nonce_hex);
    let message = proxenos_mesh_cert::subscribe_bind_signing_bytes(&nonce, jws, &root_pub)
        .expect("signing bytes");
    let sig: Signature = root_key.sign(&message);
    let body = serde_json::json!({
        "jws_representation": jws,
        "root_pub_sec1": encode_hex(&root_pub),
        "nonce": nonce_hex,
        "pop_sig": encode_hex(&sig.to_bytes()),
    });
    let response = router
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/v1/subscribe")
                .header("content-type", "application/json")
                .extension(ConnectInfo(SocketAddr::from(PEER)))
                .body(Body::from(serde_json::to_vec(&body).unwrap()))
                .expect("request"),
        )
        .await
        .expect("oneshot");
    let status = response.status();
    let bytes = axum::body::to_bytes(response.into_body(), usize::MAX)
        .await
        .expect("body");
    (status, serde_json::from_slice(&bytes).expect("json"))
}

fn decode_hex_test(s: &str) -> Vec<u8> {
    (0..s.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&s[i..i + 2], 16).expect("hex"))
        .collect()
}

fn mesh_root(seed: u8) -> SigningKey {
    SigningKey::from_slice(&[seed; 32]).expect("valid scalar")
}

/// The milestone's headline path: purchase → bound row → a voucher the 10.1
/// verifier accepts. This is `sandbox_purchase_to_voucher` in unit form.
#[tokio::test]
async fn a_purchase_binds_a_row_and_yields_a_voucher() {
    let h = rail_harness().await;
    let root = mesh_root(0x41);
    let root_pub = root.verifying_key().to_sec1_bytes().to_vec();

    let jws = transaction_jws("2000000000000001", SIGNED_DATE_MS, EXPIRES_MS);
    let (status, body) = post_subscribe(&h.router, &root, &jws).await;
    assert_eq!(status, StatusCode::OK, "body: {body}");
    assert_eq!(body["outcome"], "created");

    // The bound row now mints — the two halves of the service meeting.
    let (status, body) = post_voucher(&h.router, &encode_hex(&root_pub)).await;
    assert_eq!(status, StatusCode::OK, "body: {body}");
    let voucher = decode_token(body["token"].as_str().expect("token")).expect("decode");
    let verified = verify_voucher(
        &voucher,
        &[&h.issuer_pub],
        u64::try_from(now_unix()).expect("fits"),
    )
    .expect("the 10.1 verifier accepts");
    assert_eq!(verified.root_pub_hash(), root_pub_hash(&root_pub));
}

/// H5(b): each half of the proof-of-possession is load-bearing.
#[tokio::test]
async fn the_proof_of_possession_gate_holds() {
    let h = rail_harness().await;
    let root = mesh_root(0x42);
    let root_pub = root.verifying_key().to_sec1_bytes().to_vec();
    let jws = transaction_jws("2000000000000002", SIGNED_DATE_MS, EXPIRES_MS);

    // A nonce is single-use: spending it twice fails even with a valid proof.
    let nonce = fetch_nonce(&h.router).await;
    let (status, _) = post_subscribe_with_nonce(&h.router, &root, &jws, &nonce).await;
    assert_eq!(status, StatusCode::OK);
    let (status, body) = post_subscribe_with_nonce(&h.router, &root, &jws, &nonce).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    assert_eq!(body["error"], "bad_nonce");

    // A nonce this service never issued.
    let (status, body) = post_subscribe_with_nonce(&h.router, &root, &jws, &"ab".repeat(32)).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    assert_eq!(body["error"], "bad_nonce");

    // THE HIJACK: a valid proof by mesh A, re-presented claiming mesh B's key.
    // Without H5(b) this is how a known root key becomes someone else's
    // subscription.
    let nonce = fetch_nonce(&h.router).await;
    let attacker = mesh_root(0x43);
    let victim_pub = root_pub.clone();
    let message = proxenos_mesh_cert::subscribe_bind_signing_bytes(
        &decode_hex_test(&nonce),
        &jws,
        &victim_pub,
    )
    .expect("signing bytes");
    let sig: Signature = attacker.sign(&message);
    let body = serde_json::json!({
        "jws_representation": jws,
        "root_pub_sec1": encode_hex(&victim_pub),
        "nonce": nonce,
        "pop_sig": encode_hex(&sig.to_bytes()),
    });
    let response = h
        .router
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/v1/subscribe")
                .header("content-type", "application/json")
                .extension(ConnectInfo(SocketAddr::from(PEER)))
                .body(Body::from(serde_json::to_vec(&body).unwrap()))
                .expect("request"),
        )
        .await
        .expect("oneshot");
    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
}

/// "+4" is no spelling of the byte "04", though Rust's own number parser takes it.
#[tokio::test]
async fn a_sign_is_no_digit_on_the_paid_routes() {
    let h = rail_harness().await;
    let root = mesh_root(0x44);
    let jws = transaction_jws("2000000000000044", SIGNED_DATE_MS, EXPIRES_MS);
    let signed = |hex: &str| format!("+{}", &hex[1..]);

    let nonce = fetch_nonce(&h.router).await;
    let answer = post_subscribe_with_nonce(&h.router, &root, &jws, &signed(&nonce)).await;
    let malformed = serde_json::json!({ "error": "malformed_request" });
    assert_eq!(answer, (StatusCode::BAD_REQUEST, malformed));

    let (status, body) = post_subscribe(&h.router, &root, &jws).await;
    assert_eq!(status, StatusCode::OK, "body: {body}");
    let root_hex = encode_hex(&root.verifying_key().to_sec1_bytes());
    for accepted in [&root_hex, &root_hex.to_uppercase()] {
        let (status, body) = post_voucher(&h.router, accepted).await;
        assert_eq!(status, StatusCode::OK, "{accepted}: {body}");
    }
    let answer = post_voucher(&h.router, &signed(&root_hex)).await;
    let malformed = serde_json::json!({ "error": "malformed_root_key" });
    assert_eq!(answer, (StatusCode::BAD_REQUEST, malformed));
}

/// H5(a): the same mesh re-presenting its own transaction advances the period
/// and does NOT count as a rebind.
#[tokio::test]
async fn rebinding_to_the_same_root_is_a_renewal_not_a_rebind() {
    let h = rail_harness().await;
    let root = mesh_root(0x44);
    let root_pub = root.verifying_key().to_sec1_bytes().to_vec();
    let hash = encode_hex(&root_pub_hash(&root_pub));

    let first = transaction_jws("2000000000000003", SIGNED_DATE_MS, EXPIRES_MS);
    let (status, body) = post_subscribe(&h.router, &root, &first).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["outcome"], "created");

    let renewal = transaction_jws("2000000000000003", SIGNED_DATE_MS + 1000, EXPIRES_MS + 1000);
    let (status, body) = post_subscribe(&h.router, &root, &renewal).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["outcome"], "updated");

    let rows = h.repo.rows_for_root(&hash).await.expect("rows");
    assert_eq!(rows.len(), 1, "a renewal must not create a second row");
    assert_eq!(rows[0].rebind_count, 0);
}

/// A stale artifact must not move the period backwards — Apple retries out of
/// order, and an old JWS can be re-presented with a fresh proof.
#[tokio::test]
async fn a_stale_artifact_is_a_no_op() {
    let h = rail_harness().await;
    let root = mesh_root(0x45);
    let hash = encode_hex(&root_pub_hash(&root.verifying_key().to_sec1_bytes()));

    let current = transaction_jws("2000000000000004", SIGNED_DATE_MS + 5000, EXPIRES_MS);
    let (status, _) = post_subscribe(&h.router, &root, &current).await;
    assert_eq!(status, StatusCode::OK);

    let stale = transaction_jws("2000000000000004", SIGNED_DATE_MS, EXPIRES_MS - 10_000_000);
    let (status, body) = post_subscribe(&h.router, &root, &stale).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["outcome"], "unchanged");
    // byzantion/10 audit P28: the 200 body names the period the ROW holds, not
    // the one the submitted artifact carried. `unchanged` is the arm where the
    // two differ most plainly — the store deliberately kept the longer period.
    assert_eq!(
        body["current_period_end"],
        serde_json::json!(EXPIRES_MS / 1000),
        "the response must not report the stale artifact's shorter period"
    );

    let rows = h.repo.rows_for_root(&hash).await.expect("rows");
    assert_eq!(
        rows[0].current_period_end,
        Some(EXPIRES_MS / 1000),
        "the stale artifact must not shorten the period"
    );
}

/// byzantion/10 audit P28, the REBIND arm: the 200 body names the period the NEW
/// row holds. Only a purchase that ends later can change it, so that is the one
/// presented here: the other rebind tests that read this body re-present the same
/// expiry.
#[tokio::test]
async fn a_rebind_reports_the_period_the_row_keeps() {
    const MONTH_MS: i64 = 30 * 24 * 3600 * 1000;
    let h = rail_harness().await;
    let txn = "2000000000000210";
    let holder = mesh_root(0x78);
    let hash = encode_hex(&root_pub_hash(&holder.verifying_key().to_sec1_bytes()));

    let (status, _) = post_subscribe(
        &h.router,
        &mesh_root(0x77),
        &transaction_jws(txn, SIGNED_DATE_MS, EXPIRES_MS),
    )
    .await;
    assert_eq!(status, StatusCode::OK);

    let later = transaction_jws(txn, SIGNED_DATE_MS + 1_000, EXPIRES_MS + MONTH_MS);
    let (status, body) = post_subscribe(&h.router, &holder, &later).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["outcome"], "rebound");
    assert_eq!(
        body["current_period_end"],
        serde_json::json!((EXPIRES_MS + MONTH_MS) / 1000),
        "the response must report the period the new row holds, not the old row's"
    );

    let rows = h.repo.rows_for_root(&hash).await.expect("rows");
    assert_eq!(
        rows[0].current_period_end,
        Some((EXPIRES_MS + MONTH_MS) / 1000),
        "and the store holds what it reported"
    );
}

/// H5(a)'s core invariant: ONE Apple transaction entitles at most ONE mesh.
/// The capstone's `one_transaction_binds_one_mesh`, in unit form.
#[tokio::test]
async fn one_transaction_binds_one_mesh() {
    let h = rail_harness().await;
    let first_root = mesh_root(0x46);
    let second_root = mesh_root(0x47);
    let first_hash = encode_hex(&root_pub_hash(&first_root.verifying_key().to_sec1_bytes()));
    let second_hash = encode_hex(&root_pub_hash(&second_root.verifying_key().to_sec1_bytes()));
    let jws = transaction_jws("2000000000000005", SIGNED_DATE_MS, EXPIRES_MS);

    let (status, _) = post_subscribe(&h.router, &first_root, &jws).await;
    assert_eq!(status, StatusCode::OK);

    // The same TRANSACTION, re-read from StoreKit and so re-signed with a fresh
    // stamp, now claimed by a different mesh. The stamp must advance and the
    // period must not: a stale artifact may reconfirm a binding but never move
    // one, and a rebind never raises the period on its own.
    let rebind_jws = transaction_jws("2000000000000005", SIGNED_DATE_MS + 1_000, EXPIRES_MS);
    let (status, body) = post_subscribe(&h.router, &second_root, &rebind_jws).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["outcome"], "rebound");

    // The first mesh loses entitlement in the same transaction that the second
    // gains it — never both at once, which is the whole point.
    let first_rows = h.repo.rows_for_root(&first_hash).await.expect("rows");
    assert_eq!(first_rows.len(), 1);
    assert!(!first_rows[0].active_at(now_unix()));
    assert_eq!(first_rows[0].rail_subscription_id, None);
    assert_eq!(
        first_rows[0].superseded_rail_subscription_id.as_deref(),
        Some("2000000000000005"),
        "the dead row keeps its history"
    );

    let second_rows = h.repo.rows_for_root(&second_hash).await.expect("rows");
    assert_eq!(second_rows.len(), 1);
    assert!(second_rows[0].active_at(now_unix()));
    assert_eq!(second_rows[0].rebind_count, 1);

    // And the displaced mesh answers `subscription_inactive`, not
    // `unknown_root` — it did subscribe once.
    let (status, body) = post_voucher(
        &h.router,
        &encode_hex(&first_root.verifying_key().to_sec1_bytes()),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    assert_eq!(body["error"], "subscription_inactive");
}

/// Trial farming is bounded: past MAX_REBINDS_PER_PERIOD the transaction stops
/// moving between meshes.
#[tokio::test]
async fn rebinding_is_rate_bounded() {
    let h = rail_harness().await;
    let jws = transaction_jws("2000000000000006", SIGNED_DATE_MS, EXPIRES_MS);

    // The first bind plus MAX rebinds all succeed. Each rebind carries a
    // strictly-newer stamp (StoreKit re-signs at every read) and the SAME
    // expiry — so the budget is spent by rebinding alone, never refilled by a
    // period advance riding along, which is what makes the bound observable.
    let (status, _) = post_subscribe(&h.router, &mesh_root(0x50), &jws).await;
    assert_eq!(status, StatusCode::OK);
    for i in 0..MAX_REBINDS_PER_PERIOD {
        let root = mesh_root(0x51 + u8::try_from(i).unwrap());
        let fresh = transaction_jws(
            "2000000000000006",
            SIGNED_DATE_MS + 1_000 * (i + 1),
            EXPIRES_MS,
        );
        let (status, body) = post_subscribe(&h.router, &root, &fresh).await;
        assert_eq!(status, StatusCode::OK, "rebind {i}: {body}");
        assert_eq!(body["outcome"], "rebound");
    }

    // The next one is refused, and nothing moves.
    let farmer = mesh_root(0x60);
    let farmer_jws = transaction_jws(
        "2000000000000006",
        SIGNED_DATE_MS + 1_000 * (MAX_REBINDS_PER_PERIOD + 1),
        EXPIRES_MS,
    );
    let (status, body) = post_subscribe(&h.router, &farmer, &farmer_jws).await;
    assert_eq!(status, StatusCode::CONFLICT);
    assert_eq!(body["error"], "rebind_rate_exceeded");
    let farmer_hash = encode_hex(&root_pub_hash(&farmer.verifying_key().to_sec1_bytes()));
    assert!(
        h.repo
            .rows_for_root(&farmer_hash)
            .await
            .expect("rows")
            .is_empty(),
        "a refused rebind must write nothing"
    );
}

/// byzantion/10.4a: only a period ADVANCE may move `current_period_end` or
/// refill the rebind budget, however new the artifact's `signedDate`. Table over
/// the three relations a newer artifact's period can hold to the stored one —
/// the two non-advancing arms are the repair: without it, every renewal-status
/// flip bought three more rebinds, and a shorter period walked the expiry
/// backwards. A shorter period is an earlier purchase's, so that artifact
/// changes nothing at all, the signing time included.
#[tokio::test]
async fn only_a_period_advance_moves_the_period_or_resets_the_rebind_count() {
    const MONTH_MS: i64 = 30 * 24 * 3600 * 1000;
    // (label, the re-presented period, whether it advances)
    let cases = [
        ("longer", EXPIRES_MS + MONTH_MS, true),
        ("equal", EXPIRES_MS, false),
        ("shorter", EXPIRES_MS - MONTH_MS, false),
    ];

    for (label, new_expires, advances) in cases {
        let h = rail_harness().await;
        let txn = "2000000000000200";
        let jws = transaction_jws(txn, SIGNED_DATE_MS, EXPIRES_MS);

        // Bind, then rebind, so the counter is non-zero and observable. The
        // rebind's stamp advances (a rebind refuses a stale artifact) while its
        // period does not, so the precondition below is a spent budget and not
        // a refilled one.
        let (status, _) = post_subscribe(&h.router, &mesh_root(0x70), &jws).await;
        assert_eq!(status, StatusCode::OK, "{label}: first bind");
        let holder = mesh_root(0x71);
        let rebind_jws = transaction_jws(txn, SIGNED_DATE_MS + 500, EXPIRES_MS);
        let (status, body) = post_subscribe(&h.router, &holder, &rebind_jws).await;
        assert_eq!(status, StatusCode::OK, "{label}: rebind: {body}");
        assert_eq!(body["outcome"], "rebound", "{label}");

        let hash = encode_hex(&root_pub_hash(&holder.verifying_key().to_sec1_bytes()));
        let before = h.repo.rows_for_root(&hash).await.expect("rows");
        assert_eq!(before[0].rebind_count, 1, "{label}: precondition");

        // A strictly NEWER artifact carrying `new_expires`.
        let newer = transaction_jws(txn, EVENT_SIGNED_MS, new_expires);
        let (status, body) = post_subscribe(&h.router, &holder, &newer).await;
        assert_eq!(status, StatusCode::OK, "{label}: re-present: {body}");
        // byzantion/10 audit P28: the body reports the row's period, so the
        // non-advancing arms report the PRIOR one rather than the submission.
        let expected_period = if advances { new_expires } else { EXPIRES_MS } / 1000;
        assert_eq!(
            body["current_period_end"],
            serde_json::json!(expected_period),
            "{label}: the response must name the period the row holds"
        );

        let rows = h.repo.rows_for_root(&hash).await.expect("rows");
        assert_eq!(rows.len(), 1, "{label}");
        if advances {
            assert_eq!(
                rows[0].current_period_end,
                Some(new_expires / 1000),
                "{label}: an advance moves the period"
            );
            assert_eq!(
                rows[0].rebind_count, 0,
                "{label}: an advance refills the budget"
            );
        } else {
            assert_eq!(
                rows[0].current_period_end,
                Some(EXPIRES_MS / 1000),
                "{label}: the period must not move"
            );
            assert_eq!(
                rows[0].rebind_count, 1,
                "{label}: the budget must not refill without an advance"
            );
        }
        // The stamp is about the period the row holds, so an artifact for an
        // earlier one leaves it alone.
        let stamped = if label == "shorter" {
            SIGNED_DATE_MS + 500
        } else {
            EVENT_SIGNED_MS
        };
        assert_eq!(rows[0].last_event_signed_date, Some(stamped), "{label}");
    }
}

/// The rail's own refusals: policy mismatches and a revoked transaction.
#[tokio::test]
async fn rail_refusal_arms() {
    let h = rail_harness().await;
    let root = mesh_root(0x61);

    // Wrong product for this deployment.
    let wrong_product = sign_jws(
        &good_header(),
        &serde_json::json!({
            "bundleId": BUNDLE_ID, "productId": "relay.lifetime",
            "originalTransactionId": "2000000000000007",
            "transactionId": "t", "environment": "Sandbox",
            "signedDate": SIGNED_DATE_MS, "expiresDate": EXPIRES_MS,
        }),
    );
    let (status, body) = post_subscribe(&h.router, &root, &wrong_product).await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    assert_eq!(body["error"], "unknown_product");

    // An auto-renewable subscription always carries an expiry; its absence is
    // refused rather than read as "never expires".
    let no_expiry = sign_jws(
        &good_header(),
        &serde_json::json!({
            "bundleId": BUNDLE_ID, "productId": PRODUCT_ID,
            "originalTransactionId": "2000000000000008",
            "transactionId": "t", "environment": "Sandbox",
            "signedDate": SIGNED_DATE_MS,
        }),
    );
    let (status, body) = post_subscribe(&h.router, &root, &no_expiry).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(body["error"], "missing_expires_date");

    // A refunded transaction must not create an entitlement even on first sight.
    let revoked = sign_jws(
        &good_header(),
        &serde_json::json!({
            "bundleId": BUNDLE_ID, "productId": PRODUCT_ID,
            "originalTransactionId": "2000000000000009",
            "transactionId": "t", "environment": "Sandbox",
            "signedDate": SIGNED_DATE_MS, "expiresDate": EXPIRES_MS,
            "revocationDate": SIGNED_DATE_MS,
        }),
    );
    let (status, body) = post_subscribe(&h.router, &root, &revoked).await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    assert_eq!(body["error"], "transaction_revoked");
}

/// An unconfigured deployment does not merely refuse the rail — it has no
/// route at all, so nothing about the rail is discoverable.
#[tokio::test]
async fn the_rail_is_absent_when_unconfigured() {
    let h = harness(NO_LIMIT).await;
    for uri in [
        "/v1/subscribe",
        "/v1/subscribe/nonce",
        "/v1/appstore/notifications",
    ] {
        let response = h
            .router
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri(uri)
                    .header("content-type", "application/json")
                    .extension(ConnectInfo(SocketAddr::from(PEER)))
                    .body(Body::from("{}"))
                    .expect("request"),
            )
            .await
            .expect("oneshot");
        assert_eq!(response.status(), StatusCode::NOT_FOUND, "{uri}");
    }
}

// =============================================================================
// The notification rail (byzantion/10.4): `POST /v1/appstore/notifications`.
//
// `/v1/subscribe` gives a row its birth; these keep it true. The arm to read
// first is `a_cancellation_stops_the_mint` — it is the milestone's whole
// revenue story in one test, and the only reason the endpoint exists.
// =============================================================================

/// Notification stamps sit after the subscribe stamp so the fold's ordering
/// guard admits them, and inside the fixture chain's validity window.
const EVENT_SIGNED_MS: i64 = SIGNED_DATE_MS + 1_000;

/// Wrap a transaction JWS in a Server Notification V2 envelope, signed
/// independently by the fixture leaf — two signatures, as Apple sends them.
fn notification_jws(
    notification_type: &str,
    subtype: Option<&str>,
    signed_date_ms: i64,
    inner: Option<&str>,
) -> String {
    let mut payload = serde_json::json!({
        "notificationType": notification_type,
        "signedDate": signed_date_ms,
    });
    if let Some(subtype) = subtype {
        payload["subtype"] = serde_json::json!(subtype);
    }
    if let Some(inner) = inner {
        payload["data"] = serde_json::json!({
            "bundleId": BUNDLE_ID,
            "environment": "Sandbox",
            "signedTransactionInfo": inner,
        });
    }
    sign_jws(&good_header(), &payload)
}

async fn post_notification(
    router: &Router,
    signed_payload: &str,
) -> (StatusCode, serde_json::Value) {
    let body = serde_json::json!({ "signedPayload": signed_payload });
    post_notification_body(router, serde_json::to_vec(&body).unwrap()).await
}

async fn post_notification_body(router: &Router, body: Vec<u8>) -> (StatusCode, serde_json::Value) {
    let response = router
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/v1/appstore/notifications")
                .header("content-type", "application/json")
                .extension(ConnectInfo(SocketAddr::from(PEER)))
                .body(Body::from(body))
                .expect("request"),
        )
        .await
        .expect("oneshot");
    let status = response.status();
    let bytes = axum::body::to_bytes(response.into_body(), usize::MAX)
        .await
        .expect("body");
    let json = serde_json::from_slice(&bytes).unwrap_or(serde_json::Value::Null);
    (status, json)
}

/// A subscribed mesh that lands an active row and a verifying voucher — the
/// shared opening move for the arms below.
async fn subscribed(h: &Harness, seed: u8, transaction_id: &str) -> (SigningKey, String) {
    let root = mesh_root(seed);
    let root_pub = root.verifying_key().to_sec1_bytes().to_vec();
    let jws = transaction_jws(transaction_id, SIGNED_DATE_MS, EXPIRES_MS);
    let (status, _) = post_subscribe(&h.router, &root, &jws).await;
    assert_eq!(status, StatusCode::OK, "the opening purchase must bind");
    (root, encode_hex(&root_pub))
}

/// A request dropped just as its write begins, as when the client goes away,
/// must not keep the database's write lock: the next write would fail, and so
/// would every one after it until that connection closed.
///
/// This drops the request once its BEGIN has run, before `begin_with` returns.
/// It pins the outcome, not what brings it about: with either sqlx's own
/// rollback or the check of the store's pool broken, it stays green. The check's
/// own test is the store's
/// `a_connection_given_back_inside_a_transaction_is_closed`.
#[tokio::test]
async fn a_request_dropped_as_its_write_begins_leaves_the_service_writable() {
    use std::task::{Context, Wake, Waker};
    use std::time::{Duration, Instant};

    use sqlx::Connection as _;

    /// Counts its wakes, so the request is polled only when it has news.
    #[derive(Default)]
    struct Wakes(AtomicUsize);
    impl Wake for Wakes {
        fn wake(self: Arc<Self>) {
            self.0.fetch_add(1, Ordering::SeqCst);
        }
    }

    let h = rail_harness().await;
    let txn = "2000000000000501";
    subscribed(&h, 0xb1, txn).await;
    let inner = transaction_jws(txn, EVENT_SIGNED_MS, EXPIRES_MS + 1_000);
    let renewal = notification_jws("DID_RENEW", None, EVENT_SIGNED_MS, Some(&inner));

    // A connection outside the pool that never waits for a lock.
    let options = sqlx::sqlite::SqliteConnectOptions::new()
        .filename(h._dir.path().join("test.db"))
        .busy_timeout(Duration::ZERO);
    let mut other = sqlx::SqliteConnection::connect_with(&options)
        .await
        .expect("the other connection");

    let wakes = Arc::new(Wakes::default());
    let woken_since = async |count: usize| {
        let start = Instant::now();
        while wakes.0.load(Ordering::SeqCst) == count {
            assert!(start.elapsed() < Duration::from_secs(10), "never woken");
            tokio::time::sleep(Duration::from_millis(1)).await;
        }
    };
    {
        let waker = Waker::from(wakes.clone());
        let mut cx = Context::from_waker(&waker);
        let mut request = std::pin::pin!(post_notification(&h.router, &renewal));
        loop {
            // The write lock is taken before the poll and given back after it,
            // so the request's BEGIN never runs during one. Once the lock
            // cannot be taken, that BEGIN has run: the request is dropped there.
            if let Err(error) = sqlx::query("BEGIN IMMEDIATE").execute(&mut other).await {
                assert!(error.to_string().contains("database is locked"), "{error}");
                break;
            }
            let before = wakes.0.load(Ordering::SeqCst);
            let poll = request.as_mut().poll(&mut cx);
            assert!(poll.is_pending(), "the request finished: {poll:?}");
            sqlx::query("ROLLBACK")
                .execute(&mut other)
                .await
                .expect("the lock is given back");
            woken_since(before).await;
        }
    }

    let (status, body) = post_notification(&h.router, &renewal).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["outcome"], "renewed");
}

/// **The milestone's point.** A cancellation reaches the service as an EXPIRED
/// notification, and the very next voucher request is refused. Without this
/// endpoint the row would keep minting until its stale `current_period_end`
/// drifted past — up to a full billing period of free relay transit per lapse.
#[tokio::test]
async fn a_cancellation_stops_the_mint() {
    let h = rail_harness().await;
    let (_root, root_hex) = subscribed(&h, 0x51, "2000000000000101").await;

    let (status, _) = post_voucher(&h.router, &root_hex).await;
    assert_eq!(status, StatusCode::OK, "a paid mesh mints");

    // Turning auto-renew off does NOT end the paid-for period.
    let inner = transaction_jws("2000000000000101", EVENT_SIGNED_MS, EXPIRES_MS);
    let (status, body) = post_notification(
        &h.router,
        &notification_jws(
            "DID_CHANGE_RENEWAL_STATUS",
            Some("AUTO_RENEW_DISABLED"),
            EVENT_SIGNED_MS,
            Some(&inner),
        ),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["outcome"], "touched");
    let (status, _) = post_voucher(&h.router, &root_hex).await;
    assert_eq!(
        status,
        StatusCode::OK,
        "cancellation must not revoke the period already paid for"
    );

    // The EXPIRED that follows is what actually stops it.
    let inner = transaction_jws("2000000000000101", EVENT_SIGNED_MS + 1, EXPIRES_MS);
    let (status, body) = post_notification(
        &h.router,
        &notification_jws(
            "EXPIRED",
            Some("VOLUNTARY"),
            EVENT_SIGNED_MS + 1,
            Some(&inner),
        ),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["outcome"], "deactivated");

    let (status, body) = post_voucher(&h.router, &root_hex).await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    assert_eq!(
        body["error"], "subscription_inactive",
        "a lapsed root stays distinguishable from one that never subscribed"
    );
}

/// A renewal advances the period through the wire, not just in the fold.
#[tokio::test]
async fn a_renewal_advances_the_period() {
    let h = rail_harness().await;
    let (root, _) = subscribed(&h, 0x52, "2000000000000102").await;
    let hash = encode_hex(&root_pub_hash(&root.verifying_key().to_sec1_bytes()));

    let extended = EXPIRES_MS + 30 * 24 * 3600 * 1000;
    let inner = transaction_jws("2000000000000102", EVENT_SIGNED_MS, extended);
    let (status, body) = post_notification(
        &h.router,
        &notification_jws("DID_RENEW", None, EVENT_SIGNED_MS, Some(&inner)),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["outcome"], "renewed");

    let rows = h.repo.rows_for_root(&hash).await.expect("rows");
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].current_period_end, Some(extended / 1000));
    assert_eq!(
        rows[0].last_event_signed_date,
        Some(EVENT_SIGNED_MS),
        "the fold stamps the artifact that caused it"
    );
}

/// Apple retries for days and does not order deliveries: an EXPIRED that
/// arrives after the renewal it predates must not undo it.
#[tokio::test]
async fn a_stale_notification_cannot_undo_a_renewal() {
    let h = rail_harness().await;
    let (root, root_hex) = subscribed(&h, 0x53, "2000000000000103").await;
    let hash = encode_hex(&root_pub_hash(&root.verifying_key().to_sec1_bytes()));

    // The renewal must actually RENEW — carry a later period, not just a later
    // stamp. Re-presenting the same expiry is a Touch, which would leave this
    // test green while testing nothing its name claims.
    let renewed_to = EXPIRES_MS + 30 * 24 * 3600 * 1000;
    let inner = transaction_jws("2000000000000103", EVENT_SIGNED_MS + 10, renewed_to);
    let (status, body) = post_notification(
        &h.router,
        &notification_jws("DID_RENEW", None, EVENT_SIGNED_MS + 10, Some(&inner)),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["outcome"], "renewed", "the precondition is a renewal");

    // An older EXPIRED, delivered late.
    let stale = transaction_jws("2000000000000103", EVENT_SIGNED_MS, EXPIRES_MS);
    let (status, body) = post_notification(
        &h.router,
        &notification_jws("EXPIRED", None, EVENT_SIGNED_MS, Some(&stale)),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "a stale delivery is not an error");
    assert_eq!(body["outcome"], "ignored");
    assert_eq!(body["reason"], "stale_event");

    let rows = h.repo.rows_for_root(&hash).await.expect("rows");
    assert!(rows[0].active_at(1), "the renewal stands");
    let (status, _) = post_voucher(&h.router, &root_hex).await;
    assert_eq!(status, StatusCode::OK);
}

/// A refund ends entitlement immediately — there is no paid-for remainder to
/// honour, unlike a cancellation.
#[tokio::test]
async fn a_refund_deactivates_immediately() {
    let h = rail_harness().await;
    let (_root, root_hex) = subscribed(&h, 0x54, "2000000000000104").await;

    let inner = transaction_jws("2000000000000104", EVENT_SIGNED_MS, EXPIRES_MS);
    let (status, body) = post_notification(
        &h.router,
        &notification_jws("REFUND", None, EVENT_SIGNED_MS, Some(&inner)),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["outcome"], "deactivated");

    let (status, _) = post_voucher(&h.router, &root_hex).await;
    assert_eq!(status, StatusCode::FORBIDDEN);
}

/// The runbook's pre-purchase wiring check: a TEST notification carries no
/// `data` at all and must be accepted cleanly.
#[tokio::test]
async fn a_test_notification_is_accepted() {
    let h = rail_harness().await;
    let (status, body) = post_notification(
        &h.router,
        &notification_jws("TEST", None, EVENT_SIGNED_MS, None),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["outcome"], "ignored");
    assert_eq!(body["reason"], "test_notification");
}

/// The rail NEVER creates a row: a notification carries no root key, so an
/// event for a transaction nobody has bound is a clean no-op. This is also the
/// SUBSCRIBED-before-subscribe delivery race.
#[tokio::test]
async fn an_unknown_transaction_creates_nothing() {
    let h = rail_harness().await;
    let inner = transaction_jws("2000000000009999", EVENT_SIGNED_MS, EXPIRES_MS);
    let (status, body) = post_notification(
        &h.router,
        &notification_jws(
            "SUBSCRIBED",
            Some("INITIAL_BUY"),
            EVENT_SIGNED_MS,
            Some(&inner),
        ),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["outcome"], "ignored");
    assert_eq!(body["reason"], "unknown_transaction");
    assert!(
        h.repo.list_all().await.expect("rows").is_empty(),
        "the notification rail must never invent a row"
    );
}

/// The nested transaction is verified on its own merits — arriving inside a
/// genuine envelope earns it nothing.
#[tokio::test]
async fn the_nested_transaction_is_verified_separately() {
    let h = rail_harness().await;
    let (_root, root_hex) = subscribed(&h, 0x55, "2000000000000105").await;

    // A perfectly signed envelope wrapping a tampered inner JWS.
    let inner = transaction_jws("2000000000000105", EVENT_SIGNED_MS, EXPIRES_MS);
    let mut parts: Vec<&str> = inner.split('.').collect();
    let forged_payload = URL_SAFE_NO_PAD.encode(
        serde_json::to_vec(&serde_json::json!({
            "bundleId": BUNDLE_ID,
            "productId": PRODUCT_ID,
            "originalTransactionId": "2000000000000105",
            "transactionId": "forged",
            "environment": "Sandbox",
            "signedDate": EVENT_SIGNED_MS,
            "expiresDate": EXPIRES_MS,
        }))
        .unwrap(),
    );
    parts[1] = &forged_payload;
    let tampered = parts.join(".");

    let (status, body) = post_notification(
        &h.router,
        &notification_jws("EXPIRED", None, EVENT_SIGNED_MS, Some(&tampered)),
    )
    .await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    assert_eq!(body["error"], "bad_signature");

    let (status, _) = post_voucher(&h.router, &root_hex).await;
    assert_eq!(status, StatusCode::OK, "nothing was folded");
}

/// An unverifiable BODY is the one case worth Apple's retries — a forgery, or
/// our own stale anchor pin.
#[tokio::test]
async fn an_unverifiable_notification_is_refused() {
    let h = rail_harness().await;
    let inner = transaction_jws("2000000000000106", EVENT_SIGNED_MS, EXPIRES_MS);
    let good = notification_jws("EXPIRED", None, EVENT_SIGNED_MS, Some(&inner));

    // alg:none over the same payload — the classic probe.
    let mut header = good_header();
    header["alg"] = serde_json::json!("none");
    let unsigned = format!(
        "{}.{}.",
        URL_SAFE_NO_PAD.encode(serde_json::to_vec(&header).unwrap()),
        good.split('.').nth(1).unwrap()
    );
    let (status, body) = post_notification(&h.router, &unsigned).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    assert_eq!(body["error"], "unsupported_alg");

    // And a body that is not a JWS at all.
    let (status, _) = post_notification(&h.router, "not a jws").await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);

    // A body that is not even JSON.
    let (status, _) = post_notification_body(&h.router, b"<xml/>".to_vec()).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
}

/// A genuine artifact for another app is not ours to fold — and answering a
/// refusal would ask Apple to redeliver it for days.
#[tokio::test]
async fn a_foreign_notification_is_accepted_but_not_folded() {
    let h = rail_harness().await;
    let (_root, root_hex) = subscribed(&h, 0x56, "2000000000000107").await;

    let foreign = sign_jws(
        &good_header(),
        &serde_json::json!({
            "bundleId": "systems.proxenos.SomeOtherApp",
            "productId": PRODUCT_ID,
            "originalTransactionId": "2000000000000107",
            "transactionId": "2000000000000107-x",
            "environment": "Sandbox",
            "signedDate": EVENT_SIGNED_MS,
            "expiresDate": EXPIRES_MS,
        }),
    );
    let (status, body) = post_notification(
        &h.router,
        &notification_jws("EXPIRED", None, EVENT_SIGNED_MS, Some(&foreign)),
    )
    .await;
    assert_eq!(
        status,
        StatusCode::OK,
        "genuine but not ours: accepted, so Apple stops retrying"
    );
    assert_eq!(body["reason"], "bundle_id_mismatch");

    let (status, _) = post_voucher(&h.router, &root_hex).await;
    assert_eq!(status, StatusCode::OK, "our row was not touched");
}

/// The work these routes do is ECDSA over attacker-supplied bytes, so the
/// bound belongs before the parse.
#[tokio::test]
async fn an_oversized_body_is_refused() {
    let h = rail_harness().await;
    let body = vec![b'x'; proxenos_entitlementd::notifications::MAX_JWS_BODY_BYTES + 1];
    let (status, _) = post_notification_body(&h.router, body).await;
    assert_eq!(status, StatusCode::PAYLOAD_TOO_LARGE);
}

// =============================================================================
// Rebind integrity (the phase-10 audit, P3). The rebind branch used to read
// neither the artifact's stamp nor the row's status, so an archived pre-refund
// JWS — which carries no `revocationDate` and so passes every gate upstream of
// the store — could walk ONE paid subscription across unboundedly many meshes.
// Each arm below was an exploit before it was a test.
// =============================================================================

/// One month, for periods that must differ observably.
const MONTH_MS: i64 = 30 * 24 * 3600 * 1000;

/// The exploit, closed: a stale artifact may RECONFIRM a binding (the same-root
/// `unchanged` arm) but never MOVE one.
///
/// Before the fix this replay was the whole farm: the rebind wrote the stale
/// artifact's EARLIER period, which made the holder's next ordinary bind look
/// like a period advance, and an advance resets `rebind_count` — so alternating
/// two artifacts walked one subscription across mesh after mesh, each cycle
/// ending with a full budget and a paid voucher for a fresh root.
#[tokio::test]
async fn a_stale_artifact_cannot_move_a_binding_or_refill_the_budget() {
    let h = rail_harness().await;
    let txn = "2000000000000300";
    let holder = mesh_root(0x80);
    let farmer = mesh_root(0x81);

    // The holder binds the NEWER artifact.
    let fresh = transaction_jws(txn, SIGNED_DATE_MS + 5_000, EXPIRES_MS + MONTH_MS);
    let (status, _) = post_subscribe(&h.router, &holder, &fresh).await;
    assert_eq!(status, StatusCode::OK);

    // The farmer presents the archived one — older stamp, shorter period.
    let archived = transaction_jws(txn, SIGNED_DATE_MS, EXPIRES_MS);
    let (status, body) = post_subscribe(&h.router, &farmer, &archived).await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    assert_eq!(body["error"], "rebind_stale_artifact");

    // Nothing moved, in either direction.
    let farmer_hash = encode_hex(&root_pub_hash(&farmer.verifying_key().to_sec1_bytes()));
    assert!(
        h.repo
            .rows_for_root(&farmer_hash)
            .await
            .expect("rows")
            .is_empty(),
        "a refused rebind must write nothing"
    );
    let holder_hash = encode_hex(&root_pub_hash(&holder.verifying_key().to_sec1_bytes()));
    let rows = h.repo.rows_for_root(&holder_hash).await.expect("rows");
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].rebind_count, 0, "the budget was not refilled");
    assert_eq!(
        rows[0].current_period_end,
        Some((EXPIRES_MS + MONTH_MS) / 1000),
        "the period was not walked backwards"
    );
    assert!(rows[0].active_at(now_unix()));

    // And the farmer is a stranger to the store — not merely unentitled.
    let (status, body) = post_voucher(
        &h.router,
        &encode_hex(&farmer.verifying_key().to_sec1_bytes()),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    assert_eq!(body["error"], "unknown_root");
}

/// A SHORTER period moves nothing, also when Apple signed it later.
///
/// Pinned separately from the arm above because here the signing time alone would
/// admit the artifact: a rebind that wrote its period would set the row up so the
/// next bind reads as an advance and refills the rebind budget.
#[tokio::test]
async fn a_rebind_never_lowers_the_period() {
    let h = rail_harness().await;
    let txn = "2000000000000301";
    let first = mesh_root(0x82);
    let second = mesh_root(0x83);
    let long = EXPIRES_MS + MONTH_MS;

    let (status, _) = post_subscribe(
        &h.router,
        &first,
        &transaction_jws(txn, SIGNED_DATE_MS, long),
    )
    .await;
    assert_eq!(status, StatusCode::OK);

    // Newer stamp, SHORTER period.
    let (status, body) = post_subscribe(
        &h.router,
        &second,
        &transaction_jws(txn, SIGNED_DATE_MS + 1_000, EXPIRES_MS),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    assert_eq!(body["error"], "rebind_stale_artifact");

    // The held purchase's own copy moves the row, and the follow-up does NOT read
    // as an advance, so the budget stays spent — this is the assertion the exploit
    // needed to fail.
    let hash = encode_hex(&root_pub_hash(&second.verifying_key().to_sec1_bytes()));
    for (signed, outcome) in [(2_000, "rebound"), (3_000, "updated")] {
        let jws = transaction_jws(txn, SIGNED_DATE_MS + signed, long);
        let (status, body) = post_subscribe(&h.router, &second, &jws).await;
        assert_eq!(status, StatusCode::OK, "{body}");
        assert_eq!(body["outcome"], outcome);
        assert_eq!(body["current_period_end"], long / 1000);
    }
    let rows = h.repo.rows_for_root(&hash).await.expect("rows");
    assert_eq!(
        rows[0].rebind_count, 1,
        "a non-advancing re-present must not refill the budget"
    );
}

/// A refunded subscription cannot entitle a fresh mesh.
///
/// REFUND deliberately leaves `rail_subscription_id` in place, so the row stays
/// findable — and it stamps the row with the refund's own, later `signedDate`.
/// The archived pre-refund JWS is therefore stale by construction, which is
/// what the rebind arm's first guard catches. Before the fix this minted
/// paid-tier vouchers for a subscription Apple had already refunded.
#[tokio::test]
async fn a_refunded_transaction_cannot_be_rebound_to_a_fresh_root() {
    let h = rail_harness().await;
    let txn = "2000000000000302";
    let (_root, root_hex) = subscribed(&h, 0x84, txn).await;

    let inner = transaction_jws(txn, EVENT_SIGNED_MS, EXPIRES_MS);
    let (status, body) = post_notification(
        &h.router,
        &notification_jws("REFUND", None, EVENT_SIGNED_MS, Some(&inner)),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["outcome"], "deactivated");
    let (status, _) = post_voucher(&h.router, &root_hex).await;
    assert_eq!(
        status,
        StatusCode::FORBIDDEN,
        "the refunded mesh is cut off"
    );

    // The archived purchase, replayed under a mesh that never paid.
    let farmer = mesh_root(0x85);
    let archived = transaction_jws(txn, SIGNED_DATE_MS, EXPIRES_MS);
    let (status, body) = post_subscribe(&h.router, &farmer, &archived).await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    assert_eq!(body["error"], "rebind_stale_artifact");

    let farmer_hash = encode_hex(&root_pub_hash(&farmer.verifying_key().to_sec1_bytes()));
    assert!(
        h.repo
            .rows_for_root(&farmer_hash)
            .await
            .expect("rows")
            .is_empty(),
        "a refunded transaction must not entitle a fresh root"
    );
    // No row at all — so the farmer is unknown, not inactive.
    let (status, body) = post_voucher(
        &h.router,
        &encode_hex(&farmer.verifying_key().to_sec1_bytes()),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    assert_eq!(body["error"], "unknown_root");
}

/// The SAME refund, in the other order — and the order is the whole finding.
///
/// `a_refunded_transaction_cannot_be_rebound_to_a_fresh_root` above works
/// because a row existed when the REFUND landed, so the refund could stamp it.
/// Refund BEFORE any `/v1/subscribe` leaves nothing to stamp: Rule 1 drops the
/// notification as `unknown_transaction`, Apple never resends it (V2 retries
/// only on non-2xx), and the archived pre-refund JWS then meets a first-bind
/// arm that has no row to compare against. Every P3 guard is structurally
/// inapplicable there.
///
/// Notification-before-bind is not hypothetical: at the 10.5b rehearsal the
/// SUBSCRIBED/INITIAL_BUY notification beat the bind and folded
/// `unknown_transaction` (see `tests/fixtures/appstore/README.md`).
#[tokio::test]
async fn a_refund_before_the_first_bind_cannot_create_a_subscription() {
    // The rail reports what the archived artifact cannot: this purchase was
    // refunded. That is the ONLY thing standing between the replay and an
    // active row here — no prior row exists for any other guard to consult.
    let (h, rail_calls) = rail_harness_with(RailAnswer::Revoked).await;
    let txn = "2000000000000310";

    // The refund lands with NOTHING bound. Both assertions are the test's own
    // discrimination: without them this silently degenerates into
    // `a_refund_deactivates_immediately`, which passes for the wrong reason.
    let inner = transaction_jws(txn, EVENT_SIGNED_MS, EXPIRES_MS);
    let (status, body) = post_notification(
        &h.router,
        &notification_jws("REFUND", None, EVENT_SIGNED_MS, Some(&inner)),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "Apple must not be asked to resend");
    assert_eq!(body["outcome"], "ignored");
    assert_eq!(
        body["reason"], "unknown_transaction",
        "the precondition IS that no row existed to fold onto"
    );
    assert!(
        h.repo.list_all().await.expect("rows").is_empty(),
        "the rail never creates, so nothing recorded the revocation"
    );

    // The archived pre-refund artifact — no `revocationDate`, so it passes
    // every gate upstream of the store — presented for the first time.
    let buyer = mesh_root(0x88);
    let archived = transaction_jws(txn, SIGNED_DATE_MS, EXPIRES_MS);
    let (status, body) = post_subscribe(&h.router, &buyer, &archived).await;
    assert_eq!(
        status,
        StatusCode::FORBIDDEN,
        "a refunded purchase must not create a subscription on its first \
         presentation either; got {body}"
    );
    assert_eq!(body["error"], "subscription_not_live");

    let buyer_hash = encode_hex(&root_pub_hash(&buyer.verifying_key().to_sec1_bytes()));
    assert!(
        h.repo
            .rows_for_root(&buyer_hash)
            .await
            .expect("rows")
            .is_empty(),
        "no row, so nothing to mint against"
    );
    let (status, body) = post_voucher(
        &h.router,
        &encode_hex(&buyer.verifying_key().to_sec1_bytes()),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    assert_eq!(body["error"], "unknown_root");
    assert_eq!(
        rail_calls.load(Ordering::SeqCst),
        1,
        "the refusal came from asking the rail, not from anything upstream"
    );
}

/// The guard must not be a wall: a genuinely live purchase still binds on its
/// first presentation, and mints.
#[tokio::test]
async fn a_live_subscription_still_binds_on_its_first_presentation() {
    let (h, rail_calls) = rail_harness_with(RailAnswer::Live).await;
    let root = mesh_root(0x89);
    let jws = transaction_jws("2000000000000311", SIGNED_DATE_MS, EXPIRES_MS);

    let (status, body) = post_subscribe(&h.router, &root, &jws).await;
    assert_eq!(status, StatusCode::OK, "body: {body}");
    assert_eq!(body["outcome"], "created");
    assert_eq!(rail_calls.load(Ordering::SeqCst), 1);

    let (status, _) = post_voucher(
        &h.router,
        &encode_hex(&root.verifying_key().to_sec1_bytes()),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "the bound row mints");
}

/// The fail-closed posture, and the blast radius it is scoped to.
///
/// An unreachable rail refuses NEW first binds — loud, attended,
/// self-correcting, and costing that customer nothing (Apple holds the
/// transaction and re-delivers it). It must not touch anybody already bound:
/// `/v1/voucher` resolves through a pure store read and never waits on Apple,
/// which is the entire argument for choosing fail-closed here.
#[tokio::test]
async fn an_unreachable_rail_refuses_a_first_bind_and_leaves_the_fleet_minting() {
    let (h, _) = rail_harness_with(RailAnswer::Live).await;
    let (_bound, bound_hex) = subscribed(&h, 0x8a, "2000000000000312").await;

    // The same store, now served with the rail down.
    let signer = SoftwareVoucherSigner::new(VoucherIssuerKey::generate());
    let down = router(
        AppState::new(h.repo.clone(), Arc::new(signer), NO_LIMIT).with_app_store(AppStoreConfig {
            policy: AppStorePolicy {
                bundle_id: BUNDLE_ID.to_string(),
                product_ids: vec![PRODUCT_ID.to_string()],
                environment: Environment::Sandbox,
            },
            anchors: common::chain().anchors(),
            liveness: LivenessCheck::Rail(FakeRail::new(RailAnswer::Unavailable).0),
        }),
    );

    let newcomer = mesh_root(0x8b);
    let jws = transaction_jws("2000000000000313", SIGNED_DATE_MS, EXPIRES_MS);
    let (status, body) = post_subscribe(&down, &newcomer, &jws).await;
    assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE, "{body}");
    assert_eq!(body["error"], "rail_unavailable");
    let newcomer_hash = encode_hex(&root_pub_hash(&newcomer.verifying_key().to_sec1_bytes()));
    assert!(
        h.repo
            .rows_for_root(&newcomer_hash)
            .await
            .expect("rows")
            .is_empty(),
        "a refused first bind writes nothing, so a retry needs only a fresh nonce"
    );

    // And the seat that already paid is untouched by Apple being down.
    let (status, _) = post_voucher(&down, &bound_hex).await;
    assert_eq!(
        status,
        StatusCode::OK,
        "an existing subscriber keeps minting through a rail outage"
    );
}

/// Only a FIRST bind consults the rail — the scope the fail-closed argument
/// depends on. A renewal and a rebind both have a row whose own event history
/// is the guard (the audit's P3 fix), so neither may wait on Apple.
#[tokio::test]
async fn only_a_first_bind_consults_the_rail() {
    let (h, rail_calls) = rail_harness_with(RailAnswer::Live).await;
    let txn = "2000000000000314";
    let (root, _root_hex) = subscribed(&h, 0x8c, txn).await;
    assert_eq!(rail_calls.load(Ordering::SeqCst), 1, "the first bind asked");

    // A same-root renewal: a fresher artifact carrying a later period.
    let renewal = transaction_jws(txn, SIGNED_DATE_MS + 1_000, EXPIRES_MS + 1_000);
    let (status, body) = post_subscribe(&h.router, &root, &renewal).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["outcome"], "updated");

    // A cross-root rebind: a legitimate re-rooted mesh.
    let replacement = mesh_root(0x8d);
    let moved = transaction_jws(txn, SIGNED_DATE_MS + 2_000, EXPIRES_MS + 1_000);
    let (status, body) = post_subscribe(&h.router, &replacement, &moved).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["outcome"], "rebound");

    assert_eq!(
        rail_calls.load(Ordering::SeqCst),
        1,
        "neither a renewal nor a rebind may put Apple on the path"
    );
}

/// Apple's own API is not a trust shortcut, and neither is Apple's own answer:
/// a genuine reply about a DIFFERENT app does not confirm anything here.
#[tokio::test]
async fn the_rail_answer_is_re_checked_against_this_deployments_claims() {
    let (h, _) = rail_harness_with(RailAnswer::ForeignApp).await;
    let root = mesh_root(0x8e);
    let jws = transaction_jws("2000000000000315", SIGNED_DATE_MS, EXPIRES_MS);

    let (status, body) = post_subscribe(&h.router, &root, &jws).await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{body}");
    assert_eq!(body["error"], "subscription_not_live");
    assert!(h.repo.list_all().await.expect("rows").is_empty());

    // And an answer about nothing at all is refused the same way — the rail
    // having no record of a purchase is not a reason to believe the artifact.
    let (h, _) = rail_harness_with(RailAnswer::Unknown).await;
    let (status, body) = post_subscribe(&h.router, &root, &jws).await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{body}");
    assert_eq!(body["error"], "subscription_not_live");
}

/// The second guard, reached only when the artifact IS newer than the
/// deactivating event: a dead subscription has nothing to move.
#[tokio::test]
async fn an_inactive_subscription_cannot_be_rebound_without_a_later_period() {
    let h = rail_harness().await;
    let txn = "2000000000000303";
    let (_root, _root_hex) = subscribed(&h, 0x86, txn).await;

    let inner = transaction_jws(txn, EVENT_SIGNED_MS, EXPIRES_MS);
    let (status, _) = post_notification(
        &h.router,
        &notification_jws("REFUND", None, EVENT_SIGNED_MS, Some(&inner)),
    )
    .await;
    assert_eq!(status, StatusCode::OK);

    // Strictly newer than the refund, and carrying the SAME period — so it
    // clears the staleness guard and lands on the inactive-row one.
    let farmer = mesh_root(0x87);
    let newer = transaction_jws(txn, EVENT_SIGNED_MS + 1_000, EXPIRES_MS);
    let (status, body) = post_subscribe(&h.router, &farmer, &newer).await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{body}");
    assert_eq!(body["error"], "rebind_subscription_inactive");

    let farmer_hash = encode_hex(&root_pub_hash(&farmer.verifying_key().to_sec1_bytes()));
    assert!(
        h.repo
            .rows_for_root(&farmer_hash)
            .await
            .expect("rows")
            .is_empty()
    );
}

/// The escape hatch, so nobody later "tightens" the guard above into a blanket
/// never-rebind-out-of-inactive: a genuine resubscribe keeps the same
/// `originalTransactionId` and DOES carry a later period, and a re-rooted mesh
/// must still be able to claim it.
#[tokio::test]
async fn a_resubscribe_may_rebind_an_inactive_subscription() {
    let h = rail_harness().await;
    let txn = "2000000000000304";
    let (_root, _root_hex) = subscribed(&h, 0x88, txn).await;

    let inner = transaction_jws(txn, EVENT_SIGNED_MS, EXPIRES_MS);
    let (status, _) = post_notification(
        &h.router,
        &notification_jws("REFUND", None, EVENT_SIGNED_MS, Some(&inner)),
    )
    .await;
    assert_eq!(status, StatusCode::OK);

    // Newer AND carrying a later period: a real resubscribe.
    let rerooted = mesh_root(0x89);
    let resubscribe = transaction_jws(txn, EVENT_SIGNED_MS + 1_000, EXPIRES_MS + MONTH_MS);
    let (status, body) = post_subscribe(&h.router, &rerooted, &resubscribe).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["outcome"], "rebound");

    let hash = encode_hex(&root_pub_hash(&rerooted.verifying_key().to_sec1_bytes()));
    let rows = h.repo.rows_for_root(&hash).await.expect("rows");
    assert_eq!(rows.len(), 1);
    assert!(rows[0].active_at(now_unix()));
    assert_eq!(
        rows[0].current_period_end,
        Some((EXPIRES_MS + MONTH_MS) / 1000)
    );
    assert_eq!(rows[0].rebind_count, 1);

    let (status, _) = post_voucher(
        &h.router,
        &encode_hex(&rerooted.verifying_key().to_sec1_bytes()),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "a resubscribed mesh mints again");
}

// =============================================================================
// Notification ordering vs period arithmetic (the phase-10 audit, P4 + P5).
// The fold's strictly-newer guard used to sit above the type dispatch, so it
// governed advances as well as deactivations. Two defects fell out of that one
// placement, and they run in opposite directions. The guard is gone:
// `appstore::order` compares the purchase first, and signing times only between
// words on one purchase.
// =============================================================================

/// P4: a newer notification that advances nothing must not refill the H5(a)
/// rebind budget.
///
/// `rebind_count = 0` was a literal in the Renew UPDATE, and `fold` emitted
/// Renew for any newer SUBSCRIBED/DID_RENEW regardless of period. So a caller
/// who burned their whole budget in the window between `/v1/subscribe` and
/// Apple's asynchronous delivery had it refilled by an event that advanced
/// nothing.
#[tokio::test]
async fn a_non_advancing_renewal_notification_does_not_refill_the_rebind_budget() {
    let h = rail_harness().await;
    let txn = "2000000000000400";

    // Spend the whole budget. Each rebind advances the stamp and holds the
    // expiry, so nothing refills it along the way.
    let (status, _) = post_subscribe(
        &h.router,
        &mesh_root(0x90),
        &transaction_jws(txn, SIGNED_DATE_MS, EXPIRES_MS),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    for i in 0..MAX_REBINDS_PER_PERIOD {
        let root = mesh_root(0x91 + u8::try_from(i).unwrap());
        let jws = transaction_jws(txn, SIGNED_DATE_MS + 100 * (i + 1), EXPIRES_MS);
        let (status, body) = post_subscribe(&h.router, &root, &jws).await;
        assert_eq!(status, StatusCode::OK, "rebind {i}: {body}");
    }
    let holder = mesh_root(0x91 + u8::try_from(MAX_REBINDS_PER_PERIOD - 1).unwrap());
    let holder_hash = encode_hex(&root_pub_hash(&holder.verifying_key().to_sec1_bytes()));
    let rows = h.repo.rows_for_root(&holder_hash).await.expect("rows");
    assert_eq!(rows[0].rebind_count, MAX_REBINDS_PER_PERIOD, "budget spent");

    // A newer SUBSCRIBED carrying the SAME period: ordering only.
    let inner = transaction_jws(txn, EVENT_SIGNED_MS, EXPIRES_MS);
    let (status, body) = post_notification(
        &h.router,
        &notification_jws(
            "SUBSCRIBED",
            Some("INITIAL_BUY"),
            EVENT_SIGNED_MS,
            Some(&inner),
        ),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        body["outcome"], "touched",
        "a non-advancing renewal records the ordering and nothing else"
    );

    let rows = h.repo.rows_for_root(&holder_hash).await.expect("rows");
    assert_eq!(
        rows[0].rebind_count, MAX_REBINDS_PER_PERIOD,
        "the budget must not refill"
    );
    assert_eq!(
        rows[0].current_period_end,
        Some(EXPIRES_MS / 1000),
        "and the period must not move"
    );

    // The bound still holds. A strictly-newer, non-advancing artifact so the
    // RATE arm is the one that fires, not the staleness arm.
    let farmer = mesh_root(0x9f);
    let jws = transaction_jws(txn, EVENT_SIGNED_MS + 1_000, EXPIRES_MS);
    let (status, body) = post_subscribe(&h.router, &farmer, &jws).await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    assert_eq!(body["error"], "rebind_rate_exceeded");
}

/// P5: a `DID_RENEW` Apple delivers late still advances the period.
///
/// Before the fix, a `DID_CHANGE_RENEWAL_STATUS` that overtook the renewal it
/// followed stamped the row, and the renewal was then discarded as
/// `stale_event` — the row kept its old period and lapsed a full period early,
/// with no self-healing path, because the next event is the EXPIRED.
#[tokio::test]
async fn a_delayed_renewal_still_advances_the_period() {
    let h = rail_harness().await;
    let txn = "2000000000000401";
    let (root, root_hex) = subscribed(&h, 0xa0, txn).await;
    let hash = encode_hex(&root_pub_hash(&root.verifying_key().to_sec1_bytes()));

    // The Touch at S2 lands FIRST and stamps the row.
    let s2 = EVENT_SIGNED_MS + 2_000;
    let inner = transaction_jws(txn, s2, EXPIRES_MS);
    let (status, body) = post_notification(
        &h.router,
        &notification_jws("DID_CHANGE_RENEWAL_STATUS", None, s2, Some(&inner)),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["outcome"], "touched");

    // The DID_RENEW it followed arrives at S1 < S2, carrying a later period.
    let s1 = EVENT_SIGNED_MS + 1_000;
    let renewed_to = EXPIRES_MS + 30 * 24 * 3600 * 1000;
    let inner = transaction_jws(txn, s1, renewed_to);
    let (status, body) = post_notification(
        &h.router,
        &notification_jws("DID_RENEW", None, s1, Some(&inner)),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["outcome"], "renewed", "a late renewal still renews");

    let rows = h.repo.rows_for_root(&hash).await.expect("rows");
    assert_eq!(
        rows[0].current_period_end,
        Some(renewed_to / 1000),
        "the period advanced"
    );
    assert_eq!(
        rows[0].last_event_signed_date,
        Some(s1),
        "and the stamp is the renewal's own: S2 was about the period before"
    );
    let (status, _) = post_voucher(&h.router, &root_hex).await;
    assert_eq!(status, StatusCode::OK);
}

/// The guard on P5's relaxation. Renew writes `status = 'active'`, so a
/// `DID_RENEW` delivered after the `REFUND` it predates would otherwise
/// resurrect a refunded row — and hand it a longer period than it ever had.
#[tokio::test]
async fn a_delayed_renewal_cannot_revive_a_refunded_row() {
    let h = rail_harness().await;
    let txn = "2000000000000402";
    let (_root, root_hex) = subscribed(&h, 0xa1, txn).await;

    // Apple refunds the RENEWED period, and that notice arrives first.
    let s2 = EVENT_SIGNED_MS + 2_000;
    let renewed_to = EXPIRES_MS + MONTH_MS;
    let inner = revoked_transaction_jws(txn, s2, renewed_to);
    let (status, body) = post_notification(
        &h.router,
        &notification_jws("REFUND", None, s2, Some(&inner)),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["outcome"], "deactivated");
    let (status, _) = post_voucher(&h.router, &root_hex).await;
    assert_eq!(status, StatusCode::FORBIDDEN);

    // The renewal it refunds, late.
    let inner = transaction_jws(txn, EVENT_SIGNED_MS + 1_000, renewed_to);
    let (status, body) = post_notification(
        &h.router,
        &notification_jws("DID_RENEW", None, EVENT_SIGNED_MS + 1_000, Some(&inner)),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["outcome"], "ignored");
    assert_eq!(body["reason"], "stale_event");

    let (status, body) = post_voucher(&h.router, &root_hex).await;
    assert_eq!(status, StatusCode::FORBIDDEN, "the refund stands");
    assert_eq!(body["error"], "subscription_inactive");
}

/// A lapsed mesh pays again (t13/76). Apple signs the purchase notice, then a
/// renewal-status change, and may deliver them in either order: both end on the
/// same row, and the mesh mints from the first one that arrives.
#[tokio::test]
async fn a_resubscribe_entitles_in_either_delivery_order() {
    let purchase = ("SUBSCRIBED", Some("RESUBSCRIBE"), EVENT_SIGNED_MS + 1_000);
    let status_change = (
        "DID_CHANGE_RENEWAL_STATUS",
        Some("AUTO_RENEW_DISABLED"),
        EVENT_SIGNED_MS + 2_000,
    );
    let paid_to = EXPIRES_MS + MONTH_MS;
    for (first, second) in [(purchase, status_change), (status_change, purchase)] {
        let h = rail_harness().await;
        let txn = "2000000000000403";
        let (root, root_hex) = subscribed(&h, 0xa2, txn).await;
        let hash = encode_hex(&root_pub_hash(&root.verifying_key().to_sec1_bytes()));

        let inner = transaction_jws(txn, EVENT_SIGNED_MS, EXPIRES_MS);
        let expired = notification_jws("EXPIRED", None, EVENT_SIGNED_MS, Some(&inner));
        let (_, body) = post_notification(&h.router, &expired).await;
        assert_eq!(body["outcome"], "deactivated");
        let (status, _) = post_voucher(&h.router, &root_hex).await;
        assert_eq!(status, StatusCode::FORBIDDEN);

        for (kind, subtype, signed) in [first, second] {
            let inner = transaction_jws(txn, signed, paid_to);
            let event = notification_jws(kind, subtype, signed, Some(&inner));
            let (status, _) = post_notification(&h.router, &event).await;
            assert_eq!(status, StatusCode::OK);
            let (status, body) = post_voucher(&h.router, &root_hex).await;
            assert_eq!(
                status,
                StatusCode::OK,
                "{} first, after {kind}: {body}",
                first.0
            );
        }

        let rows = h.repo.rows_for_root(&hash).await.expect("rows");
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].current_period_end, Some(paid_to / 1000));
        assert_eq!(
            rows[0].last_event_signed_date,
            Some(status_change.2),
            "the newest stamp, whichever arrived last"
        );
    }
}

/// The revival moves the stamp, so the order of signing holds on both sides of
/// it for the purchase it names: that purchase's `REFUND` signed before the
/// status change is stale, and one signed after it deactivates.
#[tokio::test]
async fn a_refund_is_ordered_against_the_revival() {
    let h = rail_harness().await;
    let txn = "2000000000000404";
    let (_root, root_hex) = subscribed(&h, 0xa3, txn).await;
    let paid_to = EXPIRES_MS + MONTH_MS;
    let revived_at = EVENT_SIGNED_MS + 2_000;

    for (kind, signed, expires, outcome, voucher) in [
        (
            "EXPIRED",
            EVENT_SIGNED_MS,
            EXPIRES_MS,
            "deactivated",
            StatusCode::FORBIDDEN,
        ),
        (
            "DID_CHANGE_RENEWAL_STATUS",
            revived_at,
            paid_to,
            "renewed",
            StatusCode::OK,
        ),
        ("REFUND", revived_at - 1, paid_to, "ignored", StatusCode::OK),
        (
            "REFUND",
            revived_at + 1,
            paid_to,
            "deactivated",
            StatusCode::FORBIDDEN,
        ),
    ] {
        let inner = transaction_jws(txn, signed, expires);
        let event = notification_jws(kind, None, signed, Some(&inner));
        let (_, body) = post_notification(&h.router, &event).await;
        assert_eq!(body["outcome"], outcome, "{kind} at {signed}: {body}");
        let (status, _) = post_voucher(&h.router, &root_hex).await;
        assert_eq!(status, voucher, "{kind} at {signed}");
    }
}

/// The rebind budget refills once per paid period: not on a status change that
/// advances nothing, once on the revival, and not again when the purchase it
/// overtook arrives.
#[tokio::test]
async fn a_revival_refills_the_rebind_budget_once() {
    let h = rail_harness().await;
    let txn = "2000000000000405";
    let _ = subscribed(&h, 0xa4, txn).await;
    for i in 0..MAX_REBINDS_PER_PERIOD {
        let root = mesh_root(0xa5 + u8::try_from(i).unwrap());
        let jws = transaction_jws(txn, SIGNED_DATE_MS + 100 * (i + 1), EXPIRES_MS);
        let (status, body) = post_subscribe(&h.router, &root, &jws).await;
        assert_eq!(status, StatusCode::OK, "rebind {i}: {body}");
    }
    let hash_of =
        |root: &SigningKey| encode_hex(&root_pub_hash(&root.verifying_key().to_sec1_bytes()));
    let holder = hash_of(&mesh_root(
        0xa5 + u8::try_from(MAX_REBINDS_PER_PERIOD - 1).unwrap(),
    ));
    let paid_to = EXPIRES_MS + MONTH_MS;
    let status_change = "DID_CHANGE_RENEWAL_STATUS";

    for (kind, signed, expires, outcome, rebinds) in [
        (
            "EXPIRED",
            EVENT_SIGNED_MS,
            EXPIRES_MS,
            "deactivated",
            MAX_REBINDS_PER_PERIOD,
        ),
        (
            status_change,
            EVENT_SIGNED_MS + 1_000,
            EXPIRES_MS,
            "touched",
            MAX_REBINDS_PER_PERIOD,
        ),
        (
            status_change,
            EVENT_SIGNED_MS + 3_000,
            paid_to,
            "renewed",
            0,
        ),
    ] {
        let inner = transaction_jws(txn, signed, expires);
        let event = notification_jws(kind, None, signed, Some(&inner));
        let (_, body) = post_notification(&h.router, &event).await;
        assert_eq!(body["outcome"], outcome, "{kind} at {signed}: {body}");
        let rows = h.repo.rows_for_root(&holder).await.expect("rows");
        assert_eq!(rows[0].rebind_count, rebinds, "{kind} at {signed}");
    }

    // The mesh re-roots, which spends one; then the overtaken purchase arrives.
    let rerooted = mesh_root(0xaf);
    let jws = transaction_jws(txn, EVENT_SIGNED_MS + 4_000, paid_to);
    let (status, body) = post_subscribe(&h.router, &rerooted, &jws).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let late = EVENT_SIGNED_MS + 2_000;
    let inner = transaction_jws(txn, late, paid_to);
    let event = notification_jws("SUBSCRIBED", Some("RESUBSCRIBE"), late, Some(&inner));
    let (_, body) = post_notification(&h.router, &event).await;
    assert_eq!(body["reason"], "stale_event", "{body}");
    let rows = h
        .repo
        .rows_for_root(&hash_of(&rerooted))
        .await
        .expect("rows");
    assert_eq!(rows[0].rebind_count, 1, "the budget refills once");
}

/// A transaction as Apple signs it once it is refunded.
fn revoked_transaction_jws(
    original_transaction_id: &str,
    signed_date_ms: i64,
    expires_ms: i64,
) -> String {
    sign_jws(
        &good_header(),
        &serde_json::json!({
            "bundleId": BUNDLE_ID,
            "productId": PRODUCT_ID,
            "originalTransactionId": original_transaction_id,
            "transactionId": format!("{original_transaction_id}-2"),
            "environment": "Sandbox",
            "signedDate": signed_date_ms,
            "expiresDate": expires_ms,
            "revocationDate": signed_date_ms,
        }),
    )
}

/// What Apple says about one subscription, signed in this order except for
/// `OldCopy`, which is signed last of all.
#[derive(Clone, Copy, Debug)]
enum Said {
    /// `DID_RENEW` into the second period.
    Renewal,
    /// `REFUND` of the second period.
    Refund,
    /// The second period's copy, once Apple has reversed that refund.
    Reversal,
    /// The same, from a mesh that does not hold the row.
    ReversalElsewhere,
    /// `REFUND` of the first period.
    OldRefund,
    /// `SUBSCRIBED` into a third period.
    Resubscribe,
    /// The first period's copy.
    OldCopy,
    /// The same, from another mesh, which may not take the row with it.
    OldCopyElsewhere,
}

/// The end depends on what Apple signed, never on the order of arrival. Each
/// row is an order that once ended wrong, beside one that did not. The pure
/// rule is run over every order in `appstore::order`; this is the same rule
/// through both routes and the store.
#[tokio::test]
async fn the_order_of_arrival_does_not_decide_who_is_entitled() {
    use Said::*;
    let (first, second, third) = (EXPIRES_MS, EXPIRES_MS + MONTH_MS, EXPIRES_MS + 2 * MONTH_MS);
    let at = |n: i64| EVENT_SIGNED_MS + n * 1_000;
    let rows: [(&[Said], Option<i64>); 17] = [
        // The second period is refunded, whatever comes with it.
        (&[Renewal, Refund, OldCopy], None),
        (&[Refund, OldCopy, Renewal], None),
        (&[Renewal, OldCopy, Refund], None),
        (&[Renewal, OldCopyElsewhere, Refund], None),
        (&[OldCopy, Renewal, Refund], None),
        (&[OldCopy, Refund, Renewal], None),
        // Paid again.
        (&[Refund, Resubscribe], Some(third)),
        (&[OldCopy, Refund, Resubscribe], Some(third)),
        (&[Resubscribe, Refund, OldCopy], Some(third)),
        // Refunded, and the refund reversed.
        (&[Refund, Reversal], Some(second)),
        (&[OldCopy, Refund, Reversal, Renewal], Some(second)),
        (&[Reversal, Refund], Some(second)),
        // Only the first period is refunded.
        (&[Renewal, OldRefund], Some(second)),
        (&[OldRefund, Renewal], Some(second)),
        (&[OldRefund], None),
        // The one known exception: a mesh that does not hold the row cannot
        // switch it on, so here the order does decide.
        (&[ReversalElsewhere, Refund], Some(second)),
        (&[Refund, ReversalElsewhere], None),
    ];
    for (order, entitled_to) in rows {
        let h = rail_harness().await;
        let txn = "2000000000000406";
        let (home, _) = subscribed(&h, 0xb0, txn).await;
        let elsewhere = mesh_root(0xb1);
        for said in order {
            let copy = |signed, end| transaction_jws(txn, signed, end);
            let revoked = |signed, end| revoked_transaction_jws(txn, signed, end);
            let notice = |kind, signed, inner: String| {
                let event = notification_jws(kind, None, signed, Some(&inner));
                let router = h.router.clone();
                async move { post_notification(&router, &event).await.0 }
            };
            let status = match said {
                Renewal => notice("DID_RENEW", at(1), copy(at(1), second)).await,
                Refund => notice("REFUND", at(2), revoked(at(2), second)).await,
                OldRefund => notice("REFUND", at(4), revoked(at(4), first)).await,
                Resubscribe => notice("SUBSCRIBED", at(5), copy(at(5), third)).await,
                Reversal => {
                    post_subscribe(&h.router, &home, &copy(at(3), second))
                        .await
                        .0
                }
                ReversalElsewhere => {
                    post_subscribe(&h.router, &elsewhere, &copy(at(3), second))
                        .await
                        .0
                }
                OldCopy => {
                    post_subscribe(&h.router, &home, &copy(at(6), first))
                        .await
                        .0
                }
                OldCopyElsewhere => {
                    post_subscribe(&h.router, &elsewhere, &copy(at(6), first))
                        .await
                        .0
                }
            };
            assert_ne!(status, StatusCode::INTERNAL_SERVER_ERROR, "{order:?}");
        }

        let rows = h.repo.list_all().await.expect("rows");
        let row = rows
            .iter()
            .find(|row| row.rail_subscription_id.as_deref() == Some(txn))
            .expect("one row holds the purchase");
        let holder = [&home, &elsewhere]
            .map(|root| root.verifying_key().to_sec1_bytes())
            .into_iter()
            .find(|root_pub| encode_hex(&root_pub_hash(root_pub)) == row.root_pub_hash)
            .expect("one of the two meshes");
        let (status, _) = post_voucher(&h.router, &encode_hex(&holder)).await;
        let (expected, end) = match entitled_to {
            Some(end) => (StatusCode::OK, Some(end / 1000)),
            None => (StatusCode::FORBIDDEN, row.current_period_end),
        };
        assert_eq!(status, expected, "{order:?}");
        assert_eq!(row.current_period_end, end, "{order:?}");
    }
}

/// An earlier period's copy, presented by another mesh, moves nothing and spends
/// nothing, however lately Apple signed it. A move would not use the copy up, so
/// replaying it would spend the period's whole budget and lock the subscriber
/// out. The held period's own copy still moves the row, and a row that is off
/// refuses the earlier copy the same way.
#[tokio::test]
async fn an_earlier_periods_copy_never_moves_a_row_to_another_mesh() {
    let h = rail_harness().await;
    let txn = "2000000000000407";
    let _ = subscribed(&h, 0xb2, txn).await;
    let renewed_to = EXPIRES_MS + MONTH_MS;
    let inner = transaction_jws(txn, EVENT_SIGNED_MS, renewed_to);
    let renewal = notification_jws("DID_RENEW", None, EVENT_SIGNED_MS, Some(&inner));
    let (_, body) = post_notification(&h.router, &renewal).await;
    assert_eq!(body["outcome"], "renewed");

    let elsewhere = mesh_root(0xb3);
    let earlier = transaction_jws(txn, EVENT_SIGNED_MS + 5_000, EXPIRES_MS);
    let refused_and_unwritten = async |row_is: &str| {
        let before = format!("{:?}", h.repo.list_all().await.expect("rows"));
        let (status, body) = post_subscribe(&h.router, &elsewhere, &earlier).await;
        assert_eq!(status, StatusCode::CONFLICT, "{row_is}: {body}");
        assert_eq!(body["error"], "rebind_stale_artifact", "{row_is}");
        let after = format!("{:?}", h.repo.list_all().await.expect("rows"));
        assert_eq!(after, before, "{row_is}: a refusal writes nothing");
    };
    refused_and_unwritten("active").await;

    let held = transaction_jws(txn, EVENT_SIGNED_MS + 1_000, renewed_to);
    let (_, body) = post_subscribe(&h.router, &mesh_root(0xb4), &held).await;
    assert_eq!(body["outcome"], "rebound", "{body}");
    assert_eq!(body["current_period_end"], renewed_to / 1000);
    let hash = encode_hex(&root_pub_hash(
        &mesh_root(0xb4).verifying_key().to_sec1_bytes(),
    ));
    let rows = h.repo.rows_for_root(&hash).await.expect("rows");
    assert_eq!(rows[0].rebind_count, 1, "the refusals spent nothing");

    let inner = revoked_transaction_jws(txn, EVENT_SIGNED_MS + 2_000, renewed_to);
    let refund = notification_jws("REFUND", None, EVENT_SIGNED_MS + 2_000, Some(&inner));
    let (_, body) = post_notification(&h.router, &refund).await;
    assert_eq!(body["outcome"], "deactivated");
    refused_and_unwritten("off").await;
}

// =============================================================================
// Redemption scope (the phase-10 audit, P6). `AppStorePolicy::admits` enforces
// the deployment's Apple environment at ADMISSION only; `active_at` was the
// entire redemption predicate — status and period, no rail, no environment. So
// a store file that outlived its deployment's configuration kept minting.
// =============================================================================

/// A second router over the SAME store at a different App Store environment —
/// the sandbox->production flip on an un-wiped volume.
fn reconfigured_rail_router(repo: &SqliteSubscriptionRepo, environment: Environment) -> Router {
    let signer = SoftwareVoucherSigner::new(VoucherIssuerKey::generate());
    router(
        AppState::new(repo.clone(), Arc::new(signer), NO_LIMIT).with_app_store(AppStoreConfig {
            policy: AppStorePolicy {
                bundle_id: BUNDLE_ID.to_string(),
                product_ids: vec![PRODUCT_ID.to_string()],
                environment,
            },
            anchors: common::chain().anchors(),
            liveness: LivenessCheck::Rail(FakeRail::new(RailAnswer::Live).0),
        }),
    )
}

/// The hazard migration 0002's comment cites, closed: flip a deployment from
/// sandbox to production without wiping the volume and every sandbox-born row
/// must stop minting.
///
/// This is not hypothetical bookkeeping — sandbox purchases are free and renew
/// every ~5 minutes, so a surviving sandbox row is unlimited free relay transit
/// from a subscription Apple never charged for.
#[tokio::test]
async fn a_sandbox_row_does_not_mint_in_a_production_deployment() {
    let h = rail_harness().await;
    let root = mesh_root(0xb0);
    let root_hex = encode_hex(&root.verifying_key().to_sec1_bytes());
    let jws = transaction_jws("2000000000000500", SIGNED_DATE_MS, EXPIRES_MS);
    let (status, _) = post_subscribe(&h.router, &root, &jws).await;
    assert_eq!(status, StatusCode::OK);
    let (status, _) = post_voucher(&h.router, &root_hex).await;
    assert_eq!(status, StatusCode::OK, "a sandbox row mints in sandbox");

    // The same store, now served by a production deployment.
    let production = reconfigured_rail_router(&h.repo, Environment::Production);
    let (status, body) = post_voucher(&production, &root_hex).await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    assert_eq!(
        body["error"], "subscription_inactive",
        "rows exist, none is redeemable here — not `unknown_root`"
    );

    // The row itself is untouched and still live: it is out of SCOPE, not dead.
    let hash = encode_hex(&root_pub_hash(&root.verifying_key().to_sec1_bytes()));
    let rows = h.repo.rows_for_root(&hash).await.expect("rows");
    assert!(rows[0].active_at(now_unix()));

    // And comp rows cross the flip untouched — they are the operator's record,
    // not Apple's, and carry no environment at all.
    let comp_root = fresh_root();
    let comp_hash = encode_hex(&root_pub_hash(&comp_root));
    comp::add(&h.repo, &comp_hash, comp::CompUntil::Never, now_unix())
        .await
        .expect("comp row");
    let (status, _) = post_voucher(&production, &encode_hex(&comp_root)).await;
    assert_eq!(
        status,
        StatusCode::OK,
        "comp rows are exempt by construction"
    );
}

/// Fail-closed when the rail is not configured at all: a comp-only deployment
/// redeems comp rows and nothing else.
///
/// The sharp edge, recorded rather than hidden: an operator who UNSETS the
/// bundle id on a box with live App Store customers cuts them off. That is
/// `AppStorePolicy`'s own doctrine — a deployment states its environment and
/// everything else is refused — carried to redemption, and the fail-open
/// alternative is the defect itself. `root_status` logs one WARN per excluded
/// row so the state is diagnosable rather than mysterious.
#[tokio::test]
async fn an_unconfigured_rail_redeems_only_comp_rows() {
    let h = harness(NO_LIMIT).await;
    let store_root = fresh_root();
    let store_hash = encode_hex(&root_pub_hash(&store_root));
    sqlx::query(
        "INSERT INTO subscriptions \
         (root_pub_hash, rail, rail_subscription_id, status, current_period_end, \
          plan, environment, created_at, updated_at) \
         VALUES (?, 'app_store', 'txn-unconfigured', 'active', NULL, \
          'systems.proxenos.relay.yearly', 'Sandbox', 1, 1)",
    )
    .bind(&store_hash)
    .execute(h.repo.pool())
    .await
    .expect("app_store row");

    let (status, body) = post_voucher(&h.router, &encode_hex(&store_root)).await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    assert_eq!(body["error"], "subscription_inactive");

    let comp_root = fresh_root();
    comp::add(
        &h.repo,
        &encode_hex(&root_pub_hash(&comp_root)),
        comp::CompUntil::Never,
        now_unix(),
    )
    .await
    .expect("comp row");
    let (status, _) = post_voucher(&h.router, &encode_hex(&comp_root)).await;
    assert_eq!(status, StatusCode::OK);
}

// =============================================================================
// 10.5b — the committed-fixture arms: real Apple-signed sandbox artifacts
// =============================================================================
//
// The fixtures under tests/fixtures/appstore/ are the exact compact JWS Apple
// signed for the device-leg rehearsal (2026-08-05/06, results/M10.5b.jsonl),
// captured post-hoc via the App Store Server API (`appstore
// notification-history` / `status` / `test-notification`, each `--dump-dir`).
// They are the conformance contract the in-process chain cannot provide: proof
// that the H6 predicate, written against an Apple-SHAPED chain, accepts
// Apple's REAL output. They carry no key material — Apple holds the only
// signing key — and they cannot rot: the predicate checks certificate validity
// at each artifact's own `signedDate`, never at wall clock.
//
// Default-build-only: these arms need `anchors::production()`, which a
// storekit-dev build deliberately does not compile (H6's mutual exclusion).
// This is the integration binary's one `cfg` — forced, not stylistic.
#[cfg(not(feature = "storekit-dev"))]
mod appstore_fixtures {
    use std::path::PathBuf;

    use proxenos_entitlementd::appstore::AppStorePolicy;
    use proxenos_entitlementd::appstore::anchors;
    use proxenos_entitlementd::appstore::fold::{NotificationEvent, RowMutation, fold};
    use proxenos_entitlementd::appstore::jws::{JwsError, verify_apple_jws};
    use proxenos_entitlementd::appstore::model::{
        Environment, NotificationPayload, TransactionPayload,
    };
    use proxenos_entitlementd::store::{Rail, Subscription, SubscriptionStatus};

    use base64::Engine as _;
    use base64::engine::general_purpose::URL_SAFE_NO_PAD;

    /// The rehearsal deployment's policy — the sandbox ids, verbatim from the
    /// runbook (Runbook 3 step 0: the namespaced throwaway identity).
    fn rehearsal_policy() -> AppStorePolicy {
        AppStorePolicy {
            bundle_id: "dustin.douglas.TestingPleaseIgnore".to_string(),
            product_ids: vec![
                "dustin.douglas.relay.monthly".to_string(),
                "dustin.douglas.relay.yearly".to_string(),
            ],
            environment: Environment::Sandbox,
        }
    }

    /// Every committed fixture, `(filename, trimmed compact JWS)`, name-sorted.
    ///
    /// Hard-required, never self-skipped: this section IS the hard gate's
    /// committed evidence, so an unreadable or empty directory must FAIL.
    fn fixtures() -> Vec<(String, String)> {
        let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/appstore");
        let entries = std::fs::read_dir(&dir).unwrap_or_else(|e| {
            panic!(
                "{} is unreadable ({e}) — the committed 10.5b rehearsal fixtures \
                 are required; see its README and the PRD 10.5b hard-gate clause",
                dir.display()
            )
        });
        let mut fixtures: Vec<(String, String)> = entries
            .map(|entry| entry.expect("directory entry"))
            .filter(|entry| entry.path().extension().is_some_and(|ext| ext == "jws"))
            .map(|entry| {
                let name = entry.file_name().to_string_lossy().into_owned();
                let jws = std::fs::read_to_string(entry.path()).expect("fixture readable");
                // The dump writes one trailing newline; trailing ASCII
                // whitespace cannot alter a compact JWS.
                (name, jws.trim_end().to_string())
            })
            .collect();
        fixtures.sort();
        assert!(
            !fixtures.is_empty(),
            "zero .jws fixtures committed under tests/fixtures/appstore"
        );
        fixtures
    }

    /// A fixture's verified decode, classified by CONTENT — filenames are for
    /// humans and are never trusted by the instrument.
    enum Artifact {
        Notification(NotificationPayload),
        Transaction(TransactionPayload),
        /// Renewal info: verified like everything else, but the service reads
        /// nothing from it, so no decode type exists on purpose.
        Renewal,
    }

    fn classify(jws: &str) -> Artifact {
        let verified = verify_apple_jws(jws, &anchors::production()).expect("verified fixture");
        let value: serde_json::Value =
            serde_json::from_slice(verified.payload()).expect("json payload");
        if value.get("notificationType").is_some() {
            Artifact::Notification(verified.decode().expect("notification payload"))
        } else if value.get("transactionId").is_some() {
            Artifact::Transaction(verified.decode().expect("transaction payload"))
        } else {
            Artifact::Renewal
        }
    }

    /// The notification fixtures in emission order, each with its nested
    /// transaction independently re-verified through the same predicate (an
    /// artifact earns nothing from arriving inside a verified envelope).
    fn notifications_in_order() -> Vec<(NotificationPayload, Option<TransactionPayload>)> {
        let mut notifications: Vec<(NotificationPayload, Option<TransactionPayload>)> = fixtures()
            .iter()
            .filter_map(|(_, jws)| match classify(jws) {
                Artifact::Notification(payload) => Some(payload),
                _ => None,
            })
            .map(|payload| {
                let nested = payload.data.as_ref().and_then(|data| {
                    data.signed_transaction_info.as_deref().map(|jws| {
                        verify_apple_jws(jws, &anchors::production())
                            .expect("nested transaction verifies")
                            .decode::<TransactionPayload>()
                            .expect("transaction payload")
                    })
                });
                (payload, nested)
            })
            .collect();
        notifications.sort_by_key(|(payload, _)| payload.signed_date);
        notifications
    }

    /// The milestone's conformance headline: every artifact Apple signed for
    /// the rehearsal passes the predicate that was written against a chain we
    /// minted ourselves — 3-cert x5c, byte-pinned G3 root + G6 intermediate,
    /// the App-Store-server OID, raw r||s ES256, validity at `signedDate`.
    #[test]
    fn every_committed_fixture_verifies_against_apples_production_anchors() {
        let anchors = anchors::production();
        for (name, jws) in fixtures() {
            verify_apple_jws(&jws, &anchors)
                .unwrap_or_else(|e| panic!("fixture {name} failed the H6 predicate: {e}"));
        }
    }

    /// Every transaction-bearing artifact belongs to the rehearsal app and is
    /// admitted by the sandbox policy — the fixtures and the deployment
    /// configuration agree, which is what makes them a usable contract.
    #[test]
    fn the_captured_artifacts_belong_to_the_rehearsal_app() {
        let policy = rehearsal_policy();
        let mut transactions_seen = 0;
        for (name, jws) in fixtures() {
            match classify(&jws) {
                Artifact::Notification(payload) => {
                    let nested = payload
                        .data
                        .as_ref()
                        .and_then(|data| data.signed_transaction_info.as_deref());
                    if let Some(nested) = nested {
                        let transaction: TransactionPayload =
                            verify_apple_jws(nested, &anchors::production())
                                .expect("nested transaction verifies")
                                .decode()
                                .expect("transaction payload");
                        policy
                            .admits(&transaction)
                            .unwrap_or_else(|e| panic!("{name}: nested refused: {e}"));
                        transactions_seen += 1;
                    }
                }
                Artifact::Transaction(transaction) => {
                    policy
                        .admits(&transaction)
                        .unwrap_or_else(|e| panic!("{name}: refused: {e}"));
                    transactions_seen += 1;
                }
                Artifact::Renewal => {}
            }
        }
        assert!(
            transactions_seen >= 2,
            "the arm would be vacuous: expected the SUBSCRIBED lifecycle and \
             the status capture to contribute transactions, saw {transactions_seen}"
        );
    }

    /// The recorded lifecycle replays through the PURE fold to the terminal
    /// deactivated row — the revenue story, over real Apple bytes: purchase
    /// seeds (as `bind_app_store_transaction` would), the renewal advances,
    /// the cancel only touches, the expiry deactivates.
    #[test]
    fn the_recorded_lifecycle_replays_through_the_fold() {
        let notifications = notifications_in_order();
        let require = |kind: &str| {
            notifications
                .iter()
                .find(|(payload, _)| payload.notification_type == kind)
                .unwrap_or_else(|| panic!("the recorded lifecycle is missing {kind}"))
        };
        let (subscribed, Some(first_transaction)) = require("SUBSCRIBED") else {
            panic!("SUBSCRIBED carried no transaction");
        };
        require("DID_RENEW");
        require("DID_CHANGE_RENEWAL_STATUS");
        require("EXPIRED");

        // Seed the row the way /v1/subscribe's bind did at the rehearsal.
        let mut row = Subscription {
            id: 2,
            root_pub_hash: "13043389d47dba2a2038609a20c31ad96d2ee7ef550f6d69f37e43759e53bdcc"
                .to_string(),
            rail: Rail::AppStore,
            rail_subscription_id: Some(first_transaction.original_transaction_id.clone()),
            status: SubscriptionStatus::Active,
            current_period_end: first_transaction.expires_date.map(|ms| ms / 1000),
            rebind_count: 0,
            rebound_at: None,
            plan: Some(first_transaction.product_id.clone()),
            environment: Some(first_transaction.environment.clone()),
            last_event_signed_date: Some(first_transaction.signed_date),
            superseded_rail_subscription_id: None,
            created_at: 1,
            updated_at: 1,
        };

        let mut renewed = false;
        let mut deactivated = false;
        for (payload, transaction) in &notifications {
            if payload.signed_date <= subscribed.signed_date {
                continue; // TEST predates the purchase; SUBSCRIBED seeded.
            }
            let event = NotificationEvent {
                notification: payload,
                transaction: transaction.as_ref(),
            };
            let mutation = fold(&event, Some(&row));
            match (payload.notification_type.as_str(), &mutation) {
                (
                    "DID_RENEW",
                    RowMutation::Renew {
                        current_period_end,
                        plan,
                        last_event_signed_date,
                    },
                ) => {
                    assert!(
                        Some(*current_period_end) > row.current_period_end,
                        "a renewal must advance the period"
                    );
                    row.status = SubscriptionStatus::Active;
                    row.current_period_end = Some(*current_period_end);
                    row.plan = Some(plan.clone());
                    row.last_event_signed_date = Some(*last_event_signed_date);
                    row.rebind_count = 0;
                    renewed = true;
                }
                ("DID_CHANGE_RENEWAL_STATUS", RowMutation::Touch) => {
                    // Cancelling is not expiring: the row STAYS active.
                    assert_eq!(row.status, SubscriptionStatus::Active);
                    row.last_event_signed_date = transaction
                        .as_ref()
                        .map(|transaction| transaction.signed_date);
                }
                ("EXPIRED", RowMutation::Deactivate) => {
                    row.status = SubscriptionStatus::Inactive;
                    row.last_event_signed_date = transaction
                        .as_ref()
                        .map(|transaction| transaction.signed_date);
                    deactivated = true;
                }
                (other, mutation) => {
                    panic!("{other} folded unexpectedly as {}", mutation.label())
                }
            }
        }
        assert!(renewed, "the recorded DID_RENEW did not fold as a renewal");
        assert!(deactivated, "the recorded EXPIRED did not deactivate");
        assert_eq!(
            row.status,
            SubscriptionStatus::Inactive,
            "the terminal row must be inactive — the 403 the rehearsal observed"
        );
    }

    /// The instrument fires: one flipped payload byte fails the signature
    /// check (which precedes any payload read), not some later gate.
    #[test]
    fn a_tampered_fixture_byte_fails_bad_signature() {
        let (name, jws) = fixtures().into_iter().next().expect("at least one fixture");
        let mut segments: Vec<String> = jws.split('.').map(str::to_string).collect();
        assert_eq!(segments.len(), 3, "{name} is not compact JWS");
        let mut payload = URL_SAFE_NO_PAD
            .decode(&segments[1])
            .expect("payload decodes");
        *payload.last_mut().expect("non-empty payload") ^= 0x01;
        segments[1] = URL_SAFE_NO_PAD.encode(&payload);
        let tampered = segments.join(".");
        assert!(matches!(
            verify_apple_jws(&tampered, &anchors::production()),
            Err(JwsError::BadSignature)
        ));
    }

    /// And in the other direction: a REAL Apple fixture is refused by the
    /// hermetic test chain's anchors. The two chains are not interchangeable
    /// in either direction — which is exactly what makes both suites honest.
    #[test]
    fn a_real_apple_fixture_is_refused_by_the_hermetic_chain() {
        let (_, jws) = fixtures().into_iter().next().expect("at least one fixture");
        assert!(matches!(
            verify_apple_jws(&jws, &crate::common::chain().anchors()),
            Err(JwsError::UnpinnedRoot)
        ));
    }

    /// The TEST artifact documents Apple's true wiring-check shape: `data` is
    /// PRESENT (bundle id + environment) with no nested transaction — the
    /// hermetic model assumed `data` absent, corrected here by evidence — and
    /// it folds to the healthy `test_notification` no-op.
    #[test]
    fn the_test_fixture_is_a_transactionless_healthy_wiring_check() {
        let notifications = notifications_in_order();
        let (test, nested) = notifications
            .iter()
            .find(|(payload, _)| payload.notification_type == "TEST")
            .expect("the TEST fixture is committed");
        assert!(nested.is_none());
        let data = test.data.as_ref().expect("TEST carries a data object");
        assert!(data.signed_transaction_info.is_none());
        let event = NotificationEvent {
            notification: test,
            transaction: None,
        };
        assert_eq!(
            fold(&event, None),
            RowMutation::None {
                reason: "test_notification"
            }
        );
    }
}

std::thread_local! {
    /// This thread's capture buffer; `None` while the thread captures nothing.
    static CAPTURE: std::cell::RefCell<Option<Vec<u8>>> = const { std::cell::RefCell::new(None) };
}

/// Whether the CALLING thread is capturing. `try_with`: false during this
/// thread's TLS teardown rather than a panic inside the subscriber.
fn capturing() -> bool {
    CAPTURE
        .try_with(|buffer| buffer.borrow().is_some())
        .unwrap_or(false)
}

/// The process-wide writer: appends to the calling thread's buffer while that
/// thread captures, and drops the bytes otherwise (or during TLS teardown).
struct ThreadCapture;

impl std::io::Write for ThreadCapture {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        let _ = CAPTURE.try_with(|buffer| {
            if let Some(buffer) = buffer.borrow_mut().as_mut() {
                buffer.extend_from_slice(bytes);
            }
        });
        Ok(bytes.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

/// `future/0189` and ADR 0028 binding rule 10: at `info` (the level
/// `compose.yaml` ships), no route logs a per-root identifier — across a
/// bind, a rebind to another root, a mint, an unknown root and a folded
/// notification.
///
/// It greps for the fixture VALUES (each root's hash and key as a hex prefix,
/// the hash as a `[u8]` array, the purchase's original transaction id), never
/// for field names. Row ids are small integers no grep can tell apart from a
/// timestamp digit; their removal is pinned by review, not here.
///
/// The capture is per-thread (see the install below); `#[tokio::test]` is
/// current-thread, so every route runs on the thread it covers.
#[tokio::test]
async fn no_route_logs_a_per_root_identifier() {
    // A GLOBAL subscriber, installed once, rather than the thread-local
    // `set_default` guard the root workspace's F-51 rule prefers. CI runs this
    // binary under plain `cargo test`, every test in one process, in parallel.
    // A callsite first hit on another test's thread, with no subscriber there,
    // could stay disabled for a scoped subscriber (tracing's per-callsite
    // interest cache). The capture then missed lines in 5 of 5 local
    // `cargo test` runs; it passed alone and under `--test-threads=1`. With one
    // global dispatcher the interest is the same on every thread. Every crate's
    // `info` lines are judged, not only the service's. Lines are formatted only
    // on a thread that is capturing (`capturing`), so the rest of the binary
    // pays nothing. That filter must be DYNAMIC: a static `filter_fn` is asked
    // once per callsite and its answer cached, so a callsite first hit on a
    // thread that is not capturing stayed off for this one (measured: the
    // `info` lines went missing in every full run). F-51's two failures cannot occur: the install runs once,
    // and each thread reads only its own buffer.
    static INSTALLED: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    let installed = *INSTALLED.get_or_init(|| {
        use tracing_subscriber::layer::SubscriberExt as _;
        use tracing_subscriber::{Layer as _, filter};
        let journal = tracing_subscriber::fmt::layer()
            .with_ansi(false)
            .with_writer(|| ThreadCapture)
            .with_filter(filter::LevelFilter::INFO)
            .with_filter(filter::dynamic_filter_fn(|_, _| capturing()));
        tracing::subscriber::set_global_default(tracing_subscriber::registry().with(journal))
            .is_ok()
    });
    assert!(
        installed,
        "nothing else in this binary installs a subscriber"
    );
    CAPTURE.with(|buffer| *buffer.borrow_mut() = Some(Vec::new()));

    let h = rail_harness().await;
    let txn = "2000000000000401";
    let first = mesh_root(0x91);
    let holder = mesh_root(0x92);
    let (status, _) = post_subscribe(
        &h.router,
        &first,
        &transaction_jws(txn, SIGNED_DATE_MS, EXPIRES_MS),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let (status, body) = post_subscribe(
        &h.router,
        &holder,
        &transaction_jws(txn, SIGNED_DATE_MS + 1_000, EXPIRES_MS),
    )
    .await;
    assert_eq!(body["outcome"], "rebound", "{status}");
    let holder_pub = holder.verifying_key().to_sec1_bytes().to_vec();
    let (status, _) = post_voucher(&h.router, &encode_hex(&holder_pub)).await;
    assert_eq!(status, StatusCode::OK);
    let first_pub = first.verifying_key().to_sec1_bytes().to_vec();
    post_voucher(&h.router, &encode_hex(&first_pub)).await;
    // A root whose only row's plan buys nothing: the counts-only warning.
    let tip = fresh_root();
    app_store_row(
        &h,
        &encode_hex(&root_pub_hash(&tip)),
        "txn-tip-log",
        "systems.proxenos.tipjar.small",
        "active",
        Some(now_unix() + 86_400),
    )
    .await;
    post_voucher(&h.router, &encode_hex(&tip)).await;
    // The same signal on the 403 arm: a lapsed PREMIUM row beside an active row
    // whose plan buys nothing.
    let lapsed = fresh_root();
    let lapsed_hash = encode_hex(&root_pub_hash(&lapsed));
    app_store_row(
        &h,
        &lapsed_hash,
        "txn-lapsed-log",
        PAID_PLAN,
        "inactive",
        Some(now_unix() + 86_400),
    )
    .await;
    app_store_row(
        &h,
        &lapsed_hash,
        "txn-lapsed-tip-log",
        "systems.proxenos.tipjar.small",
        "active",
        Some(now_unix() + 86_400),
    )
    .await;
    let (status, _) = post_voucher(&h.router, &encode_hex(&lapsed)).await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    let inner = transaction_jws(txn, EVENT_SIGNED_MS, EXPIRES_MS);
    let (status, _) = post_notification(
        &h.router,
        &notification_jws(
            "DID_CHANGE_RENEWAL_STATUS",
            Some("AUTO_RENEW_DISABLED"),
            EVENT_SIGNED_MS,
            Some(&inner),
        ),
    )
    .await;
    assert_eq!(status, StatusCode::OK);

    let bytes = CAPTURE.with(|buffer| buffer.borrow_mut().take().unwrap_or_default());
    let journal = String::from_utf8(bytes).expect("the formatter writes UTF-8");
    // The instrument fires: every path above wrote its line.
    for line in [
        "subscription bound",
        "rebound to a different mesh root",
        "voucher minted",
        "app store notification folded",
        "buys no voucher tier",
    ] {
        assert!(journal.contains(line), "missing {line:?} in {journal}");
    }
    assert_eq!(
        journal.matches("buys no voucher tier").count(),
        2,
        "the unlisted-plan warning on both refusals (404 and 403): {journal}"
    );

    let mut forbidden = vec![txn.to_string()];
    for key in [&first_pub, &holder_pub, &tip, &lapsed] {
        let hash = root_pub_hash(key);
        forbidden.push(encode_hex(&hash)[..10].to_string());
        forbidden.push(format!("{:?}", &hash[..]));
        forbidden.push(encode_hex(key)[..10].to_string());
    }
    for value in &forbidden {
        assert!(
            !journal.contains(value.as_str()),
            "the log names a root ({value}): {journal}"
        );
    }
}

// --- RT2-03: the (rail, plan) redemption table (release-readiness T8.1) -----

/// The production yearly product: the one plan the fixture rail admits that
/// buys a PREMIUM voucher.
const PAID_PLAN: &str = "systems.proxenos.relay.yearly";

/// Insert an app_store row directly, the way the rail would have bound it.
async fn app_store_row(
    h: &Harness,
    hash: &str,
    txn: &str,
    plan: &str,
    status: &str,
    period_end: Option<i64>,
) {
    sqlx::query(
        "INSERT INTO subscriptions \
         (root_pub_hash, rail, rail_subscription_id, status, current_period_end, \
          plan, environment, created_at, updated_at) \
         VALUES (?, 'app_store', ?, ?, ?, ?, 'Sandbox', 1, 1)",
    )
    .bind(hash)
    .bind(txn)
    .bind(status)
    .bind(period_end)
    .bind(plan)
    .execute(h.repo.pool())
    .await
    .expect("app_store row");
}

/// POST /v1/voucher and verify what comes back: `Ok` carries the verified
/// voucher's (tier, expiry), `Err` the refusal's status and error string.
async fn redeem(h: &Harness, root: &[u8]) -> Result<(u32, u64), (StatusCode, String)> {
    let (status, body) = post_voucher(&h.router, &encode_hex(root)).await;
    if status != StatusCode::OK {
        return Err((status, body["error"].as_str().unwrap_or("").to_string()));
    }
    let voucher = decode_token(body["token"].as_str().expect("token")).expect("decode");
    let verified = verify_voucher(
        &voucher,
        &[&h.issuer_pub],
        u64::try_from(now_unix()).expect("fits"),
    )
    .expect("the minted voucher verifies");
    Ok((verified.tier(), verified.expires_at_unix()))
}

/// A purchase of a product the table does not list mints nothing, whatever the
/// deployment admits at the rail: a tip jar, and the monthly id that was never
/// registered. Both answer as an unknown root, an existing refusal.
#[tokio::test]
async fn a_plan_outside_the_table_mints_nothing() {
    let h = rail_harness().await;
    let far = now_unix() + 365 * 86_400;
    for (txn, plan) in [
        ("txn-tip", "systems.proxenos.tipjar.small"),
        ("txn-monthly", "systems.proxenos.relay.monthly"),
    ] {
        let root = fresh_root();
        let hash = encode_hex(&root_pub_hash(&root));
        app_store_row(&h, &hash, txn, plan, "active", Some(far)).await;
        assert_eq!(
            redeem(&h, &root).await,
            Err((StatusCode::NOT_FOUND, "unknown_root".to_string())),
            "{plan} must buy no tier"
        );
    }
}

/// A comp row, the operator's own grant, still mints PREMIUM; open-ended, it
/// gets the full validity (there is no period end to clamp to).
#[tokio::test]
async fn a_comp_row_still_mints_paid() {
    let h = rail_harness().await;
    let root = fresh_root();
    comp::add(
        &h.repo,
        &encode_hex(&root_pub_hash(&root)),
        comp::CompUntil::Never,
        now_unix(),
    )
    .await
    .expect("comp add");
    let before = u64::try_from(now_unix()).expect("fits");
    let (tier, expires) = redeem(&h, &root).await.expect("a comp row mints");
    assert_eq!(tier, VOUCHER_TIER_PREMIUM);
    assert!(expires >= before + VOUCHER_VALIDITY_SECS);
}

/// Rows of other plans never shadow a PREMIUM row, in either insertion order,
/// and the voucher's expiry is clamped from the PREMIUM row, not from its
/// neighbour. The non-relay row is the longer-lived one on purpose, so a
/// selection that picked before filtering would pick it.
#[tokio::test]
async fn mixed_rows_select_only_the_paid_row_in_either_order() {
    let h = rail_harness().await;
    let now = now_unix();
    let paid_end = now + 3 * 86_400;
    let tip_end = now + 365 * 86_400;
    for (label, tip_first) in [("tip jar first", true), ("tip jar second", false)] {
        let root = fresh_root();
        let hash = encode_hex(&root_pub_hash(&root));
        if tip_first {
            app_store_row(
                &h,
                &hash,
                &format!("tip-{label}"),
                "systems.proxenos.tipjar.small",
                "active",
                Some(tip_end),
            )
            .await;
            app_store_row(
                &h,
                &hash,
                &format!("paid-{label}"),
                PAID_PLAN,
                "active",
                Some(paid_end),
            )
            .await;
        } else {
            app_store_row(
                &h,
                &hash,
                &format!("paid-{label}"),
                PAID_PLAN,
                "active",
                Some(paid_end),
            )
            .await;
            app_store_row(
                &h,
                &hash,
                &format!("tip-{label}"),
                "systems.proxenos.tipjar.small",
                "active",
                Some(tip_end),
            )
            .await;
        }
        let (tier, expires) = redeem(&h, &root).await.expect(label);
        assert_eq!(tier, VOUCHER_TIER_PREMIUM, "{label}");
        assert_eq!(
            expires,
            u64::try_from(paid_end).expect("fits") + VOUCHER_PERIOD_GRACE_SECS,
            "{label}: the expiry must be clamped from the PREMIUM row"
        );
    }
}

/// An active row of another plan never lends eligibility to an inactive PREMIUM
/// row: the root is a lapsed subscriber, not an active one.
#[tokio::test]
async fn another_plans_active_row_does_not_revive_a_lapsed_paid_row() {
    let h = rail_harness().await;
    let now = now_unix();
    let root = fresh_root();
    let hash = encode_hex(&root_pub_hash(&root));
    app_store_row(
        &h,
        &hash,
        "tip-lapsed",
        "systems.proxenos.tipjar.small",
        "active",
        Some(now + 86_400),
    )
    .await;
    app_store_row(
        &h,
        &hash,
        "paid-lapsed",
        PAID_PLAN,
        "inactive",
        Some(now + 86_400),
    )
    .await;
    assert_eq!(
        redeem(&h, &root).await,
        Err((StatusCode::FORBIDDEN, "subscription_inactive".to_string()))
    );
}

/// The clamp's two arms through the route: a period ending soon caps the
/// voucher at period end plus the grace; a period far off leaves the 7-day
/// ceiling.
#[tokio::test]
async fn the_expiry_is_clamped_to_the_period_end_plus_grace() {
    let h = rail_harness().await;
    let now = now_unix();
    let soon = fresh_root();
    let soon_end = now + 3_600;
    app_store_row(
        &h,
        &encode_hex(&root_pub_hash(&soon)),
        "clamp-soon",
        PAID_PLAN,
        "active",
        Some(soon_end),
    )
    .await;
    let (_, expires) = redeem(&h, &soon).await.expect("mints");
    assert_eq!(
        expires,
        u64::try_from(soon_end).expect("fits") + VOUCHER_PERIOD_GRACE_SECS
    );

    let far = fresh_root();
    app_store_row(
        &h,
        &encode_hex(&root_pub_hash(&far)),
        "clamp-far",
        PAID_PLAN,
        "active",
        Some(now + 365 * 86_400),
    )
    .await;
    let before = u64::try_from(now).expect("fits");
    let (_, expires) = redeem(&h, &far).await.expect("mints");
    assert!(
        (before + VOUCHER_VALIDITY_SECS..=before + VOUCHER_VALIDITY_SECS + 5).contains(&expires),
        "a far period end leaves the 7-day ceiling: {expires}"
    );
}

// =============================================================================
// The time a request's content may take. Most of these arms speak HTTP over a
// connection in memory, on a paused clock: it moves only when neither side has
// anything left to do. The others call the router directly.
// =============================================================================

use proxenos_entitlementd::basic_routes::{BasicRelays, MAX_BODY_BYTES};
use support::serve_one;
use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
use tokio::time::Instant;

/// Each route that reads content, with a small one it refuses for a reason of
/// its own, before the store.
const CONTENT_ROUTES: [(&str, &str); 7] = [
    ("/v1/voucher", r#"{"root_pub_sec1":"00"}"#),
    (
        "/v1/subscribe",
        r#"{"jws_representation":"x","root_pub_sec1":"00","nonce":"00","pop_sig":"00"}"#,
    ),
    ("/v1/appstore/notifications", r#"{"signedPayload":"x"}"#),
    ("/v1/basic/register", BASIC_ACTION),
    ("/v1/basic/renew", BASIC_ACTION),
    ("/v1/basic/delete", BASIC_ACTION),
    ("/v1/basic/voucher", r#"{"root_pub_sec1":"00"}"#),
];

const BASIC_ACTION: &str = r#"{"root_pub_sec1":"00","nonce":"00","pop_sig":"00"}"#;

struct Answer {
    status: u16,
    head: String,
    body: String,
    /// When the connection was closed, from its start.
    closed_after: Duration,
}

/// Sends `pieces` over one connection, each after its wait, and reads until the
/// service has closed it. The clock must be paused.
async fn exchange(router: &Router, pieces: &[(Duration, String)]) -> Answer {
    let (client, serving) = serve_one(router, SocketAddr::from(PEER));
    let start = Instant::now();
    let (mut reader, mut writer) = tokio::io::split(client);
    let send = async {
        for (wait, piece) in pieces {
            tokio::time::sleep(*wait).await;
            if writer.write_all(piece.as_bytes()).await.is_err() {
                break;
            }
        }
    };
    let receive = async {
        let mut answer = Vec::new();
        tokio::time::timeout(Duration::from_secs(3600), reader.read_to_end(&mut answer))
            .await
            .expect("the connection is closed within the hour")
            .expect("read");
        (String::from_utf8(answer).expect("text"), start.elapsed())
    };
    let ((), (answer, closed_after)) = tokio::join!(send, receive);
    assert!(
        writer.write_all(b" ").await.is_err(),
        "the service let go of the connection"
    );
    serving.abort();

    let (head, body) = answer.split_once("\r\n\r\n").expect("a whole head");
    Answer {
        status: head
            .split(' ')
            .nth(1)
            .and_then(|status| status.parse().ok())
            .expect("a status"),
        head: head.to_ascii_lowercase(),
        body: body.to_string(),
        closed_after,
    }
}

/// A request's head and the first byte of its content, `{`, in either framing.
fn begun(method: &str, route: &str, chunked: bool) -> String {
    let head = format!(
        "{method} {route} HTTP/1.1\r\nhost: localhost\r\ncontent-type: application/json\r\n"
    );
    if chunked {
        format!("{head}transfer-encoding: chunked\r\n\r\n1\r\n{{\r\n")
    } else {
        format!("{head}content-length: 1000\r\n\r\n{{")
    }
}

/// The content has 30 seconds in all, however it is framed, and whether it
/// stops or goes on byte by byte. Then the route answers and the connection is
/// closed.
#[tokio::test]
async fn content_that_takes_longer_than_thirty_seconds_is_refused() {
    let h = rail_harness().await;
    tokio::time::pause();
    for (route, _) in CONTENT_ROUTES {
        for chunked in [false, true] {
            for goes_on in [false, true] {
                let mut pieces = vec![(Duration::ZERO, begun("POST", route, chunked))];
                if goes_on {
                    let byte = if chunked { "1\r\n \r\n" } else { " " };
                    pieces.extend((0..60).map(|_| (Duration::from_secs(1), byte.to_string())));
                }
                let answer = exchange(&h.router, &pieces).await;
                let case = format!("{route}, chunked: {chunked}, goes on: {goes_on}");
                assert_eq!(answer.status, 408, "{case}");
                assert_eq!(answer.body, r#"{"error":"request_timeout"}"#, "{case}");
                assert!(answer.head.contains("\r\nconnection: close"), "{case}");
                assert!(
                    (Duration::from_secs(30)..Duration::from_secs(31))
                        .contains(&answer.closed_after),
                    "{case}: after {:?}",
                    answer.closed_after
                );
            }
        }
    }
}

/// Content whose last part comes at 29 seconds gets the answer it would have got
/// at once.
#[tokio::test]
async fn content_that_arrives_within_thirty_seconds_is_answered_as_ever() {
    let h = rail_harness().await;
    tokio::time::pause();
    for (route, content) in CONTENT_ROUTES {
        let head = format!(
            "POST {route} HTTP/1.1\r\nhost: localhost\r\nconnection: close\r\n\
             content-type: application/json\r\ncontent-length: {}\r\n\r\n",
            content.len()
        );
        let at_once = exchange(&h.router, &[(Duration::ZERO, format!("{head}{content}"))]).await;
        let (first, rest) = content.split_at(content.len() / 2);
        let late = exchange(
            &h.router,
            &[
                (Duration::ZERO, format!("{head}{first}")),
                (Duration::from_secs(29), rest.to_string()),
            ],
        )
        .await;
        assert!(matches!(at_once.status, 400 | 401), "{route}");
        assert_eq!(late.status, at_once.status, "{route}");
        assert_eq!(late.body, at_once.body, "{route}");
        assert!(at_once.closed_after < Duration::from_secs(1), "{route}");
        assert!(late.closed_after >= Duration::from_secs(29), "{route}");
    }
}

/// Only the content is timed: a purchase that waits five minutes for Apple is
/// still bound.
#[tokio::test]
async fn the_wait_for_apple_does_not_count_against_the_content() {
    let (h, calls) = rail_harness_with(RailAnswer::LiveAfterFiveMinutes).await;
    let jws = transaction_jws("2000000000000901", SIGNED_DATE_MS, EXPIRES_MS);
    let start = Instant::now();
    let (status, body) = post_subscribe(&h.router, &mesh_root(0x91), &jws).await;
    assert_eq!(status, StatusCode::OK, "body: {body}");
    assert_eq!(body["outcome"], "created");
    assert_eq!(calls.load(Ordering::SeqCst), 1);
    assert!(start.elapsed() >= Duration::from_secs(300));
}

/// The refusals of content that did arrive, route by route. The free routes word
/// each of theirs themselves, so there the error is compared too.
#[tokio::test]
async fn content_that_cannot_be_read_keeps_its_own_refusals() {
    let h = rail_harness().await;
    let voucher_cap = proxenos_entitlementd::routes::MAX_VOUCHER_BODY_BYTES;
    let jws_cap = proxenos_entitlementd::notifications::MAX_JWS_BODY_BYTES;
    let [voucher, subscribe, notifications, basic @ ..] = CONTENT_ROUTES;
    let json = "application/json";
    let cases = [
        (voucher, json, " ".repeat(voucher_cap + 1), 413),
        (subscribe, json, " ".repeat(jws_cap + 1), 413),
        (notifications, json, " ".repeat(jws_cap + 1), 413),
        (voucher, "text/plain", voucher.1.to_string(), 415),
        (subscribe, "text/plain", subscribe.1.to_string(), 415),
        // Apple's delivery is read whatever its content type.
        (
            notifications,
            "text/plain",
            notifications.1.to_string(),
            401,
        ),
        (voucher, json, "{".to_string(), 400),
        (subscribe, json, "{".to_string(), 400),
        (notifications, json, "{".to_string(), 400),
        (voucher, json, "{}".to_string(), 422),
        (subscribe, json, "{}".to_string(), 422),
        (notifications, json, "{}".to_string(), 400),
    ];
    let mut cases = Vec::from(cases.map(|(route, kind, content, status)| {
        let error: Option<&str> = None;
        (route, kind, content, status, error)
    }));
    for route in basic {
        for (kind, content, status, error) in [
            (json, " ".repeat(MAX_BODY_BYTES + 1), 413, "unreadable_body"),
            // Read whatever its content type, as Apple's delivery is.
            ("text/plain", route.1.to_string(), 400, "malformed_root_key"),
            (json, "{".to_string(), 400, "malformed_request"),
            (json, "{}".to_string(), 400, "malformed_request"),
        ] {
            cases.push((route, kind, content, status, Some(error)));
        }
    }
    for ((route, _), content_type, content, status, error) in cases {
        let length = content.len();
        let request = Request::builder()
            .method("POST")
            .uri(route)
            .header("content-type", content_type)
            .extension(ConnectInfo(SocketAddr::from(PEER)))
            .body(Body::from(content))
            .expect("request");
        let response = h.router.clone().oneshot(request).await.expect("oneshot");
        let case = format!("{route}, {content_type}, {length} bytes");
        assert_eq!(response.status().as_u16(), status, "{case}");
        if let Some(error) = error {
            let body = axum::body::to_bytes(response.into_body(), usize::MAX)
                .await
                .expect("body");
            assert_eq!(body, format!(r#"{{"error":"{error}"}}"#), "{case}");
        }
    }
}

/// Content that is refused by its cap or its type before all of it has come:
/// the refusal does not wait for the rest, and the connection is closed.
#[tokio::test]
async fn content_refused_before_its_end_closes_the_connection() {
    let h = rail_harness().await;
    tokio::time::pause();
    let voucher_cap = proxenos_entitlementd::routes::MAX_VOUCHER_BODY_BYTES;
    let jws_cap = proxenos_entitlementd::notifications::MAX_JWS_BODY_BYTES;
    let json = "application/json";
    for (route, content_type, sent, status) in [
        ("/v1/voucher", json, voucher_cap + 1, 413),
        ("/v1/subscribe", json, jws_cap + 1, 413),
        ("/v1/appstore/notifications", json, jws_cap + 1, 413),
        ("/v1/basic/register", json, MAX_BODY_BYTES + 1, 413),
        ("/v1/basic/renew", json, MAX_BODY_BYTES + 1, 413),
        ("/v1/basic/delete", json, MAX_BODY_BYTES + 1, 413),
        ("/v1/basic/voucher", json, MAX_BODY_BYTES + 1, 413),
        ("/v1/voucher", "text/plain", 1, 415),
        ("/v1/subscribe", "text/plain", 1, 415),
    ] {
        for chunked in [false, true] {
            let head = format!(
                "POST {route} HTTP/1.1\r\nhost: localhost\r\ncontent-type: {content_type}\r\n"
            );
            let part = " ".repeat(sent);
            let begun = if chunked {
                format!("{head}transfer-encoding: chunked\r\n\r\n{sent:x}\r\n{part}\r\n")
            } else {
                format!("{head}content-length: {}\r\n\r\n{part}", sent + 1000)
            };
            let answer = exchange(&h.router, &[(Duration::ZERO, begun)]).await;
            let case = format!("{route}, {content_type}, {sent} bytes, chunked: {chunked}");
            assert_eq!(answer.status, status, "{case}");
            assert!(
                answer.closed_after < Duration::from_secs(1),
                "{case}: after {:?}",
                answer.closed_after
            );
        }
    }
}

/// A caller that ends its side in the middle of its content: the service lets go
/// of the connection at once.
#[tokio::test]
async fn a_caller_that_leaves_in_the_middle_of_its_content_is_let_go() {
    let h = rail_harness().await;
    tokio::time::pause();
    for (route, _) in CONTENT_ROUTES {
        for chunked in [false, true] {
            let (mut client, serving) = serve_one(&h.router, SocketAddr::from(PEER));
            client
                .write_all(begun("POST", route, chunked).as_bytes())
                .await
                .expect("write");
            // The service is waiting for the rest when the caller leaves.
            tokio::time::sleep(Duration::from_secs(5)).await;
            let left = Instant::now();
            client.shutdown().await.expect("shutdown");
            tokio::time::timeout(
                Duration::from_secs(3600),
                client.read_to_end(&mut Vec::new()),
            )
            .await
            .expect("the connection is closed within the hour")
            .expect("read");
            assert!(
                left.elapsed() < Duration::from_secs(1),
                "{route}, chunked: {chunked}: after {:?}",
                left.elapsed()
            );
            serving.abort();
        }
    }
}

/// The routes that read no content answer without waiting for it, and the
/// connection is closed.
#[tokio::test]
async fn a_route_that_reads_no_content_does_not_wait_for_it() {
    let h = rail_harness().await;
    tokio::time::pause();
    for (method, route) in [
        ("GET", "/healthz"),
        ("POST", "/v1/subscribe/nonce"),
        ("POST", "/v1/basic/nonce"),
    ] {
        for chunked in [false, true] {
            let pieces = [(Duration::ZERO, begun(method, route, chunked))];
            let answer = exchange(&h.router, &pieces).await;
            assert_eq!(answer.status, 200, "{route}, chunked: {chunked}");
            assert!(
                answer.closed_after < Duration::from_secs(1),
                "{route}, chunked: {chunked}: after {:?}",
                answer.closed_after
            );
        }
    }
}
