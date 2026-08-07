// SPDX-License-Identifier: LicenseRef-Proxenos-Commercial
// Copyright 2026 Proxenos Systems PBC

//! The decoded Apple payload shapes (byzantion/10.4) — deliberately PARTIAL.
//!
//! Apple's `JWSTransactionDecodedPayload` and `responseBodyV2DecodedPayload`
//! carry far more than this service needs (prices, storefronts, offer
//! identifiers, device counts). Every field deserialized here is a field the
//! entitlement decision actually reads; the rest are ignored by construction,
//! which is both the data-minimization posture (ADR 0028: the service holds the
//! ONE conceded metadatum and nothing else) and the reason Apple can extend
//! these payloads without breaking us.
//!
//! Note what is deliberately ABSENT: `appAccountToken`. It is the field an
//! implementation would normally use to carry its own user identifier through
//! Apple — and using it would send a root-derived value to Apple, breaking the
//! phase's "Apple never receives a root-derived value" contract. The binding
//! happens at `/v1/subscribe` instead, which is the whole reason that endpoint
//! exists.

use serde::Deserialize;

/// Which Apple environment produced an artifact. Compared by strict equality
/// against exactly one configured value — never a set, so a Sandbox artifact
/// can never satisfy a Production deployment (H6's last clause).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Environment {
    /// Real purchases.
    Production,
    /// Apple's sandbox: real Apple-signed artifacts, zero charges, accelerated
    /// renewals. The rehearsal environment for 10.4/10.6.
    Sandbox,
    /// Local StoreKit testing — signed by the Xcode test chain, never by Apple.
    /// Only reachable in a `storekit-dev` build.
    Xcode,
}

impl Environment {
    /// Apple's own wire spelling.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Production => "Production",
            Self::Sandbox => "Sandbox",
            Self::Xcode => "Xcode",
        }
    }

    /// Parse Apple's spelling; unknown values are `None` (fail closed — a new
    /// Apple environment must be admitted deliberately, never by default).
    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "Production" => Some(Self::Production),
            "Sandbox" => Some(Self::Sandbox),
            "Xcode" => Some(Self::Xcode),
            _ => None,
        }
    }
}

/// The subset of `JWSTransactionDecodedPayload` the rail reads.
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TransactionPayload {
    /// Must equal the configured bundle id.
    pub bundle_id: String,
    /// Must be one of the configured product ids.
    pub product_id: String,
    /// The subscription's stable identity across renewals — the value bound to
    /// a mesh root, and the H5(a) uniqueness key.
    pub original_transaction_id: String,
    /// This specific transaction (renewals each get their own).
    pub transaction_id: String,
    /// Apple's spelling; validated against the configured environment.
    pub environment: String,
    /// Milliseconds since epoch — when Apple signed this artifact.
    pub signed_date: i64,
    /// Milliseconds since epoch; absent for non-renewing products.
    #[serde(default)]
    pub expires_date: Option<i64>,
    /// Milliseconds since epoch — set when Apple refunded/revoked.
    #[serde(default)]
    pub revocation_date: Option<i64>,
}

/// The subset of `responseBodyV2DecodedPayload` the fold reads.
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NotificationPayload {
    /// `SUBSCRIBED`, `DID_RENEW`, `EXPIRED`, `DID_CHANGE_RENEWAL_STATUS`,
    /// `REFUND`, … Kept as a string: an unknown type must be ignorable, and a
    /// typed enum would make an unrecognized value a deserialization failure —
    /// which would make Apple retry a notification we can never accept.
    pub notification_type: String,
    /// The qualifier (`INITIAL_BUY`, `RESUBSCRIBE`, `AUTO_RENEW_DISABLED`, …).
    #[serde(default)]
    pub subtype: Option<String>,
    /// Milliseconds since epoch.
    pub signed_date: i64,
    /// The nested signed artifacts. Absent on some notification types (e.g.
    /// `TEST`), which is exactly how the wiring check is recognized.
    #[serde(default)]
    pub data: Option<NotificationData>,
}

/// The `data` object of a Server Notification V2.
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NotificationData {
    /// The app this concerns.
    #[serde(default)]
    pub bundle_id: Option<String>,
    /// Apple's spelling.
    #[serde(default)]
    pub environment: Option<String>,
    /// A nested JWS — verified with the SAME H6 predicate as the outer body.
    /// Never trusted because it arrived inside a verified envelope: Apple signs
    /// it separately, so we verify it separately.
    #[serde(default)]
    pub signed_transaction_info: Option<String>,
    /// A nested JWS carrying renewal state (auto-renew status, expiry intent).
    #[serde(default)]
    pub signed_renewal_info: Option<String>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn environment_round_trips_and_fails_closed() {
        for env in [
            Environment::Production,
            Environment::Sandbox,
            Environment::Xcode,
        ] {
            assert_eq!(Environment::parse(env.as_str()), Some(env));
        }
        assert_eq!(Environment::parse("production"), None, "case is exact");
        assert_eq!(Environment::parse("Staging"), None);
        assert_eq!(Environment::parse(""), None);
    }

    /// Apple extends these payloads routinely; unknown fields must not break
    /// deserialization, and absent optionals must not either.
    #[test]
    fn transaction_payload_tolerates_extra_and_absent_fields() {
        let json = br#"{
            "bundleId": "systems.proxenos.Example",
            "productId": "relay.monthly",
            "originalTransactionId": "2000000000000001",
            "transactionId": "2000000000000002",
            "environment": "Sandbox",
            "signedDate": 1750000000000,
            "storefront": "USA",
            "someFutureAppleField": {"nested": true}
        }"#;
        let payload: TransactionPayload = serde_json::from_slice(json).expect("deserializes");
        assert_eq!(payload.original_transaction_id, "2000000000000001");
        assert_eq!(payload.expires_date, None);
        assert_eq!(payload.revocation_date, None);
        assert_eq!(
            Environment::parse(&payload.environment),
            Some(Environment::Sandbox)
        );
    }

    /// A `TEST` notification carries no `data` — the shape the runbook's
    /// pre-purchase wiring check produces.
    #[test]
    fn notification_payload_accepts_a_test_notification() {
        let json = br#"{
            "notificationType": "TEST",
            "signedDate": 1750000000000
        }"#;
        let payload: NotificationPayload = serde_json::from_slice(json).expect("deserializes");
        assert_eq!(payload.notification_type, "TEST");
        assert!(payload.data.is_none());
        assert!(payload.subtype.is_none());
    }

    #[test]
    fn notification_payload_reads_nested_jws_and_subtype() {
        let json = br#"{
            "notificationType": "DID_CHANGE_RENEWAL_STATUS",
            "subtype": "AUTO_RENEW_DISABLED",
            "signedDate": 1750000000000,
            "data": {
                "bundleId": "systems.proxenos.Example",
                "environment": "Sandbox",
                "signedTransactionInfo": "aaa.bbb.ccc"
            }
        }"#;
        let payload: NotificationPayload = serde_json::from_slice(json).expect("deserializes");
        assert_eq!(payload.subtype.as_deref(), Some("AUTO_RENEW_DISABLED"));
        let data = payload.data.expect("data present");
        assert_eq!(data.signed_transaction_info.as_deref(), Some("aaa.bbb.ccc"));
        assert!(data.signed_renewal_info.is_none());
    }
}
