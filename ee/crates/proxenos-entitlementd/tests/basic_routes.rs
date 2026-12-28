// SPDX-License-Identifier: LicenseRef-Proxenos-Commercial
// Copyright 2026 Proxenos Systems PBC

//! `/v1/basic/*` through the real router and a real store (release-readiness
//! T8.5): who may do what, in which order the checks run, and what a caller can
//! and cannot tell from the answers.

mod support;

use std::net::SocketAddr;
use std::sync::Arc;
use std::time::{Duration, Instant};

use axum::body::Body;
use axum::extract::ConnectInfo;
use axum::http::{Request, StatusCode};
use proxenos_entitlementd::appstore::AppStorePolicy;
use proxenos_entitlementd::appstore::anchors::TrustAnchors;
use proxenos_entitlementd::appstore::liveness::{LivenessCheck, RailStatusSource, RailUnavailable};
use proxenos_entitlementd::appstore::model::{Environment, TransactionPayload};
use proxenos_entitlementd::basic::{
    ACTIONS_PER_SOURCE, REQUESTS_PER_ACTION, VOUCHER_FETCHES_PER_SOURCE,
};
use proxenos_entitlementd::basic_routes::MAX_BODY_BYTES;
use proxenos_entitlementd::basic_store::registration_end;
use proxenos_entitlementd::basic_totals::metrics_router;
use proxenos_entitlementd::routes::{AppState, AppStoreConfig, RateLimitConfig, router};
use proxenos_entitlementd::signer::SoftwareVoucherSigner;
use proxenos_entitlementd::store::{self, FirstBindLiveness, SqliteSubscriptionRepo};
use proxenos_mesh_cert::{
    RelayRegistrationAction, VoucherError, VoucherIssuerKey, decode_token, verify_basic_voucher,
    verify_voucher,
};
use support::{ACTIONS, Root, Service};

