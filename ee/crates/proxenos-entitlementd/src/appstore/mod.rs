// SPDX-License-Identifier: LicenseRef-Proxenos-Commercial
// Copyright 2026 Proxenos Systems PBC

//! The Apple App Store rail (byzantion/10.4, ADR 0028 decision 5).
//!
//! Layered so the trust decision is testable without Apple in the loop:
//!
//! - [`anchors`] — WHICH chain this binary accepts (compile-gated: Apple
//!   production, or a local StoreKit test chain, never both);
//! - [`jws`] — the complete H6 predicate over one Apple-signed artifact;
//! - [`model`] — the partial decoded payload shapes the rail actually reads;
//! - [`fold`] — the pure decision turning a verified notification into a row
//!   mutation (the rail's whole event vocabulary, as a table);
//! - [`order`] — which of Apple's words counts when they arrive out of order,
//!   for the fold and the bind alike;
//! - [`client`] — the outbound App Store Server API client, whose responses go
//!   back through [`jws`] like everything else Apple signs;
//! - [`liveness`] — the one question the artifact cannot answer ("is this
//!   subscription live RIGHT NOW?"), asked of the rail on a FIRST bind and
//!   decided by a pure predicate over what the rail signed.
//!
//! Above them sits [`AppStorePolicy`]: the deployment's own claims about what a
//! verified artifact must SAY — its bundle id, its products, its environment.
//! The split matters: [`jws`] answers "did Apple sign this?", the policy
//! answers "is this OUR app's subscription?". A verified artifact for someone
//! else's app is cryptographically perfect and still inadmissible.

pub mod anchors;
pub mod client;
pub mod fold;
pub mod jws;
pub mod liveness;
pub mod model;
pub mod order;

use model::{Environment, TransactionPayload};

/// What a verified transaction must claim to be admissible here. Every field is
/// deployment configuration rather than a compiled constant, because the
/// sandbox rehearsal and production run the same binary against different app
/// records (see the phase runbook's bundle-id note).
#[derive(Debug, Clone)]
pub struct AppStorePolicy {
    /// The app record's bundle id, matched exactly.
    pub bundle_id: String,
    /// The subscription products this service sells, matched exactly. Both the
    /// monthly and yearly ids of the one subscription group.
    pub product_ids: Vec<String>,
    /// The ONE environment this deployment admits. Strict equality, never a set
    /// — H6's "ENFORCE `environment == Production` in production (not merely
    /// record it)" generalized: a deployment states its environment and
    /// everything else is refused.
    pub environment: Environment,
}

/// Why a cryptographically valid Apple transaction is still not admissible.
/// Kept distinct from [`jws::JwsError`]: these are "correctly signed, wrong
/// claims" — an operator-configuration or wrong-app condition, never a forgery.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum PolicyError {
    /// The transaction names a different app.
    #[error("transaction bundle id does not match this deployment")]
    BundleIdMismatch,
    /// The transaction names a product this service does not sell.
    #[error("transaction product id is not a subscription product of this service")]
    UnknownProduct,
    /// Apple's environment string is not one this build knows.
    #[error("transaction carries an unknown environment")]
    UnknownEnvironment,
    /// The transaction is from a different environment than this deployment
    /// admits — the Sandbox-in-production refusal.
    #[error("transaction environment does not match this deployment")]
    EnvironmentMismatch,
}

impl PolicyError {
    /// The append-only refusal vocabulary (the [`jws::JwsError::reason`] rule).
    pub fn reason(&self) -> &'static str {
        match self {
            Self::BundleIdMismatch => "bundle_id_mismatch",
            Self::UnknownProduct => "unknown_product",
            Self::UnknownEnvironment => "unknown_environment",
            Self::EnvironmentMismatch => "environment_mismatch",
        }
    }
}

impl AppStorePolicy {
    /// Check a VERIFIED transaction's claims against this deployment. Takes an
    /// already-verified payload by construction of the call sites: policy is
    /// never a substitute for the signature check, only a filter after it.
    pub fn admits(&self, transaction: &TransactionPayload) -> Result<(), PolicyError> {
        if transaction.bundle_id != self.bundle_id {
            return Err(PolicyError::BundleIdMismatch);
        }
        if !self
            .product_ids
            .iter()
            .any(|id| id == &transaction.product_id)
        {
            return Err(PolicyError::UnknownProduct);
        }
        let environment =
            Environment::parse(&transaction.environment).ok_or(PolicyError::UnknownEnvironment)?;
        if environment != self.environment {
            return Err(PolicyError::EnvironmentMismatch);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn policy(environment: Environment) -> AppStorePolicy {
        AppStorePolicy {
            bundle_id: "systems.proxenos.Example".to_string(),
            product_ids: vec!["relay.monthly".to_string(), "relay.yearly".to_string()],
            environment,
        }
    }

    fn transaction(bundle: &str, product: &str, environment: &str) -> TransactionPayload {
        TransactionPayload {
            bundle_id: bundle.to_string(),
            product_id: product.to_string(),
            original_transaction_id: "2000000000000001".to_string(),
            transaction_id: "2000000000000002".to_string(),
            environment: environment.to_string(),
            signed_date: 1_750_000_000_000,
            expires_date: None,
            revocation_date: None,
        }
    }

    #[test]
    fn admits_both_products_of_the_group() {
        let policy = policy(Environment::Sandbox);
        for product in ["relay.monthly", "relay.yearly"] {
            assert_eq!(
                policy.admits(&transaction("systems.proxenos.Example", product, "Sandbox")),
                Ok(())
            );
        }
    }

    /// The refusal table — each arm is a distinct real-world condition.
    #[test]
    fn policy_refusal_table() {
        let prod = policy(Environment::Production);
        let sandbox = policy(Environment::Sandbox);

        assert_eq!(
            prod.admits(&transaction(
                "systems.proxenos.Other",
                "relay.monthly",
                "Production"
            )),
            Err(PolicyError::BundleIdMismatch)
        );
        assert_eq!(
            prod.admits(&transaction(
                "systems.proxenos.Example",
                "relay.lifetime",
                "Production"
            )),
            Err(PolicyError::UnknownProduct)
        );
        assert_eq!(
            prod.admits(&transaction(
                "systems.proxenos.Example",
                "relay.monthly",
                "Staging"
            )),
            Err(PolicyError::UnknownEnvironment)
        );
        // H6's named negative: a Sandbox transaction refused by a production
        // deployment. Cryptographically flawless, still inadmissible — this is
        // what stops free sandbox purchases entitling real relay transit.
        assert_eq!(
            prod.admits(&transaction(
                "systems.proxenos.Example",
                "relay.monthly",
                "Sandbox"
            )),
            Err(PolicyError::EnvironmentMismatch)
        );
        // And symmetrically: production artifacts are refused by the sandbox
        // rehearsal deployment, so the two can never cross-contaminate.
        assert_eq!(
            sandbox.admits(&transaction(
                "systems.proxenos.Example",
                "relay.monthly",
                "Production"
            )),
            Err(PolicyError::EnvironmentMismatch)
        );
    }
}
