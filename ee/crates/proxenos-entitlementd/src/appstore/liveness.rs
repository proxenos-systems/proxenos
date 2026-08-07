// SPDX-License-Identifier: LicenseRef-Proxenos-Commercial
// Copyright 2026 Proxenos Systems PBC

//! What the rail says about a subscription RIGHT NOW — the one question a
//! presented artifact structurally cannot answer.
//!
//! Every other guard on the bind path reasons about the artifact in hand: the
//! H6 predicate says Apple signed it, [`super::AppStorePolicy`] says it is
//! ours, and the store's ordering guards compare it against a row's own event
//! history. None of that can see a refund that happened AFTER the artifact was
//! signed and BEFORE the subscription was ever bound — the artifact carries no
//! `revocationDate` (it did not exist yet), and there is no row to compare
//! against. The `REFUND` notification for that transaction is dropped by the
//! fold's Rule 1 ("the rail never creates") with a 200, and App Store Server
//! Notifications V2 only retries on non-2xx, so it never comes back.
//!
//! So the first bind, and only the first bind, asks Apple.
//!
//! **Fail closed, deliberately.** The blast radius of an unreachable rail is
//! NEW first binds and nothing else: `/v1/voucher` — the daily hot path on
//! every seat — resolves through a pure SQLite read, notification folds are
//! push-driven, and relay admission never contacts this service at all. A
//! refused customer loses nothing (Apple holds the transaction, Proxenos Root
//! leaves it unfinished, Apple re-delivers it), whereas failing open is silent
//! and permanently uncorrected — nothing downstream ever notices the bad row.
//!
//! **Only signed fields decide.** Apple's `subscription_status` response also
//! carries an unsigned numeric `status` in its JSON envelope; reading it would
//! be exactly the trust shortcut [`super::client`]'s module docs refuse. The
//! verdict here is computed from the transaction JWS Apple signed, which is
//! where `revocationDate` lives and is what Apple sets on a refund.

use std::sync::Arc;

use super::model::TransactionPayload;
use super::{AppStorePolicy, PolicyError};

/// The rail could not be consulted.
///
/// Deliberately ONE shape: transport, a non-2xx, an unparseable body and a
/// response JWS that fails the H6 predicate are all the same thing to the bind
/// path — it refuses and asks the client to try again. `detail` is for the
/// operator log and never reaches a client.
#[derive(Debug, Clone, thiserror::Error)]
#[error("the billing rail could not be consulted: {detail}")]
pub struct RailUnavailable {
    /// A short operator-facing description of what went wrong.
    pub detail: String,
}

impl RailUnavailable {
    /// Build one from anything that renders.
    pub fn new(detail: impl std::fmt::Display) -> Self {
        Self {
            detail: detail.to_string(),
        }
    }
}

/// Where this deployment learns a subscription's current state.
///
/// A trait because there are two implementers from birth: the real App Store
/// Server API client and the tests' scripted rail. It carries transport only —
/// the decision is [`confirm_live`], which is pure.
#[async_trait::async_trait]
pub trait RailStatusSource: Send + Sync {
    /// Every transaction the rail currently reports for this subscription,
    /// each already through the H6 predicate.
    ///
    /// An EMPTY vector is a real answer ("the rail knows nothing about this")
    /// and is refused by [`confirm_live`]; it is never an error.
    async fn current_transactions(
        &self,
        original_transaction_id: &str,
        now_unix: u64,
    ) -> Result<Vec<TransactionPayload>, RailUnavailable>;
}

/// How this deployment confirms liveness before creating a FIRST binding.
///
/// The `storekit-dev` variant is `#[cfg]`-gated rather than runtime-checked so
/// that a production binary cannot express the bypass at all — the same
/// compile-time exclusion [`super::anchors`] uses for the trust chain.
pub enum LivenessCheck {
    /// Ask the rail (the App Store Server API in every real deployment).
    Rail(Arc<dyn RailStatusSource>),
    /// Local StoreKit testing is entirely on-device; there is no Apple to ask.
    #[cfg(feature = "storekit-dev")]
    NoRailXcodeOnly,
}

