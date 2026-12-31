// SPDX-License-Identifier: LicenseRef-Proxenos-Commercial
// Copyright 2026 Proxenos Systems PBC

//! A phone and a seat for the BASIC routes: the service on a temp store, driven
//! in-process. And a connection in memory, for any router.

// Compiled into three test binaries, and each uses only a part of it.
#![allow(dead_code)]

use std::net::{IpAddr, SocketAddr};
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};

use axum::Router;
use axum::body::Body;
use axum::extract::ConnectInfo;
use axum::extract::connect_info::MockConnectInfo;
use axum::http::{Request, StatusCode};
use p256::ecdsa::SigningKey;
use p256::ecdsa::signature::Signer as _;
use proxenos_entitlementd::basic_routes::BasicRelays;
use proxenos_entitlementd::basic_store::MAX_REGISTRATIONS;
use proxenos_entitlementd::encode_hex;
use proxenos_entitlementd::routes::{AppState, RateLimitConfig, router};
use proxenos_entitlementd::signer::SoftwareVoucherSigner;
use proxenos_entitlementd::store::{self, SqliteSubscriptionRepo};
use proxenos_mesh_cert::{RelayRegistrationAction, VoucherIssuerKey, root_pub_hash};
use tokio::io::DuplexStream;
use tokio::task::JoinHandle;
use tower::ServiceExt as _;

/// The routes in the order of [`ACTIONS`].
pub const ACTIONS: [(&str, RelayRegistrationAction); 3] = [
    ("/v1/basic/register", RelayRegistrationAction::Register),
    ("/v1/basic/renew", RelayRegistrationAction::Renew),
    ("/v1/basic/delete", RelayRegistrationAction::Delete),
];

/// What came back, byte for byte.
#[derive(Debug, PartialEq, Eq)]
pub struct Answer {
    pub status: StatusCode,
    pub body: String,
}

impl Answer {
    pub fn json(&self) -> serde_json::Value {
        serde_json::from_str(&self.body).expect("a json body")
    }

    pub fn error(&self) -> String {
        self.json()["error"].as_str().unwrap_or_default().to_owned()
    }
}

pub struct Service {
    _dir: tempfile::TempDir,
    pub router: Router,
    pub repo: SqliteSubscriptionRepo,
    pub paid_pub: Vec<u8>,
    pub basic_pub: Vec<u8>,
    pub basic: Arc<BasicRelays>,
    next_peer: AtomicU32,
}

impl Service {
    pub async fn start() -> Self {
        Self::with(|state| state).await
    }

    pub async fn with(configure: impl FnOnce(AppState) -> AppState) -> Self {
        let dir = tempfile::TempDir::new().expect("tempdir");
        let pool = store::open(&dir.path().join("test.db"))
            .await
            .expect("open store");
        let repo = SqliteSubscriptionRepo::new(pool);
        let (paid, basic) = (VoucherIssuerKey::generate(), VoucherIssuerKey::generate());
        let (paid_pub, basic_pub) = (paid.public_sec1(), basic.public_sec1());
        let relays = Arc::new(BasicRelays::new(
            Arc::new(SoftwareVoucherSigner::new(basic)),
            &repo,
        ));
        let state = AppState::new(
            repo.clone(),
            Arc::new(SoftwareVoucherSigner::new(paid)),
            RateLimitConfig {
                max_per_window: 0,
                window_secs: 3_600,
            },
        )
        .with_basic_relays(relays.clone());
        Self {
            _dir: dir,
            router: router(configure(state)),
            repo,
            paid_pub,
            basic_pub,
            basic: relays,
            next_peer: AtomicU32::new(0x0a00_0001),
        }
    }

    /// An address no request came from yet, so that the limits stay out of the
    /// tests of everything else.
    pub fn fresh_peer(&self) -> IpAddr {
        IpAddr::V4(self.next_peer.fetch_add(1, Ordering::Relaxed).into())
    }

    pub async fn post_from(&self, peer: IpAddr, path: &str, body: impl Into<Body>) -> Answer {
        self.send(
            Request::post(path)
                .extension(ConnectInfo(SocketAddr::new(peer, 40_000)))
                .body(body.into())
                .expect("request"),
        )
        .await
    }

