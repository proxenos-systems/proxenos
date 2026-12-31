// SPDX-License-Identifier: LicenseRef-Proxenos-Commercial
// Copyright 2026 Proxenos Systems PBC

//! `POST /v1/appstore/notifications` (byzantion/10.4) — Apple's App Store
//! Server Notifications V2 endpoint.
//!
//! `/v1/subscribe` gives a row its birth; this keeps it true. Renewals,
//! cancellations, lapses and refunds all reach the service here and nowhere
//! else, so without this endpoint a cancelled subscription would keep minting
//! vouchers until its last-known `current_period_end` drifted past.
//!
//! **Two signatures, verified separately.** The request body is a JWS, and the
//! transaction it reports is a *second*, independently-signed JWS nested inside
//! the first. Arriving inside a verified envelope earns the inner artifact
//! nothing — Apple signs them separately, so this module verifies them
//! separately, through the same H6 predicate in both cases.
//!
//! **The status codes are chosen for Apple's retry behaviour, not for our own
//! tidiness.** Apple retries any non-2xx delivery for days:
//!
//! - a verified notification always answers `200`, *including* when the fold
//!   decides to do nothing — a `TEST`, an unknown transaction, a stale replay,
//!   a type we do not handle. Each of those is a state we will still be in on
//!   the next attempt, so retrying is pure noise.
//! - a notification that fails policy (wrong bundle id, a product we do not
//!   sell, the wrong environment) also answers `200` **without folding**. It is
//!   cryptographically genuine and simply not ours to act on; refusing would ask
//!   Apple to redeliver something we will never accept.
//! - only an **unverifiable** body answers `401`. That means either a forgery
//!   or our own misconfiguration (a stale anchor pin, the wrong build), and
//!   those are exactly the cases where Apple's retries are worth having.
//!
//! The endpoint is unauthenticated by design — the JWS signature IS the
//! authentication, and there is no shared secret with Apple to hold.

use std::net::SocketAddr;
use std::sync::Arc;

use axum::Json;
use axum::extract::{ConnectInfo, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use serde::{Deserialize, Serialize};

use crate::appstore::fold::NotificationEvent;
use crate::appstore::jws::verify_apple_jws;
use crate::appstore::model::{NotificationPayload, TransactionPayload};
use crate::in_time::InTime;
use crate::routes::{AppState, client_ip, refusal, refusal_retry_after};

/// The largest notification body accepted. Apple's V2 payloads run a few
/// kilobytes; this is roomy enough for growth and small enough that a flood of
/// oversized bodies cannot make the service do ECDSA work on megabytes.
pub const MAX_JWS_BODY_BYTES: usize = 64 * 1024;

/// Apple's request shape: one field, the signed payload.
#[derive(Deserialize)]
struct NotificationRequest {
    #[serde(rename = "signedPayload")]
    signed_payload: String,
}

/// Apple ignores our response body; it exists for operators and tests.
#[derive(Serialize)]
struct NotificationResponse {
    /// `renewed` | `deactivated` | `touched` | `ignored` | `revived`.
    outcome: &'static str,
    /// Present when nothing was written, naming which of the no-op cases it was.
    #[serde(skip_serializing_if = "Option::is_none")]
    reason: Option<&'static str>,
}

fn accepted(outcome: &'static str, reason: Option<&'static str>) -> Response {
    (
        StatusCode::OK,
        Json(NotificationResponse { outcome, reason }),
    )
        .into_response()
}

/// `POST /v1/appstore/notifications`
pub async fn appstore_notification(
    State(state): State<Arc<AppState>>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    InTime(body): InTime<axum::body::Bytes>,
) -> Response {
    let now = crate::routes::now_unix();
    let ip = client_ip(&state, peer, &headers);
    if !state.notification_rate.admit(ip, now) {
        return refusal_retry_after(
            StatusCode::TOO_MANY_REQUESTS,
            "rate_limited",
            state.notification_rate.retry_after_secs(now),
        );
    }

    // The route is only mounted when the rail is configured.
    let Some(app_store) = state.app_store.as_ref() else {
        return refusal(StatusCode::NOT_FOUND, "app_store_rail_not_configured");
    };

    // Read the body by hand rather than through `Json<T>`: Apple's delivery is
    // the one caller we cannot ask to fix its `content-type`, and a rejected
    // extractor would answer 4xx and earn days of retries for a body we could
    // have parsed. The `DefaultBodyLimit` layer still bounds it.
    let request: NotificationRequest = match serde_json::from_slice(&body) {
        Ok(request) => request,
        Err(_) => return refusal(StatusCode::BAD_REQUEST, "malformed_request"),
    };

    // --- the outer envelope --------------------------------------------------
    let verified = match verify_apple_jws(&request.signed_payload, &app_store.anchors) {
        Ok(verified) => verified,
        Err(e) => {
            tracing::warn!(
                reason = e.reason(),
                "app store notification failed verification"
            );
            return refusal(StatusCode::UNAUTHORIZED, e.reason());
        }
    };
    let notification: NotificationPayload = match verified.decode() {
        Ok(payload) => payload,
        Err(_) => return refusal(StatusCode::BAD_REQUEST, "malformed_notification"),
    };

    // --- the nested transaction, verified on its own merits ------------------
    let nested = notification
        .data
        .as_ref()
        .and_then(|data| data.signed_transaction_info.as_deref());
    let transaction: Option<TransactionPayload> = match nested {
        None => None,
        Some(inner) => {
            let verified_inner = match verify_apple_jws(inner, &app_store.anchors) {
                Ok(verified) => verified,
                Err(e) => {
                    tracing::warn!(
                        reason = e.reason(),
                        notification_type = %notification.notification_type,
                        "nested transaction failed verification inside a valid envelope"
                    );
                    return refusal(StatusCode::UNAUTHORIZED, e.reason());
                }
            };
            match verified_inner.decode() {
                Ok(payload) => Some(payload),
                Err(_) => return refusal(StatusCode::BAD_REQUEST, "malformed_transaction"),
            }
        }
    };

    // --- this deployment's own claims ---------------------------------------
    // A genuine artifact for another app, another product, or another
    // environment is not ours to fold. See the module docs on why this is a 200.
    if let Some(transaction) = transaction.as_ref()
        && let Err(e) = app_store.policy.admits(transaction)
    {
        tracing::warn!(
            reason = e.reason(),
            notification_type = %notification.notification_type,
            "verified notification does not match this deployment; ignoring"
        );
        return accepted("ignored", Some(e.reason()));
    }

    // --- fold ----------------------------------------------------------------
    let event = NotificationEvent {
        notification: &notification,
        transaction: transaction.as_ref(),
    };
    let now_i64 = i64::try_from(now).expect("unix time fits i64 until 2262");
    match state.repo.apply_notification(&event, now_i64).await {
        Ok(applied) => {
            let label = applied.mutation.label();
            let reason = match &applied.mutation {
                crate::appstore::fold::RowMutation::None { reason } => Some(*reason),
                _ => None,
            };
            tracing::info!(
                notification_type = %notification.notification_type,
                subtype = notification.subtype.as_deref().unwrap_or("-"),
                outcome = label,
                reason = reason.unwrap_or("-"),
                "app store notification folded"
            );
            accepted(label, reason)
        }
        Err(e) => {
            // A store fault IS worth a retry — the notification is genuine and
            // we simply failed to record it.
            tracing::error!(error = %e, "applying an app store notification failed");
            refusal(StatusCode::INTERNAL_SERVER_ERROR, "internal")
        }
    }
}