/// Why the rail's own answer does not entitle a first bind.
///
/// Each arm is a distinct real-world condition, in the
/// [`PolicyError`] tradition — the refusal the client sees collapses them all
/// into one string, but the log names which.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NotLive {
    /// The rail reports no transaction at all for this subscription.
    NoSuchSubscription,
    /// The rail reports transactions, none carrying the presented id.
    IdMismatch,
    /// The rail's answer is genuine but inadmissible here — another app,
    /// another product, another environment.
    Inadmissible(PolicyError),
    /// Refunded or otherwise revoked. THE condition this module exists for.
    Revoked,
    /// The rail reports no expiry, so this is not a live auto-renewable
    /// subscription (the `missing_expires_date` rule, applied to the answer).
    NoExpiry,
    /// The subscription's period has already ended.
    Expired,
}

impl NotLive {
    /// The append-only operator-log vocabulary.
    pub fn reason(&self) -> &'static str {
        match self {
            Self::NoSuchSubscription => "no_such_subscription",
            Self::IdMismatch => "id_mismatch",
            Self::Inadmissible(e) => e.reason(),
            Self::Revoked => "revoked",
            Self::NoExpiry => "no_expiry",
            Self::Expired => "expired",
        }
    }
}

/// Does the rail's answer entitle a first binding at `now_unix`?
///
/// Pure, so the decision is testable without Apple in the loop — the same split
/// [`super::fold`] uses. Fail-closed at every step: an answer this function
/// cannot positively read as live is not live.
///
/// The period test matches [`crate::store::Subscription::active_at`]'s
/// exclusive bound exactly, because a bind that passed a looser test would
/// create a row that mints nothing. That also means Apple's billing GRACE
/// period is not modeled: a grace-period subscription binds only once its
/// renewal advances the expiry. Modeling it would mean reading the unsigned
/// `status` field, which this module does not do.
pub fn confirm_live(
    reported: &[TransactionPayload],
    original_transaction_id: &str,
    policy: &AppStorePolicy,
    now_unix: i64,
) -> Result<(), NotLive> {
    let Some(entry) = reported
        .iter()
        .find(|t| t.original_transaction_id == original_transaction_id)
    else {
        // Distinguished for the log: "Apple has never heard of this" and
        // "Apple answered about something else" are different operator
        // situations, and the second is the one worth staring at.
        return Err(if reported.is_empty() {
            NotLive::NoSuchSubscription
        } else {
            NotLive::IdMismatch
        });
    };

    // Apple's own API is not a trust shortcut, and neither is Apple's own
    // answer: it goes through this deployment's claims like anything else.
    policy.admits(entry).map_err(NotLive::Inadmissible)?;

    if entry.revocation_date.is_some() {
        return Err(NotLive::Revoked);
    }
    match entry.expires_date {
        None => Err(NotLive::NoExpiry),
        Some(expires_ms) if now_unix < expires_ms.div_euclid(1000) => Ok(()),
        Some(_) => Err(NotLive::Expired),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::appstore::model::Environment;

    const NOW: i64 = 1_800_000_000;
    const TXN: &str = "2000000000000001";

    fn policy() -> AppStorePolicy {
        AppStorePolicy {
            bundle_id: "systems.proxenos.Example".to_string(),
            product_ids: vec!["relay.monthly".to_string()],
            environment: Environment::Sandbox,
        }
    }

    fn reported(original_transaction_id: &str) -> TransactionPayload {
        TransactionPayload {
            bundle_id: "systems.proxenos.Example".to_string(),
            product_id: "relay.monthly".to_string(),
            original_transaction_id: original_transaction_id.to_string(),
            transaction_id: format!("{original_transaction_id}-1"),
            environment: "Sandbox".to_string(),
            signed_date: NOW * 1000,
            expires_date: Some((NOW + 3600) * 1000),
            revocation_date: None,
        }
    }

    #[test]
    fn a_live_subscription_confirms() {
        assert_eq!(confirm_live(&[reported(TXN)], TXN, &policy(), NOW), Ok(()));
    }

    /// Each arm is a condition that must refuse on its own — the
    /// `policy_refusal_table` idiom, and the first two are the whole point of
    /// asking Apple at all.
    #[test]
    fn the_refusal_table() {
        // THE finding: Apple reports the refund the artifact could not carry.
        let mut refunded = reported(TXN);
        refunded.revocation_date = Some(NOW * 1000);
        assert_eq!(
            confirm_live(&[refunded], TXN, &policy(), NOW),
            Err(NotLive::Revoked)
        );

        // Apple knows nothing about it.
        assert_eq!(
            confirm_live(&[], TXN, &policy(), NOW),
            Err(NotLive::NoSuchSubscription)
        );

        // Apple answered about a different subscription — never read the first
        // entry just because one came back.
        assert_eq!(
            confirm_live(&[reported("2000000000000999")], TXN, &policy(), NOW),
            Err(NotLive::IdMismatch)
        );

        // A genuine answer for someone else's app.
        let mut foreign = reported(TXN);
        foreign.bundle_id = "systems.proxenos.Other".to_string();
        assert_eq!(
            confirm_live(&[foreign], TXN, &policy(), NOW),
            Err(NotLive::Inadmissible(PolicyError::BundleIdMismatch))
        );

        // A production answer to a sandbox deployment (and so, symmetrically,
        // the host mix-up this whole path could otherwise hide).
        let mut wrong_env = reported(TXN);
        wrong_env.environment = "Production".to_string();
        assert_eq!(
            confirm_live(&[wrong_env], TXN, &policy(), NOW),
            Err(NotLive::Inadmissible(PolicyError::EnvironmentMismatch))
        );

        // No expiry at all — the `missing_expires_date` rule, applied to the
        // answer rather than the submission.
        let mut no_expiry = reported(TXN);
        no_expiry.expires_date = None;
        assert_eq!(
            confirm_live(&[no_expiry], TXN, &policy(), NOW),
            Err(NotLive::NoExpiry)
        );

        // Already over.
        let mut lapsed = reported(TXN);
        lapsed.expires_date = Some((NOW - 1) * 1000);
        assert_eq!(
            confirm_live(&[lapsed], TXN, &policy(), NOW),
            Err(NotLive::Expired)
        );
    }

    /// The bound is EXCLUSIVE, matching `Subscription::active_at` — a bind
    /// admitted at exactly the expiry would create a row that mints nothing.
    #[test]
    fn the_period_bound_is_exclusive_like_the_rows() {
        let mut at_the_boundary = reported(TXN);
        at_the_boundary.expires_date = Some(NOW * 1000);
        assert_eq!(
            confirm_live(&[at_the_boundary], TXN, &policy(), NOW),
            Err(NotLive::Expired)
        );
    }

    /// Apple returns the last transaction per subscription GROUP; the entry
    /// this service asked about is the one that decides, whatever else rides
    /// along.
    #[test]
    fn the_matching_entry_decides_not_the_first() {
        let mut other = reported("2000000000000999");
        other.revocation_date = Some(NOW * 1000);
        assert_eq!(
            confirm_live(&[other, reported(TXN)], TXN, &policy(), NOW),
            Ok(())
        );
    }

    #[test]
    fn refusal_reasons_are_distinct() {
        let reasons = [
            NotLive::NoSuchSubscription.reason(),
            NotLive::IdMismatch.reason(),
            NotLive::Revoked.reason(),
            NotLive::NoExpiry.reason(),
            NotLive::Expired.reason(),
            NotLive::Inadmissible(PolicyError::BundleIdMismatch).reason(),
        ];
        let unique: std::collections::BTreeSet<_> = reasons.iter().collect();
        assert_eq!(unique.len(), reasons.len());
    }
}
