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
    /// The subscription group's product: yearly only (the monthly plan is
    /// retired, and a product id is never reusable, so it is never
    /// registered). Ids are configuration in the service too (it matches
    /// `productId` exactly), so these places — App Store Connect,
    /// `Proxenos.storekit` (production only), and each ring's entitlementd
    /// `PROXENOS_ENTITLEMENT_APPSTORE_PRODUCT_IDS` (`compose.yaml`,
    /// `compose.beta.yaml`) — must agree; check 5 of
    /// `ios/tools/assert-bounded-egress.sh` asserts the tree's side. The ring
    /// is chosen at compile time, as `EntitlementClient.defaultBaseURL` is.
#if PROXENOS_RING_BETA
    static let productIDs = [
        "systems.proxenos.beta.relay.yearly",
    ]
#else
    static let productIDs = [
        "systems.proxenos.relay.yearly",
    ]
#endif

    /// Loaded products, cheapest first. Empty after a failed load — see
    /// `loadFailure`, and note that an EMPTY array with no error is the
    /// classic "Paid Applications agreement is not active" symptom.
    private(set) var products: [Product] = []
    private(set) var entitledUntil: Date?
    private(set) var loadFailure: String?
    private(set) var status: String?
    private(set) var lastError: String?
    /// Bumped by every failure, so a later failure with the same message is
    /// a new one to show, and a dismissal names the one it saw.
    private(set) var lastErrorID: UInt64 = 0

    func recordFailure(_ message: String) {
        lastErrorID &+= 1
        lastError = message
    }

    /// The error sheet's OK or swipe: clears the error only if it is still
    /// the one that sheet showed — a newer failure that arrived meanwhile
    /// stays, and is shown.
    func dismissError(id: UInt64) {
        if id == lastErrorID { lastError = nil }
    }
    private(set) var busy = false

    var client = EntitlementClient()

    /// Whether this phone already holds a mesh root. Injectable for exactly one
    /// reason: the refusal in `bind` is the guard against minting one, and no
    /// simulator can produce the `.userPresence` enclave key that would let a
    /// test drive both sides through the keychain. Nothing in the app assigns
    /// this; production is always the keychain probe, and
    /// `SubscriptionStoreTests` pins that default so the seam cannot quietly
    /// become `{ true }`.
    var rootPresent: () -> Bool = { SecureEnclaveSigner.rootExists }

    /// Deliberately never cancelled: a cancelled `Transaction.updates` loop
    /// would silently stop binding renewals, and there is no event in this
    /// app's lifetime that should stop them. The handle exists so
    /// `startObservingTransactions` is idempotent, not so the loop can be
    /// torn down.
    ///
    /// The honest bound on that policy: `SubscriptionView` holds its store in
    /// `@State` and is a `NavigationLink` destination, so each push builds a
    /// NEW store and a new loop while the previous one stays suspended on the
    /// shared sequence. `[weak self]` is what keeps that a task leak rather
    /// than a store leak, and it is also why a dead store cannot double-bind —
    /// `self?` is nil, so the delivery is dropped by the stale loop and picked
    /// up by the live one. Making "held for the app's lifetime" actually true
    /// means hoisting the store to app scope; recorded here, not done here.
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
            recordFailure(error.localizedDescription)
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
            recordFailure("The App Store returned a transaction that failed verification.")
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
            recordFailure(presentableDescription(error))
        }
    }

    /// Bind one verified transaction to this phone's mesh root — refusing, up
    /// front, when there is no root to bind it to.
    ///
    /// The guard is the whole reason this function has a first line. The signer
    /// accessor below is `loadOrCreate`, so without it a StoreKit delivery on a
    /// rootless phone MINTS the mesh's durable root as a side effect of a
    /// screen being opened. The scenario is a phone replacement: the SE root is
    /// `…ThisDeviceOnly` and enclave-resident, so it does not come across from
    /// a backup — but the subscription does. Opening this pane delivers the
    /// pending renewal, which would mint R2, prove possession under it (the
    /// service verifies against the key the client supplies, by design), and
    /// hand the service the same `original_transaction_id` under a different
    /// root. The service reads that as a REBIND and deactivates the row for R1,
    /// the root the customer's real mesh still runs on: relay transit stops,
    /// and one of three rebinds is spent, for having opened a screen.
    ///
    /// Throwing here leaves the transaction unfinished, which is the documented
    /// recovery path — Apple re-delivers it, and it binds correctly once a root
    /// exists. Creating that root stays a deliberate act on the ceremony
    /// screen, never a side effect of a StoreKit delivery.
    ///
    /// The `.disabled(…)` on the pane's buttons is presentation, not this
    /// guard: `Transaction.updates` arrives with no button pressed. Internal
    /// rather than private so the refusal is reachable from `@testable import`.
    func bind(jws: String) async throws {
        guard rootPresent() else { throw SubscriptionError.noMeshRoot }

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

/// The refusals this store makes on its own, before StoreKit or the entitlement
/// service is reached.
enum SubscriptionError: Error, LocalizedError, Equatable {
    /// There is no mesh root on this phone to bind a purchase to — see
    /// `SubscriptionStore.bind`.
    case noMeshRoot

    var errorDescription: String? {
        switch self {
        case .noMeshRoot:
            // Names the recovery because the recovery is real: the transaction
            // is left unfinished on purpose, so this is a "not yet" and not a
            // lost purchase, and the customer should not go looking for a
            // refund or buy it twice.
            return "This phone has no mesh root yet, so there is nothing to bind this "
                + "subscription to. Create the Secure Enclave root on the ceremony "
                + "screen — the purchase is not lost, and the App Store re-delivers "
                + "it on the next try."
        }
    }
}