    pub async fn send(&self, request: Request<Body>) -> Answer {
        let response = self.router.clone().oneshot(request).await.expect("oneshot");
        let status = response.status();
        let body = axum::body::to_bytes(response.into_body(), usize::MAX)
            .await
            .expect("body");
        Answer {
            status,
            body: String::from_utf8(body.to_vec()).expect("utf-8"),
        }
    }

    pub async fn post(&self, path: &str, body: impl Into<Body>) -> Answer {
        self.post_from(self.fresh_peer(), path, body).await
    }

    pub async fn nonce(&self) -> String {
        let answer = self.post("/v1/basic/nonce", Body::empty()).await;
        assert_eq!(answer.status, StatusCode::OK, "{answer:?}");
        answer.json()["nonce"].as_str().expect("a nonce").to_owned()
    }

    /// Fill what is left of the table with registrations that end at `end`.
    pub async fn fill_table(&self, end: i64) {
        sqlx::query(
            "WITH RECURSIVE n(i) AS (SELECT COUNT(*) + 1 FROM basic_registrations \
             UNION ALL SELECT i + 1 FROM n WHERE i < ?1) \
             INSERT INTO basic_registrations SELECT printf('%064x', i), ?2 FROM n",
        )
        .bind(MAX_REGISTRATIONS)
        .bind(end)
        .execute(self.repo.pool())
        .await
        .expect("fill");
    }

    /// The whole action as a phone does it: a nonce, the proof, the request.
    pub async fn act(
        &self,
        root: &Root,
        (path, action): (&str, RelayRegistrationAction),
    ) -> Answer {
        let nonce = self.nonce().await;
        self.post(path, root.request(action, &nonce)).await
    }

    pub async fn voucher(&self, path: &str, root: &Root) -> Answer {
        let body = serde_json::json!({ "root_pub_sec1": root.pub_hex() });
        let request = Request::post(path)
            .header("content-type", "application/json")
            .extension(ConnectInfo(SocketAddr::new(self.fresh_peer(), 40_000)))
            .body(Body::from(body.to_string()))
            .expect("request");
        self.send(request).await
    }
}

/// A mesh root key, held as the phone holds it.
pub struct Root(SigningKey);

impl Root {
    pub fn new(seed: u8) -> Self {
        Self(SigningKey::from_slice(&[seed; 32]).expect("a scalar"))
    }

    pub fn pub_sec1(&self) -> Vec<u8> {
        self.0.verifying_key().to_sec1_bytes().to_vec()
    }

    pub fn pub_hex(&self) -> String {
        encode_hex(&self.pub_sec1())
    }

    pub fn hash(&self) -> String {
        encode_hex(&root_pub_hash(&self.pub_sec1()))
    }

    pub fn sign(&self, action: RelayRegistrationAction, nonce_hex: &str) -> String {
        let nonce: Vec<u8> = (0..nonce_hex.len())
            .step_by(2)
            .map(|i| u8::from_str_radix(&nonce_hex[i..i + 2], 16).expect("hex"))
            .collect();
        let message =
            proxenos_mesh_cert::relay_registration_signing_bytes(action, &nonce, &self.pub_sec1())
                .expect("signing bytes");
        let signature: p256::ecdsa::Signature = self.0.sign(&message);
        encode_hex(&signature.to_bytes())
    }

    pub fn request(&self, action: RelayRegistrationAction, nonce_hex: &str) -> String {
        serde_json::json!({
            "root_pub_sec1": self.pub_hex(),
            "nonce": nonce_hex,
            "pop_sig": self.sign(action, nonce_hex),
        })
        .to_string()
    }
}

/// Accepts one connection, and no other.
struct OneConnection(Option<DuplexStream>);

impl axum::serve::Listener for OneConnection {
    type Io = DuplexStream;
    type Addr = ();

    async fn accept(&mut self) -> (DuplexStream, ()) {
        match self.0.take() {
            Some(io) => (io, ()),
            None => std::future::pending().await,
        }
    }

    fn local_addr(&self) -> std::io::Result<()> {
        Ok(())
    }
}

/// Serves the router over one connection in memory, as if it came from `peer`,
/// and gives the caller's end.
pub fn serve_one(
    router: &Router,
    peer: SocketAddr,
) -> (DuplexStream, JoinHandle<std::io::Result<()>>) {
    let (client, server) = tokio::io::duplex(256 * 1024);
    let service = router.clone().layer(MockConnectInfo(peer));
    let serving =
        tokio::spawn(async move { axum::serve(OneConnection(Some(server)), service).await });
    (client, serving)
}
