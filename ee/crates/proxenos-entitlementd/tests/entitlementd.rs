// SPDX-License-Identifier: LicenseRef-Proxenos-Commercial
// Copyright 2026 Proxenos Systems PBC

//! The entitlementd integration matrix — ONE binary (the house consolidation
//! norm), covering both milestones that have landed:
//!
//! - **10.3:** the cross-workspace round-trip (seeded row → minted token → the
//!   10.1 verifier accepts), the refusal arms, the rate limit, and the comp
//!   arms (byte-indistinguishability, dated lapse, the CLI round-trip).
//! - **10.4:** the H6 Apple JWS predicate matrix, driven by an in-process
//!   Apple-shaped certificate chain (`tests/common/mod.rs`).

use std::net::SocketAddr;
use std::sync::Arc;

use base64::Engine as _;
use base64::engine::general_purpose::{STANDARD, URL_SAFE_NO_PAD};
use p256::ecdsa::signature::Signer as _;
use p256::ecdsa::{Signature, SigningKey};
use proxenos_entitlementd::appstore::anchors::TrustAnchors;
use proxenos_entitlementd::appstore::jws::{JwsError, verify_apple_jws};
use proxenos_entitlementd::appstore::model::TransactionPayload;

mod common;

use axum::Router;
use axum::body::Body;
use axum::extract::ConnectInfo;
use axum::http::{Request, StatusCode};
use prost::Message as _;
use proxenos_entitlementd::routes::{AppState, RateLimitConfig, VOUCHER_VALIDITY_SECS, router};
use proxenos_entitlementd::signer::SoftwareVoucherSigner;
use proxenos_entitlementd::store::{SqliteSubscriptionRepo, open};
use proxenos_entitlementd::{comp, encode_hex};
use proxenos_mesh_cert::{
    RelayVoucherPayload, VOUCHER_TIER_PAID, VoucherIssuerKey, decode_token, root_pub_hash,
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
    let dir = tempfile::TempDir::new().expect("tempdir");
    let pool = open(&dir.path().join("test.db")).await.expect("open store");
    let repo = SqliteSubscriptionRepo::new(pool);
    let key = VoucherIssuerKey::generate();
    let signer = SoftwareVoucherSigner::new(key);
    let issuer_pub = {
        use proxenos_entitlementd::signer::VoucherSigner as _;
        signer.issuer_pub_sec1()
    };
    let router = router(AppState::new(repo.clone(), Arc::new(signer), rate));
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
    assert_eq!(verified.tier(), VOUCHER_TIER_PAID);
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
    let h = harness(NO_LIMIT).await;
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
          created_at, updated_at) \
         VALUES (?, 'app_store', 'txn-indist', 'active', NULL, 1, 1)",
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
            VOUCHER_TIER_PAID,
            1_000,
            1_000 + VOUCHER_VALIDITY_SECS,
        )
        .expect("mint a");
    let b = signer
        .mint(
            &root,
            VOUCHER_TIER_PAID,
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

    assert_eq!(comp::remove(&h.repo, &hash_hex).await.expect("remove"), 1);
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
    let other = SocketAddr::from(([10, 0, 0, 7], 40001));
    let response = h
        .router
        .clone()
        .oneshot(voucher_request(&root_hex, other))
        .await
        .expect("oneshot");
    assert_eq!(response.status(), StatusCode::NOT_FOUND);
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
