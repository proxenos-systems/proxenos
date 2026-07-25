// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

import LocalAuthentication
import Observation
import StoreKit

/// The relay subscription (byzantion/10.4, ADR 0028) — StoreKit 2 over ONE
/// subscription group.
///
/// What is being sold is transit through the Proxenos-operated relays, for the
/// mesh this phone roots. Not seats, not features, not the software: a mesh
/// that runs its own relay or stays LAN-only needs none of this, which is why
/// the pane says so out loud rather than hiding it.
///
/// The purchase and the mesh are bound at the entitlement service, never at
/// Apple. Apple is deliberately never told anything mesh-derived — no
/// `appAccountToken`, no root hash, nothing — and Proxenos is never told
/// anything customer-derived. The two identities meet exactly once, at
/// `POST /v1/subscribe`, behind a proof that this phone holds the root key.
///
/// **A transaction is finished only after it is bound.** An unfinished
/// transaction is re-delivered by `Transaction.updates` on the next launch, so
/// a bind that fails because the network was down, or because the phone had no
/// root yet, is retried rather than lost. Finishing first would trade a
/// recoverable failure for a paid-but-unentitled mesh.
@Observable
@MainActor
final class SubscriptionStore {
    /// The subscription group's two products. Ids are configuration in the
    /// service too (it matches `productId` exactly), so these three places —
    /// App Store Connect, `Proxenos.storekit`, and entitlementd's
    /// `--app-store-product-id` — must agree.
    static let productIDs = [
        "systems.proxenos.relay.monthly",
        "systems.proxenos.relay.yearly",
    ]

    /// Loaded products, cheapest first. Empty after a failed load — see
    /// `loadFailure`, and note that an EMPTY array with no error is the
    /// classic "Paid Applications agreement is not active" symptom.
    private(set) var products: [Product] = []
    private(set) var entitledUntil: Date?
    private(set) var loadFailure: String?
    private(set) var status: String?
    private(set) var lastError: String?
    private(set) var busy = false

    var client = EntitlementClient()

    /// Deliberately never cancelled: the store is held for the app's lifetime,
    /// and a cancelled `Transaction.updates` loop would silently stop binding
    /// renewals. The handle exists so `startObservingTransactions` is
    /// idempotent, not so the loop can be torn down.
    private var updatesTask: Task<Void, Never>?

    /// Start listening for transactions Apple delivers outside a purchase —
    /// renewals, restores, purchases made on another device, and anything left
    /// unfinished by an earlier run.
    func startObservingTransactions() {
        guard updatesTask == nil else { return }
        updatesTask = Task { [weak self] in
            for await update in Transaction.updates {
                await self?.handle(update)
            }
        }
    }

    func loadProducts() async {
        loadFailure = nil
        do {
            let loaded = try await Product.products(for: Self.productIDs)
            products = loaded.sorted { $0.price < $1.price }
            if products.isEmpty {
                // Worth naming precisely: this is nearly always the agreement,
                // and it presents as silence rather than an error.
                loadFailure =
                    "The App Store returned no products. In sandbox this usually means the "
                    + "Paid Applications agreement or tax and banking details are not active yet."
            }
        } catch {
            loadFailure = error.localizedDescription
        }
    }

    /// Buy, then bind. The Face ID prompt in the middle is the mesh root
    /// signing the proof — worth expecting, since it arrives right after the
    /// App Store sheet and would otherwise look like a second payment step.
    func purchase(_ product: Product) async {
        busy = true
        defer { busy = false }
        lastError = nil
        do {
            switch try await product.purchase() {
            case .success(let verification):
                status = "Purchased. Binding to this mesh…"
                await handle(verification)
            case .pending:
                status =
                    "Waiting for approval. This mesh is entitled once the purchase completes."
            case .userCancelled:
                status = nil
            @unknown default:
                status = nil
            }
        } catch {
            lastError = error.localizedDescription
        }
    }

    /// Re-present what Apple already knows about this Apple ID. The service
    /// treats a re-presented transaction from the SAME root as a period
    /// advance, so this is safe to run repeatedly.
    func restore() async {
        busy = true
        defer { busy = false }
        lastError = nil
        status = "Restoring…"
        var found = false
        for await entitlement in Transaction.currentEntitlements {
            found = true
            await handle(entitlement)
        }
        if !found {
            status = "The App Store has no active subscription for this Apple ID."
        }
    }

    /// Bind one verified transaction to this phone's mesh root.
    private func handle(_ result: VerificationResult<Transaction>) async {
        // StoreKit's own verification is a local check against the device's
        // trust store; the entitlement service re-verifies the same JWS
        // against pinned Apple anchors, which is the check that actually
        // gates entitlement. Refusing an unverified transaction here is still
        // worth doing — there is no reason to spend a Face ID prompt and a
        // round trip on one Apple itself disowns.
        guard case .verified(let transaction) = result else {
            lastError = "The App Store returned a transaction that failed verification."
            return
        }
        do {
            try await bind(jws: result.jwsRepresentation)
            entitledUntil = transaction.expirationDate
            // Only now: an unfinished transaction is re-delivered, which is
            // exactly the recovery we want if the bind failed.
            await transaction.finish()
            status = "This mesh is entitled to Proxenos relays."
        } catch {
            status = nil
            lastError = presentableDescription(error)
        }
    }

    private func bind(jws: String) async throws {
        let context = LAContext()
        context.localizedReason = "Prove this phone holds the mesh root key"
        let signer = try SecureEnclaveSigner.loadOrCreate(context: context)

        let nonce = try await client.fetchNonce()
        let proof = try SubscribeBind.proof(
            nonce: nonce.bytes, jws: jws, signer: signer)
        _ = try await client.subscribe(
            jwsRepresentation: jws,
            rootPubSec1: proof.rootPubSec1,
            nonceHex: nonce.hex,
            proofRS64: proof.signatureRS64)
    }
}
