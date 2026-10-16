// SPDX-License-Identifier: LicenseRef-Proxenos-Commercial
// Copyright 2026 Proxenos Systems PBC

//! The App Store Server API client (byzantion/10.4) — the one place this
//! service talks TO Apple rather than being talked to.
//!
//! Deliberately four calls, no more:
//!
//! - **`GET /inApps/v1/subscriptions/{originalTransactionId}`** — ask Apple what
//!   a subscription's state actually is. The notification rail is push, and push
//!   can be missed (a redeploy during a delivery window, a rotated URL); this is
//!   the operator's way to reconcile one row by hand.
//! - **`POST /inApps/v1/notifications/test`** and
//!   **`GET /inApps/v1/notifications/test/{token}`** — the runbook's
//!   pre-purchase wiring check. Apple sends itself a `TEST` notification through
//!   the configured URL and then tells you what happened, which is the only way
//!   to find out that the URL is wrong BEFORE a real purchase depends on it.
//! - **`POST /inApps/v1/notifications/history`** — the 10.5b fixture capture:
//!   fetch the exact `signedPayload` bytes Apple already delivered (or tried to
//!   deliver) to the configured URL, so the rehearsal's real artifacts can be
//!   committed as fixtures. The 10.5.1 pin discipline forbids instrumenting the
//!   deployed service to save them at receipt time, so capture is post-hoc,
//!   from a local binary — and sandbox history is kept for only 30 days, so
//!   promptly after the rehearsal.
//!
//! **Apple's own API is not a trust shortcut.** Every response body is a JWS,
//! and every one of them goes back through the same H6 predicate
//! ([`super::jws::verify_apple_jws`]) as a pushed notification. Having asked the
//! question over TLS does not make the answer self-authenticating, and treating
//! it as though it did would leave one path into the entitlement decision that
//! the negative matrix never covers.
//!
//! **Surfaced as CLI subcommands, never HTTP routes** — the same CLI-only-admin
//! posture as the comp rail (ADR 0028): this service exposes no administrative
//! endpoint, so the operator reaches these through `docker exec` and the shell
//! rather than through a door on the internet. `subscription_status` is the one
//! exception, and it is not an administrative door: since the
//! refund-before-first-bind fix it also serves `/v1/subscribe`'s FIRST-bind arm
//! through [`super::liveness::RailStatusSource`], inbound-triggered but never
//! inbound-addressable. That is what puts this client on a request path, and
//! why its HTTP client carries explicit timeouts.
//!
//! Authentication is an ES256 JWT signed with an App Store Connect API key
//! (`.p8`). The key file is custody-checked exactly like the issuer key — it is
//! a credential that can read every subscriber's billing state, so a
//! group-readable one is refused rather than warned about.
//!
//! **Live-proven (byzantion/10.5b):** the transport first ran against Apple at
//! the rehearsal's wiring check (2026-08-05) — the sandbox test-notification
//! round-trip delivered and verified through the pinned anchors. The hermetic
//! coverage (JWT construction, verify-then-decode of a fixture-chain response)
//! stands unchanged beside it.

use std::path::Path;

use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use serde::Deserialize;
use zeroize::Zeroizing;

use super::anchors::TrustAnchors;
use super::jws::{JwsError, verify_apple_jws};
use super::model::{Environment, NotificationPayload, TransactionPayload};

/// Apple's production App Store Server API host.
const PRODUCTION_BASE_URL: &str = "https://api.storekit.itunes.apple.com";
/// Apple's sandbox host — a DIFFERENT host, not a path or a header. Sending a
/// sandbox transaction id to the production host answers "not found", which is
/// the single most common way this integration is mis-wired.
const SANDBOX_BASE_URL: &str = "https://api.storekit-sandbox.itunes.apple.com";

/// The JWT audience Apple requires, verbatim.
const JWT_AUDIENCE: &str = "appstoreconnect-v1";

/// Token lifetime. Apple's ceiling is 60 minutes and rejects anything past it;
/// 20 keeps a comfortable margin for clock skew in both directions on a token
/// that is minted fresh per call anyway.
const JWT_LIFETIME_SECS: u64 = 1200;