type Action = (&'static str, RelayRegistrationAction);
const REGISTER: Action = ACTIONS[0];
const RENEW: Action = ACTIONS[1];
const DELETE: Action = ACTIONS[2];

fn now() -> i64 {
    let since = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .expect("clock");
    i64::try_from(since.as_secs()).expect("fits")
}

/// Store a registration that ends at `end`, as an earlier one would have left it.
async fn stored(service: &Service, root: &Root, end: i64) {
    sqlx::query("INSERT INTO basic_registrations VALUES (?, ?)")
        .bind(root.hash())
        .bind(end)
        .execute(service.repo.pool())
        .await
        .expect("insert");
}

async fn held(service: &Service, root: &Root) -> Option<i64> {
    let hash = root.hash();
    service.repo.basic_registration(&hash).await.expect("read")
}

#[tokio::test]
async fn a_mesh_registers_fetches_renews_and_deletes() {
    let service = Service::start().await;
    let root = Root::new(0x21);

    let before = now();
    let registered = service.act(&root, REGISTER).await;
    assert_eq!(registered.status, StatusCode::OK, "{registered:?}");
    assert_eq!(registered.json()["outcome"], "registered");
    let end = held(&service, &root).await.expect("a row");
    assert_eq!(registered.json()["expires_at"], end);
    assert!((registration_end(before)..=registration_end(now())).contains(&end));

    let voucher = service.voucher("/v1/basic/voucher", &root).await;
    assert_eq!(voucher.status, StatusCode::OK, "{voucher:?}");
    let voucher = decode_token(voucher.json()["token"].as_str().expect("token")).expect("decode");
    let at = u64::try_from(now()).expect("positive");
    let basic = verify_basic_voucher(&voucher, &[&service.basic_pub], at).expect("a BASIC voucher");
    assert_eq!(basic.root_pub_sec1(), root.pub_sec1());
    let seven_days = at + 7 * 86_400;
    assert!(
        (seven_days - 60..=seven_days).contains(&basic.expires_at_unix()),
        "seven days, as a paid one"
    );
    // Neither the other check nor the other key takes it.
    assert_eq!(
        verify_voucher(&voucher, &[&service.basic_pub], at).err(),
        Some(VoucherError::UnknownTier)
    );
    assert!(verify_basic_voucher(&voucher, &[&service.paid_pub], at).is_err());

    let renewed = service.act(&root, RENEW).await;
    assert_eq!(renewed.status, StatusCode::OK, "{renewed:?}");
    assert_eq!(renewed.json()["outcome"], "renewed");
    assert!(renewed.json()["expires_at"].as_i64().expect("an end") >= end);

    let deleted = service.act(&root, DELETE).await;
    assert_eq!(deleted.status, StatusCode::OK);
    assert_eq!(held(&service, &root).await, None);
    let gone = service.voucher("/v1/basic/voucher", &root).await;
    assert_eq!(
        (gone.status, gone.error().as_str()),
        (StatusCode::NOT_FOUND, "unknown_root")
    );
}

/// Without a BASIC issuer key the routes are not refused, they are not there.
#[tokio::test]
async fn unconfigured_none_of_the_routes_exists() {
    let mut dark = Service::start().await;
    dark.router = router(AppState::new(
        dark.repo.clone(),
        Arc::new(SoftwareVoucherSigner::new(VoucherIssuerKey::generate())),
        RateLimitConfig {
            max_per_window: 0,
            window_secs: 3_600,
        },
    ));
    let nowhere = dark.post("/v1/nowhere", Body::empty()).await;
    assert_eq!(nowhere.status, StatusCode::NOT_FOUND);
    for path in ["nonce", "register", "renew", "delete", "voucher"] {
        let answer = dark.post(&format!("/v1/basic/{path}"), Body::empty()).await;
        assert_eq!(answer, nowhere, "{path}");
    }
}

/// What the approver read on the phone is all that the proof can do.
#[tokio::test]
async fn a_proof_for_one_action_is_refused_at_the_other_two() {
    let service = Service::start().await;
    let root = Root::new(0x21);
    let end = now() + 1_000;
    stored(&service, &root, end).await;
    for (_, signed) in ACTIONS {
        for (path, served) in ACTIONS {
            if signed == served {
                continue;
            }
            let nonce = service.nonce().await;
            let answer = service.post(path, root.request(signed, &nonce)).await;
            assert_eq!(
                (answer.status, answer.error().as_str()),
                (StatusCode::UNAUTHORIZED, "bad_pop_signature"),
                "signed for {signed:?} at {path}"
            );
        }
    }
    assert_eq!(
        held(&service, &root).await,
        Some(end),
        "nothing was written"
    );
}

/// Knowing a mesh's root key is not enough to act for it.
#[tokio::test]
async fn another_keys_proof_is_refused() {
    let service = Service::start().await;
    let (root, impostor) = (Root::new(0x21), Root::new(0x99));
    stored(&service, &root, now() + 1_000).await;
    let nonce = service.nonce().await;
    let forged = serde_json::json!({
        "root_pub_sec1": root.pub_hex(),
        "nonce": nonce,
        "pop_sig": impostor.sign(DELETE.1, &nonce),
    });
    let answer = service.post(DELETE.0, forged.to_string()).await;
    assert_eq!(answer.status, StatusCode::UNAUTHORIZED);
    assert!(held(&service, &root).await.is_some());
}

#[tokio::test]
async fn a_nonce_is_spent_by_the_first_attempt_good_or_bad() {
    let service = Service::start().await;
    let root = Root::new(0x21);

    // A bad proof spends it: the good one that follows comes too late.
    let nonce = service.nonce().await;
    let bad = service
        .post(REGISTER.0, root.request(RENEW.1, &nonce))
        .await;
    assert_eq!(bad.error(), "bad_pop_signature");
    let good = service
        .post(REGISTER.0, root.request(REGISTER.1, &nonce))
        .await;
    assert_eq!(
        (good.status, good.error().as_str()),
        (StatusCode::UNAUTHORIZED, "bad_nonce")
    );
    assert_eq!(held(&service, &root).await, None);

    // A good one spends it too.
    let nonce = service.nonce().await;
    let request = root.request(REGISTER.1, &nonce);
    assert_eq!(
        service.post(REGISTER.0, request.clone()).await.status,
        StatusCode::OK
    );
    assert_eq!(service.post(REGISTER.0, request).await.error(), "bad_nonce");

    // And one that this service never issued is none.
    let made_up = root.request(REGISTER.1, &"5a".repeat(32));
    assert_eq!(service.post(REGISTER.0, made_up).await.error(), "bad_nonce");
}

/// A limited caller costs nothing and loses nothing: its nonce is still good.
/// The limit also stands before the decode, so junk is counted like the rest.
#[tokio::test]
async fn a_limited_caller_spends_no_nonce() {
    away_from_the_turn_of_an_hour().await;
    let service = Service::start().await;
    let root = Root::new(0x21);
    let nonce = service.nonce().await;
    let peer = service.fresh_peer();
    for n in 0..ACTIONS_PER_SOURCE * REQUESTS_PER_ACTION {
        let junk = service.post_from(peer, REGISTER.0, "junk").await;
        assert_eq!(junk.error(), "malformed_request", "request {n}");
    }
    let request = root.request(REGISTER.1, &nonce);
    for (path, body) in [
        (REGISTER.0, request.clone()),
        (RENEW.0, "junk".into()),
        ("/v1/basic/nonce", String::new()),
    ] {
        let limited = service.post_from(peer, path, body).await;
        assert_eq!(
            (limited.status, limited.error().as_str()),
            (StatusCode::TOO_MANY_REQUESTS, "rate_limited"),
            "{path}"
        );
    }
    // The seats behind the same address go on fetching.
    let body = format!(r#"{{"root_pub_sec1":"{}"}}"#, root.pub_hex());
    let fetch = service.post_from(peer, "/v1/basic/voucher", body).await;
    assert_eq!(fetch.status, StatusCode::NOT_FOUND);

    let registered = service.post(REGISTER.0, request).await;
    assert_eq!(registered.status, StatusCode::OK, "{registered:?}");
}

/// The approved number is of whole actions: ten an hour from one address, its
/// number and itself both sent from there.
#[tokio::test]
async fn ten_whole_actions_an_hour_pass_from_one_address() {
    away_from_the_turn_of_an_hour().await;
    let service = Service::start().await;
    let peer = service.fresh_peer();
    for n in 1..=10 {
        let answer = service.post_from(peer, "/v1/basic/nonce", "").await;
        let nonce = answer.json()["nonce"].as_str().expect("a nonce").to_owned();
        let request = Root::new(0x21).request(REGISTER.1, &nonce);
        let answer = service.post_from(peer, REGISTER.0, request).await;
        assert_eq!(answer.status, StatusCode::OK, "action {n}");
    }
    let eleventh = service.post_from(peer, "/v1/basic/nonce", "").await;
    assert_eq!(eleventh.error(), "rate_limited");
}

/// Callers of the free routes who hang up while the database is locked leave
/// their connections busy until it is free again, or until the busy timeout. Those
/// are never the paid routes' connections, however many hang up.
#[tokio::test]
async fn callers_who_hang_up_take_no_connection_from_the_paid_routes() {
    let service = Service::start().await;
    let (root, paying) = (Root::new(0x21), Root::new(0x23));
    let comp = service.repo.insert_comp(&paying.hash(), None, now()).await;
    comp.expect("comp");
    let lock = service.repo.pool().begin_with("BEGIN IMMEDIATE").await;
    let lock = lock.expect("lock");
    for n in 0..12 {
        let nonce = service.nonce().await;
        let (path, action) = ACTIONS[n % 3];
        let action = service.post(path, root.request(action, &nonce));
        let given_up = tokio::time::timeout(Duration::from_millis(50), action).await;
        assert!(given_up.is_err(), "action {n} did not wait for the lock");
    }
    let paid = service.voucher("/v1/voucher", &paying);
    let paid = tokio::time::timeout(Duration::from_secs(2), paid).await;
    assert_eq!(paid.expect("served at once").status, StatusCode::OK);
    lock.rollback().await.expect("unlock");
}

/// Whoever deletes the free registration keeps what they paid for.
#[tokio::test]
async fn deleting_the_registration_leaves_a_paid_subscription_alone() {
    let service = Service::start().await;
    let root = Root::new(0x21);
    stored(&service, &root, now() + 1_000).await;
    let comp = service.repo.insert_comp(&root.hash(), None, now()).await;
    comp.expect("comp");
    assert_eq!(service.act(&root, DELETE).await.status, StatusCode::OK);
    assert_eq!(held(&service, &root).await, None);
    let paid = service.voucher("/v1/voucher", &root).await;
    assert_eq!(paid.status, StatusCode::OK, "{paid:?}");
}

/// Behind the front proxy every request has the proxy's address: the limits
/// must count the client that it names, on each of the five routes.
#[tokio::test]
async fn the_limits_count_the_forwarded_client() {
    away_from_the_turn_of_an_hour().await;
    let service = Service::with(|state| state.trusting_forwarded_for(true)).await;
    let proxy = service.fresh_peer();
    // The limit stands before the body is decoded, so a body that is no request
    // counts too.
    let refused = async |path: &str, client: &str| {
        let request = Request::post(path)
            .header("x-forwarded-for", client)
            .extension(ConnectInfo(SocketAddr::new(proxy, 40_000)))
            .body(Body::from("junk"))
            .expect("request");
        service.send(request).await.status == StatusCode::TOO_MANY_REQUESTS
    };
    let actions = ACTIONS_PER_SOURCE * REQUESTS_PER_ACTION;
    for (site, (path, allowance)) in [
        ("/v1/basic/nonce", actions),
        (REGISTER.0, actions),
        (RENEW.0, actions),
        (DELETE.0, actions),
        ("/v1/basic/voucher", VOUCHER_FETCHES_PER_SOURCE),
    ]
    .into_iter()
    .enumerate()
    {
        let (client, other) = (format!("192.0.2.{site}"), format!("198.51.100.{site}"));
        for n in 0..allowance {
            assert!(!refused(path, &client).await, "{path}, request {n}");
        }
        assert!(refused(path, &client).await, "{path} has no limit");
        assert!(!refused(path, &other).await, "{path} counts the proxy");
    }
}

/// A renewal creates nothing, and its refusal does not say whether there ever
/// was a registration.
#[tokio::test]
async fn an_absent_and_an_expired_registration_answer_alike() {
    let service = Service::start().await;
    let (absent, expired) = (Root::new(0x21), Root::new(0x22));
    let ended = now() - 10;
    stored(&service, &expired, ended).await;

    let renewals = [
        service.act(&absent, RENEW).await,
        service.act(&expired, RENEW).await,
    ];
    assert_eq!(renewals[0], renewals[1]);
    assert_eq!(
        (renewals[0].status, renewals[0].error().as_str()),
        (StatusCode::NOT_FOUND, "not_registered")
    );
    assert_eq!(held(&service, &absent).await, None);
    assert_eq!(held(&service, &expired).await, Some(ended));

    let path = "/v1/basic/voucher";
    let fetches = [
        service.voucher(path, &absent).await,
        service.voucher(path, &expired).await,
    ];
    assert_eq!(fetches[0], fetches[1]);
    assert_eq!(fetches[0].error(), "unknown_root");

    let deletes = [
        service.act(&absent, DELETE).await,
        service.act(&expired, DELETE).await,
    ];
    assert_eq!(deletes[0], deletes[1]);
    assert_eq!(deletes[0].body, r#"{"outcome":"deleted"}"#);
}

/// The paid route does not say that a mesh is registered for the free relays.
#[tokio::test]
async fn the_paid_voucher_route_answers_a_free_mesh_like_an_unknown_one() {
    let service = Service::start().await;
    let (free, unknown) = (Root::new(0x21), Root::new(0x22));
    stored(&service, &free, now() + 1_000).await;
    let answer = service.voucher("/v1/voucher", &free).await;
    assert_eq!(answer, service.voucher("/v1/voucher", &unknown).await);
    assert_eq!(answer.status, StatusCode::NOT_FOUND);
}

/// ADR 0028 rule 6: a paid mesh is not registered on top, and a registration
/// made before the purchase lives on and can be renewed.
#[tokio::test]
async fn a_paid_mesh_is_not_registered_but_keeps_what_it_has() {
    let service = Service::start().await;
    let (fresh, before) = (Root::new(0x21), Root::new(0x22));
    let end = now() + 1_000;
    stored(&service, &before, end).await;
    for root in [&fresh, &before] {
        service
            .repo
            .insert_comp(&root.hash(), None, now())
            .await
            .expect("comp");
        let answer = service.act(root, REGISTER).await;
        assert_eq!(answer.status, StatusCode::OK);
        assert_eq!(answer.body, r#"{"outcome":"already_paid"}"#);
    }
    assert_eq!(held(&service, &fresh).await, None);
    assert_eq!(held(&service, &before).await, Some(end), "nor extended");

    let renewed = service.act(&before, RENEW).await;
    assert_eq!(renewed.json()["outcome"], "renewed");
    assert!(held(&service, &before).await > Some(end));
}

/// The free routes ask for no purchase, so nothing asks Apple.
struct NoRail;

#[async_trait::async_trait]
impl RailStatusSource for NoRail {
    async fn current_transactions(
        &self,
        _: &str,
        _: u64,
    ) -> Result<Vec<TransactionPayload>, RailUnavailable> {
        panic!("a free route asked the App Store")
    }
}

/// "Paid" is what this service would mint a paid voucher for: a purchase in its
/// own App Store environment, not one from Apple's sandbox.
#[tokio::test]
async fn an_app_store_subscriber_is_paid_in_the_services_own_environment_only() {
    let service = Service::with(|state| {
        state.with_app_store(AppStoreConfig {
            policy: AppStorePolicy {
                bundle_id: "systems.proxenos.Root".into(),
                product_ids: vec!["systems.proxenos.relay.yearly".into()],
                environment: Environment::Production,
            },
            anchors: TrustAnchors {
                root_der: Vec::new(),
                intermediate_der: Vec::new(),
            },
            liveness: LivenessCheck::Rail(Arc::new(NoRail)),
        })
    })
    .await;
    for (seed, environment, outcome) in [
        (0x21, "Production", "already_paid"),
        (0x22, "Sandbox", "registered"),
    ] {
        let root = Root::new(seed);
        service
            .repo
            .bind_app_store_transaction(
                &root.hash(),
                &format!("txn-{seed}"),
                "systems.proxenos.relay.yearly",
                environment,
                Some(now() + 1_000),
                now() * 1_000,
                now(),
                FirstBindLiveness::Confirmed,
            )
            .await
            .expect("bind");
        let answer = service.act(&root, REGISTER).await;
        assert_eq!(answer.json()["outcome"], outcome, "{environment}");
        let stored = held(&service, &root).await.is_some();
        assert_eq!(stored, outcome == "registered", "{environment}");
    }
}

/// A voucher does not outlive the registration, and there is no grace.
#[tokio::test]
async fn a_voucher_ends_with_the_registration() {
    let service = Service::start().await;
    let root = Root::new(0x21);
    let end = now() + 3_600;
    stored(&service, &root, end).await;
    let answer = service.voucher("/v1/basic/voucher", &root).await;
    let voucher = decode_token(answer.json()["token"].as_str().expect("token")).expect("decode");
    let at = u64::try_from(now()).expect("positive");
    let voucher = verify_basic_voucher(&voucher, &[&service.basic_pub], at).expect("verifies");
    assert_eq!(
        voucher.expires_at_unix(),
        u64::try_from(end).expect("positive")
    );
}

#[tokio::test]
async fn a_full_table_refuses_new_meshes_and_still_renews() {
    let service = running_for_days().await;
    let (inside, outside) = (Root::new(0x21), Root::new(0x22));
    let end = now() + 1_000;
    stored(&service, &inside, end).await;
    service.fill_table(end).await;

    let refused = service.act(&outside, REGISTER).await;
    assert_eq!(
        (refused.status, refused.error().as_str()),
        (StatusCode::SERVICE_UNAVAILABLE, "registrations_full")
    );
    assert_eq!(held(&service, &outside).await, None);
    let renewed = service.act(&inside, RENEW).await;
    assert_eq!(renewed.status, StatusCode::OK, "{renewed:?}");
    assert_eq!(totals(&service), (0, 1), "the refusal, not the renewal");
}

/// Without the routes there is nothing to count.
#[test]
fn the_totals_need_a_basic_issuer_key() {
    let output = entitlementd(&[
        "serve",
        "--db",
        "/dev/null/none",
        "--issuer-key-file",
        "none",
    ])
    .args(["--metrics-listen", "127.0.0.1:0"])
    .output()
    .expect("run");
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        !output.status.success() && stderr.contains("--basic-issuer-key-file"),
        "{stderr}"
    );
}

#[tokio::test]
async fn malformed_requests_are_refused_by_name() {
    let service = Service::start().await;
    let root = Root::new(0x21);
    let nonce = service.nonce().await;
    let good: serde_json::Value =
        serde_json::from_str(&root.request(REGISTER.1, &nonce)).expect("json");
    let with = |field: &str, value: &str| {
        let mut request = good.clone();
        request[field] = value.into();
        request.to_string()
    };
    // A compressed key names the same point and hashes to another root.
    let compressed = format!("02{}", &root.pub_hex()[2..66]);
    // A sign is no digit, though Rust's own number parser takes "+4" for 4.
    let signed = format!("+4{}", &nonce[2..]);
    for (body, error) in [
        (String::new(), "malformed_request"),
        ("{}".into(), "malformed_request"),
        (with("root_pub_sec1", &compressed), "malformed_root_key"),
        (with("root_pub_sec1", "zz"), "malformed_root_key"),
        (with("nonce", "zz"), "malformed_request"),
        (with("nonce", &signed), "malformed_request"),
        (with("pop_sig", "zz"), "malformed_request"),
    ] {
        let answer = service.post(REGISTER.0, body.clone()).await;
        assert_eq!(
            (answer.status, answer.error().as_str()),
            (StatusCode::BAD_REQUEST, error),
            "{body}"
        );
    }
    for path in [REGISTER.0, "/v1/basic/voucher"] {
        let answer = service.post(path, " ".repeat(MAX_BODY_BYTES + 1)).await;
        assert_eq!(answer.status, StatusCode::PAYLOAD_TOO_LARGE, "{path}");
    }
    // None of them spent the nonce.
    let answer = service.post(REGISTER.0, good.to_string()).await;
    assert_eq!(answer.status, StatusCode::OK, "{answer:?}");
}

/// Wait until the turn of an hour, midnight UTC among them, is not about to fall
/// into the test: the counts start again then, and the daily totals move on.
async fn away_from_the_turn_of_an_hour() {
    let left = 3_600 - now().rem_euclid(3_600);
    if left < 30 {
        tokio::time::sleep(Duration::from_secs(left.unsigned_abs() + 1)).await;
    }
}

/// A service whose count of today is a whole day's: the registrations of the day
/// it started on are never shown.
async fn running_for_days() -> Service {
    away_from_the_turn_of_an_hour().await;
    let service = Service::start().await;
    let earlier = u64::try_from(now()).expect("positive") - 3 * 86_400;
    service.basic.daily_totals(earlier);
    service
}

/// Both totals as they will read once today has finished.
fn totals(service: &Service) -> (u64, u64) {
    let tomorrow = u64::try_from(now()).expect("positive") + 86_400;
    let page = service.basic.daily_totals(tomorrow);
    let sample = |name: &str| {
        let line = page.lines().find_map(|line| line.strip_prefix(name));
        let value = line.unwrap_or_else(|| panic!("{name} in {page}"));
        value.trim().parse().expect("a number")
    };
    (
        sample("proxenos_basic_registrations_last_day"),
        sample("proxenos_basic_failures_last_day"),
    )
}

#[tokio::test]
async fn new_registrations_are_counted_and_nothing_else_is() {
    let service = running_for_days().await;
    let (root, expired, paid) = (Root::new(0x21), Root::new(0x22), Root::new(0x23));
    stored(&service, &expired, now() - 10).await;
    let comp = service.repo.insert_comp(&paid.hash(), None, now()).await;
    comp.expect("comp");
    for root in [&root, &expired, &paid] {
        assert_eq!(service.act(root, REGISTER).await.status, StatusCode::OK);
    }
    assert_eq!(totals(&service), (2, 0));
}

#[tokio::test]
async fn a_repeat_a_renewal_and_a_paid_mesh_are_no_new_registration() {
    let service = running_for_days().await;
    let (root, paid) = (Root::new(0x21), Root::new(0x23));
    stored(&service, &root, now() + 1_000).await;
    let comp = service.repo.insert_comp(&paid.hash(), None, now()).await;
    comp.expect("comp");
    for (root, action) in [(&root, REGISTER), (&root, RENEW), (&paid, REGISTER)] {
        assert_eq!(service.act(root, action).await.status, StatusCode::OK);
    }
    assert_eq!(
        service.act(&paid, RENEW).await.status,
        StatusCode::NOT_FOUND
    );
    assert_eq!(totals(&service), (0, 0));
}

/// The routes log nothing, so this number is the only trace of a fault.
#[tokio::test]
async fn every_internal_error_is_counted() {
    let service = running_for_days().await;
    let root = Root::new(0x21);
    sqlx::query("DROP TABLE basic_registrations")
        .execute(service.repo.pool())
        .await
        .expect("drop");
    for action in ACTIONS {
        let answer = service.act(&root, action).await;
        assert_eq!(answer.status, StatusCode::INTERNAL_SERVER_ERROR);
        assert_eq!(answer.error(), "internal");
    }
    let answer = service.voucher("/v1/basic/voucher", &root).await;
    assert_eq!(answer.status, StatusCode::INTERNAL_SERVER_ERROR);
    assert_eq!(totals(&service), (0, 4));
}

/// The page is on its own listener only, and today's count is not on it.
#[tokio::test]
async fn the_totals_page_is_apart_and_holds_back_the_running_day() {
    away_from_the_turn_of_an_hour().await;
    let mut service = Service::start().await;
    service.act(&Root::new(0x21), REGISTER).await;
    let get = || {
        Request::get("/metrics")
            .body(Body::empty())
            .expect("request")
    };
    assert_eq!(service.send(get()).await.status, StatusCode::NOT_FOUND);

    service.router = metrics_router(service.basic.clone());
    let page = service.send(get()).await;
    assert_eq!(page.status, StatusCode::OK);
    assert!(!page.body.contains('{'), "a label: {}", page.body);
    let samples = page.body.lines().filter(|line| !line.starts_with('#'));
    assert_eq!(samples.count(), 0, "{}", page.body);
}

fn entitlementd(args: &[&str]) -> std::process::Command {
    let mut command = std::process::Command::new(env!("CARGO_BIN_EXE_proxenos-entitlementd"));
    command.args(args);
    command
}

/// Start `serve` with `args`, which it must refuse, and return what it says.
fn refused(args: &[&str]) -> String {
    let mut serve = entitlementd(&["serve"])
        .args(args)
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .expect("run");
    // It would serve for ever if it did not refuse.
    let deadline = Instant::now() + Duration::from_secs(30);
    let status = loop {
        if let Some(status) = serve.try_wait().expect("wait") {
            break Some(status);
        }
        if Instant::now() > deadline {
            serve.kill().expect("kill");
            serve.wait().expect("wait");
            break None;
        }
        std::thread::sleep(Duration::from_millis(20));
    };
    assert_eq!(status.map(|s| s.success()), Some(false), "it started");
    std::io::read_to_string(serve.stderr.take().expect("piped")).expect("read")
}

/// Whatever `serve` refuses to start on, it finds before it opens the database:
/// opening migrates it, and then the older build does not start any more.
///
/// The first case is ADR 0028 rule 13: with one key for both tiers, whoever gets
/// hold of the BASIC key could sign paid vouchers too.
#[test]
fn a_refused_start_leaves_the_database_alone() {
    let dir = tempfile::TempDir::new().expect("tempdir");
    let path = |name: &str| dir.path().join(name).to_str().expect("utf-8").to_owned();
    let (paid, copy, basic) = (path("paid.key"), path("copy.key"), path("basic.key"));
    for key in [&paid, &basic] {
        let made = entitlementd(&["keygen", "--out", key]).output();
        assert!(made.expect("run").status.success());
    }
    // `copy` keeps the mode, which the loader checks.
    std::fs::copy(&paid, &copy).expect("copy");
    let missing = path("missing.key");
    let taken = std::net::TcpListener::bind("127.0.0.1:0").expect("bind");
    let taken = taken.local_addr().expect("address").to_string();
    let free = "127.0.0.1:0";

    let keys: [&str; 3] = ["--issuer-key-file", &paid, "--basic-issuer-key-file"];
    let cases: [(&[&str], &str); 7] = [
        (&[&copy], "holds the same key as --issuer-key-file"),
        (&[&missing], "own, made with `keygen --tier basic`"),
        (&[&basic, "--listen", &taken], "bind --listen"),
        (
            &[&basic, "--metrics-listen", &taken],
            "bind --metrics-listen",
        ),
        (
            &[&basic, "--app-store-bundle-id", "x"],
            "at least one --app-store-product-id",
        ),
        (
            &[
                &basic,
                "--app-store-bundle-id",
                "x",
                "--app-store-product-id",
                "x",
            ],
            "needs --asc-key-id",
        ),
        (
            &[
                &basic,
                "--app-store-bundle-id",
                "x",
                "--app-store-product-id",
                "x",
                "--app-store-environment",
                "x",
            ],
            "environment",
        ),
    ];
    // An empty file is a database that `serve` would fill.
    let (absent, empty) = (path("absent.db"), path("empty.db"));
    std::fs::write(&empty, "").expect("write");
    for (args, says) in cases {
        for db in [&absent, &empty] {
            let mut all: Vec<&str> = vec!["--db", db];
            if !args.contains(&"--listen") {
                all.extend(["--listen", free]);
            }
            all.extend(keys);
            all.extend(args);
            let stderr = refused(&all);
            assert!(stderr.contains(says), "{args:?}: {stderr}");
        }
        assert!(!std::path::Path::new(&absent).exists(), "{args:?}");
        assert_eq!(std::fs::read(&empty).expect("read"), b"", "{args:?}");
    }
}

/// What `serve` puts together: the routes, the clean-up and the totals' own
/// listener.
#[tokio::test]
async fn serve_mounts_the_routes_cleans_up_and_serves_the_totals() {
    struct Serving(std::process::Child);
    impl Drop for Serving {
        fn drop(&mut self) {
            let _ = self.0.kill();
            let _ = self.0.wait();
        }
    }

    let dir = tempfile::TempDir::new().expect("tempdir");
    let path = |name: &str| dir.path().join(name).to_str().expect("utf-8").to_owned();
    for (name, tier) in [("paid.key", "premium"), ("basic.key", "basic")] {
        let made = entitlementd(&["keygen", "--out", &path(name), "--tier", tier])
            .output()
            .expect("run");
        assert!(made.status.success());
    }
    let pool = store::open(std::path::Path::new(&path("test.db")))
        .await
        .expect("open store");
    let repo = SqliteSubscriptionRepo::new(pool);
    let expired = Root::new(0x21).hash();
    sqlx::query("INSERT INTO basic_registrations VALUES (?, 1)")
        .bind(&expired)
        .execute(repo.pool())
        .await
        .expect("register");

    // Free a moment ago; `serve` does not say which port it was given for 0.
    let free = || {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("bind");
        listener.local_addr().expect("address").to_string()
    };
    let (service, totals) = (free(), free());
    let _serving = Serving(
        entitlementd(&["serve", "--listen", &service, "--metrics-listen", &totals])
            .args(["--db", &path("test.db")])
            .args(["--issuer-key-file", &path("paid.key")])
            .args(["--basic-issuer-key-file", &path("basic.key")])
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .spawn()
            .expect("run"),
    );
    let ask = |address: &str, request: &str| -> std::io::Result<String> {
        use std::io::{Read as _, Write as _};
        let mut stream = std::net::TcpStream::connect(address)?;
        stream.set_read_timeout(Some(Duration::from_secs(5)))?;
        write!(
            stream,
            "{request} HTTP/1.1\r\nhost: x\r\ncontent-length: 0\r\nconnection: close\r\n\r\n"
        )?;
        let mut answer = String::new();
        stream.read_to_string(&mut answer)?;
        Ok(answer)
    };
    let deadline = Instant::now() + Duration::from_secs(30);
    let mut seen = (String::new(), String::new(), Some(1));
    while Instant::now() < deadline {
        // Asked again only until it answers: the limits count these requests.
        if seen.0.is_empty() {
            seen.0 = ask(&service, "POST /v1/basic/nonce").unwrap_or_default();
            // It has cleaned up before it takes a request, so this is not
            // asked again.
            if !seen.0.is_empty() {
                seen.2 = repo.basic_registration(&expired).await.expect("read");
            }
        }
        seen.1 = ask(&totals, "GET /metrics").unwrap_or_default();
        if seen.0.contains("\"nonce\"") && seen.1.contains("# TYPE") && seen.2.is_none() {
            return;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    panic!("the nonce route, the totals and the expired registration: {seen:?}");
}

/// The words after `keygen` are what the operator does next: a paid relay that
/// pinned the BASIC key would accept paid vouchers signed with it.
#[test]
fn keygen_says_where_a_basic_key_must_not_be_pinned() {
    let dir = tempfile::TempDir::new().expect("tempdir");
    let keygen = |tier: &[&str], name: &str| {
        let out = dir.path().join(name);
        let public = out.with_extension("pub");
        let output = entitlementd(&["keygen", "--out"])
            .arg(&out)
            .arg("--pub-out")
            .arg(&public)
            .args(tier)
            .output()
            .expect("run");
        assert!(output.status.success());
        assert_eq!(std::fs::read(public).expect("public half").len(), 65);
        String::from_utf8(output.stdout).expect("utf-8")
    };
    const PIN_IT: &str = "pin THIS path in [relay.entitlement] issuer_pubs";
    let paid = keygen(&[], "paid");
    assert!(paid.contains(PIN_IT), "{paid}");
    let basic = keygen(&["--tier", "basic"], "basic");
    assert!(!basic.contains(PIN_IT), "{basic}");
    assert!(
        basic.contains("NEVER pin its public half on a paid relay"),
        "{basic}"
    );
}