/// Whole-request ceiling. This client is on `/v1/subscribe`'s first-bind arm,
/// and axum mounts no request-timeout layer, so without a bound here a hung
/// Apple connection holds a request task until the client gives up. Generous
/// enough that a slow-but-working call still succeeds — the refusal it would
/// otherwise produce costs the customer a retry.
const REQUEST_TIMEOUT_SECS: u64 = 10;
/// Connect ceiling, inside [`REQUEST_TIMEOUT_SECS`]. A black-holed SYN is the
/// failure mode that otherwise waits on the OS.
const CONNECT_TIMEOUT_SECS: u64 = 5;

/// Why an App Store Server API call failed.
#[derive(Debug, thiserror::Error)]
pub enum ClientError {
    /// The `.p8` key file could not be read, or its permissions are too broad.
    /// Reuses the issuer key's custody error because it is the same rule and
    /// the same message: a secret file must not be group- or world-readable.
    #[error(transparent)]
    Custody(#[from] crate::signer::SignerError),
    /// The `.p8` did not parse as a PKCS#8 P-256 private key.
    #[error("App Store Connect key {path} is not a PKCS#8 P-256 private key")]
    MalformedKey {
        /// The offending path.
        path: String,
    },
    /// Local StoreKit testing has no server API — there is no Apple to ask.
    #[error("the App Store Server API has no Xcode environment")]
    NoXcodeEnvironment,
    /// The request could not be made at all.
    #[error("App Store Server API transport: {0}")]
    Transport(#[from] reqwest::Error),
    /// Apple answered, unhappily.
    #[error("App Store Server API returned HTTP {status}: {body}")]
    Status {
        /// The HTTP status.
        status: u16,
        /// Apple's error body, truncated for logs.
        body: String,
    },
    /// The response was not the JSON shape this client expects.
    #[error("App Store Server API response was not the expected shape")]
    MalformedResponse,
    /// A JWS in the response failed the H6 predicate — the same refusal
    /// vocabulary as a pushed notification.
    #[error("App Store Server API response carried an unverifiable JWS: {0}")]
    Jws(#[from] JwsError),
}

/// An App Store Connect API key, ready to mint bearer tokens.
///
/// The three identifiers all come from App Store Connect and all three are
/// required: the key id names WHICH key (Apple looks it up by `kid`), the
/// issuer id names the account, and the bundle id scopes the token to one app.
pub struct AscCredentials {
    key_id: String,
    issuer_id: String,
    bundle_id: String,
    signing_key: p256::ecdsa::SigningKey,
}

impl std::fmt::Debug for AscCredentials {
    /// Never renders the key — the [`proxenos_mesh_cert`] / `Secret` discipline.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AscCredentials")
            .field("key_id", &self.key_id)
            .field("issuer_id", &self.issuer_id)
            .field("bundle_id", &self.bundle_id)
            .field("signing_key", &"<redacted>")
            .finish()
    }
}

impl AscCredentials {
    /// Load a `.p8` from disk, custody-checked (mode `0600`, the issuer-key
    /// rule) and zeroized after parsing.
    pub fn load(
        path: &Path,
        key_id: String,
        issuer_id: String,
        bundle_id: String,
    ) -> Result<Self, ClientError> {
        let pem = Zeroizing::new(crate::signer::read_private_file(path)?);
        Self::from_pem(&pem, key_id, issuer_id, bundle_id).ok_or_else(|| {
            ClientError::MalformedKey {
                path: path.display().to_string(),
            }
        })
    }

    /// Parse an in-memory `.p8` (tests; `load` is the deployment path).
    pub fn from_pem(
        pem: &str,
        key_id: String,
        issuer_id: String,
        bundle_id: String,
    ) -> Option<Self> {
        use p256::pkcs8::DecodePrivateKey as _;
        let secret = p256::SecretKey::from_pkcs8_pem(pem).ok()?;
        Some(Self {
            key_id,
            issuer_id,
            bundle_id,
            signing_key: secret.into(),
        })
    }

    /// Mint a bearer token valid from `now_unix`.
    ///
    /// `alg`/`kid`/`typ` in the header and `iss`/`iat`/`exp`/`aud`/`bid` in the
    /// claims are all mandatory to Apple; omitting `bid` in particular fails
    /// with an unhelpful 401 rather than a validation message.
    pub fn sign_jwt(&self, now_unix: u64) -> String {
        use p256::ecdsa::signature::Signer as _;

        let header = serde_json::json!({
            "alg": "ES256",
            "kid": self.key_id,
            "typ": "JWT",
        });
        let claims = serde_json::json!({
            "iss": self.issuer_id,
            "iat": now_unix,
            "exp": now_unix + JWT_LIFETIME_SECS,
            "aud": JWT_AUDIENCE,
            "bid": self.bundle_id,
        });
        let signing_input = format!(
            "{}.{}",
            URL_SAFE_NO_PAD.encode(header.to_string()),
            URL_SAFE_NO_PAD.encode(claims.to_string()),
        );
        // Raw r||s, like the JWS bodies Apple sends us — not DER.
        let signature: p256::ecdsa::Signature = self.signing_key.sign(signing_input.as_bytes());
        format!(
            "{signing_input}.{}",
            URL_SAFE_NO_PAD.encode(signature.to_bytes())
        )
    }
}

/// What Apple reported about a test notification's delivery.
#[derive(Debug)]
pub struct TestNotificationResult {
    /// Apple's own summary of the first attempt (`SUCCESS`, or a failure code).
    pub first_send_attempt_result: Option<String>,
    /// The verified notification Apple delivered, when it got far enough to
    /// have one.
    pub payload: Option<NotificationPayload>,
    /// The exact compact JWS behind `payload` — what a committed fixture
    /// carries. `Some` iff `payload` is (raw is never handed over unverified).
    pub raw: Option<String>,
}

/// One transaction Apple currently reports for a subscription, verified, with
/// the raw artifacts alongside the decode.
pub struct SubscriptionEntry {
    /// The exact compact transaction JWS — what a committed fixture carries.
    pub transaction_raw: String,
    /// The verified decode of `transaction_raw`.
    pub transaction: TransactionPayload,
    /// The raw renewal-info JWS, verified through the same predicate but
    /// deliberately not modeled — the service reads nothing from it, and a
    /// decode type with no consumer would be an invented contract.
    pub renewal_raw: Option<String>,
    /// The renewal artifact's own `signedDate` (Apple milliseconds), read off
    /// the verified envelope for fixture naming.
    pub renewal_signed_date_ms: Option<i64>,
}

/// One notification Apple recorded for the configured URL, verified.
pub struct NotificationHistoryEntry {
    /// The exact compact JWS Apple delivered (or tried to) — what a committed
    /// fixture carries.
    pub raw: String,
    /// The verified decode of `raw`.
    pub payload: NotificationPayload,
    /// Apple's per-attempt delivery results (`SUCCESS`, or a failure code),
    /// oldest first as Apple reports them.
    pub send_attempt_results: Vec<String>,
}

/// The history request body, built by name — Apple's field names are
/// load-bearing and asserted by a test, like the JWT claims. The transaction
/// filter is ABSENT when unused, not null.
fn history_request_body(
    start_ms: i64,
    end_ms: i64,
    transaction_id: Option<&str>,
) -> serde_json::Value {
    let mut body = serde_json::json!({
        "startDate": start_ms,
        "endDate": end_ms,
    });
    if let Some(id) = transaction_id {
        body["transactionId"] = id.into();
    }
    body
}

/// The App Store Server API, bound to one environment and one key.
pub struct AppStoreServerApi {
    credentials: AscCredentials,
    base_url: &'static str,
    anchors: TrustAnchors,
    http: reqwest::Client,
}

impl AppStoreServerApi {
    /// Build a client for `environment`. [`Environment::Xcode`] is refused:
    /// local StoreKit testing is entirely on-device, with no Apple service
    /// behind it.
    pub fn new(
        credentials: AscCredentials,
        environment: Environment,
        anchors: TrustAnchors,
    ) -> Result<Self, ClientError> {
        let base_url = match environment {
            Environment::Production => PRODUCTION_BASE_URL,
            Environment::Sandbox => SANDBOX_BASE_URL,
            Environment::Xcode => return Err(ClientError::NoXcodeEnvironment),
        };
        // No redirect following: `base_url` is the ONE host this client may
        // reach (pinned by the wiring test below), and the signed-JWT POSTs
        // would replay their body on a `307`/`308`. `reqwest`'s default is
        // `Policy::limited(10)` — the workspace rule is that a client carrying
        // a credential never follows a hop.
        let http = reqwest::Client::builder()
            .timeout(std::time::Duration::from_secs(REQUEST_TIMEOUT_SECS))
            .connect_timeout(std::time::Duration::from_secs(CONNECT_TIMEOUT_SECS))
            .redirect(reqwest::redirect::Policy::none())
            .build()?;
        Ok(Self {
            credentials,
            base_url,
            anchors,
            http,
        })
    }

    /// The one host this client may reach — read by the wiring test that pins
    /// the deployment's environment to it.
    pub fn base_url(&self) -> &str {
        self.base_url
    }

    /// Every transaction Apple currently reports for a subscription, verified.
    ///
    /// Apple groups by subscription-group and returns the LAST transaction per
    /// group; for this service's single group that is one entry, but the shape
    /// is a list and is read as one.
    pub async fn subscription_status(
        &self,
        original_transaction_id: &str,
        now_unix: u64,
    ) -> Result<Vec<SubscriptionEntry>, ClientError> {
        #[derive(Deserialize)]
        struct Response {
            data: Vec<Group>,
        }
        #[derive(Deserialize)]
        #[serde(rename_all = "camelCase")]
        struct Group {
            #[serde(default)]
            last_transactions: Vec<LastTransaction>,
        }
        #[derive(Deserialize)]
        #[serde(rename_all = "camelCase")]
        struct LastTransaction {
            #[serde(default)]
            signed_transaction_info: Option<String>,
            #[serde(default)]
            signed_renewal_info: Option<String>,
        }

        let url = format!(
            "{}/inApps/v1/subscriptions/{original_transaction_id}",
            self.base_url
        );
        let response: Response = self.get(&url, now_unix).await?;
        let mut entries = Vec::new();
        for last in response
            .data
            .into_iter()
            .flat_map(|group| group.last_transactions)
        {
            let Some(transaction_raw) = last.signed_transaction_info else {
                continue;
            };
            let transaction: TransactionPayload = self.verify_and_decode(&transaction_raw)?;
            let (renewal_raw, renewal_signed_date_ms) = match last.signed_renewal_info {
                Some(raw) => {
                    let verified = verify_apple_jws(&raw, &self.anchors)?;
                    (Some(raw), Some(verified.signed_date_ms()))
                }
                None => (None, None),
            };
            entries.push(SubscriptionEntry {
                transaction_raw,
                transaction,
                renewal_raw,
                renewal_signed_date_ms,
            });
        }
        Ok(entries)
    }

    /// Every notification Apple recorded for the configured URL in
    /// `[start_ms, end_ms]` (Apple milliseconds), verified — the fixture
    /// capture. `transaction_id` narrows to one subscription's notifications
    /// (Apple accepts an original transaction id there); it is the ONLY filter
    /// exposed because Apple makes it mutually exclusive with the
    /// notification-type filter, and a capture wants everything anyway.
    ///
    /// Pagination (20 records/page) is followed to the end; a verification
    /// failure on ANY page aborts the whole call — capture doubles as the
    /// fixture gate's pre-flight, so a bad artifact must stop it.
    pub async fn notification_history(
        &self,
        start_ms: i64,
        end_ms: i64,
        transaction_id: Option<&str>,
        now_unix: u64,
    ) -> Result<Vec<NotificationHistoryEntry>, ClientError> {
        #[derive(Deserialize)]
        #[serde(rename_all = "camelCase")]
        struct Response {
            #[serde(default)]
            notification_history: Vec<Item>,
            #[serde(default)]
            has_more: bool,
            #[serde(default)]
            pagination_token: Option<String>,
        }
        #[derive(Deserialize)]
        #[serde(rename_all = "camelCase")]
        struct Item {
            signed_payload: String,
            #[serde(default)]
            send_attempts: Vec<Attempt>,
        }
        #[derive(Deserialize)]
        #[serde(rename_all = "camelCase")]
        struct Attempt {
            #[serde(default)]
            send_attempt_result: Option<String>,
        }

        let body = history_request_body(start_ms, end_ms, transaction_id);
        let mut entries = Vec::new();
        let mut token: Option<String> = None;
        loop {
            let url = match &token {
                None => format!("{}/inApps/v1/notifications/history", self.base_url),
                Some(t) => format!(
                    "{}/inApps/v1/notifications/history?paginationToken={t}",
                    self.base_url
                ),
            };
            let response: Response = self.post(&url, &body, now_unix).await?;
            for item in response.notification_history {
                let payload = self.verify_and_decode(&item.signed_payload)?;
                entries.push(NotificationHistoryEntry {
                    raw: item.signed_payload,
                    payload,
                    send_attempt_results: item
                        .send_attempts
                        .into_iter()
                        .filter_map(|attempt| attempt.send_attempt_result)
                        .collect(),
                });
            }
            // `hasMore` without a token would spin on the first page forever.
            token = response.pagination_token.filter(|_| response.has_more);
            if token.is_none() {
                break;
            }
        }
        Ok(entries)
    }

    /// Ask Apple to deliver a `TEST` notification to the configured URL.
    /// Returns the token to poll with [`Self::test_notification_result`].
    pub async fn request_test_notification(&self, now_unix: u64) -> Result<String, ClientError> {
        #[derive(Deserialize)]
        #[serde(rename_all = "camelCase")]
        struct Response {
            test_notification_token: String,
        }

        let url = format!("{}/inApps/v1/notifications/test", self.base_url);
        let request = self
            .http
            .post(&url)
            .bearer_auth(self.credentials.sign_jwt(now_unix));
        let response: Response = Self::read(request).await?;
        Ok(response.test_notification_token)
    }

    /// What became of a requested test notification.
    pub async fn test_notification_result(
        &self,
        token: &str,
        now_unix: u64,
    ) -> Result<TestNotificationResult, ClientError> {
        #[derive(Deserialize)]
        #[serde(rename_all = "camelCase")]
        struct Response {
            #[serde(default)]
            signed_payload: Option<String>,
            #[serde(default)]
            first_send_attempt_result: Option<String>,
        }

        let url = format!("{}/inApps/v1/notifications/test/{token}", self.base_url);
        let response: Response = self.get(&url, now_unix).await?;
        let payload = response
            .signed_payload
            .as_deref()
            .map(|jws| self.verify_and_decode(jws))
            .transpose()?;
        // `raw` only travels with a successful verify — an unverifiable JWS
        // errored out on the line above and is never handed to a caller.
        Ok(TestNotificationResult {
            first_send_attempt_result: response.first_send_attempt_result,
            payload,
            raw: response.signed_payload,
        })
    }

    async fn get<T: serde::de::DeserializeOwned>(
        &self,
        url: &str,
        now_unix: u64,
    ) -> Result<T, ClientError> {
        let request = self
            .http
            .get(url)
            .bearer_auth(self.credentials.sign_jwt(now_unix));
        Self::read(request).await
    }

    async fn post<T: serde::de::DeserializeOwned>(
        &self,
        url: &str,
        body: &serde_json::Value,
        now_unix: u64,
    ) -> Result<T, ClientError> {
        // reqwest's `json` feature is deliberately absent (response bodies are
        // read as text so verification precedes deserialization), so the
        // request side sets its content type by hand too.
        let request = self
            .http
            .post(url)
            .bearer_auth(self.credentials.sign_jwt(now_unix))
            .header("content-type", "application/json")
            .body(body.to_string());
        Self::read(request).await
    }

    async fn read<T: serde::de::DeserializeOwned>(
        request: reqwest::RequestBuilder,
    ) -> Result<T, ClientError> {
        let response = request.send().await?;
        let status = response.status();
        let body = response.text().await?;
        if !status.is_success() {
            return Err(ClientError::Status {
                status: status.as_u16(),
                // Apple's error bodies are short; the truncation is a log-safety
                // bound, not a parsing step.
                body: body.chars().take(512).collect(),
            });
        }
        serde_json::from_str(&body).map_err(|_| ClientError::MalformedResponse)
    }

    /// The whole point of the module docs: a response JWS earns nothing from
    /// having arrived over an authenticated request.
    fn verify_and_decode<T: serde::de::DeserializeOwned>(
        &self,
        jws: &str,
    ) -> Result<T, ClientError> {
        let verified = verify_apple_jws(jws, &self.anchors)?;
        verified
            .decode()
            .map_err(|_| ClientError::MalformedResponse)
    }
}

/// The first-bind liveness question, over [`AppStoreServerApi::subscription_status`].
///
/// Only the verified transaction crosses the seam. The renewal artifact and the
/// raw JWS bytes stay here: a decision type carrying material nothing reads
/// would be an invented contract, and the raws exist for fixture capture.
#[async_trait::async_trait]
impl super::liveness::RailStatusSource for AppStoreServerApi {
    async fn current_transactions(
        &self,
        original_transaction_id: &str,
        now_unix: u64,
    ) -> Result<Vec<TransactionPayload>, super::liveness::RailUnavailable> {
        self.subscription_status(original_transaction_id, now_unix)
            .await
            .map(|entries| entries.into_iter().map(|e| e.transaction).collect())
            .map_err(rail_unavailable)
    }
}

/// The bind path's view of a failed status call, safe for its ERROR line.
///
/// reqwest renders the request URL into a transport error, and this URL ends
/// in the purchase's original transaction id: a per-root identifier the bind
/// path would write at ERROR (`future/0189`). The URL is stripped here.
fn rail_unavailable(e: ClientError) -> super::liveness::RailUnavailable {
    match e {
        ClientError::Transport(e) => {
            super::liveness::RailUnavailable::new(ClientError::Transport(e.without_url()))
        }
        other => super::liveness::RailUnavailable::new(other),
    }
}

/// A sentinel that is never a real Apple transaction id, so the startup probe
/// reads nobody's billing state — it asks only whether Apple accepts the key.
///
/// MEASURED against Apple's sandbox rather than assumed: `"0"` is refused at
/// VALIDATION, `HTTP 400 {"errorCode":4000006,"errorMessage":"Invalid
/// transaction id."}`, so Apple never performs a lookup at all. That is the
/// property wanted — the probe cannot touch a subscriber's record even by
/// accident — and it still proves the credential was accepted, because a
/// rejected one never reaches validation (a bad `kid` answers `401
/// Unauthenticated`).
pub const KEY_PROBE_SENTINEL_ID: &str = "0";

/// What a startup probe of the App Store Connect key concluded.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeyProbeVerdict {
    /// Apple answered on the merits — the credential is accepted.
    Accepted,
    /// Apple refused the credential itself. Until it is fixed, NO new customer
    /// can subscribe, because the first-bind path fails closed. This is the
    /// verdict the whole probe exists to surface.
    Rejected,
    /// Apple could not be reached. Says nothing about the key.
    Unreachable,
}

/// Classify a sentinel [`AppStoreServerApi::subscription_status`] outcome.
///
/// Pure, so the one part of the probe worth asserting is asserted offline; the
/// call itself cannot be hermetic. `None` means Apple answered successfully.
///
/// The load-bearing split is auth-shaped-vs-anything-else, and it was measured
/// against Apple's sandbox before it was trusted: a bad `kid` answers `401
/// Unauthenticated`, while the sentinel under a GOOD key answers `400`
/// `4000006 Invalid transaction id.` — a semantic complaint, which only a
/// request that cleared authentication can earn. So any non-auth status is a
/// SUCCESSFUL probe. `MalformedResponse` and `Jws` likewise mean the credential
/// got us a body — they are integrity problems, not key problems, and the call
/// site logs them either way.
pub fn classify_key_probe(error: Option<&ClientError>) -> KeyProbeVerdict {
    match error {
        None => KeyProbeVerdict::Accepted,
        Some(ClientError::Status {
            status: 401 | 403, ..
        }) => KeyProbeVerdict::Rejected,
        Some(ClientError::Status { .. } | ClientError::MalformedResponse | ClientError::Jws(_)) => {
            KeyProbeVerdict::Accepted
        }
        Some(ClientError::Transport(_)) => KeyProbeVerdict::Unreachable,
        // Custody and parse faults cannot occur after construction; if one ever
        // does, it is still "no new customer can subscribe".
        Some(
            ClientError::Custody(_)
            | ClientError::MalformedKey { .. }
            | ClientError::NoXcodeEnvironment,
        ) => KeyProbeVerdict::Rejected,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use p256::ecdsa::signature::Verifier as _;

    /// `future/0189`: a transport failure on the status call carries no
    /// transaction id into the bind path's ERROR line. A real reqwest error
    /// against a closed loopback port, on the status URL's shape.
    #[tokio::test]
    async fn a_rail_transport_error_names_no_transaction() {
        let txn = "2000000000000999";
        let url = format!("http://127.0.0.1:1/inApps/v1/subscriptions/{txn}");
        let err = reqwest::Client::new()
            .get(&url)
            .send()
            .await
            .expect_err("nothing listens on port 1");
        // The instrument: unmapped, the error names the transaction.
        assert!(
            ClientError::Transport(err.without_url().with_url(url.parse().unwrap()))
                .to_string()
                .contains(txn)
        );
        let err = reqwest::Client::new()
            .get(&url)
            .send()
            .await
            .expect_err("nothing listens on port 1");
        let detail = rail_unavailable(ClientError::Transport(err)).detail;
        assert!(!detail.contains(txn), "{detail}");
        assert!(detail.contains("transport"), "{detail}");
    }
    use p256::pkcs8::EncodePrivateKey as _;

    /// A throwaway `.p8`, generated in-process — no key material is committed.
    fn credentials() -> (AscCredentials, p256::ecdsa::VerifyingKey) {
        let secret = p256::SecretKey::from_slice(&[0x42; 32]).expect("valid scalar");
        let pem = secret
            .to_pkcs8_pem(p256::pkcs8::LineEnding::LF)
            .expect("encode pkcs8");
        let verifying = *p256::ecdsa::SigningKey::from(&secret).verifying_key();
        let credentials = AscCredentials::from_pem(
            &pem,
            "ABC123DEFG".to_string(),
            "issuer-uuid".to_string(),
            "systems.proxenos.Example".to_string(),
        )
        .expect("parse pem");
        (credentials, verifying)
    }

    fn segment(jwt: &str, index: usize) -> serde_json::Value {
        let raw = jwt.split('.').nth(index).expect("segment present");
        serde_json::from_slice(&URL_SAFE_NO_PAD.decode(raw).expect("base64url"))
            .expect("json segment")
    }

    /// Apple rejects a token missing any of these, usually with a bare 401 —
    /// so each claim is asserted by name rather than trusted to the serializer.
    #[test]
    fn the_bearer_token_carries_every_claim_apple_requires() {
        let (credentials, _) = credentials();
        let jwt = credentials.sign_jwt(1_750_000_000);

        let header = segment(&jwt, 0);
        assert_eq!(header["alg"], "ES256");
        assert_eq!(header["kid"], "ABC123DEFG");
        assert_eq!(header["typ"], "JWT");

        let claims = segment(&jwt, 1);
        assert_eq!(claims["iss"], "issuer-uuid");
        assert_eq!(claims["aud"], "appstoreconnect-v1");
        assert_eq!(claims["bid"], "systems.proxenos.Example");
        assert_eq!(claims["iat"], 1_750_000_000_u64);
        assert_eq!(claims["exp"], 1_750_000_000_u64 + JWT_LIFETIME_SECS);
        // Apple's hard ceiling is 60 minutes; a token minted past it is refused
        // outright, so the margin is asserted rather than assumed.
        const { assert!(JWT_LIFETIME_SECS < 3600) };
    }

    #[test]
    fn the_bearer_token_signature_verifies_under_the_key() {
        let (credentials, verifying) = credentials();
        let jwt = credentials.sign_jwt(1_750_000_000);
        let mut parts = jwt.rsplitn(2, '.');
        let signature_b64 = parts.next().expect("signature");
        let signing_input = parts.next().expect("header.claims");

        let raw = URL_SAFE_NO_PAD.decode(signature_b64).expect("base64url");
        assert_eq!(raw.len(), 64, "raw r||s, never DER");
        let signature = p256::ecdsa::Signature::from_slice(&raw).expect("signature");
        verifying
            .verify(signing_input.as_bytes(), &signature)
            .expect("token verifies under the API key");
    }

    /// Local StoreKit testing is on-device only; there is no server to ask.
    #[test]
    fn the_xcode_environment_has_no_server_api() {
        let (credentials, _) = credentials();
        let anchors = TrustAnchors {
            root_der: Vec::new(),
            intermediate_der: Vec::new(),
        };
        assert!(matches!(
            AppStoreServerApi::new(credentials, Environment::Xcode, anchors),
            Err(ClientError::NoXcodeEnvironment)
        ));
    }

    /// Sandbox and production are different HOSTS — the most common way this
    /// integration is mis-wired is sending a sandbox id to the production one.
    #[test]
    fn the_two_environments_use_different_hosts() {
        let anchors = TrustAnchors {
            root_der: Vec::new(),
            intermediate_der: Vec::new(),
        };
        let production =
            AppStoreServerApi::new(credentials().0, Environment::Production, anchors.clone())
                .expect("production client");
        let sandbox = AppStoreServerApi::new(credentials().0, Environment::Sandbox, anchors)
            .expect("sandbox client");
        assert_ne!(production.base_url, sandbox.base_url);
        assert!(sandbox.base_url.contains("sandbox"));
    }

    #[test]
    fn a_malformed_key_is_refused() {
        assert!(
            AscCredentials::from_pem(
                "-----BEGIN PRIVATE KEY-----\nnot a key\n-----END PRIVATE KEY-----\n",
                String::new(),
                String::new(),
                String::new(),
            )
            .is_none()
        );
    }

    /// The key must never reach a log line.
    #[test]
    fn debug_redacts_the_key() {
        let rendered = format!("{:?}", credentials().0);
        assert!(rendered.contains("<redacted>"));
        assert!(!rendered.contains("BEGIN PRIVATE KEY"));
    }

    /// The probe's whole job is to separate "Apple refused the key" from
    /// everything else, because only the first means no new customer can
    /// subscribe.
    ///
    /// The two arms marked OBSERVED are the ones this table was checked
    /// against, live, on Apple's sandbox before the classification shipped —
    /// the rest are the same rule extended.
    #[test]
    fn the_key_probe_separates_a_refused_credential_from_everything_else() {
        let status = |status: u16| ClientError::Status {
            status,
            body: String::new(),
        };
        assert_eq!(classify_key_probe(None), KeyProbeVerdict::Accepted);
        assert_eq!(
            classify_key_probe(Some(&status(401))),
            KeyProbeVerdict::Rejected,
            "OBSERVED: a bad kid answers 401 Unauthenticated"
        );
        assert_eq!(
            classify_key_probe(Some(&status(403))),
            KeyProbeVerdict::Rejected
        );
        assert_eq!(
            classify_key_probe(Some(&status(400))),
            KeyProbeVerdict::Accepted,
            "OBSERVED: the sentinel earns 400/4000006 'Invalid transaction id.', and \
             only an authenticated request gets as far as being told that"
        );
        assert_eq!(
            classify_key_probe(Some(&status(404))),
            KeyProbeVerdict::Accepted,
            "and a lookup that simply found nothing would say the same about the key"
        );
        assert_eq!(
            classify_key_probe(Some(&status(500))),
            KeyProbeVerdict::Accepted,
            "Apple having a bad day is not a key problem"
        );
        assert_eq!(
            classify_key_probe(Some(&ClientError::MalformedResponse)),
            KeyProbeVerdict::Accepted
        );
        assert_eq!(
            classify_key_probe(Some(&ClientError::NoXcodeEnvironment)),
            KeyProbeVerdict::Rejected
        );
    }

    /// The sentinel must be inert: a probe that read a real subscriber's
    /// billing state on every restart would be a different thing entirely.
    #[test]
    fn the_key_probe_sentinel_is_not_a_transaction_id() {
        // Apple's ids are 16-digit and never start at zero.
        assert_eq!(KEY_PROBE_SENTINEL_ID, "0");
        assert!(KEY_PROBE_SENTINEL_ID.len() < 16);
    }

    /// Apple's history filter fields are load-bearing names, asserted by name
    /// like the JWT claims — and the transaction filter must be ABSENT when
    /// unused (a `null` is not the same request to Apple).
    #[test]
    fn the_history_request_body_uses_apples_field_names() {
        let body = history_request_body(
            1_700_000_000_000,
            1_700_000_600_000,
            Some("2000000123456789"),
        );
        assert_eq!(body["startDate"], 1_700_000_000_000_i64);
        assert_eq!(body["endDate"], 1_700_000_600_000_i64);
        assert_eq!(body["transactionId"], "2000000123456789");

        let unfiltered = history_request_body(0, 1, None);
        assert!(unfiltered.get("transactionId").is_none());
    }
}
